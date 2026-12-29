/**
 * What a host puts around the Effect of a request reaches every hook, store method and operation of that request and of
 * no other: its services, its span, and the interruption of a caller that leaves.
 */
import { describe, expect, test } from "bun:test";
import { Context, Deferred, Effect, Exit, Fiber, Option, Stream, Tracer } from "effect";
import { z } from "zod";
import {
  builtin,
  defineError,
  defineOperation,
  defineTool,
  fetchHandler,
  type IdempotencyStore,
  type JsonObject,
  mcpHandler,
  memoryIdempotencyStore,
  memoryPlanStore,
  type Observation,
  type PlanStore,
  report,
  stream,
  toWebHandler,
} from "../src/index.ts";
import { reserved } from "../src/zod.ts";
import { told } from "./support.ts";

/** The one request a hook runs for, as a host would hold its caller, its id and what its hooks tell each other. */
class CurrentCall extends Context.Service<
  CurrentCall,
  { readonly id: string; readonly told: Array<string> }
>()("test/host-services/CurrentCall") {}

const Unreconciled = defineError({
  code: "ORDER_RECONCILIATION_REQUIRED",
  meaning: "Nothing says whether the order was placed",
  fix: "See the orders",
});

/** Notes that `where` ran, in the request it ran for, after giving every other request its turn. */
const seenBy = (where: string) =>
  Effect.gen(function* () {
    yield* Effect.yieldNow;
    const { id, told: names } = yield* CurrentCall;
    yield* Effect.yieldNow;
    names.push(`${where}:${id}`);
    return id;
  }).pipe(Effect.withSpan(where));

const keys = memoryIdempotencyStore();
/** A store that needs the request too; its `outcome` is what a repeat waits on. */
const store: IdempotencyStore<CurrentCall> = {
  reserve: (scope, fingerprint) =>
    Effect.andThen(
      seenBy("reserve"),
      Effect.map(keys.reserve(scope, fingerprint), (hold) =>
        hold.kind === "reserved"
          ? hold
          : { ...hold, outcome: Effect.andThen(seenBy("outcome"), hold.outcome) },
      ),
    ),
  claim: (scope) => Effect.andThen(seenBy("claim"), keys.claim(scope)),
  settle: (scope, answer) => Effect.andThen(seenBy("settle"), keys.settle(scope, answer)),
  release: (scope) => Effect.andThen(seenBy("release"), keys.release(scope)),
  markUnknown: (scope) => Effect.andThen(seenBy("markUnknown"), keys.markUnknown(scope)),
};
const notes = memoryPlanStore();
const plans: PlanStore<CurrentCall> = {
  read: (key) => Effect.andThen(seenBy("notes.read"), notes.read(key)),
  write: (key, digest) => Effect.andThen(seenBy("notes.write"), notes.write(key, digest)),
  take: (key) => Effect.andThen(seenBy("notes.take"), notes.take(key)),
};

const Who = report("Who", z.object({ id: z.string() }));
const who = (id: string) => ({ id });
const shop = defineTool({
  name: "shop",
  version: "1.0.0",
  level: "L1",
  surface: "v1",
  idempotency: store,
  plans,
  authorize: () => Effect.asVoid(seenBy("authorize")),
  operations: [
    builtin.schema,
    defineOperation(
      {
        operation: "show",
        summary: "Show who asks",
        effect: "read",
        input: z.object({}),
        outputs: [Who],
        examples: [{}],
        context: () => Effect.map(seenBy("context"), who),
        resolve: ({ input }) => Effect.as(seenBy("resolve"), input),
      },
      () => Effect.map(seenBy("handler"), who),
    ),
    defineOperation(
      {
        operation: "place",
        summary: "Place an order",
        effect: "write",
        idempotency: "replay-safe",
        input: z.object({ idempotencyKey: reserved.idempotencyKey }),
        outputs: [Who],
        examples: [{}],
      },
      () => Effect.map(seenBy("handler"), who),
    ),
    defineOperation(
      {
        operation: "prune",
        summary: "Prune the orders",
        effect: "destructive",
        idempotency: "replay-safe",
        planMemory: {},
        input: z.object({ commit: reserved.commit, planDigest: reserved.planDigest }),
        outputs: [report("Pruned", { type: "object" })],
        examples: [{}],
      },
      {
        plan: () => Effect.as(seenBy("plan"), { data: {}, effects: [] }),
        commit: () => Effect.as(seenBy("commit"), {}),
      },
    ),
    defineOperation(
      {
        operation: "follow",
        summary: "Follow the orders",
        effect: "read",
        input: z.object({}),
        outputs: [stream("Followed", z.object({}), "Order", z.object({ id: z.string() }))],
        examples: [{}],
      },
      ({ call }) =>
        Effect.gen(function* () {
          yield* call.emit({ id: yield* seenBy("first") });
          yield* call.emit({ id: yield* seenBy("second") });
          return {};
        }),
    ),
  ],
});

