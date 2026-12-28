/**
 * Resuming a stream (ATIP-0045 1.4): a stream operation that declares `cursor` sends each event's position as its `id`,
 * goes on after the position a caller sends back, on every binding, and refuses one it does not know before the stream
 * begins; `limit` bounds the events of one stream, which its `end` envelope counts in `meta.page`.
 */
import { describe, expect, test } from "bun:test";
import { Effect } from "effect";
import { z } from "zod";
import {
  answer,
  CoreErrors,
  defineOperation,
  defineTool,
  fetchHandler,
  toWebHandler,
  type JsonObject,
  mcpHandler,
  runCli,
  stream,
} from "../src/index.ts";
import { reserved } from "../src/zod.ts";
import { told } from "./support.ts";

const LOG = [1, 2, 3, 4, 5].map((n) => ({ id: `e${n}`, text: `line ${n}` }));

const tool = defineTool({
  name: "log",
  version: "1.0.0",
  level: "L1",
  surface: "v1",
  operations: [
    defineOperation(
      {
        operation: "follow",
        summary: "Follow the log",
        effect: "read",
        input: z.object({ cursor: reserved.cursor, limit: reserved.limit }),
        outputs: [
          stream("Followed", z.object({ lines: z.int() }), "Entry", z.object({ text: z.string() })),
        ],
        examples: [{}],
      },
      ({ call, input }) =>
        Effect.gen(function* () {
          const at = LOG.findIndex((entry) => entry.id === input.cursor);
          if (input.cursor !== undefined && at < 0)
            return yield* CoreErrors.CURSOR_INVALID.fail({
              message: "the log has no such position",
              field: "/cursor",
            });
          const sent = LOG.slice(at + 1, at + 1 + (input.limit ?? LOG.length));
          for (const { id, text } of sent) yield* call.emit({ text }, { id });
          const last = sent.at(-1);
          return answer(
            { lines: sent.length },
            {
              page: {
                returned: sent.length,
                ...(last !== undefined && last !== LOG.at(-1) ? { nextCursor: last.id } : {}),
              },
            },
          );
        }),
    ),
  ],
});

/** The exit status and the lines of `log follow` with `--json`. */
const cli = async (...argv: ReadonlyArray<string>) => {
  let out = "";
  const exit = await Effect.runPromise(
    runCli(tool, ["follow", ...argv, "--json"], {
      env: {},
      stdinIsTty: true,
      readStdin: Effect.sync(() => new Uint8Array()),
      readFile: () => Effect.succeed(new Uint8Array()),
      stdout: told((chunk) => void (out += String(chunk))),
      stderr: () => Effect.void,
    }),
  );
  return {
    exit,
    lines: out
      .trim()
      .split("\n")
      .map((line) => JSON.parse(line) as JsonObject),
  };
};

const get = (query: string) =>
  toWebHandler(fetchHandler(tool))(new Request(`https://log.example/v1/follow${query}`));

/** The Server-Sent Events of a stream's reply: each one's `id` field and the line of its `data` field. */
const events = async (response: Response) =>
  (await response.text())
    .trim()
    .split("\n\n")
    .map((frame) => {
      const fields = new Map(
        frame.split("\n").map((field) => {
          const colon = field.indexOf(": ");
          return [field.slice(0, colon), field.slice(colon + 2)];
        }),
      );
      return { id: fields.get("id"), line: JSON.parse(fields.get("data") as string) as JsonObject };
    });

/** One `tools/call` of `follow` with a progress token: the data each notification carried, and the result. */
const mcp = async (args: JsonObject) => {
  const data: Array<unknown> = [];
  const reply = await Effect.runPromise(
    mcpHandler(tool).handle(
      {
        jsonrpc: "2.0",
        id: 1,
        method: "tools/call",
        params: {
          name: "read",
          arguments: { operation: "follow", arguments: args },
          _meta: {
            "io.modelcontextprotocol/protocolVersion": "2026-07-28",
            "io.modelcontextprotocol/clientCapabilities": {},
            progressToken: "p",
          },
        },
      },
      told((notification: JsonObject) => {
        const params = notification["params"] as JsonObject;
        data.push(JSON.parse(params["message"] as string));
      }),
    ),
  );
  const result = (reply as JsonObject)["result"] as JsonObject;
  return {
    data,
    isError: result["isError"],
    envelope: result["structuredContent"] as JsonObject,
  };
};

const meta = (envelope: unknown) => (envelope as JsonObject)["meta"] as JsonObject;

describe("resuming after the second event", () => {
  test("on the CLI, the third event comes first", async () => {
    const whole = await cli();
    const second = whole.lines.filter((line) => line["type"] === "event")[1] as JsonObject;
    const resumed = await cli("--cursor", second["id"] as string, "--limit", "2");
    expect(resumed.exit).toBe(0);
    expect(resumed.lines.map((line) => line["type"])).toEqual(["start", "event", "event", "end"]);
    expect(resumed.lines[1]).toEqual({ type: "event", id: "e3", data: { text: "line 3" } });
    expect(meta(resumed.lines.at(-1)?.["result"])["page"]).toEqual({
      returned: 2,
      nextCursor: "e4",
    });
  });

  test("on HTTP, the third event comes first", async () => {
    const whole = await events(await get(""));
    const second = whole.filter(({ line }) => line["type"] === "event")[1];
    const resumed = await events(await get(`?cursor=${second?.id}&limit=2`));
    expect(resumed.map(({ line }) => line["type"])).toEqual(["start", "event", "event", "end"]);
    expect(resumed[1]).toMatchObject({ id: "e3", line: { data: { text: "line 3" } } });
    expect(meta(resumed.at(-1)?.line["result"])["page"]).toEqual({
      returned: 2,
      nextCursor: "e4",
    });
  });

  // a progress notification carries an event's data and no id (ATIP-0054 1.2), so the position is the page's
  test("on MCP, the third event comes first", async () => {
    const cut = await mcp({ limit: 2 });
    expect(cut.data).toEqual([{ text: "line 1" }, { text: "line 2" }]);
    const page = meta(cut.envelope)["page"] as JsonObject;
    expect(page).toEqual({ returned: 2, nextCursor: "e2" });
    const resumed = await mcp({ cursor: page["nextCursor"] as string });
    expect(resumed.data).toEqual([{ text: "line 3" }, { text: "line 4" }, { text: "line 5" }]);
    expect(meta(resumed.envelope)["page"]).toEqual({ returned: 3 });
  });
});

describe("an unknown cursor is refused before the stream", () => {
  const refused = { ok: false, error: { code: "CURSOR_INVALID", refused: true } };

  test("on the CLI: one envelope and exit 2", async () => {
    const { exit, lines } = await cli("--cursor", "e9");
    expect(exit).toBe(2);
    expect(lines).toHaveLength(1);
    expect(lines[0]).toMatchObject(refused);
  });

  test("on HTTP: a problem, not an event stream", async () => {
    const response = await get("?cursor=e9");
    expect(response.headers.get("content-type")).toBe("application/problem+json");
    expect(await response.json()).toMatchObject(refused);
  });

  test("on MCP: no progress and an error result", async () => {
    const { data, isError, envelope } = await mcp({ cursor: "e9" });
    expect(data).toEqual([]);
    expect(isError).toBe(true);
    expect(envelope).toMatchObject(refused);
  });
});
