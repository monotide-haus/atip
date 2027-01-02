/**
 * The passing and failing cases of brief F4 to F8 against the reference tool, with its generated client, and those of
 * checked answers (named `decode`) with stub decoders. They run in the test process (cases.test.ts) and again in one
 * without the globals and the code building that brief F9 and F7 name (without-globals.ts), so they use none of them
 * and no test runner.
 */
import assert from "node:assert/strict";
import { readdirSync, readFileSync } from "node:fs";
import { join } from "node:path";
import { type ClientOptions, pages } from "../../src/client/index.ts";
import {
  type CreateClient,
  decoders,
  type Fetch,
  memberOf,
  META,
  type Outcome,
  recorder,
  refusal,
  reply,
  success,
  TOKEN,
} from "./hand.ts";

export interface Env {
  readonly createClient: CreateClient;
  /** A served `acme`, up to and without `/v1`. */
  readonly baseUrl: string;
}

const clientOf = ({ createClient, baseUrl }: Env, options: Partial<ClientOptions> = {}) =>
  createClient({ baseUrl, headers: { authorization: TOKEN }, ...options });

/** A client of `env` whose requests are counted on their way to the server. */
const watched = (env: Env) => {
  const calls: Array<{ url: string; body?: string }> = [];
  const forward: Fetch = (url, init) => {
    calls.push({ url, ...init });
    return fetch(url, init);
  };
  return { calls, client: clientOf(env, { fetch: forward }) };
};

const HTTP = join(import.meta.dir, "../../../../examples/http");

/** The recorded refusals a route answers before an operation is known, by the operation of their request. */
const ROUTED: Readonly<Record<string, string>> = {
  "QUERY /api/v1/members": "members.list",
  "POST /api/v1/members/prune": "members.prune",
  "GET /api/v1/members/7": "members.get",
};

/** The codes that acme's own document of `operation` lists, of the catalog the client is made from. */
const codesOf = async (env: Env, operation: string): Promise<ReadonlyArray<string>> => {
  const answer = await fetch(`${env.baseUrl}/v1/schema`, {
    method: "QUERY",
    headers: { authorization: TOKEN, "content-type": "application/json" },
    body: JSON.stringify({ operation }),
  });
  const { data } = (await answer.json()) as {
    readonly data: { readonly operation: string; readonly errors?: ReadonlyArray<string> };
  };
  assert.equal(data.operation, operation);
  return data.errors ?? [];
};

const everyRecordedRefusal = async (env: Env) => {
  let replayed = 0;
  for (const file of readdirSync(HTTP)) {
    if (!file.endsWith(".json")) continue;
    const session = JSON.parse(readFileSync(join(HTTP, file), "utf8"));
    for (const { request, response } of session.exchanges ?? []) {
      const sent = response.body;
      if (typeof sent !== "object" || sent?.ok !== false) continue;
      const operation: string | undefined =
        sent.meta.operation ?? ROUTED[`${request.method} ${request.path}`];
      if (operation === undefined) continue;
      // a code only the operation document lists that the session puts in the place of acme's own
      const replaced = session.catalog?.operations?.find(
        (document: { readonly operation: string }) => document.operation === operation,
      );
      const { code } = sent.error;
      const unlisted =
        replaced?.errors?.includes(code) === true &&
        !(await codesOf(env, operation)).includes(code);
      const expected = unlisted ? { ...sent.error, code: "unlisted", answered: code } : sent.error;
      const seen: Array<[string, unknown]> = [];
      const client = clientOf(env, {
        fetch: recorder(() => reply(sent, response.status)).fetch,
        onFailure: (id, error) => void seen.push([id, error]),
      });
      const member = memberOf(client, operation);
      // an operation the HTTP catalog does not have
      if (member === undefined) continue;
      const answer = await member({ id: "x", parent: "x" });
      const where = `${file}: ${operation} ${code}`;
      assert.equal(answer.ok, false, where);
      // as sent: the code, the reason, the field and all the rest
      assert.deepEqual(answer.error, expected, where);
      assert.deepEqual(answer.meta, sent.meta, where);
      assert.deepEqual(answer.data, sent.data, where);
      assert.deepEqual(seen, [[operation, expected]], where);
      replayed++;
    }
  }
  assert.ok(replayed > 30, `only ${replayed} recorded refusals were replayed`);
};

