/**
 * Checked answers (brief F2, F4, F5): what the client does with the verdict of its decoders. The decoders here are stubs,
 * and the generated ones have their own tests. The cases that must also run without the globals of a phone engine are in
 * cases.ts.
 */
import { describe, expect, test } from "bun:test";
import { type ClientOptions, connect, type Decode, type Unlisted } from "../../src/client/index.ts";
import {
  bytes,
  type Call,
  decoders,
  end,
  event,
  frame,
  memberOf,
  META,
  NAMES,
  recorder,
  refusal,
  type Reply,
  reply,
  ROWS,
  START,
  streamed,
  success,
  type TestClient,
} from "./hand.ts";

const WRONG = { member: "/name", message: "expected string, found number" };
const refuses: Decode = () => WRONG;
const SECRET = "hunter2-do-not-show";
const throws: Decode = (_operation, _part, value) => {
  throw new Error(`cannot read ${JSON.stringify(value)}`);
};

/** A client of the hand-written table, and every failure its `onFailure` is told of. */
const watched = (answer: () => Reply, options: Partial<ClientOptions> = {}) => {
  const seen: Array<[string, unknown]> = [];
  const client = connect<TestClient>(
    {
      baseUrl: "https://acme.example",
      fetch: recorder(answer).fetch,
      onFailure: (operation, error) => void seen.push([operation, error]),
      ...options,
    },
    ROWS,
    NAMES,
  );
  return { client, seen };
};

/** The failure `malformed` in full: it has no other field, so it holds nothing of the value. */
const malformed = (
  operation: string,
  member: string,
  retryable: boolean,
  message: unknown = expect.any(String),
) => ({ code: "malformed", operation, member, message, refused: false, retryable });

describe("a call", () => {
  const calls = Object.entries(ROWS).filter(([, row]) => row[3] === 0);

  test.each(calls)("with decode, a wrong answer of %s is malformed", async (operation) => {
    const { client } = watched(() => reply(success({ name: 7 })), { decode: refuses });
    const call = memberOf(client, operation) as Call;
    const answer = await call({ id: "x", parent: "x" });
    expect(answer.ok).toBe(false);
    expect(answer.error).toMatchObject({ code: "malformed", operation, member: "/data/name" });
  });

  test("an answer that fits arrives as parsed, with what no decoder declares", async () => {
    const data = { name: "Ada", added: { deep: [{ more: true }] }, kind: "not-known-yet" };
    const checked: Array<Array<unknown>> = [];
    const { client, seen } = watched(() => reply(success(data)), {
      decode: (...given) => void checked.push(given),
    });
    expect<unknown>(await client.members.get({ id: "7" })).toEqual(success(data));
    expect(checked).toEqual([["members.get", "data", data]]);
    expect(seen).toEqual([]);
  });

  test("a failure holds the pointer and meta, reaches onFailure once, and is retryable where a repeat is safe", async () => {
    const { client, seen } = watched(() => reply(success({ name: 7 })), { decode: refuses });
    const create = { team: "core", name: "Grace" };
    const rows = [
      ["members.get", true, await client.members.get({ id: "7" })],
      ["members.create", false, await client.members.create(create)],
      ["members.create", true, await client.members.create({ ...create, idempotencyKey: "k-1" })],
    ] as const;
    for (const [operation, retryable, answer] of rows)
      expect<unknown>(answer).toEqual({
        ok: false,
        error: malformed(operation, "/data/name", retryable, WRONG.message),
        meta: META,
      });
    expect(seen).toEqual(rows.map(([operation, , answer]) => [operation, answer.error]));
  });

  test("a decode that throws answers a failure with nothing of what it threw", async () => {
    const { client, seen } = watched(() => reply(success({ name: SECRET })), { decode: throws });
    const answer = await client.members.get({ id: "7" });
    expect<unknown>(answer).toEqual({
      ok: false,
      error: malformed("members.get", "/data", true),
      meta: META,
    });
    expect(seen).toHaveLength(1);
    expect(JSON.stringify([answer, answer.error.message, seen])).not.toContain(SECRET);
  });

  test("the error and data of a failure, and what is no envelope, are not checked", async () => {
    const sent = { ...refusal("MEMBER_NOT_FOUND"), data: { name: 7 } };
    const refused = watched(() => reply(sent, 404), { decode: refuses });
    expect<unknown>(await refused.client.members.get({ id: "7" })).toEqual(sent);
    const page = watched(() => reply("<html>", 502), { decode: refuses });
    expect((await page.client.members.get({ id: "7" })).error.code).toBe("foreign");
  });

  test("`decode` is one function, not one for each operation", async () => {
    const { client } = watched(() => reply(success(null)), {
      // @ts-expect-error an object of decoders is no `Decode` (`bun run typecheck`)
      decode: { "members.get": () => undefined },
    });
    // and a caller without types gets no unchecked answer
    expect((await client.members.get({ id: "7" })).error.code).toBe("malformed");
  });
});

