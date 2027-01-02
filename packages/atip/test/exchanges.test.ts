/**
 * Every recorded exchange of examples/{cli,http,mcp} replayed against `acme` through the package's adapters, once with
 * zod schemas (test/acme.ts) and once with Effect Schema (test/acme-effect.ts): the same exit and stdout, the same
 * status, headers and body, the same JSON-RPC response and progress notifications. Each session file starts from a
 * fresh tool; `SETUPS` changes acme's world between two requests where the recording's world changed. A session with
 * `catalog` talks to acme with those documents replaced (examples/README.md): the tool is built with the replaced
 * operations and collections, and answers each replaced document as recorded. Documents compare as JSON, member order
 * aside. The Effect acme publishes some output schemas otherwise than the recording; its answers are compared without
 * the output schemas, which test/catalog.test.ts compares with their differences named.
 */
import { Effect } from "effect";
import { describe, expect, test } from "bun:test";
import { readdirSync, readFileSync } from "node:fs";
import { Schema } from "effect";
import { z } from "zod";
import {
  type AnyOperation,
  type CollectionSpec,
  defineCollection,
  defineOperation,
  fetchHandler,
  toWebHandler,
  mcpHandler,
  type QueryRegistry,
  renderCliStep,
  renderHttpStep,
  renderMcpStep,
  runCli,
  type StepLike,
  type Tool,
} from "../src/index.ts";
import { reserved as effectReserved } from "../src/effect.ts";
import { isJsonObject, type JsonObject, sortedJson } from "../src/json.ts";
import { inputNames } from "../src/adapters.ts";
import { reserved as zodReserved } from "../src/zod.ts";

/** A `--input=<json>` word with its members in key order; any other word as it is. */
function inputWordAsJson(word: string): string {
  if (!word.startsWith("--input=")) return word;
  const sorted = (value: unknown): unknown =>
    Array.isArray(value)
      ? value.map(sorted)
      : value !== null && typeof value === "object"
        ? Object.fromEntries(
            Object.entries(value)
              .toSorted(([a], [b]) => (a < b ? -1 : 1))
              .map(([k, v]) => [k, sorted(v)]),
          )
        : value;
  try {
    return `--input=${JSON.stringify(sorted(JSON.parse(word.slice("--input=".length))))}`;
  } catch {
    return word;
  }
}
import { type AcmeWorld, newWorld, operations as zodOperations } from "./acme.ts";
import { ACME_COLLECTIONS, acmeTool, IdempotencyKeyRequired } from "./acme-common.ts";
import { operations as effectOperations } from "./acme-effect.ts";
import { acmeSchemas } from "./acme-schemas.ts";
import { noFile, plain, told } from "./support.ts";

const EXAMPLES = new URL("../../../examples/", import.meta.url);
/** The domain of `idempotencyKey` (ATIP-0019 4.1). */
const KEY_PATTERN = /^[!-~]{1,255}$/u;

interface Exchange {
  readonly request: JsonObject;
  readonly response: JsonObject;
  readonly notifications?: ReadonlyArray<JsonObject>;
  /** The request is the rendering of `meta.next[next]` (or the hint) of the answer of exchange `exchange`. */
  readonly from?: { readonly exchange: number; readonly next?: number; readonly hint?: boolean };
}
/** The documents a session replaces in acme's catalog (examples/README.md). */
interface Substitution {
  readonly operations?: ReadonlyArray<JsonObject>;
  readonly collections?: ReadonlyArray<JsonObject>;
  readonly schemas?: ReadonlyArray<JsonObject>;
}
interface Session {
  readonly binding: "cli" | "http" | "mcp";
  readonly base?: string;
  readonly transport?: string;
  /** The `Authorization` values the deployment accepts and the operations open to a request without a caller. */
  readonly authentication?: {
    readonly credentials: ReadonlyArray<string>;
    readonly open: ReadonlyArray<string>;
  };
  readonly catalog?: Substitution;
  readonly exchanges: ReadonlyArray<Exchange>;
}

