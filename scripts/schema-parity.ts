// Compares each of the fifteen hand-written JSON Schemas with the file generated from its declaration (schema-generated/,
// written by scripts/schemas.ts), until the generated files replace the hand-written ones. For each pair: `$id` and
// `$schema` are equal; the two have the same `$defs` names; every `$ref` of the generated file resolves; both give each
// document one verdict in every reader that reads the file, and the Effect decoder of the declaration gives that verdict
// too; and the components the package's OpenAPI bundling derives from the two are equal.
//
//   bun run scripts/schema-parity.ts                       compares, and writes the documents it compared to
//                                                          target/schema-parity/documents.ndjson, which
//                                                          crates/atip/tests/schema_parity.rs gives to the crate's validator
//   bun run scripts/schema-parity.ts --self-test           proves that a removed required member and another `$id` fail
//   bun run scripts/schema-parity.ts --write-differences   writes schema-generated/DIFFERENCES.md: how the files differ in
//                                                          spelling, for a person
//
// The readers that compare the two files: the zod reading of scripts/check.ts, for the files without `if`; the reader of
// scripts/specs.ts, for the five repository schemas; the crate's validator, for all fifteen, in the crate's test. The
// decoder is compared with the generated file in one reading that follows the draft: the zod reading with `integer` read as
// a whole `number` (zod's `int()` stops at 2^53-1), or, for a file with `if`, the reader of scripts/specs.ts.
import { existsSync, mkdirSync, readdirSync, readFileSync, writeFileSync } from "node:fs"
import { basename, join, relative } from "node:path"
import { contractComponents, markUnions, type Wanted } from "../packages/atip/src/bundle.ts"
import { CONTRACT_SCHEMAS } from "../packages/atip/src/contract-schemas.ts"
import { type JsonObject, sameJson } from "../packages/atip/src/json.ts"
import { wireProblems } from "../packages/atip/src/wire/index.ts"
import { DIFFERENCES, documents, OUTPUT } from "./schemas.ts"
import { dirRoot, loadSpecs, validate } from "./specs.ts"
import { bundle, compile, isObject, type J, type JO, omit, walkSchemas } from "./zod-reading.ts"

const repo = join(import.meta.dir, "..")
const DOCUMENTS = join(repo, "target", "schema-parity", "documents.ndjson")

const readJson = (path: string): J => JSON.parse(readFileSync(path, "utf8")) as J
const stemOf = (path: string): string => path.slice(path.lastIndexOf("/") + 1).replace(/(\.schema)?\.json$/, "")

/** A set of the fifteen schemas, by published path. */
type Schemas = ReadonlyMap<string, JO>
const paths = documents.map((document) => document.path)
const wire = paths.filter((path) => path.startsWith("schema/"))
const repository = paths.filter((path) => !path.startsWith("schema/"))
const load = (directory: string): Schemas => new Map(paths.map((path) => [path, readJson(join(repo, directory, path)) as JO]))

// ---- names and references ----

function namesAndRefs(hand: Schemas, generated: Schemas): string[] {
  const problems: string[] = []
  const byId = new Map([...generated.values()].map((schema) => [String(schema.$id), schema]))
  for (const [path, one] of hand) {
    const other = generated.get(path)!
    for (const member of ["$id", "$schema"]) if (one[member] !== other[member]) problems.push(`${path}: ${member} is ${String(other[member])}, the hand-written file has ${String(one[member])}`)
    const names = (schema: JO) => Object.keys(isObject(schema.$defs) ? schema.$defs : {})
    for (const name of names(one)) if (!names(other).includes(name)) problems.push(`${path}: the generated file lacks the definition ${name}`)
    for (const name of names(other)) if (!names(one).includes(name)) problems.push(`${path}: the generated file adds the definition ${name}`)
    walkSchemas(other, (node) => {
      if (typeof node.$ref !== "string") return
      const [id = "", fragment] = node.$ref.split("#")
      const target = id === "" ? other : byId.get(id)
      const resolves = target !== undefined && (fragment === undefined || fragment === "" || (fragment.startsWith("/$defs/") && isObject(target.$defs) && Object.hasOwn(target.$defs, fragment.slice("/$defs/".length))))
      if (!resolves) problems.push(`${path}: $ref ${node.$ref} resolves to nothing`)
    })
  }
  return problems
}

// ---- the readers ----

type Verdict = (value: unknown) => boolean

/** `schema` with each `integer` read as a `number` that is a multiple of 1, as the draft has it. */
function wholeNumbers(schema: JO): JO {
  const copy = structuredClone(schema)
  walkSchemas(copy, (node) => {
    const types = Array.isArray(node.type) ? node.type : [node.type]
    if (!types.includes("integer")) return
    const read = types.map((type) => (type === "integer" ? "number" : type!))
    node.type = Array.isArray(node.type) ? read : read[0]!
    node.multipleOf ??= 1
  })
  return copy
}

