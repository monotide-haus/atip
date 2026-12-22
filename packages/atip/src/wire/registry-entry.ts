/** registry-entry.schema.json: one row of a tool's error registry. */
import { Schema } from "effect";
import { extensible, text } from "./checks.ts";
import * as error from "./error.ts";

const reason = Schema.toType(
  extensible({
    reason: error.defs.reason,
    meaning: text(),
    fix: text().annotateKey({
      description: "What the caller does next in this situation, in one or two sentences.",
    }),
  }),
);

export const root = Schema.toType(
  extensible({
    code: error.defs.code,
    refused: Schema.Boolean.annotateKey({
      description:
        "true: refused before doing anything. false: the operation ran and the answer is negative or incomplete.",
    }),
    retryable: Schema.Boolean.annotateKey({
      description: "true only when repeating the same request unchanged can succeed.",
    }),
    verdict: Schema.optionalKey(Schema.Boolean).annotateKey({
      description:
        "Only on a `FAILED` code: true when the operation ran to completion and the code reports a negative domain verdict (a check that found problems, a monitor wait whose work ended failed), not an execution failure. Default false, omitted. `UNVERIFIABLE` is a verdict by definition.",
    }),
    meaning: text(),
    fix: text().annotateKey({
      description: "What the caller does next, in one or two sentences.",
    }),
    reasons: Schema.optionalKey(Schema.Array(reason).check(Schema.isMinLength(1))).annotateKey({
      description:
        "The situations under this code that need different next actions. Each reason is unique within the code and shares the code's `refused` and `retryable`.",
    }),
  }).annotate({
    title: "atip/2 error registry entry",
    description:
      "One row of a tool's error registry (core: errors). `refused` is fixed here, never at the call site: true means the operation did not start and nothing changed, false means it ran and the answer is negative or incomplete. It follows from the code's condition, which scripts/check.ts checks. Closed for tools of the current minor; callers read it open.",
  }),
);

export const defs = { reason };
