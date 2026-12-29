/**
 * Idempotency keys (ATIP-0043 1): a repeat returns the first answer, a refusal frees the key, and a first request whose
 * outcome is unknown (its handler broke after it was entered) keeps the key reserved: a repeat reconciles, or is refused
 * with the operation's `REQUIRED` code naming the inspection step (step 5). No request waiting on a key waits forever.
 */
import { describe, expect, test } from "bun:test";
import { Effect } from "effect";
import { z } from "zod";
import {
  defineError,
  defineOperation,
  defineTool,
  type IdempotencyStore,
  type JsonObject,
  memoryIdempotencyStore,
  StoreFailure,
  planDigest as planDigestOf,
  type Reconciled,
  report,
} from "../src/index.ts";
import { reserved } from "../src/zod.ts";
import { told } from "./support.ts";

const error = (answer: { kind: string; envelope?: JsonObject }) =>
  answer.kind === "envelope" ? answer.envelope?.["error"] : undefined;
const data = (answer: { kind: string; envelope?: JsonObject }) =>
  answer.kind === "envelope" ? answer.envelope?.["data"] : undefined;
const meta = (answer: { kind: string; envelope?: JsonObject }) =>
  answer.kind === "envelope" ? answer.envelope?.["meta"] : undefined;

const Busy = defineError({
  code: "QUEUE_UNAVAILABLE",
  meaning: "The queue is busy",
  fix: "Repeat later",
});
const Unreconciled = defineError({
  code: "JOB_RECONCILIATION_REQUIRED",
  meaning:
    "The first request with this key may have started the job, and nothing says whether it did",
  fix: "See the job list; start the job with a new key only if it is not there",
});

const start = { operation: "start", arguments: { idempotencyKey: "k1" } };

