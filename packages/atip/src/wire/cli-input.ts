/** cli-input.schema.json: what every `--input` value parses to, one input document or a non-empty array of them. */
import { Schema } from "effect";
import { allOf, not } from "./checks.ts";
import * as step from "./step.ts";

/** The six control arguments are flags on the CLI and never keys of `--input`. */
const CONTROL_ARGUMENTS = ["commit", "planDigest", "limit", "cursor", "all", "fields"] as const;

const isString = (value: unknown): value is string => typeof value === "string";

const documentKey = Schema.toType(
  Schema.Unknown.annotate({
    description:
      "camelCase argument names. The six control arguments (`commit`, `planDigest`, `limit`, `cursor`, `all`, `fields`) are flags on the CLI and never keys of `--input`.",
  })
    .check(
      allOf(
        step.defs.argumentName,
        Schema.Unknown.check(
          not(
            Schema.Literals(CONTROL_ARGUMENTS),
            "a control argument is a flag, never a key of --input",
          ),
        ),
      ),
    )
    .pipe(
      Schema.refine(isString, {
        expected: "a string",
        toJsonSchema: () => ({}),
      }),
    ),
);

const document = Schema.toType(
  Schema.Record(Schema.String, step.defs.argumentValue).check(Schema.isPropertyNames(documentKey)),
);

const batch = Schema.toType(Schema.Array(document).check(Schema.isMinLength(1)));

export const root = Schema.toType(
  Schema.Union([document, batch], { mode: "oneOf" }).annotate({
    title: "atip/2 CLI `--input` framing",
    description:
      "What every `--input` value parses to on the CLI (CLI binding: `--input`): one input document, or, where the operation declares `input.batch`, a non-empty array of documents. A document holds arguments by name, as every binding's input document does, except the six control arguments, which the CLI takes only as flags. This is the generic shape; an operation's derived `Input` schema is the exact one. Requirements are checked after the merge with argv, not here.",
  }),
);

export const defs = { document, batch };
