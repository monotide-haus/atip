/**
 * The MCP binding (binding-mcp): three MCP tools named by effect, `read`, `write` and `destructive`, each taking
 * `{operation, arguments}` and serving only the operations of its effect; `tools/list` is those three, the same for
 * every ATIP tool, and discovery is `read` with `{"operation": "schema"}`. A call answers the envelope in
 * `structuredContent` and as compact JSON text, `isError` from `ok`; an operation called through another effect's tool
 * is refused with `INPUT_INVALID`, reason `WRONG_TOOL`. When the caller gives a `progressToken`, each stream event is
 * one `notifications/progress`. The JSON-RPC 2.0 framing is the few methods this needs in MCP `2026-07-28`, the one
 * revision the binding speaks: every request carries its protocol version and the client's capabilities in `_meta`
 * (a request without them, an `initialize` among them, is `-32602`; another version is `-32022`), and the server answers
 * `server/discover` (with the server's info in `_meta`), `tools/list` and `tools/call`, each result with
 * `resultType: "complete"`; at L2 also the Skills extension and the guides' resources, and the Tasks extension when an
 * operation accepts work. `serveStdio` runs it over newline-delimited stdin and stdout.
 */
import { Duration, Effect, Result, Stream } from "effect";
import * as McpSchema from "effect/ai/McpSchema";
import * as Yaml from "effect/encoding/Yaml";
import { type CatalogOperation, MCP_TOOLS, type McpTool } from "./catalog.ts";
import { conditionOf, type FailureDetails } from "./codes.ts";
import { type Envelope, failureEnvelope, failureOf, tooLarge, unresolved } from "./core.ts";
import { compact, isJsonObject, type Json, type JsonObject } from "./json.ts";
import { sha256Hex } from "./plan.ts";
import type { Tool } from "./tool.ts";

/** The MCP revision the binding speaks (ATIP-0012 1.1). */
const MCP_REVISION = "2026-07-28";
/** The `_meta` keys MCP requires on every request (ATIP-0012 2.1). */
const VERSION_KEY = "io.modelcontextprotocol/protocolVersion";
const CAPABILITIES_KEY = "io.modelcontextprotocol/clientCapabilities";
/** How long a client may keep `tools/list` and the `server/discover` result by default: as long as HTTP discovery. */
const DEFAULT_DISCOVERY_TTL_MS = Duration.toMillis(Duration.minutes(1));
/** How long a client may keep the guides of the Skills extension and their resources. */
const SKILLS_TTL_MS = Duration.toMillis(Duration.hours(1));
/** The Skills extension (ATIP-0053 1). */
const SKILLS = "io.modelcontextprotocol/skills";

/** The frontmatter of a guide's `SKILL.md` (ATIP-0053 1.1); a mapping of two strings always prints. */
const frontmatter = (name: string, description: string): string =>
  Result.getOrThrow(Yaml.stringify({ name, description }));

