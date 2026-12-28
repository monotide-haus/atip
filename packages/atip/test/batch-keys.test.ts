/**
 * The keyed items of a CLI batch (ATIP-0047 2.5): each is the single request with its key (ATIP-0043 1), so it runs
 * once, a repeat of the batch or a single call replays it, and a key that conflicts or cannot be reconciled fails it.
 */
import { describe, expect, test } from "bun:test";
import { Effect } from "effect";
import { z } from "zod";
import {
  answer,
  defineError,
  defineOperation,
  defineTool,
  type IdempotencyStore,
  type JsonObject,
  memoryIdempotencyStore,
  StoreFailure,
  report,
} from "../src/index.ts";
import { reserved } from "../src/zod.ts";
import { told } from "./support.ts";

const Busy = defineError({
  code: "QUEUE_UNAVAILABLE",
  meaning: "The queue is busy",
  fix: "Repeat later",
});
const Failed = defineError({ code: "PUT_FAILED", meaning: "The put failed", fix: "Read the log" });
const Unreconciled = defineError({
  code: "SEND_RECONCILIATION_REQUIRED",
  meaning: "Nothing says whether the first request with this key sent the note",
  fix: "See what was sent; send with a new key only if the note is not there",
});

/**
 * A tool whose `put` stores a name and answers it with the number of the run that did so, and whose `send` breaks.
 * `runs` holds the name of every run of a handler; `outcomes` what the next runs for a name do instead; a `put` of
 * `slow` settles `entered` and waits for `gate`.
 */
const notes = (store: IdempotencyStore = memoryIdempotencyStore()) => {
  const runs: Array<string> = [];
  const outcomes = new Map<string, Array<"busy" | "failed">>();
  const entered = Promise.withResolvers<void>();
  const gate = Promise.withResolvers<void>();
  const stored = new Set<string>();
  const tool = defineTool({
    name: "notes",
    version: "1.0.0",
    level: "L1",
    surface: "v1",
    idempotency: store,
    operations: [
      defineOperation(
        {
          operation: "put",
          summary: "Put a note",
          effect: "write",
          idempotency: "replay-safe",
          input: z.object({
            name: z.string().describe("The note's name"),
            idempotencyKey: reserved.idempotencyKey,
            dryRun: reserved.dryRun,
          }),
          errors: [Busy, Failed],
          outputs: [report("Put", z.object({ name: z.string(), run: z.int() }))],
          batch: {
            name: "PutBatch",
            schema: z.object({ items: z.array(z.unknown()) }),
            maxItems: 5,
          },
          examples: [{ name: "a" }],
        },
        ({ input }) =>
          Effect.gen(function* () {
            runs.push(input.name);
            const run = runs.length;
            const outcome = outcomes.get(input.name)?.shift();
            if (outcome === "busy") return yield* Busy.fail({ message: "the queue is busy" });
            if (outcome === "failed") return yield* Failed.fail({ message: "the put failed" });
            if (input.name === "slow") {
              entered.resolve();
              yield* Effect.promise(() => gate.promise);
            }
            const unchanged = stored.has(input.name);
            if (input.dryRun !== true) stored.add(input.name);
            return answer({ name: input.name, run }, { unchanged });
          }),
      ),
      defineOperation(
        {
          operation: "send",
          summary: "Send a note",
          effect: "write",
          idempotency: "appends",
          input: z.object({
            name: z.string().describe("The note's name"),
            idempotencyKey: reserved.idempotencyKey,
          }),
          outputs: [report("Sent", z.object({ name: z.string() }))],
          batch: {
            name: "SendBatch",
            schema: z.object({ items: z.array(z.unknown()) }),
            maxItems: 5,
          },
          reconciliation: {
            error: Unreconciled,
            inspect: () => ({ operation: "sent", arguments: {} }),
          },
          examples: [{ name: "a" }],
        },
        ({ input }): Effect.Effect<{ name: string }> => {
          runs.push(input.name);
          throw new Error("the connection was lost");
        },
      ),
      defineOperation(
        {
          operation: "sent",
          summary: "What was sent",
          effect: "read",
          input: z.object({}),
          outputs: [report("SentNotes", z.object({ count: z.int() }))],
          examples: [{}],
        },
        () => Effect.succeed({ count: 0 }),
      ),
    ],
  });
  /** The envelope of one single `put`. */
  const put = async (args: JsonObject): Promise<JsonObject> => {
    const answered = await Effect.runPromise(
      tool.handle("cli", { operation: "put", arguments: args }),
    );
    if (answered.kind !== "envelope") throw new Error("a stream was not expected");
    return answered.envelope;
  };
  const batch = (...items: ReadonlyArray<JsonObject>) =>
    Effect.runPromise(tool.handleBatch("put", items));
  return { tool, put, batch, runs, outcomes, entered: entered.promise, release: gate.resolve };
};

