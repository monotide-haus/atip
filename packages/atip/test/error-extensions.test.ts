/** Tool extension members of an error object (ATIP-0004 3.1): what `extensions` of a failure puts in the answer. */
import { Effect } from "effect";
import { describe, expect, test } from "bun:test";
import { defineError, defineOperation, defineTool, report } from "../src/index.ts";
import { Wire, wireProblems } from "../src/wire/index.ts";
import { z } from "zod";

const Blocked = defineError({
  code: "THING_CONFLICT",
  meaning: "Another thing blocks this one",
  fix: "Remove the blocking thing",
});

const answerOf = async (fail: () => ReturnType<typeof Blocked.fail>) => {
  const tool = defineTool({
    name: "acme",
    version: "1.0.0",
    level: "L1",
    surface: "v1",
    operations: [
      defineOperation(
        {
          operation: "apply",
          summary: "Apply a thing",
          effect: "write",
          idempotency: "replay-safe",
          input: z.object({}),
          outputs: [report("Applied", z.object({ applied: z.boolean() }))],
          errors: [Blocked],
          examples: [{}],
        },
        fail,
      ),
    ],
  });
  const answer = await Effect.runPromise(
    tool.handle("http", { operation: "apply", arguments: {} }),
  );
  if (answer.kind !== "envelope") throw new Error(`an envelope, not ${answer.kind}`);
  return answer.envelope;
};

describe("extension members of an error", () => {
  test("they stand in the error object and in an item of details, and the envelope is valid", async () => {
    const envelope = await answerOf(() =>
      Blocked.fail({
        message: "take_1 blocks it",
        extensions: { "x-acme-blocked-by": ["take_1"] },
        details: [
          { code: "THING_CONFLICT", message: "take_1 blocks it", extensions: { "x-acme-row": 1 } },
          { code: "THING_CONFLICT", message: "take_2 blocks it" },
        ],
      }),
    );
    expect(envelope["error"]).toEqual({
      code: "THING_CONFLICT",
      message: "take_1 blocks it",
      retryable: false,
      refused: true,
      details: [
        { code: "THING_CONFLICT", message: "take_1 blocks it", "x-acme-row": 1 },
        { code: "THING_CONFLICT", message: "take_2 blocks it" },
      ],
      "x-acme-blocked-by": ["take_1"],
    });
    expect(wireProblems(Wire.failure, envelope)).toEqual([]);
  });

  test("a name outside the pattern is a defect of the handler: INTERNAL, and nothing of it is answered", async () => {
    const envelope = await answerOf(() =>
      Blocked.fail({ message: "no", extensions: { "x-Acme": "secret" } }),
    );
    expect(envelope["error"]).toMatchObject({ code: "INTERNAL", refused: false });
    expect(JSON.stringify(envelope)).not.toContain("secret");
  });
});
