/**
 * The derived `Input` schema of an operation (ATIP-0019 3.1): one property per argument of its full argument set, from the
 * argument's value type, `possibleValues`, `domain`, `help` and `default`; `where` and `include` as references to the
 * layered query schemas (ATIP-0031 6 and ATIP-0032 3), and `limit` bounded by the collection's `query.limits.maxLimit`.
 */
import type { InputDocument } from "./catalog/documents.ts";
import type { QueryRegistry } from "./collection.ts";
import type { Json, JsonObject } from "./json.ts";
import { SAFE_INTEGER } from "./domain.ts";
import type { ArgumentDocument } from "./operation.ts";

/** An argument of a full argument set: its own object, or a reserved one named by string (no `help`). */
export type AnyArgument = ArgumentDocument | Omit<ArgumentDocument, "help">;

/** The schema of one argument's value (ATIP-0019 3.1): its value type, `possibleValues` and `domain`. */
export const valueSchema = (
  argument: Pick<AnyArgument, "valueType" | "possibleValues" | "domain">,
): JsonObject => {
  const domain = argument.domain ?? {};
  const valueType = argument.valueType ?? "string";
  let base: Record<string, Json>;
  if (valueType === "boolean") base = { type: "boolean" };
  else if (valueType === "integer") {
    base = { type: "integer" };
    if (domain["minimum"] === undefined && domain["exclusiveMinimum"] === undefined)
      base["minimum"] = -SAFE_INTEGER;
    if (domain["maximum"] === undefined && domain["exclusiveMaximum"] === undefined)
      base["maximum"] = SAFE_INTEGER;
  } else if (valueType === "number") base = { type: "number" };
  else if (valueType === "enum") base = { type: "string", enum: argument.possibleValues ?? [] };
  else if (valueType === "json")
    base = { type: ["string", "number", "boolean", "object", "array"] };
  else {
    valueType satisfies "path" | "string";
    base = { type: "string" };
  }
  return { ...base, ...domain };
};

/** The property of one argument in `Input` (ATIP-0019 3.1); `query` is the registry of the operation's collection. */
export const propertySchema = (argument: AnyArgument, query?: QueryRegistry): JsonObject => {
  if (argument.name === "where") return { $ref: "#/schemas/Where" };
  if (argument.name === "include") return { $ref: "#/schemas/Include" };
  const element: Record<string, Json> = { ...valueSchema(argument) };
  if (argument.name === "limit" && query !== undefined) element["maximum"] = query.limits.maxLimit;
  const property: Record<string, Json> = argument.repeatable
    ? { type: "array", items: element, ...(argument.required ? { minItems: 1 } : {}) }
    : element;
  if ("help" in argument && typeof argument.help === "string")
    property["description"] = argument.help;
  if (argument.default !== undefined) property["default"] = argument.default;
  return property;
};

/** The derived `Input` schema of a full argument set (ATIP-0019 3.1). */
export const deriveInput = (
  args: ReadonlyArray<AnyArgument>,
  query?: QueryRegistry,
): InputDocument => {
  const required = args.filter((argument) => argument.required).map((argument) => argument.name);
  return {
    type: "object",
    additionalProperties: false,
    properties: Object.fromEntries(
      args.map((argument) => [argument.name, propertySchema(argument, query)]),
    ),
    ...(required.length > 0 ? { required } : {}),
  };
};
