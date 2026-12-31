/**
 * A hand-written route table, replies and decoders, for the tests of the runtime that need no server and no generated
 * file. It imports nothing but the client, so it also runs where `URL`, `TextEncoder` and `TextDecoder` are missing.
 */
import { camel } from "../../src/client/camel.ts";
import type {
  Answer,
  CallOptions,
  ClientOptions,
  Decode,
  Meta,
  Row,
} from "../../src/client/index.ts";
import type { Reply } from "../../src/client/sse.ts";

export type { Reply };
export type Fetch = NonNullable<ClientOptions["fetch"]>;
export type Init = Parameters<Fetch>[1];

/** An answer as the tests read it, whatever its operation. */
export interface Outcome {
  readonly ok: boolean;
  readonly data: Readonly<Record<string, unknown>>;
  readonly meta: Meta;
  readonly error: {
    readonly code: string;
    readonly message: string;
    readonly refused: boolean;
    readonly retryable: boolean;
    readonly operation?: string;
    readonly member?: string;
    readonly status?: number;
    readonly answered?: string;
    readonly cause?: unknown;
  };
  readonly events: AsyncIterable<{ readonly id?: string; readonly data: unknown }>;
  end(): Promise<Outcome>;
}

/**
 * A stand-in for generated decoders. Under `<operation> <part>` it knows one member of the value and that member's
 * type; any other operation or part is unknown to it.
 */
export const decoders =
  (shapes: Readonly<Record<string, readonly [member: string, type: string]>>): Decode =>
  (operation, part, value) => {
    const shape = shapes[`${operation} ${part}`];
    if (shape === undefined) return { member: "", message: "unknown to the decoders" };
    const [member, type] = shape;
    const found = typeof Object(value)[member];
    return found === type
      ? undefined
      : { member: `/${member}`, message: `expected ${type}, found ${found}` };
  };

export type Call = (args?: object | null, options?: CallOptions) => Promise<Outcome>;

/** `members.list` as `pages` takes it. */
export type ListMembers = (
  input: { readonly team: string; readonly cursor?: string },
  options?: CallOptions,
) => Promise<Answer<{ readonly items: ReadonlyArray<{ readonly id: string }> }, string>>;

/** The members the tests call, of the hand-written table and of the client of `acme`. */
export interface TestClient {
  readonly members: Readonly<Record<"get" | "create" | "update" | "delete" | "prune", Call>> & {
    readonly list: ListMembers;
  };
  readonly comments: Readonly<Record<"get", Call>>;
  readonly workItems: Readonly<Record<"get", Call>>;
  readonly deploys: Readonly<Record<"create", Call>>;
  readonly build: Call;
}

/** `createClient` of a generated file, whose `Client` type the tests do not import. */
export type CreateClient = (options: ClientOptions) => TestClient;

/** The function of a client that calls `operation`, or `undefined` where it has none. */
export const memberOf = (client: object, operation: string): Call | undefined => {
  let found: unknown = client;
  for (const word of operation.split("."))
    found = (found as Readonly<Record<string, unknown>> | undefined)?.[camel(word)];
  return found as Call | undefined;
};

/** The credential `acme` takes. */
export const TOKEN = "Bearer example-token";

export const NAMES: ReadonlyArray<string> = ["MEMBER_NOT_FOUND", "BUILD_FAILED", "INPUT_INVALID"];

export const ROWS: Readonly<Record<string, Row>> = {
  "members.get": ["GET", "/v1/members/{id}", 1, 0, [0], [1]],
  "members.create": ["POST", "/v1/members", 0, 0, [], [1]],
  "members.update": ["PATCH", "/v1/members/{id}", 1, 0, [0], [1]],
  "members.delete": ["DELETE", "/v1/members/{id}", 1, 0, [0], [1]],
  "members.prune": ["POST", "/v1/members/prune", 1, 0, [], [1]],
  "work-items.get": ["GET", "/v1/work-items/{id}", 1, 0, [], [1]],
  "pages.recent": ["GET", "/v1/pages/recent", 1, 0, [], [1]],
  "comments.list": ["GET", "/v1/pages/{parent}/comments", 1, 0, [], [1]],
  "comments.get": ["GET", "/v1/pages/{parent}/comments/{id}", 1, 0, [], [1]],
  "comments.prune": ["POST", "/v1/pages/{parent}/comments/prune", 0, 0, [], [1]],
  build: ["POST", "/v1/build", 0, 1, [1, 2], [1]],
};

export const META = {
  contract: "atip/2",
  contractVersion: "2.0",
  schemaVersion: "1.0",
  tool: "members",
  toolVersion: "1.0.0",
} as const;

export const success = (data: unknown) => ({ ok: true, data, meta: META });

export const refusal = (code: string, more: Readonly<Record<string, unknown>> = {}) => ({
  ok: false,
  error: { code, message: "no", refused: true, retryable: false, ...more },
  meta: META,
});

export const reply = (body: unknown, status = 200): Reply => ({
  status,
  text: () => Promise.resolve(typeof body === "string" ? body : JSON.stringify(body)),
});

/** A `fetch` that answers every request with `answer` and keeps what it was asked. */
export const recorder = (answer: () => Reply = () => reply(success(null))) => {
  const calls: Array<Init & { readonly url: string }> = [];
  const fetch: Fetch = (url, init) => {
    calls.push({ url, ...init });
    return Promise.resolve(answer());
  };
  return { calls, fetch };
};

export const bytes = (text: string) => new Uint8Array(Buffer.from(text));
export const event = (data: unknown, id?: string) => ({
  type: "event",
  ...(id === undefined ? {} : { id }),
  data,
});
export const end = (result: unknown) => ({ type: "end", result });
/** An item as the HTTP binding frames it (ATIP-0050 1.1). */
export const frame = (item: { readonly type: string; readonly [member: string]: unknown }) =>
  `event: ${item.type}\ndata: ${JSON.stringify(item)}\n\n`;
export const START = frame({ type: "start", schemaVersion: "1.0" });

/** A stream reply of the given chunks; `open` leaves it unfinished until it is cancelled. */
export const streamed = (chunks: ReadonlyArray<Uint8Array>, open = false) => {
  const state = { cancelled: false };
  const body = new ReadableStream<Uint8Array>({
    start(controller) {
      for (const chunk of chunks) controller.enqueue(chunk);
      if (!open) controller.close();
    },
    cancel() {
      state.cancelled = true;
    },
  });
  const answer: Reply = {
    status: 200,
    text: () => Promise.resolve(Buffer.concat(chunks).toString()),
    body,
  };
  return { answer, state };
};