const http = fetchHandler(shop, {
  authenticate: () => Effect.map(seenBy("authenticate"), (caller) => ({ caller })),
  requestMeta: () => Effect.map(seenBy("requestMeta"), (id) => ({ "x-request-id": id })),
  session: () => seenBy("session"),
  observe: () => Effect.asVoid(seenBy("observe")),
});
const request = (operation: string, init: RequestInit = {}) =>
  new Request(`https://shop.example/v1/${operation}`, init);

/** `run` as the request `id`: what its hooks said, in order, and its answer. */
const as = <A>(id: string, run: Effect.Effect<A, never, CurrentCall>) => {
  const names: Array<string> = [];
  return Effect.map(Effect.provideService(run, CurrentCall, { id, told: names }), (answer) => ({
    answer,
    names,
  }));
};
const envelopeOf = (response: Response) =>
  Effect.promise(async () => (await response.json()) as JsonObject);

describe("a service of one request", () => {
  /** What `operation` makes the hooks say, as every request but the one asked for must not see. */
  const said: ReadonlyArray<readonly [string, RequestInit, ReadonlyArray<string>]> = [
    [
      "show",
      {},
      ["requestMeta", "authenticate", "session", "resolve", "authorize", "context", "handler"],
    ],
    [
      "place",
      { method: "POST" },
      ["requestMeta", "authenticate", "session", "authorize", "reserve", "handler", "settle"],
    ],
    [
      "prune",
      { method: "POST" },
      ["requestMeta", "authenticate", "session", "authorize", "plan", "notes.write"],
    ],
    [
      "prune?commit=true",
      { method: "POST" },
      ["requestMeta", "authenticate", "session", "authorize"].concat([
        "notes.read",
        "plan",
        "notes.take",
        "commit",
      ]),
    ],
  ];
  for (const [operation, init, hooks] of said)
    test(`${operation}: each hook, store method and operation reads its own, with twenty requests at once`, async () => {
      const ids = Array.from({ length: 20 }, (_, index) => `r${index}`);
      const answered = await Effect.runPromise(
        Effect.forEach(
          ids,
          (id) =>
            as(
              id,
              http(
                request(operation, {
                  ...init,
                  headers: operation === "place" ? { "idempotency-key": `"${id}"` } : {},
                }),
              ).pipe(Effect.flatMap(envelopeOf)),
            ),
          { concurrency: "unbounded" },
        ),
      );
      for (const [index, { answer, names }] of answered.entries()) {
        const id = ids[index] ?? "";
        if (operation === "show" || operation === "place")
          expect(answer).toMatchObject({ ok: true, data: { id } });
        expect(answer).toMatchObject({ ok: true, meta: { "x-request-id": id } });
        expect(names).toEqual([...hooks, "observe"].map((hook) => `${hook}:${id}`));
      }
    });

  test("the run behind a stream reads it too, after its response was built", async () => {
    const { answer, names } = await Effect.runPromise(
      as(
        "s1",
        Effect.flatMap(http(request("follow")), (response) =>
          Effect.promise(() => response.text()),
        ),
      ),
    );
    expect(answer.match(/"id":"s1"/gu)).toHaveLength(2);
    expect(names.slice(-3)).toEqual(["first:s1", "second:s1", "observe:s1"]);
  });

  test("MCP: two messages at once on one handler", async () => {
    const mcp = mcpHandler(shop);
    const call = (id: string) =>
      as(
        id,
        mcp.handle(
          {
            jsonrpc: "2.0",
            id,
            method: "tools/call",
            params: {
              name: "read",
              arguments: { operation: "follow", arguments: {} },
              _meta: {
                "io.modelcontextprotocol/protocolVersion": "2026-07-28",
                "io.modelcontextprotocol/clientCapabilities": {},
                progressToken: id,
              },
            },
          },
          () => Effect.asVoid(seenBy("notify")),
        ),
      );
    const both = await Effect.runPromise(
      Effect.all([call("m1"), call("m2")], { concurrency: "unbounded" }),
    );
    for (const [index, { answer, names }] of both.entries()) {
      const id = `m${index + 1}`;
      expect(answer).toMatchObject({ id, result: { isError: false } });
      expect(names.toSorted()).toEqual(
        ["authorize", "first", "notify", "notify", "second"].map((hook) => `${hook}:${id}`),
      );
    }
  });

  test("toWebHandler takes the services every request shares", async () => {
    const names: Array<string> = [];
    const web = toWebHandler(http, Context.make(CurrentCall, { id: "all", told: names }));
    const answer = (await (await web(request("show"))).json()) as JsonObject;
    expect(answer).toMatchObject({ ok: true, data: { id: "all" } });
    expect(names.at(-1)).toBe("observe:all");
  });
});

