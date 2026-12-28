/**
 * What outlives what: a write goes on when its client leaves, an idempotency key is freed or marked unknown however its
 * handler ends, a repeat waits for the first request, and a request that never got as far as its handler (an `authorize`
 * without an answer, a body that stalls) leaves its key free. And a stream goes on after the last event a caller read.
 */
import { AsyncLocalStorage } from "node:async_hooks";
import { describe, expect, test } from "bun:test";
import { Effect, Stream } from "effect";
import { z } from "zod";
import {
  answer,
  CoreErrors,
  defineError,
  defineOperation,
  defineTool,
  fetchHandler,
  toWebHandler,
  type JsonObject,
  memoryIdempotencyStore,
  type Observation,
  report,
  stream,
  type ToolFailure,
  type ToolOptions,
} from "../src/index.ts";
import { reserved } from "../src/zod.ts";
import { plain, told } from "./support.ts";

const Unreconciled = defineError({
  code: "JOB_RECONCILIATION_REQUIRED",
  meaning: "Nothing says whether the job was started",
  fix: "See the job list",
});
const Busy = defineError({
  code: "QUEUE_UNAVAILABLE",
  meaning: "The queue is busy",
  fix: "Repeat later",
});

type End = Effect.Effect<{ readonly job: number }, ToolFailure<"QUEUE_UNAVAILABLE", never>>;

/**
 * A tool whose writes `start` (with a key) and `follow` (a stream) count a job once `gate` opens; `end` replaces how
 * `start` ends. `entered` counts the calls of a handler, and `arrived` is told of each.
 */
