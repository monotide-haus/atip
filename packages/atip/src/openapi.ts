/**
 * HTTP statuses (ATIP-0014 Table T3) and the derived OpenAPI 3.2.1 document (ATIP-0052 1): a pure function of
 * the HTTP catalog, its paths and component schemas in catalog order.
 */
import { contractComponents, markUnions, rewriteContractRefs, type Wanted } from "./bundle.ts";
import { type Catalog, type CatalogOperation, impliedCodes } from "./catalog.ts";
import { conditionOf } from "./codes.ts";
import { type FieldsDeclaration, refName, relaxSchemas, walkRefs } from "./fields.ts";
import { isJsonObject, type Json, type JsonObject } from "./json.ts";
import { splitId } from "./operation.ts";
import { relationSelectable } from "./query.ts";
import {
  bodyless,
  CONTROL_ORDER,
  onItem,
  operationMethods,
  routeSegments,
  routeTemplate,
} from "./routes.ts";

/** The response description of each status (ATIP-0052 1.1). */
export const STATUS_TEXT: Readonly<Record<number, string>> = {
  200: "Success",
  201: "Created",
  202: "Accepted: the work was started and is not done",
  400: "Refused: malformed request frame or missing prerequisite",
  401: "Refused: authentication is required",
  403: "Refused: the caller is not permitted",
  404: "Refused: a named object or route does not exist",
  409: "Refused: the request conflicts with the target's state or an earlier answer",
  410: "Refused: the target item has expired",
  413: "Refused: the request is too large or too complex",
  415: "Refused: the media type is not application/json",
  422: "Unprocessable: an argument value is invalid or a check verdict is negative",
  429: "Refused: rate or quota limit exceeded; repeat after Retry-After",
  500: "The operation failed, or the tool did",
  501: "Refused: not supported here",
  503: "Refused: unavailable now; repeat later",
  504: "The wait ran out of time",
};

/** The statuses a code maps to (ATIP-0014 Table T3), over the instances that can differ (`EXPIRED` on `/id` is 410). */
export const codeStatuses = (
  catalog: Catalog,
  code: string,
  itemId: boolean,
): ReadonlyArray<number> => {
  if (code === "AUTHENTICATION_REQUIRED") return [401];
  if (code === "INPUT_INVALID") return [400, 422];
  if (code === "OPERATION_REQUIRED") return [400];
  if (code === "UNVERIFIABLE") return [422];
  switch (conditionOf(code)) {
    case "INVALID":
      return [422];
    case "REQUIRED":
      return [400];
    case "NOT_FOUND":
      return [404];
    case "EXISTS":
    case "CONFLICT":
    case "STALE":
      return [409];
    case "EXPIRED":
      return itemId ? [409, 410] : [409];
    case "DENIED":
      return [403];
    case "UNSUPPORTED":
      return [501];
    case "TOO_LARGE":
      return [413];
    case "LIMITED":
      return [429];
    case "UNAVAILABLE":
      return [503];
    case "FAILED":
      return catalog.errors.find((entry) => entry.code === code)?.verdict === true ? [422] : [500];
    case "TIMEOUT":
      return [504];
    default:
      return [500];
  }
};

/** The status of a failure envelope's `error` (ATIP-0014 Table T3). */
export const failureStatus = (catalog: Catalog, error: JsonObject): number => {
  const code = String(error["code"]);
  if (code === "AUTHENTICATION_REQUIRED") return 401;
  if (code === "INPUT_INVALID") {
    const reason = String(error["reason"]);
    return ["SYNTAX", "NOT_JSON", "NOT_OBJECT"].includes(reason)
      ? 400
      : reason === "BODY_TIMEOUT"
        ? 408
        : 422;
  }
  if (conditionOf(code) === "EXPIRED") return error["field"] === "/id" ? 410 : 409;
  return codeStatuses(catalog, code, false)[0] ?? 500;
};

const ERROR_FRAGMENT: JsonObject = {
  type: "object",
  required: ["code", "message", "retryable", "refused"],
  properties: {
    code: { type: "string" },
    message: { type: "string" },
    retryable: { type: "boolean" },
    refused: { type: "boolean" },
  },
};
const META_FRAGMENT: JsonObject = {
  type: "object",
  required: ["contract", "contractVersion", "schemaVersion", "tool", "toolVersion"],
  properties: {
    contract: { const: "atip/2" },
    contractVersion: { type: "string" },
    schemaVersion: { type: "string" },
    tool: { type: "string" },
    toolVersion: { type: "string" },
  },
};
const STREAM_START: JsonObject = {
  title: "Start",
  type: "object",
  required: [
    "type",
    "contract",
    "contractVersion",
    "tool",
    "toolVersion",
    "operation",
    "schemaVersion",
  ],
  properties: {
    type: { const: "start" },
    contract: { const: "atip/2" },
    contractVersion: { type: "string" },
    tool: { type: "string" },
    toolVersion: { type: "string" },
    operation: { type: "string" },
    schemaVersion: { type: "string" },
    output: { type: "string" },
  },
};