test("the span of a hook lies under the span the host runs the request in", async () => {
  const parents = new Map<string, string | undefined>();
  const tracer = Tracer.make({
    span: (options) => {
      parents.set(
        options.name,
        Option.getOrUndefined(
          Option.map(options.parent, (parent) =>
            parent._tag === "Span" ? parent.name : parent.spanId,
          ),
        ),
      );
      return new Tracer.NativeSpan(options);
    },
  });
  await Effect.runPromise(
    as(
      "t1",
      http(request("place", { method: "POST", headers: { "idempotency-key": '"t1"' } })),
    ).pipe(Effect.withSpan("the host's request"), Effect.withTracer(tracer)),
  );
  for (const hook of ["requestMeta", "authenticate", "authorize", "reserve", "handler", "settle"])
    expect([hook, parents.get(hook)]).toEqual([hook, "the host's request"]);
  expect(parents.get("observe")).toBe("the host's request");
});

describe("a caller that leaves", () => {
  /** A step that never ends by itself: `entered` once it runs, and `ended` once it is interrupted. */
  const stalled = () => {
    const entered = Deferred.makeUnsafe<void>();
    const world = { ended: false };
    const step = Effect.andThen(Deferred.succeed(entered, undefined), Effect.never).pipe(
      Effect.onInterrupt(() => Effect.sync(() => void (world.ended = true))),
    );
    return { entered: Deferred.await(entered), world, step };
  };
  type Step = Effect.Effect<void>;
  /** A tool of which `at` names the step that stalls. */
  const tool = (steps: Partial<Record<string, Step>>, kept: IdempotencyStore) => {
    const world = { runs: 0 };
    const at = (name: string): Effect.Effect<void> => steps[name] ?? Effect.void;
    const place = {
      summary: "Place an order",
      effect: "write",
      input: z.object({ idempotencyKey: reserved.idempotencyKey }),
      outputs: [report("Placed", z.object({ runs: z.int() }))],
      examples: [{}],
    } as const;
    const made = defineTool({
      name: "stalls",
      version: "1.0.0",
      level: "L1",
      surface: "v1",
      idempotency: kept,
      authorize: () => at("authorize"),
      operations: [
        defineOperation(
          {
            operation: "look",
            summary: "Look",
            effect: "read",
            input: z.object({}),
            outputs: [report("Looked", z.object({}))],
            examples: [{}],
          },
          () => Effect.as(at("handler"), {}),
        ),
        defineOperation({ ...place, operation: "place", idempotency: "replay-safe" }, () =>
          Effect.suspend(() => {
            world.runs += 1;
            return Effect.as(at("place"), { runs: world.runs });
          }),
        ),
        defineOperation(
          {
            ...place,
            operation: "append",
            idempotency: "appends",
            reconciliation: {
              error: Unreconciled,
              inspect: () => ({ operation: "look", arguments: {}, reason: "see the orders" }),
              reconcile: () =>
                Effect.as(at("reconcile"), {
                  outcome: "done",
                  data: { runs: world.runs },
                } as const),
            },
          },
          () =>
            Effect.sync(() => {
              world.runs += 1;
              throw new Error("the line broke");
            }),
        ),
        defineOperation(
          {
            operation: "prune",
            summary: "Prune",
            effect: "destructive",
            idempotency: "replay-safe",
            input: z.object({
              commit: reserved.commit,
              planDigest: reserved.planDigest,
              idempotencyKey: reserved.idempotencyKey,
            }),
            constraints: [
              { rule: "requires", if: { name: "commit" }, require: ["planDigest"] },
              { rule: "requires", if: { name: "planDigest" }, require: ["commit"] },
            ],
            outputs: [report("Pruned", { type: "object" })],
            examples: [{}],
          },
          {
            plan: () => Effect.as(at("plan"), { data: {}, effects: [], digest: "d" }),
            commit: () => Effect.sync(() => ({ runs: ++world.runs })),
          },
        ),
      ],
    });
    return { made, world };
  };
  const post = (operation: string) =>
    new Request(`https://stalls.example/v1/${operation}`, {
      method: "POST",
      headers: { "idempotency-key": '"k"' },
    });

  const hooks: ReadonlyArray<readonly [string, Request]> = [
    ["requestMeta", request("look")],
    ["authenticate", request("look")],
    ["session", request("look")],
    ["authorize", request("look")],
    ["handler", request("look")],
    ["plan", post("prune?commit=true&planDigest=d")],
  ];
  for (const [name, asked] of hooks)
    test(`interrupts ${name}, is observed with 499, and leaves no key behind`, async () => {
      const { entered, step, world } = stalled();
      const kept = memoryIdempotencyStore();
      const { made } = tool({ [name]: step }, kept);
      const at = <A>(hook: string, value: A) => (hook === name ? step : Effect.succeed(value));
      const seen: Array<Observation> = [];
      const web = toWebHandler(
        fetchHandler(made, {
          authenticate: () => at("authenticate", { caller: "ann" }),
          requestMeta: () => at("requestMeta", {}),
          session: () => at("session", undefined),
          observe: told((event) => seen.push(event)),
        }),
      );
      const client = new AbortController();
      const left = web(new Request(asked, { signal: client.signal }));
      await Effect.runPromise(entered);
      client.abort();
      expect((await left).status).toBe(499);
      expect(world.ended).toBe(true);
      expect(seen.map(({ status, error }) => ({ status, error }))).toEqual([
        { status: 499, error: undefined },
      ]);
      // the key is free: the same request, let through, does its work
      const { made: again, world: ran } = tool({}, kept);
      const answer = await toWebHandler(
        fetchHandler(again, { authenticate: () => Effect.succeed({ caller: "ann" }) }),
      )(new Request(asked));
      expect(answer.status).toBe(200);
      expect(ran.runs).toBe(name === "plan" ? 1 : 0);
    });

  const placing = { operation: "place", arguments: { idempotencyKey: "k" } };
  test("does not cut a write that began: it is settled under its key, and the repeat gets its answer", async () => {
    const gate = Deferred.makeUnsafe<void>();
    const entered = Deferred.makeUnsafe<void>();
    const kept = memoryIdempotencyStore();
    const step = Effect.andThen(Deferred.succeed(entered, undefined), Deferred.await(gate));
    const { made, world } = tool({ place: step }, kept);
    await Effect.runPromise(
      Effect.gen(function* () {
        const first = yield* Effect.forkChild(made.handle("http", placing));
        yield* Deferred.await(entered);
        first.interruptUnsafe();
        yield* Effect.yieldNow;
        expect(first.pollUnsafe()).toBeUndefined();
        yield* Deferred.succeed(gate, undefined);
        expect(Exit.isFailure(yield* Fiber.await(first))).toBe(true);
        expect(yield* made.handle("http", placing)).toMatchObject({
          envelope: { ok: true, data: { runs: 1 } },
        });
      }),
    );
    expect(world.runs).toBe(1);
  });

  test("ends the wait for a key another request holds, and not that request", async () => {
    const { entered, step } = stalled();
    const kept = memoryIdempotencyStore();
    const { made, world } = tool({ place: step }, kept);
    await Effect.runPromise(
      Effect.gen(function* () {
        const first = yield* Effect.forkDetach(made.handle("http", placing));
        yield* entered;
        const waiter = yield* Effect.forkChild(made.handle("http", placing), {
          startImmediately: true,
        });
        yield* Effect.yieldNow;
        expect(waiter.pollUnsafe()).toBeUndefined();
        yield* Fiber.interrupt(waiter);
        expect(first.pollUnsafe()).toBeUndefined();
      }),
    );
    expect(world.runs).toBe(1);
  });

  test("while the reconciler asks, leaves the key unknown: the next repeat asks again", async () => {
    const { entered, step, world: asked } = stalled();
    const kept = memoryIdempotencyStore();
    const appending = { operation: "append", arguments: { idempotencyKey: "k" } };
    const { made } = tool({ reconcile: step }, kept);
    const { made: later } = tool({}, kept);
    await Effect.runPromise(
      Effect.gen(function* () {
        expect(yield* made.handle("http", appending)).toMatchObject({
          envelope: { error: { code: "INTERNAL" } },
        });
        const repeat = yield* Effect.forkChild(made.handle("http", appending));
        yield* entered;
        yield* Fiber.interrupt(repeat);
        expect(asked.ended).toBe(true);
        expect(yield* later.handle("http", appending)).toMatchObject({
          envelope: { ok: true, data: { runs: 0 } },
        });
      }),
    );
  });
});

