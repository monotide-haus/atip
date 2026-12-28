/**
 * The responses of the HTTP binding: an envelope as JSON or inside an RFC 9457 problem with its status (ATIP-0014 Table T3), a
 * cacheable discovery answer, a stream as Server-Sent Events, and the 404 of a path that matches no route.
 */
import { Cause, Effect, Exit, Fiber, Queue, Stream } from "effect";
import { Sse } from "effect/encoding";
import { HttpServerResponse, ProblemDetails } from "effect/http";
import type { Catalog, CatalogOperation } from "../catalog.ts";
import type { FailureDetails } from "../codes.ts";
import {
  type Core,
  type Envelope,
  failureEnvelope,
  failureOf,
  schemaVersionOf,
  unresolved,
} from "../core.ts";
import { compact, isJsonObject, type Json, type JsonObject } from "../json.ts";
import { failureStatus } from "../openapi.ts";
import { splitId } from "../operation.ts";
import { encodeSegment, renderPath, type Route, unresolvedPrefix } from "../routes.ts";
import { renderHttpStep } from "../steps.ts";
import { isValidStreamEventId } from "../wire/index.ts";
import { percentDecoded } from "./input.ts";

/** What one request leaves for `requestMeta` and `observe` while it is answered. */
export interface Exchange {
  readonly request: Request;
  extra: JsonObject;
  operation?: string;
  code?: string;
  streaming: boolean;
  /** Whether `observe` was called: what is reported after that reaches it no more. */
  observed: boolean;
  readonly defects: Array<unknown>;
}

/** What the responses of every request share: the tool and how it is served. */
export interface Site {
  readonly core: Core;
  readonly catalog: Catalog;
  readonly base: string;
  /** The path of the surface segment, `/api/v1`. */
  readonly surfacePath: string;
  /** The `WWW-Authenticate` of a request without a credential. */
  readonly challenge: string;
  /** The `Cache-Control` of a discovery answer. */
  readonly cacheControl: string;
  readonly etagOf: (data: Json) => string;
}

const DISCOVERY_OPERATIONS: ReadonlyArray<string> = ["schema", "skills.list", "skills.get"];

