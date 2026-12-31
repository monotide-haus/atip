/**
 * `@monotide/atip/generate`: a typed TypeScript client of an atip/2 server, made from what the server serves: its
 * OpenAPI document (ATIP-0052), and for the error codes, which that document does not name, the document of each
 * operation, which `schema` answers (ATIP-0022). `readCatalog` reads them, `clientSource` prints the client and
 * `decoderSource` the schemas that check its answers; the same catalog gives the same bytes.
 */
import { Effect, identity, Option, Order, Result } from "effect";
import * as FetchHttpClient from "effect/http/FetchHttpClient";
import * as HttpClient from "effect/http/HttpClient";
import * as HttpClientError from "effect/http/HttpClientError";
import * as HttpClientRequest from "effect/http/HttpClientRequest";
import * as HttpClientResponse from "effect/http/HttpClientResponse";
import { COMPONENTS } from "../bundle.ts";
import { impliedCodes } from "../catalog/declared.ts";
import { camel } from "../client/camel.ts";
import { isJsonObject, type Json, type JsonObject, objectIn, stringsIn } from "../json.ts";
import { jsonText } from "../json-text.ts";
import { decoderModule } from "./decoders.ts";
import { printSchema, type Scope, typeName, Unprintable } from "./print.ts";

/** What `readCatalog` reads and a saved file holds. */
export interface SavedCatalog {
  readonly openapi: JsonObject;
  /** The operation documents, one for each operation of `openapi`. */
  readonly operations: ReadonlyArray<JsonObject>;
}

/** Why no catalog was read or no client printed. Its message holds no header value. */
export class CatalogError extends Error {
  readonly code: "SERVER_UNAVAILABLE" | "CREDENTIAL_REQUIRED" | "CATALOG_INVALID";
  /** The operation at fault, where one is. */
  declare readonly operation?: string;

  constructor(code: CatalogError["code"], message: string, operation?: string) {
    super(operation === undefined ? message : `${operation}: ${message}`);
    this.name = "CatalogError";
    this.code = code;
    if (operation !== undefined) this.operation = operation;
  }
}

const invalid = (message: string, operation?: string): CatalogError =>
  new CatalogError("CATALOG_INVALID", message, operation);

const memberOf = (value: unknown, key: string): Json | undefined =>
  isJsonObject(value) && Object.hasOwn(value, key) ? value[key] : undefined;

/** The value at a path of nested objects; `undefined` where one is missing. */
const at = (value: unknown, first: string, ...rest: ReadonlyArray<string>): Json | undefined => {
  let node = memberOf(value, first);
  for (const key of rest) node = memberOf(node, key);
  return node;
};

/** The order of entries by their names' UTF-16 code units. */
const byName = Order.mapInput(Order.String, ([name]: readonly [string, unknown]) => name);

/** `[collection "."] verb`, each a kebab-case word (ATIP-0018 1.1). */
const OPERATION_ID = /^[a-z][a-z0-9]*(-[a-z0-9]+)*(\.[a-z][a-z0-9]*(-[a-z0-9]+)*)?$/;

/** An operation as the OpenAPI document lists it. */
interface Listed {
  readonly id: string;
  /** `GET` for every read, however the document routes it. */
  readonly method: string;
  readonly path: string;
  /** The operation object; of a read with two methods, the one of `query`, which has the body arguments. */
  readonly object: JsonObject;
}

