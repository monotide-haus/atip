/**
 * The HTTP binding (binding-http): `(Request) => Effect<Response>`, and `toWebHandler` for a host that wants a Promise. Each operation has the route and
 * methods its declaration folds to (ATIP-0037 1, 2); its input document is reassembled from the path, the query string's
 * control arguments, the `Idempotency-Key` header and the JSON body (ATIP-0037 3). A request is judged in the order of ATIP-0038 Table T10;
 * a success is the envelope, a failure an RFC 9457 problem around it with the status of ATIP-0014 Table T3, a stream Server-Sent
 * Events; `openapi.json`, `/schema/errors/{CODE}` and the RFC 9727 api-catalog are the discovery routes (ATIP-0015 2.1, ATIP-0052 1.2 and 1.3).
 */
import { Clock, Console, Context, Duration, Effect, Option, Result } from "effect";
import { HttpEffect, HttpServerRequest, HttpServerResponse } from "effect/http";
import { operationOf } from "./catalog.ts";
import { conditionOf, type FailureDetails, ToolFailure, UndeclaredFailure } from "./codes.ts";
import { built, failureOf, type HostContext, type Interruptible, unresolved } from "./core.ts";
import { DEFECT_MESSAGE, hooked } from "./core/services.ts";
import { answering, type Exchange, type Site } from "./http/answers.ts";
import { type Body, bodyOf } from "./http/body.ts";
import { controlValue, percentDecoded, sfString } from "./http/input.ts";
import { compact, isJsonObject, type Json, type JsonObject } from "./json.ts";
import { jsonText } from "./json-text.ts";
import { openApi } from "./openapi.ts";
import { canonicalJson, sha256Hex } from "./plan.ts";
import { bodyless, CONTROL_ORDER, routeResolver } from "./routes.ts";
import type { Tool } from "./tool.ts";

/**
 * Who sent a request (ATIP-0038 Table T10 step 1): a caller id; the details of `AUTHENTICATION_REQUIRED` for a credential presented
 * and not valid (reason `INVALID`, `EXPIRED` or `REPLAYED`); or, for a request that presents none, the details (reason `MISSING`)
 * it is answered with where a caller is required. A credential that cannot be judged is none of these: `authenticate` fails.
 */
export type Authentication =
  | { readonly caller: string }
  | { readonly refused: FailureDetails }
  | { readonly missing: FailureDetails };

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
  /**
   * The status of the response; of a stream, the `200` it started with; `499` for a request whose caller left before it
   * was answered, which has no response.
   */
  readonly status: number;
  /** The `error.code` of a failure envelope; absent on a success and on a response without an envelope. */
  readonly code?: string;
  /**
   * The first defect of a handler, a `context` resolver, `authorize`, `authenticate`, `requestMeta` or a store while this
   * request ran, the `cause` of a `StoreFailure`, or the `UndeclaredFailure` of a handler, `context` resolver, `plan`, `commit` or reconciler that failed with a code
   * its operation does not declare or returned `INTERNAL`. The answer to the caller says `INTERNAL` and nothing more (after a
   * reconciler, the operation's `REQUIRED` code). The `cause` of an `UndeclaredFailure` is the raw failure: written as it is
   * to a log or a trace, it can carry a person's text or a secret, so log `operation`, `code` and `requestId`.
   */
  readonly error?: unknown;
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

/** The options of `fetchHandler`. Its type parameters are the services that each hook needs. */
export interface FetchHandlerOptions<
  RAuthenticate = never,
  RMeta = RAuthenticate,
  RObserve = RAuthenticate,
  RSession = RAuthenticate,
