// docs/atip.cli.schema.json: the snapshot of every `schema` answer of atip-check.
import { Schema } from "effect"
import { json, text } from "../../packages/atip/src/wire/checks.ts"

export const id = "https://github.com/journeyWorker/atip/docs/atip.cli.schema.json"

const object = Schema.Record(Schema.String, json)

export const root = Schema.toType(
  Schema.Struct({
    $schema: Schema.String,
    schemaVersion: Schema.Literal(1),
    _generated: text().annotateKey({ title: "Generator note" }),
    answers: Schema.Array(Schema.Struct({ arguments: object, data: object }))
      .check(Schema.isMinLength(1))
      .annotateKey({ title: "Schema answers" }),
  }).annotate({
    title: "ATIP CLI self-description snapshot",
    description: "Every `atip schema` answer emitted by `atip-check`, checked in for review and verified by `crates/atip-check/tests/suite/cli_spec.rs`.",
  }),
)

export const defs = {}