describe("a replay-safe operation", () => {
  /** A tool whose replay-safe `start` waits for `gate`, then answers what `next` holds for that call; `entered` counts its calls. */
  const tool = (
    name: string,
    store: IdempotencyStore,
    next: () => "refuse" | "throw" | "run",
    gate: Promise<void> = Promise.resolve(),
    entered: { count: number } = { count: 0 },
  ) =>
    defineTool({
      name,
      version: "1.0.0",
      level: "L1",
      surface: "v1",
      idempotency: store,
      operations: [
        defineOperation(
          {
            operation: "start",
            summary: "Start a job",
            effect: "write",
            idempotency: "replay-safe",
            input: z.object({
              idempotencyKey: reserved.idempotencyKey,
              size: z.int().optional().describe("The job's size"),
            }),
            outputs: [report("Started", z.object({ tool: z.string() }))],
            errors: [Busy],
            examples: [{}],
          },
          () => {
            entered.count += 1;
            const outcome = next();
            if (outcome === "throw") throw new Error("the handler broke");
            return Effect.promise(() => gate).pipe(
              Effect.flatMap(() =>
                outcome === "refuse"
                  ? Busy.fail({ message: "the queue is busy" })
                  : Effect.succeed({ tool: name }),
              ),
            );
          },
        ),
      ],
    });

  test("a refusal frees the key: a waiter runs the request itself", async () => {
    const gate = Promise.withResolvers<void>();
    const outcomes: Array<"refuse" | "run"> = ["refuse", "run"];
    const jobs = tool(
      "jobs",
      memoryIdempotencyStore(),
      () => outcomes.shift() ?? "run",
      gate.promise,
    );
    const first = Effect.runPromise(jobs.handle("http", start));
    const waiter = Effect.runPromise(jobs.handle("http", start));
    gate.resolve();
    expect(error(await first)).toMatchObject({ code: "QUEUE_UNAVAILABLE", refused: true });
    expect(data(await waiter)).toEqual({ tool: "jobs" });
  });

  test("a repeat after a handler that broke runs the work again and answers it (ATIP-0043 1 step 5)", async () => {
    const outcomes: Array<"throw" | "run"> = ["throw", "run"];
    const entered = { count: 0 };
    const jobs = tool(
      "jobs",
      memoryIdempotencyStore(),
      () => outcomes.shift() ?? "run",
      undefined,
      entered,
    );
    expect(error(await Effect.runPromise(jobs.handle("http", start)))).toMatchObject({
      code: "INTERNAL",
      refused: false,
    });
    expect(data(await Effect.runPromise(jobs.handle("http", start)))).toEqual({ tool: "jobs" });
    expect(entered.count).toBe(2);
  });

  describe("a store that fails (issue #241)", () => {
    const query = new Error("SELECT secret FROM keys");
    /** One request on a store whose methods `broken` fail, or die, with what the defect hook received and how often the work ran. */
    const requested = async (
      broken: ReadonlyArray<keyof IdempotencyStore>,
      outcome: "refuse" | "throw" | "run",
      store: IdempotencyStore = memoryIdempotencyStore(),
      breaks: Effect.Effect<never, StoreFailure> = Effect.fail(new StoreFailure({ cause: query })),
    ) => {
      const entered = { count: 0 };
      const defects: Array<unknown> = [];
      const failing = Object.fromEntries(broken.map((name) => [name, () => breaks]));
      const jobs = tool("jobs", { ...store, ...failing }, () => outcome, undefined, entered);
      const answer = await Effect.runPromise(
        jobs.handle("http", start, { defect: told((error) => defects.push(error)) }),
      );
      expect(JSON.stringify(answer)).not.toContain("SELECT");
      return { answer, defects, runs: entered.count, store };
    };

    test("a key that cannot be reserved starts nothing, and the answer says so", async () => {
      const { answer, defects, runs } = await requested(["reserve"], "run");
      expect(error(answer)).toMatchObject({
        code: "INTERNAL",
        message: "the idempotency key could not be looked up; this request started nothing",
      });
      expect(defects).toEqual([query]);
      expect(runs).toBe(0);
    });

    test("an unknown key that cannot be claimed starts nothing", async () => {
      const { store } = await requested([], "throw");
      const { answer, defects, runs } = await requested(["claim"], "run", store);
      expect(error(answer)).toMatchObject({
        message: "the idempotency key could not be looked up; this request started nothing",
      });
      expect(defects).toEqual([query]);
      expect(runs).toBe(0);
    });

    test("an answer that cannot be settled is unknown, and so is its key: a repeat runs again", async () => {
      const { answer, defects, runs, store } = await requested(["settle"], "run");
      expect(error(answer)).toMatchObject({
        code: "INTERNAL",
        refused: false,
        message:
          "the outcome could not be recorded under the idempotency key; whether the work was applied is unknown",
      });
      expect(defects).toEqual([query]);
      expect(runs).toBe(1);
      const repeat = await requested([], "run", store);
      expect(data(repeat.answer)).toEqual({ tool: "jobs" });
      expect(repeat.runs).toBe(1);
    });

    test("a refusal whose key cannot be released is still the refusal", async () => {
      const { answer, defects } = await requested(["release", "markUnknown"], "refuse");
      expect(error(answer)).toMatchObject({ code: "QUEUE_UNAVAILABLE", refused: true });
      expect(defects).toEqual([query, query]);
    });

    test("a store that dies is a defect like any other, and a key it held is unknown: nobody waits on it", async () => {
      const died = Effect.die(query);
      const reserving = await requested(["reserve"], "run", undefined, died);
      expect(error(reserving.answer)).toMatchObject({
        code: "INTERNAL",
        message: "the idempotency key could not be looked up; this request started nothing",
      });
      expect([reserving.defects, reserving.runs]).toEqual([[query], 0]);
      const settling = await requested(["settle"], "run", undefined, died);
      expect(error(settling.answer)).toMatchObject({
        code: "INTERNAL",
        message:
          "the outcome could not be recorded under the idempotency key; whether the work was applied is unknown",
        refused: false,
      });
      expect([settling.defects, settling.runs]).toEqual([[query], 1]);
      expect(data((await requested([], "run", settling.store)).answer)).toEqual({ tool: "jobs" });
    });

    test("a store that interrupts itself broke like one that dies: it is answered and reported, and nobody waits on its key", async () => {
      for (const [broken, runs, message] of [
        ["reserve", 0, "this request started nothing"],
        ["settle", 1, "whether the work was applied is unknown"],
      ] as const) {
        const met = await requested([broken], "run", undefined, Effect.interrupt);
        expect(error(met.answer)).toMatchObject({
          code: "INTERNAL",
          message: expect.stringContaining(message),
        });
        expect([met.defects.length, met.runs]).toEqual([1, runs]);
        expect(data((await requested([], "run", met.store)).answer)).toEqual({ tool: "jobs" });
      }
    });
  });

  test("after a handler that broke, the key stays bound to its payload: another payload is refused and nothing runs", async () => {
    const outcomes: Array<"throw" | "run"> = ["throw", "run"];
    const entered = { count: 0 };
    const jobs = tool(
      "jobs",
      memoryIdempotencyStore(),
      () => outcomes.shift() ?? "run",
      undefined,
      entered,
    );
    expect(error(await Effect.runPromise(jobs.handle("http", start)))).toMatchObject({
      code: "INTERNAL",
    });
    expect(
      error(
        await Effect.runPromise(
          jobs.handle("http", {
            operation: "start",
            arguments: { idempotencyKey: "k1", size: 2 },
          }),
        ),
      ),
    ).toMatchObject({
      code: "IDEMPOTENCY_KEY_CONFLICT",
      field: "/idempotencyKey",
    });
    expect(entered.count).toBe(1);
  });

  test("concurrent repeats after a handler that broke: one runs the work again, the others get its answer", async () => {
    const outcomes: Array<"throw" | "run"> = ["throw", "run", "throw"];
    const entered = { count: 0 };
    const jobs = tool(
      "jobs",
      memoryIdempotencyStore(),
      () => outcomes.shift() ?? "run",
      undefined,
      entered,
    );
    const [first, waiter] = await Promise.all([
      Effect.runPromise(jobs.handle("http", start)),
      Effect.runPromise(jobs.handle("http", start)),
    ]);
    expect(error(first)).toMatchObject({ code: "INTERNAL", refused: false });
    expect(data(waiter)).toEqual({ tool: "jobs" });
    expect(data(await Effect.runPromise(jobs.handle("http", start)))).toEqual({ tool: "jobs" });
    expect(entered.count).toBe(2);
  });

  test("overlapping repeats after a handler that broke start the second run once, and each gets that run's answer", async () => {
    // the first request breaks at once; every later one waits on the gate, so all repeats are in flight before any ends
    const gate = Promise.withResolvers<void>();
    const outcomes: Array<"throw" | "run"> = ["throw"];
    const entered = { count: 0 };
    // the store tells when the four repeats that lost the claim have reserved the key the winner holds in flight
    const base = memoryIdempotencyStore();
    const waiting = Promise.withResolvers<void>();
    let claimed = false;
    let reservesAfterClaim = 0;
    const store: IdempotencyStore = {
      ...base,
      claim: (scope) =>
        Effect.tap(base.claim(scope), (won) =>
          Effect.sync(() => {
            if (won) claimed = true;
          }),
        ),
      reserve: (scope, fingerprint) =>
        Effect.suspend(() => {
          if (claimed && ++reservesAfterClaim === 4) waiting.resolve();
          return base.reserve(scope, fingerprint);
        }),
    };
    const jobs = tool("jobs", store, () => outcomes.shift() ?? "run", gate.promise, entered);
    expect(error(await Effect.runPromise(jobs.handle("http", start)))).toMatchObject({
      code: "INTERNAL",
    });
    const repeats = Array.from({ length: 5 }, () => Effect.runPromise(jobs.handle("http", start)));
    await waiting.promise;
    gate.resolve();
    // a repeat that arrives while the second run is in flight waits for it and replays its answer (ATIP-0043 1 step 3)
    for (const repeat of await Promise.all(repeats)) expect(data(repeat)).toEqual({ tool: "jobs" });
    expect(entered.count).toBe(2);
  });

  test("a key is scoped to the tool: two tools on one store do not replay each other", async () => {
    const store = memoryIdempotencyStore();
    expect(
      data(await Effect.runPromise(tool("alpha", store, () => "run").handle("http", start))),
    ).toEqual({
      tool: "alpha",
    });
    expect(
      data(await Effect.runPromise(tool("beta", store, () => "run").handle("http", start))),
    ).toEqual({
      tool: "beta",
    });
  });

  test("a key is scoped to the caller: another caller with the same key and payload runs, and replays nothing of the first", async () => {
    const entered = { count: 0 };
    const jobs = tool("jobs", memoryIdempotencyStore(), () => "run", Promise.resolve(), entered);
    const first = await Effect.runPromise(jobs.handle("http", start, { caller: "a" }));
    const other = await Effect.runPromise(jobs.handle("http", start, { caller: "b" }));
    expect([error(first), error(other)]).toEqual([undefined, undefined]);
    expect(entered.count).toBe(2);
    // the first caller's repeat replays its own answer
    await Effect.runPromise(jobs.handle("http", start, { caller: "a" }));
    expect(entered.count).toBe(2);
  });
});