/** `<operation>.StreamItem`: `oneOf` the start line, an event and the end line (ATIP-0052 1.1); the arms are titled, so a generator names them. */
const streamItem = (eventRef: string, resultRef: string): JsonObject => ({
  oneOf: [
    STREAM_START,
    {
      title: "Event",
      type: "object",
      required: ["type", "data"],
      properties: {
        type: { const: "event" },
        id: { type: "string", minLength: 1, pattern: "^[^\\r\\n\\u0000]+$" },
        data: { $ref: eventRef },
      },
    },
    {
      title: "End",
      type: "object",
      required: ["type", "result"],
      properties: {
        type: { const: "end" },
        result: {
          type: "object",
          required: ["ok", "meta"],
          properties: {
            ok: { type: "boolean" },
            data: { $ref: resultRef },
            error: ERROR_FRAGMENT,
            meta: META_FRAGMENT,
          },
        },
      },
    },
  ],
});

/** `schema` copied with every `#/schemas/X` reference rewritten by `target`. */
const rewriteRefs = (schema: Json, target: (name: string) => string): Json => {
  const copy = structuredClone(schema);
  walkRefs(copy, (node) => {
    const ref = node["$ref"];
    if (typeof ref === "string" && ref.startsWith("#/schemas/"))
      (node as Record<string, Json>)["$ref"] = target(refName(ref));
  });
  return copy;
};

/** The schemas of an operation as a derived surface carries them: cut nodes relaxed, `Input` left out (ATIP-0052 1.1). */
const surfaceSchemas = (
  operation: CatalogOperation,
  target: (name: string) => string,
): JsonObject => {
  const outputs = (operation.document["outputs"] as ReadonlyArray<JsonObject>).map((output) => ({
    schemaRef: output["schemaRef"] as string,
    ...(isJsonObject(output["fields"])
      ? // the catalog wrote an output's `fields` from its `FieldsDeclaration`
        { fields: output["fields"] as FieldsDeclaration }
      : {}),
  }));
  const scope = operation.scope;
  const relations = (scope?.query.relations ?? []).map((relation) => {
    const { fields: _declared, ...open } = relation;
    return { name: relation.name, paths: relationSelectable(open, scope?.target(relation) ?? {}) };
  });
  const relaxed = relaxSchemas(operation.schemas["schemas"] as JsonObject, outputs, relations);
  return Object.fromEntries(
    Object.entries(relaxed)
      .filter(([name]) => name !== "Input")
      .map(([name, schema]) => [name, rewriteRefs(schema, target)]),
  );
};

/** The failure statuses of an operation's route: its declared and implied codes (CLI-only ones excepted), 415 with a body. */
const failureStatuses = (
  catalog: Catalog,
  operation: CatalogOperation,
  hasBody: boolean,
): ReadonlyArray<number> => {
  const codes = [
    ...((operation.document["errors"] as ReadonlyArray<string> | undefined) ?? []),
    ...impliedCodes(operation.document, operation.arguments).filter(
      (code) => code !== "INPUT_CONFLICT" && code !== "BATCH_INCOMPLETE",
    ),
  ];
  const item = onItem(catalog, operation);
  const statuses = new Set(codes.flatMap((code) => codeStatuses(catalog, code, item)));
  if (hasBody) statuses.add(415);
  return [...statuses].toSorted((a, b) => a - b);
};

