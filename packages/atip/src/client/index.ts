/**
 * The runtime of a generated atip/2 client, `@monotide/atip/client`: it puts each argument where ATIP-0037 3 has it,
 * sends each call once, and answers the envelope (ATIP-0001) or one failure. No promise of it rejects.
 *
 * It uses `fetch`, `encodeURIComponent`, `JSON`, promises and, where present, `TextDecoder`, and builds a URL as text:
 * not every runtime can parse one. It imports no schema library and nothing of the server's side: an app that wants its
 * answers checked passes the generated decoders (`ClientOptions.decode`).
 */
import { isJsonObject, isString, type Json } from "../json.ts";
import { camel } from "./camel.ts";
import type { Meta, WireError } from "./contract-types.ts";
import { fromJsonText } from "./json.gen.ts";
import { frames, type Reply } from "./sse.ts";

export { camel };
export type { Json, Meta, WireError };

/** The error of a failure the server answered with one of `Code`, as it sent it (ATIP-0002 1.1). */
export type OperationError<Code extends string> = Code extends string
  ? WireError & { readonly code: Code }
  : never;

/** What does not fit: a JSON Pointer from the checked value ("" is the value itself), and what was expected and found, by type. */
export interface Mismatch {
  readonly member: string;
  readonly message: string;
}

/** `event` is the data of one stream event; `data` that of a success and of a stream's successful end. */
export type Decode = (
  operation: string,
  part: "data" | "event",
  value: unknown,
) => Mismatch | undefined;

/**
 * The value of a union's selector that the client does not know. It is a string, and equals none of the known ones. It is
 * no branded `string`: such a type compares with every literal, so `if (item.kind === "a")` would keep this arm beside
 * that of `"a"`, whose members could then not be read. `===` and `switch` both leave out the literal type of a string
 * enum. The enum is declared only, so nothing of it is emitted.
 */
declare enum Unlisted {
  value = "\0unlisted",
}
export type { Unlisted };

interface Said {
  readonly message: string;
  /** `true` says that nothing changed (ATIP-0002 1.2). */
  readonly refused: boolean;
  /** `true` says that a repeat is safe. */
  readonly retryable: boolean;
}

/**
 * A failure of the client's own, whose code is in small letters: `unsent` (nothing was sent), `network`, `aborted`,
 * `foreign` (no atip/2 envelope, or output of a `schemaVersion` major the client was not generated for, ATIP-0004;
 * `status` holds the HTTP status), `cut` (a stream without its `end`, ATIP-0045 1.2),
 * `malformed` (the decoders refuse the data of a success or of a stream event) and `unlisted`: the server answered a
 * code the operation does not list, which `answered` holds (ATIP-0005 1.1).
 */
export type ClientError =
  | (Said & {
      readonly code: "unsent" | "network" | "aborted" | "foreign" | "cut";
      readonly status?: number;
      /** What was thrown, where something was. */
      readonly cause?: unknown;
    })
  | (Said & {
      readonly code: "malformed";
      readonly operation: string;
      /** A JSON Pointer to the first mismatch, from the envelope or the stream item: `/data/items/3/title`. */
      readonly member: string;
    })
  | (WireError & { readonly code: "unlisted"; readonly answered: string });

/** A failed answer. */
export type Failure<Code extends string> =
  | {
      readonly ok: false;
      readonly error: OperationError<Code>;
      readonly data?: Json;
      readonly meta: Meta;
    }
  | { readonly ok: false; readonly error: ClientError; readonly meta?: Meta };

/** What a call answers. */
export type Answer<Data, Code extends string> =
  | { readonly ok: true; readonly data: Data; readonly meta: Meta }
  | Failure<Code>;

/**
 * What a stream operation answers: a failure where it refused before it started, else its events as they arrive and,
 * from `end`, the envelope of its `end` item (ATIP-0045 1).
 */
export type StreamAnswer<Event, Data, Code extends string> =
  | {
      readonly ok: true;
      readonly events: AsyncIterable<{ readonly id?: string; readonly data: Event }>;
      /** Reads what is left and answers how the stream ended. */
      end(): Promise<Answer<Data, Code>>;
    }
  | Failure<Code>;

export interface CallOptions {
  readonly signal?: AbortSignal;
  readonly headers?: Readonly<Record<string, string>>;
}

