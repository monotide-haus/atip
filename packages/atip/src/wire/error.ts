/** error.schema.json: the `error` member of a failure envelope. */
import { Schema } from "effect";
import { count, extensible, json, matching, number, text } from "./checks.ts";
import * as step from "./step.ts";

const CODE = /^[A-Z][A-Z0-9]*(_[A-Z0-9]+)*$/u;

const code = Schema.toType(
  matching(CODE).annotate({
    description: "UPPER_SNAKE_CASE, registered in the tool's error registry.",
  }),
);

const reason = Schema.toType(
  matching(CODE).annotate({
    description:
      "Which of the situations registered under the error's code this is; registered in that code's registry entry.",
  }),
);

const field = Schema.toType(
  matching(/^(\/([^~/]|~[01])*)*$/u).annotate({
    description:
      'An RFC 6901 JSON Pointer into the input document: `/round`, `/tags/0`, `""` for the document as a whole; in a CLI batch `/<index>` for an element and `/<index>/…` for a member of one. It names the member at fault, or the argument that is missing.',
  }),
);

const received = Schema.toType(
  Schema.Union([
    Schema.String,
    number,
    Schema.Boolean,
    Schema.Array(json),
    Schema.Record(Schema.String, json),
  ]).annotate({ description: "What was given, redacted when it may hold a secret. Never null." }),
);

const hintText = Schema.toType(extensible({ text: text() }));

const hintStep = Schema.toType(
  extensible({
    text: Schema.optionalKey(text()),
    operation: step.defs.operationId,
    arguments: Schema.optionalKey(step.defs.arguments),
    missing: Schema.optionalKey(
      Schema.Array(step.defs.argumentName).check(Schema.isMinLength(1), Schema.isUnique()),
    ),
  }),
);

const hint = Schema.toType(
  Schema.Union([hintText, hintStep], { mode: "oneOf" }).annotate({
    description:
      "What to do next. Either one sentence (`text`), or a step: `operation` and its `arguments`, with `text` optionally saying why. `missing` names the arguments the tool could not fill; a caller supplies them before it runs the step, and a step with `missing` never appears in `meta.next`.",
  }),
);

const strings = Schema.Array(Schema.String).check(Schema.isMinLength(1));

const detail = Schema.toType(
  extensible({
    code,
    reason: Schema.optionalKey(reason),
    message: text(),
    hint: Schema.optionalKey(hint),
    field: Schema.optionalKey(field),
    expected: Schema.optionalKey(strings),
    received: Schema.optionalKey(received),
    suggestions: Schema.optionalKey(strings),
  }),
);

export const root = Schema.toType(
  extensible({
    code,
    reason: Schema.optionalKey(reason),
    message: text(),
    retryable: Schema.Boolean,
    retryAfter: Schema.optionalKey(count()).annotateKey({
      description:
        "Seconds after which the caller may repeat the request; only when `retryable` is true. On HTTP it is also the `Retry-After` header.",
    }),
    refused: Schema.Boolean,
    hint: Schema.optionalKey(hint),
    field: Schema.optionalKey(field),
    expected: Schema.optionalKey(strings).annotateKey({
      description: "The valid set, when there is one.",
    }),
    received: Schema.optionalKey(received),
    suggestions: Schema.optionalKey(strings).annotateKey({
      description: "Close matches from `expected`, best first.",
    }),
    details: Schema.optionalKey(Schema.Array(detail).check(Schema.isMinLength(2))).annotateKey({
      description: "Only when one input yields several errors; each item is one of them.",
    }),
  }).annotate({
    title: "atip/2 error object",
    description:
      "The `error` member of a failure envelope (core: errors). Optional members are omitted when absent, never null. `refused` says whether the operation ran: true means it did not start and nothing changed; false means it ran and the answer is negative or incomplete. Which of the two a code has follows from its condition, checked by scripts/check.ts. Closed for tools of the current minor; callers read it open.",
  }),
);

export const defs = { code, reason, field, received, hint, hintText, hintStep, detail };