/** The zod reading of each file of `schemas` that has no `if` (it refuses the keyword), by path. */
function zodReaders(schemas: Schemas): Map<string, Verdict> {
  const readers = new Map<string, Verdict>()
  // the wire files refer to one another and are bundled together; a repository file stands alone
  for (const group of [wire, ...repository.map((path) => [path])]) {
    let conditional = false
    for (const path of group) walkSchemas(schemas.get(path)!, (node) => (conditional ||= "if" in node))
    if (conditional) continue
    const problems: string[] = []
    const name = (path: string) => stemOf(path).replaceAll(".", "-")
    const defs = bundle(new Map(group.map((path) => [name(path), schemas.get(path)!])), (line) => problems.push(line))
    if (problems.length > 0) throw new Error(problems.join("\n"))
    for (const path of group) {
      const shape = compile({ $ref: `#/$defs/${name(path)}` }, defs)
      readers.set(path, (value) => shape.safeParse(value).success)
    }
  }
  return readers
}

/** The reader of scripts/specs.ts, for the repository schemas: each refers within itself alone. */
const specsReaders = (schemas: Schemas): Map<string, Verdict> =>
  new Map(
    repository.map((path) => {
      const schema = schemas.get(path)!
      return [
        path,
        (value: unknown) => {
          const problems: string[] = []
          validate(schema, value as J, schema, "", problems)
          return problems.length === 0
        },
      ]
    }),
  )

const decoders = new Map<string, Verdict>(documents.map((document) => [document.path, (value) => wireProblems(document.root, value).length === 0]))

/** A document: the schema that judges it, and its JSON text, so that 1e300, -0 and integers above 2^53 arrive as written. */
type Document = { readonly path: string; readonly text: string }

type Report = { readonly problems: string[]; readonly counts: ReadonlyMap<string, { compared: number; accepted: number }> }

/** Every document's verdicts: hand-written against generated in each reader, and the decoder against the generated file. */
function verdicts(hand: Schemas, generated: Schemas, compared: ReadonlyArray<Document>): Report {
  const readers = Object.entries({ "zod reading": zodReaders, "specification check's reader": specsReaders }).map(
    ([name, make]) => ({ name, hand: make(hand), generated: make(generated) }),
  )
  const drafted = new Map([...specsReaders(generated), ...zodReaders(new Map([...generated].map(([path, schema]) => [path, wholeNumbers(schema)])))])
  const counts = new Map<string, { compared: number; accepted: number }>()
  /** Each way a schema's verdicts differ: how often, and the first document. */
  const differing = new Map<string, { times: number; first: string }>()
  const differ = (what: string, text: string) => {
    const seen = differing.get(what)
    if (seen) seen.times++
    else differing.set(what, { times: 1, first: text.length > 300 ? `${text.slice(0, 300)}…` : text })
  }
  const word = (accepts: boolean) => (accepts ? "accepts" : "rejects")
  for (const { path, text } of compared) {
    const value: unknown = JSON.parse(text)
    const count = counts.get(path) ?? { compared: 0, accepted: 0 }
    counts.set(path, count)
    count.compared++
    for (const reader of readers) {
      const one = reader.hand.get(path)
      const other = reader.generated.get(path)
      if (one === undefined || other === undefined) continue
      const before = one(value)
      const after = other(value)
      if (before !== after) differ(`${path}: in the ${reader.name} the hand-written file ${word(before)} and the generated file ${word(after)}`, text)
    }
    const decoded = decoders.get(path)!(value)
    const read = drafted.get(path)!(value)
    if (decoded !== read) differ(`${path}: the Effect decoder ${word(decoded)} and the generated file ${word(read)}`, text)
    if (read) count.accepted++
  }
  return { problems: [...differing].map(([what, { times, first }]) => `${what} (${times} documents, first ${first})`), counts }
}

// ---- the components of the OpenAPI bundling ----

/** The components the package derives from `schemas`' wire files, every file and definition wanted. */
function components(schemas: Schemas): JsonObject {
  const bundled = CONTRACT_SCHEMAS as Record<string, JsonObject>
  const wanted: Wanted = new Map()
  for (const stem of Object.keys(bundled)) delete bundled[stem]
  for (const path of wire) {
    const stem = stemOf(path)
    const schema = schemas.get(path)!
    bundled[stem] = schema as JsonObject
    wanted.set(`atip.${stem}`, { stem, def: undefined })
    for (const def of Object.keys(isObject(schema.$defs) ? schema.$defs : {})) wanted.set(`atip.${stem}.${def}`, { stem, def })
  }
  const document = { components: { schemas: contractComponents(wanted) } }
  markUnions(document)
  return document.components.schemas
}

function componentProblems(hand: Schemas, generated: Schemas): { problems: string[]; count: number } {
  const one = components(hand)
  const other = components(generated)
  const names = [...new Set([...Object.keys(one), ...Object.keys(other)])].sort()
  const problems = names.flatMap((name) => (sameJson(one[name], other[name]) ? [] : [`component ${name} of the OpenAPI bundling differs: ${JSON.stringify(one[name])} from the hand-written files, ${JSON.stringify(other[name])} from the generated`]))
  return { problems, count: names.length }
}