describe("a key is scoped to the resolved context (ATIP-0043 1 step 1, ATIP-0001 1.6)", () => {
  /** A replay-safe `start` whose context, the account, comes from `environment`; each answer names its run. */
  const contextual = (environment: { account: string }, entered: { count: number }) =>
    defineTool({
      name: "jobs",
      version: "1.0.0",
      level: "L1",
      surface: "v1",
      idempotency: memoryIdempotencyStore(),
      operations: [
        defineOperation(
          {
            operation: "start",
            summary: "Start a job in the account",
            effect: "write",
            idempotency: "replay-safe",
            input: z.object({
              idempotencyKey: reserved.idempotencyKey,
              size: z.int().optional().describe("The job's size"),
            }),
            outputs: [report("Started", z.object({ run: z.int(), account: z.string() }))],
            examples: [{}],
            context: () => Effect.succeed({ account: environment.account }),
          },
          ({ call }) => {
            entered.count += 1;
            return Effect.succeed({
              run: entered.count,
              account: String(call.context?.["account"]),
            });
          },
        ),
      ],
    });

  test("one caller, key and payload in two contexts runs twice; neither replays the other nor conflicts", async () => {
    const environment = { account: "north" };
    const entered = { count: 0 };
    const jobs = contextual(environment, entered);
    const north = await Effect.runPromise(jobs.handle("http", start, { caller: "a" }));
    environment.account = "south";
    const south = await Effect.runPromise(jobs.handle("http", start, { caller: "a" }));
    expect([data(north), data(south)]).toEqual([
      { run: 1, account: "north" },
      { run: 2, account: "south" },
    ]);
    expect([meta(north), meta(south)]).toMatchObject([
      { context: { account: "north" } },
      { context: { account: "south" } },
    ]);
    // each context's repeat replays its own answer
    environment.account = "north";
    expect(data(await Effect.runPromise(jobs.handle("http", start, { caller: "a" })))).toEqual({
      run: 1,
      account: "north",
    });
    expect(entered.count).toBe(2);
  });

  test("an answer before the context was resolved carries none", async () => {
    const answer = await Effect.runPromise(
      contextual({ account: "north" }, { count: 0 }).handle("http", {
        operation: "start",
        arguments: { size: "big" },
      }),
    );
    expect(error(answer)).toMatchObject({ code: "INPUT_INVALID" });
    expect(meta(answer)).not.toHaveProperty("context");
  });
});

