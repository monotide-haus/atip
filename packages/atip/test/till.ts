/** A tool whose `charge` takes no request without an idempotency key (ATIP-0043 1 step 10). */
import { Effect } from "effect";
import { z } from "zod";
import {
  defineError,
  defineOperation,
  defineTool,
  memoryIdempotencyStore,
  report,
  type Tool,
} from "../src/index.ts";

const KeyRequired = defineError({
  code: "IDEMPOTENCY_KEY_REQUIRED",
  meaning: "A charge is made only under a key",
  fix: "Make a new key and send it with the charge",
});

/**
 * `listed`: whether `charge` lists `IDEMPOTENCY_KEY_REQUIRED` in its `errors`; the tool registers the code either way.
 * `fills`: whether the MCP server gives the key. `world.charged` counts the runs.
 */
export const till = ({ listed = true, fills = false } = {}): {
  readonly tool: Tool;
  readonly world: { charged: number };
} => {
  const world = { charged: 0 };
  const tool = defineTool({
    name: "till",
    version: "1.0.0",
    level: "L1",
    surface: "v1",
    mcpFillsKeys: fills,
    idempotency: memoryIdempotencyStore(),
    errors: [KeyRequired],
    operations: [
      defineOperation(
        {
          operation: "charge",
          summary: "Charge a card",
          effect: "write",
          idempotency: "replay-safe",
          input: z.object({
            amount: z.int().describe("Cents"),
            idempotencyKey: z
              .string()
              .regex(/^[!-~]{1,255}$/u)
              .describe("The key of the charge"),
            note: z.string().optional().describe("A line on the receipt"),
          }),
          errors: listed ? [KeyRequired] : [],
          outputs: [report("Charged", z.object({ run: z.int() }))],
          batch: {
            name: "ChargedBatch",
            schema: z.object({ items: z.array(z.unknown()) }),
            maxItems: 5,
          },
          examples: [{ amount: 1, idempotencyKey: "k" }],
        },
        () => Effect.sync(() => ({ run: ++world.charged })),
      ),
    ],
  });
  return { tool, world };
};