const items = (envelope: JsonObject) =>
  (envelope["data"] as JsonObject)["items"] as ReadonlyArray<JsonObject>;
const statuses = (envelope: JsonObject) => items(envelope).map((item) => item["status"]);

const a = { name: "a", idempotencyKey: "k-a" };
const b = { name: "b", idempotencyKey: "k-b" };
const c = { name: "c", idempotencyKey: "k-c" };

describe("a keyed batch sent again", () => {
  test("runs each handler once and gives equal reports", async () => {
    const { batch, runs } = notes();
    const first = await batch(a, b);
    expect(statuses(first)).toEqual(["written", "written"]);
    expect(await batch(a, b)).toEqual(first);
    expect(runs).toEqual(["a", "b"]);
  });

  test("runs an item without a key again", async () => {
    const { batch, runs } = notes();
    await batch(a, { name: "c" });
    expect(statuses(await batch(a, { name: "c" }))).toEqual(["written", "unchanged"]);
    expect(runs).toEqual(["a", "c", "c"]);
  });

  test("after a refusal replays the finished items and runs the refused one again", async () => {
    const { batch, runs, outcomes } = notes();
    outcomes.set("b", ["busy"]);
    const first = await batch(a, b, c);
    expect(first["error"]).toMatchObject({ code: "BATCH_INCOMPLETE", refused: false });
    expect(statuses(first)).toEqual(["written", "failed", "skipped"]);
    expect(items(first)[1]?.["error"]).toMatchObject({ code: "QUEUE_UNAVAILABLE", refused: true });
    const second = await batch(a, b, c);
    expect(statuses(second)).toEqual(["written", "written", "written"]);
    expect(items(second)[0]).toEqual(items(first)[0] as JsonObject);
    expect(runs).toEqual(["a", "b", "b", "c"]);
  });

  test("after a failure that ran replays it without running it", async () => {
    const { batch, runs, outcomes } = notes();
    outcomes.set("b", ["failed"]);
    const first = await batch(a, b);
    expect(items(first)[1]?.["error"]).toMatchObject({ code: "PUT_FAILED", refused: false });
    expect(await batch(a, b)).toEqual(first);
    expect(runs).toEqual(["a", "b"]);
  });
});

