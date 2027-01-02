/**
 * The time a request body has (`fetchHandler({ bodyTimeout })`, ATIP-0038 2.1): a body that trickles past it is refused 408
 * with `Connection: close` and its reader is cancelled, before any code of the operation runs. These tests use real
 * timers on purpose: the deadline is a timer of the runtime, and a fake clock would not show that a stalled read ends.
 */
import { describe, expect, spyOn, test } from "bun:test";
import { Cause, Effect, Exit } from "effect";
import { ClientAbort } from "effect/http/HttpServerError";
import { z } from "zod";
import {
  defineOperation,
  defineTool,
  fetchHandler,
  toWebHandler,
  type Observation,
  report,
} from "../src/index.ts";
import { plain, told } from "./support.ts";

const build = () => {
  const calls: Array<string> = [];
  const tool = defineTool({
    name: "slow",
    version: "1.0.0",
    level: "L1",
    surface: "v1",
    operations: [
      defineOperation(
        {
          operation: "record",
          summary: "Record a text",
          effect: "write",
          idempotency: "once",
          input: z.object({ text: z.string().describe("The text") }),
          outputs: [report("Recorded", z.object({ text: z.string() }))],
          examples: [{ text: "a" }],
        },
        ({ input }) => Effect.sync(() => (calls.push(input.text), { text: input.text })),
      ),
    ],
  });
  return { tool, calls };
};

/** A body that sends `chunks` and then neither ends nor errors; `cancelled()` says whether the reader was cancelled. */
const stalled = (chunks: ReadonlyArray<string>) => {
  let cancelled = false;
  const body = new ReadableStream<Uint8Array>({
    start(controller) {
      for (const chunk of chunks) controller.enqueue(new TextEncoder().encode(chunk));
    },
    cancel() {
      cancelled = true;
    },
  });
  return { body, cancelled: () => cancelled };
};

/** A body that sends `text` after `ms` and ends. */
const late = (text: string, ms: number) =>
  new ReadableStream<Uint8Array>({
    start(controller) {
      setTimeout(() => {
        controller.enqueue(new TextEncoder().encode(text));
        controller.close();
      }, ms);
    },
  });

const post = (
  handler: (request: Request) => Promise<Response>,
  body: ReadableStream<Uint8Array>,
  headers: Record<string, string> = {},
) =>
  handler(
    new Request("https://slow.example/api/v1/record", {
      method: "POST",
      headers: { "content-type": "application/json", ...headers },
      body,
      duplex: "half",
    } as RequestInit),
  );

const settled = () => new Promise<void>((resolve) => setImmediate(resolve));

test("a caller that leaves while its body is read: the reader is cancelled and nothing runs", async () => {
  for (const chunks of [[], ['{"te']]) {
    const { tool, calls } = build();
    const handler = toWebHandler(fetchHandler(tool, { base: "/api" }));
    const { body, cancelled } = stalled(chunks);
    const client = new AbortController();
    const left = handler(
      new Request("https://slow.example/api/v1/record", {
        method: "POST",
        headers: { "content-type": "application/json" },
        body,
        duplex: "half",
        signal: client.signal,
      } as RequestInit),
    );
    await settled();
    client.abort();
    expect((await left).status).toBe(499);
    await settled();
    expect(cancelled()).toBe(true);
    expect(calls).toEqual([]);
  }
});

/** What `observe` is told of a request whose body breaks off after `chunks`, its caller gone or still there. */
const brokenOff = async (chunks: ReadonlyArray<string>, callerLeaves: boolean) => {
  const { tool, calls } = build();
  const events: Array<Observation> = [];
  const handle = fetchHandler(tool, {
    base: "/api",
    observe: told((event) => events.push(event)),
  });
  const client = new AbortController();
  const thrown = new DOMException("The connection was closed.", "AbortError");
  const waiting = [...chunks];
  const body = new ReadableStream<Uint8Array>(
    {
      pull(controller) {
        const chunk = waiting.shift();
        if (chunk !== undefined) return controller.enqueue(new TextEncoder().encode(chunk));
        // as Bun does: the signal first, and then the read, with an error of its own
        if (callerLeaves) client.abort();
        controller.error(thrown);
      },
    },
    { highWaterMark: 0 },
  );
  // a host that runs each request on a fiber its caller's leaving does not interrupt
  const exit = await Effect.runPromiseExit(
    handle(
      new Request("https://slow.example/api/v1/record", {
        method: "POST",
        headers: { "content-type": "application/json" },
        body,
        duplex: "half",
        signal: client.signal,
      } as RequestInit),
    ),
  );
  return { exit, calls, thrown, seen: events.map(({ status, error }) => ({ status, error })) };
};