/** The operations of an OpenAPI document in id order. */
const listedOperations = (openapi: unknown): ReadonlyArray<Listed> => {
  if (at(openapi, "info", "x-atip", "contract") !== "atip/2")
    throw invalid("the OpenAPI document is not that of an atip/2 catalog");
  const paths = at(openapi, "paths");
  if (!isJsonObject(paths) || !isJsonObject(at(openapi, "components", "schemas")))
    throw invalid("the OpenAPI document has no paths or no components.schemas");
  const operations = new Map<string, Listed>();
  for (const [path, item] of Object.entries(paths)) {
    for (const verb of ["get", "query", "post", "patch", "delete"]) {
      const object = at(item, verb);
      if (object === undefined) continue;
      const id = at(object, "operationId");
      if (!isJsonObject(object) || typeof id !== "string")
        throw invalid(`${verb} ${path} has no operationId`);
      // a read with both methods is one operation, which `schema` knows by the id of its `query` (ATIP-0037 2.1)
      const queried = verb === "get" ? at(item, "query", "operationId") : undefined;
      if (typeof queried === "string" && id === `${queried}.get`) continue;
      if (!OPERATION_ID.test(id)) throw invalid(`${JSON.stringify(id)} is no operation id`);
      if (operations.has(id)) throw invalid("the OpenAPI document lists it on two routes", id);
      const method = verb === "get" || verb === "query" ? "GET" : verb.toUpperCase();
      operations.set(id, { id, method, path, object });
    }
  }
  return [...operations.values()].sort(Order.mapInput(Order.String, (operation) => operation.id));
};

/** A saved catalog checked, with what the check read from it. */
const checked = (value: unknown) => {
  const openapi = at(value, "openapi");
  const operations = at(value, "operations");
  if (!isJsonObject(openapi) || !Array.isArray(operations))
    throw invalid('a saved catalog is {"openapi": {…}, "operations": […]}');
  const listed = listedOperations(openapi);
  const documents = new Map<string, JsonObject>();
  const kept: Array<JsonObject> = [];
  for (const document of operations) {
    const id = at(document, "operation");
    if (!isJsonObject(document) || document["kind"] !== "operation" || typeof id !== "string")
      throw invalid("operations holds a value that is no operation document");
    const errors = document["errors"] ?? [];
    if (!Array.isArray(errors) || !errors.every((code) => typeof code === "string"))
      throw invalid("the errors of its document are no list of codes", id);
    if (documents.has(id)) throw invalid("it has two operation documents", id);
    documents.set(id, document);
    kept.push(document);
  }
  for (const { id } of listed)
    if (!documents.has(id))
      throw invalid("the OpenAPI document lists it, but it has no operation document", id);
  return {
    saved: { openapi, operations: kept },
    listed,
    documents,
    components: objectIn(at(openapi, "components", "schemas")),
  };
};

/** Checks the value of a saved file: an atip/2 OpenAPI document and a document for every operation it lists. */
export const parseCatalog = (value: unknown): SavedCatalog => checked(value).saved;

/** How many operation documents are asked for at once. */
const IN_FLIGHT = 4;

type RequestHeaders = Readonly<Record<string, string>>;

/** One request: a `GET`, or with `body` a `QUERY`. What failed is left out of a failure: it may quote a header. */
const ask = Effect.fn("atip.catalog.request")(function* (
  headers: RequestHeaders,
  url: string,
  body?: JsonObject,
  operation?: string,
) {
  const client = yield* HttpClient.HttpClient;
  const request = (
    body === undefined ? HttpClientRequest.get(url) : HttpClientRequest.make("QUERY")(url)
  ).pipe(
    HttpClientRequest.setHeaders(headers),
    HttpClientRequest.acceptJson,
    body === undefined ? identity : HttpClientRequest.bodyJsonUnsafe(body),
  );
  const { status, text } = yield* client.execute(request).pipe(
    Effect.flatMap((response) =>
      Effect.map(response.text, (text) => ({ status: response.status, text })),
    ),
    Effect.mapError(
      () => new CatalogError("SERVER_UNAVAILABLE", `no answer from ${url}`, operation),
    ),
  );
  if (status === 401 || status === 403)
    return yield* Effect.fail(
      new CatalogError(
        "CREDENTIAL_REQUIRED",
        `${url} answered ${status}: the server asks for a credential that may read this`,
        operation,
      ),
    );
  // what a gateway answers when the server does not
  if (status === 429 || status === 502 || status === 503 || status === 504)
    return yield* Effect.fail(
      new CatalogError("SERVER_UNAVAILABLE", `${url} answered ${status}`, operation),
    );
  const answer = jsonText(text);
  if (Option.isNone(answer))
    return yield* Effect.fail(invalid(`${url} answered ${status} with no JSON`, operation));
  return { status, answer: answer.value };
});