test("a caller that leaves while the note of its plan is taken: the commit does not start", async () => {
  const kept = memoryPlanStore();
  const entered = Deferred.makeUnsafe<void>();
  const gate = Deferred.makeUnsafe<void>();
  const world = { commits: 0 };
  const prune = defineTool({
    name: "taken",
    version: "1.0.0",
    level: "L1",
    surface: "v1",
    plans: {
      ...kept,
      take: (key) =>
        Deferred.succeed(entered, undefined).pipe(
          Effect.andThen(Deferred.await(gate)),
          Effect.andThen(kept.take(key)),
        ),
    },
    operations: [
      defineOperation(
        {
          operation: "prune",
          summary: "Prune",
          effect: "destructive",
          idempotency: "replay-safe",
          planMemory: {},
          input: z.object({ commit: reserved.commit, planDigest: reserved.planDigest }),
          outputs: [report("Pruned", { type: "object" })],
          examples: [{}],
        },
        {
          plan: () => Effect.succeed({ data: {}, effects: [] }),
          commit: () => Effect.sync(() => ({ commits: ++world.commits })),
        },
      ),
    ],
  });
  const ask = (args: JsonObject) =>
    prune.handle("http", { operation: "prune", arguments: args }, { session: "s" });
  await Effect.runPromise(
    Effect.gen(function* () {
      yield* ask({});
      const left = yield* Effect.forkChild(ask({ commit: true }));
      yield* Deferred.await(entered);
      left.interruptUnsafe();
      yield* Deferred.succeed(gate, undefined);
      expect(Exit.isFailure(yield* Fiber.await(left))).toBe(true);
    }),
  );
  expect(world.commits).toBe(0);
});