/** The world changes a recording made between two of its requests: `<binding>/<file>#<exchange>`. */
const SETUPS: Readonly<Record<string, (world: AcmeWorld) => void>> = {
  // the second batch: member 7 untagged again, member 8 gone
  "cli/batch.json#1": (world) => {
    world.tagged.clear();
    world.tagged.set("7", []);
  },
  // the worker ends d-7f3a between the two looks at its task
  "mcp/tasks.json#2": (world) => {
    world.deployEnded = true;
  },
  // the deploy store does not answer for d-7f3a, then answers again; the caller may not see d-1
  "mcp/tasks-lookup.json#0": (world) => {
    world.deployStore = "down";
    world.deniedDeploys.add("d-1");
  },
  "mcp/tasks-lookup.json#2": (world) => {
    world.deployStore = "up";
  },
  // build emits resumable event ids (`examples/http/stream-resumable.json`)
  "http/stream-resumable.json#0": (world) => {
    world.streamEventIds = true;
  },
};

/**
 * How each library's acme adds a reserved argument to an operation's input; `key` is the help of an `idempotencyKey`
 * the operation requires, declared in full.
 */
const LIBRARIES = {
  zod: {
    operations: zodOperations,
    extend: (input: unknown, names: ReadonlyArray<string>, key: string | undefined) =>
      (input as z.ZodObject).extend({
        ...Object.fromEntries(
          names.map((name) => [
            name,
            name === "id"
              ? zodReserved.id.optional()
              : zodReserved[name as keyof typeof zodReserved],
          ]),
        ),
        ...(key === undefined
          ? {}
          : { idempotencyKey: z.string().regex(KEY_PATTERN).meta({ description: key }) }),
      }),
  },
  "Effect Schema": {
    operations: effectOperations,
    extend: (input: unknown, names: ReadonlyArray<string>, key: string | undefined) =>
      Schema.Struct({
        ...(input as Schema.Struct<Schema.Struct.Fields>).fields,
        ...Object.fromEntries(
          names.map((name) => [
            name,
            name === "id"
              ? Schema.optionalKey(effectReserved.id)
              : effectReserved[name as keyof typeof effectReserved],
          ]),
        ),
        ...(key === undefined
          ? {}
          : {
              idempotencyKey: Schema.String.check(Schema.isPattern(KEY_PATTERN)).annotate({
                description: key,
              }),
            }),
      }),
  },
} as const;

const refName = (ref: string): string => ref.replace("#/schemas/", "");

/**
 * acme with a session's documents in place of its own (examples/README.md): an operation document gives the
 * operation's `async`, `idempotency`, `examples`, `errors` (acme's codes), the reserved arguments it adds and whether
 * it requires its `idempotencyKey`; a `schemas` document gives its output schemas as JSON Schema; a collection document gives the
 * collection. What no document can say, how a replaced operation behaves, is acme's world (`SETUPS`).
 */