/** The document of the operation `id`, as `schema` answers with it. */
const documentOf = Effect.fn("atip.catalog.operation")(function* (
  base: string,
  headers: RequestHeaders,
  id: string,
) {
  const { status, answer } = yield* ask(headers, `${base}/schema`, { operation: id }, id);
  const data = at(answer, "data");
  if (status !== 200 || at(answer, "ok") !== true) {
    // only a code: the rest of an error is text of the server's
    const code = at(answer, "error", "code");
    const said = typeof code === "string" && /^[A-Z0-9_]{1,63}$/.test(code) ? ` ${code}` : "";
    return yield* Effect.fail(
      invalid(
        `the OpenAPI document lists it, but schema gives no document for it (${status}${said})`,
        id,
      ),
    );
  }
  if (
    at(answer, "meta", "contract") !== "atip/2" ||
    !isJsonObject(data) ||
    data["kind"] !== "operation" ||
    data["operation"] !== id
  )
    return yield* Effect.fail(
      invalid("schema did not answer with its atip/2 operation document", id),
    );
  return data;
});

const catalogAt = Effect.fn("atip.catalog.read")(function* (url: string, headers: RequestHeaders) {
  const base = url.replace(/\/$/, "");
  const described = `${base}/openapi.json`;
  const served = yield* ask(headers, described);
  if (served.status !== 200)
    return yield* Effect.fail(invalid(`${described} answered ${served.status}`));
  // it refuses by throwing its `CatalogError`; anything else it throws is a defect
  const listed = yield* Effect.sync(() => listedOperations(served.answer)).pipe(
    // failure-policy: its `CatalogError` becomes the failure, and anything else it threw stays a defect
    Effect.catchDefect((error) =>
      error instanceof CatalogError ? Effect.fail(error) : Effect.die(error),
    ),
  );

  // After a failure no further operation is asked for, and those already asked for are waited for. They are asked for in
  // id order, so every one before a failed one was, and the first failure in id order is the one reported.
  let failed = false;
  const answers = yield* Effect.forEach(
    listed,
    ({ id }) =>
      Effect.suspend(() =>
        failed
          ? Effect.succeed(undefined)
          : // failure-policy: the results are read in id order below, where the first failure is the failure
            Effect.result(documentOf(base, headers, id)).pipe(
              Effect.tap((result) =>
                Effect.sync(() => {
                  failed ||= Result.isFailure(result);
                }),
              ),
            ),
      ),
    { concurrency: IN_FLIGHT },
  );
  const operations = yield* Effect.all(
    answers.flatMap((result) => (result === undefined ? [] : [Effect.fromResult(result)])),
  );
  return { openapi: objectIn(served.answer), operations };
});

/** An `HttpClient` backed by a caller-supplied `(request: Request) => Promise<Response>` transport. */
const customClient = (send: (request: Request) => Promise<Response>): HttpClient.HttpClient =>
  HttpClient.make((request, url, signal) =>
    Effect.tryPromise({
      try: () =>
        send(
          new Request(url.href, {
            method: request.method,
            headers: request.headers,
            ...(request.body._tag === "Uint8Array"
              ? { body: new Uint8Array(request.body.body) }
              : {}),
            signal,
          }),
        ),
      catch: (cause) =>
        new HttpClientError.HttpClientError({
          reason: new HttpClientError.TransportError({ request, cause }),
        }),
    }).pipe(Effect.map((response) => HttpClientResponse.fromWeb(request, response))),
  );

/**
 * Reads the catalog a server serves at `url`, `https://host/base/v1`: `openapi.json`, then the document of each operation
 * it lists from `schema`. A `fetchHandler` passed as `fetch` reads a tool in memory by the same requests.
 */