test("a hook that interrupts itself is a defect of the hook: the request is answered", async () => {
  const seen: Array<Observation> = [];
  const web = toWebHandler(
    fetchHandler(
      defineTool({
        name: "self",
        version: "1.0.0",
        level: "L1",
        surface: "v1",
        operations: [
          defineOperation(
            {
              operation: "look",
              summary: "Look",
              effect: "read",
              input: z.object({}),
              outputs: [report("Looked", z.object({}))],
              examples: [{}],
            },
            () => Effect.succeed({}),
          ),
        ],
        authorize: () => Effect.interrupt,
      }),
      { observe: told((event) => seen.push(event)) },
    ),
  );
  expect((await web(request("look"))).status).toBe(500);
  expect(seen).toMatchObject([{ operation: "look", status: 500, code: "INTERNAL" }]);
});

test("stdio ends with the failure of a notification that could not be written", async () => {
  const line = JSON.stringify({
    jsonrpc: "2.0",
    id: 1,
    method: "tools/call",
    params: {
      name: "read",
      arguments: { operation: "follow", arguments: {} },
      _meta: {
        "io.modelcontextprotocol/protocolVersion": "2026-07-28",
        "io.modelcontextprotocol/clientCapabilities": {},
        progressToken: 1,
      },
    },
  });
  const { answer } = await Effect.runPromise(
    as(
      "stdio",
      Effect.flip(
        mcpHandler(shop).serveStdio(Stream.make(`${line}\n`), () => Effect.fail("broken pipe")),
      ).pipe(Effect.orDie),
    ),
  );
  expect(answer).toBe("broken pipe");
});