const substituted = (
  library: keyof typeof LIBRARIES,
  world: AcmeWorld,
  catalog: Substitution | undefined,
): Tool => {
  const { operations, extend } = LIBRARIES[library];
  const own = operations(world) as unknown as ReadonlyArray<AnyOperation>;
  if (catalog === undefined) return acmeTool(own);
  const codes = new Map(
    [
      IdempotencyKeyRequired,
      ...own.flatMap((operation) => [
        ...(operation.spec.errors ?? []),
        ...(operation.spec.reconciliation === undefined
          ? []
          : [operation.spec.reconciliation.error]),
      ]),
    ].map((error) => [error.code, error]),
  );
  const replaced = own.map((operation) => {
    const id = operation.spec.operation;
    const document = catalog.operations?.find((candidate) => candidate["operation"] === id);
    const schemas = catalog.schemas?.find((candidate) => candidate["operation"] === id)?.[
      "schemas"
    ] as Record<string, JsonObject> | undefined;
    if (document === undefined && schemas === undefined) return operation;
    let spec: Record<string, unknown> = { ...operation.spec };
    if (document !== undefined) {
      const listed =
        (document["arguments"] as ReadonlyArray<JsonObject | string> | undefined) ?? [];
      const names = listed.map((argument) =>
        typeof argument === "string" ? argument : (argument["name"] as string),
      );
      const added = names.filter((name) => !inputNames(operation.spec.input).includes(name));
      const key = listed
        .filter((argument) => typeof argument !== "string")
        .find((argument) => argument["name"] === "idempotencyKey" && argument["required"] === true);
      const { async: _async, ...rest } = spec;
      spec = {
        ...rest,
        ...(document["async"] === undefined ? {} : { async: document["async"] }),
        idempotency: document["idempotency"],
        examples: document["examples"],
        errors: ((document["errors"] as ReadonlyArray<string> | undefined) ?? []).map((code) => {
          const error = codes.get(code);
          if (error === undefined) throw new Error(`acme defines no error ${code}`);
          return error;
        }),
        input:
          added.length === 0 && key === undefined
            ? operation.spec.input
            : extend(operation.spec.input, added, key?.["help"] as string | undefined),
      };
    }
    if (schemas !== undefined) {
      const outputs = (spec["outputs"] as ReadonlyArray<{ readonly name: string }>).map((output) =>
        schemas[output.name] === undefined ? output : { ...output, schema: schemas[output.name] },
      );
      const named = Object.fromEntries(
        Object.entries(schemas).filter(
          ([name]) =>
            name !== "Input" &&
            name !== "Include" &&
            !name.startsWith("Where") &&
            !outputs.some((output) => output.name === name),
        ),
      );
      spec = { ...spec, outputs, schemas: named };
    }
    return defineOperation(spec as never, operation.handler as never) as AnyOperation;
  });
  const collections = ACME_COLLECTIONS.map((collection) => {
    if ("builtin" in collection) return collection;
    const document = catalog.collections?.find(
      (candidate) => candidate["collection"] === collection.spec.collection,
    );
    if (document === undefined) return collection;
    const spec: CollectionSpec = {
      collection: document["collection"] as string,
      summary: document["summary"] as string,
      ...(document["parent"] === undefined ? {} : { parent: document["parent"] as string }),
      ...(document["singleton"] === true ? { singleton: true as const } : {}),
      ...(document["item"] === undefined ? {} : { item: refName(document["item"] as string) }),
      ...(document["query"] === undefined
        ? {}
        : { query: document["query"] as unknown as QueryRegistry }),
    };
    return defineCollection(spec);
  });
  return acmeTool(replaced, undefined, collections);
};

/** Whether `tool` answers every document a session replaced as the session has it (the replaced catalog is judged too). */
const answersSubstitution = async (tool: Tool, catalog: Substitution, where: string) => {
  const selectors: ReadonlyArray<
    readonly [ReadonlyArray<JsonObject> | undefined, (document: JsonObject) => JsonObject]
  > = [
    [catalog.operations, (document) => ({ operation: document["operation"] as string })],
    [catalog.collections, (document) => ({ collection: document["collection"] as string })],
    [
      catalog.schemas,
      (document) => ({ operation: document["operation"] as string, schemas: true }),
    ],
  ];
  for (const [documents, selector] of selectors)
    for (const document of documents ?? []) {
      const answer = await Effect.runPromise(
        tool.handle("cli", {
          operation: "schema",
          arguments: selector(document),
        }),
      );
      same(
        answer.kind === "envelope" ? answer.envelope["data"] : undefined,
        document,
        `${where} replaced ${sortedJson(selector(document))}`,
      );
    }
};