export const readCatalog = (options: {
  readonly url: string;
  readonly fetch?: (request: Request) => Promise<Response>;
  /** Headers of every request, such as `authorization`. */
  readonly headers?: RequestHeaders;
}): Promise<SavedCatalog> =>
  catalogAt(options.url, options.headers ?? {}).pipe(
    options.fetch === undefined
      ? Effect.provide(FetchHttpClient.layer)
      : Effect.provideService(HttpClient.HttpClient, customClient(options.fetch)),
    // a request holds the headers it was given and no trace context
    Effect.provideService(HttpClient.TracerPropagationEnabled, false),
    Effect.runPromise,
  );

/** Type names the client file imports or takes from the language, which no type of a catalog may have. */
const TAKEN = [
  "Answer",
  "CallOptions",
  "Client",
  "ClientOptions",
  "Json",
  "NonNullable",
  "Promise",
  "Readonly",
  "ReadonlyArray",
  "Record",
  "Row",
  "StreamAnswer",
  "Unlisted",
];

/** The input of an operation as one object schema: its parameters and the members of its body (ATIP-0037 3). */
const inputOf = ({ id, path, object }: Listed) => {
  const parameters: Array<readonly [string, Json]> = [];
  const required: Array<Json> = [];
  const inPath = new Set<string>();
  const declared = at(object, "parameters") ?? [];
  if (!Array.isArray(declared)) throw invalid("its parameters are no list", id);
  for (const parameter of declared) {
    const given = at(parameter, "name");
    const place = at(parameter, "in");
    const schema = at(parameter, "schema");
    const name =
      place === "path" || place === "query"
        ? given
        : place === "header" && given === "Idempotency-Key"
          ? "idempotencyKey"
          : undefined;
    if (typeof name !== "string" || schema === undefined)
      throw invalid(`its parameter ${JSON.stringify(given)} is not one of atip/2`, id);
    if (place === "path") inPath.add(name);
    parameters.push([name, schema]);
    if (at(parameter, "required") === true) required.push(name);
  }
  for (const [, name] of path.matchAll(/\{([^}]*)\}/g))
    if (!inPath.has(name ?? ""))
      throw invalid(`its path ${path} has a parameter it does not declare`, id);
  const body = at(object, "requestBody", "content", "application/json", "schema");
  if (at(object, "requestBody") !== undefined && !isJsonObject(body))
    throw invalid("its request body has no JSON schema", id);
  const members = at(body, "properties") ?? {};
  const needed = at(body, "required");
  if (Array.isArray(needed)) required.push(...needed);
  const properties: Record<string, Json> = Object.fromEntries([
    ...Object.entries(objectIn(members)),
    ...parameters,
  ]);
  return {
    properties,
    required,
    schema: isJsonObject(body) ? body : { additionalProperties: false },
  };
};

/** The data of an operation's success answer, or of a stream its events and its end (ATIP-0052 1.1). */
const answerOf = ({ id, object }: Listed, components: JsonObject) => {
  const responses = at(object, "responses");
  const status = isJsonObject(responses)
    ? Object.keys(responses)
        .filter((code) => code.startsWith("2"))
        .sort()[0]
    : undefined;
  const content = status === undefined ? undefined : at(responses, status, "content");
  const stream = at(content, "text/event-stream");
  if (stream === undefined) {
    const data = at(content, "application/json", "schema", "properties", "data");
    if (data === undefined) throw invalid("it has no success answer to type", id);
    return { data, event: undefined };
  }
  const reference = at(stream, "itemSchema", "$ref");
  const arms =
    typeof reference === "string" && reference.startsWith(COMPONENTS)
      ? at(components, reference.slice(COMPONENTS.length), "oneOf")
      : undefined;
  const arm = (type: string): Json | undefined =>
    Array.isArray(arms)
      ? arms.find((one) => at(one, "properties", "type", "const") === type)
      : undefined;
  const event = at(arm("event"), "properties", "data");
  const data = at(arm("end"), "properties", "result", "properties", "data");
  if (event === undefined || data === undefined)
    throw invalid("its stream does not say what its events and its end hold", id);
  return { data, event };
};