describe("an unknown outcome keeps the key (ATIP-0043 1 step 5)", () => {
  /**
   * A tool whose `start` appends: it counts its effect, then breaks when `world.broken` is `true` (`"before"`: it
   * breaks before it counts); `reconcile` is what the operation's reconciler finds, a few milliseconds after it is
   * asked, if it has one. `jobs` is the inspection operation.
   */
  const jobsTool = (
    world: { effects: number; broken: boolean | "before"; gate?: Promise<void> },
    reconcile?: () => Reconciled<{ readonly job: number }>,
  ) =>
    defineTool({
      name: "jobs",
      version: "1.0.0",
      level: "L1",
      surface: "v1",
      idempotency: memoryIdempotencyStore(),
      operations: [
        defineOperation(
          {
            operation: "start",
            summary: "Start a job",
            effect: "write",
            idempotency: "appends",
            input: z.object({ idempotencyKey: reserved.idempotencyKey }),
            outputs: [report("Started", z.object({ job: z.int() }))],
            reconciliation: {
              error: Unreconciled,
              inspect: () => ({
                operation: "jobs",
                arguments: {},
                reason: "see whether the job was started",
              }),
              ...(reconcile === undefined
                ? {}
                : {
                    reconcile: () => Effect.sleep("5 millis").pipe(Effect.map(() => reconcile())),
                  }),
            },
            examples: [{}],
          },
          () =>
            Effect.gen(function* () {
              yield* Effect.promise(() => world.gate ?? Promise.resolve());
              if (world.broken === "before") throw new Error("the queue refused the connection");
              world.effects += 1;
              if (world.broken === true) throw new Error("the queue closed the connection");
              return { job: world.effects };
            }),
        ),
        defineOperation(
          {
            operation: "jobs",
            summary: "List the jobs",
            effect: "read",
            input: z.object({}),
            outputs: [report("Jobs", z.object({ jobs: z.int() }))],
            examples: [{}],
          },
          () => Effect.succeed({ jobs: world.effects }),
        ),
      ],
    });

  test("a repeat after a handler that broke past its effect is the REQUIRED refusal, and the effect ran once", async () => {
    const world = { effects: 0, broken: true };
    const jobs = jobsTool(world);
    expect(error(await Effect.runPromise(jobs.handle("http", start)))).toMatchObject({
      code: "INTERNAL",
      refused: false,
    });
    world.broken = false;
    for (const _ of [1, 2]) {
      const repeat = await Effect.runPromise(jobs.handle("http", start));
      expect(error(repeat)).toEqual({
        code: "JOB_RECONCILIATION_REQUIRED",
        message:
          "the outcome of the first request with this key is unknown, so the key stays reserved; nothing was started again",
        retryable: false,
        refused: true,
        field: "/idempotencyKey",
        hint: { text: "see whether the job was started", operation: "jobs", arguments: {} },
      });
      expect(meta(repeat)).toMatchObject({
        next: [{ operation: "jobs", arguments: {}, reason: "see whether the job was started" }],
      });
    }
    expect(world.effects).toBe(1);
    // another key is another request
    expect(
      data(
        await Effect.runPromise(
          jobs.handle("http", { operation: "start", arguments: { idempotencyKey: "k2" } }),
        ),
      ),
    ).toEqual({ job: 2 });
  });

  test("requests waiting on the key are answered when it becomes unknown: none waits forever, none starts the work", async () => {
    const gate = Promise.withResolvers<void>();
    const world = { effects: 0, broken: true, gate: gate.promise };
    const jobs = jobsTool(world);
    const first = Effect.runPromise(jobs.handle("http", start));
    const waiters = [
      Effect.runPromise(jobs.handle("http", start)),
      Effect.runPromise(jobs.handle("http", start)),
    ];
    gate.resolve();
    expect(error(await first)).toMatchObject({ code: "INTERNAL" });
    for (const waiter of await Promise.all(waiters))
      expect(error(waiter)).toMatchObject({ code: "JOB_RECONCILIATION_REQUIRED", refused: true });
    expect(world.effects).toBe(1);
  });

  test("a reconciler that finds the work done settles the key with that answer", async () => {
    const world = { effects: 0, broken: true };
    let asked = 0;
    const jobs = jobsTool(world, () => {
      asked += 1;
      return { outcome: "done", data: { job: world.effects } };
    });
    expect(error(await Effect.runPromise(jobs.handle("http", start)))).toMatchObject({
      code: "INTERNAL",
    });
    expect(data(await Effect.runPromise(jobs.handle("http", start)))).toEqual({ job: 1 });
    expect(data(await Effect.runPromise(jobs.handle("http", start)))).toEqual({ job: 1 });
    expect([world.effects, asked]).toEqual([1, 1]);
  });

  test("a reconciler that finds the work never started frees the key, and the repeat runs it", async () => {
    const world = { effects: 0, broken: true };
    const jobs = jobsTool(world, () => {
      world.effects -= 1;
      return { outcome: "not-started" };
    });
    expect(error(await Effect.runPromise(jobs.handle("http", start)))).toMatchObject({
      code: "INTERNAL",
    });
    world.broken = false;
    expect(data(await Effect.runPromise(jobs.handle("http", start)))).toEqual({ job: 1 });
    expect(data(await Effect.runPromise(jobs.handle("http", start)))).toEqual({ job: 1 });
    expect(world.effects).toBe(1);
  });

  test("a reconciler that still cannot tell is the REQUIRED refusal", async () => {
    const jobs = jobsTool({ effects: 0, broken: true }, () => ({ outcome: "unknown" }));
    await Effect.runPromise(jobs.handle("http", start));
    expect(error(await Effect.runPromise(jobs.handle("http", start)))).toMatchObject({
      code: "JOB_RECONCILIATION_REQUIRED",
    });
  });

  test("concurrent repeats of an unknown key: one claims it and runs the work never started, the others get its answer", async () => {
    const world: { effects: number; broken: boolean | "before" } = { effects: 0, broken: "before" };
    let asked = 0;
    const jobs = jobsTool(world, () => {
      asked += 1;
      return { outcome: "not-started" };
    });
    expect(error(await Effect.runPromise(jobs.handle("http", start)))).toMatchObject({
      code: "INTERNAL",
    });
    world.broken = false;
    const repeats = await Promise.all(
      Array.from({ length: 6 }, () => Effect.runPromise(jobs.handle("http", start))),
    );
    for (const repeat of repeats) expect(data(repeat)).toEqual({ job: 1 });
    expect([world.effects, asked]).toEqual([1, 1]);
  });

  test("concurrent repeats a reconciler cannot settle are each answered, and none starts the work", async () => {
    const world = { effects: 0, broken: true };
    const jobs = jobsTool(world, () => ({ outcome: "unknown" }));
    await Effect.runPromise(jobs.handle("http", start));
    world.broken = false;
    const repeats = await Promise.all(
      Array.from({ length: 6 }, () => Effect.runPromise(jobs.handle("http", start))),
    );
    for (const repeat of repeats)
      expect(error(repeat)).toMatchObject({ code: "JOB_RECONCILIATION_REQUIRED" });
    expect(world.effects).toBe(1);
  });
});