// ---- the documents ----

/** The files below `directory` of the repository whose names `keep`, by name. */
const filesBelow = (directory: string, keep: (name: string) => boolean): string[] =>
  existsSync(join(repo, directory))
    ? readdirSync(join(repo, directory), { recursive: true, withFileTypes: true })
        .filter((entry) => entry.isFile() && keep(entry.name))
        .map((entry) => join(entry.parentPath, entry.name))
        .sort()
    : []

/** The wire files whose shape an object looks like, by stem. */
function shapesOf(object: JO): string[] {
  const shapes: string[] = []
  if ("ok" in object) {
    shapes.push("envelope")
    if (isObject(object.meta) && object.meta.operation === "schema") shapes.push("catalog")
  }
  if (object.type === "start" || object.type === "event" || object.type === "end") shapes.push("stream-line")
  if ("code" in object && "message" in object) shapes.push("error")
  if ("code" in object && "meaning" in object) shapes.push("refused" in object ? "registry-entry" : "warning-entry")
  if ("operation" in object && "arguments" in object && !("kind" in object)) shapes.push("step")
  if (Array.isArray(object.items) && object.items.some((item) => isObject(item) && "status" in item)) shapes.push("batch-report")
  if ("id" in object && "description" in object && "text" in object) shapes.push("guide")
  return shapes
}

/** Every part of an example document that has the shape of a wire file, SSE bodies and `--input` values included. */
function parts(node: J, found: (stem: string, part: J) => void): void {
  if (typeof node === "string") {
    if (node.startsWith("data: ") || node.startsWith("event: ")) for (const line of node.split("\n")) if (line.startsWith("data: ")) parts(JSON.parse(line.slice("data: ".length)) as J, found)
    return
  }
  if (Array.isArray(node)) {
    node.forEach((item, at) => {
      if (item === "--input" && typeof node[at + 1] === "string") {
        try {
          found("cli-input", JSON.parse(node[at + 1] as string) as J)
        } catch {
          // an invalid example may hold an `--input` that is not JSON: no document to judge
        }
      }
      parts(item, found)
    })
    return
  }
  if (!isObject(node)) return
  for (const stem of shapesOf(node)) {
    found(stem, node)
    // a failure's HTTP body is the envelope with the RFC 9457 members beside it
    if (stem === "envelope" && "type" in node && "title" in node) found(stem, omit(node, ["type", "title", "status", "detail", "instance"]))
  }
  for (const member of Object.values(node)) parts(member, found)
}

/** `one` with the members of `other`, member by member into the objects both hold. */
function merge(one: J, other: J): J {
  if (!isObject(one) || !isObject(other)) return other
  const out: JO = { ...one }
  for (const [name, value] of Object.entries(other)) out[name] = Object.hasOwn(out, name) ? merge(out[name]!, value) : value
  return out
}

/**
 * Documents built from a schema itself, so that a part the repository's documents never hold is compared too. The first
 * holds the required members alone; then one for each other value of a required member, one with each optional member,
 * one for each alternative, and one with every member. `strings` are the values a constrained string is picked from.
 */
function builder(byId: ReadonlyMap<string, JO>, strings: ReadonlyArray<string>) {
  const build = (schema: J | undefined, file: JO, seen: ReadonlyArray<J>): J[] => {
    if (!isObject(schema)) return [1]
    if (typeof schema.$ref === "string") {
      const [id = "", fragment = ""] = schema.$ref.split("#")
      const home = id === "" ? file : byId.get(id)!
      const target = fragment === "" ? home : (home.$defs as JO)[fragment.slice("/$defs/".length)]!
      return build(target, home, [...seen, target])
    }
    if ("const" in schema) return [schema.const!]
    if (Array.isArray(schema.enum)) return schema.enum
    const alternatives = schema.oneOf ?? schema.anyOf
    if (Array.isArray(alternatives)) return alternatives.flatMap((one) => build(one, file, seen))
    if (Array.isArray(schema.allOf) && schema.type === undefined) {
      const parts = schema.allOf.map((one) => build(one, file, seen))
      const first = parts.reduce<J>((all, part) => merge(all, part[0]!), {})
      return [first, ...parts.flatMap((part) => part.map((value) => merge(first, value)))]
    }
    if (Array.isArray(schema.type)) return schema.type.flatMap((type) => build({ ...schema, type }, file, seen))
    // a schema that recurs is built once more without its optional members, and no further
    const depth = seen.filter((one) => one === seen.at(-1)).length
    switch (schema.type) {
      case "object": {
        const properties = isObject(schema.properties) ? schema.properties : {}
        const required = (schema.required ?? []) as string[]
        const values = (name: string) => build(properties[name], file, seen)
        const least: JO = Object.fromEntries(required.map((name) => [name, values(name)[0]!]))
        if (depth > 1) return [least]
        const names = Object.keys(properties)
        const each = names.flatMap((name) => values(name).map((value) => ({ ...least, [name]: value })))
        const other = schema.additionalProperties
        const keys = build(schema.propertyNames ?? { type: "string" }, file, seen)
        const mapped = isObject(other) ? build(other, file, seen).map((value) => ({ ...least, [keys[0] as string]: value })) : []
        const every: JO = Object.fromEntries(names.map((name) => [name, values(name)[0]!]))
        return [least, ...each, ...mapped, every]
      }
      case "array": {
        const count = Number(schema.minItems ?? 1)
        const items = depth > 1 ? [] : build(schema.items, file, seen)
        return [...(schema.minItems === undefined ? [[]] : []), ...items.map((item) => Array.from({ length: count }, () => item))]
      }
      case "integer":
      case "number":
        return [Number(schema.minimum ?? schema.exclusiveMinimum ?? 0) + (schema.exclusiveMinimum === undefined ? 0 : 1)]
      case "boolean":
        return [true, false]
      case "null":
        return [null]
      case "string": {
        const pattern = typeof schema.pattern === "string" ? new RegExp(schema.pattern, "u") : undefined
        const sample = strings.find((one) => (pattern?.test(one) ?? true) && one.length >= Number(schema.minLength ?? 0) && [...one].length <= Number(schema.maxLength ?? Infinity))
        if (sample === undefined) throw new Error(`no string matches ${JSON.stringify(schema)}`)
        return [sample]
      }
      default:
        // no type: a keyword of its own decides (`not`), or nothing does
        return ["x"]
    }
  }
  return (schema: JO): J[] => build(schema, schema, [schema])
}

