/**
 * Field selection of an operation with several report outputs (ATIP-0030 6): an answer is cut by the declaration of the
 * output it follows, never by another's.
 */
import { describe, expect, test } from "bun:test";
import { Effect } from "effect";
import { z } from "zod";
import {
  answer,
  defineOperation,
  defineTool,
  fetchHandler,
  toWebHandler,
  type JsonObject,
  memoryIdempotencyStore,
  report,
  type Tool,
} from "../src/index.ts";
import { reserved } from "../src/zod.ts";

const THING = { id: "t1", name: "Ada", note: "new" };
const SIZES = { count: 2, bytes: 9 };

const Thing = z.object({ id: z.string(), name: z.string(), note: z.string() });
const Sizes = z.object({ count: z.int(), bytes: z.int() });
const thingFields = { records: "", keep: ["id"], paths: ["name", "note"], default: ["name"] };

/** A tool whose `show` and `apply` answer one of their outputs; `runs` counts the handlers entered. */
const acme = () => {
  const runs = { count: 0 };
  const tool = defineTool({
    name: "acme",
    version: "1.0.0",
    level: "L1",
    surface: "v1",
    idempotency: memoryIdempotencyStore(),
    operations: [
      defineOperation(
        {
          operation: "show",
          summary: "Show the thing or its sizes",
          effect: "read",
          input: z.object({ view: z.enum(["thing", "sizes", "raw"]).describe("What to show") }),
          outputs: [
            report("Sizes", Sizes, {
              when: "view is sizes",
              fields: { records: "", paths: ["count", "bytes"], default: ["count"] },
            }),
            report("Thing", Thing, { when: "view is thing", fields: thingFields }),
            report("Raw", Thing, { when: "view is raw" }),
          ],
          examples: [{ view: "thing" }],
        },
        ({ input: { view } }) => {
          runs.count += 1;
          return Effect.succeed(
            view === "sizes"
              ? answer(SIZES, { output: "Sizes" })
              : answer(THING, { output: view === "raw" ? "Raw" : "Thing" }),
          );
        },
      ),
      defineOperation(
        {
          operation: "apply",
          summary: "Change the thing",
          effect: "write",
          idempotency: "replay-safe",
          input: z.object({
            dryRun: reserved.dryRun,
            idempotencyKey: reserved.idempotencyKey,
          }),
          outputs: [
            report("Change", Sizes, {
              when: "with dryRun",
              fields: { records: "", paths: ["count", "bytes"] },
            }),
            report("Done", Thing, { when: "without dryRun", fields: thingFields }),
          ],
          examples: [{}],
        },
        ({ input: { dryRun } }) => {
          runs.count += 1;
          return Effect.succeed(
            dryRun === true
              ? answer(SIZES, { output: "Change" })
              : answer(THING, { output: "Done" }),
          );
        },
      ),
    ],
  });
  return { tool, runs };
};

/** The envelope `handle` answers. */
const ask = async (tool: Tool, operation: string, args: JsonObject): Promise<JsonObject> => {
  const answered = await Effect.runPromise(tool.handle("http", { operation, arguments: args }));
  if (answered.kind !== "envelope") throw new Error("a stream");
  return answered.envelope;
};

/** One HTTP request with a JSON body. */
const send = async (
  tool: Tool,
  method: "QUERY" | "POST",
  path: string,
  body: JsonObject,
  headers: Record<string, string> = {},
) => {
  const response = await toWebHandler(fetchHandler(tool))(
    new Request(`https://acme.example${path}`, {
      method,
      headers: { "content-type": "application/json", ...headers },
      body: JSON.stringify(body),
    }),
  );
  return { status: response.status, body: (await response.json()) as JsonObject };
};

describe("handle reads fields against the answered output", () => {
  test.each<[string, JsonObject, JsonObject, ReadonlyArray<string>]>([
    ["the second output's default", { view: "thing" }, { id: "t1", name: "Ada" }, ["id", "name"]],
    ["the first output's default", { view: "sizes" }, { count: 2 }, ["count"]],
    [
      "the paths the request names",
      { view: "thing", fields: ["note"] },
      { id: "t1", note: "new" },
      ["id", "note"],
    ],
  ])("%s", async (_, args, data, fields) => {
    const envelope = await ask(acme().tool, "show", args);
    expect(envelope["data"]).toEqual(data);
    expect(envelope["meta"]).toMatchObject({ fields });
  });

  test.each<[string, JsonObject]>([
    ["without fields", { view: "raw" }],
    ["with another output's fields", { view: "raw", fields: ["name"] }],
  ])("an output that declares no fields is not cut, %s", async (_, args) => {
    const envelope = await ask(acme().tool, "show", args);
    expect(envelope["data"]).toEqual(THING);
    expect(envelope["meta"]).not.toHaveProperty("fields");
  });

  test("a path no output selects is refused before the handler runs", async () => {
    const { tool, runs } = acme();
    expect(await ask(tool, "show", { view: "thing", fields: ["name", "owner"] })).toMatchObject({
      error: {
        code: "INPUT_INVALID",
        field: "/fields/1",
        expected: ["count", "bytes", "name", "note"],
      },
    });
    expect(runs.count).toBe(0);
  });

  test("a read refuses a path that only another output selects", async () => {
    expect(await ask(acme().tool, "show", { view: "sizes", fields: ["name"] })).toMatchObject({
      ok: false,
      error: { code: "INPUT_INVALID", field: "/fields/0", expected: ["count", "bytes"] },
    });
  });

  test("a dry run refuses a path that only another output selects", async () => {
    expect(await ask(acme().tool, "apply", { dryRun: true, fields: ["name"] })).toMatchObject({
      ok: false,
      error: { code: "INPUT_INVALID", field: "/fields/0", expected: ["count", "bytes"] },
    });
  });

  test("after a write, a path that only another output selects leaves the answer whole", async () => {
    const envelope = await ask(acme().tool, "apply", { fields: ["name", "count"] });
    expect(envelope).toMatchObject({ ok: true });
    expect(envelope["data"]).toEqual(THING);
    expect(envelope["meta"]).not.toHaveProperty("fields");
  });
});

describe("HTTP reads fields against the answered output", () => {
  test("a read is cut by its own output, and refuses another output's path", async () => {
    const { tool } = acme();
    const cut = await send(tool, "QUERY", "/v1/show?fields=note", { view: "thing" });
    expect(cut.status).toBe(200);
    expect(cut.body["data"]).toEqual({ id: "t1", note: "new" });
    expect(cut.body["meta"]).toMatchObject({ fields: ["id", "note"] });
    expect(await send(tool, "QUERY", "/v1/show?fields=note", { view: "sizes" })).toMatchObject({
      status: 422,
      body: { error: { code: "INPUT_INVALID", field: "/fields/0" } },
    });
  });

  test("a repeat of a key answers the first cut answer and runs nothing", async () => {
    const { tool, runs } = acme();
    const apply = () =>
      send(tool, "POST", "/v1/apply?fields=note", {}, { "idempotency-key": '"k1"' });
    const first = await apply();
    const repeat = await apply();
    expect(first.body["data"]).toEqual({ id: "t1", note: "new" });
    expect(repeat).toEqual(first);
    expect(runs.count).toBe(1);
  });
});
