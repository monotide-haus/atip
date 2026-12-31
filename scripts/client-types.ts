// Writes packages/atip/src/client/contract-types.ts: the contract's shapes the client's types name (`Meta`, `Hint`, the
// error object), printed by the generator's own printer from the package's schema module src/contract-schemas.gen.ts, so no
// shape is written a second time by hand. The file imports nothing: the client has no schema library and no `effect`. git
// ignores it; the package's script `generate` writes it after that module. It writes src/client/json.gen.ts too.
import { writeFileSync } from "node:fs"
import { join } from "node:path"
import { type ContractRef, publishedRef } from "../packages/atip/src/bundle.ts"
import { CONTRACT_SCHEMAS } from "../packages/atip/src/contract-schemas.gen.ts"
import { type Printed, printSchema, type Scope, typeName } from "../packages/atip/src/generate/print.ts"
import { isJsonObject, type Json } from "../packages/atip/src/json.ts"

const TARGET = "packages/atip/src/client/contract-types.ts"
const JSON_TARGET = "packages/atip/src/client/json.gen.ts"

/** The shapes the client names, and with them what they refer to. */
const ROOTS: ContractRef[] = [
  { stem: "envelope", def: "meta" },
  { stem: "error", def: undefined },
]
/** The names that are not the schema's own word: `Error` is the language's. */
const NAMES: Record<string, string> = { "error": "WireError", "error.detail": "ErrorDetail" }
const SCALARS: Record<string, true> = { boolean: true, integer: true, number: true, string: true }

const declarations = new Map<string, { from: string; text: string }>()

const schemaOf = ({ stem, def }: ContractRef): Json => {
  const file = CONTRACT_SCHEMAS[stem]
  const defs = file?.["$defs"]
  const found = def === undefined ? file : isJsonObject(defs) ? defs[def] : undefined
  if (found === undefined) throw new Error(`src/contract-schemas.gen.ts has no ${stem} ${def ?? ""}`)
  return found
}

/** A declaration laid out as oxfmt lays it out, which checks the file with the other sources. */
const layout = (name: string, { text, members, arms }: Printed): string => {
  if (members !== undefined)
    return `export type ${name} = {\n${members.map((member) => `  ${member};`).join("\n")}\n};`
  const line = `export type ${name} = ${text};`
  if (line.length <= 100 || arms === undefined) return line
  return `export type ${name} =\n${arms.map((arm) => `  | ${arm}`).join("\n")};`
}

/** The name of the type of `ref`, declared on its first use. */
const nameOf = (ref: ContractRef): string => {
  const from = ref.def === undefined ? ref.stem : `${ref.stem}.${ref.def}`
  const name = NAMES[from] ?? typeName(ref.def ?? ref.stem)
  const held = declarations.get(name)
  if (held !== undefined) {
    if (held.from !== from) throw new Error(`${held.from} and ${from} are both the type ${name}`)
    return name
  }
  const entry = { from, text: "" }
  declarations.set(name, entry)
  const printed = printSchema(schemaOf(ref), scopeOf(ref.stem))
  const source = `${ref.stem}.schema.json${ref.def === undefined ? "" : ` \`$defs/${ref.def}\``}`
  entry.text = `/** ${source}. */\n${layout(name, printed)}`
  return name
}

/** The contract's own unions are closed: their unknown values are the client's to read (ATIP-0005 1.1). */
const scopeOf = (home: string): Scope => ({
  resolve: resolveIn(home),
  components: {},
  answer: true,
  unlisted: false,
  optional: () => {},
  selected: () => {},
})

/** A `$ref` of the file `home`: `#/$defs/<name>`, or a published `$id`. A scalar stands where it is used. */
function resolveIn(home: string): (reference: string) => string {
  return (reference) => {
    const local = /^#\/\$defs\/([A-Za-z0-9]+)$/.exec(reference)?.[1]
    const ref = local === undefined ? publishedRef(reference) : { stem: home, def: local }
    if (ref === undefined) throw new Error(`${home}.schema.json: the $ref ${reference} leads nowhere`)
    const schema = schemaOf(ref)
    const scalar =
      isJsonObject(schema) &&
      (schema["const"] !== undefined || (typeof schema["type"] === "string" && SCALARS[schema["type"]] === true))
    return scalar ? printSchema(schema, scopeOf(ref.stem)).text : nameOf(ref)
  }
}

const source = (): string => {
  for (const root of ROOTS) nameOf(root)
  const sorted = [...declarations.keys()].sort().map((name) => declarations.get(name)?.text)
  return `// Written by scripts/client-types.ts from src/contract-schemas.gen.ts; ignored by git. The contract's shapes the client's types name.

type Json =
  | null
  | boolean
  | number
  | string
  | ReadonlyArray<Json>
  | { readonly [key: string]: Json };

${sorted.join("\n\n")}
`
}

/** The client's one reader of JSON text: it loads no `effect`, so it cannot decode with a `Schema` itself. */
const JSON_SOURCE = `// Written by scripts/client-types.ts; ignored by git. The client loads no \`effect\`, so what reads its JSON text is written here.
import type { Json } from "../json.ts";

/** The value of a JSON text; throws on a text that is none. */
export const fromJsonText = (text: string): Json => JSON.parse(text);
`

writeFileSync(join(import.meta.dir, "..", TARGET), source())
writeFileSync(join(import.meta.dir, "..", JSON_TARGET), JSON_SOURCE)
