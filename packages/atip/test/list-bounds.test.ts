/**
 * How many entries a list in a `json` argument takes (ATIP-0020 2, `minItems` and `maxItems` of the minor `2.1`): what
 * each library's schema publishes, how the core judges a value before the handler, and what MCP shows.
 */
import { describe, expect, test } from "bun:test";
import { Effect, Schema } from "effect";
import { z } from "zod";
import { jsonArgument as effectJson } from "../src/effect.ts";
import {
  defineOperation,
  defineTool,
  type InputSchema,
  type JsonObject,
  report,
} from "../src/index.ts";
import { jsonArgument as zodJson } from "../src/zod.ts";

const tagger = (input: InputSchema, example: JsonObject) => {
  const ran: Array<unknown> = [];
  const tool = defineTool({
    name: "tagger",
    version: "1.0.0",
    level: "L1",
    surface: "v1",
    operations: [
      defineOperation(
        {
          operation: "tag",
          summary: "Tag the notes",
          effect: "read",
          input,
          outputs: [report("Tagged", { type: "object" })],
          examples: [example],
        },
        ({ input }) => {
          ran.push(input);
          return Effect.succeed({});
        },
      ),
    ],
  });
  const call = async (operation: string, args: JsonObject) => {
    const answer = await Effect.runPromise(tool.handle("mcp", { operation, arguments: args }));
    if (answer.kind !== "envelope") throw new Error("a stream");
    return answer.envelope as unknown as {
      readonly ok: boolean;
      readonly data: { readonly schemas: { readonly Input: JsonObject } };
      readonly error?: { readonly reason?: string; readonly field?: string };
    };
  };
  return { tool, ran, call };
};

const help = { description: "The tags" };

/** At least one tag, at most two; and a list inside the object with a bound of its own. */
const LIBRARIES: ReadonlyArray<readonly [string, InputSchema]> = [
  [
    "Effect Schema",
    Schema.Struct({
      tags: effectJson(
        Schema.Array(Schema.String).check(Schema.isMinLength(1), Schema.isMaxLength(2)),
      ).annotate(help),
      filter: Schema.optionalKey(
        effectJson(
          Schema.Struct({ any: Schema.Array(Schema.String).check(Schema.isMaxLength(1)) }),
        ),
      ).annotate(help),
    }),
  ],
  [
    "zod",
    z.object({
      tags: zodJson(z.array(z.string()).min(1).max(2)).meta(help),
      filter: zodJson(z.strictObject({ any: z.array(z.string()).max(1) }))
        .optional()
        .meta(help),
    }),
  ],
];

describe.each(LIBRARIES)("the bounds of a list (%s)", (_library, input) => {
  test("are in the schema MCP shows, and the tool declares 2.1", async () => {
    const { tool, call } = tagger(input, { tags: ["a"] });
    expect(tool.catalog("mcp").contractVersion).toBe("2.1");
    const shown = await call("schema", { operation: "tag", schemas: true });
    expect(shown.data.schemas.Input["properties"]).toMatchObject({
      tags: { type: "array", minItems: 1, maxItems: 2 },
      filter: { properties: { any: { maxItems: 1 } } },
    });
  });

  test("an empty list and one more than the maximum are refused before the handler", async () => {
    const { call, ran } = tagger(input, { tags: ["a"] });
    for (const [args, field] of [
      [{ tags: [] }, "/tags"],
      [{ tags: ["a", "b", "c"] }, "/tags"],
      [{ tags: ["a"], filter: { any: ["a", "b"] } }, "/filter/any"],
    ] as const) {
      const refused = await call("tag", args);
      expect([refused.error?.reason, refused.error?.field]).toEqual(["INVALID_VALUE", field]);
    }
    expect(ran).toHaveLength(0);
    expect((await call("tag", { tags: ["a", "b"] })).ok).toBeTrue();
  });
});

test("a non-empty array of Effect Schema is a list of at least one", () => {
  const { tool } = tagger(
    Schema.Struct({ tags: effectJson(Schema.NonEmptyArray(Schema.String)).annotate(help) }),
    { tags: ["a"] },
  );
  const [tags] = tool.catalog("cli").operations.get("tag")?.arguments ?? [];
  expect(tags?.domain).toEqual({ type: "array", items: { type: "string" }, minItems: 1 });
});

test("a list without bounds leaves the tool at 2.0", () => {
  const { tool } = tagger(z.object({ tags: zodJson(z.array(z.string())).meta(help) }), {
    tags: [],
  });
  expect(tool.catalog("cli").contractVersion).toBe("2.0");
});