/** The wire file, by stem, of a document of examples/core/. */
const coreShape = (name: string): string =>
  name.endsWith(".ndjson") ? "stream-line" : name.startsWith("schema-") ? "catalog" : name.startsWith("input-") ? "cli-input" : "envelope"

/** A document whose parts are changed one at a time. */
type Seed = { readonly path: string; readonly value: J }

/** The documents of the repository and the ones built from the hand-written schemas: the compared ones, and the ones to mutate. */
function gather(hand: Schemas): { compared: Document[]; seeds: Seed[] } {
  const compared: Document[] = []
  const seeds: Seed[] = []
  const add = (path: string, value: J, text = JSON.stringify(value)) => {
    compared.push({ path, text })
    seeds.push({ path, value })
  }
  for (const file of filesBelow("examples", (name) => /\.(nd)?json$/.test(name))) {
    const content = readFileSync(file, "utf8")
    const before = compared.length
    const texts = file.endsWith(".ndjson") ? content.split("\n").filter((line) => line !== "") : [content.trim()]
    for (const text of texts) {
      const value = JSON.parse(text) as J
      // a document of the core is one as it stands, of the shape its file name says (examples/README.md)
      const whole = relative(repo, file).startsWith("examples/core/") ? coreShape(basename(file)) : undefined
      if (whole !== undefined) add(`schema/${whole}.schema.json`, value, text)
      parts(value, (stem, part) => add(`schema/${stem}.schema.json`, part))
    }
    // a file that holds no wire document (a digest vector) is judged whole by every wire file
    if (compared.length === before) for (const text of texts) for (const path of wire) compared.push({ path, text })
  }
  const file = (path: string, source: string) => add(path, readJson(source), readFileSync(source, "utf8").trim())
  file("decisions/decisions.schema.json", join(repo, "decisions", "decisions.json"))
  file("docs/atip.cli.schema.json", join(repo, "docs", "atip.cli.json"))
  const fixtures = join(repo, "scripts", "fixtures", "specs")
  const trees = [repo, ...readdirSync(fixtures).flatMap((name) => [join(fixtures, name), join(fixtures, name, "base")])]
  for (const tree of trees) for (const spec of loadSpecs(dirRoot(tree))) if (spec.problems.length === 0) add("spec/ATIP-0000.header.schema.json", spec.header)
  for (const tree of trees)
    for (const name of dirRoot(tree).list("spec/registries"))
      if (name.endsWith(".json")) file("spec/registries.schema.json", join(tree, "spec", "registries", name))
  // what the repository holds does not reach every part of a schema; no status document is kept in it at all
  // an extension name and a digest are the shapes the repository's documents may not hold
  const strings = new Set(["x", "x-own", "a".repeat(64)])
  const collect = (node: J): void => {
    if (typeof node === "string") strings.add(node)
    else if (Array.isArray(node)) node.forEach(collect)
    else if (isObject(node)) Object.values(node).forEach(collect)
  }
  seeds.forEach((seed) => collect(seed.value))
  const build = builder(new Map([...hand.values()].map((schema) => [String(schema.$id), schema])), [...strings])
  for (const [path, schema] of hand) for (const value of build(schema)) add(path, value)
  return { compared, seeds }
}

/** The members of an object that select a branch of its schema. */
const SELECTORS = ["kind", "valueType", "rule", "ok", "status", "type"]