describe("a destructive operation's plan makes no effect (ATIP-0008 2)", () => {
  test("a defect in plan() frees the key: the retry with the same key commits", async () => {
    let broken = false;
    let deleted = 0;
    const effects = [{ action: "delete", target: "old.log" }];
    const tool = defineTool({
      name: "files",
      version: "1.0.0",
      level: "L1",
      surface: "v1",
      idempotency: memoryIdempotencyStore(),
      operations: [
        defineOperation(
          {
            operation: "prune",
            summary: "Delete the old files",
            effect: "destructive",
            idempotency: "replay-safe",
            input: z.object({
              commit: reserved.commit,
              planDigest: reserved.planDigest,
              idempotencyKey: reserved.idempotencyKey,
            }),
            outputs: [
              report(
                "Pruned",
                z.object({
                  committed: z.boolean(),
                  planDigest: z.string().optional(),
                  effects: z.array(z.object({})).optional(),
                  deleted: z.int().optional(),
                }),
              ),
            ],
            examples: [{}],
          },
          {
            plan: () => {
              if (broken) {
                broken = false;
                throw new Error("the listing broke");
              }
              return Effect.succeed({ data: {}, effects });
            },
            commit: () =>
              Effect.sync(() => {
                deleted += 1;
                return { deleted };
              }),
          },
        ),
      ],
    });
    // the digest covers the arguments of the preview but the key, which determines no effect (ATIP-0041 1.2)
    const planDigest = planDigestOf({ operation: "prune", arguments: {}, effects, data: {} });
    broken = true;
    const commit = {
      operation: "prune",
      arguments: { commit: true, planDigest, idempotencyKey: "k1" },
    };
    expect(error(await Effect.runPromise(tool.handle("http", commit)))).toMatchObject({
      code: "INTERNAL",
    });
    expect(data(await Effect.runPromise(tool.handle("http", commit)))).toMatchObject({
      committed: true,
      deleted: 1,
    });
    expect(data(await Effect.runPromise(tool.handle("http", commit)))).toMatchObject({
      committed: true,
      deleted: 1,
    });
    expect(deleted).toBe(1);
  });
});