export interface ClientOptions {
  /** The address before `/v1`. */
  readonly baseUrl: string;
  /** Headers of every request; a function is called before each one. */
  readonly headers?:
    | Readonly<Record<string, string>>
    | (() => Readonly<Record<string, string>> | Promise<Readonly<Record<string, string>>>);
  /** The transport; by default the `fetch` in scope when the call is made. */
  readonly fetch?: (
    url: string,
    init: {
      method: string;
      headers: Record<string, string>;
      body?: string;
      signal?: AbortSignal;
    },
  ) => Promise<Reply>;
  /**
   * The decoders `atip-client generate --decoders` writes. With them the `data` of each success, stream event and stream
   * end is checked, and one that does not fit is the failure `malformed`. A call answers the data as it was parsed.
   */
  readonly decode?: Decode;
  /** Told of each failed answer, once. It changes nothing, and what it throws or rejects goes nowhere. */
  readonly onFailure?: (operation: string, error: OperationError<string> | ClientError) => void;
}

/**
 * A route of the generated table. `method` is `GET` for every read, which is sent as `QUERY` when it has body arguments
 * (ATIP-0037 2.1); `path` is the OpenAPI path template; `repeatable` marks a read or a `replay-safe` operation; `codes`
 * index into the table's code names; `majors` are the `schemaVersion` majors its outputs had.
 */
export type Row = readonly [
  method: string,
  path: string,
  repeatable: 0 | 1,
  stream: 0 | 1,
  codes: ReadonlyArray<number>,
  majors: ReadonlyArray<number>,
];

/** The control arguments, which travel in the query string, in this order (ATIP-0037 Table T2). */
const CONTROLS = ["commit", "planDigest", "limit", "cursor", "all", "fields"];

type Args = Readonly<Record<string, unknown>>;
type Result = Answer<Json, string>;

/** A failure of the client's own. */
const failed = (
  code: "unsent" | "network" | "aborted" | "foreign" | "cut",
  message: string,
  retryable: boolean,
  more?: { readonly status?: number; readonly cause?: unknown },
): Failure<never> => ({
  ok: false,
  error: { code, message, refused: code === "unsent", retryable, ...more },
});

const parse = (text: string): Json | undefined => {
  try {
    return fromJsonText(text);
  } catch {
    // failure-policy: a text that is no JSON is no answer of this contract, which the caller's reading says
    return undefined;
  }
};

const isStringArray = (value: Json | undefined): value is ReadonlyArray<string> =>
  Array.isArray(value) && value.every(isString);

const isStepLike = (value: Json): boolean =>
  isJsonObject(value) &&
  typeof value["operation"] === "string" &&
  (value["arguments"] === undefined || isJsonObject(value["arguments"])) &&
  (value["reason"] === undefined || typeof value["reason"] === "string");

const isWarningLike = (value: Json): boolean =>
  isJsonObject(value) &&
  typeof value["code"] === "string" &&
  typeof value["message"] === "string" &&
  (value["field"] === undefined || typeof value["field"] === "string");

const isWorkLike = (value: Json | undefined): boolean =>
  value === undefined ||
  (isJsonObject(value) &&
    typeof value["id"] === "string" &&
    typeof value["state"] === "string" &&
    typeof value["createdAt"] === "string" &&
    typeof value["updatedAt"] === "string");

const isPageLike = (value: Json | undefined): boolean =>
  value === undefined ||
  (isJsonObject(value) &&
    typeof value["returned"] === "number" &&
    (value["nextCursor"] === undefined || typeof value["nextCursor"] === "string") &&
    (value["total"] === undefined || typeof value["total"] === "number"));

const isTruncatedLike = (value: Json | undefined): boolean =>
  value === undefined ||
  (isJsonObject(value) &&
    typeof value["path"] === "string" &&
    typeof value["kept"] === "number" &&
    (value["total"] === undefined || typeof value["total"] === "number") &&
    (value["bytes"] === undefined || typeof value["bytes"] === "number") &&
    (value["maxBytes"] === undefined || typeof value["maxBytes"] === "number"));