/** The branch of its schema an object selects. */
const branchOf = (node: JO): string => `{${SELECTORS.filter((name) => name in node).map((name) => `${name}=${JSON.stringify(node[name])?.slice(0, 40)}`).join()}}`

/** A value as its document writes it: these have no JavaScript number of their own. */
const written = (text: string): J => (JSON as unknown as { rawJSON: (text: string) => J }).rawJSON(text)

/**
 * The one-step changes of the seeds: a member dropped or added, a value replaced. Each change is made once for each place
 * of a schema's documents (the path, and the branch each object on it selects): on the shortest accepted seed that has the
 * place, else on the shortest one, because a change to a rejected document seldom changes its verdict.
 */
function mutations(seeds: ReadonlyArray<Seed>, hand: Schemas): Document[] {
  // the member names the schemas declare; any other member name is data, and its place is `*`
  const declared = new Set<string>()
  for (const schema of hand.values())
    walkSchemas(schema, (node) => {
      if (isObject(node.properties)) for (const name of Object.keys(node.properties)) declared.add(name)
    })
  const patterns = readJson(join(repo, "scripts", "regex-cases.json")) as { cases: Array<{ pattern: string; value: string }> }
  const patternStrings = [...new Set(patterns.cases.flatMap(({ pattern, value }) => [pattern, value]))]

  /** A schema object and the file whose `$defs` its `#` refers to. */
  type Applied = readonly [schema: JO, file: JO]
  const byId = new Map([...hand.values()].map((schema) => [String(schema.$id), schema]))
  /** Every schema object that judges a value `schema` judges: itself, and what its references and applicators hold. */
  const applied = (schema: J | undefined, file: JO, out: Applied[] = []): Applied[] => {
    if (!isObject(schema)) return schema === true ? [[{}, file]] : out
    out.push([schema, file])
    if (typeof schema.$ref === "string") {
      const [id = "", fragment = ""] = schema.$ref.split("#")
      const target = id === "" ? file : byId.get(id)!
      applied(fragment === "" ? target : (target.$defs as JO)[fragment.slice("/$defs/".length)], target, out)
    }
    for (const key of ["allOf", "anyOf", "oneOf"]) for (const one of (schema[key] ?? []) as J[]) applied(one, file, out)
    for (const key of ["if", "then", "not"]) applied(schema[key], file, out)
    return out
  }
  /** The schemas of the member or item `key`: none where the schemas say nothing about it. */
  const below = (schemas: ReadonlyArray<Applied>, key: string | number): Applied[] =>
    schemas.flatMap(([schema, file]) => {
      if (typeof key === "number") return applied(schema.items, file)
      const properties = isObject(schema.properties) ? schema.properties : {}
      if (Object.hasOwn(properties, key)) return applied(properties[key], file)
      const selected = Object.entries(isObject(schema.patternProperties) ? schema.patternProperties : {}).filter(([pattern]) => new RegExp(pattern, "u").test(key))
      return selected.length > 0 ? selected.flatMap(([, one]) => applied(one, file)) : applied(isObject(schema.additionalProperties) ? schema.additionalProperties : undefined, file)
    })

  type Visit = (node: J, place: string, plain: string, keys: Array<string | number>) => void
  /**
   * Visits `node` and every member and item of it that `schemas` say something about, each with its place (the path, and
   * the branch each object on it selects) and its plain path.
   */
  const places = (node: J, schemas: ReadonlyArray<Applied>, place: string, plain: string, visit: Visit, keys: Array<string | number> = []) => {
    visit(node, place, plain, keys)
    const into = (member: J, key: string | number, placed: string, segment: string) => {
      const held = below(schemas, key)
      if (held.length > 0) places(member, held, `${placed}${segment}`, `${plain}${segment}`, visit, [...keys, key])
    }
    if (Array.isArray(node)) node.forEach((item, at) => into(item, at, place, "[]"))
    else if (isObject(node)) {
      const branch = branchOf(node)
      for (const [name, member] of Object.entries(node)) into(member, name, `${place}${branch}`, `/${declared.has(name) ? name : "*"}`)
    }
  }
  const whole = new Map([...hand].map(([path, schema]) => [path, applied(schema, schema)]))

  /** `node` with each array cut to the items that hold a place of their own, two at least: a change needs no more. */
  const shortened = (node: J, schemas: ReadonlyArray<Applied>): J => {
    const member = (one: J, key: string | number) => shortened(one, below(schemas, key))
    if (isObject(node)) return Object.fromEntries(Object.entries(node).map(([name, one]) => [name, member(one, name)]))
    if (!Array.isArray(node)) return node
    const items = below(schemas, 0)
    const seen = new Set<string>()
    return node.map(member).filter((item, at) => {
      let adds = false
      places(item, items, "", "", (_node, place) => {
        adds ||= !seen.has(place)
        seen.add(place)
      })
      return at < 2 || adds
    })
  }
  const ordered = seeds
    .map(({ path, value }) => ({ path, value: shortened(value, whole.get(path)!) }))
    .map((seed) => ({ ...seed, valid: decoders.get(seed.path)!(seed.value), size: JSON.stringify(seed.value).length }))
    .sort((a, b) => Number(b.valid) - Number(a.valid) || a.size - b.size)

  // what each place has held anywhere: the members beside one another, and the strings
  const siblings = new Map<string, Map<string, J>>()
  const strings = new Map<string, Set<string>>()
  for (const { path, value } of ordered)
    places(value, whole.get(path)!, path, path, (node, _place, plain) => {
      if (typeof node === "string") strings.set(plain, (strings.get(plain) ?? new Set()).add(node))
      if (isObject(node)) {
        const known = siblings.get(plain) ?? new Map<string, J>()
        siblings.set(plain, known)
        for (const [name, member] of Object.entries(node)) if (declared.has(name) && !known.has(name)) known.set(name, member)
      }
    })

  const made: Document[] = []
  const done = new Set<string>()
  const probed = new Set<string>()
  for (const { path, value, valid } of ordered) {
    const decodes = decoders.get(path)!
    places(value, whole.get(path)!, path, path, (node, place, plain, keys) => {
      /** `value` with `replacement` at this place. */
      const replaced = (replacement: J): J => {
        const set = (at: J, depth: number): J => {
          if (depth === keys.length) return replacement
          const key = keys[depth]!
          if (Array.isArray(at)) return at.with(key as number, set(at[key as number]!, depth + 1))
          return Object.fromEntries(Object.entries(at as JO).map(([name, member]) => [name, name === key ? set(member, depth + 1) : member]))
        }
        return set(value, 0)
      }
      // the branch an object selects tells its changes apart, as it does the places below it
      const own = isObject(node) ? branchOf(node) : ""
      const change = (kind: string, replacement: () => J) => {
        const id = `${place}${own} ${kind}`
        if (done.has(id)) return
        done.add(id)
        made.push({ path, text: JSON.stringify(replaced(replacement())) })
      }
      for (const [kind, other] of [["null", null], ["true", true], ["zero", 0], ["empty string", ""], ["string", "x"], ["empty array", []], ["empty object", {}]] as const) change(kind, () => other as J)
      if (typeof node === "boolean") change("negated", () => !node)
      else if (typeof node === "number") {
        for (const other of [-1, 1, 0.5, -1.5]) change(`number ${other}`, () => other)
        for (const text of ["1e300", "-0", "9007199254740993"]) change(`number ${text}`, () => written(text))
      } else if (typeof node === "string") {
        const long = ["a".repeat(65), "a".repeat(1025), "😀".repeat(64), "😀".repeat(65), "😀".repeat(600), "😀".repeat(1025)]
        const near = [`${node}\n`, ` ${node}`, `-${node}`, node.toUpperCase()]
        for (const [at, other] of [...near, ...long].entries()) change(`string ${at}`, () => other)
        for (const other of [...strings.get(plain)!].slice(0, 16)) change(`held ${other}`, () => other)
        // where a string is constrained (a line break with blanks and marks breaks it), every pattern case is a value
        if (valid && !probed.has(plain) && !decodes(replaced(" \n!")) && decodes(replaced(node))) {
          probed.add(plain)
          for (const other of patternStrings) change(`pattern case ${other}`, () => other)
        }
      } else if (Array.isArray(node)) {
        if (node.length > 0) change("first item twice", () => [...node, node[0]!])
        change("reversed", () => node.toReversed())
        change("zero and negative zero", () => [0, written("-0")])
        change("wrapped", () => [node])
      } else if (isObject(node)) {
        for (const name of Object.keys(node)) change(`without ${declared.has(name) ? name : "*"}`, () => omit(node, [name]))
        for (const name of ["zz", "x-zz", "X-zz", "x-"]) change(`with ${name}`, () => ({ ...node, [name]: 1 }))
        for (const [name, member] of siblings.get(plain)!) if (!(name in node)) change(`with ${name}`, () => ({ ...node, [name]: member }))
      }
    })
  }
  return made
}

