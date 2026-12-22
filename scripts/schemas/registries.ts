// spec/registries.schema.json: a registry of spec/registries/ (ATIP-0000 5).
import { Schema } from "effect"
import { ifThen, integer, json, matching, open, patternKey, text } from "../../packages/atip/src/wire/checks.ts"

export const id = "https://atip.chorok.dev/spec/registries.schema.json"

const level = Schema.toType(
  Schema.Struct({
    date: matching(/^[0-9]{4}-[0-9]{2}-[0-9]{2}$/u),
    rev: matching(/^(0|[1-9][0-9]*)\.(0|[1-9][0-9]*)$/u),
  }),
)

const row = Schema.toType(
  Schema.Struct({
    key: text(),
    spec: matching(/^([A-Z]{2,4}-[0-9]{4}|[a-z][a-z0-9-]*)$/u),
    anchor: Schema.optionalKey(text()),
    state: Schema.Literals(["active", "reserved", "retired"]),
    stability: Schema.Literals(["alpha", "beta", "stable", "deprecated", "removed"]),
    levels: Schema.Record(patternKey(/^(alpha|beta|stable|deprecated|removed)$/u), level),
    "replaced-by": Schema.optionalKey(text()),
    data: Schema.optionalKey(Schema.Record(Schema.String, json)),
  }),
)

const dataReservedArguments = Schema.toType(
  Schema.Struct({
    value: Schema.String,
    meaning: Schema.String,
    control: Schema.Boolean,
  }),
)

const dataMetaMembers = Schema.toType(
  Schema.Struct({
    present: Schema.String,
    meaning: Schema.String,
  }),
)

const dataConditions = Schema.toType(
  Schema.Struct({
    refused: Schema.Boolean,
    retryable: Schema.Boolean,
    operation: Schema.String,
    caller: Schema.String,
  }),
)

const dataCoreCodes = Schema.toType(
  Schema.Struct({
    condition: Schema.Union([matching(/^[A-Z_]+$/u), Schema.Null]),
    refused: Schema.Boolean,
    retryable: Schema.Boolean,
    when: Schema.String,
  }),
)

const dataReasons = Schema.toType(
  Schema.Struct({
    code: matching(/^[A-Z_]+$/u),
    qualifier: Schema.String,
    text: Schema.String,
  }),
)

const dataUnknownValues = Schema.toType(
  Schema.Struct({
    in: Schema.String,
    caller: Schema.String,
  }),
)

const dataCliFlags = Schema.toType(
  Schema.Struct({
    operand: Schema.String,
    role: Schema.String,
    input: Schema.String,
  }),
)

const dataHttpStatus = Schema.toType(
  Schema.Struct({
    outcome: Schema.String,
    refused: Schema.Union([Schema.Boolean, Schema.Null]),
    status: integer,
    phrase: Schema.String,
    headers: Schema.String,
  }),
)

const dataCatalogRules = Schema.toType(
  Schema.Struct({
    number: integer,
    title: Schema.String,
  }),
)

const source = Schema.Struct({
  document: matching(/^([A-Z]{2,4}-[0-9]{4}|[a-z][a-z0-9-]*)$/u),
  anchor: text(),
  form: Schema.Literals(["table", "bullets", "numbered"]),
  label: Schema.optionalKey(text()),
})

/** The rows of the registry `registry` have `data` of this shape. */
const rowData = (registry: string, data: Schema.Codec<unknown>) => ifThen(open({ registry: Schema.Literal(registry) }), open({ rows: Schema.optionalKey(Schema.Array(open({ data }))) }))

export const root = Schema.toType(
  Schema.Struct({
    $schema: Schema.optionalKey(Schema.String),
    schemaVersion: Schema.optionalKey(Schema.Literal(1)),
    registry: matching(/^[a-z][a-z0-9-]*$/u),
    title: text(),
    note: Schema.optionalKey(text()),
    source: Schema.optionalKey(Schema.Union([source, Schema.Array(source).check(Schema.isMinLength(2))], { mode: "oneOf" })),
    columns: Schema.optionalKey(
      Schema.Array(
        Schema.Struct({
          header: text(),
          member: text(),
          format: Schema.Literals(["text", "code", "code-or-dash", "bool", "bool-or-dash", "yes-no", "status-line"]),
        }),
      ).check(Schema.isMinLength(1)),
    ),
    grouped: Schema.optionalKey(Schema.Boolean),
    "declared-in": Schema.optionalKey(
      Schema.Struct({
        file: text(),
        export: matching(/^[A-Za-z_][A-Za-z0-9_]*$/u),
      }),
    ),
    rows: Schema.Array(row),
  })
    .annotate({
      title: "A registry of ATIP contracts (ATIP-0000, section 5)",
      description:
        "One file per registry in spec/registries/, named <registry>.json. A row has the members of ATIP-0000 5.3 (key, spec, state, stability, levels, replaced-by), and anchor and data besides. Until a specification has its number, spec holds the slug of the proposal that will own the row (proposals/spec-split.md section 3) and anchor the present place of the contract in spec/, as a citation; levels stays empty until the owning specification has a revision to record. data holds the row's typed values under plain keys, and each registry's data has its own shape (the data-<registry> entries of $defs). A registry taken from a table of spec/ names the table in source and states once, in columns, how a row renders as a cell (member: the member of data, or $key for the row's key; format: text as it is, code in backticks, bool as `true` or `false`, bool-or-dash and code-or-dash with a dash for null, yes-no, status-line as `<status> <phrase>`); grouped puts the keys of consecutive rows with the same data in one cell. scripts/specs.ts renders each row so and holds it to the table. A registry taken from a list or from numbered rules is compared by key and data (label: the name the numbered rules are cited by, as S2). A document is a specification by its id, or another file of spec/ by its stem. A registry may name several places in source, all of one form (tables, lists or numbered rules), and a row in two of them is a problem: the rows of its tables and lists are then taken together. declared-in says which declaration in the code carries the names, and scripts/specs.ts refuses a name there that has no row.",
    })
    .check(
      rowData("reserved-arguments", dataReservedArguments),
      rowData("meta-members", dataMetaMembers),
      rowData("conditions", dataConditions),
      rowData("core-codes", dataCoreCodes),
      rowData("reasons", dataReasons),
      rowData("unknown-values", dataUnknownValues),
      rowData("cli-flags", dataCliFlags),
      rowData("http-status", dataHttpStatus),
      rowData("catalog-rules", dataCatalogRules),
    ),
)

export const defs = {
  row,
  level,
  "data-reserved-arguments": dataReservedArguments,
  "data-meta-members": dataMetaMembers,
  "data-conditions": dataConditions,
  "data-core-codes": dataCoreCodes,
  "data-reasons": dataReasons,
  "data-unknown-values": dataUnknownValues,
  "data-cli-flags": dataCliFlags,
  "data-http-status": dataHttpStatus,
  "data-catalog-rules": dataCatalogRules,
}
