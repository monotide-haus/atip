/**
 * A hand-written route table and replies, for the tests of the runtime that need no server and no generated file. It
 * imports nothing but the client, so it also runs where `URL`, `TextEncoder` and `TextDecoder` are missing.
 */
import { camel } from "../../src/client/camel.ts";
import type { Answer, CallOptions, ClientOptions, Meta, Row } from "../../src/client/index.ts";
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
    readonly refused: boolean;
    readonly retryable: boolean;
    readonly status?: number;
    readonly answered?: string;
    readonly cause?: unknown;
  };
  readonly events: AsyncIterable<{ readonly id?: string; readonly data: unknown }>;
  end(): Promise<Outcome>;
}

export type Call = (args?: object | null, options?: CallOptions) => Promise<Outcome>;

/** `members.list` as `pages` takes it. */
export type ListMembers = (
  input: { readonly team: string; readonly cursor?: string },
  options?: CallOptions,
) => Promise<Answer<{ readonly items: ReadonlyArray<{ readonly id: string }> }, string>>;

/** The members the tests call, of the hand-written table and of the client of `acme`. */
export interface TestClient {
  readonly members: Readonly<Record<"get" | "create" | "update" | "delete" | "purge", Call>> & {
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
  "members.get": ["GET", "/v1/members/{id}", 1, 0, [0]],
  "members.create": ["POST", "/v1/members", 0, 0, []],
  "members.update": ["PATCH", "/v1/members/{id}", 1, 0, [0]],
  "members.delete": ["DELETE", "/v1/members/{id}", 1, 0, [0]],
  "members.purge": ["POST", "/v1/members/purge", 1, 0, []],
  "work-items.get": ["GET", "/v1/work-items/{id}", 1, 0, []],
  "pages.recent": ["GET", "/v1/pages/recent", 1, 0, []],
  "comments.list": ["GET", "/v1/pages/{parent}/comments", 1, 0, []],
  "comments.get": ["GET", "/v1/pages/{parent}/comments/{id}", 1, 0, []],
  "comments.purge": ["POST", "/v1/pages/{parent}/comments/purge", 0, 0, []],
  build: ["POST", "/v1/build", 0, 1, [1, 2]],
};

export const META = { contract: "atip/2" } as const;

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
