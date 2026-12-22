/** batch-report.schema.json: the shape every batch output's data shares. */
import { Schema } from "effect";
import { count, json } from "./checks.ts";
import * as error from "./error.ts";

const index = Schema.toType(count());

const done = Schema.toType(
  Schema.Struct({
    index,
    status: Schema.Literals(["written", "unchanged"]),
    data: json,
  }).annotate({
    description:
      "The item ran and its work holds: `written` made an effect, `unchanged` found it done already.",
  }),
);

const failed = Schema.toType(
  Schema.Struct({
    index,
    status: Schema.Literal("failed"),
    error: error.root,
  }).annotate({
    description:
      "The item failed with its own error; its `refused` says whether it may have made effects. Not a rollback.",
  }),
);

const skipped = Schema.toType(
  Schema.Struct({ index, status: Schema.Literal("skipped") }).annotate({
    description: "A later item the batch never reached.",
  }),
);

const item = Schema.toType(Schema.Union([done, failed, skipped], { mode: "oneOf" }));

export const root = Schema.toType(
  Schema.Struct({
    items: Schema.Array(item).check(Schema.isMinLength(1)),
  }).annotate({
    title: "atip/2 batch report",
    description:
      "The shape every batch output's data shares (CLI binding: batches). An operation's batch schema is `allOf` this schema and a constraint on `items[].data` (its single-invocation report). Each item is a closed branch of its status. The ordering of items (written and unchanged first, then at most one failed, then skipped) is checked by scripts/check.ts.",
  }),
);

export const defs = { index, item, done, failed, skipped };