describe("a refused second run keeps an unknown key (ATIP-0043 1 steps 5 and 8)", () => {
  test("a commit broke after it deleted: its repeat is PLAN_STALE, and another payload under the key stays a conflict", async () => {
    const files = ["old.log"];
    const tool = defineTool({
      name: "files",
      version: "1.0.0",
      level: "L1",
      surface: "v1",
      idempotency: memoryIdempotencyStore(),
      operations: [
        defineOperation(
          {
            operation: "prune",
            summary: "Delete the old files",
            effect: "destructive",
            idempotency: "replay-safe",
            input: z.object({
              commit: reserved.commit,
              planDigest: reserved.planDigest,
              idempotencyKey: reserved.idempotencyKey,
            }),
            outputs: [
              report(
                "Pruned",
                z.object({
                  committed: z.boolean(),
                  planDigest: z.string().optional(),
                  effects: z.array(z.object({})).optional(),
                }),
              ),
            ],
            examples: [{}],
          },
          {
            plan: () =>
              Effect.succeed({
                data: {},
                effects: files.map((target) => ({ action: "delete", target })),
              }),
            commit: () =>
              Effect.sync(() => {
                files.length = 0;
                throw new Error("the disk went away");
              }),
          },
        ),
      ],
    });
    const call = (args: JsonObject) =>
      Effect.runPromise(tool.handle("http", { operation: "prune", arguments: args }));
    const first = data(await call({})) as { planDigest: string };
    const commit = { commit: true, planDigest: first.planDigest, idempotencyKey: "k1" };
    expect(error(await call(commit))).toMatchObject({ code: "INTERNAL", refused: false });
    // the second run plans what is left, so the digest of the first plan is stale
    expect(error(await call(commit))).toMatchObject({ code: "PLAN_STALE", refused: true });
    const next = data(await call({})) as { planDigest: string };
    expect(error(await call({ ...commit, planDigest: next.planDigest }))).toMatchObject({
      code: "IDEMPOTENCY_KEY_CONFLICT",
      field: "/idempotencyKey",
    });
  });
});

