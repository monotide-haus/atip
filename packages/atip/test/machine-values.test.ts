/**
 * The plan a tool remembers for the party it showed it to (ATIP-0041 1.6) and the idempotency key an MCP server gives
 * (ATIP-0043 1 step 9).
 */
import { afterAll, describe, expect, test } from "bun:test";
import { mkdtempSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { Effect } from "effect";
import { z } from "zod";
import {
  defineOperation,
  defineTool,
  matchShort,
  mcpHandler,
  memoryIdempotencyStore,
  report,
  runCli,
} from "../src/index.ts";
import { reserved } from "../src/zod.ts";

const work = mkdtempSync(join(tmpdir(), "atip-plans-"));
afterAll(() => rmSync(work, { recursive: true, force: true }));

/** A tool whose plan is of the state `world.state`; `world.ran` counts the commits and the adds. */
const purger = (directory: string) => {
  const world = { state: 1, ran: 0 };
  const tool = defineTool({
    name: "purger",
    version: "1.0.0",
    level: "L1",
    surface: "v1",
    sessionEnv: "PURGER_SESSION",
    mcpFillsKeys: true,
    idempotency: memoryIdempotencyStore(),
    operations: [
      defineOperation(
        {
          operation: "purge",
          summary: "Delete the old records",
          effect: "destructive",
          idempotency: "once",
          planMemory: { directory },
          input: z.object({ commit: reserved.commit, planDigest: reserved.planDigest }),
          outputs: [report("Purge", { type: "object" })],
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
        () => Effect.sync(() => ({ n: ++world.ran })),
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
  const { tool, world } = purger(directory);
  const run = async (session: string | undefined, ...flags: ReadonlyArray<string>) => {
    let stdout = "";
    await runCli(tool, ["purge", ...flags, "--json"], {
      env: session === undefined ? {} : { PURGER_SESSION: session },
      stdinIsTty: false,
      readStdin: async () => new Uint8Array(),
      readFile: async () => {
        throw new Error("no file");
      },
      stdout: (chunk) => {
        stdout += String(chunk);
      },
      stderr: () => {},
    });
    return JSON.parse(stdout) as Answered;
  };
  return { run, world };
};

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
  const { tool, world } = purger(join(work, "http"));
  const call = async (args: object, session?: string) => {
    const answer = await tool.handle(
      "http",
      { operation: "purge", arguments: args },
      { caller: "team", ...(session === undefined ? {} : { session }) },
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
    const { tool, world } = purger(join(work, "mcp"));
    const mcp = mcpHandler(tool);
    const call = async (id: number, args: object, callIdentity?: string) => {
      const response = await mcp.handle(
        {
          jsonrpc: "2.0",
          id,
          method: "tools/call",
          params: {
            name: "write",
            arguments: { operation: "add", arguments: args },
            _meta: {
              "io.modelcontextprotocol/protocolVersion": "2026-07-28",
              "io.modelcontextprotocol/clientCapabilities": {},
            },
          },
        },
        () => {},
        callIdentity === undefined ? {} : { callIdentity },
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
          resolve: (args) => {
            const found = matchShort(args.id, [id]);
            return Effect.succeed(found.kind === "one" ? { ...args, id: found.identifier } : args);
          },
        },
        {
          plan: (args) =>
            Effect.sync(() => ({ data: {}, effects: [{ action: "delete", record: args.id }] })),
          commit: (args) => Effect.sync(() => ({ n: cancelled.push(args.id) })),
        },
      ),
    ],
  });
  const call = async (args: object) => {
    const answer = await tool.handle("http", { operation: "cancel", arguments: args });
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
