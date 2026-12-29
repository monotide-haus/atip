/**
 * The plan a tool remembers for the party it showed it to (ATIP-0041 1.6) and the idempotency key an MCP server gives
 * (ATIP-0043 1 step 9).
 */
import { afterAll, describe, expect, test } from "bun:test";
import { existsSync, mkdirSync, mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { Effect } from "effect";
import { z } from "zod";
import {
  atLeastOne,
  atMostOne,
  defineError,
  defineOperation,
  defineTool,
  exactlyOne,
  forbids,
  matchShort,
  mcpHandler,
  memoryIdempotencyStore,
  report,
  requires,
  runCli,
  type Tool,
} from "../src/index.ts";
import { reserved } from "../src/zod.ts";
import { noFile, told } from "./support.ts";

const work = mkdtempSync(join(tmpdir(), "atip-plans-"));
afterAll(() => rmSync(work, { recursive: true, force: true }));

/** A tool whose plan is of the state `world.state`; `world.ran` counts the commits and the adds. */
const pruner = (directory: string) => {
  const world = { state: 1, ran: 0 };
  const tool = defineTool({
    name: "pruner",
    version: "1.0.0",
    level: "L1",
    surface: "v1",
    sessionEnv: "PURGER_SESSION",
    mcpFillsKeys: true,
    idempotency: memoryIdempotencyStore(),
    operations: [
      defineOperation(
        {
          operation: "prune",
          summary: "Delete the old records",
          effect: "destructive",
          idempotency: "once",
          planMemory: { directory },
          input: z.object({ commit: reserved.commit, planDigest: reserved.planDigest }),
          outputs: [report("Prune", { type: "object" })],
          examples: [{}],
        },
        {
          plan: () =>
            Effect.sync(() => ({
              data: {},
              effects: [{ action: "delete", record: `${world.state}` }],
            })),
          commit: () => Effect.sync(() => ({ deleted: ++world.ran })),
        },
      ),
      defineOperation(
        {
          operation: "add",
          summary: "Add a record",
          effect: "write",
          idempotency: "replay-safe",
          input: z.object({ idempotencyKey: reserved.idempotencyKey }),
          outputs: [report("Added", { type: "object" })],
          examples: [{}],
        },
        ({ input }) => Effect.sync(() => ({ n: ++world.ran, key: input.idempotencyKey ?? null })),
      ),
      defineOperation(
        {
          operation: "mark",
          summary: "Mark a record",
          effect: "write",
          idempotency: "replay-safe",
          input: z.object({ idempotencyKey: reserved.idempotencyKey }),
          outputs: [report("Marked", { type: "object" })],
          examples: [{}],
        },
        ({ input }) => Effect.sync(() => ({ n: ++world.ran, key: input.idempotencyKey ?? null })),
      ),
    ],
  });
  return { tool, world };
};

interface Answered {
  readonly ok: boolean;
  readonly data?: Record<string, unknown>;
  readonly error?: { readonly code: string; readonly field?: string };
  readonly meta: {
    readonly contractVersion: string;
    readonly next?: ReadonlyArray<{ readonly arguments: Record<string, unknown> }>;
  };
}

const cliOf = (directory: string) => {
  const { tool, world } = pruner(directory);
  const run = async (session: string | undefined, ...flags: ReadonlyArray<string>) => {
    let stdout = "";
    await Effect.runPromise(
      runCli(tool, ["prune", ...flags, "--json"], {
        env: session === undefined ? {} : { PURGER_SESSION: session },
        stdinIsTty: false,
        readStdin: Effect.sync(() => new Uint8Array()),
        readFile: noFile,
        stdout: told((chunk) => {
          stdout += String(chunk);
        }),
        stderr: () => Effect.void,
      }),
    );
    return JSON.parse(stdout) as Answered;
  };
  return { run, world };
};

describe("where a CLI keeps the notes", () => {
  test("in a linked worktree `.git/` is the git directory the file `.git` names", async () => {
    const root = mkdtempSync(join(work, "linked-"));
    mkdirSync(join(root, "tree", "sub"), { recursive: true });
    writeFileSync(join(root, "tree", ".git"), "gitdir: ../repository/worktrees/tree\n");
    const before = process.cwd();
    process.chdir(join(root, "tree", "sub"));
    try {
      const { run, world } = cliOf(".git/plans");
      expect((await run("a")).meta.next?.[0]?.arguments).toEqual({ commit: true });
      expect(existsSync(join(root, "repository", "worktrees", "tree", "plans"))).toBeTrue();
      expect((await run("a", "--commit")).ok).toBeTrue();
      expect(world.ran).toBe(1);
    } finally {
      process.chdir(before);
    }
  });

  test("a directory that cannot hold notes remembers nothing and lets a commit with its digest run", async () => {
    writeFileSync(join(work, "a-file"), "");
    const { run, world } = cliOf(join(work, "a-file", "plans"));
    const preview = await run("a");
    const digest = preview.data?.["planDigest"];
    expect(preview.meta.next?.[0]?.arguments["planDigest"]).toBe(digest);
    expect((await run("a", "--commit")).error?.code).toBe("INPUT_INVALID");
    expect((await run("a", "--commit", "--plan-digest", String(digest))).ok).toBeTrue();
    expect(world.ran).toBe(1);
  });

  test("a directory under `~` is refused when the operation is declared", () => {
    expect(() => pruner("~/plans")).toThrow("takes no ~");
  });
});

describe("a remembered plan on the CLI", () => {
  test("the party that previewed commits without the digest, once", async () => {
    const { run, world } = cliOf(join(work, "once"));
    const preview = await run("a");
    expect(preview.meta.contractVersion).toBe("2.1");
    expect(preview.data?.["planDigest"]).toBeString();
    expect(preview.meta.next?.[0]?.arguments).toEqual({ commit: true });
    expect((await run("a", "--commit")).ok).toBeTrue();
    const again = await run("a", "--commit");
    expect([again.error?.code, again.error?.field]).toEqual(["INPUT_INVALID", "/planDigest"]);
    expect(world.ran).toBe(1);
  });

  test("another party's preview does not let a commit run a changed plan", async () => {
    const { run, world } = cliOf(join(work, "parties"));
    await run("a");
    world.state = 2;
    await run("b");
    const stale = await run("a", "--commit");
    expect([stale.error?.code, stale.error?.field]).toEqual(["PLAN_STALE", "/commit"]);
    expect((await run("c", "--commit")).error?.code).toBe("INPUT_INVALID");
    expect(world.ran).toBe(0);
  });

  test("without a party nothing is remembered and the commit step keeps the digest", async () => {
    const { run, world } = cliOf(join(work, "nobody"));
    const preview = await run(undefined);
    expect(preview.meta.next?.[0]?.arguments["planDigest"]).toBe(preview.data?.["planDigest"]);
    expect((await run(undefined, "--commit")).error?.code).toBe("INPUT_INVALID");
    expect((await run("", "--commit")).error?.code).toBe("INPUT_INVALID");
    expect(world.ran).toBe(0);
  });
});

test("over HTTP the party is what the embedder names, not the caller", async () => {
  const { tool, world } = pruner(join(work, "http"));
  const call = async (args: object, session?: string) => {
    const answer = await Effect.runPromise(
      tool.handle(
        "http",
        { operation: "prune", arguments: args },
        { caller: "team", ...(session === undefined ? {} : { session }) },
      ),
    );
    if (answer.kind !== "envelope") throw new Error("a stream");
    return answer.envelope as unknown as Answered;
  };
  await call({}, "a");
  expect((await call({ commit: true })).error?.code).toBe("INPUT_INVALID");
  expect((await call({ commit: true }, "b")).error?.code).toBe("INPUT_INVALID");
  expect((await call({ commit: true }, "a")).ok).toBeTrue();
  expect(world.ran).toBe(1);
});

describe("a key the MCP server gives", () => {
  const served = () => {
    const { tool, world } = pruner(join(work, "mcp"));
    const mcp = mcpHandler(tool);
    const call = async (id: number, args: object, callIdentity?: string, operation = "add") => {
      const response = await Effect.runPromise(
        mcp.handle(
          {
            jsonrpc: "2.0",
            id,
            method: "tools/call",
            params: {
              name: "write",
              arguments: { operation, arguments: args },
              _meta: {
                "io.modelcontextprotocol/protocolVersion": "2026-07-28",
                "io.modelcontextprotocol/clientCapabilities": {},
              },
            },
          },
          () => Effect.void,
          callIdentity === undefined ? {} : { callIdentity },
        ),
      );
      // the shape of a tools/call result (ATIP-0013 1)
      const answered = response as unknown as {
        readonly result: { readonly structuredContent: Answered };
      };
      return answered.result.structuredContent;
    };
    return { tool, world, call };
  };

  test("MCP shows no idempotencyKey and takes none", async () => {
    const { tool, call } = served();
    expect(tool.catalog("mcp").operations.get("add")?.document["arguments"]).toBeUndefined();
    expect(tool.catalog("http").operations.get("add")?.document["arguments"]).toBeDefined();
    const given = await call(1, { idempotencyKey: "mine" });
    expect([given.error?.code, given.error?.field]).toEqual(["INPUT_INVALID", "/idempotencyKey"]);
  });

  test("two requests are two calls; one call delivered twice runs once where the embedder knows it", async () => {
    const { world, call } = served();
    await call(7, {});
    await call(7, {});
    expect(world.ran).toBe(2);
    const first = await call(8, {}, "delivery-1");
    expect((await call(9, {}, "delivery-1")).data).toEqual(first.data);
    expect(world.ran).toBe(3);
  });

  test("one identity and one payload make another key on another operation", async () => {
    const { world, call } = served();
    const added = await call(1, {}, "turn-1");
    const marked = await call(2, {}, "turn-1", "mark");
    expect(marked.data?.["key"]).not.toBe(added.data?.["key"]);
    expect((await call(3, {}, "turn-1", "mark")).data).toEqual(marked.data);
    expect(world.ran).toBe(2);
  });
});

test("an MCP party that is shown no planDigest previews and commits without one", async () => {
  const { tool, world } = pruner(join(work, "hidden"));
  const connect = (options: Parameters<typeof mcpHandler>[1]) => {
    const mcp = mcpHandler(tool, options);
    return async (name: "read" | "destructive", operation: string, args: object) => {
      const response = await Effect.runPromise(
        mcp.handle(
          {
            jsonrpc: "2.0",
            id: 1,
            method: "tools/call",
            params: {
              name,
              arguments: { operation, arguments: args },
              _meta: {
                "io.modelcontextprotocol/protocolVersion": "2026-07-28",
                "io.modelcontextprotocol/clientCapabilities": {},
              },
            },
          },
          () => Effect.void,
        ),
      );
      // the shape of a tools/call result (ATIP-0013 1)
      const answered = response as unknown as {
        readonly result: { readonly structuredContent: Answered };
      };
      return answered.result.structuredContent;
    };
  };
  const call = connect({ session: "a", hidePlanDigest: true });

  const unshown = await call("destructive", "prune", { commit: true });
  expect([unshown.error?.code, unshown.error?.field]).toEqual(["INPUT_INVALID", "/commit"]);
  expect(JSON.stringify(unshown)).not.toContain("planDigest");
  // the names a refusal lists, those in its `details` among them
  const unknown = await call("destructive", "prune", { one: 1, two: 2 });
  expect(unknown.error?.code).toBe("INPUT_INVALID");
  expect(JSON.stringify(unknown)).not.toContain("planDigest");
  const preview = await call("destructive", "prune", {});
  expect(JSON.stringify(preview)).not.toContain("planDigest");
  // a digest sent all the same still counts
  const given = await call("destructive", "prune", { commit: true, planDigest: "stale" });
  expect([given.error?.code, given.error?.field]).toEqual(["PLAN_STALE", "/planDigest"]);
  world.state += 1;
  const stale = await call("destructive", "prune", { commit: true });
  expect([stale.error?.code, stale.error?.field]).toEqual(["PLAN_STALE", "/commit"]);
  expect(JSON.stringify(stale)).not.toContain("planDigest");
  await call("destructive", "prune", {});
  expect((await call("destructive", "prune", { commit: true })).ok).toBeTrue();

  const schema = await call("read", "schema", { operation: "prune" });
  expect(schema.ok).toBeTrue();
  expect(JSON.stringify(schema)).not.toContain("planDigest");

  // no party, so the digest is the only way to commit: it stays
  const partyless = connect({ hidePlanDigest: true });
  expect((await partyless("destructive", "prune", {})).data?.["planDigest"]).toBeString();
  expect(JSON.stringify(await partyless("read", "schema", { operation: "prune" }))).toContain(
    "planDigest",
  );
});

test("digits and the whole identifier are one plan and one key", async () => {
  const id = "ord_01a29dde-3b1c-7c44-9f0e-5d2b8a7c1e90";
  const cancelled: Array<string> = [];
  const tool = defineTool({
    name: "orders",
    version: "1.0.0",
    level: "L1",
    surface: "v1",
    idempotency: memoryIdempotencyStore(),
    operations: [
      defineOperation(
        {
          operation: "cancel",
          summary: "Cancel an order",
          effect: "destructive",
          idempotency: "replay-safe",
          input: z.object({
            id: z.string().describe("The order, or eight or more of its digits"),
            commit: reserved.commit,
            planDigest: reserved.planDigest,
            idempotencyKey: reserved.idempotencyKey,
          }),
          outputs: [report("Cancelled", { type: "object" })],
          examples: [{ id: "c6edb0b7" }],
          resolve: ({ input }) => {
            const found = matchShort(input.id, [id]);
            return Effect.succeed(
              found.kind === "one" ? { ...input, id: found.identifier } : input,
            );
          },
        },
        {
          plan: ({ input }) =>
            Effect.sync(() => ({ data: {}, effects: [{ action: "delete", record: input.id }] })),
          commit: ({ input }) => Effect.sync(() => ({ n: cancelled.push(input.id) })),
        },
      ),
    ],
  });
  const call = async (args: object) => {
    const answer = await Effect.runPromise(
      tool.handle("http", { operation: "cancel", arguments: args }),
    );
    if (answer.kind !== "envelope") throw new Error("a stream");
    return answer.envelope as unknown as Answered;
  };
  const preview = await call({ id: "c6edb0b7" });
  const planDigest = preview.data?.["planDigest"];
  expect((await call({ id })).data?.["planDigest"]).toBe(planDigest);
  expect(preview.meta.next?.[0]?.arguments["id"]).toBe(id);
  const first = await call({ id: "C6EDB0B7", commit: true, planDigest, idempotencyKey: "k" });
  const repeated = await call({ id, commit: true, planDigest, idempotencyKey: "k" });
  expect(first.ok).toBeTrue();
  expect(repeated.data).toEqual(first.data);
  expect(cancelled).toEqual([id]);
});

test("`authorize` and `context` decide on the whole identifier that digits were resolved to", async () => {
  const id = "ord_01a29dde-3b1c-7c44-9f0e-5d2b8a7c1e90";
  const owners = new Map([[id, "ann"]]);
  const Denied = defineError({
    code: "ACCESS_DENIED",
    meaning: "The order is not the caller's",
    fix: "Ask its owner",
  });
  const asked: Array<unknown> = [];
  const tool = defineTool({
    name: "orders",
    version: "1.0.0",
    level: "L1",
    surface: "v1",
    authorize: ({ caller, arguments: args }) => {
      asked.push(args["id"]);
      return owners.get(String(args["id"])) === caller
        ? Effect.void
        : Denied.fail({ message: "not the caller's order" });
    },
    operations: [
      defineOperation(
        {
          operation: "show",
          summary: "Show an order",
          effect: "read",
          input: z.object({ id: z.string().describe("The order, or eight or more of its digits") }),
          errors: [Denied],
          outputs: [report("Shown", { type: "object" })],
          examples: [{ id: "c6edb0b7" }],
          context: ({ input }) => Effect.succeed({ order: input.id }),
          resolve: ({ call, input }) => {
            const owned = [...owners].filter(([, owner]) => owner === call.caller);
            const found = matchShort(
              input.id,
              owned.map(([order]) => order),
            );
            return Effect.succeed(
              found.kind === "one" ? { ...input, id: found.identifier } : input,
            );
          },
        },
        ({ input }) => Effect.succeed({ id: input.id }),
      ),
    ],
  });
  const call = async (caller: string) => {
    const answer = await Effect.runPromise(
      tool.handle("http", { operation: "show", arguments: { id: "c6edb0b7" } }, { caller }),
    );
    if (answer.kind !== "envelope") throw new Error("a stream");
    return answer.envelope as unknown as Answered & { readonly meta: { readonly context: object } };
  };
  const owner = await call("ann");
  expect(owner.data).toEqual({ id });
  expect(owner.meta.context).toEqual({ order: id });
  // another caller's digits name nothing of theirs, so they stay digits and are refused as any unknown order
  expect((await call("bob")).error?.code).toBe("ACCESS_DENIED");
  expect(asked).toEqual([id, "c6edb0b7"]);
});

/** One request on a binding of `tool`, as its envelope. */
const ask = async (tool: Tool, binding: "http" | "mcp", operation: string, args: object) => {
  const answer = await Effect.runPromise(tool.handle(binding, { operation, arguments: args }, {}));
  if (answer.kind !== "envelope") throw new Error("a stream");
  return answer.envelope as unknown as Answered;
};

test("an MCP server that gives the keys shows nothing of the key and judges what it shows", async () => {
  const Spent = defineError({
    code: "IDEMPOTENCY_WINDOW_EXPIRED",
    meaning: "The key is past its window",
    fix: "Send a new one",
  });
  const Unsettled = defineError({
    code: "IDEMPOTENCY_OUTCOME_REQUIRED",
    meaning: "Whether the note went is unknown",
    fix: "Read what was sent",
  });
  const Gone = defineError({
    code: "ROOM_NOT_FOUND",
    meaning: "No such room",
    fix: "List the rooms",
  });
  const tool = defineTool({
    name: "sender",
    version: "1.0.0",
    level: "L1",
    surface: "v1",
    mcpFillsKeys: true,
    idempotency: memoryIdempotencyStore(),
    operations: [
      defineOperation(
        {
          operation: "send",
          summary: "Send a note",
          effect: "write",
          idempotency: "once",
          input: z.object({
            to: z.string().optional().describe("A person"),
            room: z.string().optional().describe("A room"),
            draft: z.string().optional().describe("A draft"),
            idempotencyKey: reserved.idempotencyKey,
          }),
          constraints: [
            // two names are left, and the next rule then reads alike
            exactlyOne("to", "room", "idempotencyKey"),
            atMostOne("to", "room"),
            // one name is left, or the server's key meets the rule: these go
            atMostOne("idempotencyKey", "draft"),
            atLeastOne("idempotencyKey", "to", "room"),
            requires("room", ["idempotencyKey"]),
            forbids("idempotencyKey", ["draft"]),
          ],
          errors: [Spent, Gone],
          reconciliation: {
            error: Unsettled,
            inspect: () => ({ operation: "seen", arguments: {} }),
          },
          outputs: [report("Sent", { type: "object" })],
          examples: [{ to: "ann" }],
        },
        () => Effect.succeed({}),
      ),
      defineOperation(
        {
          operation: "seen",
          summary: "List what was sent",
          effect: "read",
          input: z.object({}),
          outputs: [report("Seen", { type: "object" })],
          examples: [{}],
        },
        () => Effect.succeed({}),
      ),
    ],
  });

  const shown = (await ask(tool, "mcp", "schema", { operation: "send" })).data;
  expect(shown?.["constraints"]).toEqual([{ rule: "atMostOne", names: ["to", "room"] }]);
  // a call delivered twice has one key: the reconciliation code can still answer it
  expect(shown?.["errors"]).toEqual(["ROOM_NOT_FOUND", "IDEMPOTENCY_OUTCOME_REQUIRED"]);
  expect(JSON.stringify(shown)).not.toContain("idempotencyKey");
  const http = (await ask(tool, "http", "schema", { operation: "send" })).data;
  expect(http?.["constraints"]).toHaveLength(6);
  expect(http?.["errors"]).toHaveLength(3);

  // neither a person nor a room: the server's key meets the declared rules
  expect((await ask(tool, "mcp", "send", {})).ok).toBeTrue();
  const both = await ask(tool, "mcp", "send", { to: "ann", room: "r1" });
  expect([both.error?.code, both.error?.field]).toEqual(["INPUT_INVALID", "/room"]);
});

test("the server gives no key to a call that a declared rule would then refuse", async () => {
  /** What each run of a handler got. */
  const got: Array<Record<string, unknown>> = [];
  const run = ({ input }: { readonly input: object }) =>
    Effect.sync(() => {
      got.push({ ...input });
      return {};
    });
  const tool = defineTool({
    name: "keeper",
    version: "1.0.0",
    level: "L1",
    surface: "v1",
    mcpFillsKeys: true,
    idempotency: memoryIdempotencyStore(),
    operations: [
      defineOperation(
        {
          operation: "send",
          summary: "Send a note",
          effect: "write",
          idempotency: "replay-safe",
          input: z.object({
            to: z.string().optional().describe("A person"),
            idempotencyKey: reserved.idempotencyKey,
          }),
          constraints: [exactlyOne("to", "idempotencyKey")],
          outputs: [report("Sent", { type: "object" })],
          examples: [{ to: "ann" }],
        },
        run,
      ),
      defineOperation(
        {
          operation: "save",
          summary: "Save a note",
          effect: "write",
          idempotency: "replay-safe",
          input: z.object({
            draft: z.string().optional().describe("A draft"),
            idempotencyKey: reserved.idempotencyKey,
          }),
          constraints: [atMostOne("idempotencyKey", "draft")],
          outputs: [report("Saved", { type: "object" })],
          examples: [{}],
        },
        run,
      ),
      defineOperation(
        {
          operation: "purge",
          summary: "Purge the notes",
          effect: "destructive",
          idempotency: "replay-safe",
          input: z.object({
            commit: reserved.commit,
            planDigest: reserved.planDigest,
            idempotencyKey: reserved.idempotencyKey,
          }),
          // only a commit takes a key, and it must
          constraints: [
            requires("commit", ["idempotencyKey"]),
            requires("idempotencyKey", ["commit"]),
          ],
          outputs: [report("Purged", { type: "object" })],
          examples: [{}],
        },
        {
          plan: () => Effect.succeed({ data: {}, effects: [] }),
          commit: run,
        },
      ),
    ],
  });
  const key = expect.stringMatching(/^mcp:/u);

  expect((await ask(tool, "mcp", "send", { to: "ann" })).ok).toBeTrue();
  expect((await ask(tool, "mcp", "send", {})).ok).toBeTrue();
  expect((await ask(tool, "mcp", "save", { draft: "d" })).ok).toBeTrue();
  expect((await ask(tool, "mcp", "save", {})).ok).toBeTrue();
  const preview = await ask(tool, "mcp", "purge", {});
  const planDigest = preview.data?.["planDigest"];
  expect((await ask(tool, "mcp", "purge", { commit: true, planDigest })).ok).toBeTrue();
  expect(got).toEqual([
    { to: "ann" },
    { idempotencyKey: key },
    { draft: "d" },
    { idempotencyKey: key },
    { commit: true, planDigest, idempotencyKey: key },
  ]);
});

test("an operation whose input requires the key takes an MCP call without one", async () => {
  const authorized: Array<unknown> = [];
  const Nothing = defineError({
    code: "AMOUNT_INVALID",
    meaning: "Nothing to charge",
    fix: "Give an amount",
  });
  const tool = defineTool({
    name: "till",
    version: "1.0.0",
    level: "L1",
    surface: "v1",
    mcpFillsKeys: true,
    idempotency: memoryIdempotencyStore(),
    authorize: ({ arguments: args }) => Effect.sync(() => void authorized.push(args)),
    operations: [
      defineOperation(
        {
          operation: "charge",
          summary: "Charge a card",
          effect: "write",
          idempotency: "replay-safe",
          input: z.object({
            amount: z.int().describe("Cents"),
            idempotencyKey: z
              .string()
              .regex(/^[!-~]{1,255}$/u)
              .describe("The key of the charge"),
          }),
          validators: [
            {
              arguments: ["amount"],
              error: Nothing,
              description: "amount is not 0",
              rejects: [{ amount: 0, idempotencyKey: "k" }],
              check: ({ amount }) => (amount === 0 ? { message: "amount is 0" } : undefined),
            },
          ],
          outputs: [report("Charged", { type: "object" })],
          examples: [{ amount: 1, idempotencyKey: "k" }],
        },
        ({ input }) => Effect.succeed({ key: input.idempotencyKey }),
      ),
    ],
  });
  const call = async (binding: "http" | "mcp", operation: string, args: object) => {
    const answer = await Effect.runPromise(
      tool.handle(binding, { operation, arguments: args }, {}),
    );
    if (answer.kind !== "envelope") throw new Error("a stream");
    return answer.envelope as unknown as Answered;
  };

  const schemas = (await call("mcp", "schema", { operation: "charge", schemas: true })).data;
  expect(schemas).toMatchObject({
    schemas: { Input: { required: ["amount"] } },
    rejects: [[{ amount: 0 }]],
  });
  expect(JSON.stringify(schemas)).not.toContain("idempotencyKey");
  const charged = await call("mcp", "charge", { amount: 5 });
  expect(charged.data?.["key"]).toMatch(/^mcp:[0-9a-f-]{36}$/u);
  expect(authorized).toEqual([{ amount: 5 }]);
  expect((await call("http", "charge", { amount: 5 })).error?.code).toBe("INPUT_INVALID");
});
