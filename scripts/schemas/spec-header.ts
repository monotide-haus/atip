// spec/ATIP-0000.header.schema.json: the header of a numbered specification.
import { Schema } from "effect"
import { ifThen, json, matching, open, patternKey, text } from "../../packages/atip/src/wire/checks.ts"

export const id = "https://atip.chorok.dev/spec/ATIP-0000.header.schema.json"

const specId = Schema.toType(matching(/^[A-Z]{2,4}-[0-9]{4}$/u))
const pin = Schema.toType(matching(/^[A-Z]{2,4}-[0-9]{4}@(0|[1-9][0-9]*)\.(0|[1-9][0-9]*)$/u))
const party = Schema.toType(text())
const status = Schema.Literals(["draft", "candidate", "stable", "deprecated", "withdrawn"])
const parties = Schema.Array(party).check(Schema.isMinLength(1), Schema.isUnique())
const names = Schema.Array(text()).check(Schema.isMinLength(1), Schema.isUnique())
const specIds = Schema.Array(specId).check(Schema.isMinLength(1), Schema.isUnique())

const revision = Schema.toType(
  Schema.Struct({
    rev: matching(/^(0|[1-9][0-9]*)\.(0|[1-9][0-9]*)$/u),
    date: matching(/^[0-9]{4}-[0-9]{2}-[0-9]{2}$/u),
    class: Schema.Literals(["minor", "major"]),
    summary: matching(/^[^\n]+$/u),
    author: party,
    reviewer: Schema.Union([party, parties], { mode: "oneOf" }),
    status: Schema.optionalKey(status),
    decision: Schema.optionalKey(text()),
    "acknowledged-by": Schema.optionalKey(parties),
    pins: Schema.optionalKey(
      Schema.Array(Schema.Struct({ spec: pin, commit: matching(/^[0-9a-f]{7,64}$/u) })).check(Schema.isMinLength(1), Schema.isUnique()),
    ),
    migration: Schema.optionalKey(text()),
  }),
)

export const root = Schema.toType(
  Schema.StructWithRest(
    Schema.Struct({
      id: specId,
      title: matching(/^[^\n]+$/u),
      status,
      requirement: Schema.Literals(["mandatory", "optional"]),
      binds: names,
      wire: text(),
      depends: Schema.Array(pin).check(Schema.isUnique()),
      revisions: Schema.Array(revision).check(Schema.isMinLength(1)),
      replaces: Schema.optionalKey(specIds),
      "replaced-by": Schema.optionalKey(specIds),
      registers: Schema.optionalKey(names),
      conformance: Schema.optionalKey(text()),
      "implemented-in": Schema.optionalKey(names),
    }),
    [Schema.Record(patternKey(/^x-/u), json)],
  )
    .annotate({ title: "Header of a numbered specification (ATIP-0000, sections 3 and 6.4)" })
    .check(
      ifThen(open({ status: Schema.Literals(["candidate", "stable", "deprecated"]) }), open({ conformance: Schema.Unknown, "implemented-in": Schema.Unknown })),
      ifThen(open({ "replaced-by": Schema.Unknown }), open({ status: Schema.optionalKey(Schema.Literals(["deprecated", "withdrawn"])) })),
    ),
)

export const defs = { id: specId, pin, party, revision }