/** The documents the check compares, each once: of every schema, or of the one at `only`. */
function documentsOf(hand: Schemas, only?: string): Document[] {
  const { compared, seeds } = gather(hand)
  const wanted = <T extends { readonly path: string }>(all: T[]) => (only === undefined ? all : all.filter((one) => one.path === only))
  const made = [...wanted(compared), ...mutations(wanted(seeds), hand)]
  return [...new Map(made.map((document) => [`${document.path}\n${document.text}`, document])).values()]
}

// ---- the differences in spelling ----

/** One kind of difference between a hand-written file and its generated file, as a person reads it. */
type Kind = { readonly title: string; readonly what: string; readonly reader: string }

const KINDS = {
  anyMember: {
    title: "The value of an extension pattern is written `{}` instead of `true`",
    what: "Where a closed object also takes extension members (`patternProperties`), the hand-written file gives their value the schema `true`. The generated file writes the empty schema `{}`.",
    reader: "Nothing: `{}` and `true` both accept every value.",
  },
  type: {
    title: "A subschema states a type that its surroundings already require",
    what: "A branch of a `oneOf`, a condition (`if`), a consequence (`then`) and the names of a map (`propertyNames`) now say `\"type\"`: `object`, `array` or `string`. The hand-written file leaves it out, because the enclosing schema already requires that type and a member name is always a string.",
    reader: "Each subschema is easier to read by itself. No document changes verdict.",
  },
  not: {
    title: "`not` is written inside `allOf`",
    what: "A branch that forbids a member holds its `not` as the only entry of an `allOf`, and the schema inside the `not` says `\"type\": \"object\"` and lists the forbidden member.",
    reader: "One level more to read. The branch still says that the member must be absent.",
  },
  listed: {
    title: "A required member is also listed under `properties`, with an empty schema",
    what: "Where the hand-written file only names a member under `required`, the generated file also lists it under `properties` as `{}`.",
    reader: "Nothing: `{}` accepts every value, and the member's real shape is still stated where it was.",
  },
  constType: {
    title: "`type` is not written beside `const`",
    what: "A member fixed to one value is written with `const` alone.",
    reader: "Nothing: the value of `const` fixes the type too.",
  },
} satisfies Record<string, Kind>

