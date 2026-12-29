/**
 * The client's runtime over a hand-written route table: what it refuses to send, whose headers win, the failure table of
 * brief F5 with `refused` and `retryable`, the observer, and that no promise of it rejects.
 */
import { describe, expect, test } from "bun:test";
import { type ClientOptions, connect } from "../../src/client/index.ts";
import {
  type Fetch,
  memberOf,
  META,
  NAMES,
  recorder,
  refusal,
  reply,
  type Reply,
  ROWS,
  success,
  type TestClient,
} from "./hand.ts";

const clientOf = (options: Partial<ClientOptions>) =>
  connect<TestClient>({ baseUrl: "https://acme.example/api", ...options }, ROWS, NAMES);

const down: Fetch = () => Promise.reject(new TypeError("connection refused"));

describe("paths", () => {
  test.each<[string, string, Record<string, unknown>]>([
    ["the dot segment", "members.delete", { id: "." }],
    ["the parent segment", "members.delete", { id: ".." }],
    ["a slash", "members.get", { id: "a/b" }],
    ["a space", "members.get", { id: "a b" }],
    ["an empty id", "members.get", { id: "" }],
    ["a number", "members.get", { id: 7 }],
    ["no id", "members.get", {}],
    ["the verb of a collection action", "members.delete", { id: "prune" }],
    ["a parent that is the verb of an action", "comments.list", { parent: "recent" }],
    ["an id that is the verb of a nested action", "comments.get", { parent: "a", id: "prune" }],
  ])("%s answers unsent and nothing is sent", async (_, operation, args) => {
    const { calls, fetch } = recorder();
    const answer = await memberOf(clientOf({ fetch }), operation)?.(args);
    expect(answer).toMatchObject({
      ok: false,
      error: { code: "unsent", refused: true, retryable: false },
    });
    expect(calls).toEqual([]);
  });

  test("a verb of another collection's action is an ordinary id", async () => {
    const { calls, fetch } = recorder();
    await clientOf({ fetch }).members.get({ id: "recent" });
    await clientOf({ fetch }).comments.get({ parent: "prune", id: "a:b@c~d" });
    expect(calls.map((call) => call.url)).toEqual([
      "https://acme.example/api/v1/members/recent",
      "https://acme.example/api/v1/pages/prune/comments/a:b@c~d",
    ]);
  });

  test("a kebab-case word of an id is camel case, and a trailing slash of the base is dropped", async () => {
    const { calls, fetch } = recorder();
    await clientOf({ fetch, baseUrl: "https://acme.example/api/" }).workItems.get({ id: "1" });
    expect(calls[0]?.url).toBe("https://acme.example/api/v1/work-items/1");
  });
});

test("a member that is undefined is in no query, header or body", async () => {
  const { calls, fetch } = recorder();
  const client = clientOf({ fetch });
  await client.members.update({
    id: "7",
    name: undefined,
    idempotencyKey: undefined,
    fields: undefined,
    items: [{ role: "a", note: undefined }],
  });
  await client.members.prune({
    team: "core",
    commit: undefined,
    planDigest: undefined,
    limit: undefined,
    cursor: undefined,
    all: undefined,
  });
  // a read with no body member left is no QUERY
  await client.members.get({ id: "7", team: undefined });
  expect(calls).toEqual([
    {
      url: "https://acme.example/api/v1/members/7",
      method: "PATCH",
      headers: { "Content-Type": "application/json" },
      body: '{"items":[{"role":"a"}]}',
    },
    {
      url: "https://acme.example/api/v1/members/prune",
      method: "POST",
      headers: { "Content-Type": "application/json" },
      body: '{"team":"core"}',
    },
    { url: "https://acme.example/api/v1/members/7", method: "GET", headers: {} },
  ]);
  // without a key a repeat of a write is not safe
  const answer = await clientOf({ fetch: down }).members.create({ idempotencyKey: undefined });
  expect(answer.error.retryable).toBe(false);
});

describe("headers", () => {
  test("a function is called before each request, so a renewed token is used", async () => {
    const { calls, fetch } = recorder();
    let token = 0;
    const client = clientOf({
      fetch,
      headers: () => Promise.resolve({ authorization: `Bearer ${++token}` }),
    });
    await client.members.get({ id: "7" });
    await client.members.get({ id: "7" });
    expect(calls.map((call) => call.headers["authorization"])).toEqual(["Bearer 1", "Bearer 2"]);
  });

  test("the client's content-type and idempotency-key win however the caller spells them", async () => {
    const { calls, fetch } = recorder();
    const client = clientOf({
      fetch,
      headers: { "Content-Type": "text/plain", "IDEMPOTENCY-KEY": "mine", Authorization: "a" },
    });
    await client.members.create(
      { name: "Ada", idempotencyKey: 'k"1\\' },
      { headers: { "content-TYPE": "text/html", "Idempotency-Key": "other", authorization: "b" } },
    );
    await client.members.get({ id: "7" });
    expect(calls[0]?.headers).toEqual({
      authorization: "b",
      "Content-Type": "application/json",
      "idempotency-key": '"k\\"1\\\\"',
    });
    expect(calls[1]?.headers).toEqual({ authorization: "a" });
  });

  test("Lynx, which tells names apart by case, sends one content type", async () => {
    const { calls, fetch } = recorder();
    const client = clientOf({ fetch, headers: { "content-type": "text/plain" } });
    await client.members.create({ name: "Ada" });
    // as lynx-core's Request makes them: names as they come, and text/plain where no "Content-Type" is
    const sent = new Map(Object.entries(calls[0]?.headers ?? {}));
    if (!sent.has("Content-Type")) sent.set("Content-Type", "text/plain;charset=UTF-8");
    expect([...sent].filter(([name]) => name.toLowerCase() === "content-type")).toEqual([
      ["Content-Type", "application/json"],
    ]);
  });
});