test("a body its caller broke off by leaving is observed as 499 and no defect, also where the host interrupts nothing", async () => {
  for (const chunks of [[], ['{"te']]) {
    const { exit, calls, seen } = await brokenOff(chunks, true);
    // what Effect's servers answer 499 for; an interruption without it is theirs, a 503
    const reasons = Exit.isFailure(exit) ? exit.cause.reasons : [];
    expect(
      reasons.map(
        (reason) => Cause.isInterruptReason(reason) && reason.annotations.has(ClientAbort.key),
      ),
    ).toEqual([true]);
    expect(seen).toEqual([{ status: 499, error: undefined }]);
    expect(calls).toEqual([]);
  }
});

test("a body that breaks off while its caller is there stays a defect", async () => {
  for (const chunks of [[], ['{"te']]) {
    const { exit, calls, thrown, seen } = await brokenOff(chunks, false);
    expect(Exit.isSuccess(exit) && exit.value.status).toBe(500);
    expect(seen).toEqual([{ status: 500, error: thrown }]);
    expect(calls).toEqual([]);
  }
});

describe("a body that is not complete in time", () => {
  test("a body that stops after some bytes is 408 with Connection: close, INPUT_INVALID BODY_TIMEOUT, and its reader is cancelled", async () => {
    const { tool, calls } = build();
    const events: Array<Observation> = [];
    const handler = toWebHandler(
      fetchHandler(tool, {
        base: "/api",
        bodyTimeout: 50,
        requestMeta: plain(() => ({ "x-request-id": "r-1" })),
        observe: told((event) => events.push(event)),
      }),
    );
    const source = stalled(['{"text":"sec', "ret-bytes"]);
    // a declared length: the body is read to its end, which never comes
    const answer = await post(handler, source.body, { "content-length": "40" });
    const text = await answer.text();
    expect(answer.status).toBe(408);
    expect(answer.headers.get("connection")).toBe("close");
    expect(answer.headers.get("content-type")).toBe("application/problem+json");
    expect(JSON.parse(text)).toMatchObject({
      ok: false,
      error: { code: "INPUT_INVALID", reason: "BODY_TIMEOUT", field: "", refused: true },
      meta: { operation: "record", "x-request-id": "r-1" },
    });
    expect(text).not.toContain("secret");
    await settled();
    expect(source.cancelled()).toBe(true);
    expect(calls).toEqual([]);
    expect(events).toMatchObject([{ operation: "record", status: 408, code: "INPUT_INVALID" }]);
  }, 2000);

  test("a body with no length that never sends a byte is 408 as well", async () => {
    const { tool, calls } = build();
    const source = stalled([]);
    const answer = await post(
      toWebHandler(fetchHandler(tool, { base: "/api", bodyTimeout: 50 })),
      source.body,
    );
    expect(answer.status).toBe(408);
    expect(answer.headers.get("connection")).toBe("close");
    expect(await answer.json()).toMatchObject({
      error: { code: "INPUT_INVALID", reason: "BODY_TIMEOUT" },
    });
    await settled();
    expect(source.cancelled()).toBe(true);
    expect(calls).toEqual([]);
  }, 2000);

  test("the time is counted from the request, not from the last byte: a body that keeps trickling is refused", async () => {
    const { tool, calls } = build();
    let timer: ReturnType<typeof setInterval> | undefined;
    const body = new ReadableStream<Uint8Array>({
      start(controller) {
        controller.enqueue(new TextEncoder().encode('{"text":"'));
        timer = setInterval(() => controller.enqueue(new TextEncoder().encode("x")), 10);
      },
      cancel() {
        clearInterval(timer);
      },
    });
    const answer = await post(
      toWebHandler(fetchHandler(tool, { base: "/api", bodyTimeout: 80 })),
      body,
      {
        "content-length": "1000",
      },
    );
    expect(answer.status).toBe(408);
    expect(calls).toEqual([]);
  }, 2000);

  test("the framing checks that need no body come first: a stalled body is 415 with the wrong media type and 400 without one", async () => {
    const { tool, calls } = build();
    const handler = toWebHandler(fetchHandler(tool, { base: "/api", bodyTimeout: 50 }));
    const wrongType = stalled([]);
    const unsupported = await post(handler, wrongType.body, { "content-type": "text/plain" });
    expect(unsupported.status).toBe(415);
    expect(await unsupported.json()).toMatchObject({
      error: { code: "INPUT_INVALID", reason: "SYNTAX" },
    });

    const noType = stalled([]);
    const untyped = await handler(
      new Request("https://slow.example/api/v1/record", {
        method: "POST",
        body: noType.body,
        duplex: "half",
      } as RequestInit),
    );
    expect(untyped.status).toBe(400);
    expect(await untyped.json()).toMatchObject({
      error: { code: "INPUT_INVALID", reason: "SYNTAX" },
    });

    expect(calls).toEqual([]);
  }, 2000);

  test("a body that is complete in time passes and the handler runs", async () => {
    const { tool, calls } = build();
    const answer = await post(
      toWebHandler(fetchHandler(tool, { base: "/api", bodyTimeout: 1000 })),
      late('{"text":"fine"}', 20),
    );
    expect(answer.status).toBe(200);
    expect(await answer.json()).toMatchObject({ ok: true, data: { text: "fine" } });
    expect(calls).toEqual(["fine"]);
  }, 2000);
});

