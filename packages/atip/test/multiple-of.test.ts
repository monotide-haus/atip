/** `multipleOf` is decimal arithmetic (ATIP-0020 2): 0.3 is a multiple of 0.1, which floating division denies. */
import { describe, expect, test } from "bun:test";
import { Effect, Schema } from "effect";
import { z } from "zod";
import { defineOperation, defineTool, type InputSchema, report } from "../src/index.ts";

const probe = (input: InputSchema) =>
  defineTool({
    name: "probe",
    version: "1.0.0",
    level: "L1",
    surface: "v1",
    operations: [
      defineOperation(
        {
          operation: "probe",
          summary: "Run the probe",
          effect: "read",
          input,
          outputs: [report("ProbeReport", { type: "object" })],
          examples: [{ step: 1 }],
        },
        () => Effect.succeed({}),
      ),
    ],
  });

const help = { description: "The step" };

const libraries: ReadonlyArray<readonly [string, InputSchema]> = [
  ["zod", z.object({ step: z.number().multipleOf(0.1).meta(help) })],
  [
    "Effect Schema",
    Schema.Struct({ step: Schema.Finite.check(Schema.isMultipleOf(0.1)).annotate(help) }),
  ],
];

describe.each(libraries)("a number argument with multipleOf 0.1 (%s)", (_library, input) => {
  const tool = probe(input);
  const send = async (step: number) => {
    const answer = await Effect.runPromise(
      tool.handle("cli", { operation: "probe", arguments: { step } }),
    );
    return (answer.kind === "envelope" ? answer.envelope : {}) as {
      readonly ok?: boolean;
      readonly error?: { readonly message?: string };
    };
  };

  test.each([0.3, 0.7, -0.3, 0, 12.1])("takes %d", async (step) => {
    expect((await send(step)).ok).toBe(true);
  });

  test.each([0.35, -0.05, 1e-9])("refuses %d", async (step) => {
    const answer = await send(step);
    expect(answer.ok).toBe(false);
    expect(answer.error?.message).toContain("must be a multiple of 0.1");
  });
});