type Difference = { readonly kind: keyof typeof KINDS; readonly file: string; readonly at: string; readonly hand: J | undefined; readonly generated: J | undefined }

/** The differences of two schemas at `at`. Throws where no kind describes one: a new kind needs a sentence of its own. */
function differences(file: string, hand: J, generated: J, at: string, found: (difference: Difference) => void): void {
  const report = (kind: keyof typeof KINDS, where: string, one: J | undefined, other: J | undefined) => found({ kind, file, at: where, hand: one, generated: other })
  const unknown = (where: string): never => {
    throw new Error(`${file}${where}: a difference no sentence of scripts/schema-parity.ts describes`)
  }
  if (sameJson(hand, generated)) return
  if (hand === true && isObject(generated) && Object.keys(generated).length === 0 && at.includes("/patternProperties/")) return report("anyMember", at, hand, generated)
  if (Array.isArray(hand) && Array.isArray(generated) && hand.length === generated.length) return hand.forEach((item, i) => differences(file, item, generated[i]!, `${at}/${i}`, found))
  if (!isObject(hand) || !isObject(generated)) return unknown(at)
  const moved = hand.not !== undefined && Array.isArray(generated.allOf) && generated.allOf.length === 1 && isObject(generated.allOf[0]) && "not" in generated.allOf[0]
  if (moved) {
    const { not } = (generated.allOf as JO[])[0]!
    report("not", at, { not: hand.not! }, { allOf: generated.allOf! })
    differences(file, hand.not!, not!, `${at}/allOf/0/not`, found)
  }
  for (const key of new Set([...Object.keys(hand), ...Object.keys(generated)])) {
    if (moved && (key === "not" || key === "allOf")) continue
    const where = `${at}/${key}`
    const one = hand[key]
    const other = generated[key]
    if (one !== undefined && other !== undefined) {
      // names listed beside the required ones
      if (key === "properties" && isObject(one) && isObject(other)) {
        for (const name of Object.keys(other))
          if (name in one) differences(file, one[name]!, other[name]!, `${where}/${name}`, found)
          else if (sameJson(other[name], {}) && (generated.required as J[]).includes(name)) report("listed", `${where}/${name}`, undefined, other[name])
          else unknown(`${where}/${name}`)
        for (const name of Object.keys(one)) if (!(name in other)) unknown(`${where}/${name}`)
      } else differences(file, one, other, where, found)
    } else if (key === "type" && one === undefined && (other === "object" || other === "array" || other === "string")) report("type", at, hand, generated)
    else if (key === "type" && other === undefined && "const" in generated) report("constType", at, hand, generated)
    else if (key === "properties" && one === undefined && isObject(other) && Object.entries(other).every(([name, value]) => sameJson(value, {}) && (generated.required as J[]).includes(name))) report("listed", at, hand, generated)
    else unknown(where)
  }
}