/** The responses of one request: they carry its `requestMeta` members, and leave in it what `observe` is told. */
export const answering = (
  { base, cacheControl, catalog, challenge, core, etagOf, surfacePath }: Site,
  exchange: Exchange,
) => {
  /** A cacheable discovery answer (ATIP-0016 1): `Cache-Control`, `ETag`, and `304` on a matching `If-None-Match`. */
  const cached = (
    body: string,
    data: Json,
    contentType: string,
    headers: Record<string, string>,
  ): HttpServerResponse.HttpServerResponse => {
    const etag = etagOf(data);
    const caching = { "cache-control": cacheControl, etag };
    const weak = (tag: string) => tag.trim().replace(/^W\//u, "");
    const match = exchange.request.headers.get("if-none-match");
    if (
      match !== null &&
      (match.trim() === "*" || match.split(",").some((tag) => weak(tag) === weak(etag)))
    )
      return HttpServerResponse.empty({ status: 304, headers: { ...headers, ...caching } });
    return HttpServerResponse.raw(body, {
      headers: { "content-type": contentType, ...headers, ...caching },
    });
  };

  /** `envelope` with the request's `requestMeta` members in its `meta`. */
  const stamped = (envelope: Envelope): Envelope =>
    Object.keys(exchange.extra).length === 0
      ? envelope
      : { ...envelope, meta: { ...(envelope["meta"] as JsonObject), ...exchange.extra } };
  /** The response of an envelope: JSON on success, an RFC 9457 problem around it on failure (3.1). */
  const respond = (
    status: number,
    envelope: Envelope,
    headers: Record<string, string> = {},
  ): HttpServerResponse.HttpServerResponse => {
    const body = stamped(envelope);
    if (body["ok"] === true)
      return HttpServerResponse.raw(compact(body), {
        status,
        headers: { "content-type": "application/json", "cache-control": "no-store", ...headers },
      });
    const error = body["error"] as JsonObject;
    const code = error["code"] as string;
    exchange.code = code;
    const problem: ProblemDetails.ProblemDetails = {
      type: `${surfacePath}/schema/errors/${code}`,
      title: core.registry.get(code)?.meaning ?? code,
      status,
      detail: error["message"] as string,
      ...body,
    };
    return HttpServerResponse.raw(compact(problem), {
      status,
      headers: {
        "content-type": ProblemDetails.contentType,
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
    route: Pick<Route, "methods">,
    operation: CatalogOperation,
    args: JsonObject,
    envelope: Envelope,
    url: URL,
  ): HttpServerResponse.HttpServerResponse => {
    const { method } = exchange.request;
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
      return respond(status, envelope, headers);
    }
    const meta = envelope["meta"] as JsonObject;
    const verb = splitId(id).verb;
    const page = isJsonObject(meta["page"]) ? meta["page"] : undefined;
    if (
      (method === "GET" || method === "HEAD") &&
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
    return respond(status, envelope, headers);
  };

  /** A line of a stream as one event; an `id` the grammar of an event does not take is left out. */
  const sent = (line: JsonObject): string => {
    const shown =
      line["type"] === "end" && isJsonObject(line["result"])
        ? { ...line, result: stamped(line["result"]) }
        : line;
    const failure = isJsonObject(shown["result"]) ? shown["result"]["error"] : undefined;
    if (isJsonObject(failure) && typeof failure["code"] === "string")
      exchange.code = failure["code"];
    const id = shown["type"] === "event" ? shown["id"] : undefined;
    return Sse.encoder.write({
      _tag: "Event",
      id: typeof id === "string" && isValidStreamEventId(id) ? id : undefined,
      event: String(shown["type"]),
      data: compact(shown),
    });
  };

  /**
   * A started stream as Server-Sent Events (ATIP-0050 1.1). Its response is built before its last line, so it is `ended`
   * once: when the run ends or throws, which its client's stream errors with, or when its client goes away. The lines are
   * taken as they come, not as they are read: a client that stops reading, or a HEAD, which reads none, delays no end.
   */
  const sse = Effect.fnUntraced(function* (
    lines: AsyncIterable<JsonObject>,
    ended: (status: number) => Effect.Effect<void>,
  ): Effect.fn.Return<HttpServerResponse.HttpServerResponse> {
    exchange.streaming = true;
    const unread = exchange.request.method === "HEAD";
    const events = yield* Queue.unbounded<string, unknown>();
    const taking = yield* Stream.fromAsyncIterable(lines, (thrown) => thrown).pipe(
      Stream.runForEach((line) =>
        Effect.sync(() => {
          const event = sent(line);
          if (!unread) Queue.offerUnsafe(events, event);
        }),
      ),
      Effect.onExit((exit) => {
        if (Exit.isFailure(exit) && !Cause.hasInterruptsOnly(exit.cause))
          exchange.defects.push(Cause.squash(exit.cause));
        return Effect.andThen(
          Exit.isSuccess(exit) ? Queue.end(events) : Queue.failCause(events, exit.cause),
          ended(200),
        );
      }),
      Effect.forkDetach({ startImmediately: true }),
    );
    return HttpServerResponse.stream(
      Stream.fromQueue(events).pipe(Stream.encodeText, Stream.ensuring(Fiber.interrupt(taking))),
      { headers: { "content-type": "text/event-stream", "cache-control": "no-store" } },
    );
  });

  /** The 404 of a path that matches no route (ATIP-0037 1.3), with the deepest collection it resolved. */
  const notFound = (path: string): HttpServerResponse.HttpServerResponse => {
    const { collection, clean } = unresolvedPrefix(catalog, base, path);
    if (collection === undefined) {
      const rest = path.startsWith(`${surfacePath}/`)
        ? path.slice(surfacePath.length + 1).split("/")
        : [];
      const only = clean && rest.length === 1 ? percentDecoded(rest[0] as string) : undefined;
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

  return { cached, respond, fail, syntax, missingCaller, answerEnvelope, sse, notFound };
};
