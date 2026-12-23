/**
 * The HTTP binding (binding-http): a fetch handler `(Request) => Promise<Response>`. Each operation has the route and
 * methods its declaration folds to (ATIP-0037 1, 2); its input document is reassembled from the path, the query string's
 * control arguments, the `Idempotency-Key` header and the JSON body (ATIP-0037 3). A request is judged in the order of ATIP-0038 Table T10;
 * a success is the envelope, a failure an RFC 9457 problem around it with the status of ATIP-0014 Table T3, a stream Server-Sent
 * Events; `openapi.json`, `/schema/errors/{CODE}` and the RFC 9727 api-catalog are the discovery routes (ATIP-0015 2.1, ATIP-0052 1.2 and 1.3).
 */
import type { CatalogOperation } from "./catalog.ts";
import { conditionOf, type FailureDetails, ToolFailure, UndeclaredFailure } from "./codes.ts";
import {
  type Envelope,
  failureEnvelope,
  failureOf,
  type HostContext,
  schemaVersionOf,
  unresolved,
} from "./core.ts";
import { splitFieldList } from "./fields.ts";
import { compact, isJsonObject, type Json, type JsonObject } from "./json.ts";
import { splitId } from "./operation.ts";
import { failureStatus, openApi } from "./openapi.ts";
import { canonicalJson, sha256Hex } from "./plan.ts";
import {
  bodyless,
  CONTROL_ORDER,
  encodeSegment,
  operationMethods,
  renderPath,
  resolveRoute,
  type Route,
  unresolvedPrefix,
} from "./routes.ts";
import { renderHttpStep } from "./steps.ts";
import type { Tool } from "./tool.ts";
import { isValidStreamEventId } from "./wire/index.ts";

/**
 * Who sent a request (ATIP-0038 Table T10 step 1): a caller id; the details of `AUTHENTICATION_REQUIRED` for a credential presented
 * and not valid (reason `INVALID`, `EXPIRED` or `REPLAYED`); or, for a request that presents none, the details (reason `MISSING`)
 * it is answered with where a caller is required; or a failure, when the credential cannot be judged because something the
 * judgement needs is down (the keys of its issuer, a directory): a `ToolFailure` of a code registered on the tool whose
 * condition is `UNAVAILABLE` (`Unavailable.make({ message, retryAfter })` of a defined error), answered with that code's
 * status (`503`, `Retry-After` when `retryAfter` is given) and without `meta.operation`, never as a missing or an invalid
 * credential. The caller reads the failure's `message` as written, so build it without the cause: no host name, address or
 * secret (`the credential cannot be checked now`, not the error that was thrown). A failure of another code, of a code in no
 * registry, or that is no `ToolFailure` is a defect: `500` `INTERNAL`.
 */
export type Authentication =
  | { readonly caller: string }
  | { readonly refused: FailureDetails }
  | { readonly missing: FailureDetails }
  | { readonly failure: ToolFailure };

/** The caching of the discovery answers (ATIP-0016 1): `schema`, `skills.list`, `skills.get` and the discovery routes. */
export interface DiscoveryCache {
  /** `max-age` in seconds; default 60. */
  readonly maxAge?: number;
  /** `private` when the catalog is filtered by the caller's authorisation; default `public`. */
  readonly private?: boolean;
  /** The `ETag` of an answer's `data`; default a weak tag of its SHA-256. */
  readonly etag?: (data: Json) => string;
}

/** How a request ended, as `observe` is told (an access log, a defect log). */
export interface Observation {
  readonly request: Request;
  /** The operation the request resolved to; absent for a request that matched no operation (a 401 before the route, a 404, a 405 and the discovery files). */
  readonly operation?: string;
  /** The status of the response; of a stream, the `200` it started with. */
  readonly status: number;
  /** The `error.code` of a failure envelope; absent on a success and on a response without an envelope. */
  readonly code?: string;
  /**
   * The first value a handler, a `context` resolver, `authorize`, `authenticate` or `requestMeta` threw while this request
   * ran, or the `UndeclaredFailure` of a handler, `context` resolver, `plan`, `commit` or reconciler that failed with a code
   * its operation does not declare or returned `INTERNAL`. The answer to the caller says `INTERNAL` and nothing more (after a
   * reconciler, the operation's `REQUIRED` code). The `cause` of an `UndeclaredFailure` is the raw failure: written as it is
   * to a log or a trace, it can carry a person's text or a secret, so log `operation`, `code` and `requestId`.
   */
  readonly error?: unknown;
}

/** What one request leaves for `requestMeta` and `observe` while it is answered. */
interface Scope {
  readonly request: Request;
  extra: JsonObject;
  operation?: string;
  code?: string;
  streaming: boolean;
  /** Whether `observe` was called: what is reported after that reaches it no more. */
  observed: boolean;
  readonly defects: Array<unknown>;
  /** `performance.now()` when `fetchHandler` received the request: where `bodyTimeout` is counted from. */
  readonly started: number;
  /** The timer of the body deadline, started when the first byte of the body is waited for. */
  expiry?: Expiry;
}

