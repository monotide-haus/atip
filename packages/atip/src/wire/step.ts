/** step.schema.json: a runnable next step, an operation id and the arguments to call it with. */
import { Schema } from "effect";
import { extensible, json, matching, number, text } from "./checks.ts";

const word = Schema.toType(
  matching(/^[a-z][a-z0-9]*(-[a-z0-9]+)*$/u).annotate({
    description:
      "One word of an operation id: lower-case letters and digits, joined by single hyphens.",
  }),
);

const operationId = Schema.toType(
  Schema.String.check(
    Schema.isMaxCodePoints(64),
    Schema.isPattern(/^[a-z][a-z0-9]*(-[a-z0-9]+)*(\.[a-z][a-z0-9]*(-[a-z0-9]+)*)?$/u),
  ).annotate({
    description:
      '`[collection "."] verb`: a word, or two words joined by `.`, at most 64 characters. `.` and `_` never occur in a word, so the id splits into its collection and verb, and converts both ways.',
  }),
);

const argumentName = Schema.toType(
  matching(/^[a-z][a-z0-9]*([A-Z][a-z0-9]*)*$/u).annotate({
    description:
      "An argument's name, the key of the input document: camelCase. No name ends in `Id`, which a script checks.",
  }),
);

const argumentValue = Schema.toType(
  Schema.Union([
    Schema.String,
    number,
    Schema.Boolean,
    Schema.Record(Schema.String, json),
    Schema.Array(json),
  ]).annotate({
    description:
      "One argument value: a string, a number, a boolean, an object or an array. Never null at this level; nulls nested inside a `json` value belong to that value.",
  }),
);

const inputDocument = Schema.toType(
  Schema.Record(Schema.String, argumentValue)
    .annotate({
      description:
        "An input document: one object holding arguments by name. No positional part, and no null except inside a `json` value.",
    })
    .check(Schema.isPropertyNames(argumentName)),
);

export const root = Schema.toType(
  extensible({
    operation: operationId,
    arguments: inputDocument,
    reason: Schema.optionalKey(text()),
  }).annotate({
    title: "atip/2 step",
    description:
      "A runnable next step: an operation id and the arguments to call it with (core: next steps). The members of `meta.next` and the operation part of an `error.hint` are steps. A step holds no invocation in a binding's syntax; a caller renders it by the binding. It validates against the target operation's `Input` schema, which `scripts/check.ts` checks. Closed for tools of the current minor; callers read it open.",
  }),
);

export const defs = { word, operationId, argumentName, argumentValue, arguments: inputDocument };
