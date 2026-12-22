/** warning-entry.schema.json: one row of a tool's warning registry. */
import { Schema } from "effect";
import { extensible, text } from "./checks.ts";
import * as error from "./error.ts";

export const root = Schema.toType(
  extensible({
    code: error.defs.code,
    meaning: text(),
    fix: text().annotateKey({
      description: "What the caller does about the warning, in one or two sentences.",
    }),
  }).annotate({
    title: "atip/2 warning registry entry",
    description:
      "One row of a tool's warning registry (core: warnings), answered by the `schema` operation with `warnings` or `warning`. A warning has no `refused` and no retryability. Closed for tools of the current minor; callers read it open.",
  }),
);

export const defs = {};