const isMeta = (value: Json | undefined): value is Meta =>
  isJsonObject(value) &&
  value["contract"] === "atip/2" &&
  typeof value["contractVersion"] === "string" &&
  typeof value["schemaVersion"] === "string" &&
  typeof value["tool"] === "string" &&
  typeof value["toolVersion"] === "string" &&
  (value["operation"] === undefined || typeof value["operation"] === "string") &&
  (value["output"] === undefined || typeof value["output"] === "string") &&
  (value["context"] === undefined || isJsonObject(value["context"])) &&
  (value["coverage"] === undefined || isJsonObject(value["coverage"])) &&
  (value["fields"] === undefined || isStringArray(value["fields"])) &&
  (value["next"] === undefined ||
    (Array.isArray(value["next"]) && value["next"].every(isStepLike))) &&
  (value["warnings"] === undefined ||
    (Array.isArray(value["warnings"]) && value["warnings"].every(isWarningLike))) &&
  isWorkLike(value["work"]) &&
  isPageLike(value["page"]) &&
  isTruncatedLike(value["truncated"]);

const isHintLike = (value: Json | undefined): boolean =>
  value === undefined ||
  (isJsonObject(value) &&
    (typeof value["text"] === "string" || typeof value["operation"] === "string"));

const isErrorDetailLike = (value: Json): boolean =>
  isJsonObject(value) &&
  typeof value["code"] === "string" &&
  typeof value["message"] === "string" &&
  (value["reason"] === undefined || typeof value["reason"] === "string") &&
  (value["field"] === undefined || typeof value["field"] === "string") &&
  (value["expected"] === undefined || isStringArray(value["expected"])) &&
  (value["suggestions"] === undefined || isStringArray(value["suggestions"])) &&
  isHintLike(value["hint"]);

const isWireError = (value: Json | undefined): value is WireError =>
  isJsonObject(value) &&
  typeof value["code"] === "string" &&
  typeof value["message"] === "string" &&
  typeof value["retryable"] === "boolean" &&
  typeof value["refused"] === "boolean" &&
  (value["reason"] === undefined || typeof value["reason"] === "string") &&
  (value["retryAfter"] === undefined || typeof value["retryAfter"] === "number") &&
  (value["field"] === undefined || typeof value["field"] === "string") &&
  (value["expected"] === undefined || isStringArray(value["expected"])) &&
  (value["suggestions"] === undefined || isStringArray(value["suggestions"])) &&
  (value["received"] === undefined || value["received"] !== null) &&
  isHintLike(value["hint"]) &&
  (value["details"] === undefined ||
    (Array.isArray(value["details"]) && value["details"].every(isErrorDetailLike)));

/**
 * The failure of output whose `schemaVersion` has none of the `majors`, else nothing: within a major a newer minor only
 * adds members (ATIP-0004).
 */
const unread = (
  version: unknown,
  majors: ReadonlyArray<number>,
  status: number,
  safe: boolean,
): Failure<never> | undefined =>
  majors.includes(parseInt(String(version), 10))
    ? undefined
    : failed(
        "foreign",
        `the answer (${status}) has a schemaVersion this client cannot read`,
        safe,
        {
          status,
        },
      );

/** The answer an envelope gives. Its data is not checked here. */
const verdict = (
  envelope: Json | undefined,
  status: number,
  listed: ReadonlyArray<number>,
  names: ReadonlyArray<string>,
  majors: ReadonlyArray<number>,
  safe: boolean,
): Result => {
  if (!isJsonObject(envelope))
    return failed("foreign", `the answer (${status}) is no atip/2 envelope`, safe, { status });
  const meta = envelope["meta"];
  if (!isMeta(meta))
    return failed("foreign", `the answer (${status}) is no atip/2 envelope`, safe, { status });
  const data = envelope["data"];
  if (envelope["ok"] === true) {
    if (data === undefined)
      return failed("foreign", `the answer (${status}) is no atip/2 envelope`, safe, { status });
    const other = unread(meta.schemaVersion, majors, status, safe);
    if (other) return other;
    return { ok: true, data, meta };
  }
  if (envelope["ok"] !== false)
    return failed("foreign", `the answer (${status}) is no atip/2 envelope`, safe, { status });
  const sent = envelope["error"];
  if (!isWireError(sent))
    return failed("foreign", `the answer (${status}) is no atip/2 envelope`, safe, { status });
  // the version is that of `data`: a failure without it is read whatever it says
  const other = data === undefined ? undefined : unread(meta.schemaVersion, majors, status, safe);
  if (other) return other;
  const unlisted = { ...sent, code: "unlisted" as const, answered: sent.code };
  return {
    ok: false,
    error: listed.some((index) => names[index] === sent.code) ? sent : unlisted,
    ...(data === undefined ? {} : { data }),
    meta,
  };
};