describe("transport", () => {
  test("the fetch in scope when the call is made is the default one", async () => {
    const client = clientOf({});
    const { calls, fetch } = recorder();
    const real = globalThis.fetch;
    globalThis.fetch = fetch as unknown as typeof real;
    try {
      await client.members.get({ id: "7" });
    } finally {
      globalThis.fetch = real;
    }
    expect(calls).toHaveLength(1);
  });

  test("a given fetch is called without a receiver, as a browser's fetch must be", async () => {
    const receivers: Array<unknown> = [];
    const fetch = function (this: unknown) {
      receivers.push(this);
      return Promise.resolve(reply(success(null)));
    };
    await clientOf({ fetch }).members.get({ id: "7" });
    expect(receivers).toEqual([undefined]);
  });

  test("the signal of a call reaches fetch", async () => {
    const { calls, fetch } = recorder();
    const { signal } = new AbortController();
    await clientOf({ fetch }).members.get({ id: "7" }, { signal });
    expect(calls[0]?.signal).toBe(signal);
  });
});

describe("answers", () => {
  test("a success is the data with its meta, and members the client does not know do not fail it", async () => {
    const meta = { ...META, page: { returned: 1 }, "x-acme-trace": "t" };
    const { fetch } = recorder(() => reply({ ok: true, data: { id: "7" }, meta, extra: 1 }));
    expect<unknown>(await clientOf({ fetch }).members.get({ id: "7" })).toEqual({
      ok: true,
      data: { id: "7" },
      meta,
    });
  });

  test("a listed or implied code arrives as sent, with its report", async () => {
    const sent = refusal("MEMBER_NOT_FOUND", {
      reason: "NEVER_EXISTED",
      field: "/id",
      "x-acme-hint": 1,
    });
    const { fetch } = recorder(() => reply({ ...sent, data: { seen: 0 } }, 404));
    const answer = await clientOf({ fetch }).members.get({ id: "41" });
    expect<unknown>(answer).toEqual({ ...sent, data: { seen: 0 } });
  });

  test("a code the operation does not list is unlisted, with the code in answered", async () => {
    const { fetch } = recorder(() =>
      reply(refusal("QUOTA_LIMITED", { retryable: true, retryAfter: 5 }), 429),
    );
    const answer = await clientOf({ fetch }).members.get({ id: "7" });
    expect<unknown>(answer.error).toEqual({
      code: "unlisted",
      answered: "QUOTA_LIMITED",
      message: "no",
      refused: true,
      retryable: true,
      retryAfter: 5,
    });
  });

  test.each<[string, unknown, number]>([
    ["a proxy's page", "<html>Bad gateway</html>", 502],
    ["an empty body", "", 204],
    ["JSON that is no envelope", { message: "no" }, 500],
    ["JSON null", null, 200],
    ["a failure without a code", { ok: false, error: {}, meta: { contract: "atip/2" } }, 500],
    ["another contract major", { ok: true, data: 1, meta: { contract: "atip/3" } }, 200],
    ["an envelope without meta", { ok: true, data: 1 }, 200],
  ])("%s is foreign, with its status", async (_, body, status) => {
    const { fetch } = recorder(() => reply(body, status));
    const answer = await clientOf({ fetch }).members.get({ id: "7" });
    expect(answer).toMatchObject({
      ok: false,
      error: { code: "foreign", status, refused: false, retryable: true },
    });
  });

  test("a fetch that throws is network, with what it threw", async () => {
    const answer = await clientOf({ fetch: down }).members.get({ id: "7" });
    expect(answer.error).toMatchObject({ code: "network", refused: false, retryable: true });
    expect(answer.error.cause).toBeInstanceOf(TypeError);
  });

  test("a call the caller aborted is aborted", async () => {
    const controller = new AbortController();
    const fetch: Fetch = () => {
      controller.abort();
      return Promise.reject(new DOMException("aborted", "AbortError"));
    };
    const answer = await clientOf({ fetch }).members.get(
      { id: "7" },
      { signal: controller.signal },
    );
    expect(answer.error).toMatchObject({ code: "aborted", refused: false, retryable: false });
  });
});