describe("a request that changes nothing uses no key, and a refused one leaves it free (ATIP-0043 1 steps 7 and 8)", () => {
  /** A tool whose `apply` counts the writes it made and whose `drop` counts its commits. */
  const tool = () => {
    const writes = { applied: 0, dropped: 0 };
    const keyed = { idempotencyKey: reserved.idempotencyKey };
    const Applied = z.object({ applied: z.boolean() });
    const acme = defineTool({
      name: "acme",
      version: "1.0.0",
      level: "L1",
      surface: "v1",
      idempotency: memoryIdempotencyStore(),
      operations: [
        defineOperation(
          {
            operation: "apply",
            summary: "Apply a change",
            effect: "write",
            idempotency: "replay-safe",
            input: z.object({ ...keyed, dryRun: reserved.dryRun }),
            outputs: [report("Applied", Applied)],
            examples: [{}],
          },
          ({ input }) =>
            Effect.sync(() => {
              if (input.dryRun !== true) writes.applied += 1;
              return { applied: input.dryRun !== true };
            }),
        ),
        defineOperation(
          {
            operation: "drop",
            summary: "Drop everything",
            effect: "destructive",
            idempotency: "replay-safe",
            input: z.object({
              ...keyed,
              commit: reserved.commit,
              planDigest: reserved.planDigest,
            }),
            outputs: [
              report(
                "Dropped",
                z.object({
                  name: z.string(),
                  committed: z.boolean(),
                  planDigest: z.string().optional(),
                  effects: z.array(z.object({})).optional(),
                }),
              ),
            ],
            examples: [{}],
          },
          {
            plan: () =>
              Effect.succeed({
                data: { name: "all" },
                effects: [{ action: "drop", record: "everything" }],
              }),
            commit: () =>
              Effect.sync(() => {
                writes.dropped += 1;
                return { name: "all" };
              }),
          },
        ),
      ],
    });
    const call = (operation: string, args: JsonObject = {}) =>
      Effect.runPromise(
        acme.handle("http", { operation, arguments: { idempotencyKey: "k1", ...args } }),
      );
    return { writes, call, acme };
  };

  test("a dry run leaves the key free: the write under the same key runs", async () => {
    const { writes, call } = tool();
    expect(data(await call("apply", { dryRun: true }))).toEqual({ applied: false });
    expect(data(await call("apply"))).toEqual({ applied: true });
    expect(writes.applied).toBe(1);
  });

  test("a dry run after the write is answered as a dry run, and a repeat of the write still replays", async () => {
    const { writes, call } = tool();
    await call("apply");
    expect(data(await call("apply", { dryRun: true }))).toEqual({ applied: false });
    expect(data(await call("apply"))).toEqual({ applied: true });
    expect(writes.applied).toBe(1);
  });

  test("a preview after the commit is answered as a preview, and a repeat of the commit still replays", async () => {
    const { writes, call } = tool();
    const { planDigest } = data(await call("drop")) as { planDigest: string };
    const commit = { commit: true, planDigest };
    expect(data(await call("drop", commit))).toMatchObject({ committed: true });
    expect(data(await call("drop"))).toMatchObject({ committed: false, planDigest });
    expect(data(await call("drop", commit))).toMatchObject({ committed: true });
    expect(writes.dropped).toBe(1);
  });

  test("a commit refused with PLAN_STALE frees its key: the commit with the new digest runs under it", async () => {
    const { writes, call } = tool();
    const { planDigest } = data(await call("drop")) as { planDigest: string };
    expect(error(await call("drop", { commit: true, planDigest: "stale" }))).toMatchObject({
      code: "PLAN_STALE",
      refused: true,
    });
    expect(data(await call("drop", { commit: true, planDigest }))).toMatchObject({
      committed: true,
    });
    expect(writes.dropped).toBe(1);
  });

  for (const binding of ["cli", "http", "mcp"] as const)
    test(`a commit takes a key its preview did not carry, and another than its preview carried, over ${binding} (issue #231)`, async () => {
      for (const given of [{}, { idempotencyKey: "preview" }]) {
        const { writes, acme } = tool();
        const preview = await Effect.runPromise(
          acme.handle(binding, { operation: "drop", arguments: given }),
        );
        const { planDigest } = data(preview) as { planDigest: string };
        const commit = { commit: true, planDigest, idempotencyKey: "commit" };
        const committed = await Effect.runPromise(
          acme.handle(binding, { operation: "drop", arguments: commit }),
        );
        expect(data(committed)).toMatchObject({ committed: true });
        expect(writes.dropped).toBe(1);
      }
    });
});