/**
 * A JSON-RPC message as the binding fixes it: an `error` by its `code`, and by its `data` when the recording has one.
 * The spec fixes no `message` text of a JSON-RPC error, so a recorded message is an example of one and is not compared;
 * the `error.message` of an atip envelope inside a result is compared like the rest of the envelope.
 */
const rpcFixed = (actual: unknown, recorded: unknown): readonly [unknown, unknown] => {
  if (
    !isJsonObject(actual) ||
    !isJsonObject(recorded) ||
    !isJsonObject(actual["error"]) ||
    !isJsonObject(recorded["error"])
  )
    return [actual, recorded];
  const fixed = (message: JsonObject, data: boolean) => {
    const error = message["error"] as JsonObject;
    return {
      ...message,
      error: { code: error["code"] as number, ...(data ? { data: error["data"] ?? null } : {}) },
    };
  };
  const data = recorded["error"]["data"] !== undefined;
  return [fixed(actual, data), fixed(recorded, data)];
};

const sessions = (binding: string): ReadonlyArray<string> =>
  readdirSync(new URL(`${binding}/`, EXAMPLES))
    .filter((name) => name.endsWith(".json") && !name.startsWith("input-"))
    .toSorted();

const read = (binding: string, name: string): Session =>
  JSON.parse(readFileSync(new URL(`${binding}/${name}`, EXAMPLES), "utf8")) as Session;

const captureIo = () => {
  let out = "";
  return {
    io: {
      env: {},
      stdinIsTty: false,
      readStdin: Effect.sync(() => new Uint8Array()),
      readFile: noFile,
      stdout: told((chunk: string | Uint8Array) => {
        out += typeof chunk === "string" ? chunk : new TextDecoder().decode(chunk);
      }),
      stderr: () => Effect.void,
    },
    stdout: () => out,
  };
};

const same = (
  actual: unknown,
  expected: unknown,
  where: string,
  view: (document: unknown) => unknown = (document) => document,
) => expect(sortedJson(view(actual)), where).toBe(sortedJson(view(expected)));

/**
 * A document without acme's output schemas, wherever an answer carries them: the named schemas of a `schemas` answer
 * (all but `Input`) and the operations' components of the OpenAPI document.
 */
const withoutOutputSchemas = (document: unknown): unknown => {
  if (Array.isArray(document)) return document.map(withoutOutputSchemas);
  if (typeof document !== "object" || document === null) return document;
  const out: Record<string, unknown> = Object.fromEntries(
    Object.entries(document).map(([key, value]) => [key, withoutOutputSchemas(value)]),
  );
  const operation = out["operation"];
  const schemas = out["schemas"];
  if (
    out["kind"] === "schemas" &&
    typeof operation === "string" &&
    typeof schemas === "object" &&
    schemas !== null
  )
    out["schemas"] = Object.fromEntries(
      Object.entries(schemas).filter(([name]) => acmeSchemas[operation]?.[name] === undefined),
    );
  if (out["openapi"] !== undefined) {
    const components = out["components"] as { schemas: Record<string, unknown> };
    out["components"] = {
      ...components,
      schemas: Object.fromEntries(
        Object.entries(components.schemas).filter(([key]) => {
          // `<operation id>.<schema name>`: the operation id may hold a dot, the schema name does not
          const dot = key.lastIndexOf(".");
          return acmeSchemas[key.slice(0, dot)]?.[key.slice(dot + 1)] === undefined;
        }),
      ),
    };
  }
  return out;
};

/** An envelope without the `x-` members of its `meta`: the deployment's own (a request id), which no tool is asked to reproduce. */
const withoutExtensions = (envelope: unknown): unknown => {
  if (
    typeof envelope !== "object" ||
    envelope === null ||
    !("meta" in envelope) ||
    typeof envelope.meta !== "object" ||
    envelope.meta === null
  )
    return envelope;
  return {
    ...envelope,
    meta: Object.fromEntries(
      Object.entries(envelope.meta).filter(([name]) => !name.startsWith("x-")),
    ),
  };
};