/**
 * The client of a table of routes, keyed by operation id: `work-items.get` is `client.workItems.get`. `names` holds the
 * error codes the rows index into.
 */
export const connect = <Client>(
  options: ClientOptions,
  rows: Readonly<Record<string, Row>>,
  names: ReadonlyArray<string>,
): Client => {
  // a path one of these spells is an action's, so no id or parent may spell it (ATIP-0018 1.3 R2)
  const paths = Object.values(rows).map((row) => row[1]);

  const report = (operation: string, error: OperationError<string> | ClientError): void => {
    // inside an executor, a throw of the observer is a rejection too, and both end in the `catch`
    // failure-policy: what the observer throws is dropped: the call's answer stands
    new Promise((done) => done(options.onFailure?.(operation, error))).catch(() => {});
  };

  const send = async (
    operation: string,
    [method, path, repeatable, stream, codes, majors]: Row,
    args: Args,
    per: CallOptions,
  ): Promise<StreamAnswer<unknown, Json, string> | Result> => {
    let url: string;
    let safe: boolean;
    const init: Parameters<NonNullable<ClientOptions["fetch"]>>[1] = { method, headers: {} };
    try {
      const key = args["idempotencyKey"];
      safe = repeatable === 1 || key !== undefined;
      // ATIP-0037 4 steps 1 and 2
      const target = path.replace(/\{(\w+)\}/g, (_, name: string, at: number) => {
        const value = args[name];
        if (
          typeof value !== "string" ||
          !/^[A-Za-z0-9._~:@-]+$/.test(value) ||
          value === "." ||
          value === ".." ||
          paths.includes(path.slice(0, at) + value)
        )
          throw new Error(`${name} cannot travel in a URL path`);
        return encodeURIComponent(value).replace(/%3A/g, ":").replace(/%40/g, "@");
      });
      if (key !== undefined && (typeof key !== "string" || !/^[!-~]{1,255}$/.test(key)))
        throw new Error("idempotencyKey is 1 to 255 visible ASCII characters");
      const query: Array<string> = [];
      for (const name of CONTROLS)
        if (args[name] !== undefined)
          query.push(
            `${name}=${[args[name]]
              .flat()
              .map((piece) => encodeURIComponent(String(piece)))
              .join(",")}`,
          );
      const body: Record<string, unknown> = {};
      for (const name of Object.keys(args))
        if (
          args[name] !== undefined &&
          name !== "idempotencyKey" &&
          !CONTROLS.includes(name) &&
          !path.includes(`{${name}}`)
        )
          body[name] = args[name];
      if (method === "GET" && Object.keys(body).length > 0) init.method = "QUERY";
      url =
        options.baseUrl.replace(/\/$/, "") +
        target +
        (query.length > 0 ? `?${query.join("&")}` : "");
      for (const given of [
        typeof options.headers === "function" ? await options.headers() : options.headers,
        per.headers,
      ])
        for (const [name, value] of Object.entries(given ?? {}))
          init.headers[name.toLowerCase()] = value;
      // these two are the client's own, however the caller spells them
      delete init.headers["content-type"];
      delete init.headers["idempotency-key"];
      if (key !== undefined) init.headers["idempotency-key"] = `"${key.replace(/[\\"]/g, "\\$&")}"`;
      if (init.method !== "GET" && init.method !== "DELETE") {
        // spelled so for Lynx, whose `Request` finds no other spelling and then adds a second type, text/plain
        init.headers["Content-Type"] = "application/json";
        init.body = JSON.stringify(body);
      }
      if (per.signal !== undefined) init.signal = per.signal;
    } catch (cause) {
      const message = cause instanceof Error ? cause.message : "the request could not be made";
      return failed("unsent", message, false, { cause });
    }
    // a request or a stream that stopped short: the caller's doing where its signal says so
    const lost = (code: "network" | "cut", cause?: unknown) =>
      per.signal?.aborted
        ? failed("aborted", "the caller aborted the call", false, { cause })
        : failed(
            code,
            code === "cut" ? "the stream stopped before its end" : "no answer arrived",
            safe,
            { cause },
          );
    // what the decoders refuse in the data of a success or of an event; nothing where it fits or there are none
    const misfit = (
      part: "data" | "event",
      value: unknown,
      meta?: Meta,
    ): Failure<never> | undefined => {
      let found: Mismatch | undefined;
      try {
        found = options.decode?.(operation, part, value);
      } catch {
        // failure-policy: the decoders' throw is answered as `malformed`; it may quote the value, which may be a secret
        found = { member: "", message: "the decoder threw" };
      }
      return (
        found && {
          ok: false,
          error: {
            code: "malformed",
            operation,
            member: `/data${found.member}`,
            message: found.message,
            refused: false,
            retryable: safe,
          },
          ...(meta && { meta }),
        }
      );
    };
    const answerOf = (envelope: Json | undefined, status: number): Result => {
      const answer = verdict(envelope, status, codes, names, majors, safe);
      return (answer.ok && misfit("data", answer.data, answer.meta)) || answer;
    };

    try {
      // called without a receiver: the `fetch` of a browser refuses another one
      const transport: NonNullable<ClientOptions["fetch"]> = options.fetch ?? fetch;
      const reply = await transport(url, init);
      // a stream that refuses before it starts answers one envelope (ATIP-0050 1.2)
      if (stream === 0 || reply.status !== 200)
        return answerOf(parse(await reply.text()), reply.status);

      let outcome: Result | undefined;
      // the first outcome stands; with none given, the caller left the stream
      const settle = (
        answer: Result = failed("aborted", "the caller left the stream", false),
      ): Result => {
        if (outcome === undefined) {
          outcome = answer;
          if (!answer.ok) report(operation, answer.error);
        }
        return outcome;
      };
      const events = (async function* (): AsyncGenerator<
        { readonly id?: string; readonly data: unknown },
        void,
        void
      > {
        try {
          for await (const data of frames(reply)) {
            const item = parse(data);
            // no JSON: not a stream of this contract
            if (!item) return void settle(answerOf(undefined, 200));
            const { type, id, result, schemaVersion, data: event } = isJsonObject(item) ? item : {};
            if (type === "end") return void settle(answerOf(result, 200));
            if (type === "start") {
              // the version of every event after it (ATIP-0045 1.1)
              const other = unread(schemaVersion, majors, 200, safe);
              if (other) return void settle(other);
            }
            if (type === "event") {
              const wrong = misfit("event", event);
              // leaving the loop cancels the request
              if (wrong) return void settle(wrong);
              yield isString(id) ? { id, data: event } : { data: event };
            }
          }
          settle(lost("cut"));
        } catch (cause) {
          settle(lost("cut", cause));
        } finally {
          // there is no outcome here only when the caller left the loop
          settle();
        }
      })();
      return {
        ok: true,
        events,
        end: async () => {
          while (!(await events.next()).done) continue;
          return settle();
        },
      };
    } catch (cause) {
      return lost("network", cause);
    }
  };

  // no prototype: a collection may be named like a member of every object
  type Members = Record<string, unknown>;
  const isMembers = (value: unknown): value is Members =>
    value !== null && (typeof value === "object" || typeof value === "function");
  const client: Members = Object.create(null);
  for (const [operation, row] of Object.entries(rows)) {
    const words = operation.split(".").map(camel);
    const verb = words.pop() ?? "";
    let home = client;
    for (const word of words) {
      const found = home[word];
      const next: Members = isMembers(found) ? found : Object.create(null);
      home[word] = next;
      home = next;
    }
    home[verb] = async (args: Args = {}, per: CallOptions = {}) => {
      const answer = await send(operation, row, args, per);
      if (!answer.ok) report(operation, answer.error);
      return answer;
    };
  }
  // unchecked-cast: the generated client's type names the members that its rows build here
  return client as Client;
};

/**
 * One answer for each page of a list (ATIP-0028 1): the same arguments with the `nextCursor` of the page before, to
 * which a cursor is bound. It ends after the page without a cursor, or after the first failure, which it gives.
 */
export const pages = async function* <Input extends object, Data, Code extends string>(
  operation: (input: Input, options?: CallOptions) => Promise<Answer<Data, Code>>,
  input: Input,
  options?: CallOptions,
): AsyncGenerator<Answer<Data, Code>, void, void> {
  let next = input;
  for (;;) {
    const answer = await operation(next, options);
    yield answer;
    const cursor = answer.ok ? answer.meta.page?.nextCursor : undefined;
    if (cursor === undefined) return;
    next = { ...input, cursor };
  }
};