describe("bodyTimeout", () => {
  test("unset, the deadline is 30000 ms", async () => {
    const spy = spyOn(globalThis, "setTimeout");
    try {
      const { tool } = build();
      const answer = await post(
        toWebHandler(fetchHandler(tool, { base: "/api" })),
        late('{"text":"fine"}', 0),
      );
      expect(answer.status).toBe(200);
      const delays = spy.mock.calls.map(([, ms]) => ms as number).filter((ms) => ms > 20_000);
      expect(delays).not.toBeEmpty();
      // each wait for the body has what is left of the one deadline
      expect(Math.min(...delays)).toBeGreaterThan(29_000);
      expect(Math.max(...delays)).toBeLessThanOrEqual(30_000);
    } finally {
      spy.mockRestore();
    }
  });

  test("the timer is cleared when the body is done, and when the request is refused before its body is read", async () => {
    const started = spyOn(globalThis, "setTimeout");
    const cleared = spyOn(globalThis, "clearTimeout");
    try {
      const { tool } = build();
      const handler = toWebHandler(fetchHandler(tool, { base: "/api" }));
      const deadlines = () =>
        started.mock.results
          .filter((_, at) => (started.mock.calls[at]?.[1] as number) > 20_000)
          .map((result) => result.value);
      const passed = await post(handler, late('{"text":"fine"}', 0));
      expect(passed.status).toBe(200);
      const [done] = deadlines();
      expect(done).toBeDefined();
      expect(cleared.mock.calls.some(([timer]) => timer === done)).toBe(true);

      // refused at step 6 after a byte was waited for: the response ends the request, and with it the timer
      const refused = await post(handler, stalled(['{"text":"x"}']).body, {
        "content-type": "text/plain",
      });
      expect(refused.status).toBe(415);
      const second = deadlines()[1];
      expect(second).toBeDefined();
      expect(cleared.mock.calls.some(([timer]) => timer === second)).toBe(true);
    } finally {
      started.mockRestore();
      cleared.mockRestore();
    }
  });

  test("a request with no body starts no timer", async () => {
    const spy = spyOn(globalThis, "setTimeout");
    try {
      const { tool } = build();
      const answer = await toWebHandler(fetchHandler(tool, { base: "/api" }))(
        new Request("https://slow.example/api/v1/nowhere"),
      );
      expect(answer.status).toBe(404);
      expect(spy.mock.calls.filter(([, ms]) => (ms as number) > 20_000)).toEqual([]);
    } finally {
      spy.mockRestore();
    }
  });

  test("a value that is not a positive finite number is refused when the handler is created", () => {
    const { tool } = build();
    for (const bodyTimeout of [
      0,
      -1,
      Number.NaN,
      Number.POSITIVE_INFINITY,
      "5000" as unknown as number,
    ]) {
      expect(() => toWebHandler(fetchHandler(tool, { bodyTimeout }))).toThrow(
        "bodyTimeout is a positive number of milliseconds",
      );
    }
    expect(() => toWebHandler(fetchHandler(tool, { bodyTimeout: 1 }))).not.toThrow();
  });

  test("BODY_TIMEOUT is a reason of INPUT_INVALID in the registry the tool serves", () => {
    const { tool } = build();
    expect(tool.core.registry.get("INPUT_INVALID")?.reasons?.map((row) => row.reason)).toContain(
      "BODY_TIMEOUT",
    );
  });
});