describe("the schemaVersion of an answer", () => {
  const meta = (schemaVersion: string) => ({ ...META, schemaVersion });
  const answered = (body: unknown) =>
    clientOf({ fetch: recorder(() => reply(body)).fetch }).members.get({ id: "7" });
  const unreadable = { ok: false, error: { code: "foreign", status: 200, refused: false } };

  test("a newer minor of a known major is read", async () => {
    const body = { ok: true, data: { added: true }, meta: meta("1.7") };
    expect<unknown>(await answered(body)).toEqual(body);
  });

  test.each<[string, object]>([
    ["a success", { ok: true, data: {}, meta: meta("2.0") }],
    ["a failure with data", { ...refusal("MEMBER_NOT_FOUND"), data: {}, meta: meta("2.0") }],
    ["a success that names none", { ok: true, data: {}, meta: { contract: "atip/2" } }],
  ])("%s of output it cannot read is foreign", async (_, body) => {
    expect<unknown>(await answered(body)).toMatchObject(unreadable);
  });

  test("a failure without data is read whatever major it names", async () => {
    const body = { ...refusal("MEMBER_NOT_FOUND"), meta: meta("2.0") };
    expect<unknown>(await answered(body)).toMatchObject({
      ok: false,
      error: { code: "MEMBER_NOT_FOUND" },
    });
  });
});

describe("retryable", () => {
  test.each<[string, "get" | "update" | "create", Record<string, unknown>, boolean]>([
    ["a read", "get", { id: "7" }, true],
    ["a replay-safe write", "update", { id: "7", name: "A" }, true],
    ["a write with a key", "create", { name: "A", idempotencyKey: "k" }, true],
    ["a write without", "create", { name: "A" }, false],
  ])("%s", async (_, verb, args, retryable) => {
    const page = recorder(() => reply("<html></html>", 502));
    for (const fetch of [down, page.fetch])
      expect((await clientOf({ fetch }).members[verb](args)).error.retryable).toBe(retryable);
  });
});

describe("nothing rejects", () => {
  const throwing = () => {
    throw new Error("boom");
  };
  test.each<[string, Partial<ClientOptions>, object | null, string]>([
    ["fetch throws at once", { fetch: throwing }, { name: "A" }, "network"],
    ["fetch gives nothing", { fetch: () => Promise.resolve(undefined as never) }, {}, "network"],
    [
      "the body cannot be read",
      { fetch: () => Promise.resolve({ status: 200, text: throwing }) },
      {},
      "network",
    ],
    ["headers throws", { headers: throwing }, {}, "unsent"],
    ["headers rejects", { headers: () => Promise.reject(new Error("boom")) }, {}, "unsent"],
    ["an argument JSON cannot write", {}, { name: 1n }, "unsent"],
    ["no argument object", {}, null, "unsent"],
    ["a key with a space", {}, { idempotencyKey: "a b" }, "unsent"],
    ["an empty key", {}, { idempotencyKey: "" }, "unsent"],
    ["a key of 256 characters", {}, { idempotencyKey: "k".repeat(256) }, "unsent"],
    ["a key that is no string", {}, { idempotencyKey: 1 }, "unsent"],
  ])("%s", async (_, options, args, code) => {
    const { calls, fetch } = recorder();
    const answer = await clientOf({ fetch, ...options }).members.create(args);
    expect(answer).toMatchObject({ ok: false, error: { code } });
    expect(calls).toEqual([]);
    if (code === "unsent") expect(answer.error.refused).toBe(true);
  });
});

describe("onFailure", () => {
  const observed = (answer: () => Reply) => {
    const seen: Array<[string, string]> = [];
    const client = clientOf({
      fetch: recorder(answer).fetch,
      onFailure: (operation, error) => void seen.push([operation, error.code]),
    });
    return { client, seen };
  };

  test("an answer nobody looks at reaches it once, with the operation's id", async () => {
    const { client, seen } = observed(() => reply("no", 502));
    await client.workItems.get({ id: "1" });
    await client.members.get({ id: ".." });
    expect(seen).toEqual([
      ["work-items.get", "foreign"],
      ["members.get", "unsent"],
    ]);
  });

  test("a success never reaches it", async () => {
    const { client, seen } = observed(() => reply(success(1)));
    await client.members.get({ id: "7" });
    expect(seen).toEqual([]);
  });

  test.each<[string, () => unknown]>([
    [
      "throws",
      () => {
        throw new Error("observer");
      },
    ],
    ["rejects", () => Promise.reject(new Error("observer"))],
  ])("one that %s changes nothing and raises nothing", async (_, onFailure) => {
    const unhandled: Array<unknown> = [];
    const keep = (reason: unknown) => void unhandled.push(reason);
    process.on("unhandledRejection", keep);
    try {
      const sent = refusal("MEMBER_NOT_FOUND");
      const { fetch } = recorder(() => reply(sent, 404));
      expect<unknown>(await clientOf({ fetch, onFailure }).members.get({ id: "7" })).toEqual(sent);
      await new Promise((resolve) => setImmediate(resolve));
      expect(unhandled).toEqual([]);
    } finally {
      process.off("unhandledRejection", keep);
    }
  });
});