export interface McpHandlerOptions {
  /** The server shares the caller's file system (stdio): operations with a `path` argument are served (ATIP-0025 2.1). */
  readonly stdio?: boolean;
  /** The authenticated caller of the connection, when the transport has one. */
  readonly caller?: string;
  /**
   * The tool's own text for the server's `instructions`, put on the lines after the library's first one, which points at
   * `schema` (ATIP-0040 3.1). It is the tool's words, such as its most used operations, never text of a request or of
   * stored data (ATIP-0006).
   */
  readonly instructions?: string;
  /**
   * The one party that reads this connection's answers, when the embedder knows the connection has one (ATIP-0041 1.6):
   * with it, a commit may leave out the `planDigest` of a plan shown here. A shared connection or credential names none.
   */
  readonly session?: string;
  /**
   * With `session`: what this connection is shown of an operation that declares `planMemory` leaves `planDigest` out,
   * since its party commits without it (ATIP-0041 1.7). A digest the caller sends all the same still counts. Replicas
   * need one store of plans between them (the tool's `plans`, in memory by default): a commit that reaches a replica
   * without the party's note is refused, and the party has no digest to send instead.
   */
  readonly hidePlanDigest?: boolean;
  /**
   * How long a client may keep `tools/list` and the `server/discover` result, in milliseconds: the `ttlMs` of both
   * (ATIP-0012 3.1, ATIP-0040 4.1), an integer of at least 0, 60000 by default. A cached list must not outlive the catalog
   * it came from, so a deployment whose catalog changes under running clients takes no longer than it is willing to serve
   * a stale one.
   */
  readonly discoveryTtlMs?: number;
  /**
   * The deployment's settings of the tasks it reports (ATIP-0055 2.2): `ttlMs`, how long a task is kept from its
   * creation (`null`, the default: not stated), and `pollIntervalMs`, how often a client should poll (omitted unless set).
   *
   * A task is the work an `async` operation accepted, and `taskId` is its `meta.work.id`; `tasks/get`, `tasks/update`
   * and `tasks/cancel` ask the operation's monitor. A `taskId` names no operation, so the handler asks the catalog's
   * monitors in declared order, each once, and the first answer that carries `meta.work` with that id is the task. A
   * tool with more than one monitor therefore issues work ids that are unique across them. When no answer is the task,
   * the id is unknown (`-32602`) only if every monitor refused it as no work the caller may see (condition `NOT_FOUND`,
   * `EXPIRED` or `DENIED`, or `INVALID` on `/id`); any other answer means the server could not look (`-32603`).
   */
  readonly tasks?: { readonly ttlMs?: number | null; readonly pollIntervalMs?: number };
}

/** The Tasks extension (ATIP-0055 2). */
const TASKS = "io.modelcontextprotocol/tasks";
const SUBSCRIPTION_ID = "io.modelcontextprotocol/subscriptionId";
/** The JSON-RPC error of a task method called by a client without the Tasks extension (ATIP-0055 2.4). */
const MISSING_REQUIRED_CLIENT_CAPABILITY = -32021;

/** A JSON-RPC message the server sends: a response, or a notification before it. */
export type JsonRpcMessage = JsonObject;

export interface McpHandler {
  /**
   * Answers one JSON-RPC message (a parsed object, or the text of one): the response, or `undefined` for a notification.
   * `notify` receives the `notifications/progress` of a stream before the response. `delivery.callIdentity` is an identity
   * of this `tools/call` that is never used again, when the embedder has one of its own (not the JSON-RPC `id`, and
   * nothing the request says): for a tool whose MCP server gives idempotency keys, the same call delivered twice then
   * runs once (ATIP-0043 1 step 9).
   */
  handle(
    message: unknown,
    notify?: (notification: JsonRpcMessage) => void,
    delivery?: { readonly callIdentity?: string },
  ): Promise<JsonRpcMessage | undefined>;
  /** Serves newline-delimited JSON-RPC on a readable and a writer (MCP stdio transport). */
  serveStdio(
    input: AsyncIterable<Uint8Array | string>,
    write: (line: string) => void,
  ): Promise<void>;
}

const rpcError = (id: Json, code: number, message: string, data?: Json): JsonRpcMessage => ({
  jsonrpc: "2.0",
  id,
  error: { code, message, ...(data === undefined ? {} : { data }) },
});