interface Method {
  readonly id: string;
  /** The lines of the member, without indentation. */
  readonly lines: Array<string>;
}

/**
 * The text of the client of `catalog`: the types, `interface Client` and `createClient`, which needs only
 * `@monotide/atip/client`. It refuses a `$ref` that leads nowhere, a schema it cannot print, two operations or two types
 * of one name, and a root operation `then`.
 *
 * A named type that holds a union selected by a member or a member that may be left out, itself or through a type it
 * names, is not in an answer what it is in an input: the answer's union is open, and the input's member also takes
 * `undefined`. Where an input uses it too, the input has a type of its own, `<Name>Input`.
 */
export const clientSource = (catalog: SavedCatalog): string => {
  const { listed, documents, components } = checked(catalog);

  const claimed = new Map<string, string>(TAKEN.map((name) => [name, "a type of the client"]));
  const claim = (name: string, what: string, operation: string): void => {
    if (!/^[A-Z]/.test(name)) throw invalid(`${what} gives no type name`, operation);
    const other = claimed.get(name);
    if (other !== undefined)
      throw invalid(`${what} and ${other} are both the type ${name}`, operation);
    claimed.set(name, what);
  };

  // the declarations of each block, by the operation that owns them; "" is what more than one may share
  const blocks = new Map<string, Array<string>>();
  const addDeclaration = (owner: string, declaration: string): void => {
    const block = blocks.get(owner);
    if (block === undefined) blocks.set(owner, [declaration]);
    else block.push(declaration);
  };

  let current = "";
  let usesJson = false;
  let usesUnlisted = false;
  const declared = new Map<string, string>();
  const pending: Array<readonly [name: string, type: string]> = [];
  // the component whose declaration is being printed, the components each one names in an answer, and those of them
  // whose type in an answer is not the one an input has
  let within: string | undefined;
  const names = new Map<string, Array<string>>();
  const apart = new Set<string>();

  const scopeOf = (answer: boolean): Scope => ({
    components,
    answer,
    unlisted: answer,
    resolve: (reference) => {
      const name = reference.startsWith(COMPONENTS) ? reference.slice(COMPONENTS.length) : "";
      if (!Object.hasOwn(components, name))
        throw new Unprintable(`the $ref ${reference} leads nowhere`);
      if (answer && within !== undefined) names.get(within)?.push(name);
      const own = !answer && apart.has(name);
      const type = own ? `${typeName(name)}Input` : typeName(name);
      if (declared.get(type) !== name) {
        claim(type, own ? `the input form of the schema ${name}` : `the schema ${name}`, current);
        declared.set(type, name);
        pending.push([name, type]);
      }
      return type;
    },
    selected: () => {
      if (!answer) return;
      usesUnlisted = true;
      if (within !== undefined) apart.add(within);
    },
    optional: () => {
      if (answer && within !== undefined) apart.add(within);
    },
  });
  const answers = scopeOf(true);
  const inputs = scopeOf(false);

  const print = (schema: Json, where: string, scope: Scope) => {
    try {
      const printed = printSchema(schema, scope);
      usesJson ||= printed.json;
      return printed;
    } catch (error) {
      if (error instanceof Unprintable) throw invalid(`${where}: ${error.message}`, current);
      throw error;
    }
  };
  const ids = new Set(listed.map(({ id }) => id));
  /** Declares the types that were named and not declared yet, and theirs. */
  const declareNamed = (scope: Scope): void => {
    for (let next = pending.pop(); next !== undefined; next = pending.pop()) {
      const [name, type] = next;
      within = name;
      names.set(name, []);
      const { text } = print(components[name] ?? {}, `the schema ${name}`, scope);
      // it stands with the operation whose id its name starts with
      const owner = name.slice(0, name.lastIndexOf("."));
      addDeclaration(ids.has(owner) ? owner : "", `export type ${type} = ${text};`);
    }
    within = undefined;
  };

  // the member of `Client` of each operation, and what its answer holds
  const members = new Map<string, Method | Map<string, Method>>();
  const answered = listed.map((operation) => {
    const { id } = operation;
    current = id;

    const words = id.split(".").map(camel);
    const [first = "", verb] = words;
    const held = members.get(first);
    if (verb === undefined) {
      if (first === "then")
        throw invalid("a client with a member then would be taken for a promise", id);
      if (held !== undefined) {
        const other = held instanceof Map ? [...held.values()][0] : held;
        throw invalid(`it and ${other?.id} are both client.${first}`, id);
      }
    } else if (held !== undefined && !(held instanceof Map))
      throw invalid(`it and ${held.id} are both client.${first}`, id);
    else if (held?.has(verb) === true)
      throw invalid(`it and ${held.get(verb)?.id} are both client.${first}.${verb}`, id);
    const member: Method = { id, lines: [] };
    if (verb === undefined) members.set(first, member);
    else if (held instanceof Map) held.set(verb, member);
    else members.set(first, new Map([[verb, member]]));

    const Name = typeName(id);
    claim(`${Name}Input`, `the input of ${id}`, id);
    claim(`${Name}Code`, `the codes of ${id}`, id);

    const answer = answerOf(operation, components);
    const event =
      answer.event === undefined ? undefined : print(answer.event, "its events", answers).text;
    const data = print(answer.data, "its data", answers).text;
    declareNamed(answers);
    return { operation, Name, name: verb ?? first, member, event, data };
  });

  // a type that names one with a form of its own has one too
  for (let grew = true; grew;) {
    grew = false;
    for (const [name, named] of names)
      if (!apart.has(name) && named.some((other) => apart.has(other))) {
        apart.add(name);
        grew = true;
      }
  }

  const operations = answered.map(({ operation, Name, name, member, event, data }) => {
    const { id, method, path, object } = operation;
    current = id;
    const document = objectIn(documents.get(id));

    const input = inputOf(operation);
    const args = Object.keys(input.properties);
    // a destructive operation previews without `commit` and is carried out only with the digest of a preview
    const committed =
      object["x-atip-effect"] === "destructive" &&
      args.includes("commit") &&
      args.includes("planDigest");
    const { commit: _commit, planDigest, ...others } = input.properties;
    const properties = committed ? others : input.properties;
    const required = committed
      ? input.required.filter((name) => name !== "commit" && name !== "planDigest")
      : input.required;
    let inputType = "";
    if (!committed || Object.keys(properties).length > 0) {
      const schema = { ...input.schema, type: "object", properties, required };
      const printed = print(schema, "its input", inputs);
      inputType = committed && printed.level === 0 ? `(${printed.text})` : printed.text;
    }
    if (committed) {
      const digest = print(planDigest ?? {}, "its planDigest", inputs).text;
      // an operation that remembers the plan it showed takes a commit without the digest (ATIP-0041 1.6)
      const given =
        document["planMemory"] === undefined ? `: ${digest}` : `?: ${digest} | undefined`;
      const union = `{ readonly commit?: false | undefined; readonly planDigest?: undefined } | { readonly commit: true; readonly planDigest${given} }`;
      inputType = inputType === "" ? union : `${inputType} & (${union})`;
    }
    declareNamed(inputs);

    // the implied codes of ATIP-0022 5.2, but for the two that exist only on the CLI
    const implied = impliedCodes(
      document,
      args.map((name) => ({ name })),
    ).filter((code) => code !== "INPUT_CONFLICT" && code !== "BATCH_INCOMPLETE");
    const codes = [...new Set([...(stringsIn(document["errors"]) ?? []), ...implied])].sort(
      Order.String,
    );

    const summary = at(object, "summary");
    const result =
      event === undefined
        ? `Answer<${data}, ${Name}Code>`
        : `StreamAnswer<${event}, ${data}, ${Name}Code>`;
    const signature = `(input${required.length > 0 ? "" : "?"}: ${Name}Input, options?: CallOptions): Promise<${result}>;`;
    if (typeof summary === "string" && summary !== "")
      member.lines.push(
        `/** ${summary.replace(/[\r\n\u2028\u2029]+/g, " ").replaceAll("*/", "*\\/")} */`,
      );
    member.lines.push(`${name}${signature}`);

    const repeatable =
      object["x-atip-effect"] === "read" || object["x-atip-idempotency"] === "replay-safe";
    // the majors its answers may have (ATIP-0001 1.7): those of its outputs, `1` where none says one; `schema` answers
    // the minor of the contract
    const outputs = document["outputs"];
    const versions = (Array.isArray(outputs) ? outputs : []).map((output) =>
      parseInt(String(objectIn(output)["schemaVersion"] ?? "1.0"), 10),
    );
    const majors = id === "schema" ? [2] : [...new Set(versions.length > 0 ? versions : [1])];
    return {
      id,
      inputType: `export type ${Name}Input = ${inputType};`,
      codeType: `export type ${Name}Code = ${codes.map((code) => JSON.stringify(code)).join(" | ")};`,
      row: `${JSON.stringify(id)}: [${JSON.stringify(method)}, ${JSON.stringify(path)}, ${repeatable ? 1 : 0}, ${event === undefined ? 0 : 1}`,
      codes,
      majors,
      stream: event !== undefined,
    };
  });

  const imports = [
    ...(operations.some(({ stream }) => !stream) ? ["type Answer"] : []),
    ...(operations.length > 0 ? ["type CallOptions"] : []),
    "type ClientOptions",
    "connect",
    ...(usesJson ? ["type Json"] : []),
    "type Row",
    ...(operations.some(({ stream }) => stream) ? ["type StreamAnswer"] : []),
    ...(usesUnlisted ? ["type Unlisted"] : []),
  ];
  // the names of the declarations of a block are distinct, and `export type ` starts each: text order is name order
  for (const block of blocks.values()) block.sort(Order.String);
  for (const { id, inputType, codeType } of operations) {
    addDeclaration(id, inputType);
    addDeclaration(id, codeType);
  }

  const client = [...members].sort(byName).flatMap(([name, entry]) => {
    if (!(entry instanceof Map)) return entry.lines.map((line) => `  ${line}`);
    return [
      `  readonly ${name}: {`,
      ...[...entry].sort(byName).flatMap(([, method]) => method.lines.map((line) => `    ${line}`)),
      "  };",
    ];
  });
  const codeNames = [...new Set(operations.flatMap(({ codes }) => codes))].sort(Order.String);
  const indexes = new Map(codeNames.map((code, index) => [code, index]));
  const rows = operations.map(
    ({ row, codes, majors }) =>
      `  ${row}, [${codes.map((code) => indexes.get(code)).join(", ")}], [${majors.join(", ")}]],`,
  );

  return `${[
    "// Generated by atip-client from an atip/2 catalog. Do not edit: generate it again.",
    `import { ${imports.join(", ")} } from "@monotide/atip/client";`,
    ...[...blocks.keys()]
      .sort(Order.String)
      .map((owner) => [`// ${owner === "" ? "shared" : owner}`, ...(blocks.get(owner) ?? [])])
      .map((lines) => lines.join("\n")),
    ["export interface Client {", ...client, "}"].join("\n"),
    ["const ROWS: Readonly<Record<string, Row>> = {", ...rows, "};"].join("\n"),
    `const NAMES: ReadonlyArray<string> = ${JSON.stringify(codeNames)};`,
    "export const createClient = (options: ClientOptions): Client =>\n  connect<Client>(options, ROWS, NAMES);",
  ].join("\n\n")}\n`;
};

/**
 * The text of the decoders of `catalog`: an Effect schema of each type an answer has and `decode`, which `createClient`
 * takes. It refuses a `$ref` that leads nowhere and a schema it cannot print as one.
 */
export const decoderSource = (catalog: SavedCatalog): string => {
  const { listed, components } = checked(catalog);
  return decoderModule(
    listed.map((operation) => ({ id: operation.id, ...answerOf(operation, components) })),
    components,
    invalid,
  );
};