describe("a batch item and a single call with one key", () => {
  test("the batch replays what the single call started, its status and data", async () => {
    const { put, batch, runs } = notes();
    const written = await put(a);
    await put({ name: "b" });
    const unchanged = await put(b);
    expect(items(await batch(a, b))).toEqual([
      { index: 0, status: "written", data: written["data"] as JsonObject },
      { index: 1, status: "unchanged", data: unchanged["data"] as JsonObject },
    ]);
    expect(runs).toEqual(["a", "b", "b"]);
  });

  test("the single call replays what the batch item started, as a single call answers it", async () => {
    const { put, batch, runs } = notes();
    await put({ name: "b" });
    const batched = await batch(a, b);
    expect(statuses(batched)).toEqual(["written", "unchanged"]);
    for (const [index, args] of [a, b].entries()) {
      const replayed = await put(args);
      expect(Object.keys(replayed).sort()).toEqual(["data", "meta", "ok"]);
      expect(replayed["data"]).toEqual(items(batched)[index]?.["data"] as JsonObject);
    }
    expect(runs).toEqual(["b", "a", "b"]);
  });

  test("an item waits for the single call running with its key and replays it", async () => {
    const store = memoryIdempotencyStore();
    // settles when a request finds its key held
    const held = Promise.withResolvers<void>();
    const { put, batch, runs, entered, release } = notes({
      ...store,
      reserve: (scope, fingerprint) =>
        Effect.tap(store.reserve(scope, fingerprint), (hold) =>
          Effect.sync(() => hold.kind === "held" && held.resolve()),
        ),
    });
    const slow = { name: "slow", idempotencyKey: "k-slow" };
    const single = put(slow);
    await entered;
    const batched = batch(slow);
    await held.promise;
    release();
    expect(items(await batched)[0]?.["data"]).toEqual((await single)["data"] as JsonObject);
    expect(runs).toEqual(["slow"]);
  });
});

describe("one key twice", () => {
  test("in one batch with the same payload, the second item replays the first", async () => {
    const { batch, runs } = notes();
    const [first, second] = items(await batch(a, a));
    expect(second).toEqual({ ...first, index: 1 });
    expect(runs).toEqual(["a"]);
  });

  test("with another payload, the item fails with the conflict and the rest are skipped", async () => {
    const { batch, runs } = notes();
    const envelope = await batch(a, { name: "b", idempotencyKey: "k-a" }, c);
    expect(envelope["error"]).toMatchObject({ code: "BATCH_INCOMPLETE", refused: false });
    expect(statuses(envelope)).toEqual(["written", "failed", "skipped"]);
    expect(items(envelope)[1]?.["error"]).toMatchObject({
      code: "IDEMPOTENCY_KEY_CONFLICT",
      field: "/idempotencyKey",
    });
    expect(runs).toEqual(["a"]);
  });
});

test("a dry-run item binds no key: the key then starts another write", async () => {
  const { batch, runs } = notes();
  const batched = await batch({ ...a, dryRun: true }, { name: "b", idempotencyKey: "k-a" });
  expect(statuses(batched)).toEqual(["written", "written"]);
  expect(runs).toEqual(["a", "b"]);
});

test("an item whose first outcome is unknown and cannot be reconciled fails, and nothing runs again", async () => {
  const { tool, runs } = notes();
  const first = await Effect.runPromise(tool.handleBatch("send", [a]));
  expect(items(first)[0]?.["error"]).toMatchObject({ code: "INTERNAL", refused: false });
  const second = await Effect.runPromise(tool.handleBatch("send", [a, b]));
  expect(second["error"]).toMatchObject({ code: "BATCH_INCOMPLETE", refused: false });
  expect(statuses(second)).toEqual(["failed", "skipped"]);
  expect(items(second)[0]?.["error"]).toMatchObject({
    code: "SEND_RECONCILIATION_REQUIRED",
    field: "/idempotencyKey",
  });
  expect(runs).toEqual(["a"]);
});

test("an item whose key cannot be reserved fails without running", async () => {
  const lost = new Error("SELECT secret FROM keys");
  const { tool, runs } = notes({
    ...memoryIdempotencyStore(),
    reserve: () => Effect.fail(new StoreFailure({ cause: lost })),
  });
  const defects: Array<unknown> = [];
  const envelope = await Effect.runPromise(
    tool.handleBatch("put", [a], { defect: told((error) => defects.push(error)) }),
  );
  expect(items(envelope)[0]?.["error"]).toMatchObject({ code: "INTERNAL" });
  expect(JSON.stringify(envelope)).not.toContain("SELECT");
  expect(defects).toEqual([lost]);
  expect(runs).toEqual([]);
});