describe("what defineOperation and defineTool refuse (ATIP-0043 1 step 5)", () => {
  const job = (spec: Record<string, unknown>) =>
    defineOperation(
      {
        operation: "start",
        summary: "Start a job",
        effect: "write",
        idempotency: "appends",
        input: z.object({ idempotencyKey: reserved.idempotencyKey }),
        outputs: [report("Started", z.object({ job: z.int() }))],
        examples: [{}],
        ...spec,
      },
      () => Effect.succeed({ job: 1 }),
    );

  test("an operation that takes idempotencyKey and is not replay-safe declares reconciliation", () => {
    expect(() => job({})).toThrow(
      /start: an operation that takes idempotencyKey and is not replay-safe declares reconciliation/,
    );
  });

  test("its code has the condition REQUIRED", () => {
    expect(() =>
      job({
        reconciliation: { error: Busy, inspect: () => ({ operation: "jobs", arguments: {} }) },
      }),
    ).toThrow(
      /reconciliation.error QUEUE_UNAVAILABLE is a code of the tool.s own whose condition is REQUIRED/,
    );
  });

  test("its code is the tool's own, never a core code", () => {
    const core = { ...Busy, code: "AUTHENTICATION_REQUIRED" } as unknown as typeof Busy;
    expect(() =>
      job({
        reconciliation: { error: core, inspect: () => ({ operation: "jobs", arguments: {} }) },
      }),
    ).toThrow(
      /reconciliation.error AUTHENTICATION_REQUIRED is a code of the tool's own whose condition is REQUIRED/,
    );
  });

  test("its inspection step names a read operation of the tool", () => {
    const operation = job({
      reconciliation: {
        error: Unreconciled,
        inspect: () => ({ operation: "start", arguments: {} }),
      },
    });
    expect(() =>
      defineTool({
        name: "jobs",
        version: "1.0.0",
        level: "L1",
        surface: "v1",
        idempotency: memoryIdempotencyStore(),
        operations: [operation],
      }),
    ).toThrow(/start: reconciliation.inspect names start, which is no read operation of the tool/);
  });

  test("the code is in the operation's errors and the registry", () => {
    const operation = job({
      reconciliation: {
        error: Unreconciled,
        inspect: () => ({ operation: "jobs", arguments: {} }),
      },
    });
    const list = defineOperation(
      {
        operation: "jobs",
        summary: "List the jobs",
        effect: "read",
        input: z.object({}),
        outputs: [report("Jobs", z.object({}))],
        examples: [{}],
      },
      () => Effect.succeed({}),
    );
    const catalog = defineTool({
      name: "jobs",
      version: "1.0.0",
      level: "L1",
      surface: "v1",
      idempotency: memoryIdempotencyStore(),
      operations: [operation, list],
    }).catalog("cli");
    expect(catalog.operations.get("start")?.document["errors"]).toEqual([
      "JOB_RECONCILIATION_REQUIRED",
    ]);
    expect(catalog.errors.map((entry) => entry.code)).toContain("JOB_RECONCILIATION_REQUIRED");
  });
});