/** The events of a server-sent stream: each `event:` name and its `data:` line parsed; any other line kept as it is. */
const events = (text: string): ReadonlyArray<unknown> =>
  text
    .split("\n\n")
    .filter((block) => block !== "")
    .map((block) =>
      block
        .split("\n")
        .map((line) =>
          line.startsWith("data: ") ? { data: JSON.parse(line.slice(6)) as unknown } : line,
        ),
    );

/** A JSON-RPC message with the JSON text it carries (a result's text block, a progress message) parsed. */
const parsedMcp = (message: unknown): unknown =>
  JSON.parse(JSON.stringify(message), (key, value: unknown) =>
    (key === "text" || key === "message") && typeof value === "string" && /^[{[]/.test(value)
      ? (JSON.parse(value) as unknown)
      : value,
  );

for (const [library, view] of [
  ["zod", (document: unknown) => document],
  ["Effect Schema", withoutOutputSchemas],
] as const)
  for (const binding of ["cli", "http", "mcp"] as const)
    describe(`${library}: examples/${binding}`, () => {
      for (const name of sessions(binding))
        test(name, async () => {
          const session = read(binding, name);
          const world = newWorld();
          const tool = substituted(library, world, session.catalog);
          if (session.catalog !== undefined)
            await answersSubstitution(tool, session.catalog, `${binding}/${name}`);
          const fetch = toWebHandler(
            fetchHandler(tool, {
              base: session.base ?? "",
              challenge: 'Bearer realm="acme"',
              // the recordings' deployment tags every discovery answer with the surface version
              cache: { maxAge: 60, etag: () => 'W/"v1"' },
              open: session.authentication?.open ?? [],
              authenticate: plain((request) => {
                const credential = request.headers.get("authorization");
                if (credential === null)
                  return {
                    missing: { message: "the request has no credential", reason: "MISSING" },
                  };
                if (credential === "Bearer used-token")
                  return {
                    refused: {
                      message: "the credential was already used",
                      reason: "REPLAYED",
                      hint: { text: "obtain a new token and do not resend a used one" },
                    },
                  };
                return (session.authentication?.credentials ?? []).includes(credential)
                  ? { caller: "example" }
                  : {
                      refused: {
                        message: "the credential has expired",
                        reason: "EXPIRED",
                        hint: { text: "obtain a new token" },
                      },
                    };
              }),
            }),
          );
          // the recordings' deployment keeps a task for a day and asks for a poll every two seconds
          const mcp = mcpHandler(tool, {
            stdio: session.transport === "stdio",
            tasks: { ttlMs: 86_400_000, pollIntervalMs: 2000 },
          });
          for (const [index, exchange] of session.exchanges.entries()) {
            SETUPS[`${binding}/${name}#${index}`]?.(world);
            const where = `${binding}/${name} exchange ${index}`;
            const { request, response } = exchange;
            if (exchange.from !== undefined) {
              // the request a caller makes by following the step (ATIP-0034 Table T9, ATIP-0037 Table T9, ATIP-0040 Table T9): the package's renderer gives the same
              const source = session.exchanges[exchange.from.exchange]?.response ?? {};
              const envelope = (binding === "cli"
                ? (source["stdout"] as ReadonlyArray<JsonObject>).at(-1)
                : binding === "http"
                  ? source["body"]
                  : (source["result"] as JsonObject)["structuredContent"]) as unknown as {
                meta: { next?: ReadonlyArray<StepLike> };
                error?: { hint?: StepLike };
              };
              const step = (
                exchange.from.hint
                  ? envelope.error?.hint
                  : envelope.meta.next?.[exchange.from.next ?? 0]
              ) as StepLike;
              const rendered =
                binding === "cli"
                  ? renderCliStep(tool.catalog("cli"), step)
                  : binding === "http"
                    ? (({ method, path, body }) => ({ method, path, body: body ?? {} }))(
                        renderHttpStep(tool.catalog("http"), step, session.base ?? ""),
                      )
                    : renderMcpStep(tool.catalog("mcp", session.transport === "stdio"), step);
              const actual =
                binding === "cli"
                  ? request["argv"]
                  : binding === "http"
                    ? {
                        method: request["method"],
                        path: request["path"],
                        body: request["body"] ?? {},
                      }
                    : {
                        name: (request["params"] as JsonObject)["name"],
                        arguments: (request["params"] as JsonObject)["arguments"],
                      };
              // the members inside a CLI `--input=<json>` word carry no meaning (ATIP-0034 4): the word is compared as parsed JSON
              const asJson = (value: unknown) =>
                binding === "cli" ? (value as ReadonlyArray<string>).map(inputWordAsJson) : value;
              same(asJson(rendered), asJson(actual), `${where} rendering of the step it follows`);
            }
            if (binding === "cli") {
              const capture = captureIo();
              const exit = await Effect.runPromise(
                runCli(tool, request["argv"] as ReadonlyArray<string>, capture.io),
              );
              const lines = capture
                .stdout()
                .split("\n")
                .filter((line) => line !== "");
              for (const line of lines) expect(line, where).toBe(JSON.stringify(JSON.parse(line)));
              same(
                lines.map((line) => JSON.parse(line)),
                response["stdout"],
                where,
                view,
              );
              expect(exit, where).toBe(response["exit"] as number);
            } else if (binding === "http") {
              const method = request["method"] as string;
              const body = request["body"];
              const sent =
                body === undefined
                  ? undefined
                  : typeof body === "string"
                    ? body
                    : JSON.stringify(body);
              // a GET or HEAD cannot carry a body in a constructed Request: its declared length stands for the body it sent
              const bodiless = method === "GET" || method === "HEAD";
              const payload = bodiless ? undefined : sent;
              const written = (request["headers"] ?? {}) as Record<string, string>;
              // an example that states no length sends its body chunked; a constructed Request states nothing itself
              const headers = {
                ...(bodiless && sent !== undefined
                  ? { "content-length": String(new TextEncoder().encode(sent).length) }
                  : {}),
                ...(payload === undefined || "content-length" in written
                  ? {}
                  : { "transfer-encoding": "chunked" }),
                ...written,
              };
              const answer = await fetch(
                new Request(`https://acme.example${request["path"] as string}`, {
                  method,
                  headers,
                  ...(payload === undefined ? {} : { body: payload }),
                }),
              );
              expect(answer.status, where).toBe(response["status"] as number);
              for (const [header, value] of Object.entries(
                (response["headers"] ?? {}) as Record<string, string>,
              ))
                expect(answer.headers.get(header), `${where} header ${header}`).toBe(value);
              const text = await answer.text();
              if (answer.headers.get("content-type") === "text/event-stream")
                same(events(text), events(response["body"] as string), where);
              else {
                if (method === "HEAD" || response["body"] === undefined)
                  expect(text, where).toBe("");
                else {
                  expect(text, where).toBe(JSON.stringify(JSON.parse(text)));
                  same(
                    withoutExtensions(JSON.parse(text)),
                    withoutExtensions(response["body"]),
                    where,
                    view,
                  );
                }
              }
            } else {
              const notifications: Array<JsonObject> = [];
              const answer = await Effect.runPromise(
                mcp.handle(
                  request,
                  told((notification: JsonObject) => notifications.push(notification)),
                ),
              );
              const [actual, recorded] = rpcFixed(parsedMcp(answer), parsedMcp(response));
              same(actual, recorded, where, view);
              same(
                notifications.map(parsedMcp),
                (exchange.notifications ?? []).map(parsedMcp),
                `${where} notifications`,
              );
            }
          }
        });
    });