/** The MCP server of a tool. */
export const mcpHandler = (tool: Tool, options: McpHandlerOptions = {}): McpHandler => {
  const stdio = options.stdio ?? false;
  const ttlMs = options.tasks?.ttlMs ?? null;
  const pollIntervalMs = options.tasks?.pollIntervalMs;
  const discoveryTtlMs = options.discoveryTtlMs ?? DEFAULT_DISCOVERY_TTL_MS;
  if (!(Number.isInteger(discoveryTtlMs) && discoveryTtlMs >= 0))
    throw new Error(`discoveryTtlMs ${discoveryTtlMs} is an integer of at least 0`);
  if (ttlMs !== null && !(Number.isInteger(ttlMs) && ttlMs >= 0))
    throw new Error(`tasks.ttlMs ${ttlMs} is null or an integer of at least 0`);
  if (pollIntervalMs !== undefined && !(Number.isInteger(pollIntervalMs) && pollIntervalMs > 0))
    throw new Error(`tasks.pollIntervalMs ${pollIntervalMs} is a positive integer`);
  const catalog = tool.catalog("mcp", stdio);
  const level = catalog.level;
  const pointer = `${tool.name}: call the tool \`read\` with {"operation":"schema"} to find operations, their arguments and errors${
    level === "L2"
      ? `; the guides are \`read\` with {"operation":"skills.list"} and {"operation":"skills.get"}`
      : ""
  }. Every answer is one envelope in structuredContent.`;
  const instructions =
    options.instructions === undefined ? pointer : `${pointer}\n${options.instructions}`;
  /** The monitors of the catalog's `async` operations, in declared order: a task is the work one of them reports (ATIP-0055 2). */
  const monitors = [
    ...new Set(
      [...catalog.operations.values()].flatMap((operation) => {
        const monitor = (operation.document["async"] as JsonObject | undefined)?.["monitor"];
        return typeof monitor === "string" ? [monitor] : [];
      }),
    ),
  ];
  /** What the server offers (ATIP-0012 3.1, ATIP-0053 2.1, ATIP-0055 3.1): the three tools, which never change; at L2 the guides as skills and
   * resources, and the Tasks extension when an operation accepts work. */
  const l2 = level === "L2";
  const tasksOffered = l2 && monitors.length > 0;
  const capabilities = {
    tools: {},
    ...(l2
      ? { resources: {}, extensions: { [SKILLS]: {}, ...(tasksOffered ? { [TASKS]: {} } : {}) } }
      : {}),
  } satisfies typeof McpSchema.ServerCapabilities.Encoded;
  /** The files of each guide (ATIP-0053 1): its `SKILL.md`, and its full material when it has some. */
  const files = catalog.guides.flatMap((guide) => [
    {
      uri: `skill://${guide.id}/SKILL.md`,
      name: guide.id,
      description: guide.description,
      text: `---\n${frontmatter(guide.id, guide.description)}---\n\n${guide.text}`,
    },
    ...(guide.full === undefined
      ? []
      : [
          {
            uri: `skill://${guide.id}/references/full.md`,
            name: `${guide.id}-full`,
            description: `The full material of ${guide.id}`,
            text: guide.full,
          },
        ]),
  ]);
  /** One skill per guide, in catalog order, with its static resource manifest. */
  const skills = catalog.guides.map((guide) => ({
    uri: `skill://${guide.id}`,
    frontmatter: { name: guide.id, description: guide.description },
    resources: files
      .filter((file) => file.uri.startsWith(`skill://${guide.id}/`))
      .map((file) => {
        const bytes = new TextEncoder().encode(file.text);
        return { uri: file.uri, digest: `sha256:${sha256Hex(bytes)}`, size: bytes.length };
      }),
  })) satisfies ReadonlyArray<typeof McpSchema.Skill.Encoded>;
  const cached = { ttlMs: SKILLS_TTL_MS, cacheScope: "public" };
  /** A method of the Skills extension or of resources (ATIP-0053 1.1 steps 4 and 5). */
  const skillMethod = (id: Json, method: string, params: JsonObject): JsonRpcMessage => {
    switch (method) {
      case "skills/list":
        return answer(id, { skills, ...cached });
      case "skills/get": {
        const skill = skills.find((entry) => entry.uri === params["uri"]);
        return skill === undefined
          ? rpcError(id, McpSchema.INVALID_PARAMS_ERROR_CODE, "Invalid params: unknown skill")
          : answer(id, { ...skill, ...cached });
      }
      case "resources/list":
        return answer(id, {
          resources: files.map(({ uri, name, description }) => ({
            uri,
            name,
            description,
            mimeType: "text/markdown",
          })) satisfies ReadonlyArray<typeof McpSchema.Resource.Encoded>,
          ...cached,
        });
      case "resources/templates/list":
        return answer(id, { resourceTemplates: [] });
      default: {
        const file = files.find((entry) => entry.uri === params["uri"]);
        return file === undefined
          ? rpcError(id, McpSchema.INVALID_PARAMS_ERROR_CODE, "Invalid params: unknown resource")
          : answer(id, {
              contents: [{ uri: file.uri, mimeType: "text/markdown", text: file.text }],
            });
      }
    }
  };
  const context = {
    stdio,
    ...(options.caller === undefined ? {} : { caller: options.caller }),
    ...(options.session === undefined ? {} : { session: options.session }),
    ...(options.hidePlanDigest === true && options.session ? { planDigestHidden: true } : {}),
  };
  const settings = { ttlMs, ...(pollIntervalMs === undefined ? {} : { pollIntervalMs }) };
  /** The task members `meta.work` gives (ATIP-0055 2.2). */
  const taskOf = (work: JsonObject, status: string): JsonObject => ({
    taskId: work["id"] as string,
    status,
    createdAt: work["createdAt"] as string,
    lastUpdatedAt: work["updatedAt"] as string,
    ...settings,
  });
  /**
   * Whether a monitor's refusal says the id is no work the caller may see (ATIP-0055 2.4): condition `NOT_FOUND`,
   * `EXPIRED` or `DENIED`, or `INVALID` with `field` `/id`.
   */
  const notMine = (envelope: Envelope): boolean => {
    const error = envelope["error"];
    if (!isJsonObject(error) || error["refused"] !== true) return false;
    const condition = conditionOf(error["code"] as string);
    return (
      condition === "NOT_FOUND" ||
      condition === "EXPIRED" ||
      condition === "DENIED" ||
      (condition === "INVALID" && error["field"] === "/id")
    );
  };
  type Lookup =
    | { readonly kind: "task"; readonly monitor: string; readonly work: JsonObject }
    | { readonly kind: "unknown" }
    | { readonly kind: "unreachable"; readonly envelope?: Envelope };
  /**
   * The task `taskId` names: the first monitor, in declared order, whose answer without waiting carries `meta.work` with
   * that id. When none does, the id is unknown only if every monitor said it is no work of its; any other failure means
   * the server could not look (ATIP-0055 2.4).
   */
  const lookup = async (taskId: Json | undefined): Promise<Lookup> => {
    if (typeof taskId !== "string") return { kind: "unknown" };
    let unreachable: Lookup | undefined;
    for (const monitor of monitors) {
      const answered = await tool.handle(
        "mcp",
        { operation: monitor, arguments: { id: taskId } },
        context,
      );
      if (answered.kind !== "envelope") {
        unreachable ??= { kind: "unreachable" };
        continue;
      }
      const meta = answered.envelope["meta"];
      const work = isJsonObject(meta) ? meta["work"] : undefined;
      if (isJsonObject(work) && work["id"] === taskId) return { kind: "task", monitor, work };
      if (!notMine(answered.envelope))
        unreachable ??= { kind: "unreachable", envelope: answered.envelope };
    }
    return unreachable ?? { kind: "unknown" };
  };
  /** A task method (ATIP-0055 2.4), for a client that declared the Tasks extension. */
  const taskMethod = async (
    id: Json,
    method: string,
    params: JsonObject,
    notify: (notification: JsonRpcMessage) => void,
  ): Promise<JsonRpcMessage> => {
    if (method === "subscriptions/listen") {
      // MCP `2026-07-28` subscriptions: the acknowledgement first, listing the task ids agreed to (none: this binding sends
      // no `notifications/tasks`), then the graceful closure as the response (ATIP-0055 2.4)
      notify({
        jsonrpc: "2.0",
        method: "notifications/subscriptions/acknowledged",
        params: { _meta: { [SUBSCRIPTION_ID]: id }, notifications: { taskIds: [] } },
      });
      return answer(id, { _meta: { [SUBSCRIPTION_ID]: id } });
    }
    const found = await lookup(params["taskId"]);
    if (found.kind === "unknown")
      return rpcError(id, McpSchema.INVALID_PARAMS_ERROR_CODE, "Invalid params: unknown taskId");
    if (found.kind === "unreachable") {
      // the monitor's own words say why it could not look
      const error = found.envelope?.["error"];
      const why =
        isJsonObject(error) && typeof error["message"] === "string" ? `: ${error["message"]}` : "";
      return rpcError(id, McpSchema.INTERNAL_ERROR_CODE, `Internal error${why}`);
    }
    if (method !== "tasks/get") return answer(id, {});
    const { work } = found;
    const state = work["state"];
    if (state === "working" || state === "cancelled") return answer(id, taskOf(work, state));
    // an ended work: the result is the monitor's answer to a wait, which ends at once (ATIP-0055 2.3)
    const waited = await tool.handle(
      "mcp",
      { operation: found.monitor, arguments: { id: work["id"] as string, wait: true } },
      context,
    );
    if (waited.kind !== "envelope")
      return rpcError(id, McpSchema.INTERNAL_ERROR_CODE, "Internal error");
    const envelope = waited.envelope;
    const ended = isJsonObject(envelope["meta"])
      ? (envelope["meta"] as JsonObject)["work"]
      : undefined;
    return answer(id, {
      ...taskOf(isJsonObject(ended) ? ended : work, "completed"),
      result: callResult(envelope),
    });
  };
  const discover = { operation: "schema", arguments: {} };
  const refusal = (
    operation: string | undefined,
    schemaVersion: string,
    code: string,
    details: FailureDetails,
  ) => failureEnvelope(tool.core, operation, schemaVersion, failureOf(code, details));
  /** A result (ATIP-0013 1): `resultType: "complete"`. */
  const answer = (id: Json, result: JsonObject): JsonRpcMessage => ({
    jsonrpc: "2.0",
    id,
    result: { resultType: "complete", ...result },
  });
  /** The result of a tool call that answered `envelope`, as `tools/call` and a completed task carry it. */
  const callResult = (envelope: JsonObject) =>
    ({
      content: [{ type: "text", text: compact(envelope) }],
      structuredContent: envelope,
      isError: envelope["ok"] !== true,
    }) satisfies typeof McpSchema.CallToolResult.Encoded;
  const result = (id: Json, envelope: JsonObject): JsonRpcMessage =>
    answer(id, callResult(envelope));
  /** The version of the output a request of `operation` answers with (ATIP-0001 1.7): its first output's. */
  const versionOf = (operation: CatalogOperation): string => {
    const output = (operation.document["outputs"] as ReadonlyArray<JsonObject>)[0];
    return typeof output?.["schemaVersion"] === "string" ? output["schemaVersion"] : "1.0";
  };
  /** A `tools/call`, resolved in the order of ATIP-0039 1.1: the tool, the operation, its effect, the size, the document. */
  const call = async (
    id: Json,
    params: JsonObject,
    notify: (notification: JsonRpcMessage) => void,
    tasksOn: boolean,
    callIdentity: string | undefined,
  ): Promise<JsonRpcMessage> => {
    const name = params["name"];
    if (typeof name !== "string" || !(MCP_TOOLS as ReadonlyArray<string>).includes(name))
      return rpcError(
        id,
        McpSchema.INVALID_PARAMS_ERROR_CODE,
        "Unknown tool",
        refusal(undefined, "1.0", "OPERATION_NOT_FOUND", {
          message: "no MCP tool has this name: the tools are read, write and destructive",
          expected: MCP_TOOLS,
          hint: {
            text: "call read with the operation schema to discover the operations",
            ...discover,
          },
        }),
      );
    const input = isJsonObject(params["arguments"]) ? params["arguments"] : {};
    const operationId = input["operation"];
    if (typeof operationId !== "string")
      return result(
        id,
        refusal(
          undefined,
          "1.0",
          "INPUT_INVALID",
          operationId === undefined
            ? { message: "operation is required", reason: "MISSING_ARGUMENT", field: "/operation" }
            : {
                message: "operation must be a string",
                reason: "INVALID_VALUE",
                field: "/operation",
              },
        ),
      );
    const operation = catalog.operations.get(operationId);
    if (operation === undefined) return result(id, unresolved(tool.core, catalog, operationId));
    const given = input["arguments"];
    // the wrong tool is refused before the arguments are read, and the hint repeats none of them (ATIP-0040 1.4)
    const effect = operation.document["effect"] as McpTool;
    if (effect !== name)
      return result(
        id,
        refusal(operationId, versionOf(operation), "INPUT_INVALID", {
          message: `${operationId} has effect ${effect}: call it through the ${effect} tool`,
          reason: "WRONG_TOOL",
          field: "/operation",
          hint: { text: `call it through the ${effect} tool`, operation: operationId },
        }),
      );
    // the size, once the operation resolved and before the input document is read (ATIP-0039 1.1 step 5)
    const large = tooLarge(
      tool.core,
      operation,
      new TextEncoder().encode(compact(given ?? {})).length,
    );
    if (large !== undefined)
      return result(
        id,
        refusal(operationId, versionOf(operation), "INPUT_TOO_LARGE", {
          message: "the arguments are over input.maxBytes",
          reason: "TOO_MANY_BYTES",
          field: "",
        }),
      );
    // only an omitted `arguments` is the empty input document (ATIP-0039 2.1); any other value that is not an object is refused
    if (given !== undefined && !isJsonObject(given))
      return result(
        id,
        refusal(operationId, versionOf(operation), "INPUT_INVALID", {
          message: "arguments is not an object",
          reason: "NOT_OBJECT",
          field: "/arguments",
        }),
      );
    // accepted work becomes a task for a client that declared the extension, which gets no progress (ATIP-0055 2.1, 2.3)
    const asTask = tasksOn && operation.document["async"] !== undefined;
    const meta = isJsonObject(params["_meta"]) ? params["_meta"] : {};
    const token = asTask ? undefined : meta["progressToken"];
    // one `notifications/progress` per stream event or wait report, only for a caller that gave a token (ATIP-0054 1.2 and 2.1)
    let count = 0;
    const progress = (message: string) => {
      if (typeof token === "string" || typeof token === "number")
        notify({
          jsonrpc: "2.0",
          method: "notifications/progress",
          params: { progressToken: token, progress: ++count, message },
        });
    };
    const answered = await tool.handle(
      "mcp",
      { operation: operationId, arguments: given ?? {} },
      { ...context, progress, ...(callIdentity === undefined ? {} : { callIdentity }) },
    );
    if (answered.kind === "envelope") {
      const work = isJsonObject(answered.envelope["meta"])
        ? (answered.envelope["meta"] as JsonObject)["work"]
        : undefined;
      if (asTask && answered.envelope["ok"] === true && isJsonObject(work))
        return { jsonrpc: "2.0", id, result: { resultType: "task", ...taskOf(work, "working") } };
      return result(id, answered.envelope);
    }
    let last: JsonObject = {};
    for await (const line of answered.lines) {
      last = line;
      if (line["type"] === "event") progress(compact(line["data"]));
    }
    return result(id, last["result"] as JsonObject);
  };
  const handle: McpHandler["handle"] = async (message, notify = () => {}, delivery = {}) => {
    let parsed: unknown = message;
    if (typeof message === "string") {
      try {
        parsed = JSON.parse(message);
      } catch {
        return rpcError(null, McpSchema.PARSE_ERROR_CODE, "Parse error");
      }
    }
    if (
      !isJsonObject(parsed) ||
      parsed["jsonrpc"] !== "2.0" ||
      typeof parsed["method"] !== "string"
    )
      return rpcError(
        isJsonObject(parsed) ? (parsed["id"] ?? null) : null,
        McpSchema.INVALID_REQUEST_ERROR_CODE,
        "Invalid Request",
      );
    const id = parsed["id"];
    if (id === undefined) return undefined; // a notification has no answer
    const params = isJsonObject(parsed["params"]) ? parsed["params"] : {};
    // the protocol fields of every request (ATIP-0012 2): nothing is kept from one request for the next
    const meta = isJsonObject(params["_meta"]) ? params["_meta"] : {};
    const requested = meta[VERSION_KEY];
    if (typeof requested !== "string" || !isJsonObject(meta[CAPABILITIES_KEY]))
      return rpcError(
        id,
        McpSchema.INVALID_PARAMS_ERROR_CODE,
        `Invalid params: every request carries ${VERSION_KEY} and ${CAPABILITIES_KEY} in _meta`,
        { supported: [MCP_REVISION] },
      );
    if (requested !== MCP_REVISION)
      return rpcError(
        id,
        McpSchema.UNSUPPORTED_PROTOCOL_VERSION_ERROR_CODE,
        "Unsupported protocol version",
        { supported: [MCP_REVISION], requested },
      );
    // the client's capabilities on this request: a task is returned, and its methods answered, only when they name the extension
    const extensions = (meta[CAPABILITIES_KEY] as JsonObject)["extensions"];
    const tasksOn = isJsonObject(extensions) && isJsonObject(extensions[TASKS]);
    switch (parsed["method"]) {
      case "server/discover":
        return answer(id, {
          supportedVersions: [MCP_REVISION],
          capabilities,
          instructions,
          ttlMs: discoveryTtlMs,
          cacheScope: "public",
          _meta: {
            "io.modelcontextprotocol/serverInfo": {
              name: tool.name,
              version: tool.version,
            } satisfies typeof McpSchema.Implementation.Encoded,
          },
        });
      case "tools/list":
        return answer(id, {
          tools: tool.toolsList(stdio) as unknown as Json,
          ttlMs: discoveryTtlMs,
          cacheScope: "public",
        });
      case "tools/call":
        return call(id, params, notify, tasksOn, delivery.callIdentity);
      case "tasks/get":
      case "tasks/update":
      case "tasks/cancel":
      case "subscriptions/listen":
        if (!tasksOffered)
          return rpcError(id, McpSchema.METHOD_NOT_FOUND_ERROR_CODE, "Method not found");
        if (!tasksOn)
          return rpcError(
            id,
            MISSING_REQUIRED_CLIENT_CAPABILITY,
            "The Tasks extension is required",
            {
              requiredCapabilities: { extensions: { [TASKS]: {} } },
            },
          );
        return taskMethod(id, parsed["method"], params, notify);
      case "skills/list":
      case "skills/get":
      case "resources/list":
      case "resources/templates/list":
      case "resources/read":
        return l2
          ? skillMethod(id, parsed["method"], params)
          : rpcError(id, McpSchema.METHOD_NOT_FOUND_ERROR_CODE, "Method not found");
      default:
        return rpcError(id, McpSchema.METHOD_NOT_FOUND_ERROR_CODE, "Method not found");
    }
  };
  return {
    handle,
    // Lines, not `encoding/Ndjson`: its decoder fails the stream at the first bad line, and here each bad line is
    // answered with `-32700` while the next one is served.
    serveStdio: (input, write) => {
      const decoder = new TextDecoder();
      const send = (message: JsonRpcMessage) => write(`${compact(message)}\n`);
      return Stream.fromAsyncIterable(input, (error) => error).pipe(
        Stream.map((chunk) =>
          typeof chunk === "string" ? chunk : decoder.decode(chunk, { stream: true }),
        ),
        Stream.splitLines,
        Stream.map((line) => line.trim()),
        Stream.filter((line) => line !== ""),
        Stream.runForEach((line) =>
          Effect.promise(async () => {
            const response = await handle(line, send);
            if (response !== undefined) send(response);
          }),
        ),
        Effect.runPromise,
      );
    },
  };
};
