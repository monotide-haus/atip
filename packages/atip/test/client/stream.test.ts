/**
 * Streams (brief F8): the Server-Sent Events of ATIP-0050 however the bytes are cut into chunks, the outcome of the
 * `end` item, a stream that stops short, a caller who leaves, and a runtime that can only read the whole text.
 */
import { describe, expect, test } from "bun:test";
import { connect, type ClientOptions } from "../../src/client/index.ts";
import {
  bytes,
  end,
  event,
  frame,
  META,
  NAMES,
  type Reply,
  refusal,
  reply,
  ROWS,
  START,
  streamed,
  success,
  type TestClient,
} from "./hand.ts";

const clientOf = (answer: Reply, options: Partial<ClientOptions> = {}) =>
  connect<TestClient>(
    { baseUrl: "https://acme.example", fetch: () => Promise.resolve(answer), ...options },
    ROWS,
    NAMES,
  );

/** The events of a build over `answer` and how it ended. */
const build = async (answer: Reply): Promise<{ events: Array<unknown>; end: unknown }> => {
  const started = await clientOf(answer).build();
  expect(started.ok).toBe(true);
  const events: Array<unknown> = [];
  for await (const item of started.events) events.push(item);
  return { events, end: await started.end() };
};

const wire = [
  ": a comment\n\n",
  START,
  // one item over three data lines, the second without the space after the colon
  'event: event\nid: a-1\ndata: {"type":"event","id":"a-1",\ndata:"data":\ndata: "café 한글 🙂"}\n\n',
  "retry\n\n",
  frame(event({ step: 2 })),
  frame(end(success({ artifacts: 2 }))),
].join("");

const expected = {
  events: [{ id: "a-1", data: "café 한글 🙂" }, { data: { step: 2 } }],
  end: success({ artifacts: 2 }),
};

describe("frames", () => {
  for (const [name, newline] of [
    ["LF", "\n"],
    ["CRLF", "\r\n"],
    ["CR", "\r"],
  ] as const) {
    const all = bytes(wire.replaceAll("\n", newline));

    test(`${name}: whole, and cut at every byte into two chunks`, async () => {
      expect(await build(streamed([all]).answer)).toEqual(expected);
      // every split point: inside a frame, between CR and LF, inside a character
      for (let at = 1; at < all.length; at++) {
        const { answer } = streamed([all.subarray(0, at), all.subarray(at)]);
        expect(await build(answer)).toEqual(expected);
      }
    });

    test(`${name}: one byte at a time`, async () => {
      const single = [...all].map((byte) => new Uint8Array([byte]));
      expect(await build(streamed(single).answer)).toEqual(expected);
    });

    test(`${name}: read as whole text where there is no readable body`, async () => {
      expect(await build(reply(wire.replaceAll("\n", newline)))).toEqual(expected);
    });
  }

  test("without TextDecoder the whole text is read, a body or not", async () => {
    const real = globalThis.TextDecoder;
    Reflect.set(globalThis, "TextDecoder", undefined);
    try {
      const { answer } = streamed([bytes(wire)]);
      expect(await build(answer)).toEqual(expected);
    } finally {
      Reflect.set(globalThis, "TextDecoder", real);
    }
  });

  test("a reply of Lynx is read whole where it does not stream, and as it arrives where it does", async () => {
    // as lynx-core's BodyMixin has it: the getter marks the body read, and a read body's text() is undefined
    let read = false;
    const whole = {
      status: 200,
      lynxExtension: {},
      get body() {
        read = true;
        return null;
      },
      text: () => Promise.resolve(read ? (undefined as unknown as string) : wire),
    };
    expect(await build(whole)).toEqual(expected);

    const { answer } = streamed([bytes(wire)]);
    const arriving = {
      status: 200,
      body: answer.body ?? null,
      lynxExtension: { streamingId: "1" },
      text: () => Promise.reject(new Error("the body is a stream")),
    };
    expect(await build(arriving)).toEqual(expected);
  });
});