describe("a stream", () => {
  const items = (...steps: ReadonlyArray<unknown>) =>
    START + steps.map((step) => frame(event({ step }))).join("");
  const done = frame(end(success({ artifacts: 2 })));
  const stepsAreNumbers = decoders({
    "build event": ["step", "number"],
    "build data": ["artifacts", "number"],
  });

  const read = async (events: AsyncIterable<{ readonly data: unknown }>) => {
    const seen: Array<unknown> = [];
    for await (const item of events) seen.push(item.data);
    return seen;
  };

  test("good events and a good end pass, each under its part", async () => {
    const parts: Array<string> = [];
    const { client, seen } = watched(() => streamed([bytes(items(1, 2) + done)]).answer, {
      decode: (operation, part, value) => {
        parts.push(`${operation} ${part}`);
        return stepsAreNumbers(operation, part, value);
      },
    });
    const started = await client.build();
    expect(await read(started.events)).toEqual([{ step: 1 }, { step: 2 }]);
    expect<unknown>(await started.end()).toEqual(success({ artifacts: 2 }));
    expect(parts).toEqual(["build event", "build event", "build data"]);
    expect(seen).toEqual([]);
  });

  test("a wrong third event: two are yielded, the request is cancelled and end() names the member", async () => {
    // left open: only a cancel ends the request
    const { answer, state } = streamed([bytes(items(1, 2, "three", 4))], true);
    const { client, seen } = watched(() => answer, { decode: stepsAreNumbers });
    const started = await client.build();
    expect(await read(started.events)).toEqual([{ step: 1 }, { step: 2 }]);
    expect(state.cancelled).toBe(true);
    const failure = {
      ok: false,
      error: malformed("build", "/data/step", false, "expected number, found string"),
    };
    expect<unknown>(await started.end()).toEqual(failure);
    expect<unknown>(await started.end()).toEqual(failure);
    expect(seen).toEqual([["build", failure.error]]);
  });

  test("end() alone stops at the wrong event, and a keyed stream may be repeated", async () => {
    const { answer, state } = streamed([bytes(items("one"))], true);
    const { client } = watched(() => answer, { decode: stepsAreNumbers });
    const started = await client.build({ idempotencyKey: "k" });
    expect<unknown>((await started.end()).error).toEqual(
      malformed("build", "/data/step", true, "expected number, found string"),
    );
    expect(state.cancelled).toBe(true);
  });

  test("wrong data of a successful end makes end() malformed, after every event", async () => {
    const wrong = frame(end(success({ artifacts: "two" })));
    const { client, seen } = watched(() => streamed([bytes(items(1) + wrong)]).answer, {
      decode: stepsAreNumbers,
    });
    const started = await client.build();
    expect(await read(started.events)).toEqual([{ step: 1 }]);
    const outcome = await started.end();
    expect<unknown>(outcome).toEqual({
      ok: false,
      error: malformed("build", "/data/artifacts", false),
      meta: META,
    });
    expect(seen).toEqual([["build", outcome.error]]);
  });

  test("the data of a failed end is not checked", async () => {
    const failed = { ...refusal("BUILD_FAILED", { refused: false }), data: { artifacts: "none" } };
    const { client } = watched(() => streamed([bytes(START + frame(end(failed)))]).answer, {
      decode: refuses,
    });
    expect<unknown>(await (await client.build()).end()).toEqual(failed);
  });

  test("a decode that throws at an event yields nothing and quotes nothing", async () => {
    const { client, seen } = watched(() => streamed([bytes(items(SECRET) + done)]).answer, {
      decode: throws,
    });
    const started = await client.build();
    expect(await read(started.events)).toEqual([]);
    const outcome = await started.end();
    expect<unknown>(outcome.error).toEqual(malformed("build", "/data", false));
    expect(JSON.stringify([outcome, outcome.error.message, seen])).not.toContain(SECRET);
  });
});

type Item =
  | { readonly kind: "note"; readonly text: string }
  | { readonly kind: "link"; readonly url: string }
  | { readonly kind: Unlisted };

/** What `bun run typecheck` holds: `===` and `switch` on a known value each narrow to its arm. */
const textOf = (item: Item): string => {
  if (item.kind === "note") return item.text;
  switch (item.kind) {
    case "link":
      return item.url;
    default: {
      // @ts-expect-error the arm of an unknown kind is left, so an exhaustiveness check without it does not compile
      const missed: never = item;
      return Object(missed).kind;
    }
  }
};

test("a union with `Unlisted` narrows its known arms, and asks for the unknown one", () => {
  const items: ReadonlyArray<Item> = [
    { kind: "note", text: "a" },
    { kind: "link", url: "b" },
    JSON.parse('{"kind":"poll"}'),
  ];
  expect(items.map(textOf)).toEqual(["a", "b", "poll"]);
});