> {
  /** The URL path prefix the tool is served under (`/api`; `""` at the root). */
  readonly base?: string;
  /**
   * Reads a request's credential (ATIP-0007 1.1); without it the deployment takes no credential and serves every request. It
   * is called for every request. When it cannot judge the credential, because something the judgement needs is down (the
   * issuer's keys, a directory), it fails with a `ToolFailure` of a code registered on the tool whose condition is
   * `UNAVAILABLE` (`Unavailable.fail({ message, retryAfter })` of a defined error): the request is answered with that code's
   * status (`503`, `Retry-After` when `retryAfter` is given) and without `meta.operation` (ATIP-0038 1.4), never as one with a
   * missing or an invalid credential. The caller reads the failure's `message` as written, so build it without the cause: no
   * host name, address or secret (`the credential cannot be checked now`, not the error of the directory). A failure of
   * another code or of a code in no registry is a defect, as a throw is: `500` `INTERNAL`.
   */
  readonly authenticate?: (
    request: Request,
  ) => Effect.Effect<Authentication, ToolFailure, RAuthenticate>;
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
  readonly requestMeta?: (
    request: Request,
  ) => Effect.Effect<Record<`x-${string}`, Json>, never, RMeta>;
  /**
   * Called once per request when its response has been built (once the stream has ended, failed or been cancelled by its client, for a stream: exactly once), with the
   * operation it resolved to, the status, the `error.code` of a failure and, when a defect occurred, the first value thrown
   * or the `UndeclaredFailure`; and once, with status `499`, for a request whose caller left before it was answered. The
   * response waits for it, but it cannot change it: a defect of it is reported on
   * `console.error` and goes no further, without the thrown value when that is or wraps an `UndeclaredFailure`. An `UndeclaredFailure` it does not take (no `observe`, a defect of it, or a failure
   * after the client had cancelled a stream) is written as one line on `console.error`. Its `cause` is the raw failure:
   * written as it is to a log or a trace, it can carry a person's text or a secret, so log `operation`, `code` and
   * `requestId`.
   */
  readonly observe?: (event: Observation) => Effect.Effect<void, never, RObserve>;
  /**
   * The time in milliseconds a request body has, counted from when the handler receives the request until its last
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
  readonly session?: (request: Request) => Effect.Effect<string | undefined, never, RSession>;
}

/** The default of `bodyTimeout`, in milliseconds. */
const DEFAULT_BODY_TIMEOUT = 30_000;

/** What a request is observed with whose caller left before it was answered, as Effect's own HTTP servers answer it. */
const CALLER_LEFT = 499;

const DISCOVERY_METHODS = "GET, HEAD, OPTIONS";

/** "A, B and C". */
const listed = (words: ReadonlyArray<string>): string =>
  words.length <= 1
    ? (words[0] ?? "")
    : `${words.slice(0, -1).join(", ")} and ${words.at(-1) ?? ""}`;

/** The text of UTF-8 bytes; `None` for bytes that are none. */
const utf8 = Option.liftThrowable((bytes: Uint8Array) =>
  new TextDecoder("utf-8", { fatal: true }).decode(bytes),
);

/**
 * The HTTP handler of a tool: an Effect for each request, which a host runs inside its own. The host provides the services
 * `R` around it, one value per request if it likes, and every hook, store and operation of that request runs with them,
 * under the span the handler was run under. A host on Effect's `HttpServer` takes the request with
 * `HttpServerRequest.toWeb` and answers with `HttpServerResponse.fromWeb`; one without a runtime uses `toWebHandler`.
 *
 * A caller that leaves interrupts the hooks, the body, the wait on a key in flight and a read. A write or a commit that has
 * begun its effect runs to its end, is recorded under its key and is observed with the answer it had.
 */
export const fetchHandler = <
  RTool = never,
  RAuthenticate = never,
  RMeta = never,
  RObserve = never,
  RSession = never,
>(
  tool: Tool<RTool>,
  options: FetchHandlerOptions<RAuthenticate, RMeta, RObserve, RSession> = {},
): ((
  request: Request,
) => Effect.Effect<Response, never, RTool | RAuthenticate | RMeta | RObserve | RSession>) => {
  type R = RTool | RAuthenticate | RMeta | RObserve | RSession;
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
  const site: Site = { base, cacheControl, catalog, challenge, core, etagOf, surfacePath };
  const resolve = routeResolver(catalog, base);
  let document: JsonObject | undefined;
  const openApiDocument = (): JsonObject => (document ??= openApi(catalog));

  const isOpen = (missing: FailureDetails | undefined, operation: string) =>
    missing === undefined || openList.includes(operation);

  /** The `requestMeta` members of a request; a key outside the extension-member grammar of `meta` (ATIP-0001 1.5) is a defect of the host. */
  const metaOf = (
    request: Request,
    interruptible: Interruptible,
  ): Effect.Effect<JsonObject, never, RMeta> => {
    const { requestMeta } = options;
    if (requestMeta === undefined) return Effect.succeed({});
    return Effect.map(
      hooked(interruptible, () => requestMeta(request)),
      (members) => {
        for (const key of Object.keys(members))
          if (!EXTENSION_MEMBER.test(key))
            throw new Error(
              `requestMeta: ${key} is no extension member of meta (${EXTENSION_MEMBER.source})`,
            );
        return members;
      },
    );
  };

  /**
   * Tells `observe` how a request ended. A defect of `observe` is reported on `console.error` and goes no further: it
   * does not change the response.
   */
  const notify = (exchange: Exchange, status: number): Effect.Effect<void, never, RObserve> =>
    Effect.suspend(() => {
      const { observe } = options;
      if (observe === undefined) return Effect.void;
      exchange.observed = true;
      const [first] = exchange.defects;
      return Effect.suspend(() =>
        observe({
          request: exchange.request,
          ...(exchange.operation === undefined ? {} : { operation: exchange.operation }),
          status,
          ...(exchange.code === undefined ? {} : { code: exchange.code }),
          ...(exchange.defects.length === 0 ? {} : { error: first }),
        }),
      ).pipe(
        // failure-policy: a defect of `observe` is reported on `console.error` and does not change the response
        Effect.catchDefect((thrown) =>
          Console.error(
            "@monotide/atip: observe threw; the response is unchanged",
            ...(holdsUndeclared(thrown) ? [] : [thrown]),
          ).pipe(
            Effect.andThen(
              first instanceof UndeclaredFailure ? Console.error(first.message) : Effect.void,
            ),
          ),
        ),
      );
    });

  /** One request through the steps of ATIP-0038 Table T10, `started` at a time of the clock in nanoseconds. */
  const serve = Effect.fnUntraced(function* (
    exchange: Exchange,
    started: bigint,
    interruptible: Interruptible,
  ): Effect.fn.Return<HttpServerResponse.HttpServerResponse, never, R> {
    const { request } = exchange;
    const { cached, respond, fail, syntax, missingCaller, answerEnvelope, sse, notFound } =
      answering(site, exchange);
    const url = new URL(request.url);
    const path = url.pathname;
    const method = request.method.toUpperCase();
    // 1. the credential: one presented and not valid is refused on every route
    const { authenticate, session: sessionOf } = options;
    const judged =
      authenticate === undefined
        ? undefined
        : // failure-policy: a credential that could not be checked is answered below with the failure's own code
          yield* Effect.result(hooked(interruptible, () => authenticate(request)));
    if (judged !== undefined && Result.isFailure(judged)) {
      // the failure of a retryable code the tool registered, at step 1, with no caller and no operation
      const { failure } = judged;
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
    const authentication = judged?.success;
    if (authentication !== undefined && "refused" in authentication)
      return fail(failureOf("AUTHENTICATION_REQUIRED", authentication.refused), undefined, {
        "www-authenticate": bearer ? `${challenge}, error="invalid_token"` : challenge,
      });
    const missing =
      authentication !== undefined && "missing" in authentication
        ? authentication.missing
        : undefined;
    const caller =
      authentication !== undefined && "caller" in authentication
        ? authentication.caller
        : undefined;
    // the details a request without a caller is answered with where some operation requires one
    const closed =
      missing !== undefined && [...catalog.operations.keys()].some((id) => !isOpen(missing, id))
        ? missing
        : undefined;
    // 2. the route
    const resolved = resolve(path);
    if (resolved.kind === "not-found" || resolved.kind === "required") {
      if (closed !== undefined) return missingCaller(closed);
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
        return HttpServerResponse.empty({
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
        return cached(compact(openapi), openapi, "application/json", {});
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
        return cached(compact(linkset), linkset, "application/linkset+json", {});
      }
      const schema = operationOf(catalog, "schema");
      const queried = { methods: ["GET", "HEAD", "QUERY", "OPTIONS"] } as const;
      const args = { error: resolved.code };
      exchange.operation = "schema";
      const asking: HostContext<never> = {
        interruptible,
        ...(caller === undefined ? {} : { caller }),
        defect: (error) => Effect.sync(() => void exchange.defects.push(error)),
      };
      const answer = yield* tool.handle("http", { operation: "schema", arguments: args }, asking);
      if (answer.kind !== "envelope")
        return yield* Effect.die(new Error("schema answers one envelope"));
      return answerEnvelope(queried, schema, args, built(answer.envelope), url);
    }
    const route = resolved.route;
    // 3. the caller of the route
    if (
      missing !== undefined &&
      route.operations.every((operation) => !isOpen(missing, operation.document.operation))
    )
      return missingCaller(missing);
    // 4. the method
    const queryable: Record<string, string> = route.methods.includes("QUERY")
      ? { "accept-query": "application/json" }
      : {};
    if (method === "OPTIONS")
      return HttpServerResponse.empty({
        headers: {
          allow: route.methods.join(", "),
          link: serviceDesc,
          "cache-control": "no-store",
          ...queryable,
        },
      });
    const selected = method === "HEAD" ? "GET" : method;
    const operation = route.byMethod.get(selected);
    if (operation === undefined)
      return syntax(
        `this route takes ${listed(route.methods.filter((name) => name !== "OPTIONS"))}`,
        "",
        undefined,
        { allow: route.methods.join(", "), ...queryable },
        405,
      );
    const id = operation.document.operation;
    exchange.operation = id;
    // 5. the caller of the operation
    if (missing !== undefined && !isOpen(missing, id)) return missingCaller(missing);
    // 6. body presence and media type: a body its framing announces (a Content-Length over 0, a transfer coding), or
    // one found by reading: a stream whose Content-Length is absent, 0 or no number holds a body when it holds a byte
    const length = request.headers.get("content-length")?.trim();
    const declared = length !== undefined && /^[0-9]+$/u.test(length) ? Number(length) : 0;
    const framed = declared > 0 || request.headers.has("transfer-encoding");
    const sentBody: Body | undefined =
      request.body === null
        ? undefined
        : bodyOf(request.body, request.signal, started, Duration.millis(bodyTimeout));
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
    const probed =
      sentBody === undefined || framed
        ? undefined
        : // failure-policy: a body that is late is answered at step 9, after the checks that need none
          yield* Effect.result(interruptible(sentBody.first));
    // a body whose first byte is not there in time is a body not complete in time, answered at step 9: the checks of steps 6 to 8
    // need no body and come first (ATIP-0038 Table T10)
    const late = probed !== undefined && Result.isFailure(probed);
    const first = probed !== undefined && Result.isSuccess(probed) ? probed.success : undefined;
    const hasBody = framed || late || first !== undefined;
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
        const name = percentDecoded(rawName) ?? rawName;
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
        const value = text === undefined ? undefined : percentDecoded(text);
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
    const max = operation.document.input.maxBytes;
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
    let body: JsonObject = {};
    if (method === "QUERY" || method === "POST" || method === "PATCH") {
      if (declared > max) return tooLarge();
      if (late) return timedOut();
      const whole =
        hasBody && sentBody !== undefined
          ? // failure-policy: each way a body fails is answered below, by its tag
            yield* Effect.result(interruptible(sentBody.rest(first, max)))
          : Result.succeed(new Uint8Array());
      if (Result.isFailure(whole))
        return whole.failure._tag === "BodyExpired" ? timedOut() : tooLarge();
      const raw = whole.success;
      bytes = raw.length;
      // 10. the body is a JSON object
      if (raw.length > 0) {
        const parsed = Option.flatMap(utf8(raw), jsonText);
        if (Option.isNone(parsed))
          return fail(
            failureOf("INPUT_INVALID", {
              message: "the body is not JSON",
              reason: "NOT_JSON",
              field: "",
            }),
            operation,
            queryable,
          );
        if (!isJsonObject(parsed.value))
          return fail(
            failureOf("INPUT_INVALID", {
              message: "the body is not an object",
              reason: "NOT_OBJECT",
              field: "",
            }),
            operation,
            queryable,
          );
        body = parsed.value;
      }
    }
    // 11. reassembly: an argument of another carrier is refused in the body (ATIP-0037 3.2)
    const outside = bodyless(catalog, operation);
    for (const name of Object.keys(body)) {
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
    const args: JsonObject = { ...resolved.params, ...document, ...body };
    const requestId = exchange.extra["x-request-id"];
    const session =
      sessionOf === undefined ? undefined : yield* hooked(interruptible, () => sessionOf(request));
    const context: HostContext<never> = {
      interruptible,
      bytes,
      ...(caller === undefined ? {} : { caller }),
      ...(session === undefined ? {} : { session }),
      ...(typeof requestId === "string" && REQUEST_ID.test(requestId) ? { requestId } : {}),
      defect: (error) =>
        Effect.suspend(() => {
          // `observe` will not get this one: there is none, or a client that cancelled a stream had it called already
          if (
            error instanceof UndeclaredFailure &&
            (options.observe === undefined || exchange.observed)
          )
            return Console.error(error.message);
          exchange.defects.push(error);
          return Effect.void;
        }),
    };
    const answer = yield* tool.handle("http", { operation: id, arguments: args }, context);
    if (answer.kind === "stream")
      return yield* sse(answer.lines, (status) => notify(exchange, status));
    return answerEnvelope(route, operation, args, built(answer.envelope), url);
  });

  /** The response of `request`, its hooks told: `interruptible` is where its caller may still leave. */
  const answered = Effect.fnUntraced(function* (
    request: Request,
    interruptible: Interruptible,
  ): Effect.fn.Return<Response, never, R> {
    const started = yield* Clock.currentTimeNanos;
    const context = yield* Effect.context<never>();
    const exchange: Exchange = {
      request,
      extra: {},
      streaming: false,
      observed: false,
      defects: [],
    };
    // the `Response` is made here: a header it does not take is a defect of the request, which no other place answers
    const sent = (response: HttpServerResponse.HttpServerResponse): Response =>
      HttpServerResponse.toWeb(response, { withoutBody: request.method === "HEAD", context });
    const response = yield* metaOf(request, interruptible).pipe(
      Effect.flatMap((extra) => {
        exchange.extra = extra;
        return serve(exchange, started, interruptible);
      }),
      Effect.map(sent),
      // failure-policy: a defect of `authenticate` or `requestMeta`: the request is answered and `observe` told, never
      // left to the host (ATIP-0038 1.2)
      Effect.catchDefect((thrown) =>
        Effect.sync(() => {
          exchange.defects.push(thrown);
          return sent(
            answering(site, exchange).fail(
              failureOf("INTERNAL", { message: DEFECT_MESSAGE }),
              undefined,
            ),
          );
        }),
      ),
      Effect.onInterrupt(() => notify(exchange, CALLER_LEFT)),
    );
    if (!exchange.streaming) yield* notify(exchange, response.status);
    return response;
  });
  return (request) =>
    Effect.uninterruptibleMask((interruptible) => answered(request, interruptible));
};

/**
 * `handler` as a web handler, `(request) => Promise<Response>`, for a host without an Effect runtime: `Bun.serve`, a
 * worker, a test. It takes any handler of this shape, the host's own around `fetchHandler` included, and `services` are
 * the ones every request shares; a service of one request is provided inside the handler. The request's `signal`
 * interrupts it, and then the answer, which nobody reads, is an empty `499`.
 */
export function toWebHandler(
  handler: (request: Request) => Effect.Effect<Response>,
): (request: Request) => Promise<Response>;
export function toWebHandler<R>(
  handler: (request: Request) => Effect.Effect<Response, never, R>,
  services: Context.Context<R>,
): (request: Request) => Promise<Response>;
export function toWebHandler<R>(
  handler: (request: Request) => Effect.Effect<Response, never, R>,
  services: Context.Context<R> = Context.makeUnsafe(new Map()),
): (request: Request) => Promise<Response> {
  return HttpEffect.toWebHandlerWith<R, R | HttpServerRequest.HttpServerRequest, never>(services)(
    Effect.interruptible(
      Effect.gen(function* () {
        const { source } = yield* HttpServerRequest.HttpServerRequest;
        if (!(source instanceof Request))
          return yield* Effect.die(new Error("toWebHandler expected a Web Request source"));
        return HttpServerResponse.raw(yield* handler(source));
      }),
    ),
  );
}
