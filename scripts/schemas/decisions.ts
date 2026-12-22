// decisions/decisions.schema.json: the index of the decision records.
import { Schema } from "effect"
import { matching, text } from "../../packages/atip/src/wire/checks.ts"

export const id = "https://github.com/journeyWorker/atip/decisions/decisions.schema.json"

export const root = Schema.toType(
  Schema.Struct({
    $schema: Schema.String,
    schemaVersion: Schema.Literal(1),
    decisions: Schema.Array(
      Schema.Struct({
        id: matching(/^D[1-9][0-9]*$/u).annotateKey({ title: "ID" }),
        date: text().annotateKey({ title: "Date" }),
        version: text().annotateKey({ title: "Version" }),
        title: text().annotateKey({ title: "Title" }),
        file: matching(/^D[1-9][0-9]*-[a-z0-9-]+\.md$/u).annotateKey({ title: "Record" }),
      }),
    )
      .check(Schema.isMinLength(1))
      .annotateKey({ title: "Decision records" }),
  }).annotate({
    title: "ATIP decisions",
    description:
      "Index of owner decisions recorded in decisions/. Each record lives in its own Markdown file; this JSON file is the canonical list and decisions.gen.md is rendered from it.",
  }),
)

export const defs = {}