/** The text of schema-generated/DIFFERENCES.md. */
function differencesText(hand: Schemas, generated: Schemas): string {
  const found: Difference[] = []
  for (const path of paths) differences(path, hand.get(path)!, generated.get(path)!, "#", (difference) => found.push(difference))
  const identical = paths.filter((path) => !found.some((difference) => difference.file === path))
  const listed = (files: ReadonlyArray<string>) => files.map((file) => `\`${file}\``).join(", ")
  const sections = (Object.keys(KINDS) as Array<keyof typeof KINDS>).flatMap((name) => {
    const all = found.filter((difference) => difference.kind === name)
    // the shortest example is the plainest
    const [example] = all.toSorted((a, b) => JSON.stringify([a.hand, a.generated]).length - JSON.stringify([b.hand, b.generated]).length)
    if (example === undefined) return []
    const kind = KINDS[name]
    // the titles and descriptions are the same on both sides and would hide the difference
    const show = (value: J | undefined) => (value === undefined ? "nothing" : `\`${JSON.stringify(isObject(value) ? omit(value, ["title", "description"]) : value)}\``)
    return [
      `## ${kind.title}`,
      "",
      kind.what,
      "",
      `What it means for a reader: ${kind.reader}`,
      "",
      `Files: ${listed([...new Set(all.map((difference) => difference.file))])}.`,
      "",
      `Example, \`${example.file}\` at \`${example.at}\`: the hand-written file has ${show(example.hand)}; the generated file has ${show(example.generated)}.`,
      "",
    ]
  })
  return [
    "# How the generated schemas differ from the hand-written ones",
    "",
    "Written by `bun run scripts/schema-parity.ts --write-differences`.",
    "",
    "The generated files in this directory are to replace the hand-written ones. No document gets another verdict from them: `scripts/schema-parity.ts` and `crates/atip/tests/schema_parity.rs` check that. The `$id`, the `$schema`, the definition names, the titles and the descriptions are the same. What differs is how some things are spelled.",
    "",
    `Apart from layout, these files are identical: ${listed(identical)}.`,
    "",
    "## Layout",
    "",
    "The generated files put every member on a line of its own, where the hand-written files often write a short object or list on one line, and some schema objects list their keywords in another order (`title`, `description`, `$ref`, `type`, `required` and `properties` come first).",
    "",
    "What it means for a reader: the files are longer, and a line comparison of the two shows far more changes than there are.",
    "",
    'Files: all fifteen. Example, `schema/warning-entry.schema.json`: the hand-written file has `"required": ["code", "meaning", "fix"]` on one line; the generated file gives each of the three names a line.',
    "",
    ...sections,
  ].join("\n")
}

// ---- the runs ----

function compare(hand: Schemas, generated: Schemas, compared: ReadonlyArray<Document>): Report & { components: number } {
  const bundling = componentProblems(hand, generated)
  const report = verdicts(hand, generated, compared)
  return { problems: [...namesAndRefs(hand, generated), ...bundling.problems, ...report.problems], counts: report.counts, components: bundling.count }
}

function selfTest(hand: Schemas, generated: Schemas): number {
  const path = "schema/warning-entry.schema.json"
  const compared = documentsOf(hand, path)
  const doctored = (change: (schema: JO) => JO) => new Map([...generated, [path, change(generated.get(path)!)]])
  let failed = 0
  for (const [name, schemas, expected] of [
    ["the files as they are pass", generated, undefined],
    ["a required member removed is reported with the documents now accepted", doctored((schema) => ({ ...schema, required: (schema.required as string[]).filter((member) => member !== "meaning") })), `${path}: in the zod reading the hand-written file rejects and the generated file accepts`],
    ["another $id is reported", doctored((schema) => ({ ...schema, $id: "https://example.com/other.schema.json" })), `${path}: $id is https://example.com/other.schema.json`],
  ] as const) {
    const { problems } = compare(hand, schemas, compared)
    const holds = expected === undefined ? problems.length === 0 : problems.some((problem) => problem.startsWith(expected))
    if (holds) console.log(`ok    ${name}`)
    else {
      failed++
      console.log(`FAIL  ${name}: ${JSON.stringify(problems)}`)
    }
  }
  return failed
}

function main(): void {
  const [mode, ...more] = process.argv.slice(2)
  if (more.length > 0 || (mode !== undefined && mode !== "--self-test" && mode !== "--write-differences")) {
    console.error("Usage: bun run scripts/schema-parity.ts [--self-test | --write-differences]")
    process.exit(2)
  }
  const hand = load("")
  const generated = load(OUTPUT)
  if (mode === "--self-test") process.exit(selfTest(hand, generated) === 0 ? 0 : 1)
  if (mode === "--write-differences") {
    writeFileSync(join(repo, DIFFERENCES), differencesText(hand, generated))
    console.log(`wrote ${DIFFERENCES}`)
    return
  }
  const compared = documentsOf(hand)
  mkdirSync(join(DOCUMENTS, ".."), { recursive: true })
  writeFileSync(DOCUMENTS, `${compared.length}\n${compared.map(({ path, text }) => `${JSON.stringify({ schema: path, text })}\n`).join("")}`)
  const { problems, counts, components: derived } = compare(hand, generated, compared)
  for (const path of paths) {
    const count = counts.get(path) ?? { compared: 0, accepted: 0 }
    console.log(`${problems.some((problem) => problem.startsWith(`${path}:`)) ? "FAIL" : "ok  "}  ${path}: ${count.compared} documents, ${count.accepted} of them accepted`)
  }
  for (const problem of problems) console.log(`FAIL  ${problem}`)
  console.log(`${compared.length} documents, ${derived} components of the OpenAPI bundling, ${problems.length} problems`)
  if (problems.length > 0) process.exit(1)
}

main()