const events = async (started: Outcome) => {
  const seen: Array<unknown> = [];
  for await (const event of started.events) seen.push(event.data);
  return seen;
};

export const cases: ReadonlyArray<readonly [name: string, run: (env: Env) => Promise<void>]> = [
  [
    "F4: a call answers the data with its meta, and fields with two paths is answered",
    async (env) => {
      const client = clientOf(env);
      const one = await client.members.get({ id: "7" });
      assert.equal(one.ok, true);
      assert.equal(one.data.name, "Ada Lovelace");
      assert.equal(one.meta.operation, "members.get");
      const cut = await client.members.get({ id: "7", fields: ["name", "profile.name"] });
      assert.equal(cut.ok, true, JSON.stringify(cut));
      assert.deepEqual(cut.data, {
        id: "7",
        name: "Ada Lovelace",
        profile: { name: "Ada Lovelace" },
      });
    },
  ],
  [
    "F4: a token renewed between two calls is used",
    async (env) => {
      const tokens = ["Bearer stale", TOKEN];
      const client = clientOf(env, {
        headers: () => ({ authorization: tokens.shift() ?? TOKEN }),
      });
      const first = await client.members.get({ id: "7" });
      assert.equal(first.error?.code, "AUTHENTICATION_REQUIRED");
      assert.equal((await client.members.get({ id: "7" })).ok, true);
    },
  ],
  [
    "F4: an id that cannot travel is unsent and fetch is not called",
    async (env) => {
      const { calls, client } = watched(env);
      for (const id of ["..", ".", "a/b", "prune"]) {
        const answer = await client.members.delete({ id });
        assert.equal(answer.error.code, "unsent", id);
        assert.equal(answer.error.refused, true, id);
      }
      assert.equal(calls.length, 0);
    },
  ],
  ["F5: every recorded HTTP refusal arrives as sent", everyRecordedRefusal],
  [
    "F5: an unlisted code, a proxy's page and a fetch that throws are told apart, and none rejects",
    async (env) => {
      const answerOf = async (fetch: Fetch) =>
        (await clientOf(env, { fetch }).members.get({ id: "7" })).error;
      const unlisted = await answerOf(recorder(() => reply(refusal("BUILD_FAILED"), 500)).fetch);
      assert.deepEqual([unlisted.code, unlisted.answered], ["unlisted", "BUILD_FAILED"]);
      const page = await answerOf(recorder(() => reply("<html>Bad gateway</html>", 502)).fetch);
      assert.deepEqual([page.code, page.status, page.refused], ["foreign", 502, false]);
      const thrown = new Error("offline");
      const lost = await answerOf(() => {
        throw thrown;
      });
      assert.deepEqual([lost.code, lost.cause, lost.refused], ["network", thrown, false]);
    },
  ],
  [
    "F5: a failure nobody looks at reaches onFailure once, a success never, and a throwing one changes nothing",
    async (env) => {
      const seen: Array<string> = [];
      const client = clientOf(env, {
        onFailure: (operation, error) => {
          seen.push(`${operation} ${error.code}`);
          throw new Error("observer");
        },
      });
      await client.members.get({ id: "7" });
      await client.members.get({ id: "41" });
      assert.deepEqual(seen, ["members.get MEMBER_NOT_FOUND"]);
      const quiet = clientOf(env, { onFailure: () => Promise.reject(new Error("observer")) });
      assert.equal((await quiet.members.get({ id: "41" })).error.code, "MEMBER_NOT_FOUND");
    },
  ],
  [
    "F5: a lost connection is retryable on a read and a keyed or replay-safe write, not on another write",
    async (env) => {
      const client = clientOf(env, { fetch: () => Promise.reject(new TypeError("reset")) });
      const retryable = async (answer: Promise<Outcome>) => (await answer).error.retryable;
      assert.equal(await retryable(client.members.get({ id: "7" })), true);
      assert.equal(await retryable(client.members.update({ id: "7", name: "Ada" })), true);
      const create = { team: "core", name: "Grace" };
      assert.equal(await retryable(client.members.create(create)), false);
      assert.equal(
        await retryable(client.members.create({ ...create, idempotencyKey: "k-1" })),
        true,
      );
    },
  ],
  [
    "F6: a repeat with the same key replays the first answer, and a key with a space is unsent",
    async (env) => {
      const { calls, client } = watched(env);
      const input = { environment: "staging", idempotencyKey: "release-42" };
      const first = await client.deploys.create(input);
      assert.equal(first.ok, true, JSON.stringify(first));
      assert.deepEqual(await client.deploys.create(input), first);
      const spaced = await client.deploys.create({ ...input, idempotencyKey: "release 42" });
      assert.equal(spaced.error.code, "unsent");
      assert.equal(calls.length, 2);
    },
  ],
  [
    "F6: a commit with the digest of the preview is carried out, and an old digest is PLAN_STALE",
    async (env) => {
      const client = clientOf(env);
      const input = { team: "core", before: "2020-01-01" };
      const plan = await client.members.prune(input);
      assert.equal(plan.ok, true);
      assert.equal(plan.data.committed, false);
      const stale = await client.members.prune({
        ...input,
        commit: true,
        planDigest: `sha256:${"0".repeat(64)}`,
      });
      assert.deepEqual([stale.error.code, stale.error.refused], ["PLAN_STALE", true]);
      const done = await client.members.prune({
        ...input,
        commit: true,
        planDigest: plan.data.planDigest,
      });
      assert.equal(done.ok, true, JSON.stringify(done));
      assert.equal(done.data.committed, true);
    },
  ],
  [
    "F7: the members arrive on two pages, each once",
    async (env) => {
      const { calls, client } = watched(env);
      const answers = [];
      for await (const answer of pages(client.members.list, { team: "core" })) answers.push(answer);
      assert.equal(answers.length, 2);
      const [first, second] = answers;
      assert.ok(first?.ok === true && second?.ok === true, JSON.stringify(answers));
      const ids = [...first.data.items, ...second.data.items].map((item) => item.id);
      assert.equal(ids.length, first.meta.page?.total);
      assert.equal(new Set(ids).size, ids.length);
      // the same arguments, with the cursor of the page before
      assert.ok(!calls[0]?.url.includes("cursor="));
      assert.ok(calls[1]?.url.includes(`cursor=${first.meta.page?.nextCursor}`));
      assert.equal(calls[1]?.body, calls[0]?.body);
    },
  ],
  [
    "F7: a foreign cursor yields one CURSOR_INVALID and ends",
    async (env) => {
      const codes: Array<string> = [];
      const client = clientOf(env);
      const input = { team: "core", cursor: "bm9wZQ" };
      for await (const answer of pages(client.members.list, input))
        codes.push(answer.ok ? "ok" : answer.error.code);
      assert.deepEqual(codes, ["CURSOR_INVALID"]);
    },
  ],
  [
    "F7: a failure after a page is yielded and ends the pages",
    async (env) => {
      const answers = [
        { ...success({ items: [] }), meta: { ...META, page: { returned: 0, nextCursor: "c" } } },
        refusal("CURSOR_INVALID"),
      ];
      const { calls, fetch } = recorder(() => reply(answers.shift()));
      const seen: Array<boolean> = [];
      const client = clientOf(env, { fetch });
      for await (const answer of pages(client.members.list, { team: "core" })) seen.push(answer.ok);
      assert.deepEqual(seen, [true, false]);
      assert.equal(calls.length, 2);
    },
  ],
  [
    "F8: the events of build arrive, and end() holds the report",
    async (env) => {
      const started = await clientOf(env).build({ verbose: 2 });
      assert.equal(started.ok, true, JSON.stringify(started));
      assert.deepEqual(await events(started), [
        { step: "compile", status: "started" },
        { step: "compile", status: "done" },
        { step: "link", status: "done" },
      ]);
      const end = await started.end();
      assert.equal(end.ok, true);
      assert.deepEqual(end.data, { artifacts: 2 });
    },
  ],
  [
    "F8: a refusal before the start is an ordinary failure",
    async (env) => {
      const answer = await clientOf(env).build({ bogus: true });
      assert.equal(answer.ok, false);
      assert.equal(answer.error.code, "INPUT_INVALID");
      assert.equal(answer.events, undefined);
    },
  ],
  [
    "F8: a build that fails under status 200 is BUILD_FAILED",
    async (env) => {
      const started = await clientOf(env).build({ verbose: 0 });
      assert.equal(started.ok, true);
      const end = await started.end();
      assert.deepEqual([end.ok, end.error.code, end.error.refused], [false, "BUILD_FAILED", false]);
      assert.deepEqual(end.data, { artifacts: 0 });
    },
  ],
  [
    "F8: a stream without its end is cut",
    async (env) => {
      const text = 'data: {"type":"event","data":1}\n\n';
      const client = clientOf(env, { fetch: recorder(() => reply(text)).fetch });
      const started = await client.build();
      assert.deepEqual(await events(started), [1]);
      assert.equal((await started.end()).error.code, "cut");
    },
  ],
  [
    "F8: a caller who leaves the loop gets aborted",
    async (env) => {
      const started = await clientOf(env).build({ verbose: 2 });
      for await (const _event of started.events) break;
      assert.equal((await started.end()).error.code, "aborted");
    },
  ],
  [
    "decode: a success that fits arrives as without decoders, and a refusal as sent",
    async (env) => {
      const client = clientOf(env, {
        decode: decoders({ "members.get data": ["name", "string"] }),
      });
      const checked = await client.members.get({ id: "7" });
      assert.equal(checked.ok, true, JSON.stringify(checked));
      assert.deepEqual(checked.data, (await clientOf(env).members.get({ id: "7" })).data);
      assert.equal((await client.members.get({ id: "41" })).error.code, "MEMBER_NOT_FOUND");
    },
  ],
  [
    "decode: a member of another type and an unknown operation are malformed, told once",
    async (env) => {
      const seen: Array<[string, unknown]> = [];
      const client = clientOf(env, {
        decode: decoders({ "members.get data": ["name", "number"] }),
        onFailure: (operation, error) => void seen.push([operation, error]),
      });
      const wrong = await client.members.get({ id: "7" });
      assert.deepEqual(wrong.error, {
        code: "malformed",
        operation: "members.get",
        member: "/data/name",
        message: "expected number, found string",
        refused: false,
        retryable: true,
      });
      assert.equal(wrong.meta.operation, "members.get");
      assert.deepEqual(seen, [["members.get", wrong.error]]);
      const older = clientOf(env, { decode: decoders({}) });
      const unknown = (await older.members.get({ id: "7" })).error;
      assert.deepEqual([unknown.code, unknown.member], ["malformed", "/data"]);
    },
  ],
  [
    "decode: a decode that throws answers a failure and rejects nothing",
    async (env) => {
      const client = clientOf(env, {
        decode: () => {
          throw new Error("Ada Lovelace");
        },
      });
      const answer = await client.members.get({ id: "7" });
      assert.deepEqual([answer.ok, answer.error.code], [false, "malformed"]);
      assert.ok(!`${answer.error.message} ${JSON.stringify(answer)}`.includes("Ada"));
    },
  ],
  [
    "decode: good events and a good end pass",
    async (env) => {
      const decode = decoders({
        "build event": ["step", "string"],
        "build data": ["artifacts", "number"],
      });
      const started = await clientOf(env, { decode }).build({ verbose: 2 });
      assert.equal((await events(started)).length, 3);
      assert.deepEqual((await started.end()).data, { artifacts: 2 });
    },
  ],
  [
    "decode: at a third event that does not fit, two are yielded and end() names the member",
    async (env) => {
      const started = await clientOf(env, {
        decode: (_operation, _part, value) =>
          Object(value).step === "link"
            ? { member: "/step", message: "expected compile" }
            : undefined,
      }).build({ verbose: 2 });
      assert.equal((await events(started)).length, 2);
      const end = await started.end();
      assert.deepEqual(
        [end.ok, end.error.code, end.error.member],
        [false, "malformed", "/data/step"],
      );
    },
  ],
  [
    "decode: end data that does not fit makes end() malformed",
    async (env) => {
      const decode = decoders({
        "build event": ["step", "string"],
        "build data": ["artifacts", "string"],
      });
      const started = await clientOf(env, { decode }).build({ verbose: 2 });
      assert.equal((await events(started)).length, 3);
      const end = await started.end();
      assert.deepEqual(
        [end.ok, end.error.code, end.error.member],
        [false, "malformed", "/data/artifacts"],
      );
    },
  ],
];