/** The OpenAPI 3.2.1 document of an HTTP catalog (ATIP-0052 1). */
export const openApi = (catalog: Catalog): JsonObject => {
  const paths: Record<string, Record<string, Json>> = {};
  const contract: Wanted = new Map();
  const schemas: Record<string, Json> = {
    FailureProblem: {
      type: "object",
      required: ["type", "title", "status", "detail", "ok", "error", "meta"],
      properties: {
        type: { type: "string" },
        title: { type: "string" },
        status: { type: "integer" },
        detail: { type: "string" },
        instance: { type: "string" },
        ok: { const: false },
        error: ERROR_FRAGMENT,
        meta: META_FRAGMENT,
      },
    },
  };
  for (const [id, operation] of catalog.operations) {
    const document = operation.document;
    const target = (name: string) => `#/components/schemas/${id}.${name}`;
    for (const [name, schema] of Object.entries(surfaceSchemas(operation, target))) {
      rewriteContractRefs(schema, contract);
      schemas[`${id}.${name}`] = schema;
    }
    const outputs = document["outputs"] as ReadonlyArray<JsonObject>;
    const stream = outputs.find((output) => output["kind"] === "stream");
    if (stream !== undefined)
      schemas[`${id}.StreamItem`] = streamItem(
        target(refName(stream["eventRef"] as string)),
        target(refName(stream["schemaRef"] as string)),
      );
    const input = (operation.schemas["schemas"] as JsonObject)["Input"] as JsonObject;
    const properties = input["properties"] as JsonObject;
    const names = operation.arguments.map((argument) => argument.name);
    const required = (name: string) =>
      operation.arguments.find((argument) => argument.name === name)?.required === true;
    const segments = routeSegments(catalog, operation);
    const methods = operationMethods(catalog, operation).map((method) => method.toLowerCase());
    const item = (paths[routeTemplate(segments)] ??= {});
    const parameters: Array<Json> = [];
    for (const segment of segments)
      if ("param" in segment)
        parameters.push({
          name: segment.param,
          in: "path",
          required: true,
          schema: properties[segment.param] as Json,
        });
    for (const control of CONTROL_ORDER)
      if (names.includes(control))
        parameters.push({
          name: control,
          in: "query",
          required: required(control),
          schema: properties[control] as Json,
        });
    const bodyInput = (): Json => {
      const copy = structuredClone(input) as Record<string, Json>;
      const props = copy["properties"] as Record<string, Json>;
      const outside = bodyless(catalog, operation);
      for (const name of outside) delete props[name];
      const left = ((copy["required"] as ReadonlyArray<string> | undefined) ?? []).filter(
        (name) => !outside.includes(name),
      );
      if (left.length === 0) delete copy["required"];
      else copy["required"] = left;
      const body = rewriteRefs(copy, target);
      rewriteContractRefs(body, contract);
      return body;
    };
    const data = outputs.map((output) => ({
      $ref: target(refName(output["schemaRef"] as string)),
    }));
    const dataSchema: Json = data.length === 1 ? (data[0] as Json) : { oneOf: data };
    // accepted work is 202; a preview or a dry run of the same operation accepts none and is 200 (ATIP-0014 Table T3)
    const previews = names.includes("dryRun") || document["effect"] === "destructive";
    const ok =
      document["async"] !== undefined
        ? previews
          ? ["202", "200"]
          : ["202"]
        : splitId(id).verb === "create"
          ? names.includes("dryRun")
            ? ["201", "200"]
            : ["201"]
          : ["200"];
    const success = (status: string): Json =>
      stream !== undefined
        ? {
            description: STATUS_TEXT[Number(status)] as string,
            content: {
              "text/event-stream": {
                itemSchema: { $ref: `#/components/schemas/${id}.StreamItem` },
              },
            },
          }
        : {
            description: STATUS_TEXT[Number(status)] as string,
            content: {
              "application/json": {
                schema: {
                  type: "object",
                  required: ["ok", "data", "meta"],
                  properties: { ok: { const: true }, data: dataSchema, meta: META_FRAGMENT },
                },
              },
            },
          };
    for (const method of ["get", "query", "post", "patch", "delete"]) {
      if (!methods.includes(method)) continue;
      const hasBody = method === "query" || method === "post" || method === "patch";
      const params = [...parameters];
      if (names.includes("idempotencyKey") && ["post", "patch", "delete"].includes(method))
        params.push({
          name: "Idempotency-Key",
          in: "header",
          required: required("idempotencyKey"),
          schema: properties["idempotencyKey"] as Json,
        });
      const responses: Record<string, Json> = {};
      for (const status of [
        ...ok,
        ...failureStatuses(catalog, operation, hasBody).map(String),
      ].toSorted((a, b) => Number(a) - Number(b)))
        responses[status] = ok.includes(status)
          ? success(status)
          : {
              description: STATUS_TEXT[Number(status)] as string,
              content: {
                "application/problem+json": {
                  schema: { $ref: "#/components/schemas/FailureProblem" },
                },
              },
            };
      item[method] = {
        operationId: method === "get" && methods.includes("query") ? `${id}.get` : id,
        summary: document["summary"] as string,
        ...(document["effectNote"] === undefined ? {} : { description: document["effectNote"] }),
        "x-atip-effect": document["effect"] as string,
        ...(document["idempotency"] === undefined
          ? {}
          : { "x-atip-idempotency": document["idempotency"] }),
        parameters: params,
        ...(hasBody
          ? {
              requestBody: {
                required: true,
                content: { "application/json": { schema: bodyInput() } },
              },
            }
          : {}),
        responses,
      };
    }
  }
  Object.assign(schemas, contractComponents(contract));
  const guides =
    catalog.level === "L2" ? "; the guides are the operations skills.list and skills.get" : "";
  const document: JsonObject = {
    openapi: "3.2.1",
    info: {
      title: catalog.tool,
      version: catalog.toolVersion,
      description: `${catalog.tool} over HTTP: operations under /${catalog.surface}. The operation schema describes every collection, operation, argument and error${guides}.`,
      "x-atip": {
        contract: "atip/2",
        contractVersion: catalog.contractVersion,
        surface: catalog.surface,
        level: catalog.level,
      },
    },
    paths,
    components: { schemas },
  };
  markUnions(document);
  return document;
};