/** A tool's extension member of `meta` (ATIP-0001 1.5): `x-` and a lowercase name. */
const EXTENSION_MEMBER = /^x-[a-z][a-z0-9-]*$/u;

/** An `x-request-id` that names a request in an `UndeclaredFailure`: any other value could forge a log line or carry a secret. */
const REQUEST_ID = /^[A-Za-z0-9._:-]{1,128}$/u;

/** Whether `thrown` is an `UndeclaredFailure` or holds one along `cause`: printed, it would show the raw failure. */
const holdsUndeclared = (thrown: unknown): boolean => {
  const seen = new Set<object>();
  let link = thrown;
  while (typeof link === "object" && link !== null && !seen.has(link)) {
    if (link instanceof UndeclaredFailure) return true;
    seen.add(link);
    link = "cause" in link ? link.cause : undefined;
  }
  return false;
};

export interface FetchHandlerOptions {
  /** The URL path prefix the tool is served under (`/api`; `""` at the root). */
  readonly base?: string;
  /**
   * Reads a request's credential (ATIP-0007 1.1); without it the deployment takes no credential and serves every request. It
   * is called for every request. When it cannot judge the credential (the issuer's keys, a directory are down) it answers
   * `{ failure }`, a `ToolFailure` of a registered `UNAVAILABLE` code: the request is answered `503` with the code (ATIP-0038 1.4),
   * not as a request without a caller; its `message` reaches the caller as written, so it names no host, address or secret. It
   * does not throw for that: a throw is a defect, `500` `INTERNAL`.
   */
  readonly authenticate?: (request: Request) => Authentication | Promise<Authentication>;
  /**
   * The operations that answer a request without a caller (typically `schema`, `skills.list` and `skills.get`), with
   * `authenticate`: the deployment's choice, not the catalog's. Every other operation requires a caller, and the
   * discovery routes take one where `schema` does (ATIP-0052 1.2).
   */
  readonly open?: ReadonlyArray<string>;
  /**
   * The `WWW-Authenticate` challenge of a 401 for a request that presents no credential (reason `MISSING`); with
   * `authenticate`, `Bearer realm="<tool name>"` when omitted. A Bearer challenge follows RFC 6750 section 3: for a
   * credential that is invalid, expired or replayed the handler adds `error="invalid_token"`.
   */
  readonly challenge?: string;
  readonly cache?: DiscoveryCache;
  /**
   * Members added to the `meta` of every envelope and problem the request is answered with (the `end` result of a
   * stream included), such as `x-request-id`. A key outside `^x-[a-z][a-z0-9-]*$` is a defect of the host: it cannot be
   * seen when the handler is defined, so the request is answered `500` `INTERNAL`, without the members, and `observe` is told.
   * An `x-request-id` of 1 to 128 letters, digits, `.`, `_`, `:` and `-` is the `requestId` of an `UndeclaredFailure`.
   */
  readonly requestMeta?: (request: Request) => Record<`x-${string}`, Json>;
  /**
   * Called once per request when its response has been built (once the stream has ended, failed or been cancelled by its client, for a stream: exactly once), with the
   * operation it resolved to, the status, the `error.code` of a failure and, when a defect occurred, the first value thrown
   * or the `UndeclaredFailure`. It cannot change the response: what it returns is dropped, and a throw is reported on
   * `console.error` and goes no further, without the thrown value when that is or wraps an `UndeclaredFailure`. An `UndeclaredFailure` it does not take (no `observe`, a throw of it, or a failure
   * after the client had cancelled a stream) is written as one line on `console.error`. Its `cause` is the raw failure:
   * written as it is to a log or a trace, it can carry a person's text or a secret, so log `operation`, `code` and
   * `requestId`.
   */
  readonly observe?: (event: Observation) => void;
  /**
   * The time in milliseconds a request body has, counted from when `fetchHandler` receives the request until its last
   * byte (ATIP-0038 2.1); default `30000`, so a body is never left unbounded in time. A body not complete by then is
   * refused `408` with `Connection: close`, `INPUT_INVALID`, reason `BODY_TIMEOUT`, and its reader is cancelled; nothing
   * of it is echoed, and `observe` is told. The deadline is the handler's, the same for every operation: no operation
   * lowers it. The time includes `authenticate`: an `authenticate` slower than this makes every request with a body `408`, so
   * size it for the slowest `authenticate` plus the slowest body accepted. The checks that need no body (the method, the
   * media type, the query string, a declared `Content-Length` over `maxBytes`) come first and keep their status. A positive
   * finite number.
   */
  readonly bodyTimeout?: number;
  /**
   * The one party that reads this request's answer, as the embedder names it (ATIP-0041 1.6): finer than the caller,
   * such as a session claim of its token. With it, a commit may leave out the `planDigest` of a plan shown to that party.
   */
  readonly session?: (request: Request) => string | undefined;
}

/** The default of `bodyTimeout`, in milliseconds. */
const DEFAULT_BODY_TIMEOUT = 30_000;