const jobsTool = (options: Partial<Pick<ToolOptions, "authorize" | "authorizeTimeout">> = {}) => {
  const world = {
    jobs: 0,
    entered: 0,
    gate: Promise.resolve() as Promise<unknown>,
    end: undefined as End | undefined,
    arrived: () => {},
    /** Emits an event on the stream of a `follow` that has ended. */
    late: Effect.void as Effect.Effect<void>,
  };
  const tool = defineTool({
    name: "jobs",
    version: "1.0.0",
    level: "L1",
    surface: "v1",
    idempotency: memoryIdempotencyStore(),
    ...options,
    operations: [
      defineOperation(
        {
          operation: "start",
          summary: "Start a job",
          effect: "write",
          idempotency: "appends",
          input: z.object({ idempotencyKey: reserved.idempotencyKey }),
          outputs: [report("Started", z.object({ job: z.int() }))],
          errors: [Busy],
          reconciliation: {
            error: Unreconciled,
            inspect: () => ({ operation: "jobs", arguments: {}, reason: "see the job list" }),
          },
          examples: [{}],
        },
        () =>
          Effect.suspend(() => {
            world.entered += 1;
            world.arrived();
            return Effect.promise(() => world.gate).pipe(
              Effect.flatMap(() => world.end ?? Effect.sync(() => ({ job: ++world.jobs }))),
            );
          }),
      ),
      defineOperation(
        {
          operation: "follow",
          summary: "Start a job and follow it",
          effect: "write",
          idempotency: "appends",
          input: z.object({}),
          outputs: [stream("Followed", z.object({ job: z.int() }), "Said", z.object({}))],
          examples: [{}],
        },
        ({ call }) =>
          Effect.gen(function* () {
            world.entered += 1;
            yield* call.emit({});
            yield* Effect.promise(() => world.gate);
            world.jobs += 1;
            yield* call.emit({});
            world.late = call.emit({});
            return { job: world.jobs };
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
        () => Effect.succeed({ jobs: world.jobs }),
      ),
    ],
  });
  return { tool, world };
};

const post = (operation: string, init: RequestInit = {}) =>
  new Request(`https://jobs.example/v1/${operation}`, {
    method: "POST",
    headers: { "idempotency-key": '"k1"' },
    ...init,
  });
const start = { operation: "start", arguments: { idempotencyKey: "k1" } };
const read = async (response: Response) => (await response.json()) as JsonObject;
/** A turn of the event loop, after which everything that waits on nothing outside has ended. */
const settled = () => {
  const { promise, resolve } = Promise.withResolvers<void>();
  setImmediate(resolve);
  return promise;
};

describe("a client that leaves during a write", () => {
  test("its aborted request still does the work and settles the key", async () => {
    const { tool, world } = jobsTool();
    const gate = Promise.withResolvers<void>();
    world.gate = gate.promise;
    const seen: Array<Observation> = [];
    const http = toWebHandler(
      fetchHandler(tool, { observe: told((event) => void seen.push(event)) }),
    );
    const client = new AbortController();
    const left = http(post("start", { signal: client.signal }));
    await settled();
    client.abort();
    await settled();
    expect(world).toMatchObject({ entered: 1, jobs: 0 });
    gate.resolve();
    // nobody reads this one: the answer is under the key
    expect((await left).status).toBe(499);
    expect(await read(await http(post("start")))).toMatchObject({ ok: true, data: { job: 1 } });
    expect(world).toMatchObject({ entered: 1, jobs: 1 });
    expect(seen.map(({ status, error }) => ({ status, error }))).toEqual([
      { status: 200, error: undefined },
      { status: 200, error: undefined },
    ]);
  });

  test("a client that closes its connection to a server leaves the work running", async () => {
    const { tool, world } = jobsTool();
    const gate = Promise.withResolvers<void>();
    world.gate = gate.promise;
    const arrived = Promise.withResolvers<void>();
    world.arrived = arrived.resolve;
    const server = Bun.serve({
      hostname: "127.0.0.1",
      port: 0,
      fetch: toWebHandler(fetchHandler(tool)),
    });
    try {
      const client = new AbortController();
      const send = (signal?: AbortSignal) =>
        fetch(new URL("/v1/start", server.url), {
          method: "POST",
          headers: { "idempotency-key": '"k1"' },
          ...(signal === undefined ? {} : { signal }),
        });
      const left = send(client.signal).catch(() => "left");
      await arrived.promise;
      client.abort();
      expect(await left).toBe("left");
      await settled();
      gate.resolve();
      expect(await read(await send())).toMatchObject({ ok: true, data: { job: 1 } });
      expect(world).toMatchObject({ entered: 1, jobs: 1 });
    } finally {
      await server.stop(true);
    }
  });

  test("a cancelled stream still does the work and is observed once", async () => {
    const { tool, world } = jobsTool();
    const gate = Promise.withResolvers<void>();
    world.gate = gate.promise;
    const seen: Array<Observation> = [];
    const http = toWebHandler(
      fetchHandler(tool, { observe: told((event) => void seen.push(event)) }),
    );
    const body = (await http(post("follow", { headers: {} }))).body as ReadableStream<Uint8Array>;
    const reader = body.getReader();
    await reader.read();
    await reader.cancel();
    expect(seen).toMatchObject([{ operation: "follow", status: 200 }]);
    gate.resolve();
    await settled();
    expect(world).toMatchObject({ entered: 1, jobs: 1 });
    expect(seen).toHaveLength(1);
  });
});

describe("a handler that ends without an answer while it holds a key", () => {
  const ends: Readonly<Record<string, End>> = {
    dies: Effect.die(new Error("the queue broke")),
    "throws a promise's rejection": Effect.promise(() => Promise.reject(new Error("reset"))),
    "answers its own interruption": Effect.interrupt,
    "is interrupted from outside": Effect.withFiber((fiber) => {
      fiber.interruptUnsafe();
      return Effect.never;
    }),
  };
  for (const [name, end] of Object.entries(ends))
    test(`one that ${name} is INTERNAL and its key unknown: a waiter and a repeat are told, and nothing runs again`, async () => {
      const { tool, world } = jobsTool();
      world.end = end;
      const defects: Array<unknown> = [];
      const first = Effect.runPromise(
        tool.handle("http", start, { defect: told((error) => void defects.push(error)) }),
      );
      const waiter = Effect.runPromise(tool.handle("http", start));
      expect(await first).toMatchObject({
        envelope: { ok: false, error: { code: "INTERNAL", message: "an unexpected defect" } },
      });
      const unknown = {
        envelope: { error: { code: "JOB_RECONCILIATION_REQUIRED", refused: true } },
      };
      expect(await waiter).toMatchObject(unknown);
      expect(await Effect.runPromise(tool.handle("http", start))).toMatchObject(unknown);
      expect(defects).toHaveLength(1);
      expect(world.entered).toBe(1);
    });

  test("one that refuses frees the key: the repeat runs", async () => {
    const { tool, world } = jobsTool();
    world.end = Busy.fail({ message: "the queue is busy" });
    expect(await Effect.runPromise(tool.handle("http", start))).toMatchObject({
      envelope: { error: { code: "QUEUE_UNAVAILABLE" } },
    });
    world.end = undefined;
    expect(await Effect.runPromise(tool.handle("http", start))).toMatchObject({
      envelope: { data: { job: 1 } },
    });
  });

  test("a child a handler left behind does not outlive it", async () => {
    const { tool, world } = jobsTool();
    let stopped = false;
    world.end = Effect.never.pipe(
      Effect.onInterrupt(() => Effect.sync(() => void (stopped = true))),
      Effect.forkChild({ startImmediately: true }),
      Effect.as({ job: 7 }),
    );
    expect(await Effect.runPromise(tool.handle("http", start))).toMatchObject({
      envelope: { data: { job: 7 } },
    });
    expect(stopped).toBe(true);
  });

  test("a handler's own time limit still ends its slow step", async () => {
    const { tool, world } = jobsTool();
    world.end = Effect.never.pipe(
      Effect.timeoutOrElse({ duration: 5, orElse: () => Effect.succeed({ job: 9 }) }),
    );
    expect(await read(await toWebHandler(fetchHandler(tool))(post("start")))).toMatchObject({
      data: { job: 9 },
    });
  });
});

describe("two equal requests at once", () => {
  test("the second waits for the first and both get its answer", async () => {
    const { tool, world } = jobsTool();
    const gate = Promise.withResolvers<void>();
    world.gate = gate.promise;
    const http = toWebHandler(fetchHandler(tool));
    const both = [http(post("start")), http(post("start"))];
    let answered = 0;
    for (const one of both) void one.then(() => (answered += 1));
    await settled();
    expect([answered, world.entered]).toEqual([0, 1]);
    gate.resolve();
    const texts = await Promise.all(both.map(async (one) => (await one).text()));
    expect(texts[0]).toBe(texts[1] as string);
    expect(JSON.parse(texts[0] as string)).toMatchObject({ ok: true, data: { job: 1 } });
    expect(world).toMatchObject({ entered: 1, jobs: 1 });
  });
});

describe("a request that never reaches its handler leaves its key free", () => {
  test("an authorize that never answers is INTERNAL after authorizeTimeout", async () => {
    let answer: Effect.Effect<void> = Effect.never;
    const { tool, world } = jobsTool({ authorize: () => answer, authorizeTimeout: 15 });
    const http = toWebHandler(fetchHandler(tool));
    const refused = await http(post("start"));
    expect(refused.status).toBe(500);
    expect(await read(refused)).toMatchObject({
      error: { code: "INTERNAL", message: "authorize gave no answer within 15 ms" },
    });
    expect(world.entered).toBe(0);
    answer = Effect.void;
    expect(await read(await http(post("start")))).toMatchObject({ data: { job: 1 } });
  });

  test("a body that stalls is 408", async () => {
    const { tool, world } = jobsTool();
    const http = toWebHandler(fetchHandler(tool, { bodyTimeout: 15 }));
    const headers = { "idempotency-key": '"k1"', "content-type": "application/json" };
    const body = new ReadableStream<Uint8Array>({
      start: (controller) => controller.enqueue(new TextEncoder().encode("{")),
    });
    const stalled = await http(post("start", { headers, body, duplex: "half" } as RequestInit));
    expect(stalled.status).toBe(408);
    expect(await read(stalled)).toMatchObject({ error: { reason: "BODY_TIMEOUT" } });
    expect(world.entered).toBe(0);
    expect(await read(await http(post("start")))).toMatchObject({ data: { job: 1 } });
  });
});

test("an event emitted after the run is dropped: the end line stays the last", async () => {
  const { tool, world } = jobsTool();
  const answer = await Effect.runPromise(
    tool.handle("http", { operation: "follow", arguments: {} }),
  );
  if (answer.kind !== "stream") throw new Error("follow answers a stream");
  await settled();
  await Effect.runPromise(world.late);
  const types: Array<unknown> = [];
  await Effect.runPromise(
    Stream.runForEach(answer.lines, (line) => Effect.sync(() => void types.push(line["type"]))),
  );
  expect(types).toEqual(["start", "event", "event", "end"]);
});

describe("a stream nobody reads to its end", () => {
  /** A read whose stream says one event, waits for `gate`, then ends as `end` says. */
  const watching = (end: () => Effect.Effect<unknown, never>) => {
    const gate = Promise.withResolvers<void>();
    const tool = defineTool({
      name: "watching",
      version: "1.0.0",
      level: "L1",
      surface: "v1",
      operations: [
        defineOperation(
          {
            operation: "watch",
            summary: "Watch",
            effect: "read",
            input: z.object({}),
            outputs: [stream("Watched", z.object({}), "Seen", z.object({}))],
            examples: [{}],
          },
          ({ call }) =>
            Effect.andThen(
              call.emit({}),
              Effect.promise(() => gate.promise),
            ).pipe(Effect.andThen(Effect.suspend(end)), Effect.as({})),
        ),
      ],
    });
    const seen: Array<Observation> = [];
    const observed = Promise.withResolvers<void>();
    const observe = (event: Observation) => {
      seen.push(event);
      observed.resolve();
    };
    const http = toWebHandler(fetchHandler(tool, { observe: told(observe) }));
    const ask = (method: string) => http(new Request("https://jobs.example/v1/watch", { method }));
    return { gate, seen, observed: observed.promise, ask };
  };
  const boom = new Error("boom");

  test("a HEAD is answered at the start, and observed with how the run ended", async () => {
    const { ask, gate, observed, seen } = watching(() => Effect.die(boom));
    const head = await ask("HEAD");
    expect([head.status, head.headers.get("content-type"), head.body]).toEqual([
      200,
      "text/event-stream",
      null,
    ]);
    await settled();
    expect(seen).toBeEmpty();
    gate.resolve();
    await observed;
    await settled();
    expect(seen).toHaveLength(1);
    expect(seen[0]).toMatchObject({
      operation: "watch",
      status: 200,
      code: "INTERNAL",
      error: boom,
    });
  });

  test("a client that stops reading but stays delays no observation, and still reads the rest", async () => {
    const { ask, gate, observed, seen } = watching(() => Effect.void);
    const reader = ((await ask("GET")).body as ReadableStream<Uint8Array>).getReader();
    await reader.read();
    await settled();
    expect(seen).toBeEmpty();
    gate.resolve();
    await observed;
    await settled();
    expect(seen).toHaveLength(1);
    const rest: Array<string> = [];
    for (;;) {
      const { done, value } = await reader.read();
      if (done) break;
      rest.push(new TextDecoder().decode(value));
    }
    expect(rest.join("")).toContain("event: end\n");
    expect(seen).toHaveLength(1);
  });
});

test("a defect of the answer itself reaches the hook after the reader of the stream left", async () => {
  const boom = new Error("boom");
  const gate = Promise.withResolvers<void>();
  const tool = defineTool({
    name: "watching",
    version: "1.0.0",
    level: "L1",
    surface: "v1",
    operations: [
      defineOperation(
        {
          operation: "watch",
          summary: "Watch",
          effect: "read",
          input: z.object({}),
          outputs: [stream("Watched", z.object({}), "Seen", z.object({}))],
          examples: [{}],
        },
        ({ call }) =>
          Effect.gen(function* () {
            yield* call.emit({});
            yield* Effect.promise(() => gate.promise);
            return answer(
              {},
              {
                get next(): never {
                  throw boom;
                },
              },
            );
          }),
      ),
    ],
  });
  const defects: Array<unknown> = [];
  const watched = await Effect.runPromise(
    tool.handle(
      "http",
      { operation: "watch", arguments: {} },
      { defect: told((error) => void defects.push(error)) },
    ),
  );
  if (watched.kind !== "stream") throw new Error("watch answers a stream");
  await Effect.runPromise(Stream.runDrain(Stream.take(watched.lines, 1)));
  gate.resolve();
  await settled();
  expect(defects).toEqual([boom]);
});

describe("a stream a caller resumes", () => {
  const log = ["a", "b", "c"];
  const tool = defineTool({
    name: "log",
    version: "1.0.0",
    level: "L1",
    surface: "v1",
    operations: [
      defineOperation(
        {
          operation: "tail",
          summary: "Follow the log",
          effect: "read",
          input: z.object({ cursor: reserved.cursor }),
          outputs: [
            stream("Tailed", z.object({ lines: z.int() }), "Line", z.object({ text: z.string() })),
          ],
          examples: [{}],
        },
        ({ call, input }) =>
          Effect.gen(function* () {
            const at = input.cursor === undefined ? 0 : log.indexOf(input.cursor) + 1;
            if (input.cursor !== undefined && at === 0)
              return yield* CoreErrors.CURSOR_INVALID.fail({ message: "no such position" });
            const rest = log.slice(at);
            for (const text of rest) yield* call.emit({ text }, { id: text });
            return { lines: rest.length };
          }),
      ),
    ],
  });
  const ids = async (path: string, headers: Record<string, string> = {}) => {
    const answer = await toWebHandler(fetchHandler(tool))(
      new Request(`https://log.example/v1/${path}`, { headers }),
    );
    return [...(await answer.text()).matchAll(/^id: (.*)$/gmu)].map(([, id]) => id);
  };

  test("the id of the last event, sent back as cursor, goes on after it", async () => {
    expect(await ids("tail")).toEqual(["a", "b", "c"]);
    expect(await ids("tail?cursor=b")).toEqual(["c"]);
  });

  test("the Last-Event-ID header selects nothing (ATIP-0050): cursor alone does", async () => {
    expect(await ids("tail", { "last-event-id": "b" })).toEqual(["a", "b", "c"]);
    expect(await ids("tail?cursor=a", { "last-event-id": "b" })).toEqual(["b", "c"]);
  });
});

describe("what a host put around the handler", () => {
  test("its AsyncLocalStorage value is what the operation's code reads, after a wait too", async () => {
    const { tool, world } = jobsTool({ authorize: () => Effect.void });
    const caller = new AsyncLocalStorage<number>();
    world.gate = settled();
    world.end = Effect.sync(() => ({ job: caller.getStore() ?? -1 }));
    const http = toWebHandler(fetchHandler(tool));
    const answers = [1, 2].map((id) =>
      caller.run(id, async () =>
        read(await http(post("start", { headers: { "idempotency-key": `"${id}"` } }))),
      ),
    );
    expect(await Promise.all(answers)).toMatchObject([{ data: { job: 1 } }, { data: { job: 2 } }]);
  });

  test("a header value no response can hold is a defect answered 500, not a request without an answer", async () => {
    const { tool } = jobsTool();
    const seen: Array<Observation> = [];
    const http = toWebHandler(
      fetchHandler(tool, {
        authenticate: plain(() => ({ missing: { message: "no credential", reason: "MISSING" } })),
        challenge: "Bearer\nrealm",
        observe: told((event) => void seen.push(event)),
      }),
    );
    const answer = await http(post("start"));
    expect(answer.status).toBe(500);
    expect(await read(answer)).toMatchObject({ error: { code: "INTERNAL" } });
    expect(seen).toMatchObject([{ status: 500, code: "INTERNAL", error: expect.any(TypeError) }]);
  });
});