describe("outcome", () => {
  test("events arrive before the stream ends", async () => {
    let controller!: ReadableStreamDefaultController<Uint8Array>;
    const body = new ReadableStream<Uint8Array>({
      start(given) {
        controller = given;
      },
    });
    const started = await clientOf({ status: 200, text: () => Promise.resolve(""), body }).build();
    const events = started.events[Symbol.asyncIterator]();
    controller.enqueue(bytes(START + frame(event(1))));
    expect((await events.next()).value).toEqual({ data: 1 });
    controller.enqueue(bytes(frame(end(success(2)))));
    controller.close();
    expect<unknown>(await started.end()).toEqual(success(2));
  });

  test("end() alone reads what is left", async () => {
    const started = await clientOf(
      streamed([bytes(START + frame(event(1)) + frame(end(success(3))))]).answer,
    ).build();
    expect<unknown>(await started.end()).toEqual(success(3));
    expect<unknown>(await started.end()).toEqual(success(3));
  });

  test("leaving the loop cancels the request, and end() answers aborted", async () => {
    const seen: Array<string> = [];
    const { answer, state } = streamed([bytes(START + frame(event(1)) + frame(event(2)))], true);
    const started = await clientOf(answer, {
      onFailure: (_, error) => void seen.push(error.code),
    }).build();
    for await (const item of started.events) {
      expect(item).toEqual({ data: 1 });
      break;
    }
    expect(state.cancelled).toBe(true);
    expect(seen).toEqual(["aborted"]);
    expect((await started.end()).error).toMatchObject({
      code: "aborted",
      refused: false,
      retryable: false,
    });
    expect(seen).toEqual(["aborted"]);
  });

  test.each<[string, string]>([
    ["no end item", START + frame(event(1))],
    ["an end item without its blank line", `${START}data: ${JSON.stringify(end(success(1)))}\n`],
    ["no frame at all", ""],
  ])("%s is cut, and reported once by the loop that finds it", async (_, text) => {
    const seen: Array<string> = [];
    const started = await clientOf(streamed([bytes(text)]).answer, {
      onFailure: (operation, error) => void seen.push(`${operation} ${error.code}`),
    }).build();
    for await (const _item of started.events) continue;
    expect(seen).toEqual(["build cut"]);
    // build is neither a read nor replay-safe, and had no key
    expect((await started.end()).error).toMatchObject({
      code: "cut",
      refused: false,
      retryable: false,
    });
    expect(seen).toEqual(["build cut"]);
  });

  test("a keyed stream that is cut may be repeated", async () => {
    const started = await clientOf(streamed([bytes(START)]).answer).build({ idempotencyKey: "k" });
    expect((await started.end()).error).toMatchObject({ code: "cut", retryable: true });
  });

  test.each<[boolean, string]>([
    [false, "cut"],
    [true, "aborted"],
  ])("a read that fails mid-stream (signal aborted: %p) is %s", async (abort, code) => {
    const controller = new AbortController();
    const body = new ReadableStream<Uint8Array>({
      pull(source) {
        if (abort) controller.abort();
        source.error(new TypeError("reset"));
      },
    });
    const started = await clientOf({ status: 200, text: () => Promise.resolve(""), body }).build(
      {},
      { signal: controller.signal },
    );
    expect((await started.end()).error.code).toBe(code);
  });

  test("a failure under status 200 is a failure, reported once by end()", async () => {
    const seen: Array<string> = [];
    const failed = refusal("BUILD_FAILED", { refused: false });
    const started = await clientOf(
      streamed([bytes(START + frame(end({ ...failed, data: { artifacts: 0 } })))]).answer,
      { onFailure: (_, error) => void seen.push(error.code) },
    ).build();
    const outcome = await started.end();
    expect<unknown>(outcome).toEqual({ ...failed, data: { artifacts: 0 } });
    await started.end();
    expect(seen).toEqual(["BUILD_FAILED"]);
  });

  test.each<[string, string]>([
    [
      "an end of another contract major",
      frame(end({ ok: true, data: 1, meta: { ...META, contract: "atip/3" } })),
    ],
    ["data that is no JSON", "data: <html>\n\n"],
  ])("%s is foreign", async (_, text) => {
    const { end: outcome } = await build(streamed([bytes(START + text)]).answer);
    expect(outcome).toMatchObject({ ok: false, error: { code: "foreign", status: 200 } });
  });

  test("a refusal before the stream starts is an ordinary failure", async () => {
    const seen: Array<string> = [];
    const sent = refusal("INPUT_INVALID", { field: "/bogus" });
    const answer = await clientOf(reply(sent, 422), {
      onFailure: (_, error) => void seen.push(error.code),
    }).build({ bogus: 1 });
    expect<unknown>(answer).toEqual(sent);
    expect(seen).toEqual(["INPUT_INVALID"]);
  });
});

test("a stream that starts with an unknown major yields no event and is foreign", async () => {
  const wire = [
    frame({ type: "start", schemaVersion: "2.0" } as const),
    frame(event({ step: 1 })),
    frame(end(success({ artifacts: 1 }))),
  ].join("");
  const answer = await build(streamed([bytes(wire)]).answer);
  expect(answer.events).toEqual([]);
  expect(answer.end).toMatchObject({ ok: false, error: { code: "foreign" } });
});