const DISCOVERY_OPERATIONS: ReadonlyArray<string> = ["schema", "skills.list", "skills.get"];
const DISCOVERY_METHODS = "GET, HEAD, OPTIONS";

/** "A, B and C". */
const listed = (words: ReadonlyArray<string>): string =>
  words.length <= 1
    ? (words[0] ?? "")
    : `${words.slice(0, -1).join(", ")} and ${words.at(-1) as string}`;

/** An RFC 9651 Structured Field String, unquoted; `undefined` when the value is not one. */
const sfString = (value: string): string | undefined => {
  const match = /^"((?:[\x20\x21\x23-\x5B\x5D-\x7E]|\\["\\])*)"$/u.exec(value.trim());
  return match === null ? undefined : (match[1] as string).replace(/\\(["\\])/gu, "$1");
};

/** The default reader of a request's body stream. */
const readerOf = (body: NonNullable<Request["body"]>) => body.getReader();
type BodyReader = ReturnType<typeof readerOf>;

/** What a read of the body answers when the deadline came first. */
const EXPIRED = Symbol("the body deadline");

/** The deadline of one request's body: a promise that resolves to `EXPIRED` when its time is over, and the call that stops its timer. */
interface Expiry {
  readonly promise: Promise<typeof EXPIRED>;
  clear(): void;
}

/** A deadline `ms` from now; one already over when `ms` is not positive. */
const startExpiry = (ms: number): Expiry => {
  if (ms <= 0) return { promise: Promise.resolve(EXPIRED), clear: () => {} };
  const { promise, resolve } = Promise.withResolvers<typeof EXPIRED>();
  const timer = setTimeout(() => resolve(EXPIRED), ms);
  return { promise, clear: () => clearTimeout(timer) };
};

/** One read of a request body, or `EXPIRED` when its deadline passed first. */
type Read = () => Promise<Awaited<ReturnType<BodyReader["read"]>> | typeof EXPIRED>;

/** Reads a stream until its first byte or its end: the first chunk that holds a byte, `undefined` for an empty stream. */
const firstChunk = async (read: Read): Promise<Uint8Array | undefined | typeof EXPIRED> => {
  for (;;) {
    const result = await read();
    if (result === EXPIRED) return EXPIRED;
    if (result.done) return undefined;
    if (result.value.length > 0) return result.value;
  }
};

/** A request body read up to `max` bytes (4.4), from `first` on; `undefined` as soon as it holds more, without reading the rest. */
const readBody = async (
  reader: BodyReader,
  read: Read,
  first: Uint8Array | undefined,
  max: number,
): Promise<Uint8Array | undefined | typeof EXPIRED> => {
  const chunks: Array<Uint8Array> = [];
  let length = 0;
  for (let chunk = first; ;) {
    if (chunk !== undefined) {
      length += chunk.length;
      if (length > max) {
        await reader.cancel();
        return undefined;
      }
      chunks.push(chunk);
    }
    const result = await read();
    if (result === EXPIRED) return EXPIRED;
    if (result.done) break;
    chunk = result.value;
  }
  const body = new Uint8Array(length);
  let offset = 0;
  for (const chunk of chunks) {
    body.set(chunk, offset);
    offset += chunk.length;
  }
  return body;
};

/** The fetch handler of a tool's HTTP binding. */
export const fetchHandler = (
  tool: Tool,
  options: FetchHandlerOptions = {},
): ((request: Request) => Promise<Response>) => {
  const base = options.base ?? "";
  const bodyTimeout = options.bodyTimeout ?? DEFAULT_BODY_TIMEOUT;
  if (!(Number.isFinite(bodyTimeout) && bodyTimeout > 0))
    throw new Error(`bodyTimeout is a positive number of milliseconds, not ${String(bodyTimeout)}`);
  const catalog = tool.catalog("http");
  const core = tool.core;
  const surfacePath = `${base}/${catalog.surface}`;
  const serviceDesc = `<${surfacePath}/openapi.json>; rel="service-desc"`;
  const maxAge = options.cache?.maxAge ?? 60;
  const cacheControl = `${options.cache?.private === true ? "private" : "public"}, max-age=${maxAge}`;
  const etagOf =
    options.cache?.etag ??
    ((data: Json) =>
      `W/"${sha256Hex(new TextEncoder().encode(canonicalJson(data))).slice(0, 32)}"`);
  const challenge =
    options.challenge ??
    `Bearer realm="${catalog.tool.replaceAll("\\", "\\\\").replaceAll('"', '\\"')}"`;
  const bearer = /^Bearer\s/iu.test(challenge);
  const openList = options.open ?? [];
  let document: JsonObject | undefined;
  const openApiDocument = (): JsonObject => (document ??= openApi(catalog));

  const isOpen = (missing: FailureDetails | undefined, operation: string) =>
    missing === undefined || openList.includes(operation);

  /** A cacheable discovery answer (ATIP-0016 1): `Cache-Control`, `ETag`, and `304` on a matching `If-None-Match`. */
  const cached = (
    request: Request,
    body: string,
    data: Json,
    contentType: string,
    headers: Record<string, string>,
  ): Response => {
    const etag = etagOf(data);
    const caching = { "cache-control": cacheControl, etag };
    const weak = (tag: string) => tag.trim().replace(/^W\//u, "");
    const match = request.headers.get("if-none-match");
    if (
      match !== null &&
      (match.trim() === "*" || match.split(",").some((tag) => weak(tag) === weak(etag)))
    )
      return new Response(null, { status: 304, headers: { ...headers, ...caching } });
    return new Response(request.method === "HEAD" ? null : body, {
      status: 200,
      headers: { "content-type": contentType, ...headers, ...caching },
    });
  };

  /** The `requestMeta` members of a request; a key outside the extension-member grammar of `meta` (ATIP-0001 1.5) is a defect of the host. */
  const metaOf = (request: Request): JsonObject => {
    const members: JsonObject = options.requestMeta?.(request) ?? {};
    for (const key of Object.keys(members))
      if (!EXTENSION_MEMBER.test(key))
        throw new Error(
          `requestMeta: ${key} is no extension member of meta (${EXTENSION_MEMBER.source})`,
        );
    return members;
  };

  /**
   * Tells `observe` how a request ended. A throw of `observe` is reported on `console.error` and goes no further: it
   * neither changes the response nor, by turning into a rejection, loses it.
   */
  const notify = (scope: Scope, status: number): void => {
    if (options.observe === undefined) return;
    scope.observed = true;
    try {
      options.observe({
        request: scope.request,
        ...(scope.operation === undefined ? {} : { operation: scope.operation }),
        status,
        ...(scope.code === undefined ? {} : { code: scope.code }),
        ...(scope.defects.length === 0 ? {} : { error: scope.defects[0] }),
      });
    } catch (thrown) {
      console.error(
        "@monotide/atip: observe threw; the response is unchanged",
        ...(holdsUndeclared(thrown) ? [] : [thrown]),
      );
      const [first] = scope.defects;
      if (first instanceof UndeclaredFailure) console.error(first.message);
    }
  };

  /** What one request needs of the helpers that answer it: its `requestMeta` members and what `observe` is told. */
  const serving = (scope: Scope) => {
    /** `envelope` with the request's `requestMeta` members in its `meta`. */
    const stamped = (envelope: Envelope): Envelope =>
      Object.keys(scope.extra).length === 0
        ? envelope
        : { ...envelope, meta: { ...(envelope["meta"] as JsonObject), ...scope.extra } };
    /** The response of an envelope: JSON on success, an RFC 9457 problem around it on failure (3.1). */
    const respond = (
      status: number,
      envelope: Envelope,
      headers: Record<string, string> = {},
    ): Response => {
      const body = stamped(envelope);
      if (body["ok"] === true)
        return new Response(compact(body), {
          status,
          headers: { "content-type": "application/json", "cache-control": "no-store", ...headers },
        });
      const error = body["error"] as JsonObject;
      const code = error["code"] as string;
      scope.code = code;
      const problem = {
        type: `${surfacePath}/schema/errors/${code}`,
        title: core.registry.get(code)?.meaning ?? code,
        status,
        detail: error["message"] as string,
        ...body,
      };
      return new Response(compact(problem), {
        status,
        headers: {
          "content-type": "application/problem+json",
          "cache-control": "no-store",
          ...headers,
        },
      });
    };
    /** A failure the binding raises: its status from ATIP-0014 Table T3, or the framing status given. */
    const fail = (
      failure: ReturnType<typeof failureOf>,
      operation: CatalogOperation | undefined,
      headers: Record<string, string> = {},
      status?: number,
    ) => {
      const envelope = failureEnvelope(
        core,
        operation?.document["operation"] as string | undefined,
        operation === undefined ? "1.0" : schemaVersionOf(operation),
        failure,
      );
      const error = envelope["error"] as JsonObject;
      const answered = status ?? failureStatus(catalog, error);
      const retry =
        (answered === 429 || answered === 503 || answered === 504) &&
        typeof error["retryAfter"] === "number"
          ? { "retry-after": String(error["retryAfter"]) }
          : {};
      return respond(answered, envelope, { ...retry, ...headers });
    };
    const syntax = (
      message: string,
      field: string,
      operation: CatalogOperation | undefined,
      headers: Record<string, string> = {},
      status = 400,
    ) =>
      fail(
        failureOf("INPUT_INVALID", { message, reason: "SYNTAX", field }),
        operation,
        headers,
        status,
      );

    /** The one `401` of a request without a credential (ATIP-0017 2.1): the same wherever it is given. */
    const missingCaller = (details: FailureDetails) =>
      fail(failureOf("AUTHENTICATION_REQUIRED", details), undefined, {
        "www-authenticate": challenge,
      });

    /** The answer of an operation's envelope: its status, `Location`, `Link`, `Retry-After` and caching. */
    const answerEnvelope = (
      request: Request,
      route: Route,
      operation: CatalogOperation,
      args: JsonObject,
      envelope: Envelope,
      url: URL,
    ): Response => {
      const id = operation.document["operation"] as string;
      const headers: Record<string, string> = route.methods.includes("QUERY")
        ? { "accept-query": "application/json" }
        : {};
      if (envelope["ok"] !== true) {
        const error = envelope["error"] as JsonObject;
        const status = failureStatus(catalog, error);
        // no 401 carries Accept-Query, whatever its reason (ATIP-0037 2.2)
        if (status === 401) delete headers["accept-query"];
        if (
          (status === 429 || status === 503 || status === 504) &&
          typeof error["retryAfter"] === "number"
        )
          headers["retry-after"] = String(error["retryAfter"]);
        const response = respond(status, envelope, headers);
        return request.method === "HEAD"
          ? new Response(null, { status: response.status, headers: response.headers })
          : response;
      }
      const meta = envelope["meta"] as JsonObject;
      const verb = splitId(id).verb;
      const page = isJsonObject(meta["page"]) ? meta["page"] : undefined;
      if (
        (request.method === "GET" || request.method === "HEAD") &&
        verb === "list" &&
        typeof page?.["nextCursor"] === "string"
      ) {
        const pairs =
          url.search === ""
            ? []
            : url.search
                .slice(1)
                .split("&")
                .filter((pair) => !pair.startsWith("cursor=") && pair !== "cursor");
        pairs.push(`cursor=${encodeURIComponent(page["nextCursor"])}`);
        headers["link"] = `<${url.pathname}?${pairs.join("&")}>; rel="next"`;
      }
      if (DISCOVERY_OPERATIONS.includes(id))
        return cached(
          request,
          compact(stamped(envelope)),
          envelope["data"] as Json,
          "application/json",
          headers,
        );
      let status = 200;
      if (operation.document["async"] !== undefined && isJsonObject(meta["work"])) {
        status = 202;
        const next = (meta["next"] as ReadonlyArray<JsonObject> | undefined)?.[0];
        if (next !== undefined) {
          const {
            wait: _wait,
            timeout: _timeout,
            ...rest
          } = (next["arguments"] as JsonObject | undefined) ?? {};
          const monitor = renderHttpStep(
            catalog,
            { operation: next["operation"] as string, arguments: rest },
            base,
          );
          if (monitor.method === "GET") headers["location"] = monitor.path;
        }
      } else if (verb === "create" && args["dryRun"] !== true) {
        status = 201;
        const data = envelope["data"];
        if (isJsonObject(data) && typeof data["id"] === "string")
          headers["location"] =
            `${base}${renderPath(catalog, operation, args)}/${encodeSegment(data["id"])}`;
      }
      const response = respond(status, envelope, headers);
      return request.method === "HEAD"
        ? new Response(null, { status, headers: response.headers })
        : response;
    };

    /** A started stream as Server-Sent Events (ATIP-0050 1.1). */
    const sse = (lines: AsyncIterable<JsonObject>): Response => {
      const encoder = new TextEncoder();
      // the response is built before its last line: the stream is observed once, when it ends, throws or is cancelled
      scope.streaming = true;
      let ended = false;
      const end = () => {
        if (ended) return;
        ended = true;
        notify(scope, 200);
      };
      return new Response(
        new ReadableStream<Uint8Array>({
          async start(controller) {
            try {
              for await (const line of lines) {
                if (ended) break;
                const sent =
                  line["type"] === "end" && isJsonObject(line["result"])
                    ? { ...line, result: stamped(line["result"]) }
                    : line;
                const failure = isJsonObject(sent["result"]) ? sent["result"]["error"] : undefined;
                if (isJsonObject(failure) && typeof failure["code"] === "string")
                  scope.code = failure["code"];
                const rawId = sent["type"] === "event" ? sent["id"] : undefined;
                const idLine =
                  typeof rawId === "string" && isValidStreamEventId(rawId) ? `id: ${rawId}\n` : "";
                controller.enqueue(
                  encoder.encode(
                    `${idLine}event: ${String(sent["type"])}\ndata: ${compact(sent)}\n\n`,
                  ),
                );
              }
              if (!ended) controller.close();
            } catch (thrown) {
              // a throw of the stream or of `requestMeta`: the client's stream errors, and `observe` is told the defect
              if (!ended) {
                scope.defects.push(thrown);
                controller.error(thrown);
              }
            } finally {
              end();
            }
          },
          // the client went away: the loop stops at its next line, and the request is observed now
          cancel() {
            end();
          },
        }),
        {
          status: 200,
          headers: { "content-type": "text/event-stream", "cache-control": "no-store" },
        },
      );
    };

    /** The 404 of a path that matches no route (ATIP-0037 1.3), with the deepest collection it resolved. */
    const notFound = (path: string): Response => {
      const { collection, clean } = unresolvedPrefix(catalog, base, path);
      if (collection === undefined) {
        const rest = path.startsWith(`${surfacePath}/`)
          ? path.slice(surfacePath.length + 1).split("/")
          : [];
        const only = clean && rest.length === 1 ? decodeSegmentOrUndefined(rest[0]) : undefined;
        const envelope = unresolved(core, catalog, only ?? "~");
        const error = envelope["error"] as JsonObject;
        return respond(
          404,
          only === undefined
            ? {
                ...envelope,
                error: { ...error, message: "no operation or collection matches this path" },
              }
            : envelope,
        );
      }
      const document = catalog.collections.get(collection) as JsonObject;
      return fail(
        failureOf("OPERATION_NOT_FOUND", {
          message: clean
            ? `${collection} has no route at this path`
            : `no route in ${collection} matches this path`,
          expected: (document["operations"] as ReadonlyArray<JsonObject>).map(
            (entry) => entry["operation"] as string,
          ),
          hint: {
            text: "the schema operation describes the collection",
            operation: "schema",
            arguments: { collection },
          },
        }),
        undefined,
      );
    };

    return { respond, fail, syntax, missingCaller, answerEnvelope, sse, notFound };
  };

  /** One request through the steps of ATIP-0038 Table T10, answered with the helpers of its scope. */
  const serve = async (request: Request, scope: Scope): Promise<Response> => {
    const { respond, fail, syntax, missingCaller, answerEnvelope, sse, notFound } = serving(scope);
    const url = new URL(request.url);
    const path = url.pathname;
    const method = request.method.toUpperCase();
    // 1. the credential: one presented and not valid is refused on every route
    const authentication =
      options.authenticate === undefined ? undefined : await options.authenticate(request);
    if (authentication !== undefined && "refused" in authentication)
      return fail(failureOf("AUTHENTICATION_REQUIRED", authentication.refused), undefined, {
        "www-authenticate": bearer ? `${challenge}, error="invalid_token"` : challenge,
      });
    if (authentication !== undefined && "failure" in authentication) {
      // the credential could not be checked: the failure of a retryable code the tool registered, at step 1, with no caller and no operation
      const { failure } = authentication;
      if (
        !(failure instanceof ToolFailure) ||
        !core.registry.has(failure.code) ||
        conditionOf(failure.code) !== "UNAVAILABLE"
      )
        throw new Error(
          "authenticate answered a failure that is no ToolFailure of a registered UNAVAILABLE code",
        );
      return fail(failure, undefined);
    }
    const missing =
      authentication !== undefined && "missing" in authentication
        ? authentication.missing
        : undefined;
    const caller =
      authentication !== undefined && "caller" in authentication
        ? authentication.caller
        : undefined;
    const closed =
      missing !== undefined && [...catalog.operations.keys()].some((id) => !isOpen(missing, id));
    // 2. the route
    const resolved = resolveRoute(catalog, base, path);
    if (resolved.kind === "not-found" || resolved.kind === "required") {
      if (closed) return missingCaller(missing as FailureDetails);
      return resolved.kind === "required"
        ? respond(400, unresolved(core, catalog, ""))
        : notFound(path);
    }
    if (resolved.kind !== "route") {
      // a discovery route (ATIP-0052 1.2): the caller where `schema` takes one, then GET, HEAD and OPTIONS
      if (missing !== undefined && !isOpen(missing, "schema")) return missingCaller(missing);
      const queryable =
        resolved.kind === "error-entry" ? { "accept-query": "application/json" } : {};
      if (method === "OPTIONS")
        return new Response(null, {
          status: 204,
          headers: {
            allow: DISCOVERY_METHODS,
            link: serviceDesc,
            "cache-control": "no-store",
            ...queryable,
          },
        });
      if (method !== "GET" && method !== "HEAD") {
        const label =
          resolved.kind === "openapi"
            ? "openapi.json"
            : resolved.kind === "api-catalog"
              ? "api-catalog"
              : "this route";
        return syntax(
          `${label} takes GET, HEAD and OPTIONS`,
          "",
          undefined,
          { allow: DISCOVERY_METHODS, ...queryable },
          405,
        );
      }
      if (resolved.kind === "openapi") {
        const openapi = openApiDocument();
        return cached(request, compact(openapi), openapi, "application/json", {});
      }
      if (resolved.kind === "api-catalog") {
        const linkset = {
          linkset: [
            {
              anchor: surfacePath,
              "service-desc": [
                { href: `${surfacePath}/openapi.json`, type: "application/vnd.oai.openapi+json" },
              ],
            },
          ],
        };
        return cached(request, compact(linkset), linkset, "application/linkset+json", {});
      }
      const schema = catalog.operations.get("schema") as CatalogOperation;
      const route = {
        operations: [schema],
        segments: [],
        methods: ["GET", "HEAD", "QUERY", "OPTIONS"],
      };
      const args = { error: resolved.code };
      scope.operation = "schema";
      const answer = await tool.handle(
        "http",
        { operation: "schema", arguments: args },
        {
          ...(caller === undefined ? {} : { caller }),
          defect: (error) => void scope.defects.push(error),
        },
      );
      return answerEnvelope(
        request,
        route,
        schema,
        args,
        (answer as { readonly envelope: Envelope }).envelope,
        url,
      );
    }
    const route = resolved.route;
    // 3. the caller of the route
    if (
      missing !== undefined &&
      route.operations.every(
        (operation) => !isOpen(missing, operation.document["operation"] as string),
      )
    )
      return missingCaller(missing);
    // 4. the method
    const queryable: Record<string, string> = route.methods.includes("QUERY")
      ? { "accept-query": "application/json" }
      : {};
    if (method === "OPTIONS")
      return new Response(null, {
        status: 204,
        headers: {
          allow: route.methods.join(", "),
          link: serviceDesc,
          "cache-control": "no-store",
          ...queryable,
        },
      });
    const selected = method === "HEAD" ? "GET" : method;
    const operation = route.operations.find((candidate) =>
      operationMethods(catalog, candidate).includes(selected),
    );
    if (operation === undefined)
      return syntax(
        `this route takes ${listed(route.methods.filter((name) => name !== "OPTIONS"))}`,
        "",
        undefined,
        { allow: route.methods.join(", "), ...queryable },
        405,
      );
    const id = operation.document["operation"] as string;
    scope.operation = id;
    // 5. the caller of the operation
    if (missing !== undefined && !isOpen(missing, id)) return missingCaller(missing);
    // 6. body presence and media type: a body its framing announces (a Content-Length over 0, a transfer coding), or
    // one found by reading: a stream whose Content-Length is absent, 0 or no number holds a body when it holds a byte
    const length = request.headers.get("content-length")?.trim();
    const declared = length !== undefined && /^[0-9]+$/u.test(length) ? Number(length) : 0;
    const framed = declared > 0 || request.headers.has("transfer-encoding");
    const reader = request.body === null ? undefined : readerOf(request.body);
    // a read of the body races its deadline (ATIP-0038 2.1); the one timer starts when a byte is first waited for
    const read: Read = async () => {
      scope.expiry ??= startExpiry(bodyTimeout - (performance.now() - scope.started));
      const result = await Promise.race([scope.expiry.promise, (reader as BodyReader).read()]);
      if (result === EXPIRED) void (reader as BodyReader).cancel().catch(() => {});
      return result;
    };
    const timedOut = () =>
      fail(
        failureOf("INPUT_INVALID", {
          message: "the body was not complete in time",
          reason: "BODY_TIMEOUT",
          field: "",
        }),
        operation,
        {
          connection: "close",
          ...queryable,
        },
        408,
      );
    const probed = reader === undefined || framed ? undefined : await firstChunk(read);
    // a body whose first byte is not there in time is a body not complete in time, answered at step 9: the checks of steps 6 to 8
    // need no body and come first (ATIP-0038 Table T10)
    const first = probed === EXPIRED ? undefined : probed;
    const hasBody = framed || probed !== undefined;
    const contentType = request.headers.get("content-type");
    const media = contentType?.split(";")[0]?.trim().toLowerCase();
    if (selected === "GET" || method === "DELETE") {
      if (hasBody) return syntax(`a ${method} carries no body`, "", operation, queryable);
    } else if (method === "QUERY" || hasBody) {
      if (contentType === null)
        return syntax("the body is application/json", "", operation, queryable);
      if (media !== "application/json")
        return syntax(
          "the body is application/json",
          "",
          operation,
          method === "QUERY" || queryable["accept-query"] !== undefined
            ? queryable
            : { accept: "application/json" },
          415,
        );
    }
    // 7. the query string: only the operation's control arguments, once each, in their text form
    const names = operation.arguments.map((argument) => argument.name);
    const document: Record<string, Json> = {};
    if (url.search.length > 1)
      for (const pair of url.search.slice(1).split("&")) {
        const at = pair.indexOf("=");
        const rawName = at < 0 ? pair : pair.slice(0, at);
        const name = decodeSegmentOrUndefined(rawName) ?? rawName;
        const control = CONTROL_ORDER.includes(name);
        if (!control || !names.includes(name))
          return syntax(
            "this argument does not travel in a URL",
            control ? `/${name}` : "",
            operation,
            queryable,
          );
        if (Object.hasOwn(document, name))
          return syntax(`${name} is given more than once`, `/${name}`, operation, queryable);
        const text = at < 0 ? undefined : pair.slice(at + 1);
        const value = text === undefined ? undefined : decodeQueryValue(text);
        const parsed = value === undefined ? undefined : controlValue(name, value);
        if (parsed === undefined)
          return syntax(
            name === "limit"
              ? "limit is not a non-negative integer"
              : name === "all" || name === "commit"
                ? `${name} is true or false`
                : `${name} is not percent-encoded`,
            `/${name}`,
            operation,
            queryable,
          );
        document[name] = parsed;
      }
    // 8. the Idempotency-Key header
    const key = request.headers.get("idempotency-key");
    if (key !== null) {
      const value = sfString(key);
      if (value === undefined)
        return syntax("the key is a quoted string", "/idempotencyKey", operation, queryable);
      document["idempotencyKey"] = value;
    }
    // 9. the body size, before a byte past input.maxBytes is read
    const max = (operation.document["input"] as JsonObject)["maxBytes"] as number;
    const tooLarge = () =>
      fail(
        failureOf("INPUT_TOO_LARGE", {
          message: "the body is over input.maxBytes",
          reason: "TOO_MANY_BYTES",
          field: "",
        }),
        operation,
        {
          connection: "close",
          ...queryable,
        },
      );
    let bytes = 0;
    let body: unknown = {};
    if (method === "QUERY" || method === "POST" || method === "PATCH") {
      if (declared > max) return tooLarge();
      const raw =
        hasBody && reader !== undefined
          ? await readBody(reader, read, first, max)
          : new Uint8Array();
      scope.expiry?.clear();
      if (raw === EXPIRED) return timedOut();
      if (raw === undefined) return tooLarge();
      bytes = raw.length;
      // 10. the body is a JSON object
      if (raw.length > 0) {
        try {
          body = JSON.parse(new TextDecoder("utf-8", { fatal: true }).decode(raw));
        } catch {
          return fail(
            failureOf("INPUT_INVALID", {
              message: "the body is not JSON",
              reason: "NOT_JSON",
              field: "",
            }),
            operation,
            queryable,
          );
        }
        if (!isJsonObject(body))
          return fail(
            failureOf("INPUT_INVALID", {
              message: "the body is not an object",
              reason: "NOT_OBJECT",
              field: "",
            }),
            operation,
            queryable,
          );
      }
    }
    // 11. reassembly: an argument of another carrier is refused in the body (ATIP-0037 3.2)
    const outside = bodyless(catalog, operation);
    for (const name of Object.keys(body as JsonObject)) {
      if (!outside.includes(name)) continue;
      const carrier =
        name === "idempotencyKey"
          ? "the Idempotency-Key header"
          : CONTROL_ORDER.includes(name)
            ? "the URL query string"
            : "the URL path";
      return fail(
        failureOf("INPUT_INVALID", {
          message: `${name} travels in ${carrier}`,
          reason: "UNKNOWN_ARGUMENT",
          field: `/${name}`,
        }),
        operation,
        queryable,
      );
    }
    const args: JsonObject = { ...resolved.params, ...document, ...(body as JsonObject) };
    const requestId = scope.extra["x-request-id"];
    const session = options.session?.(request);
    const context: HostContext = {
      bytes,
      ...(caller === undefined ? {} : { caller }),
      ...(session === undefined ? {} : { session }),
      ...(typeof requestId === "string" && REQUEST_ID.test(requestId) ? { requestId } : {}),
      defect: (error) => {
        // `observe` will not get this one: there is none, or a client that cancelled a stream had it called already
        if (error instanceof UndeclaredFailure && (options.observe === undefined || scope.observed))
          console.error(error.message);
        else scope.defects.push(error);
      },
    };
    const answer = await tool.handle("http", { operation: id, arguments: args }, context);
    if (answer.kind === "stream") return sse(answer.lines);
    return answerEnvelope(request, route, operation, args, answer.envelope, url);
  };

  return async (request) => {
    const scope: Scope = {
      request,
      extra: {},
      streaming: false,
      observed: false,
      defects: [],
      started: performance.now(),
    };
    let response: Response;
    try {
      scope.extra = metaOf(request);
      response = await serve(request, scope);
    } catch (thrown) {
      // a throw of `authenticate` or `requestMeta`: the request is answered, never left to the host (ATIP-0038 1.2)
      scope.defects.push(thrown);
      response = serving(scope).fail(
        failureOf("INTERNAL", { message: "an unexpected defect" }),
        undefined,
      );
    }
    scope.expiry?.clear();
    if (!scope.streaming) notify(scope, response.status);
    return response;
  };
};

/** A percent-decoded path or query piece; `undefined` when it is not UTF-8 percent-encoding. */
const decodeSegmentOrUndefined = (segment: string | undefined): string | undefined => {
  if (segment === undefined) return undefined;
  try {
    return decodeURIComponent(segment);
  } catch {
    return undefined;
  }
};

/** A query value percent-decoded once (RFC 3986: `+` is a plus sign); `undefined` when the encoding is invalid. */
const decodeQueryValue = (text: string): string | undefined => decodeSegmentOrUndefined(text);

/** A control argument's value from its URL text form (ATIP-0037 3.1); `undefined` for a syntax error. */
const controlValue = (name: string, text: string): Json | undefined => {
  if (name === "limit") {
    if (!/^(0|[1-9][0-9]*)$/u.test(text)) return undefined;
    const value = Number(text);
    return Number.isSafeInteger(value) ? value : undefined;
  }
  if (name === "all" || name === "commit")
    return text === "true" ? true : text === "false" ? false : undefined;
  if (name === "fields")
    return text === "" ? [""] : ([...(splitFieldList(text) ?? [text])] as Array<Json>);
  return text;
};
