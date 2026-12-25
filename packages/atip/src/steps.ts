/**
 * Rendering a step `{operation, arguments}` of `meta.next` or `error.hint` into a request of each binding (ATIP-0034 Table T9, ATIP-0037 Table T9, ATIP-0040 Table T9),
 * for a caller or a test that follows a step: CLI argv (ATIP-0034 4), an HTTP request (ATIP-0037 4), and an MCP
 * `tools/call` through the tool of the operation's effect (binding-mcp). Each takes the catalog of its binding and
 * throws for an operation the catalog does not have.
 */
import type { Catalog, CatalogOperation, McpTool } from "./catalog.ts";
import type { JsonObject } from "./json.ts";
import { CONTROL_ARGUMENTS, splitId } from "./operation.ts";
import { bodyless, CONTROL_ORDER, onItem, pathParamFailure, renderPath } from "./routes.ts";

/** A step to render. */
export interface StepLike {
  readonly operation: string;
  readonly arguments?: JsonObject;
}

const kebab = (name: string) => name.replace(/[A-Z]/g, (c) => `-${c.toLowerCase()}`);

const operationOf = (catalog: Catalog, step: StepLike): CatalogOperation => {
  const operation = catalog.operations.get(step.operation);
  if (operation === undefined)
    throw new Error(`${step.operation} is no operation of the ${catalog.binding} catalog`);
  return operation;
};

/**
 * The argv after the tool name (ATIP-0034 4): the id's words; the item's `id` as the operand (and `--parent`) when
 * nothing else is left for `--input`; the control arguments as flags; the rest as `--input`; then `--json`.
 */
export const renderCliStep = (catalog: Catalog, step: StepLike): ReadonlyArray<string> => {
  const operation = operationOf(catalog, step);
  const args = step.arguments ?? {};
  const argv = step.operation.split(".");
  let rest = Object.fromEntries(
    Object.entries(args).filter(
      ([name]) => !(CONTROL_ARGUMENTS as ReadonlyArray<string>).includes(name),
    ),
  );
  if (
    onItem(catalog, operation) &&
    typeof rest["id"] === "string" &&
    Object.keys(rest).every((name) => name === "id" || name === "parent")
  ) {
    argv.push(rest["id"]);
    if (typeof rest["parent"] === "string") argv.push(`--parent=${rest["parent"]}`);
    rest = {};
  }
  for (const name of CONTROL_ARGUMENTS) {
    if (!Object.hasOwn(args, name)) continue;
    const value = args[name];
    if (value === true) argv.push(`--${kebab(name)}`);
    else if (value !== false)
      argv.push(`--${kebab(name)}=${Array.isArray(value) ? value.join(",") : String(value)}`);
  }
  if (Object.keys(rest).length > 0) argv.push(`--input=${JSON.stringify(rest)}`);
  argv.push("--json");
  return argv;
};

/** A rendered HTTP request (ATIP-0037 4): no `body` on `GET` and `DELETE`. */
export interface HttpStep {
  readonly method: "GET" | "QUERY" | "POST" | "PATCH" | "DELETE";
  readonly path: string;
  readonly headers: Readonly<Record<string, string>>;
  readonly body?: JsonObject;
}

/** The query string of the control arguments of `args`, in their order (ATIP-0037 3.1, 4 step 3). */
const controlQuery = (args: JsonObject): string =>
  CONTROL_ORDER.filter((name) => Object.hasOwn(args, name))
    .map((name) => {
      const value = args[name];
      const text = Array.isArray(value)
        ? value.map((piece) => encodeURIComponent(String(piece))).join(",")
        : encodeURIComponent(String(value));
      return `${name}=${text}`;
    })
    .join("&");

/** The HTTP request of a step on the HTTP catalog, under `base` (ATIP-0037 4). */
export const renderHttpStep = (catalog: Catalog, step: StepLike, base = ""): HttpStep => {
  const operation = operationOf(catalog, step);
  const args = step.arguments ?? {};
  const why = pathParamFailure(catalog, operation, args);
  if (why !== undefined) throw new Error(`${step.operation}: ${why} (ATIP-0037 4 step 1)`);
  const outside = bodyless(catalog, operation);
  const body = Object.fromEntries(Object.entries(args).filter(([name]) => !outside.includes(name)));
  const query = controlQuery(args);
  const path = `${base}${renderPath(catalog, operation, args)}${query === "" ? "" : `?${query}`}`;
  const key = args["idempotencyKey"];
  const headers: Record<string, string> =
    typeof key === "string"
      ? { "idempotency-key": `"${key.replaceAll("\\", "\\\\").replaceAll('"', '\\"')}"` }
      : {};
  const verb = splitId(step.operation).verb;
  const json = { ...headers, "content-type": "application/json" };
  if (operation.document["effect"] === "read")
    return Object.keys(body).length === 0
      ? { method: "GET", path, headers }
      : { method: "QUERY", path, headers: json, body };
  if (verb === "delete") {
    const [left] = Object.keys(body);
    if (left !== undefined)
      throw new Error(
        `${step.operation}: ${left} has no place in a DELETE request, which has no body (ATIP-0037 4 step 5)`,
      );
    return { method: "DELETE", path, headers };
  }
  return { method: verb === "update" ? "PATCH" : "POST", path, headers: json, body };
};

/** The MCP `tools/call` params: the tool named by the operation's effect in `catalog`, with `{operation, arguments}`. */
export const renderMcpStep = (
  catalog: Catalog,
  step: StepLike,
): {
  readonly name: McpTool;
  readonly arguments: { readonly operation: string; readonly arguments: JsonObject };
} => ({
  name: operationOf(catalog, step).document["effect"] as McpTool,
  arguments: { operation: step.operation, arguments: step.arguments ?? {} },
});
