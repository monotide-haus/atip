// Validates every example in examples/ against the atip/2 JSON Schemas in schema/ and against the rules JSON Schema
// cannot express (the core rules, the bindings' tables and the derived surfaces). Run through scripts/validate.sh. A
// non-normative tool that tests documents against the spec; it is not the definition of conformance.
//
//   examples/core/*          the documents of the core: `schema` answers (the reference catalog of the tool `acme`),
//                              envelopes, streams and input documents
//   examples/cli|http|mcp/*  recorded exchanges of one binding, in the form examples/README.md defines
//   <dir>/invalid/*          must be rejected, each by one broken rule: `<dir>/invalid/EXPECTED.tsv` names it
//
// Which checks apply follows the file name in core/: `schema-<kind>-<tool>[.<operation>]…` a `schema` answer,
// `input-<tool>.<operation>.…` an input document, `stream-*.ndjson` a stream, anything else an envelope.
//
// Every problem the checks report is `<rule id>: <text>`. A rule id is a stable name of a rule (`id.dot-segment`,
// `http.status.verdict`), defined once, next to the check that reports it, with `rule(…)`; the text may change. An example
// of `invalid/` passes when its FIRST problem has the rule id the manifest `EXPECTED.tsv` gives for its file and no
// other rule id appears among its problems (a file may list extra ids, with a reason, in a third column).
//
// Every document is read through zod, as `z.fromJSONSchema` reads the schemas of schema/ with their cross-file `$ref`s
// bundled (scripts/zod-reading.ts puts each schema into a form zod reads as the draft does), then through the semantic
// rules. The schemas stay in the zod-readable subset (no if/then/else, unevaluated*, dependent*).
import { z } from "zod"
import { createHash } from "node:crypto"
import { existsSync, readFileSync, readdirSync } from "node:fs"
import { join, relative } from "node:path"
import { asList, bundle, clone, compile, isObject, isStr, type J, type JO, omit, REF, type SchemaNode, walkSchemas } from "./zod-reading.ts"

const repo = process.argv[2]
const same = (a: unknown, b: unknown): boolean => canonical(a) === canonical(b)
/** JSON with the members of every object in key order: equality of documents is independent of member order. */
function canonical(v: unknown): string {
  if (Array.isArray(v)) return `[${v.map(canonical).join(",")}]`
  if (isObject(v)) return `{${Object.keys(v).sort().map((k) => `${JSON.stringify(k)}:${canonical(v[k])}`).join(",")}}`
  return JSON.stringify(v)
}
const readJson = (path: string): J => JSON.parse(readFileSync(path, "utf8")) as J
/** The member `key` of `o` when `o` is an object, else undefined: reads a value narrowed by nothing yet without a cast. */
const prop = (o: J | undefined, key: string): J | undefined => (isObject(o) ? o[key] : undefined)
/** The members of `v` that are objects (a list of operation entries, of arguments, of steps). */
const objects = (v: J | undefined): JO[] => asList(v).filter(isObject)

// ---- rule ids ----
/** Every rule id the checks define: an `EXPECTED.tsv` names only these. */
const ALL_RULES = new Set<string>()
/** Defines a rule id (lower-case words joined by `.` and `-`) and returns it. */
const rule = (id: string): string => {
  if (!/^[a-z0-9]+(?:[.-][a-z0-9]+)*$/.test(id)) throw new Error(`rule id ${id} is not lower-case words joined by . and -`)
  ALL_RULES.add(id)
  return id
}
/** A problem: the rule id, then the text. */
const bad = (id: string, text: string): string => `${id}: ${text}`
const ruleOf = (problem: string): string => problem.slice(0, problem.indexOf(": "))

// ---- the contract schemas, bundled and read with zod ----
const SCHEMA_DIR = join(repo, "schema")
const ID_BASE = "https://atip.chorok.dev/2/"
const FORBIDDEN = ["if", "then", "else", "unevaluatedProperties", "unevaluatedItems", "dependentRequired", "dependentSchemas", "dependencies"]

const loaded = new Map<string, { stem: string; doc: JO }>()
const contractProblems: string[] = []
for (const file of readdirSync(SCHEMA_DIR).filter((f) => f.endsWith(".schema.json")).sort()) {
  const doc = readJson(join(SCHEMA_DIR, file)) as JO
  const stem = file.replace(/\.schema\.json$/, "")
  if (doc.$id !== `${ID_BASE}${file}`) contractProblems.push(`${file}: $id is ${String(doc.$id)}, expected ${ID_BASE}${file}`)
  if (doc.$schema !== "https://json-schema.org/draft/2020-12/schema") contractProblems.push(`${file}: $schema is not draft 2020-12`)
  loaded.set(file, { stem, doc })
}
for (const { stem, doc } of loaded.values())
  walkSchemas(doc, (node, path) => {
    for (const key of FORBIDDEN) if (key in node) contractProblems.push(`${stem} ${path}: ${key} is outside the subset zod reads`)
  })
const bundled = bundle(new Map([...loaded.values()].map((l) => [l.stem, l.doc])), (line) => contractProblems.push(line))


const contract = new Map<string, z.ZodType>()
/** The zod shape of a contract schema file, `<stem>` or `<stem>#<def>` (`envelope#success`). */
function shape(name: string): z.ZodType {
  const hit = contract.get(name)
  if (hit) return hit
  const [stem, def] = name.split("#")
  const ref = def === undefined ? stem : `${stem}__${def}`
  if (!Object.hasOwn(bundled, ref)) throw new Error(`no contract schema ${name}`)
  const made = compile({ $ref: `#/$defs/${ref}` }, bundled)
  contract.set(name, made)
  return made
}

type Issue = { at: string; message: string; code: string }
const pointerOf = (path: PropertyKey[]) => path.map((p) => `/${String(p).replaceAll("~", "~0").replaceAll("/", "~1")}`).join("")
/** The issues of a zod error, the deepest pointers first (under a union the shallow ones only say that no branch matched). */
function issuesOf(error: z.ZodError): Issue[] {
  return error.issues
    .map((issue) => ({ at: pointerOf(issue.path), message: issue.message, code: String(issue.code) }))
    .toSorted((a, b) => b.at.split("/").length - a.at.split("/").length)
}
/** A zod schema's problems for a value it rejected, two at most. */
function problemsOf(error: z.ZodError): string {
  return issuesOf(error).slice(0, 2).map((p) => `${p.at || "/"} ${p.message}`).join("; ")
}
/** Why `schema` rejects `value`, or undefined when it accepts it. */
function rejection(schema: z.ZodType, value: unknown): string | undefined {
  const result = schema.safeParse(value)
  return result.success ? undefined : problemsOf(result.error)
}
/** The deepest issue of a rejection, for a rule id of its own. */
function firstIssue(schema: z.ZodType, value: unknown): { text: string; issue: Issue } | undefined {
  const result = schema.safeParse(value)
  if (result.success) return undefined
  return { text: problemsOf(result.error), issue: issuesOf(result.error)[0] }
}

// ---- the rules of the core: codes, conditions, the reserved arguments ----
type Code = { condition?: string; refused: boolean; retryable: boolean; verdict?: boolean }
/** The core codes (ATIP-0002 4): the only names outside the `<SUBJECT>_<CONDITION>` grammar are `INTERNAL` and `UNVERIFIABLE`. */
const CORE_CODES: Record<string, Code> = {
  INPUT_INVALID: { condition: "INVALID", refused: true, retryable: false },
  INPUT_CONFLICT: { condition: "CONFLICT", refused: true, retryable: false },
  INPUT_TOO_LARGE: { condition: "TOO_LARGE", refused: true, retryable: false },
  OPERATION_NOT_FOUND: { condition: "NOT_FOUND", refused: true, retryable: false },
  OPERATION_REQUIRED: { condition: "REQUIRED", refused: true, retryable: false },
  AUTHENTICATION_REQUIRED: { condition: "REQUIRED", refused: true, retryable: false },
  PLAN_STALE: { condition: "STALE", refused: true, retryable: false },
  CURSOR_INVALID: { condition: "INVALID", refused: true, retryable: false },
  IDEMPOTENCY_KEY_CONFLICT: { condition: "CONFLICT", refused: true, retryable: false },
  BATCH_INCOMPLETE: { condition: "INCOMPLETE", refused: false, retryable: false },
  INTERNAL: { refused: false, retryable: false },
  UNVERIFIABLE: { refused: false, retryable: false, verdict: true },
}
/** The code names of atip/1 that atip/2 no longer has: a tool that uses one is refused, never an alias. */
const RETIRED_CODES = ["USAGE", "UNKNOWN_COMMAND", "COMMAND_REQUIRED", "OPERATION_REUSED"]
const CONDITIONS = ["INVALID", "REQUIRED", "NOT_FOUND", "EXISTS", "CONFLICT", "STALE", "EXPIRED", "DENIED", "UNSUPPORTED", "TOO_LARGE", "LIMITED", "CORRUPT", "UNAVAILABLE", "FAILED", "INCOMPLETE", "TIMEOUT"]
const CODE_GRAMMAR = new RegExp(`^[A-Z][A-Z0-9]*(_[A-Z0-9]+)*_(${CONDITIONS.join("|")})$`)
const NOT_REFUSALS = ["FAILED", "INCOMPLETE", "TIMEOUT"]
/** Fixed retryability of a condition; a `FAILED`, `INCOMPLETE` or `TIMEOUT` code may be registered either way (ATIP-0002 2.3). */
const CONDITION_RETRYABLE = ["UNAVAILABLE", "TIMEOUT", "LIMITED"]
const conditionOf = (code: string): string | undefined => CORE_CODES[code]?.condition ?? CODE_GRAMMAR.exec(code)?.[2]
const isRefusalCode = (code: string): boolean | undefined => {
  if (CORE_CODES[code]) return CORE_CODES[code].refused
  const condition = conditionOf(code)
  return condition === undefined ? undefined : !NOT_REFUSALS.includes(condition)
}
const SAFE = 9007199254740991
const ID_PATTERN = "^[A-Za-z0-9._~:@-]+$"
const KEY_PATTERN = "^[!-~]{1,255}$"

type Reserved = { valueType: string; repeatable?: boolean; domain?: JO; control: boolean; code?: string }
/** The reserved arguments (ATIP-0019 4.1): their shapes are fixed. The six `control` arguments select a view or authorise an act. */
const RESERVED: Record<string, Reserved> = {
  id: { valueType: "string", domain: { pattern: ID_PATTERN }, control: false },
  parent: { valueType: "string", domain: { pattern: ID_PATTERN }, control: false },
  where: { valueType: "json", control: false },
  sort: { valueType: "string", repeatable: true, control: false },
  include: { valueType: "json", control: false },
  commit: { valueType: "boolean", control: true, code: "PLAN_STALE" },
  planDigest: { valueType: "string", control: true, code: "PLAN_STALE" },
  limit: { valueType: "integer", domain: { minimum: 1 }, control: true },
  cursor: { valueType: "string", control: true, code: "CURSOR_INVALID" },
  all: { valueType: "boolean", control: true },
  fields: { valueType: "string", repeatable: true, control: true },
  dryRun: { valueType: "boolean", control: false },
  idempotencyKey: { valueType: "string", domain: { pattern: KEY_PATTERN }, control: false, code: "IDEMPOTENCY_KEY_CONFLICT" },
  wait: { valueType: "boolean", control: false },
  timeout: { valueType: "string", control: false },
}
const CONTROL = Object.keys(RESERVED).filter((n) => RESERVED[n].control)
const FORBIDDEN_NAMES = ["json", "input", "help", "version"]
/** Core codes every `errors` answer holds; the codes of a feature an operation offers are added by `requiredCodes`. */
const ALWAYS_CODES = ["INPUT_INVALID", "INPUT_TOO_LARGE", "OPERATION_NOT_FOUND", "OPERATION_REQUIRED", "AUTHENTICATION_REQUIRED", "INTERNAL"]
const STANDARD_VERBS = ["list", "get", "create", "update", "delete"]
const QUERY_OPERATORS = ["$eq", "$ne", "$lt", "$lte", "$gt", "$gte", "$in", "$nin", "$exists", "$contains", "$startsWith"]
const LOGICAL_OPERATORS = ["$and", "$or", "$not"]
/** The operation id grammar (ATIP-0018 1.1): `[collection "."] verb`, at most 64 characters. */
const WORD = "[a-z][a-z0-9]*(?:-[a-z0-9]+)*"
const OPERATION_ID = new RegExp(`^(?:(${WORD})\\.)?(${WORD})$`)
const splitId = (id: string): { collection?: string; verb: string } => {
  const m = OPERATION_ID.exec(id)
  return m ? { collection: m[1], verb: m[2] } : { verb: id }
}

// ---- JSON helpers ----
/** Whether a document's text holds no white space outside strings (every document is compact). */
function isCompact(text: string): boolean {
  let inString = false
  for (let i = 0; i < text.length; i++) {
    const c = text[i]
    if (inString) {
      if (c === "\\") i++
      else if (c === '"') inString = false
    } else if (c === '"') inString = true
    else if (c === " " || c === "\n" || c === "\t" || c === "\r") return false
  }
  return true
}
const unescapePointer = (token: string) => token.replaceAll("~1", "/").replaceAll("~0", "~")
const escapePointer = (token: string) => token.replaceAll("~", "~0").replaceAll("/", "~1")
const pointerTokens = (pointer: string): string[] => (pointer === "" ? [] : pointer.slice(1).split("/").map(unescapePointer))
/** The value an RFC 6901 pointer names in `doc`, and whether there is one. */
function pointerGet(doc: J, pointer: string): { found: boolean; value?: J } {
  let cur: J = doc
  for (const token of pointerTokens(pointer)) {
    if (Array.isArray(cur) && /^(0|[1-9][0-9]*)$/.test(token) && Number(token) < cur.length) cur = cur[Number(token)]
    else if (isObject(cur) && Object.hasOwn(cur, token)) cur = cur[token]
    else return { found: false }
  }
  return { found: true, value: cur }
}
type Segment = { key: string; array: boolean; bracket: boolean }
/** A field path (ATIP-0029 1) as segments: the member and whether it is followed by `[]`. */
function parsePath(path: string): Segment[] | undefined {
  const out: Segment[] = []
  let i = 0
  while (i < path.length) {
    let key: string
    let bracket = false
    if (path[i] === "[") {
      const m = /^\["((?:[^"\\\u0000]|\\["\\])*)"\]/.exec(path.slice(i))
      if (!m) return undefined
      key = m[1].replace(/\\(["\\])/g, "$1")
      bracket = true
      i += m[0].length
    } else {
      const m = /^\.?([A-Za-z_][A-Za-z0-9_]*)/.exec(path.slice(i))
      if (!m || (m[0].startsWith(".") === (out.length === 0))) return undefined
      key = m[1]
      i += m[0].length
    }
    const array = path.startsWith("[]", i)
    if (array) i += 2
    out.push({ key, array, bracket })
  }
  return out
}
/** A path as text: the inverse of `parsePath`. */
const spell = (segs: Segment[]): string =>
  segs.map((s, i) => `${s.bracket ? `["${s.key.replace(/(["\\])/g, "\\$1")}"]` : `${i === 0 ? "" : "."}${s.key}`}${s.array ? "[]" : ""}`).join("")

// ---- the catalog ----
type Catalog = {
  tool: string
  toolVersion: string
  binding: string
  level: string
  stdio: boolean
  tree: JO
  collections: Map<string, JO>
  ops: Map<string, JO>
  schemas: Map<string, JO>
  errors: JO[]
  warnings: JO[]
  /** The ids `skills.list` lists, which the `guides` of a collection are held to; empty where they are not known. */
  guides: string[]
}
/** The operations of the tree in its order. */
const opIds = (cat: Catalog) => objects(cat.tree.operations).map((e) => String(e.operation))
const argType = (a: JO) => (isStr(a.valueType) ? a.valueType : "string")
const argRepeatable = (a: JO) => a.repeatable === true
/** The `--help` placeholder of an argument: its `cli.valueName`, absent when it is the name in UPPER_SNAKE_CASE (ATIP-0033 3.1 and 5.2 rule 4). */
const valueName = (a: JO): string => (isObject(a.cli) && isStr((a.cli as JO).valueName) ? ((a.cli as JO).valueName as string) : String(a.name).replace(/[A-Z]/g, (c) => `_${c}`).toUpperCase())
/**
 * What an operation's own argument means for ATIP-0027 1.3: its value type (a `cli.count` integer is a kind of its own), whether its name holds one
 * meaning tool-wide (a `boolean` or `cli.count` argument), its collection (none for a root operation) and its value name.
 */
type Meaning = { name: string; kind: string; toolWide: boolean; collection: string | undefined; valueName: string; operation: string }
const meaningOf = (a: JO, collection: string | undefined, operation: string): Meaning => {
  const count = isObject(a.cli) && (a.cli as JO).count === true
  return { name: String(a.name), kind: count ? `${argType(a)} with cli.count` : argType(a), toolWide: argType(a) === "boolean" || count, collection, valueName: valueName(a), operation }
}
/**
 * Whether two arguments of one name mean different things where ATIP-0027 1.3 lets the name hold one meaning only: tool-wide when either is a `boolean`
 * or `cli.count` argument, within a collection (or across root operations) otherwise, and on the CLI across collections when they show the same value name.
 */
const clashes = (a: Meaning, b: Meaning, cli: boolean) =>
  a.name === b.name && a.kind !== b.kind && (a.toolWide || b.toolWide || a.collection === b.collection || (cli && a.valueName === b.valueName))
/**
 * What an operation's own definition of a shared argument changes that ATIP-0027 1.3 fixes (ATIP-0019 5.1 lets it change `required`, `default`, the
 * `cli` member and an enum to a subset of the shared one): the value type, `repeatable`, the `domain`, `cli.valueName` (the same name with another
 * value name is another meaning; an absent one is the default) and, of an enum, a value the shared enum does not list. `help` is restated and not compared.
 */
function sharedDifferences(own: JO, shared: JO): string[] {
  const out: string[] = []
  if (argType(own) !== argType(shared)) out.push(`is ${argType(own)} here and ${argType(shared)} as the shared argument of the tree`)
  else if (argType(own) === "enum") {
    const held = asList(shared.possibleValues)
    if (asList(own.possibleValues).some((v) => !held.includes(v))) out.push("lists values the shared enum of the tree does not")
  }
  // the placeholder a document omits when it is the name in UPPER_SNAKE_CASE (ATIP-0033 3.1 and 5.2 rule 4), so an absent one is that name
  const pairs: Array<[string, J, J]> = [
    ["repeatable", argRepeatable(own), argRepeatable(shared)],
    ["domain", (own.domain ?? null) as J, (shared.domain ?? null) as J],
    ["cli.valueName", valueName(own), valueName(shared)],
  ]
  for (const [name, here, there] of pairs) if (!same(here, there)) out.push(`has ${name} ${JSON.stringify(here)} here and ${JSON.stringify(there)} as the shared argument of the tree`)
  return out
}
const nameOfRef = (ref: string) => ref.replace("#/schemas/", "")

/** The collection an operation belongs to, as the tree declares it. */
const collectionOf = (cat: Catalog, id: string): JO | undefined => {
  const name = splitId(id).collection
  return name === undefined ? undefined : cat.collections.get(name)
}
/** Whether an operation acts on one item of a non-singleton collection: `get`, `update`, `delete`, or an action with `on: "item"` (ATIP-0018 1.5). */
function isItemOperation(cat: Catalog, op: JO): boolean {
  const collection = collectionOf(cat, String(op.operation))
  if (!collection || collection.singleton === true) return false
  const verb = splitId(String(op.operation)).verb
  return ["get", "update", "delete"].includes(verb) || op.on === "item"
}
const queryOf = (cat: Catalog, op: JO): JO | undefined => {
  const q = collectionOf(cat, String(op.operation))?.query
  return isObject(q) ? q : undefined
}

/** The argument object a reserved argument listed by name stands for in the context of an operation (ATIP-0019 5.1). */
function reservedArgument(name: string, cat?: Catalog, op?: JO): JO {
  const r = RESERVED[name]
  const arg: JO = { name, valueType: r.valueType }
  if (r.repeatable) arg.repeatable = true
  if (r.domain) arg.domain = r.domain
  if (cat && op) {
    const item = isItemOperation(cat, op)
    if (name === "id" && item) arg.required = true
    if (name === "parent") arg.required = true
    if (cat.binding === "cli" && name === "id" && item) arg.cli = { position: 0 }
    if (cat.binding === "cli" && name === "sort") arg.cli = { commaList: true }
  }
  return arg
}

/** An operation's full argument set (ATIP-0022 7): its own objects, the shared and reserved ones it names, and `fields` when an output declares it. */
function fullArguments(op: JO, cat: Pick<Catalog, "tree" | "collections" | "binding" | "ops">): JO[] {
  const shared = new Map(asList(cat.tree.arguments).map((a) => [String(prop(a, "name")), a as JO]))
  const out: JO[] = []
  for (const a of asList(op.arguments)) {
    if (isObject(a)) out.push(a)
    else if (isStr(a)) {
      const found = shared.get(a)
      if (found) out.push(found)
      else if (RESERVED[a]) out.push(reservedArgument(a, cat as Catalog, op))
    }
  }
  if (asList(op.outputs).some((o) => isObject(o) && o.fields !== undefined) && !out.some((a) => a.name === "fields")) out.push(reservedArgument("fields"))
  return out
}

/** The schema of one argument's value: its value type, `possibleValues` and `domain` (ATIP-0019 3.1). */
function valueSchema(a: JO): JO {
  const type = argType(a)
  const domain = isObject(a.domain) ? a.domain : {}
  let base: JO
  if (type === "boolean") base = { type: "boolean" }
  else if (type === "integer") {
    base = { type: "integer" }
    if (domain.minimum === undefined && domain.exclusiveMinimum === undefined) base.minimum = -SAFE
    if (domain.maximum === undefined && domain.exclusiveMaximum === undefined) base.maximum = SAFE
  } else if (type === "number") base = { type: "number" }
  else if (type === "enum") base = { type: "string", enum: a.possibleValues ?? [] }
  else if (type === "json") base = { type: ["string", "number", "boolean", "object", "array"] }
  else base = { type: "string" }
  return { ...base, ...domain }
}
/** The `Input` schema an operation's argument set derives (ATIP-0019 3.1); `query` is its collection's registry. */
function deriveInput(args: JO[], query?: JO): JO {
  const properties: JO = {}
  const required: string[] = []
  for (const a of args) {
    const name = String(a.name)
    let prop: JO
    if (name === "where") prop = { $ref: "#/schemas/Where" }
    else if (name === "include") prop = { $ref: "#/schemas/Include" }
    else {
      const element = valueSchema(a)
      if (name === "limit" && query && isObject(query.limits)) element.maximum = query.limits.maxLimit
      prop = element
      if (argRepeatable(a)) {
        prop = { type: "array", items: element }
        if (a.required === true) prop.minItems = 1
      }
    }
    if (isStr(a.help) && name !== "where" && name !== "include") prop.description = a.help
    if (a.default !== undefined) prop.default = a.default
    properties[name] = prop
    if (a.required === true) required.push(name)
  }
  const input: JO = { type: "object", additionalProperties: false, properties }
  if (required.length) input.required = required
  return input
}

// ---- the layered `Where` and `Include` schemas (ATIP-0031 6 and ATIP-0032 3) ----
/** The schema of one scalar value of a queryable field. */
const scalarSchema = (f: JO): JO => valueSchema({ ...f, repeatable: false, required: false })
/** One operator's operand (ATIP-0031 2 rule 3). */
function operandSchema(op: string, f: JO, scalar: JO, limits: JO): JO {
  if (op === "$in" || op === "$nin") return { type: "array", items: scalar, minItems: 1, maxItems: limits.listItems, uniqueItems: true }
  if (op === "$exists") return { type: "boolean" }
  if (op === "$contains") return f.repeatable === true ? scalar : { type: "string", minLength: 1 }
  if (op === "$startsWith") return { type: "string", minLength: 1 }
  return scalar
}
/** `WhereField<k>`: the condition of one field, an `anyOf` of the bare scalar (when `$eq` is allowed) and a closed object of its operators. */
function fieldCondition(f: JO, limits: JO): JO {
  const scalar = scalarSchema(f)
  const operators = asList(f.operators).map(String)
  const properties: JO = {}
  for (const op of operators) properties[op] = operandSchema(op, f, scalar, limits)
  const object: JO = { type: "object", minProperties: 1, additionalProperties: false, properties }
  return operators.includes("$eq") ? { anyOf: [scalar, object] } : object
}
/** The field conditions and the levels `0..depth` of one registry, under the names `field(k)` and `level(d)`. */
function whereLayers(query: JO, field: (k: number) => string, level: (d: number) => string): JO {
  const limits = query.limits as JO
  const out: JO = {}
  const fields = asList(query.fields) as JO[]
  const base: JO = {}
  fields.forEach((f, k) => {
    out[field(k)] = fieldCondition(f, limits)
    base[String(f.name)] = { $ref: `#/schemas/${field(k)}` }
  })
  const depth = Number(limits.depth)
  // every level below the root refuses an empty object (ATIP-0031 3 rule 5); the root level, the only one `Where` references, takes `{}` (ATIP-0031 3 rule 4)
  const closed = (d: number): JO => (d < depth ? { type: "object", minProperties: 1, additionalProperties: false } : { type: "object", additionalProperties: false })
  out[level(0)] = { ...closed(0), properties: { ...base } }
  for (let d = 1; d <= depth; d++)
    out[level(d)] = {
      ...closed(d),
      properties: {
        ...base,
        $and: { type: "array", minItems: 1, maxItems: limits.listItems, items: { $ref: `#/schemas/${level(d - 1)}` } },
        $or: { type: "array", minItems: 1, maxItems: limits.listItems, items: { $ref: `#/schemas/${level(d - 1)}` } },
        $not: { $ref: `#/schemas/${level(d - 1)}` },
      },
    }
  return out
}
/** The `Where*` and `Include` schemas a collection's `query` registry derives; `names` selects the ones an operation reaches. */
function deriveQuerySchemas(cat: Catalog, query: JO, want: { where: boolean; include: boolean }): JO {
  const fieldsProperty = prop(deriveInput([reservedArgument("fields")]).properties, "fields")
  const fieldsOption = isObject(fieldsProperty) ? fieldsProperty : {}
  const out: JO = {}
  const depth = Number(prop(query.limits, "depth"))
  if (want.where) {
    Object.assign(out, whereLayers(query, (k) => `WhereField${k}`, (d) => `Where${d}`))
    out.Where = { $ref: `#/schemas/Where${depth}` }
  }
  if (want.include) {
    const properties: JO = {}
    asList(query.relations).forEach((r, m) => {
      const rel = r as JO
      const target = cat.collections.get(String(rel.collection))
      const options: JO = { fields: clone(fieldsOption) }
      if (rel.many === true) {
        const limit: JO = { type: "integer", minimum: 1 }
        if (rel.maxLimit !== undefined) limit.maximum = rel.maxLimit
        if (rel.defaultLimit !== undefined) limit.default = rel.defaultLimit
        options.limit = limit
        const tq = target?.query
        if (isObject(tq)) {
          Object.assign(out, whereLayers(tq, (k) => `WhereRelation${m}Field${k}`, (d) => `WhereRelation${m}Level${d}`))
          options.where = { $ref: `#/schemas/WhereRelation${m}Level${Number(prop(tq.limits, "depth"))}` }
        }
      }
      properties[String(rel.name)] = { type: "object", additionalProperties: false, properties: options }
    })
    out.Include = { type: "object", additionalProperties: false, properties }
  }
  return out
}
/** What an operation's `schemas` answer holds besides its outputs: the derived `Input` and the query layers it reaches. */
function deriveOperationSchemas(cat: Catalog, op: JO): JO {
  const args = fullArguments(op, cat)
  const query = queryOf(cat, op)
  const names = args.map((a) => String(a.name))
  const out: JO = {}
  if (query) Object.assign(out, deriveQuerySchemas(cat, query, { where: names.includes("where"), include: names.includes("include") }))
  out.Input = deriveInput(args, query)
  return out
}

/** Every `#/schemas/<Name>` a schema names, in schema positions. */
function schemaRefs(schema: J): string[] {
  const names: string[] = []
  walkSchemas(schema, (node) => {
    const m = typeof node.$ref === "string" ? /^#\/schemas\/([^/]+)$/.exec(node.$ref) : null
    if (m) names.push(m[1])
  })
  return names
}
/** The schemas reached from `roots` through `#/schemas/` refs. */
function reach(schemas: JO, roots: string[]): Set<string> {
  const seen = new Set<string>()
  const todo = [...roots]
  while (todo.length) {
    const name = todo.pop() as string
    if (seen.has(name) || !Object.hasOwn(schemas, name)) continue
    seen.add(name)
    todo.push(...schemaRefs(schemas[name]))
  }
  return seen
}
const outputRefs = (op: JO): string[] =>
  asList(op.outputs).flatMap((o) => (isObject(o) ? [o.schemaRef, o.eventRef] : [])).filter(isStr).map(nameOfRef)
const dataRefs = (op: JO): string[] =>
  asList(op.outputs)
    .filter((o): o is JO => isObject(o) && o.batch !== true && o.kind !== "artifact")
    .map((o) => nameOfRef(String(o.schemaRef)))

/** The operation document after `cli` and the batch and artifact members are left out (a catalog served by HTTP or MCP). */
function projectOperation(op: JO): JO {
  const out = clone(op)
  out.arguments = asList(out.arguments).map((a) => (isObject(a) ? omit(a, ["cli"]) : a))
  out.input = omit(out.input as JO, ["batch", "maxItems"])
  if (isObject(out.planMemory)) out.planMemory = omit(out.planMemory, ["directory"])
  out.outputs = asList(out.outputs).filter((o) => isObject(o) && o.batch !== true && o.kind !== "artifact")
  return out
}
const remembersPlans = (cat: Catalog): boolean => [...cat.ops.values()].some((op) => isObject(op.planMemory))
const LIST_BOUNDS = ["minItems", "maxItems"]
/** Whether a domain states how many entries a list takes (`minItems`, `maxItems`, ATIP-0020 2), at any depth. */
const boundsAList = (domain: J | undefined): boolean =>
  isObject(domain) &&
  (LIST_BOUNDS.some((keyword) => domain[keyword] !== undefined) || (isObject(domain.properties) && Object.values(domain.properties).some(boundsAList)) || boundsAList(domain.items) || boundsAList(domain.additionalProperties))
/** What only a tool of the minor `2.1` may declare: a remembered plan, `tree.groups`, the `guides` of a collection, a domain that bounds a list, or `defaultLimit` on a relation. */
const declares21 = (cat: Catalog): boolean =>
  remembersPlans(cat) ||
  cat.tree.groups !== undefined ||
  [...cat.collections.values()].some(
    (c) => c.guides !== undefined || (isObject(c.query) && asList(c.query.relations).some((r) => isObject(r) && r.defaultLimit !== undefined)),
  ) ||
  [cat.tree, ...cat.ops.values()].some((document) => objects(document.arguments).some((argument) => boundsAList(argument.domain)))
/** The contract minor a catalog's tool declares (ATIP-0004 2.4): `2.1` where it declares what only that minor may (`declares21`) or the registry holds a `TIMEOUT` code (ATIP-0014 3). */
const minorOf = (cat: Catalog): string => (declares21(cat) || cat.errors.some((e) => conditionOf(String(e.code)) === "TIMEOUT") ? "2.1" : "2.0")
/** The HTTP status of a `TIMEOUT` failure of a tool that declares `minor` (ATIP-0014 Table T3). */
const timeoutStatus = (minor: string): number => (minor === "2.0" ? 504 : 503)
const hasPathArgument = (cat: Catalog, op: JO) => fullArguments(op, cat).some((a) => argType(a) === "path")

/** The catalog a binding serves, from the full (CLI) catalog: no `cli`, no batch, no `path` argument without a shared file system (ATIP-0025 2.1). */
function projectCatalog(cli: Catalog, binding: string, stdio = false): Catalog {
  const keepPath = binding === "cli" || (binding === "mcp" && stdio)
  const ops = new Map<string, JO>()
  const schemas = new Map<string, JO>()
  for (const id of opIds(cli)) {
    const op = cli.ops.get(id) as JO
    if (!keepPath && hasPathArgument(cli, op)) continue
    const projected = binding === "cli" ? clone(op) : projectOperation(op)
    ops.set(id, projected)
    const answer = clone(cli.schemas.get(id) as JO)
    const all = answer.schemas as JO
    const keep = reach(all, [...outputRefs(projected), ...schemaRefs(all.Input as J)])
    for (const name of Object.keys(all)) if (name !== "Input" && !keep.has(name)) delete all[name]
    schemas.set(id, answer)
  }
  const tree = clone(cli.tree)
  tree.binding = binding
  tree.operations = asList(tree.operations).filter((e) => ops.has(String(prop(e, "operation"))))
  if (binding !== "cli" && Array.isArray(tree.arguments)) tree.arguments = tree.arguments.map((a) => omit(a as JO, ["cli"]))
  const collections = new Map<string, JO>()
  for (const [name, c] of cli.collections) {
    const copy = clone(c)
    copy.operations = asList(copy.operations).filter((e) => ops.has(String(prop(e, "operation"))))
    if (asList(copy.operations).length) collections.set(name, copy)
  }
  tree.collections = asList(tree.collections).filter((c) => collections.has(String(prop(c, "collection"))))
  if (asList(tree.collections).length === 0) delete tree.collections
  if (Array.isArray(tree.groups)) {
    tree.groups = objects(tree.groups).map((g) => ({ ...g, collections: asList(g.collections).filter((c) => collections.has(String(c))) })).filter((g) => g.collections.length > 0)
    if (asList(tree.groups).length === 0) delete tree.groups
  }
  return { ...cli, binding, stdio, tree, collections, ops, schemas, errors: clone(cli.errors), warnings: clone(cli.warnings) }
}

/** The codes an operation document leaves implied (ATIP-0022 5.2). */
function impliedCodes(op: JO, args: JO[]): string[] {
  const names = new Set(args.map((a) => String(a.name)))
  const codes = ["INPUT_INVALID", "INPUT_CONFLICT", "INPUT_TOO_LARGE", "OPERATION_NOT_FOUND", "OPERATION_REQUIRED", "AUTHENTICATION_REQUIRED", "INTERNAL"]
  for (const name of names) {
    const code = RESERVED[name]?.code
    if (code && !codes.includes(code)) codes.push(code)
  }
  if (isObject(op.input) && op.input.batch === true) codes.push("BATCH_INCOMPLETE")
  return codes
}

// ---- field selection and relations (ATIP-0030 4, 5, ATIP-0032 2) ----
/** The schema of a cut node's resolution (ATIP-0030 5): through `$ref` and the null-admitting union to the object or array schema. */
function cutNode(schemas: JO, node: J | undefined): JO | undefined {
  let cur = node
  for (let guard = 0; guard < 50 && isObject(cur); guard++) {
    if (typeof cur.$ref === "string") cur = schemas[nameOfRef(cur.$ref)]
    else if (Array.isArray(cur.anyOf) && cur.anyOf.length === 2 && cur.anyOf.some((b) => isObject(b) && b.type === "null"))
      cur = cur.anyOf.find((b) => !(isObject(b) && b.type === "null"))
    else return cur
  }
  return undefined
}
/** `node` resolved through `$ref` and the nullable union, and how to put a replacement back into the same wrapper. */
function unwrap(schemas: JO, node: J | undefined): { obj: JO; wrap: (x: JO) => JO } | undefined {
  if (!isObject(node)) return undefined
  if (typeof node.$ref === "string") return unwrap(schemas, schemas[nameOfRef(node.$ref)])
  if (Array.isArray(node.anyOf) && node.anyOf.length === 2 && node.anyOf.some((b) => isObject(b) && b.type === "null")) {
    const inner = unwrap(schemas, node.anyOf.find((b) => !(isObject(b) && b.type === "null")))
    return inner && { obj: inner.obj, wrap: (x) => ({ anyOf: [inner.wrap(x), { type: "null" }] }) }
  }
  return { obj: node, wrap: (x) => x }
}
const keyPath = (parent: string, key: string, array = false): string => {
  const spelled = /^[A-Za-z_][A-Za-z0-9_]*$/.test(key) ? (parent === "" ? key : `.${key}`) : `["${key.replace(/(["\\])/g, "\\$1")}"]`
  return `${parent}${spelled}${array ? "[]" : ""}`
}
/** Whether `kept` covers `path`: the path equals or extends a kept path. */
const covers = (kept: string[], path: string) => kept.some((k) => path === k || path.startsWith(`${k}.`) || path.startsWith(`${k}[`))
/** Whether `path` is a proper ancestor of a kept path. */
const ancestorOfKept = (kept: string[], path: string) => kept.some((k) => k !== path && (k.startsWith(`${path}.`) || k.startsWith(`${path}[`)))

/** The selectable and kept paths of a collection's items: the `fields` its list (else get) output declares. */
function targetFields(cat: Catalog, collection: string): { paths: string[]; keep: string[] } | undefined {
  for (const verb of ["list", "get"]) {
    const op = cat.ops.get(`${collection}.${verb}`)
    for (const o of asList(op?.outputs)) if (isObject(o) && isObject(o.fields)) return { paths: asList(o.fields.paths).map(String), keep: asList(o.fields.keep).map(String) }
  }
  return undefined
}
type Plan = {
  /** whether the top level of the output is projected (`fields` given or `fields.default` declared) */
  top: boolean
  /** the top-level kept paths when projected */
  topKept: string[]
  /** the included relations: member path, kept paths (undefined: kept whole) */
  relations: { name: string; member: string; many: boolean; kept?: string[] }[]
  /** `meta.fields`, as a set, or undefined when no projection runs */
  meta?: string[]
}
/**
 * `paths` in the order of ATIP-0030 4 rule 5: the `keep` paths first, in `keep` order; each other path at the position in
 * `paths` of the declared entry it equals or extends (the longest such entry; a map key takes the place of its map);
 * paths under one entry keep their given order (the request's, or `default`'s); a path the declaration does not match goes last.
 */
function declarationOrder(paths: string[], decl: { keep: string[]; paths: string[] } | undefined): string[] {
  const entryOf = (p: string): number => {
    if (!decl) return 0
    const k = decl.keep.indexOf(p)
    if (k >= 0) return k
    let best = -1
    decl.paths.forEach((e, i) => {
      if ((p === e || p.startsWith(`${e}.`) || p.startsWith(`${e}[`)) && (best < 0 || e.length > (decl.paths[best] ?? "").length)) best = i
    })
    // a valid answer matches an entry; the checker also runs on invalid ones (a request or meta.fields naming an undeclared path), where the path goes last
    return decl.keep.length + (best >= 0 ? best : decl.paths.length)
  }
  return [...new Set(paths)].map((p, i) => ({ p, i })).sort((a, b) => entryOf(a.p) - entryOf(b.p) || a.i - b.i).map((x) => x.p)
}
/** The projection a request asks for (ATIP-0030 4 rule 1, ATIP-0032 2 rule 3). `args` is the request's input document. */
function selectionPlan(cat: Catalog, op: JO, output: JO, args: JO): Plan {
  const fields = isObject(output.fields) ? output.fields : undefined
  const requested = Array.isArray(args.fields) ? args.fields.map(String) : undefined
  const dflt = fields && Array.isArray(fields.default) ? fields.default.map(String) : undefined
  const selected = requested ?? dflt
  const top = selected !== undefined
  const keep = fields ? asList(fields.keep).map(String) : []
  const relations: Plan["relations"] = []
  const query = queryOf(cat, op)
  const include = isObject(args.include) ? args.include : {}
  for (const decl of asList(query?.relations) as JO[]) {
    const name = String(decl.name)
    if (!Object.hasOwn(include, name)) continue
    const many = decl.many === true
    const member = many ? `${name}[]` : name
    const options = isObject(include[name]) ? (include[name] as JO) : {}
    const effective = Array.isArray(options.fields) ? options.fields.map(String) : Array.isArray(decl.fields) ? decl.fields.map(String) : undefined
    const target = targetFields(cat, String(decl.collection))
    const kept = effective === undefined ? undefined : declarationOrder([...effective, ...(target?.keep ?? [])], target).map((p) => `${member}${p.startsWith("[") ? "" : "."}${p}`)
    relations.push({ name, member, many, kept })
  }
  const topKept = top ? [...new Set([...declarationOrder([...keep, ...(selected as string[])], fields ? { keep, paths: asList(fields.paths).map(String) } : undefined), ...relations.flatMap((r) => r.kept ?? [r.name])])] : []
  const projected = relations.filter((r) => r.kept !== undefined)
  const meta = top ? topKept : projected.length ? projected.flatMap((r) => r.kept as string[]) : undefined
  return { top, topKept, relations, meta }
}
/** Whether the member at `path` is present in a projected record (ATIP-0030 4 rule 2), by the scope the path is in. */
function presentIn(plan: Plan, path: string): boolean {
  for (const r of plan.relations) {
    const under = path === r.name || path.startsWith(`${r.name}[`) || path.startsWith(`${r.name}.`)
    if (!under) continue
    if (r.kept === undefined) return true
    if (path === r.name || path === r.member) return true
    return covers(r.kept, path) || ancestorOfKept(r.kept, path)
  }
  if (!plan.top) return true
  return covers(plan.topKept, path) || ancestorOfKept(plan.topKept, path)
}
/** The record schema projected by the plan: `required` reduced to the present members in every object cut node, per occurrence (ATIP-0030 5). */
function projectRecord(schemas: JO, node: J | undefined, plan: Plan, path: string): JO | undefined {
  const inner = unwrap(schemas, node)
  if (!inner) return isObject(node) ? node : undefined
  const obj = inner.obj
  if (obj.type === "array" || (Array.isArray(obj.type) && obj.type.includes("array") && obj.items !== undefined)) {
    return inner.wrap({ ...obj, items: projectRecord(schemas, obj.items, plan, `${path}[]`) ?? obj.items })
  }
  if (!isObject(obj.properties)) return inner.wrap(obj)
  const properties: JO = {}
  for (const [key, child] of Object.entries(obj.properties)) {
    const at = keyPath(path, key)
    properties[key] = presentIn(plan, at) ? (projectRecord(schemas, child, plan, at) ?? (child as JO)) : (child as JO)
  }
  const out: JO = { ...obj, properties }
  if (Array.isArray(obj.required))
    out.required = obj.required.filter((m) => presentIn(plan, keyPath(path, String(m))))
  return inner.wrap(out)
}
/** The root schema of `output` with its record projected by the plan; the rest of `data` keeps its schema. */
function projectedRoot(schemas: JO, output: JO, plan: Plan): JO {
  const tokens = pointerTokens(String(prop(output.fields, "records")))
  const walk = (node: J | undefined, rest: string[]): JO => {
    const inner = unwrap(schemas, node)
    if (!inner) return {}
    if (rest.length === 0) {
      if (inner.obj.type === "array") return inner.wrap({ ...inner.obj, items: projectRecord(schemas, inner.obj.items, plan, "") ?? inner.obj.items })
      return projectRecord(schemas, node, plan, "") ?? inner.obj
    }
    const [token, ...tail] = rest
    const properties = isObject(inner.obj.properties) ? { ...inner.obj.properties } : {}
    properties[token] = walk(properties[token], tail)
    return inner.wrap({ ...inner.obj, properties })
  }
  return walk({ $ref: String(output.schemaRef) }, tokens)
}

/** The output schemas of an operation with the `required` of every object cut node removed (the OpenAPI components, ATIP-0030 5, ATIP-0032 2 rule 5). */
function relaxedSchemas(cat: Catalog, op: JO, answer: JO): JO {
  const schemas = clone(answer.schemas as JO)
  const relax = (node: JO | undefined) => {
    if (node && node.type !== "array") delete node.required
    return node
  }
  const walkPaths = (record: JO | undefined, paths: string[]) => {
    for (const path of paths) {
      let at = record
      for (const seg of parsePath(path) ?? []) {
        if (!at) break
        const props = isObject(at.properties) ? (at.properties as JO) : {}
        const next = Object.hasOwn(props, seg.key) ? props[seg.key] : isObject(at.additionalProperties) ? at.additionalProperties : undefined
        at = relax(cutNode(schemas, next))
        if (seg.array && at) at = relax(cutNode(schemas, at.items))
      }
    }
  }
  for (const out of asList(op.outputs)) {
    if (!isObject(out) || !isObject(out.fields)) continue
    let cur = cutNode(schemas, schemas[nameOfRef(String(out.schemaRef))])
    for (const token of pointerTokens(String(out.fields.records))) cur = cutNode(schemas, prop(cur?.properties, token))
    if (cur?.type === "array") cur = cutNode(schemas, cur.items)
    const record = relax(cur)
    walkPaths(record, [...asList(out.fields.paths), ...asList(out.fields.keep), ...asList(out.fields.default)].map(String))
    for (const rel of asList(queryOf(cat, op)?.relations) as JO[]) {
      const member = prop(record?.properties, String(rel.name))
      let item = cutNode(schemas, member)
      if (item?.type === "array") item = cutNode(schemas, item.items)
      relax(item)
      const target = targetFields(cat, String(rel.collection))
      walkPaths(item, [...(target?.paths ?? []), ...(target?.keep ?? [])])
    }
  }
  return schemas
}

// ---- HTTP: routes, methods, statuses (ATIP-0037 1, 2, ATIP-0014 3) ----
const CONTROL_ORDER = ["commit", "planDigest", "limit", "cursor", "all", "fields"]
type RouteSeg = { lit: string } | { param: "id" | "parent" }
type Route = { op: JO; segs: RouteSeg[]; methods: string[] }
/** The URL path segments after the base of an operation (ATIP-0037 1.2, 4 step 2). */
function routeSegments(cat: Catalog, op: JO): RouteSeg[] {
  const id = String(op.operation)
  const { collection, verb } = splitId(id)
  const segs: RouteSeg[] = [{ lit: String(cat.tree.surface) }]
  if (collection === undefined) return [...segs, { lit: verb }]
  const c = cat.collections.get(collection)
  if (c && typeof c.parent === "string") segs.push({ lit: c.parent }, { param: "parent" })
  segs.push({ lit: collection })
  if (isItemOperation(cat, op)) segs.push({ param: "id" })
  if (!STANDARD_VERBS.includes(verb)) segs.push({ lit: verb })
  return segs
}
/** The arguments of an operation that travel outside the JSON body: the control ones, the key, and the path segments; `id` is one only on an operation on an item (ATIP-0037 Table T2). */
const bodyless = (cat: Catalog, op: JO): string[] => [...CONTROL_ORDER, "idempotencyKey", ...routeSegments(cat, op).flatMap((s) => ("param" in s ? [s.param] : []))]
/** The arguments of an operation that travel in the JSON body (ATIP-0037 Table T2). */
const bodyArguments = (cat: Catalog, op: JO): JO[] => fullArguments(op, cat).filter((a) => !bodyless(cat, op).includes(String(a.name)))
/** The HTTP methods of an operation's route, in the order of `Allow` (ATIP-0037 1.2, 2.2). */
function operationMethods(cat: Catalog, op: JO): string[] {
  const verb = splitId(String(op.operation)).verb
  if (op.effect === "read") {
    const body = bodyArguments(cat, op)
    return [...(body.some((a) => a.required === true) ? [] : ["GET", "HEAD"]), ...(body.length ? ["QUERY"] : [])]
  }
  return [verb === "update" ? "PATCH" : verb === "delete" ? "DELETE" : "POST"]
}
const METHOD_ORDER = ["GET", "HEAD", "QUERY", "POST", "PATCH", "DELETE", "OPTIONS"]
function routesOf(cat: Catalog): Route[] {
  return opIds(cat).map((id) => {
    const op = cat.ops.get(id) as JO
    return { op, segs: routeSegments(cat, op), methods: operationMethods(cat, op) }
  })
}
type Resolved =
  | { kind: "operation"; routes: Route[]; params: JO }
  | { kind: "required" }
  | { kind: "not-found" }
  | { kind: "openapi" | "api-catalog" | "error-entry"; code?: string }
/** Resolves a request path to the operations of its route (ATIP-0037 1.3): a literal segment wins over an `id`. */
function resolveRoute(cat: Catalog, base: string, path: string): Resolved {
  const route = path.split("?")[0]
  if (route === "/.well-known/api-catalog") return { kind: "api-catalog" }
  if (!(route === base || route.startsWith(`${base}/`))) return { kind: "not-found" }
  const rest = route.slice(base.length)
  const surface = String(cat.tree.surface)
  if (rest === "" || rest === "/" || rest === `/${surface}` || rest === `/${surface}/`) return { kind: "required" }
  const parts = rest.split("/").slice(1)
  if (parts[0] !== surface) return { kind: "not-found" }
  // an empty or undecodable segment matches nothing, an item id or parent included (ATIP-0037 1.3)
  const segs: string[] = []
  for (const part of parts.slice(1)) {
    const segment = decodeSegment(part)
    if (segment === undefined) return { kind: "not-found" }
    segs.push(segment)
  }
  if (segs.length === 1 && segs[0] === "openapi.json") return { kind: "openapi" }
  if (segs.length === 3 && segs[0] === "schema" && segs[1] === "errors") return { kind: "error-entry", code: segs[2] }
  let best: { routes: Route[]; params: JO; lits: number } | undefined
  const groups = new Map<string, Route[]>()
  for (const r of routesOf(cat)) {
    const key = r.segs.map((s) => ("lit" in s ? s.lit : `{${s.param}}`)).join("/")
    groups.set(key, [...(groups.get(key) ?? []), r])
  }
  for (const [, routes] of groups) {
    const pattern = routes[0].segs.slice(1)
    if (pattern.length !== segs.length) continue
    const params: JO = {}
    let lits = 0
    const ok = pattern.every((s, i) => {
      if ("lit" in s) {
        if (s.lit !== segs[i]) return false
        lits++
        return true
      }
      params[s.param] = segs[i]
      return true
    })
    if (ok && (!best || lits > best.lits)) best = { routes, params, lits }
  }
  return best ? { kind: "operation", routes: best.routes, params: best.params } : { kind: "not-found" }
}
/** The deepest collection a path that matches no route resolved before the segment that matched nothing (ATIP-0037 1.3): a collection, then after an item `id` a child collection of it; `"~"` when none resolved. */
function unresolvedPrefix(cat: Catalog, base: string, path: string): string {
  const route = path.split("?")[0]
  if (!route.startsWith(`${base}/`)) return "~"
  const parts = route.slice(base.length).split("/").slice(1)
  if (parts[0] !== String(cat.tree.surface)) return "~"
  const segs = parts.slice(1)
  let deepest = "~"
  for (let i = 0; ; i += 2) {
    const name = decodeSegment(segs[i])
    const c = name === undefined ? undefined : cat.collections.get(name)
    if (name === undefined || !c || (deepest === "~" ? c.parent !== undefined : c.parent !== deepest)) break
    deepest = name
    // the next segment is an item id; an empty or undecodable one matches nothing, and the verb of an action on the collection is the end of the route
    const id = decodeSegment(segs[i + 1])
    if (id === undefined || cat.ops.get(`${name}.${id}`)?.on === "collection") break
  }
  return deepest
}
/** A path segment percent-decoded; undefined when it is absent, empty, or not the percent-encoding of UTF-8 (`%FF`, `%ZZ`): such a segment matches nothing. */
function decodeSegment(segment: string | undefined): string | undefined {
  if (segment === undefined || segment === "") return undefined
  try {
    return decodeURIComponent(segment)
  } catch {
    return undefined
  }
}
/** A path segment: `encodeURIComponent` but for `:` and `@`, which RFC 3986 3.3 allows in a segment (`pchar`) and ATIP-0018 1.4 admits in an `id`. */
const encodeSegment = (value: string): string => encodeURIComponent(value).replace(/%3A/g, ":").replace(/%40/g, "@")
/** The path of a step's request (ATIP-0037 4 step 2). */
function renderPath(cat: Catalog, base: string, op: JO, args: JO): string {
  return base + routeSegments(cat, op).map((s) => `/${encodeSegment("lit" in s ? s.lit : String(args[s.param]))}`).join("")
}

/** The HTTP statuses an error code maps to (ATIP-0014 Table T3), over the instances that can differ (`hasItemId`: `EXPIRED` on `/id` is 410). */
function codeStatuses(cat: Catalog, code: string, hasItemId: boolean): number[] {
  if (code === "AUTHENTICATION_REQUIRED") return [401]
  if (code === "INPUT_INVALID") return [400, 422]
  if (code === "OPERATION_REQUIRED") return [400]
  const entry = cat.errors.find((e) => e.code === code)
  const condition = conditionOf(code)
  if (code === "UNVERIFIABLE") return [422]
  switch (condition) {
    case "INVALID": return [422]
    case "REQUIRED": return [400]
    case "NOT_FOUND": return [404]
    case "EXISTS": case "CONFLICT": case "STALE": return [409]
    case "EXPIRED": return hasItemId ? [409, 410] : [409]
    case "DENIED": return [403]
    case "UNSUPPORTED": return [501]
    case "TOO_LARGE": return [413]
    case "LIMITED": return [429]
    case "UNAVAILABLE": return [503]
    case "FAILED": return entry?.verdict === true ? [422] : [500]
    case "TIMEOUT": return [503]
    default: return [500]
  }
}
/** The status of a failure envelope (ATIP-0014 Table T3). */
function failureStatus(cat: Catalog, env: JO): number {
  const e = env.error as JO
  const code = String(e.code)
  if (code === "AUTHENTICATION_REQUIRED") return 401
  if (code === "INPUT_INVALID") return ["SYNTAX", "NOT_JSON", "NOT_OBJECT"].includes(String(e.reason)) ? 400 : 422
  if (conditionOf(code) === "EXPIRED") return e.field === "/id" ? 410 : 409
  if (conditionOf(code) === "TIMEOUT") return timeoutStatus(String((env.meta as JO).contractVersion))
  return codeStatuses(cat, code, false)[0]
}
const STATUS_TEXT: Record<number, string> = {
  200: "Success",
  201: "Created",
  202: "Accepted: the work was started and is not done",
  400: "Refused: malformed request frame or missing prerequisite",
  401: "Refused: authentication is required",
  403: "Refused: the caller is not permitted",
  404: "Refused: a named object or route does not exist",
  409: "Refused: the request conflicts with the target's state or an earlier answer",
  410: "Refused: the target item has expired",
  413: "Refused: the request is too large or too complex",
  415: "Refused: the media type is not application/json",
  422: "Unprocessable: an argument value is invalid or a check verdict is negative",
  429: "Refused: rate or quota limit exceeded; repeat after Retry-After",
  500: "The operation failed, or the tool did",
  501: "Refused: not supported here",
  503: "Refused: unavailable now; repeat later",
  504: "The wait ran out of time",
}

// ---- the contract's own schemas in the derived document (ATIP-0052 1.1 item 5, ATIP-0004 2.5.1) ----
type ContractRef = { stem: string; def: string | undefined }
const contractName = (r: ContractRef): string => (r.def === undefined ? `atip.${r.stem}` : `atip.${r.stem}.${r.def}`)
/** The schema a `$ref` names: a published `$id` (`home` unset), or, inside the file `home`, `#` or `#/$defs/<name>`. */
function contractRef(ref: string, home?: string): ContractRef | undefined {
  if (home !== undefined && ref === "#") return { stem: home, def: undefined }
  const m = REF.exec(ref)
  if (!m || (m[1] === undefined && m[2] === undefined)) return undefined
  const stem = m[1] ?? home
  return stem !== undefined && loaded.has(`${stem}.schema.json`) ? { stem, def: m[2] } : undefined
}
/** Every `$ref` of `schema` that names a published `$id` rewritten to its component, and what it named added to `wanted`. */
function rewriteContractRefs(schema: J, wanted: Map<string, ContractRef>): void {
  walkSchemas(schema as JO, (node) => {
    const found = typeof node.$ref === "string" ? contractRef(node.$ref) : undefined
    if (found === undefined) return
    node.$ref = `#/components/schemas/${contractName(found)}`
    wanted.set(contractName(found), found)
  })
}
const SHAPE_KEYWORDS = ["properties", "$ref", "type", "items", "enum", "const", "additionalProperties"]
/** `node` in the typed profile of ATIP-0052 1.1 item 5, in place: references name components, `not` and `propertyNames` are dropped, `additionalProperties: false` and `patternProperties` become `additionalProperties: true`, a `type` array of several types a `oneOf`, a constraint-only `allOf` branch is dropped. */
function typedSchema(node: J | undefined, home: string, found: Map<string, ContractRef>): void {
  if (!isObject(node)) return
  delete node.not
  delete node.propertyNames
  if ("patternProperties" in node || node.additionalProperties === false) {
    delete node.patternProperties
    node.additionalProperties = true
  }
  const target = typeof node.$ref === "string" ? contractRef(node.$ref, home) : undefined
  if (target !== undefined) {
    node.$ref = `#/components/schemas/${contractName(target)}`
    found.set(contractName(target), target)
  }
  for (const key of ["items", "additionalProperties", "contains", "propertyNames", "not", "if", "then", "else", "unevaluatedProperties", "unevaluatedItems", "contentSchema"]) typedSchema(node[key], home, found)
  for (const key of ["allOf", "anyOf", "oneOf", "prefixItems"]) for (const child of asList(node[key])) typedSchema(child, home, found)
  for (const key of ["properties", "patternProperties", "$defs", "dependentSchemas"]) if (isObject(node[key])) for (const child of Object.values(node[key] as JO)) typedSchema(child, home, found)
  if (Array.isArray(node.type) && node.type.filter((t) => t !== "null").length > 1) {
    node.oneOf = node.type.map((type) => ({ type }))
    delete node.type
  }
  if (Array.isArray(node.allOf)) {
    const kept = node.allOf.filter((branch) => isObject(branch) && SHAPE_KEYWORDS.some((key) => key in branch))
    if (kept.length === 0) delete node.allOf
    else node.allOf = kept
  }
}
/** The components of what `wanted` names and of every schema of the contract those refer to, in name order. */
function contractComponents(wanted: Map<string, ContractRef>): JO {
  const out: JO = {}
  const todo = [...wanted.values()]
  for (let next = todo.pop(); next !== undefined; next = todo.pop()) {
    const name = contractName(next)
    if (name in out) continue
    const doc = loaded.get(`${next.stem}.schema.json`)?.doc
    const source = next.def === undefined ? (doc === undefined ? undefined : omit(doc, ["$schema", "$id", "$defs"])) : (doc?.$defs as JO | undefined)?.[next.def]
    if (source === undefined) continue
    const schema = clone(source) as JO
    const found = new Map<string, ContractRef>()
    typedSchema(schema, next.stem, found)
    todo.push(...found.values())
    out[name] = schema
  }
  return Object.fromEntries(Object.entries(out).toSorted(([a], [b]) => (a < b ? -1 : a > b ? 1 : 0)))
}
// ---- the unions of the derived document, as a generator reads them (ATIP-0052 1.1 item 5, unions) ----
/** A JSON pointer token written in a URI fragment: `~` and `/` escaped (RFC 6901 3), the bytes a fragment does not hold percent-encoded (RFC 6901 6). */
function pointerToken(name: string): string {
  return [...new TextEncoder().encode(name)]
    .map((byte) => {
      const char = String.fromCharCode(byte)
      if (char === "~") return "~0"
      if (char === "/") return "~1"
      return /^[A-Za-z0-9\-._$&'()*+,;=:@]$/.test(char) ? char : `%${byte.toString(16).toUpperCase().padStart(2, "0")}`
    })
    .join("")
}
/** The strings a property schema allows by a string `const` or a non-empty `enum` of strings. */
function stringsOf(schema: J | undefined): string[] | undefined {
  if (!isObject(schema)) return undefined
  if ("const" in schema) return typeof schema.const === "string" ? [schema.const] : undefined
  const list = schema.enum
  return Array.isArray(list) && list.length > 0 && list.every((v) => typeof v === "string") ? (list as string[]) : undefined
}
/** The member a `oneOf` of object arms (`$ref` to another component, or inline) is selected by: declared by every arm as strings, no string twice, at most one arm not requiring it; the member that sorts first. */
function unionSelector(union: JO, components: JO, home: string): { member: string; values: string[][]; optional: number | undefined } | undefined {
  if ("discriminator" in union || !Array.isArray(union.oneOf) || union.oneOf.length < 2) return undefined
  const arms: JO[] = []
  for (const arm of union.oneOf) {
    if (!isObject(arm)) return undefined
    let schema: J | undefined = arm
    if (arm.$ref !== undefined) {
      const name = typeof arm.$ref === "string" && arm.$ref.startsWith("#/components/schemas/") ? arm.$ref.slice("#/components/schemas/".length) : undefined
      schema = name !== undefined && name !== home ? components[name] : undefined
    }
    if (!isObject(schema) || schema.type !== "object") return undefined
    arms.push(schema)
  }
  const first = arms[0].properties
  if (!isObject(first)) return undefined
  for (const member of Object.keys(first).toSorted((a, b) => (a < b ? -1 : a > b ? 1 : 0))) {
    const values = arms.map((arm) => stringsOf(isObject(arm.properties) ? (arm.properties as JO)[member] : undefined))
    if (values.some((v) => v === undefined)) continue
    const flat = values.flat() as string[]
    if (new Set(flat).size !== flat.length) continue
    const without = arms.flatMap((arm, i) => (asList(arm.required).includes(member) ? [] : [i]))
    if (without.length > 1) continue
    return { member, values: values as string[][], optional: without[0] }
  }
  return undefined
}
/** Every selector `oneOf` in the schema `node` (of the component `home`, at `pointer`) given its `discriminator`. */
function discriminateUnions(node: J | undefined, pointer: string, components: JO, home: string): void {
  if (!isObject(node)) return
  const found = unionSelector(node, components, home)
  if (found !== undefined) {
    const arms = node.oneOf as JO[]
    const to = (i: number): string => (typeof arms[i].$ref === "string" ? (arms[i].$ref as string) : `${pointer}/oneOf/${i}`)
    const mapping: JO = {}
    found.values.forEach((values, i) => values.forEach((v) => (mapping[v] = to(i))))
    let defaultMapping: string
    if (found.optional !== undefined) defaultMapping = to(found.optional)
    else {
      const named = found.values.flat().map((v) => v.replace(/[\\^$.*+?()[\]{}|]/g, "\\$&")).join("|")
      arms.push({ title: "Unknown", type: "object", required: [found.member], properties: { [found.member]: { type: "string", pattern: `^(?!(?:${named})$)` } }, additionalProperties: true })
      defaultMapping = `${pointer}/oneOf/${arms.length - 1}`
    }
    node.discriminator = { propertyName: found.member, mapping, defaultMapping }
  }
  for (const key of ["items", "additionalProperties", "contains", "propertyNames", "not", "if", "then", "else", "unevaluatedProperties", "unevaluatedItems", "contentSchema"]) discriminateUnions(node[key] as J, `${pointer}/${key}`, components, home)
  for (const key of ["allOf", "anyOf", "oneOf", "prefixItems"]) asList(node[key]).forEach((child, i) => discriminateUnions(child, `${pointer}/${key}/${i}`, components, home))
  for (const key of ["properties", "patternProperties", "$defs", "dependentSchemas"]) if (isObject(node[key])) for (const [name, child] of Object.entries(node[key] as JO)) discriminateUnions(child, `${pointer}/${key}/${pointerToken(name)}`, components, home)
}
/** The selector unions of a derived document: a `oneOf` of a component selected by a string member has a `discriminator`; its default is the arm that lacks the member, else a last arm `Unknown` that requires the member and allows only a string no arm names. No arm is changed; enums stay closed. */
function markUnions(doc: JO): void {
  const components = (doc.components as JO | undefined)?.schemas as JO | undefined
  if (components !== undefined) for (const name of Object.keys(components).toSorted((a, b) => (a < b ? -1 : a > b ? 1 : 0))) discriminateUnions(components[name], "#/components/schemas/" + pointerToken(name), components, name)
}
// ---- the derived OpenAPI 3.2.1 document (ATIP-0052 1) ----
const ERROR_FRAGMENT: JO = {
  type: "object",
  required: ["code", "message", "retryable", "refused"],
  properties: { code: { type: "string" }, message: { type: "string" }, retryable: { type: "boolean" }, refused: { type: "boolean" } },
}
const META_FRAGMENT: JO = {
  type: "object",
  required: ["contract", "contractVersion", "schemaVersion", "tool", "toolVersion"],
  properties: {
    contract: { const: "atip/2" },
    contractVersion: { type: "string" },
    schemaVersion: { type: "string" },
    tool: { type: "string" },
    toolVersion: { type: "string" },
  },
}
/** The schemas of an operation as a derived surface carries them: cut nodes relaxed, `#/schemas/X` rewritten by `target`, `Input` left out. */
function surfaceSchemas(cat: Catalog, op: JO, answer: JO, target: (name: string) => string): JO {
  const out: JO = {}
  const rewriteRefs = (schema: J): J => {
    const copy = clone(schema)
    walkSchemas(copy, (node) => {
      if (typeof node.$ref === "string" && node.$ref.startsWith("#/schemas/")) node.$ref = target(nameOfRef(node.$ref))
    })
    return copy
  }
  const relaxed = relaxedSchemas(cat, op, answer)
  for (const [name, schema] of Object.entries(relaxed)) if (name !== "Input") out[name] = rewriteRefs(schema)
  return out
}
/** `data` of a success: the schema of the one report output, or a `oneOf` of them. */
function dataSchema(op: JO, target: (name: string) => string): JO {
  const refs = dataRefs(op).map((n) => ({ $ref: target(n) }))
  return refs.length === 1 ? refs[0] : { oneOf: refs }
}
const STREAM_START: JO = {
  title: "Start",
  type: "object",
  required: ["type", "contract", "contractVersion", "tool", "toolVersion", "operation", "schemaVersion"],
  properties: {
    type: { const: "start" },
    contract: { const: "atip/2" },
    contractVersion: { type: "string" },
    tool: { type: "string" },
    toolVersion: { type: "string" },
    operation: { type: "string" },
    schemaVersion: { type: "string" },
    output: { type: "string" },
  },
}
/** `<operation>.StreamItem`: `oneOf` the start line, an event and the end line (ATIP-0052 1.1); the arms are titled, so a generator names them. */
function streamItem(eventRef: string, resultRef: string): JO {
  return {
    oneOf: [
      STREAM_START,
      {
        title: "Event",
        type: "object",
        required: ["type", "data"],
        properties: {
          type: { const: "event" },
          id: { type: "string", minLength: 1, pattern: "^[^\\r\\n\\u0000]+$" },
          data: { $ref: eventRef },
        },
      },
      {
        title: "End",
        type: "object",
        required: ["type", "result"],
        properties: {
          type: { const: "end" },
          result: { type: "object", required: ["ok", "meta"], properties: { ok: { type: "boolean" }, data: { $ref: resultRef }, error: ERROR_FRAGMENT, meta: META_FRAGMENT } },
        },
      },
    ],
  }
}
/** The failure statuses of an operation's route: its declared codes and its implied ones (the CLI-only `INPUT_CONFLICT` and `BATCH_INCOMPLETE` excepted), and `415` for a method with a body. */
const routeCodes = (cat: Catalog, op: JO): string[] => [...asList(op.errors).map(String), ...impliedCodes(op, fullArguments(op, cat)).filter((c) => !["INPUT_CONFLICT", "BATCH_INCOMPLETE"].includes(c))]
function failureStatuses(cat: Catalog, op: JO, hasBody: boolean, minor: string): number[] {
  const item = isItemOperation(cat, op)
  const statuses = new Set<number>(routeCodes(cat, op).flatMap((c) => (conditionOf(c) === "TIMEOUT" ? [timeoutStatus(minor)] : codeStatuses(cat, c, item))))
  if (hasBody) statuses.add(415)
  return [...statuses].toSorted((a, b) => a - b)
}
const OAS_SECTIONS = {
  version: rule("oas.version"),
  info: rule("oas.info"),
  paths: rule("oas.paths"),
  methods: rule("oas.methods"),
  operationId: rule("oas.operation-id"),
  summary: rule("oas.operation-members"),
  parameters: rule("oas.parameters"),
  requestBody: rule("oas.request-body"),
  responses: rule("oas.responses"),
  components: rule("oas.components"),
}
/** The OpenAPI 3.2.1 document of a catalog: a pure function of it, in catalog order (ATIP-0052 1.1). */
function deriveOpenApi(cat: Catalog, minor = minorOf(cat)): JO {
  const paths: JO = {}
  const contract = new Map<string, ContractRef>()
  const schemas: JO = {
    FailureProblem: {
      type: "object",
      required: ["type", "title", "status", "detail", "ok", "error", "meta"],
      properties: { type: { type: "string" }, title: { type: "string" }, status: { type: "integer" }, detail: { type: "string" }, instance: { type: "string" }, ok: { const: false }, error: ERROR_FRAGMENT, meta: META_FRAGMENT },
    },
  }
  const surface = String(cat.tree.surface)
  for (const id of opIds(cat)) {
    const op = cat.ops.get(id) as JO
    const answer = cat.schemas.get(id) as JO
    const target = (n: string) => `#/components/schemas/${id}.${n}`
    for (const [name, schema] of Object.entries(surfaceSchemas(cat, op, answer, target))) {
      rewriteContractRefs(schema, contract)
      schemas[`${id}.${name}`] = schema
    }
    const stream = asList(op.outputs).find((o): o is JO => isObject(o) && o.kind === "stream")
    if (stream) schemas[`${id}.StreamItem`] = streamItem(target(nameOfRef(String(stream.eventRef))), target(nameOfRef(String(stream.schemaRef))))
    const input = prop(answer.schemas, "Input") as JO
    const args = fullArguments(op, cat)
    const names = args.map((a) => String(a.name))
    const segs = routeSegments(cat, op)
    const template = `/${segs.map((s) => ("lit" in s ? s.lit : `{${s.param}}`)).join("/")}`
    const methods = operationMethods(cat, op)
    const item = (paths[template] ??= {}) as JO
    const properties = input.properties as JO
    const parameters: JO[] = []
    for (const s of segs) if ("param" in s) parameters.push({ name: s.param, in: "path", required: true, schema: properties[s.param] })
    for (const c of CONTROL_ORDER) if (names.includes(c)) parameters.push({ name: c, in: "query", required: args.find((a) => a.name === c)?.required === true, schema: properties[c] })
    const idempotent = names.includes("idempotencyKey")
    const bodyInput = (): JO => {
      const copy = clone(input)
      const props = copy.properties as JO
      const outside = bodyless(cat, op)
      for (const n of outside) delete props[n]
      copy.required = asList(copy.required).filter((n) => !outside.includes(String(n)))
      if (asList(copy.required).length === 0) delete copy.required
      walkSchemas(copy, (node) => {
        if (typeof node.$ref === "string" && node.$ref.startsWith("#/schemas/")) node.$ref = target(nameOfRef(node.$ref))
      })
      rewriteContractRefs(copy, contract)
      return copy
    }
    // `503` answers `UNAVAILABLE` and, from 2.1 on, `TIMEOUT`, whose text is the one of `504` (ATIP-0052 Table T12)
    const conditions = new Set(routeCodes(cat, op).map(conditionOf))
    const unavailable = !conditions.has("TIMEOUT") || timeoutStatus(minor) !== 503 ? STATUS_TEXT[503] : conditions.has("UNAVAILABLE") ? `${STATUS_TEXT[503]}. ${STATUS_TEXT[504]}` : STATUS_TEXT[504]
    const own = op.async !== undefined ? "202" : splitId(id).verb === "create" ? "201" : "200"
    const ok = own !== "200" && (names.includes("dryRun") || op.effect === "destructive") ? [own, "200"] : [own]
    const success = (status: string): JO =>
      stream
        ? { description: STATUS_TEXT[Number(status)], content: { "text/event-stream": { itemSchema: { $ref: `#/components/schemas/${id}.StreamItem` } } } }
        : { description: STATUS_TEXT[Number(status)], content: { "application/json": { schema: { type: "object", required: ["ok", "data", "meta"], properties: { ok: { const: true }, data: dataSchema(op, target), meta: META_FRAGMENT } } } } }
    for (const method of ["get", "query", "post", "patch", "delete"]) {
      const verbs = methods.map((m) => m.toLowerCase())
      if (!verbs.includes(method)) continue
      const hasBody = method === "query" || method === "post" || method === "patch"
      const doc: JO = { operationId: method === "get" && verbs.includes("query") ? `${id}.get` : id, summary: op.summary as J }
      if (op.effectNote !== undefined) doc.description = op.effectNote
      doc["x-atip-effect"] = op.effect as J
      if (op.idempotency !== undefined) doc["x-atip-idempotency"] = op.idempotency
      const params = [...parameters]
      if (idempotent && ["post", "patch", "delete"].includes(method)) params.push({ name: "Idempotency-Key", in: "header", required: args.find((a) => a.name === "idempotencyKey")?.required === true, schema: properties.idempotencyKey })
      doc.parameters = params
      if (hasBody) doc.requestBody = { required: true, content: { "application/json": { schema: bodyInput() } } }
      const responses: JO = {}
      for (const status of [...ok, ...failureStatuses(cat, op, hasBody, minor).map(String)].toSorted((a, b) => Number(a) - Number(b)))
        responses[status] = ok.includes(status) ? success(status) : { description: status === "503" ? unavailable : STATUS_TEXT[Number(status)], content: { "application/problem+json": { schema: { $ref: "#/components/schemas/FailureProblem" } } } }
      doc.responses = responses
      item[method] = doc
    }
  }
  Object.assign(schemas, contractComponents(contract))
  const named = cat.level === "L2" ? "; the guides are the operations skills.list and skills.get" : ""
  const document: JO = {
    openapi: "3.2.1",
    info: {
      title: cat.tool,
      version: cat.toolVersion,
      description: `${cat.tool} over HTTP: operations under /${surface}. The operation schema describes every collection, operation, argument and error${named}.`,
      "x-atip": { contract: "atip/2", contractVersion: minor, surface, level: cat.level },
    },
    paths,
    components: { schemas },
  }
  markUnions(document)
  return document
}
/** The first section in which an OpenAPI document differs from the derivation, as a problem of its own rule. */
function openApiDifference(actual: J, derived: JO): string | undefined {
  if (!isObject(actual)) return bad(OAS_SECTIONS.version, "openapi.json is one JSON object")
  if (actual.openapi !== derived.openapi) return bad(OAS_SECTIONS.version, `openapi is ${String(actual.openapi)}, expected ${String(derived.openapi)}`)
  if (!same(actual.info, derived.info)) return bad(OAS_SECTIONS.info, "info differs from the derivation")
  const a = isObject(actual.paths) ? actual.paths : {}
  const d = derived.paths as JO
  if (!same(Object.keys(a).toSorted(), Object.keys(d).toSorted())) return bad(OAS_SECTIONS.paths, `paths ${Object.keys(a).toSorted().join(" ")} differ from ${Object.keys(d).toSorted().join(" ")}`)
  for (const path of Object.keys(d)) {
    const ai = a[path] as JO
    const di = d[path] as JO
    if (!isObject(ai) || !same(Object.keys(ai).toSorted(), Object.keys(di).toSorted())) return bad(OAS_SECTIONS.methods, `${path}: methods ${isObject(ai) ? Object.keys(ai).toSorted().join(" ") : "none"} differ from ${Object.keys(di).toSorted().join(" ")}`)
    for (const method of Object.keys(di)) {
      const ao = ai[method] as JO
      const dop = di[method] as JO
      if (!isObject(ao)) return bad(OAS_SECTIONS.methods, `${path} ${method}: not an object`)
      if (ao.operationId !== dop.operationId) return bad(OAS_SECTIONS.operationId, `${path} ${method}: operationId ${String(ao.operationId)}, expected ${String(dop.operationId)}`)
      for (const k of ["summary", "description", "x-atip-effect", "x-atip-idempotency"]) if (!same(ao[k], dop[k])) return bad(OAS_SECTIONS.summary, `${path} ${method}: ${k} differs`)
      if (!same(ao.parameters, dop.parameters)) return bad(OAS_SECTIONS.parameters, `${path} ${method}: parameters differ`)
      if (!same(ao.requestBody, dop.requestBody)) return bad(OAS_SECTIONS.requestBody, `${path} ${method}: requestBody differs`)
      if (!same(ao.responses, dop.responses)) return bad(OAS_SECTIONS.responses, `${path} ${method}: responses differ`)
      if (!same(ao, dop)) return bad(OAS_SECTIONS.summary, `${path} ${method} differs`)
    }
  }
  if (!same(actual.components, derived.components)) return bad(OAS_SECTIONS.components, "components differ from the derivation")
  return same(actual, derived) ? undefined : bad(OAS_SECTIONS.info, "the document differs from the derivation")
}

// ---- MCP: tools/list (ATIP-0040 4) ----
const UMBRELLA_INPUT: JO = {
  type: "object",
  required: ["operation"],
  additionalProperties: false,
  properties: { operation: { type: "string", "x-mcp-header": "Operation" }, arguments: { type: "object" } },
}
const UMBRELLA_OUTPUT: JO = { type: "object", required: ["ok", "meta"], properties: { ok: { type: "boolean" } } }
const DISCOVER = 'For the arguments of an operation, call read with {"operation":"schema","arguments":{"operation":"<id>"}}. Only when no name fits, call read with {"operation":"schema"} for the collections, then {"operation":"schema","arguments":{"collection":"<name>"}} for the operations of one.'
const MCP_EFFECTS: Array<{ name: string; description: string; annotations: JO }> = [
  { name: "read", description: `read: run an operation that only reads. ${DISCOVER}`, annotations: { readOnlyHint: true } },
  { name: "write", description: `write: run an operation that writes. ${DISCOVER}`, annotations: { readOnlyHint: false, destructiveHint: false, idempotentHint: false } },
  {
    name: "destructive",
    description: `destructive: run an operation that deletes or rewrites data; without commit it only previews. ${DISCOVER}`,
    annotations: { readOnlyHint: false, destructiveHint: true, idempotentHint: false },
  },
]
/** The operation ids of one effect in the tree's order: the `enum` of that tool's `operation` (ATIP-0040 4.1). */
const operationsOf = (cat: Catalog, effect: string) => opIds(cat).filter((id) => cat.ops.get(id)?.effect === effect)
/** The `tools/list` entries of a catalog: the effects that have an operation, each with its `enum`. */
const mcpTools = (cat: Catalog): JO[] =>
  MCP_EFFECTS.filter((t) => operationsOf(cat, t.name).length > 0).map((t) => {
    const operation = { type: "string", enum: operationsOf(cat, t.name), "x-mcp-header": "Operation" }
    return { ...t, inputSchema: { ...UMBRELLA_INPUT, properties: { operation, arguments: { type: "object" } } }, outputSchema: UMBRELLA_OUTPUT }
  })
/** An entry of `tools/list` without the `enum` of its `operation`, to compare what the `enum` rule does not judge. */
const withoutEnum = (tool: unknown): unknown => {
  if (!isObject(tool) || !isObject(tool.inputSchema) || !isObject(tool.inputSchema.properties) || !isObject(tool.inputSchema.properties.operation)) return tool
  const { enum: _enum, ...operation } = tool.inputSchema.properties.operation
  return { ...tool, inputSchema: { ...tool.inputSchema, properties: { ...tool.inputSchema.properties, operation } } }
}
/** The lines a description may end with, one for each id of the tool's `enum`, when they hold at most 4000 characters (ATIP-0040 4.1 item 2). */
const operationLines = (cat: Catalog, ids: unknown): string | undefined => {
  if (!Array.isArray(ids)) return undefined
  const lines = ids.map((id) => `${id}: ${String(cat.ops.get(String(id))?.summary ?? "").split("\n")[0]?.split(". ")[0]}`).join("\n")
  return [...lines].length > 4000 ? undefined : `\nOperations:\n${lines}`
}
/** An entry of `tools/list` without the operation lines its description may end with, when they are the ones of its `enum`. */
const withoutLines = (cat: Catalog, tool: unknown): unknown => {
  if (!isObject(tool) || typeof tool.description !== "string" || !isObject(tool.inputSchema) || !isObject(tool.inputSchema.properties) || !isObject(tool.inputSchema.properties.operation)) return tool
  const lines = operationLines(cat, tool.inputSchema.properties.operation.enum)
  return lines !== undefined && tool.description.endsWith(lines) ? { ...tool, description: tool.description.slice(0, -lines.length) } : tool
}
const isCacheScope = (value: unknown): boolean => value === "public" || value === "private"
const MCP_TOOL_NAMES = MCP_EFFECTS.map((t) => t.name)
/** The one MCP revision the binding speaks (ATIP-0012 1.1). */
const MCP_REVISION = "2026-07-28"
const TASKS = "io.modelcontextprotocol/tasks"
const SKILLS = "io.modelcontextprotocol/skills"

// ---- the `schema` operation's answers (ATIP-0022 1) ----
/** The ids valid where a request stopped (ATIP-0018 1.2): the operation ids of a collection, or the root operations and collection names. */
function expectedAt(cat: Catalog, named: string | undefined): string[] {
  const collection = named === undefined ? undefined : splitId(named).collection ?? named
  if (collection !== undefined && cat.collections.has(collection)) return asList(cat.collections.get(collection)?.operations).map((e) => String(prop(e, "operation")))
  const roots = opIds(cat).filter((id) => splitId(id).collection === undefined)
  return [...roots, ...asList(cat.tree.collections).map((c) => String(prop(c, "collection")))]
}
/** What the `schema` operation answers for `args` (ATIP-0022 1), from a catalog: the `data` of the answer, or the failure code, field and reason when nothing answers. */
function expectedSchemaData(cat: Catalog, args: JO): { data?: JO; code?: string; field?: string } {
  const has = (k: string) => args[k] !== undefined && args[k] !== false
  if (has("errors")) return { data: { kind: "errors", errors: cat.errors } }
  if (has("warnings")) return { data: { kind: "warnings", warnings: cat.warnings } }
  if (has("error")) {
    const entry = cat.errors.find((e) => e.code === args.error)
    return entry ? { data: { kind: "error", error: entry } } : { code: "INPUT_INVALID", field: "/error" }
  }
  if (has("warning")) {
    const entry = cat.warnings.find((e) => e.code === args.warning)
    return entry ? { data: { kind: "warning", warning: entry } } : { code: "INPUT_INVALID", field: "/warning" }
  }
  if (has("collection")) {
    const c = cat.collections.get(String(args.collection))
    return c ? { data: collectionDocument(c) } : { code: "OPERATION_NOT_FOUND", field: "/collection" }
  }
  if (has("operation")) {
    const id = String(args.operation)
    if (args.schemas === true) {
      const answer = cat.schemas.get(id)
      if (answer) return { data: answer }
      return cat.collections.has(id) ? { code: "INPUT_INVALID", field: "/schemas" } : { code: "OPERATION_NOT_FOUND", field: "/operation" }
    }
    if (cat.ops.has(id)) return { data: cat.ops.get(id) as JO }
    if (cat.collections.has(id)) return { data: collectionDocument(cat.collections.get(id) as JO) }
    return { code: "OPERATION_NOT_FOUND", field: "/operation" }
  }
  return { data: cat.binding === "mcp" || cat.tree.groups !== undefined ? shortTree(cat.tree) : cat.tree }
}
/** The tree without the entries of collections' operations, which the answer on MCP, and that of a tool with groups, may leave out, all of them (ATIP-0022 3.1). */
const shortTree = (tree: JO): JO => ({ ...tree, operations: objects(tree.operations).filter((e) => splitId(String(e.operation)).collection === undefined) })
const collectionDocument = (c: JO): JO => c

// ---- user schemas (an operation's `schemas`) read with zod ----
const compiled = new Map<string, z.ZodType>()
/** The zod shape of `root`, a schema whose `#/schemas/X` refs resolve in `schemas` and whose `https://atip.chorok.dev/2/…` refs resolve in the contract. Throws when zod cannot read it. */
function compileUser(root: SchemaNode, schemas: JO): z.ZodType {
  const key = canonical([root, schemas])
  const hit = compiled.get(key)
  if (hit) return hit
  const fix = (schema: J): SchemaNode => {
    const copy = clone(schema) as SchemaNode
    walkSchemas(copy as JO, (node) => {
      if (typeof node.$ref !== "string") return
      const local = /^#\/schemas\/([^/]+)$/.exec(node.$ref)
      if (local) {
        if (!Object.hasOwn(schemas, local[1])) throw new Error(`can't resolve reference ${node.$ref}`)
        node.$ref = `#/$defs/S__${local[1]}`
        return
      }
      const m = REF.exec(node.$ref)
      if (!m || (m[1] === undefined && m[2] === undefined) || !loaded.has(`${m[1]}.schema.json`)) throw new Error(`can't resolve reference ${node.$ref}`)
      node.$ref = `#/$defs/${m[1]}${m[2] !== undefined ? `__${m[2]}` : ""}`
    })
    return copy
  }
  const defs: Record<string, SchemaNode> = { ...bundled }
  for (const [name, schema] of Object.entries(schemas)) defs[`S__${name}`] = fix(schema)
  const made = compile(fix(root), defs)
  compiled.set(key, made)
  return made
}
/** The validator of one named schema of an operation's `schemas` answer. */
const namedShape = (schemas: JO, name: string): z.ZodType => compileUser({ $ref: `#/schemas/${name}` }, schemas)

// ---- checks of the arguments of an operation ----
const NUMERIC_KEYWORDS = ["minimum", "maximum", "exclusiveMinimum", "exclusiveMaximum", "multipleOf"]
const STRING_KEYWORDS = ["minLength", "maxLength", "pattern"]
const STRUCTURAL_KEYWORDS = ["type", "enum", "const", "properties", "required", "additionalProperties", "items"]
const DOMAIN_ANNOTATIONS = ["title", "description", "$comment", "format"]
const DOMAIN_KEYWORDS: Record<string, string[]> = {
  integer: NUMERIC_KEYWORDS,
  number: NUMERIC_KEYWORDS,
  string: STRING_KEYWORDS,
  path: STRING_KEYWORDS,
  json: [...NUMERIC_KEYWORDS, ...STRING_KEYWORDS, ...STRUCTURAL_KEYWORDS, ...LIST_BOUNDS],
}

/**
 * The I-Regexp (RFC 9485) syntax of the body of a domain pattern, with the restrictions of ATIP-0020 3: no `|` outside
 * parentheses, no `.`, `^` or `$` outside a character class, no `\-` outside a class, no `&&` or `~~` inside one; besides the
 * general categories, the one binary property `White_Space`. Returns the first problem, or undefined.
 */
function iregexpProblem(body: string): string | undefined {
  const cps = [...body]
  let i = 0
  const SINGLE_ESCAPES = new Set(["(", ")", "*", "+", "-", ".", "?", "[", "\\", "]", "^", "n", "r", "t", "{", "|", "}"])
  const CATEGORY = /^(L[lmotu]?|M[cen]?|N[dlo]?|P[cdefios]?|Z[lps]?|S[ckmo]?|C[cfno]?)$/
  class Bad extends Error {}
  const fail = (what: string): never => {
    throw new Bad(`${what} at offset ${i}`)
  }
  const isCategory = () => cps[i] === "\\" && (cps[i + 1] === "p" || cps[i + 1] === "P")
  const escape = (inClass: boolean) => {
    if (isCategory()) {
      if (cps[i + 2] !== "{") fail("\\p without {")
      const end = cps.indexOf("}", i + 3)
      if (end < 0) fail("unclosed \\p{")
      const name = cps.slice(i + 3, end).join("")
      if (name !== "White_Space" && !CATEGORY.test(name)) fail(`unknown category ${name}`)
      i = end + 1
      return
    }
    const c = cps[i + 1]
    if (c === undefined || !SINGLE_ESCAPES.has(c)) fail(`escape \\${c ?? ""} is not I-Regexp`)
    if (c === "-" && !inClass) fail("\\- outside a character class")
    i += 2
  }
  const classChar = (): boolean => {
    const c = cps[i]
    if (c === "\\") {
      escape(true)
      return true
    }
    if (c === undefined || c === "-" || c === "[" || c === "]") return false
    if ((c === "&" || c === "~") && cps[i + 1] === c) fail(`${c}${c} in a character class (a set operation in Rust)`)
    i++
    return true
  }
  const charClass = () => {
    i++
    if (cps[i] === "^") i++
    let items = 0
    if (cps[i] === "-") {
      i++
      items++
    }
    while (cps[i] !== "]") {
      if (cps[i] === undefined) fail("unclosed [")
      if (isCategory()) escape(true)
      else if (cps[i] === "-" && cps[i + 1] === "]") i++
      else {
        if (!classChar()) fail(`${cps[i]} in a character class`)
        if (cps[i] === "-" && cps[i + 1] !== "]") {
          i++
          if (isCategory() || !classChar()) fail("bad range")
        }
      }
      items++
    }
    if (!items) fail("empty character class")
    i++
  }
  const digits = () => {
    if (!/[0-9]/.test(cps[i] ?? "")) fail("quantifier without digits")
    while (/[0-9]/.test(cps[i] ?? "")) i++
  }
  const quantifier = () => {
    const c = cps[i]
    if (c === "*" || c === "+" || c === "?") i++
    else if (c === "{") {
      i++
      digits()
      if (cps[i] === ",") {
        i++
        if (/[0-9]/.test(cps[i] ?? "")) digits()
      }
      if (cps[i] !== "}") fail("unclosed {")
      i++
    }
  }
  const alternatives = (depth: number) => {
    branch(depth)
    while (cps[i] === "|") {
      if (depth === 0) fail("| outside parentheses")
      i++
      branch(depth)
    }
  }
  const branch = (depth: number) => {
    while (i < cps.length && cps[i] !== "|" && cps[i] !== ")") {
      const c = cps[i]
      if (c === "(") {
        i++
        alternatives(depth + 1)
        if (cps[i] !== ")") fail("unclosed (")
        i++
      } else if (c === "[") charClass()
      else if (c === "\\") escape(false)
      else if (c === ".") fail(". outside a character class")
      else if (c === "^" || c === "$") fail(`${c} outside a character class`)
      else if ("*+?{}]".includes(c)) fail(`${c} without an atom`)
      else i++
      quantifier()
    }
  }
  try {
    alternatives(0)
    if (i < cps.length) fail(`unmatched ${cps[i]}`)
  } catch (e) {
    if (e instanceof Bad) return e.message
    throw e
  }
  return undefined
}


const DOM = {
  type: rule("domain.value-type"),
  keyword: rule("domain.keyword"),
  pattern: rule("domain.pattern"),
  safe: rule("domain.safe-integer"),
}
/** ATIP-0020, ATIP-0019 2: a domain keeps to its value type's profile; patterns have the I-Regexp form; integer bounds are safe. */
function domainProblems(type: string, domain: JO, where: string, out: string[], nested = false): void {
  const allowed = DOMAIN_KEYWORDS[type]
  if (!allowed) return void out.push(bad(DOM.type, `${where}: a ${type} argument has no domain`))
  for (const [key, value] of Object.entries(domain)) {
    if (DOMAIN_ANNOTATIONS.includes(key)) continue
    if (!allowed.includes(key)) {
      out.push(bad(DOM.keyword, `${where}: domain keyword ${key} is outside the profile of ${type} (ATIP-0020 2)`))
      continue
    }
    if (key === "pattern") {
      const pattern = String(value)
      const body = pattern.startsWith("^") && pattern.endsWith("$") && pattern.length >= 2 ? pattern.slice(1, -1) : undefined
      const problem = body === undefined ? "is not ^…$" : iregexpProblem(body)
      if (problem) out.push(bad(DOM.pattern, `${where}: pattern ${pattern} ${problem} (ATIP-0020 3)`))
    }
    if (type === "integer" && NUMERIC_KEYWORDS.includes(key) && key !== "multipleOf" && (typeof value !== "number" || Math.abs(value) > SAFE))
      out.push(bad(DOM.safe, `${where}: integer bound ${key} ${String(value)} is outside ±(2^53-1) (ATIP-0019 2)`))
    if (type === "json" && !nested && key === "properties" && isObject(value))
      for (const [name, child] of Object.entries(value)) if (isObject(child)) domainProblems("json", child, `${where}.${name}`, out, true)
    if (type === "json" && (key === "items" || key === "additionalProperties") && isObject(value)) domainProblems("json", value, `${where}.${key}`, out, true)
  }
}

/** The value an argument has when the caller leaves it out: its declared `default`, `false` for a boolean (ATIP-0019 1.1). */
const defaultOf = (args: JO[] | undefined, name: string): J | undefined => {
  const a = args?.find((x) => x.name === name)
  if (!a) return args === undefined ? false : undefined
  return a.default !== undefined ? (a.default as J) : argType(a) === "boolean" ? false : undefined
}
/** Whether `doc` gives the argument `name`: present with a value other than the argument's default (ATIP-0023 1.1). */
const given = (doc: JO, name: string, args?: JO[]) => Object.hasOwn(doc, name) && !same(doc[name], defaultOf(args, name))

const CON = {
  names: rule("input.constraint"),
  pair: rule("input.commit-digest"),
}
/** The stateless relations of an operation (`constraints` and the reserved pair `commit` and `planDigest`) over one input document. */
function constraintProblems(op: JO, args: JO[], doc: JO): string[] {
  const out: string[] = []
  const names = new Set(args.map((a) => String(a.name)))
  for (const c of asList(op.constraints)) {
    if (!isObject(c)) continue
    const list = asList(c.names).map(String)
    const n = list.filter((x) => given(doc, x, args)).length
    if (c.rule === "atLeastOne" && n < 1) out.push(bad(CON.names, `none of ${list.join(", ")} is given (atLeastOne)`))
    if (c.rule === "exactlyOne" && n !== 1) out.push(bad(CON.names, `${n} of ${list.join(", ")} are given (exactlyOne)`))
    if (c.rule === "atMostOne" && n > 1) out.push(bad(CON.names, `${n} of ${list.join(", ")} are given (atMostOne)`))
    if ((c.rule === "requires" || c.rule === "forbids") && isObject(c.if)) {
      const cond = c.if
      const holds = conditionHolds(cond, doc, args)
      if (holds && c.rule === "requires") for (const t of asList(c.require)) if (!given(doc, String(t), args)) out.push(bad(CON.names, `${String(cond.name)} requires ${String(t)}`))
      if (holds && c.rule === "forbids") for (const t of asList(c.forbid)) if (given(doc, String(t), args)) out.push(bad(CON.names, `${String(cond.name)} forbids ${String(t)}`))
    }
  }
  if (names.has("commit") && names.has("planDigest")) {
    const commit = given(doc, "commit", args)
    // where the plan is remembered, a commit may leave its digest out (ATIP-0041 1.6)
    if (commit !== given(doc, "planDigest", args) && !(commit && isObject(op.planMemory))) out.push(bad(CON.pair, "commit and planDigest require each other"))
  }
  return out
}
/** Whether the `if` of a `requires` or `forbids` constraint holds: its argument is given and, with `in`, has one of those values. */
const conditionHolds = (cond: JO, doc: JO, args?: JO[]): boolean =>
  given(doc, String(cond.name), args) && (cond.in === undefined || [doc[String(cond.name)]].flat().some((v) => asList(cond.in).includes(v)))

/** The arguments a caller can add to `doc` to satisfy a constraint of `op` that it breaks and that refuses with `error`'s code (ATIP-0023 1.1), or, where a finer input code takes the place of `MISSING_ARGUMENT` (ATIP-0002 4.2), the required arguments it lacks. */
function addableArguments(op: JO, args: JO[], doc: JO, error: JO): string[] {
  const names = args.map((a) => String(a.name))
  const unnamed = error.code === "INPUT_INVALID" && error.reason === "CONSTRAINT"
  const out: string[] = []
  if (unnamed && names.includes("commit") && names.includes("planDigest") && given(doc, "commit", args) !== given(doc, "planDigest", args)) out.push(given(doc, "commit", args) ? "planDigest" : "commit")
  for (const c of asList(op.constraints)) {
    if (!isObject(c) || !(typeof c.code === "string" ? c.code === error.code : unnamed)) continue
    const listed = asList(c.names).map(String)
    if ((c.rule === "atLeastOne" || c.rule === "exactlyOne") && !listed.some((x) => given(doc, x, args))) out.push(...listed)
    if (c.rule === "requires" && isObject(c.if) && conditionHolds(c.if, doc, args)) out.push(...asList(c.require).map(String).filter((t) => !given(doc, t, args)))
  }
  const code = String(error.code)
  if (!CORE_CODES[code] && ["INVALID", "REQUIRED"].includes(String(conditionOf(code)))) out.push(...args.filter((a) => a.required === true && !Object.hasOwn(doc, String(a.name))).map((a) => String(a.name)))
  return out
}

// ---- the query profile of a request (ATIP-0031 and ATIP-0032) and the rules on `id` and `parent` (ATIP-0018 1.4) ----
const QRY = {
  conditions: rule("query.limit-conditions"),
  depth: rule("query.limit-depth"),
  listItems: rule("query.limit-list-items"),
  maxLimit: rule("query.max-limit"),
  unknownField: rule("query.unknown-field"),
  operator: rule("query.operator-not-allowed"),
  operand: rule("query.operand"),
  nullValue: rule("query.null"),
  empty: rule("query.empty"),
  bareArray: rule("query.bare-array"),
  sort: rule("query.sort-not-allowed"),
  sortTwice: rule("query.sort-duplicate"),
  relation: rule("query.relation-not-allowed"),
  option: rule("query.include-option"),
  includeFields: rule("query.include-fields"),
  layers: rule("query.layered-schema"),
}
const IDR = {
  idPattern: rule("id.pattern"),
  idDot: rule("id.dot-segment"),
  idVerb: rule("id.verb-collision"),
  parentPattern: rule("parent.pattern"),
  parentDot: rule("parent.dot-segment"),
  parentVerb: rule("parent.verb-collision"),
}
/** The verbs of the actions with `on: "collection"` of a collection. */
const collectionActionVerbs = (cat: Catalog, collection: string | undefined): string[] =>
  asList(collection === undefined ? undefined : cat.collections.get(collection)?.operations)
    .filter((e): e is JO => isObject(e) && e.on === "collection")
    .map((e) => splitId(String(e.operation)).verb)
/** The pattern, dot-segment and R2 rules on `id` and `parent` (ATIP-0018 1.4, 1.3), for a value that is a string. */
function identifierProblems(cat: Catalog, op: JO, doc: JO): string[] {
  const out: string[] = []
  const own = splitId(String(op.operation)).collection
  const parent = own === undefined ? undefined : (cat.collections.get(own)?.parent as string | undefined)
  for (const [name, patternRule, dotRule, verbRule, scope] of [
    ["id", IDR.idPattern, IDR.idDot, IDR.idVerb, own],
    ["parent", IDR.parentPattern, IDR.parentDot, IDR.parentVerb, parent],
  ] as const) {
    const value = doc[name]
    if (typeof value !== "string") continue
    if (!new RegExp(ID_PATTERN).test(value)) out.push(bad(patternRule, `/${name} ${JSON.stringify(value)} does not match ${ID_PATTERN}`))
    else if (value === "." || value === "..") out.push(bad(dotRule, `/${name} is ${JSON.stringify(value)}, a dot-segment`))
    else if (collectionActionVerbs(cat, scope).includes(value)) out.push(bad(verbRule, `/${name} ${value} is the verb of an action on ${String(scope)} (R2)`))
  }
  return out
}
/** The target collections' registry for the options of one relation. */
const relationOf = (query: JO, name: string): JO | undefined => asList(query.relations).find((r): r is JO => isObject(r) && r.name === name)

/** Counts `where` against the limits (ATIP-0031 4): conditions, depth, list lengths. */
function whereLimits(where: J, limits: JO, at: string): { conditions: number; problems: string[] } {
  const problems: string[] = []
  let conditions = 0
  let deepest = 0
  const walk = (node: J, depth: number, pointer: string) => {
    if (!isObject(node)) return
    deepest = Math.max(deepest, depth)
    for (const [key, value] of Object.entries(node)) {
      const here = `${pointer}/${escapePointer(key)}`
      if (key === "$and" || key === "$or") {
        if (Array.isArray(value)) {
          if (value.length > Number(limits.listItems)) problems.push(bad(QRY.listItems, `${here} has ${value.length} items, over listItems ${String(limits.listItems)}`))
          value.forEach((v, i) => walk(v, depth + 1, `${here}/${i}`))
        }
      } else if (key === "$not") walk(value, depth + 1, here)
      else if (isObject(value)) {
        for (const [op, operand] of Object.entries(value)) {
          conditions++
          if ((op === "$in" || op === "$nin") && Array.isArray(operand) && operand.length > Number(limits.listItems))
            problems.push(bad(QRY.listItems, `${here}/${op} has ${operand.length} items, over listItems ${String(limits.listItems)}`))
        }
      } else conditions++
    }
  }
  walk(where, 0, at)
  if (deepest > Number(limits.depth)) problems.push(bad(QRY.depth, `${at} is ${deepest} logical operators deep, over depth ${String(limits.depth)}`))
  return { conditions, problems }
}
/** The limit violations of a request's `where` and `include.<relation>.where`, `INPUT_TOO_LARGE` before anything else (ATIP-0024 1.1 step 2). */
function limitProblems(cat: Catalog, op: JO, doc: JO): string[] {
  const query = queryOf(cat, op)
  if (!query || !isObject(query.limits)) return []
  const out: string[] = []
  let conditions = 0
  if (doc.where !== undefined) {
    const r = whereLimits(doc.where, query.limits, "/where")
    conditions += r.conditions
    out.push(...r.problems)
  }
  if (isObject(doc.include))
    for (const [name, options] of Object.entries(doc.include)) {
      const decl = relationOf(query, name)
      const tq = decl ? cat.collections.get(String(decl.collection))?.query : undefined
      if (!isObject(options) || options.where === undefined || !isObject(tq) || !isObject(tq.limits)) continue
      const r = whereLimits(options.where, tq.limits, `/include/${name}/where`)
      conditions += r.conditions
      out.push(...r.problems)
    }
  if (conditions > Number(query.limits.conditions)) out.push(bad(QRY.conditions, `${conditions} conditions, over conditions ${String(query.limits.conditions)}`))
  return out
}

/** Whether `value` is a valid scalar operand of the field: its type, `possibleValues` and `domain`. */
const scalarFits = (f: JO, value: J): boolean => value !== null && typeof value !== "object" && rejection(shapeOf(scalarSchema(f)), value) === undefined
/** One field's condition (ATIP-0031 2, 3). */
function conditionProblems(f: JO, value: J, pointer: string): string[] {
  const name = String(f.name)
  const operators = asList(f.operators).map(String)
  if (Array.isArray(value)) return [bad(QRY.bareArray, `${pointer} is an array; use $in or $contains`)]
  if (!isObject(value)) {
    if (!operators.includes("$eq")) return [bad(QRY.operator, `${pointer}: ${name} takes no bare value; its operators are ${operators.join(" ")}`)]
    return scalarFits(f, value) ? [] : [bad(QRY.operand, `${pointer} is not a value of ${name}`)]
  }
  const keys = Object.keys(value)
  if (keys.length === 0) return [bad(QRY.empty, `${pointer} is an empty condition`)]
  const out: string[] = []
  for (const k of keys) {
    const here = `${pointer}/${k}`
    const operand = value[k]
    if (!operators.includes(k)) {
      out.push(bad(QRY.operator, `${here}: ${k} is not an operator of ${name} (${operators.join(" ")})`))
      continue
    }
    if (k === "$exists") {
      if (typeof operand !== "boolean") out.push(bad(QRY.operand, `${here} is true or false`))
    } else if (k === "$in" || k === "$nin") {
      if (!Array.isArray(operand) || operand.length === 0) out.push(bad(operand === undefined || Array.isArray(operand) ? QRY.empty : QRY.operand, `${here} is a non-empty array`))
      else if (new Set(operand.map((v) => canonical(v))).size !== operand.length || !operand.every((v) => scalarFits(f, v))) out.push(bad(QRY.operand, `${here} holds unique values of ${name}`))
    } else if (k === "$contains") {
      const ok = f.repeatable === true ? scalarFits(f, operand) : typeof operand === "string" && operand.length >= 1
      if (!ok) out.push(bad(QRY.operand, `${here} is not a valid operand of $contains on ${name}`))
    } else if (k === "$startsWith") {
      if (typeof operand !== "string" || operand.length < 1) out.push(bad(QRY.operand, `${here} is a non-empty string`))
    } else if (!scalarFits(f, operand)) out.push(bad(QRY.operand, `${here} is not a value of ${name}`))
  }
  return out
}
function hasNull(value: J, pointer: string): string | undefined {
  if (value === null) return pointer
  if (Array.isArray(value)) return value.map((v, i) => hasNull(v, `${pointer}/${i}`)).find((p) => p !== undefined)
  if (isObject(value)) return Object.entries(value).map(([k, v]) => hasNull(v, `${pointer}/${escapePointer(k)}`)).find((p) => p !== undefined)
  return undefined
}
/** A `where` object against a registry (ATIP-0031 2, 3). */
function whereProblems(query: JO, where: J, pointer: string, root = true): string[] {
  if (!isObject(where)) return [bad("input.invalid-value", `${pointer} is an object`)]
  if (!root && Object.keys(where).length === 0) return [bad(QRY.empty, `${pointer} is an empty where object below the root (ATIP-0031 3 rule 5)`)]
  const out: string[] = []
  const fields = asList(query.fields) as JO[]
  for (const [key, value] of Object.entries(where)) {
    const here = `${pointer}/${escapePointer(key)}`
    if (key.startsWith("$")) {
      if (!LOGICAL_OPERATORS.includes(key)) {
        out.push(bad(QRY.operator, `${here}: ${key} is none of $and, $or, $not`))
        continue
      }
      if (key === "$not") {
        if (isObject(value) && Object.keys(value).length === 0) out.push(bad(QRY.empty, `${here} is empty`))
        else out.push(...whereProblems(query, value, here, false))
      } else if (!Array.isArray(value) || value.length === 0) out.push(bad(QRY.empty, `${here} is a non-empty array of where objects`))
      else value.forEach((v, i) => out.push(...whereProblems(query, v, `${here}/${i}`, false)))
      continue
    }
    const f = fields.find((x) => x.name === key)
    if (!f) out.push(bad(QRY.unknownField, `${here}: ${key} is no queryable field (${fields.map((x) => String(x.name)).join(" ")})`))
    else out.push(...conditionProblems(f, value, here))
  }
  return out
}
/** The selectable paths of a relation's target for `include.<relation>.fields`: the relation's declared `fields`, else the target's selectable paths. */
function relationSelectable(cat: Catalog, decl: JO): string[] {
  if (Array.isArray(decl.fields)) return decl.fields.map(String)
  const t = targetFields(cat, String(decl.collection))
  return [...(t?.paths ?? []), ...(t?.keep ?? [])]
}
/** `where`, `sort` and `include` of a request against the collection's `query` (ATIP-0031 2 to 5 and ATIP-0032 2). */
function queryProblems(cat: Catalog, op: JO, doc: JO): string[] {
  const query = queryOf(cat, op)
  if (!query) return []
  const out: string[] = []
  const fields = asList(query.fields) as JO[]
  if (doc.where !== undefined) {
    const nullAt = hasNull(doc.where, "/where")
    if (nullAt !== undefined) out.push(bad(QRY.nullValue, `${nullAt} is null`))
    else out.push(...whereProblems(query, doc.where, "/where"))
  }
  if (Array.isArray(doc.sort)) {
    const sortable = new Set(["id", ...fields.filter((f) => f.sortable === true).map((f) => String(f.name))])
    const seen = new Set<string>()
    doc.sort.forEach((entry, i) => {
      if (typeof entry !== "string") return
      const path = entry.startsWith("-") ? entry.slice(1) : entry
      if (!sortable.has(path)) out.push(bad(QRY.sort, `/sort/${i}: ${path} is not sortable (${[...sortable].join(" ")})`))
      else if (seen.has(path)) out.push(bad(QRY.sortTwice, `/sort/${i}: ${path} appears twice`))
      seen.add(path)
    })
  }
  if (isObject(doc.include)) {
    for (const [name, options] of Object.entries(doc.include)) {
      const decl = relationOf(query, name)
      if (!decl) {
        out.push(bad(QRY.relation, `/include/${name}: no such relation (${asList(query.relations).map((r) => String(prop(r, "name"))).join(" ")})`))
        continue
      }
      if (!isObject(options)) {
        out.push(bad("input.invalid-value", `/include/${name} is an object`))
        continue
      }
      for (const key of Object.keys(options)) if (!["fields", "where", "limit"].includes(key)) out.push(bad(QRY.option, `/include/${name}/${key}: a relation takes fields, where and limit`))
      const many = decl.many === true
      const target = cat.collections.get(String(decl.collection))
      if (options.where !== undefined && (!many || !isObject(target?.query))) out.push(bad(QRY.option, `/include/${name}/where: only on a relation with many whose target has a query`))
      else if (options.where !== undefined) {
        const nullAt = hasNull(options.where, `/include/${name}/where`)
        out.push(...(nullAt !== undefined ? [bad(QRY.nullValue, `${nullAt} is null`)] : whereProblems(target?.query as JO, options.where, `/include/${name}/where`)))
      }
      if (options.limit !== undefined) {
        if (!many) out.push(bad(QRY.option, `/include/${name}/limit: only on a relation with many`))
        else if (!Number.isInteger(options.limit) || Number(options.limit) < 1) out.push(bad(INP.value, `/include/${name}/limit is an integer of at least 1`))
      }
      if (options.fields !== undefined && !Array.isArray(options.fields)) out.push(bad(INP.value, `/include/${name}/fields is a list of field paths`))
      else if (Array.isArray(options.fields)) {
        const selectable = relationSelectable(cat, decl)
        options.fields.forEach((p, i) => {
          if (typeof p !== "string") out.push(bad(INP.value, `/include/${name}/fields/${i} is a field path`))
          else if (!selectable.includes(p)) out.push(bad(QRY.includeFields, `/include/${name}/fields/${i}: ${p} is not selectable (${selectable.join(" ")})`))
        })
      }
    }
  }
  return out
}
/** `maxLimit` on `limit`, then on `include.<relation>.limit` in the order `query.relations` declares the relations (ATIP-0024 1.1 step 2 (d)); a `limit` that is no integer of at least 1 is the query profile's. */
function maxLimitProblems(cat: Catalog, op: JO, doc: JO): string[] {
  const query = queryOf(cat, op)
  if (!query) return []
  const out: string[] = []
  const maxLimit = prop(query.limits, "maxLimit")
  if (typeof doc.limit === "number" && typeof maxLimit === "number" && doc.limit > maxLimit) out.push(bad(QRY.maxLimit, `/limit ${doc.limit} is over maxLimit ${maxLimit}`))
  if (isObject(doc.include))
    for (const decl of objects(query.relations)) {
      const name = String(decl.name)
      const options = doc.include[name]
      if (isObject(options) && typeof options.limit === "number" && decl.maxLimit !== undefined && options.limit > Number(decl.maxLimit)) out.push(bad(QRY.maxLimit, `/include/${name}/limit ${options.limit} is over maxLimit ${String(decl.maxLimit)}`))
    }
  return out
}

/** The classes of the failures of `Input`: which kind of refusal a zod issue is. */
const INP = {
  unknown: rule("input.unknown-argument"),
  missing: rule("input.missing-argument"),
  value: rule("input.invalid-value"),
}
/** Why `doc` is not a complete input document of `op`: limits, identifiers, the query profile, `Input`, the constraints; `missing` names the required arguments a hint leaves to the caller. */
function inputProblems(cat: Catalog, op: JO, doc: JO, missing: string[] = []): string[] {
  const args = fullArguments(op, cat)
  const limits = limitProblems(cat, op, doc)
  if (limits.length) return limits
  const ids = identifierProblems(cat, op, doc)
  if (ids.length) return ids
  const query = queryProblems(cat, op, doc)
  if (query.length) return query
  const maxLimits = maxLimitProblems(cat, op, doc)
  if (maxLimits.length) return maxLimits
  const input = deriveInput(args, queryOf(cat, op))
  const props = input.properties as JO
  for (const name of ["where", "include"]) if (Object.hasOwn(props, name)) props[name] = { type: "object" }
  if (missing.length) input.required = asList(input.required).filter((n) => !missing.includes(String(n)))
  const parsed = compile(input, {}).safeParse(doc)
  if (!parsed.success) {
    // `Input` as required arguments first, then unknown keys, then values (ATIP-0024 1.1 step 2 (e)); within a class the deepest issue first
    const rank = (i: Issue) => (i.code === "unrecognized_keys" ? 1 : /received undefined/.test(i.message) ? 0 : 2)
    const issue = issuesOf(parsed.error).toSorted((a, b) => rank(a) - rank(b))[0]
    // (b) judged the strings: an `id` or `parent` that is no string is a value of the wrong type, like any argument's (ATIP-0018 1.4)
    const id = issue.code === "unrecognized_keys" ? INP.unknown : /received undefined/.test(issue.message) ? INP.missing : INP.value
    return [bad(id, `${issue.at || "/"} ${issue.message} (Input)`)]
  }
  const constraints = missing.length ? [] : constraintProblems(op, args, doc)
  if (constraints.length) return constraints
  if (!missing.length) {
    const schemas = deriveOperationSchemas(cat, op)
    const layered = clone(doc)
    for (const name of ["where", "include"]) {
      if (layered[name] === undefined) continue
      const why = rejection(compileUser({ $ref: `#/schemas/${name === "where" ? "Where" : "Include"}` }, schemas), layered[name])
      if (why) return [bad(QRY.layers, `/${name} breaks the layered schema the registry derives: ${why}`)]
    }
  }
  return []
}

// ---- the catalog: ATIP-0022 7 and the rules of each binding's catalog ----
const CAT = {
  default: rule("cat.default-member"),
  queryRelationMaxMissing: rule("cat.query-relation-max-limit-missing"),
  opTwice: rule("cat.operation-twice"),
  schemaMissing: rule("cat.schema-missing"),
  skillsMissing: rule("cat.skills-missing"),
  noDocument: rule("cat.operation-without-document"),
  noEntry: rule("cat.document-without-entry"),
  summary: rule("cat.entry-differs"),
  collectionUndeclared: rule("cat.collection-undeclared"),
  collectionNoDocument: rule("cat.collection-without-document"),
  collectionDiffers: rule("cat.collection-document-differs"),
  collectionOperations: rule("cat.collection-operations"),
  collectionOrder: rule("cat.collection-order"),
  r1: rule("cat.r1-root-is-collection"),
  r2: rule("cat.r2-id-verb"),
  r3: rule("cat.r3-action-is-child"),
  r4: rule("cat.r4-collection-twice"),
  r5: rule("cat.r5-reserved-name"),
  atipPrefix: rule("cat.atip-prefix-reserved"),
  r5Child: rule("cat.r5-skills-child-collection"),
  parentMissing: rule("cat.parent-missing"),
  parentNested: rule("cat.parent-has-parent"),
  parentSingleton: rule("cat.parent-singleton"),
  parentArgument: rule("cat.parent-argument"),
  singletonVerb: rule("cat.singleton-verb"),
  verbEffect: rule("cat.verb-effect"),
  verbId: rule("cat.verb-id"),
  deleteArguments: rule("cat.delete-arguments"),
  dryRun: rule("cat.dry-run"),
  actionOn: rule("cat.action-on"),
  listOutput: rule("cat.list-output"),
  itemSchema: rule("cat.item-schema"),
  queryField: rule("cat.query-field"),
  queryOperators: rule("cat.query-operators"),
  querySortable: rule("cat.query-sortable-repeatable"),
  queryDefaultSort: rule("cat.query-default-sort"),
  queryRelation: rule("cat.query-relation"),
  queryRelationMax: rule("cat.query-relation-max-limit"),
  queryRelationDefaultLimit: rule("cat.query-relation-default-limit"),
  queryRelationTargetList: rule("cat.query-relation-target-list"),
  groupCollectionUnknown: rule("tree.group-collection-unknown"),
  groupCollectionTwice: rule("tree.group-collection-twice"),
  groupTwice: rule("tree.group-twice"),
  guideUnknown: rule("collection.guide-unknown"),
  queryArguments: rule("cat.query-arguments"),
  layers: rule("cat.query-layers"),
  argId: rule("cat.argument-ends-in-id"),
  argForbidden: rule("cat.argument-name-reserved-for-cli"),
  argReserved: rule("cat.reserved-shape"),
  argBoolean: rule("cat.boolean-argument"),
  argRequiredDefault: rule("cat.required-with-default"),
  argEnumDefault: rule("cat.enum-default"),
  argDefaultDomain: rule("cat.default-outside-domain"),
  argTwice: rule("cat.argument-twice"),
  argUnknown: rule("cat.argument-unknown-reference"),
  argFields: rule("cat.fields-listed-and-implied"),
  argShared: rule("cat.argument-shared-and-full"),
  argType: rule("cat.argument-type-differs"),
  argUnused: rule("cat.shared-argument-unused"),
  cliVariadic: rule("cat.cli-variadic"),
  cliCount: rule("cat.cli-count"),
  cliValueName: rule("cat.cli-value-name"),
  cliCommaList: rule("cat.cli-comma-list"),
  cliPosition: rule("cat.cli-position-gap"),
  cliShort: rule("cat.cli-short-twice"),
  cliMember: rule("cat.cli-member-on-other-binding"),
  pathArgument: rule("cat.path-argument-without-file-system"),
  idempotency: rule("cat.idempotency"),
  idempotencyReconcile: rule("cat.idempotency-required-code"),
  async: rule("cat.async"),
  asyncArguments: rule("cat.async-monitor-arguments"),
  commit: rule("cat.commit-digest-pair"),
  cursor: rule("cat.cursor-without-limit"),
  listPaging: rule("cat.list-without-paging"),
  batch: rule("cat.batch"),
  outputs: rule("cat.outputs"),
  outputsTold: rule("cat.outputs-not-told-apart"),
  errorImplied: rule("cat.implied-code-listed"),
  errorUnregistered: rule("cat.code-unregistered"),
  constraintName: rule("cat.constraint-names-unknown"),
  constraintTwice: rule("cat.constraint-twice"),
  constraintCode: rule("cat.constraint-code-unlisted"),
  constraintIn: rule("cat.constraint-in"),
  validator: rule("cat.validator"),
  example: rule("cat.example-invalid"),
  noSchemas: rule("cat.schemas-missing"),
  inputMissing: rule("cat.input-missing"),
  inputDiffers: rule("cat.input-differs"),
  schemaRef: rule("cat.schema-ref"),
  schemaUnreached: rule("cat.schema-unreached"),
  schemaSubset: rule("cat.schema-dialect-subset"),
  schemaCompile: rule("cat.schema-does-not-compile"),
  rejects: rule("cat.rejects"),
  fieldsDefault: rule("fields.default-not-in-paths"),
  fieldsKeep: rule("fields.keep-also-path"),
  fieldsRecords: rule("fields.records-leave-declared"),
  fieldsPath: rule("fields.path-undeclared"),
  fieldsArray: rule("fields.path-array-brackets"),
  fieldsSpelling: rule("fields.path-spelling"),
  fieldsCut: rule("fields.cut-node-not-projectable"),
  registryTwice: rule("registry.code-twice"),
  registryRetired: rule("registry.code-of-atip1"),
  registryCore: rule("registry.core-code-fixed"),
  registryGrammar: rule("registry.code-grammar"),
  registryRefused: rule("registry.refused-differs-from-condition"),
  registryRetryable: rule("registry.retryable-differs-from-condition"),
  registryVerdict: rule("registry.verdict"),
  registryReason: rule("registry.reason-twice"),
  registryMissing: rule("registry.core-code-missing"),
  warningTwice: rule("registry.warning-twice"),
}

/** The operators ATIP-0031 2 allows for a field of its type. */
function allowedOperators(f: JO): string[] {
  if (f.repeatable === true) return ["$exists", "$contains"]
  const type = argType(f)
  const eq = ["$eq", "$ne", "$in", "$nin", "$exists"]
  if (type === "enum") return eq
  if (type === "boolean") return ["$eq", "$ne", "$exists"]
  if (type === "integer" || type === "number") return [...eq, "$lt", "$lte", "$gt", "$gte"]
  const date = isObject(f.domain) && (f.domain.format === "date" || f.domain.format === "date-time")
  return [...eq, "$contains", "$startsWith", ...(date ? ["$lt", "$lte", "$gt", "$gte"] : [])]
}

function argumentProblems(cat: Catalog, a: JO, where: string, out: string[], op?: JO): void {
  const name = String(a.name)
  const type = argType(a)
  if (/Id$/.test(name)) out.push(bad(CAT.argId, `${where}: argument ${name} ends in Id (ATIP-0018 1.4)`))
  if (FORBIDDEN_NAMES.includes(name)) out.push(bad(CAT.argForbidden, `${where}: no operation defines an argument named ${name}`))
  const r = RESERVED[name]
  if (r) {
    if (type !== r.valueType || argRepeatable(a) !== (r.repeatable === true)) out.push(bad(CAT.argReserved, `${where}: reserved argument ${name} has its fixed shape (${r.valueType}${r.repeatable ? ", repeatable" : ""}), not ${type}`))
    const wanted: JO | undefined = r.domain && name === "limit" && op && isObject(queryOf(cat, op)?.limits) ? { ...r.domain, maximum: prop(queryOf(cat, op)?.limits, "maxLimit") ?? null } : r.domain
    if (wanted && (!isObject(a.domain) || !same(a.domain, wanted))) out.push(bad(CAT.argReserved, `${where}: reserved argument ${name} keeps the domain ${JSON.stringify(wanted)}`))
    if (name === "sort" && cat.binding === "cli" && !(isObject(a.cli) && a.cli.commaList === true)) out.push(bad(CAT.argReserved, `${where}: reserved argument sort declares cli.commaList: true on the CLI (ATIP-0031 5 rule 6)`))
  }
  if (type === "boolean" && (a.default !== undefined || a.required === true || argRepeatable(a))) out.push(bad(CAT.argBoolean, `${where}: a boolean argument is never required or repeatable and has no default`))
  if (a.required === true && a.default !== undefined) out.push(bad(CAT.argRequiredDefault, `${where}: a required argument has no default`))
  if (type === "enum") {
    const values = asList(a.possibleValues)
    for (const d of [a.default].flat().filter((x) => x !== undefined)) if (!values.includes(d)) out.push(bad(CAT.argEnumDefault, `${where}: default ${String(d)} is not in possibleValues`))
  }
  if (isObject(a.domain)) {
    domainProblems(type, a.domain, where, out)
    if (a.default !== undefined && a.default !== null) {
      const element = shapeOf(valueSchema(a))
      for (const d of argRepeatable(a) ? asList(a.default) : [a.default]) {
        const why = rejection(element, d)
        if (why) out.push(bad(CAT.argDefaultDomain, `${where}: default ${JSON.stringify(d)} is outside the domain (${why})`))
      }
    }
  }
  if (a.default !== undefined && !isObject(a.domain)) {
    const element = shapeOf(valueSchema(a))
    for (const d of argRepeatable(a) ? asList(a.default) : [a.default]) {
      const why = rejection(element, d)
      if (why) out.push(bad(CAT.argDefaultDomain, `${where}: default ${JSON.stringify(d)} does not fit the value type (${why})`))
    }
  }
  const cli = isObject(a.cli) ? a.cli : undefined
  if (cli && cat.binding !== "cli") out.push(bad(CAT.cliMember, `${where}: a catalog served by ${cat.binding} carries no cli member (ATIP-0025 4 rule 16)`))
  if (type === "path" && (cat.binding === "http" || (cat.binding === "mcp" && !cat.stdio))) out.push(bad(CAT.pathArgument, `${where}: a ${cat.binding} catalog has no path argument (no shared file system, ATIP-0025 4 rule 16)`))
  if (cli) {
    if (cli.variadic === true && (cli.position === undefined || !argRepeatable(a))) out.push(bad(CAT.cliVariadic, `${where}: cli.variadic needs cli.position and a repeatable argument`))
    if (cli.count === true && (type !== "integer" || argRepeatable(a))) out.push(bad(CAT.cliCount, `${where}: cli.count is for a single integer argument`))
    if (cli.valueName !== undefined && (type === "boolean" || cli.count === true)) out.push(bad(CAT.cliValueName, `${where}: a boolean or cli.count argument has no value and declares no cli.valueName (ATIP-0033 5.2 rule 3)`))
    if (cli.commaList === true) {
      if (!argRepeatable(a) || !["string", "integer", "number", "path", "enum"].includes(type)) out.push(bad(CAT.cliCommaList, `${where}: cli.commaList needs a repeatable string, integer, number, path or enum argument`))
      if (asList(a.possibleValues).some((v) => String(v).includes(","))) out.push(bad(CAT.cliCommaList, `${where}: a comma list's values hold no comma`))
      if (name !== "sort" && isObject(a.domain) && typeof a.domain.pattern === "string" && /,|\[\^|\\S|\.\*/.test(a.domain.pattern) && !/^\^\[[a-z0-9-]*\]/.test(a.domain.pattern))
        out.push(bad(CAT.cliCommaList, `${where}: a comma list's pattern must not admit a comma`))
    }
  }
}
/** The validator of a bare value schema (an argument's element), cached. */
const shapes = new Map<string, z.ZodType>()
function shapeOf(schema: JO): z.ZodType {
  const key = canonical(schema)
  let hit = shapes.get(key)
  if (!hit) {
    hit = compile(schema, {})
    shapes.set(key, hit)
  }
  return hit
}

/** The schema a field path leads to in a record schema (ATIP-0029 1, ATIP-0030 3), or undefined. */
function resolvePath(schemas: JO, record: JO | undefined, path: string): JO | undefined {
  const segs = parsePath(path)
  if (!segs) return undefined
  let at = record
  for (const [i, seg] of segs.entries()) {
    if (!at) return undefined
    const props = isObject(at.properties) ? (at.properties as JO) : {}
    let next: J | undefined
    if (Object.hasOwn(props, seg.key)) next = props[seg.key]
    else if (i > 0 && Object.keys(props).length === 0 && (isObject(at.additionalProperties) || at.additionalProperties === true)) next = isObject(at.additionalProperties) ? at.additionalProperties : {}
    else return undefined
    at = cutNode(schemas, next) ?? (isObject(next) ? next : {})
    if (seg.array) {
      if (at.type !== "array") return undefined
      at = cutNode(schemas, at.items) ?? (isObject(at.items) ? at.items : {})
    }
  }
  return at
}

const CUT_ANNOTATIONS = ["title", "description", "default", "examples", "deprecated", "readOnly", "writeOnly", "$comment"]
/** Why `node` is not a projectable cut node (ATIP-0030 5), or undefined when it is. */
function projectableReason(node: J | undefined): string | undefined {
  if (!isObject(node)) return "a cut node is never a boolean schema"
  const keys = Object.keys(node).filter((k) => !CUT_ANNOTATIONS.includes(k))
  if (keys.length === 1 && keys[0] === "$ref") return undefined
  if (keys.length === 1 && keys[0] === "anyOf") {
    const branches = asList(node.anyOf)
    return branches.length === 2 && branches.some((b) => isObject(b) && same(omit(b, CUT_ANNOTATIONS), { type: "null" })) ? undefined : 'an anyOf cut node has exactly two branches, one of them {"type": "null"}'
  }
  const types = Array.isArray(node.type) ? node.type : [node.type]
  const kind = types.length === 2 && types.includes("null") ? types.find((t) => t !== "null") : types.length === 1 ? types[0] : undefined
  const allowed = kind === "object" ? ["type", "properties", "required", "additionalProperties"] : kind === "array" ? ["type", "items", "minItems", "maxItems"] : undefined
  if (!allowed) return "a cut node is an object or array schema, a $ref or a nullable union"
  const extra = keys.filter((k) => !allowed.includes(k))
  return extra.length ? `${String(kind)} cut nodes use only ${allowed.join(", ")}; this one has ${extra.join(", ")}` : undefined
}
/** The projectability of every schema `node` reaches through `$ref`, the null-admitting union and `items` (ATIP-0030 5). */
function cutProblems(schemas: JO, node: J | undefined, label: string, out: string[]): void {
  const seen = new Set<string>()
  let cur = node
  for (let guard = 0; guard < 50 && cur !== undefined; guard++) {
    const why = projectableReason(cur)
    if (why !== undefined) {
      const p = bad(CAT.fieldsCut, `${label} is not a projectable cut node: ${why} (ATIP-0030 5)`)
      if (!out.includes(p)) out.push(p)
      return
    }
    if (!isObject(cur)) return
    if (typeof cur.$ref === "string") {
      const name = nameOfRef(cur.$ref)
      if (seen.has(name)) return
      seen.add(name)
      cur = schemas[name]
    } else if (Array.isArray(cur.anyOf)) cur = cur.anyOf.find((b) => !(isObject(b) && b.type === "null"))
    else if (cur.type === "array" || (Array.isArray(cur.type) && cur.type.includes("array"))) cur = cur.items
    else return
  }
}

/** ATIP-0030 7 rule 10: the declared `fields` of an output are consistent. */
function fieldsProblems(cat: Catalog, op: JO, out: JO, schemas: JO, where: string, problems: string[]): void {
  const fields = out.fields as JO
  const paths = asList(fields.paths).map(String)
  const keep = asList(fields.keep).map(String)
  const dflt = asList(fields.default).map(String)
  for (const p of dflt) if (!paths.includes(p)) problems.push(bad(CAT.fieldsDefault, `${where}: default path ${p} is not in paths (ATIP-0030 7 rule 10)`))
  for (const p of keep) if (paths.includes(p)) problems.push(bad(CAT.fieldsKeep, `${where}: ${p} is both kept and selectable (ATIP-0030 7 rule 10)`))
  const root = schemas[nameOfRef(String(out.schemaRef))]
  if (root === undefined) return
  cutProblems(schemas, root as J, `${where}: the root schema`, problems)
  let cur: JO | undefined = cutNode(schemas, root as J)
  for (const token of pointerTokens(String(fields.records))) {
    const next = prop(cur?.properties, token)
    if (next !== undefined) cutProblems(schemas, next, `${where}: the schema at ${token}`, problems)
    cur = next === undefined ? undefined : cutNode(schemas, next)
    if (!cur) return void problems.push(bad(CAT.fieldsRecords, `${where}: records ${String(fields.records)} leaves the declared members at ${token} (ATIP-0030 7 rule 10)`))
  }
  if (cur?.type === "array") cur = cutNode(schemas, cur.items)
  for (const p of [...paths, ...keep]) {
    const segs = parsePath(p)
    if (!segs) continue // the `fieldPath` pattern of envelope.schema.json rejects every string that does not parse
    let at = cur
    for (const [i, seg] of segs.entries()) {
      if (!at) break
      const props = isObject(at.properties) ? (at.properties as JO) : {}
      const declared = Object.hasOwn(props, seg.key)
      const identifier = /^[A-Za-z_][A-Za-z0-9_]*$/.test(seg.key)
      if (seg.bracket === identifier) problems.push(bad(CAT.fieldsSpelling, `${where}: ${p} writes ${seg.key} ${seg.bracket ? "in brackets although it is an identifier" : "without brackets although it is not an identifier"} (ATIP-0029 2 rule 14)`))
      if (!declared) {
        const mapNode = isObject(at.additionalProperties) || at.additionalProperties === true
        if (mapNode && i > 0 && Object.keys(props).length === 0) {
          at = isObject(at.additionalProperties) ? cutNode(schemas, at.additionalProperties) : undefined
          if (seg.array && at) at = cutNode(schemas, at.items)
          continue
        }
        problems.push(bad(CAT.fieldsPath, `${where}: path ${p} names ${seg.key}, which is not declared (ATIP-0030 7 rule 10)`))
        at = undefined
        break
      }
      at = cutNode(schemas, props[seg.key] as J)
      if (seg.array) {
        if (!at || at.type !== "array") {
          problems.push(bad(CAT.fieldsArray, `${where}: path ${p} goes through ${seg.key}[] but it is not an array (ATIP-0029 1)`))
          at = undefined
          break
        }
        at = cutNode(schemas, at.items)
      } else if (at?.type === "array" && i < segs.length - 1) {
        problems.push(bad(CAT.fieldsArray, `${where}: path ${p} goes through the array ${seg.key} without [] (ATIP-0029 1)`))
        at = undefined
        break
      }
      if (i < segs.length - 1) cutProblems(schemas, props[seg.key] as J, `${where}: ${seg.key}, an ancestor of ${p}`, problems)
    }
  }
  // the cut nodes of the relations are projectable too (ATIP-0032 2 rule 5)
  for (const rel of asList(queryOf(cat, op)?.relations) as JO[]) {
    const member = prop(cur?.properties, String(rel.name))
    if (member !== undefined) cutProblems(schemas, member, `${where}: relation ${String(rel.name)}`, problems)
  }
}

/** ATIP-0022 7 rule 15: a member that holds its default value is absent from every document. */
function defaultProblems(cat: Catalog, out: string[]): void {
  const args: [string, JO][] = objects(cat.tree.arguments).map((a) => [`tree argument ${String(a.name)}`, a])
  for (const c of cat.collections.values()) {
    if (c.singleton === false) out.push(bad(CAT.default, `collection ${String(c.collection)}: singleton false is the default and is omitted (ATIP-0022 7 rule 15)`))
    for (const f of asList(isObject(c.query) ? c.query.fields : undefined) as JO[]) {
      if (f.valueType === "string") out.push(bad(CAT.default, `query field ${String(f.name)}: valueType string is the default and is omitted`))
      if (f.repeatable === false || f.sortable === false) out.push(bad(CAT.default, `query field ${String(f.name)}: repeatable false and sortable false are the default and are omitted`))
    }
    for (const r of asList(isObject(c.query) ? c.query.relations : undefined) as JO[]) if (r.many === false) out.push(bad(CAT.default, `relation ${String(r.name)}: many false is the default and is omitted`))
  }
  for (const [id, op] of cat.ops) {
    for (const a of asList(op.arguments)) if (isObject(a)) args.push([`${id} argument ${String(a.name)}`, a])
    for (const o of asList(op.outputs) as JO[]) {
      if (o.kind === "report") out.push(bad(CAT.default, `${id}: output kind report is the default and is omitted (ATIP-0022 7 rule 15)`))
      if (o.schemaVersion === "1.0") out.push(bad(CAT.default, `${id}: output schemaVersion 1.0 is the default and is omitted (ATIP-0022 7 rule 15)`))
    }
    if (isObject(op.input) && op.input.batch === false) out.push(bad(CAT.default, `${id}: input.batch false is the default and is omitted (ATIP-0022 7 rule 15)`))
  }
  for (const [where, a] of args) {
    const type = argType(a)
    const defaults: [string, boolean][] = [
      ["required", a.required === false],
      ["repeatable", a.repeatable === false],
      ["valueType", a.valueType === "string"],
      ["default", a.default === null || (type === "boolean" && a.default === false) || (isObject(a.cli) && a.cli.count === true && a.default === 0)],
    ]
    for (const [member, atDefault] of defaults) if (atDefault) out.push(bad(CAT.default, `${where}: ${member} holds its default and is omitted (ATIP-0022 7 rule 15)`))
    if (isObject(a.cli)) for (const k of ["variadic", "commaList", "count"]) if (a.cli[k] === false) out.push(bad(CAT.default, `${where}: cli.${k} false is the default and is omitted (ATIP-0022 7 rule 15)`))
  }
  for (const e of cat.errors) if (e.verdict === false) out.push(bad(CAT.default, `registry ${String(e.code)}: verdict false is the default and is omitted`))
}

/** The codes an operation document must leave implied and the registry must hold, for the features the catalog offers. */
function requiredCodes(cat: Catalog): string[] {
  const codes = new Set(ALWAYS_CODES)
  for (const op of cat.ops.values()) for (const c of impliedCodes(op, fullArguments(op, cat))) if (c !== "INPUT_CONFLICT" && c !== "BATCH_INCOMPLETE") codes.add(c)
  for (const op of cat.ops.values()) if (isObject(op.input) && op.input.batch === true) codes.add("BATCH_INCOMPLETE")
  return [...codes]
}

/** The collections, their documents, R1–R5, nesting and singletons (ATIP-0018 1, 2). */
function collectionProblems(cat: Catalog, out: string[]): void {
  const entries = asList(cat.tree.operations) as JO[]
  const ids = entries.map((e) => String(e.operation))
  const summaries = asList(cat.tree.collections) as JO[]
  const names = summaries.map((c) => String(c.collection))
  if (new Set(names).size !== names.length) out.push(bad(CAT.r4, "a collection name appears twice in tree.collections (R4)"))
  for (const id of ids) {
    const { collection, verb } = splitId(id)
    if (collection === undefined) {
      if (names.includes(verb)) out.push(bad(CAT.r1, `the root operation ${id} has the name of a collection (R1)`))
      if ((verb === "skills" || verb === "schema") && id !== "schema") out.push(bad(CAT.r5, `${id}: the root operation names schema and skills are reserved (R5)`))
      if (verb === "atip") out.push(bad(CAT.atipPrefix, `${id}: a root operation is named atip: the components atip.* of the derived OpenAPI document are the contract's (ATIP-0052 1.1 item 5)`))
    } else if (!names.includes(collection)) out.push(bad(CAT.collectionUndeclared, `${id}: its collection ${collection} is not in tree.collections (ATIP-0018 2)`))
    if (collection === "schema") out.push(bad(CAT.r5, `${id}: no collection is named schema (R5)`))
  }
  for (const n of names) {
    if (n === "schema") out.push(bad(CAT.r5, "a collection is named schema (R5)"))
    if (n === "atip") out.push(bad(CAT.atipPrefix, "a collection is named atip: the components atip.* of the derived OpenAPI document are the contract's (ATIP-0052 1.1 item 5)"))
  }
  for (const [i, c] of summaries.entries()) {
    const name = String(c.collection)
    const own = entries.filter((e) => splitId(String(e.operation)).collection === name)
    const doc = cat.collections.get(name)
    if (!doc) {
      out.push(bad(CAT.collectionNoDocument, `collection ${name} is in the tree and has no collection document`))
      continue
    }
    for (const k of ["summary", "parent", "singleton", "item", "query"]) if (!same(c[k], doc[k])) out.push(bad(CAT.collectionDiffers, `collection ${name}: ${k} differs between the tree and the collection document`))
    if (!same(doc.operations, own)) out.push(bad(CAT.collectionOperations, `collection ${name}: its operations are not the tree entries of ${name}.*`))
    if (own.length === 0) out.push(bad(CAT.collectionOperations, `collection ${name} has no operation`))
    const parent = typeof c.parent === "string" ? c.parent : undefined
    if (parent !== undefined) {
      if (parent === "skills") out.push(bad(CAT.r5Child, `collection ${name}: skills, the guide collection, has no child collection (R5)`))
      const p = summaries.find((x) => x.collection === parent)
      if (!p) out.push(bad(CAT.parentMissing, `collection ${name}: its parent ${parent} is not in tree.collections`))
      else {
        if (p.parent !== undefined) out.push(bad(CAT.parentNested, `collection ${name}: its parent ${parent} has a parent itself (one level of nesting)`))
        if (p.singleton === true) out.push(bad(CAT.parentSingleton, `collection ${name}: its parent ${parent} is a singleton`))
        if (names.indexOf(parent) > i) out.push(bad(CAT.collectionOrder, `collection ${name} comes before its parent ${parent}`))
      }
    }
    if (c.singleton === true && summaries.some((x) => x.parent === name)) out.push(bad(CAT.parentSingleton, `singleton ${name} is the parent of a collection`))
    // R3: no action on an item is named as a child collection of this collection
    const children = summaries.filter((x) => x.parent === name).map((x) => String(x.collection))
    for (const e of own) if (e.on === "item" && children.includes(splitId(String(e.operation)).verb)) out.push(bad(CAT.r3, `${String(e.operation)}: an action on an item has the name of a child collection (R3)`))
    for (const e of own) {
      const verb = splitId(String(e.operation)).verb
      const standard = STANDARD_VERBS.includes(verb)
      if (standard && e.on !== undefined) out.push(bad(CAT.actionOn, `${String(e.operation)}: a standard verb has no on`))
      if (!standard && e.on !== "collection" && e.on !== "item") out.push(bad(CAT.actionOn, `${String(e.operation)}: an action says on: collection or on: item`))
      if (c.singleton === true && (["list", "create", "delete"].includes(verb) || e.on === "item")) out.push(bad(CAT.singletonVerb, `${String(e.operation)}: a singleton offers get, update and actions on the collection`))
      const effect = e.effect
      if ((verb === "list" || verb === "get") && effect !== "read") out.push(bad(CAT.verbEffect, `${String(e.operation)}: ${verb} is a read`))
      if (verb === "create" && effect !== "write") out.push(bad(CAT.verbEffect, `${String(e.operation)}: create is a write`))
      if ((verb === "update" || verb === "delete") && effect === "read") out.push(bad(CAT.verbEffect, `${String(e.operation)}: ${verb} is a write or destructive`))
    }
  }
  // R5: the guide collection offers only list and get
  const skills = entries.filter((e) => splitId(String(e.operation)).collection === "skills").map((e) => String(e.operation))
  if (skills.some((s) => !["skills.list", "skills.get"].includes(s))) out.push(bad(CAT.r5, "skills offers only skills.list and skills.get (R5)"))
  if (cat.level === "L2" && !(skills.includes("skills.list") && skills.includes("skills.get"))) out.push(bad(CAT.skillsMissing, "an L2 tree lists skills.list and skills.get"))
  groupProblems(cat, names, out)
  guideProblems(cat, names, ids, out)
}

/** `tree.groups`: each group once, naming collections of the tree, each in one group at most (ATIP-0022 3.1). */
function groupProblems(cat: Catalog, names: string[], out: string[]): void {
  const groups = new Set<string>()
  const grouped = new Set<string>()
  for (const g of asList(cat.tree.groups) as JO[]) {
    const group = String(g.group)
    if (groups.has(group)) out.push(bad(CAT.groupTwice, `group ${group} appears twice in tree.groups`))
    groups.add(group)
    for (const name of asList(g.collections).map(String)) {
      if (!names.includes(name)) out.push(bad(CAT.groupCollectionUnknown, `group ${group}: its collection ${name} is not in tree.collections`))
      if (grouped.has(name)) out.push(bad(CAT.groupCollectionTwice, `group ${group}: collection ${name} is in a group already`))
      grouped.add(name)
    }
  }
}

/** Each guide of a collection document is one `skills.list` lists: none where the tree has no `skills.list`, and judged where the listed ids are known. */
function guideProblems(cat: Catalog, names: string[], ids: string[], out: string[]): void {
  const listing = ids.includes("skills.list")
  for (const name of names) {
    for (const guide of asList(cat.collections.get(name)?.guides).map(String)) {
      if (!listing || (cat.guides.length > 0 && !cat.guides.includes(guide))) out.push(bad(CAT.guideUnknown, `collection ${name}: its guide ${guide} is none skills.list lists`))
    }
  }
}


/** The query registry of one collection (ATIP-0031 2, 5, ATIP-0032 2, ATIP-0031 7 rule 4 and ATIP-0020 4.1). */
function queryRegistryProblems(cat: Catalog, name: string, c: JO, out: string[]): void {
  const query = c.query
  if (!isObject(query)) return
  const where = `collection ${name} query`
  const itemName = typeof c.item === "string" ? nameOfRef(c.item) : undefined
  let itemSchemas: JO | undefined
  for (const [id, op] of cat.ops) if (splitId(id).collection === name && cat.schemas.get(id) && itemName && Object.hasOwn(cat.schemas.get(id)?.schemas as JO, itemName)) itemSchemas = cat.schemas.get(id)?.schemas as JO
  const item = itemSchemas && itemName ? cutNode(itemSchemas, itemSchemas[itemName] as J) : undefined
  const fields = asList(query.fields) as JO[]
  for (const f of fields) {
    const label = `${where} field ${String(f.name)}`
    if (item && itemSchemas && resolvePath(itemSchemas, item, String(f.name)) === undefined) out.push(bad(CAT.queryField, `${label} is no path into the item schema (ATIP-0029 1)`))
    if (!parsePath(String(f.name))) out.push(bad(CAT.queryField, `${label} is not a field path`))
    const allowed = allowedOperators(f)
    for (const o of asList(f.operators).map(String)) if (!allowed.includes(o)) out.push(bad(CAT.queryOperators, `${label}: ${o} is not an operator of its type (ATIP-0031 2)`))
    if (f.repeatable === true && f.sortable === true) out.push(bad(CAT.querySortable, `${label}: a repeatable field is not sortable`))
    if (isObject(f.domain)) domainProblems(argType(f), f.domain, label, out)
  }
  const sortable = new Set(["id", ...fields.filter((f) => f.sortable === true).map((f) => String(f.name))])
  const seen = new Set<string>()
  for (const entry of asList(query.defaultSort).map(String)) {
    const path = entry.startsWith("-") ? entry.slice(1) : entry
    if (!sortable.has(path) || seen.has(path)) out.push(bad(CAT.queryDefaultSort, `${where}: defaultSort ${entry} is not a sortable field named once`))
    seen.add(path)
  }
  for (const r of asList(query.relations) as JO[]) {
    const label = `${where} relation ${String(r.name)}`
    if (!cat.collections.has(String(r.collection))) out.push(bad(CAT.queryRelation, `${label}: its collection ${String(r.collection)} is not in the catalog`))
    if (item && !(isObject(item.properties) && Object.hasOwn(item.properties, String(r.name)))) out.push(bad(CAT.queryRelation, `${label} is no member of the item schema`))
    if (item && asList(item.required).includes(String(r.name))) out.push(bad(CAT.queryRelation, `${label}: a relation member is optional in the item schema`))
    if (r.many === true && r.maxLimit === undefined) out.push(bad(CAT.queryRelationMaxMissing, `${label}: a relation with many declares maxLimit (ATIP-0032 2)`))
    if (r.many !== true && r.maxLimit !== undefined) out.push(bad(CAT.queryRelationMax, `${label}: maxLimit only with many`))
    if (r.defaultLimit !== undefined) {
      if (r.many !== true) out.push(bad(CAT.queryRelationDefaultLimit, `${label}: defaultLimit only with many (ATIP-0032 2)`))
      else if (typeof r.defaultLimit === "number" && typeof r.maxLimit === "number" && r.defaultLimit > r.maxLimit)
        out.push(bad(CAT.queryRelationDefaultLimit, `${label}: defaultLimit (${r.defaultLimit}) exceeds maxLimit (${r.maxLimit}) (ATIP-0032 2)`))
    }
    if (r.many === true && minorOf(cat) === "2.1" && cat.collections.has(String(r.collection)) && !cat.ops.has(`${String(r.collection)}.list`))
      out.push(bad(CAT.queryRelationTargetList, `${label}: target collection ${String(r.collection)} offers no ${String(r.collection)}.list (ATIP-0032 2.1)`))
    if (Array.isArray(r.fields)) {
      const t = targetFields(cat, String(r.collection))
      for (const p of r.fields.map(String)) if (t && ![...t.paths, ...t.keep].includes(p)) out.push(bad(CAT.queryRelation, `${label}: field ${p} is not selectable on ${String(r.collection)}`))
    }
  }
}

/** Every rule of the registry `catalog-rules` and the binding rules over the catalog a tool serves. */
function catalogProblems(cat: Catalog): string[] {
  const out: string[] = []
  defaultProblems(cat, out)
  const tree = cat.tree
  const entries = asList(tree.operations) as JO[]
  const ids = opIds(cat)
  const treeArgs = objects(tree.arguments).map((a) => String(a.name))

  if (new Set(ids).size !== ids.length) out.push(bad(CAT.opTwice, "an operation appears twice in the tree"))
  if (!ids.includes("schema")) out.push(bad(CAT.schemaMissing, "the tree lists no `schema` operation"))
  if (asList(tree.collections).length === 0 && ids.some((id) => splitId(id).collection !== undefined)) out.push(bad(CAT.collectionUndeclared, "the tree declares no collection although operations belong to one"))
  collectionProblems(cat, out)
  for (const [name, c] of cat.collections) queryRegistryProblems(cat, name, c, out)
  for (const id of ids) {
    const op = cat.ops.get(id)
    const e = entries.find((x) => x.operation === id) as JO
    if (!op) {
      out.push(bad(CAT.noDocument, `${id} is in the tree and has no operation document`))
      continue
    }
    if (op.summary !== e.summary || op.effect !== e.effect || op.on !== e.on) out.push(bad(CAT.summary, `${id}: the tree entry says another summary, effect or on than the operation document`))
  }
  for (const id of cat.ops.keys()) if (!ids.includes(id)) out.push(bad(CAT.noEntry, `${id} has an operation document and is not in the tree`))

  for (const a of asList(tree.arguments) as JO[]) argumentProblems(cat, a, `tree argument ${String(a.name)}`, out)
  const used = new Set<string>()
  const meanings: Meaning[] = []
  for (const id of ids) {
    const op = cat.ops.get(id)
    const answer = cat.schemas.get(id)
    if (!op) continue
    const where = id
    const { collection, verb } = splitId(id)
    const coll = collection === undefined ? undefined : cat.collections.get(collection)
    const args = fullArguments(op, cat)
    const own = asList(op.arguments) as J[]
    const names = args.map((a) => String(a.name))
    let sharedAndFull = false
    for (const a of own) {
      if (isStr(a)) {
        used.add(a)
        if (!treeArgs.includes(a) && !RESERVED[a]) out.push(bad(CAT.argUnknown, `${where}: argument ${a} is neither a shared argument of the tree nor a reserved one (ATIP-0022 7 rule 15)`))
        if (a === "fields" && asList(op.outputs).some((o) => isObject(o) && o.fields !== undefined)) out.push(bad(CAT.argFields, `${where}: fields is implied by an output's fields and is not listed (ATIP-0022 7 rule 15)`))
        if (treeArgs.includes(a) && a in RESERVED) out.push(bad(CAT.argShared, `${where}: ${a} names a shared and a reserved argument`))
      } else if (isObject(a)) {
        if (treeArgs.includes(String(a.name))) {
          // An operation may define a shared argument in full (ATIP-0019 5.1), so long as it does not also name it by a string
          // (ATIP-0022 7 rule 15) and keeps what ATIP-0027 1.3 fixes: the value type, `repeatable`, the `domain`, `cli.valueName` and, of an
          // enum, a subset of its values
          if (own.some((other) => other === a.name)) {
            sharedAndFull = true
            out.push(bad(CAT.argShared, `${where}: argument ${String(a.name)} is named by a string and given in full (ATIP-0022 7 rule 15)`))
          }
          const shared = (asList(tree.arguments) as JO[]).find((s) => s.name === a.name)
          if (shared !== undefined) for (const difference of sharedDifferences(a, shared)) out.push(bad(CAT.argType, `${where}: argument ${String(a.name)} ${difference} (ATIP-0027 1.3)`))
        }
        if (!treeArgs.includes(String(a.name))) {
          const meaning = meaningOf(a, collection, id)
          const prev = meanings.find((m) => clashes(m, meaning, cat.binding === "cli"))
          if (prev !== undefined) out.push(bad(CAT.argType, `${where}: argument ${meaning.name} is ${meaning.kind} here and ${prev.kind} in ${prev.operation} (ATIP-0027 1.3)`))
          meanings.push(meaning)
        }
      }
    }
    if (!sharedAndFull && new Set(names).size !== names.length) out.push(bad(CAT.argTwice, `${where}: an argument name is given twice (ATIP-0019 8 rule 9)`))
    for (const a of args) argumentProblems(cat, a, `${where} argument ${String(a.name)}`, out, op)
    const positions = args.map((a) => (isObject(a.cli) ? a.cli.position : undefined)).filter((p): p is number => typeof p === "number")
    if (positions.length && !same([...positions].sort((x, y) => x - y), positions.map((_, i) => i))) out.push(bad(CAT.cliPosition, `${where}: operand positions are not 0, 1, 2, … (CLI binding)`))
    const shorts = args.map((a) => (isObject(a.cli) ? a.cli.short : undefined)).filter(isStr)
    if (new Set(shorts).size !== shorts.length) out.push(bad(CAT.cliShort, `${where}: a short letter is used twice`))

    // collections, verbs, identifiers
    if (coll) {
      const item = isItemOperation(cat, op)
      if (item && !args.some((a) => a.name === "id" && a.required === true)) out.push(bad(CAT.verbId, `${where}: an operation on an item takes id, required`))
      if (typeof coll.parent === "string" && !args.some((a) => a.name === "parent" && a.required === true)) out.push(bad(CAT.parentArgument, `${where}: an operation of a collection with a parent takes parent, required`))
      if (coll.singleton === true && names.includes("id")) out.push(bad(CAT.singletonVerb, `${where}: a singleton's operations take no id`))
      if (verb === "delete") {
        for (const n of names) if (!["id", "parent", "commit", "planDigest", "idempotencyKey"].includes(n)) out.push(bad(CAT.deleteArguments, `${where}: delete takes only id, parent, commit, planDigest and idempotencyKey, not ${n}`))
      }
      const q = isObject(coll.query)
      if (verb === "list" && !names.includes("cursor")) out.push(bad(CAT.listPaging, `${where}: a list takes a cursor, with its limit (ATIP-0028 1.1)`))
      if (verb === "list" && q && !(names.includes("where") && names.includes("sort"))) out.push(bad(CAT.queryArguments, `${where}: a list of a collection with query takes where and sort`))
      if ((verb === "list" || verb === "get") && q && asList(prop(coll.query, "relations")).length && !names.includes("include")) out.push(bad(CAT.queryArguments, `${where}: ${verb} of a collection with relations takes include`))
      if (!q && (names.includes("where") || names.includes("sort") || names.includes("include"))) out.push(bad(CAT.queryArguments, `${where}: where, sort and include need a query registry on the collection`))
      if (q && names.includes("include") && asList(prop(coll.query, "relations")).length === 0) out.push(bad(CAT.queryArguments, `${where}: include needs query.relations`))
      if (typeof coll.item === "string" && answer) {
        const schemas = answer.schemas as JO
        const refs = asList(op.outputs).filter((o): o is JO => isObject(o) && o.batch !== true).map((o) => nameOfRef(String(o.schemaRef)))
        if (verb === "list") {
          const root = refs[0] ? cutNode(schemas, schemas[refs[0]] as J) : undefined
          const items = isObject(root?.properties) ? (prop(root.properties, "items") as JO | undefined) : undefined
          if (!root || !asList(root.required).includes("items") || !items || items.type !== "array" || !isObject(items.items) || items.items.$ref !== coll.item)
            out.push(bad(CAT.listOutput, `${where}: a list output is an object requiring items, an array of ${String(coll.item)}`))
        }
        if (verb === "get" && !refs.some((r) => `#/schemas/${r}` === coll.item)) out.push(bad(CAT.itemSchema, `${where}: get answers the item ${String(coll.item)}`))
      }
    }
    if (verb === "dryRun" || names.includes("dryRun")) {
      if (op.effect !== "write" || verb === "delete") out.push(bad(CAT.dryRun, `${where}: dryRun is declared only on a write operation that has a body, never on delete`))
    }

    // effect, idempotency, async
    if (op.effect === "read" && op.idempotency !== undefined) out.push(bad(CAT.idempotency, `${where}: a read operation has no idempotency (ATIP-0008 4 rule 6)`))
    if (op.effect !== "read" && op.idempotency === undefined) out.push(bad(CAT.idempotency, `${where}: a ${String(op.effect)} operation declares idempotency (ATIP-0008 4 rule 6)`))
    if (verb === "delete" && op.idempotency === "appends") out.push(bad(CAT.idempotency, `${where}: a delete is never appends`))
    if (names.includes("idempotencyKey") && op.idempotency !== "replay-safe" && !asList(op.errors).some((c) => !CORE_CODES[String(c)] && conditionOf(String(c)) === "REQUIRED")) out.push(bad(CAT.idempotencyReconcile, `${where}: an operation with idempotencyKey that is not replay-safe lists a code of its own whose condition is REQUIRED, never a core code, for a repeat it cannot reconcile (ATIP-0043 1 step 5)`))
    if (op.async !== undefined) {
      const monitor = isObject(op.async) ? String(op.async.monitor) : ""
      const target = cat.ops.get(monitor)
      if (!target) out.push(bad(CAT.async, `${where}: async.monitor ${monitor} is not an operation of the catalog (ATIP-0008 4 rule 6)`))
      else {
        if (target.effect !== "read") out.push(bad(CAT.async, `${where}: async.monitor ${monitor} is not a read operation`))
        const monitorNames = fullArguments(target, cat).map((a) => String(a.name))
        if (!monitorNames.includes("wait") || !monitorNames.includes("timeout")) out.push(bad(CAT.async, `${where}: async.monitor ${monitor} offers no wait and timeout`))
        const demanded = fullArguments(target, cat).filter((a) => a.required === true && a.name !== "id").map((a) => String(a.name))
        if (demanded.length) out.push(bad(CAT.asyncArguments, `${where}: async.monitor ${monitor} requires ${demanded.join(", ")}; a monitor is called with the work's id alone (ATIP-0044 1.1)`))
      }
      if (op.effect === "read") out.push(bad(CAT.async, `${where}: a read operation does not start work`))
    }
    if (op.effect === "destructive" && !(names.includes("commit") && names.includes("planDigest"))) out.push(bad(CAT.commit, `${where}: a destructive operation takes commit and planDigest (ATIP-0041 1)`))
    if (names.includes("commit") !== names.includes("planDigest")) out.push(bad(CAT.commit, `${where}: commit and planDigest come together`))
    if (isObject(op.planMemory)) {
      if (op.effect !== "destructive") out.push(bad(CAT.commit, `${where}: planMemory is declared only by a destructive operation (ATIP-0041 1.6)`))
      if (asList(op.constraints).some((c) => isObject(c) && c.rule === "requires" && isObject(c.if) && c.if.name === "commit" && asList(c.require).includes("planDigest"))) out.push(bad(CAT.commit, `${where}: with planMemory commit does not require planDigest (ATIP-0041 1.3)`))
      const directory = op.planMemory.directory !== undefined
      if (cat.binding === "cli" && !directory) out.push(bad(CAT.commit, `${where}: planMemory on the CLI names its directory (ATIP-0022 5.1)`))
      if (cat.binding !== "cli" && directory) out.push(bad(CAT.cliMember, `${where}: planMemory.directory is a CLI fact (ATIP-0025 2.1)`))
    }
    if (names.includes("limit") !== names.includes("cursor") && names.includes("cursor")) out.push(bad(CAT.cursor, `${where}: cursor without limit`))

    // the CLI-only members
    const input = isObject(op.input) ? op.input : {}
    if (input.batch === true) {
      if (cat.binding !== "cli") out.push(bad(CAT.batch, `${where}: a batch is a CLI feature; a catalog served by ${cat.binding} has none`))
      if (input.maxItems === undefined) out.push(bad(CAT.batch, `${where}: a batch declares input.maxItems`))
      if (op.effect === "destructive") out.push(bad(CAT.batch, `${where}: a destructive operation takes no batch`))
    } else if (input.maxItems !== undefined) out.push(bad(CAT.batch, `${where}: input.maxItems without input.batch`))
    const outputs = asList(op.outputs).filter(isObject)
    if (cat.binding !== "cli" && outputs.some((o) => o.kind === "artifact")) out.push(bad(CAT.cliMember, `${where}: an artifact output is a CLI text-mode fact (ATIP-0025 4 rule 16)`))
    if (outputs.some((o) => o.batch === true) !== (input.batch === true)) out.push(bad(CAT.batch, `${where}: an output has batch: true exactly when input.batch is true`))

    // outputs
    const refs = outputs.map((o) => String(o.schemaRef))
    if (new Set(refs).size !== refs.length) out.push(bad(CAT.outputs, `${where}: two outputs share a schemaRef (ATIP-0022 7 rule 2)`))
    const unnamed = outputs.filter((o) => o.when === undefined && o.batch !== true)
    if (unnamed.length > 1) out.push(bad(CAT.outputsTold, `${where}: more than one output has neither when nor batch (ATIP-0022 7 rule 7)`))
    // errors
    const errors = asList(op.errors).map(String)
    const implied = impliedCodes(op, args)
    for (const code of errors) {
      if (implied.includes(code)) out.push(bad(CAT.errorImplied, `${where}: ${code} is implied and not listed (ATIP-0023 2 rule 5)`))
      if (!cat.errors.some((e) => e.code === code)) out.push(bad(CAT.errorUnregistered, `${where}: ${code} is not in the error registry`))
    }
    for (const c of asList(op.constraints) as JO[]) {
      const list = [...asList(c.names), ...asList(c.require), ...asList(c.forbid), ...(isObject(c.if) ? [c.if.name] : [])].map(String)
      for (const n of list) if (!names.includes(n)) out.push(bad(CAT.constraintName, `${where}: constraint names ${n}, which is no argument (ATIP-0023 2 rule 5)`))
      if (c.code !== undefined && !errors.includes(String(c.code)) && !implied.includes(String(c.code))) out.push(bad(CAT.constraintCode, `${where}: constraint code ${String(c.code)} is not in errors`))
      if (isObject(c.if) && Array.isArray(c.if.in)) {
        const target = args.find((a) => a.name === prop(c.if, "name"))
        if (target && argType(target) === "boolean") out.push(bad(CAT.constraintIn, `${where}: a constraint's in is never on a boolean argument`))
        else if (target) for (const v of c.if.in) { const why = rejection(shapeOf(valueSchema(target)), v); if (why) out.push(bad(CAT.constraintIn, `${where}: in value ${JSON.stringify(v)} is not a value of ${String(target.name)} (${why})`)) }
      }
    }
    const rels = asList(op.constraints).map((c) => canonical(c))
    if (new Set(rels).size !== rels.length) out.push(bad(CAT.constraintTwice, `${where}: a relation is stated twice (ATIP-0023 2 rule 5)`))
    for (const v of asList(op.validators) as JO[]) {
      for (const n of asList(v.arguments)) if (!names.includes(String(n))) out.push(bad(CAT.validator, `${where}: validator names ${String(n)}, which is no argument (ATIP-0023 2 rule 12)`))
      if (!errors.includes(String(v.code)) && !implied.includes(String(v.code))) out.push(bad(CAT.validator, `${where}: validator code ${String(v.code)} is not in errors (ATIP-0023 2 rule 12)`))
      const entry = cat.errors.find((e) => e.code === v.code)
      if (entry && entry.refused !== true) out.push(bad(CAT.validator, `${where}: validator code ${String(v.code)} is not a refusal (ATIP-0023 2 rule 12)`))
    }

    // examples
    const collectionScope = coll ? collectionActionVerbs(cat, collection) : []
    for (const [i, ex] of asList(op.examples).entries()) {
      if (!isObject(ex)) continue
      if (typeof ex.id === "string" && collectionScope.includes(ex.id)) {
        out.push(bad(CAT.r2, `${where}: example ${i} has id ${ex.id}, the verb of an action on the collection (R2)`))
        continue
      }
      const why = inputProblems(cat, op, ex)
      if (why.length) out.push(bad(ruleOf(why[0]) === IDR.parentVerb ? CAT.r2 : CAT.example, `${where}: example ${i}: ${why[0].slice(why[0].indexOf(": ") + 2)} (ATIP-0022 7 rule 11)`))
    }
    for (const a of args) if (a.default !== undefined && (a.name === "id" || a.name === "parent") && collectionScope.includes(String(a.default))) out.push(bad(CAT.r2, `${where}: the default ${String(a.default)} of ${String(a.name)} is the verb of an action on the collection (R2)`))

    // the schemas answer
    if (!answer) {
      out.push(bad(CAT.noSchemas, `${where}: no schemas answer`))
      continue
    }
    schemasProblems(cat, id, op, answer, args, out)
    for (const o of outputs) if (isObject(o.fields)) fieldsProblems(cat, op, o, answer.schemas as JO, `${where} fields`, out)
  }
  for (const name of treeArgs) if (!used.has(name)) out.push(bad(CAT.argUnused, `tree argument ${name} is named by no operation (ATIP-0022 7 rule 15)`))
  registryProblems(cat, out)
  return out
}

function schemasProblems(cat: Catalog, id: string, op: JO, answer: JO, args: JO[], out: string[]): void {
  const where = `${id} schemas`
  const schemas = answer.schemas as JO
  if (answer.operation !== id) out.push(bad(CAT.inputDiffers, `${where}: the answer names ${String(answer.operation)}`))
  const derived = deriveOperationSchemas(cat, op)
  if (!Object.hasOwn(schemas, "Input")) out.push(bad(CAT.inputMissing, `${where}: no Input (ATIP-0019 8 rule 3)`))
  else if (!same(schemas.Input, derived.Input)) out.push(bad(CAT.inputDiffers, `${where}: Input differs from the schema derived from the arguments (ATIP-0019 8 rule 3)`))
  for (const [name, schema] of Object.entries(derived)) {
    if (name === "Input") continue
    if (!Object.hasOwn(schemas, name) || !same(schemas[name], schema)) out.push(bad(CAT.layers, `${where}: ${name} differs from the layered schema the query registry derives (ATIP-0031 6 and ATIP-0032 3)`))
  }
  const roots = outputRefs(op)
  for (const r of roots) if (!Object.hasOwn(schemas, r)) out.push(bad(CAT.schemaRef, `${where}: a ref names ${r}, which the answer does not hold (ATIP-0022 7 rule 2)`))
  const reached = reach(schemas, [...roots, ...schemaRefs((schemas.Input ?? {}) as J)])
  for (const name of Object.keys(schemas)) if (name !== "Input" && !reached.has(name)) out.push(bad(CAT.schemaUnreached, `${where}: ${name} is reached by no ref (ATIP-0022 7 rule 2)`))
  if (roots.includes("Input")) out.push(bad(CAT.schemaRef, `${where}: no ref takes the name Input`))
  const subsetBroken = new Set<string>()
  for (const [name, schema] of Object.entries(schemas)) {
    if (name === "Input") continue
    walkSchemas(schema as J, (node, path) => {
      for (const key of FORBIDDEN) if (key in node) {
        out.push(bad(CAT.schemaSubset, `${where}: ${name} ${path} uses ${key}, outside the zod-readable subset (ATIP-0022 7 rule 17)`))
        subsetBroken.add(name)
      }
    })
  }
  for (const name of Object.keys(schemas)) {
    if (name === "Input" || subsetBroken.has(name)) continue
    try {
      compileUser({ $ref: `#/schemas/${name}` }, schemas)
    } catch (e) {
      out.push(bad(CAT.schemaCompile, `${where}: ${name} does not compile: ${(e instanceof Error ? e.message : String(e))} (ATIP-0022 7 rule 2)`))
    }
  }
  const validators = asList(op.validators)
  const rejects = asList(answer.rejects)
  if (validators.length !== rejects.length) out.push(bad(CAT.rejects, `${where}: rejects holds ${rejects.length} lists for ${validators.length} validators (ATIP-0023 2 rule 12)`))
  const examples = asList(op.examples).map((e) => canonical(e))
  for (const [i, list] of rejects.entries())
    for (const doc of asList(list as J)) {
      if (!isObject(doc)) continue
      const why = inputProblems(cat, op, doc)
      if (why.length) out.push(bad(CAT.rejects, `${where}: rejects ${i} holds a document that is not complete: ${why[0]} (ATIP-0023 2 rule 12)`))
      if (examples.includes(canonical(doc))) out.push(bad(CAT.rejects, `${where}: a rejects document is also an example (ATIP-0023 2 rule 12)`))
    }
}

/** ATIP-0002 7 rule 13 and the presence of the core codes: the error and warning registries. */
function registryProblems(cat: Catalog, out: string[]): void {
  const seen = new Set<string>()
  for (const e of cat.errors) {
    const code = String(e.code)
    if (seen.has(code)) out.push(bad(CAT.registryTwice, `registry: ${code} appears twice (ATIP-0002 7 rule 13)`))
    seen.add(code)
    if (RETIRED_CODES.includes(code)) out.push(bad(CAT.registryRetired, `registry: ${code} is a code name of atip/1 and no atip/2 code (ATIP-0002 4)`))
    const core = CORE_CODES[code]
    if (core) {
      if (e.refused !== core.refused || e.retryable !== core.retryable) out.push(bad(CAT.registryCore, `registry: ${code} is registered refused ${String(e.refused)}, retryable ${String(e.retryable)}; the core code is refused ${core.refused}, retryable ${core.retryable} (ATIP-0002 7 rule 13)`))
      if (e.verdict === true && !core.verdict) out.push(bad(CAT.registryVerdict, `registry: ${code} is no verdict`))
    } else {
      const condition = CODE_GRAMMAR.exec(code)?.[2]
      if (!condition) out.push(bad(CAT.registryGrammar, `registry: code ${code} is neither a core code nor <SUBJECT>_<CONDITION> (ATIP-0002 7 rule 13)`))
      else {
        if (code.length > 63) out.push(bad(CAT.registryGrammar, `registry: ${code} is over 63 characters`))
        if (e.refused !== !NOT_REFUSALS.includes(condition)) out.push(bad(CAT.registryRefused, `registry: ${code} is registered refused ${String(e.refused)}, but its condition ${condition} fixes ${String(!NOT_REFUSALS.includes(condition))} (ATIP-0002 7 rule 13)`))
        if (e.retryable !== CONDITION_RETRYABLE.includes(condition) && !NOT_REFUSALS.includes(condition)) out.push(bad(CAT.registryRetryable, `registry: ${code} is registered retryable ${String(e.retryable)}, but its condition ${condition} fixes ${String(CONDITION_RETRYABLE.includes(condition))} (ATIP-0002 7 rule 13)`))
        if (e.verdict === true && condition !== "FAILED") out.push(bad(CAT.registryVerdict, `registry: ${code} has verdict true and is not a FAILED code (ATIP-0002 5.1)`))
      }
    }
    const reasons = asList(e.reasons).map((r) => (isObject(r) ? String(r.reason) : ""))
    if (new Set(reasons).size !== reasons.length) out.push(bad(CAT.registryReason, `registry: a reason appears twice under ${code} (ATIP-0002 7 rule 13)`))
  }
  for (const c of requiredCodes(cat)) if (!seen.has(c)) out.push(bad(CAT.registryMissing, `registry: the core code ${c} is not registered`))
  const warns = cat.warnings.map((w) => String(w.code))
  if (new Set(warns).size !== warns.length) out.push(bad(CAT.warningTwice, "warnings: a code appears twice (ATIP-0002 7 rule 13)"))
}

// ---- documents: envelopes, steps, hints, streams, batches ----
/** `attempted` is the operation or collection id the caller wrote, resolved or not (`""` for none); `operation` is set only when it names an operation. */
type Request = { operation?: string; attempted?: string; arguments: JO; batch?: JO[] }
type Ctx = { cat: Catalog; request?: Request }

const SHAPE = {
  envelope: rule("shape.envelope"),
  catalog: rule("shape.catalog"),
  stream: rule("shape.stream-line"),
  cliInput: rule("shape.cli-input"),
  batch: rule("shape.batch-report"),
  grammar: rule("name.grammar"),
}
const NAME_MEMBERS = ["operation", "collection", "parent", "monitor"]
/** Why a contract schema rejects `value`, as a problem of the rule of that schema; an operation id that breaks the grammar is `name.grammar`. */
function contractProblem(name: string, value: J): string | undefined {
  const ids: Record<string, string> = { envelope: SHAPE.envelope, catalog: SHAPE.catalog, "stream-line": SHAPE.stream, "cli-input": SHAPE.cliInput, "batch-report": SHAPE.batch }
  const whole = firstIssue(shape(name), value)
  if (whole === undefined) return undefined
  let found = whole
  let label = name
  if (name === "envelope" && isObject(value) && typeof value.ok === "boolean") {
    const branch = firstIssue(shape(value.ok ? "envelope#success" : "envelope#failure"), value)
    if (branch) {
      found = branch
      label = "envelope"
    }
  }
  if (name === "stream-line" && isObject(value) && typeof value.type === "string" && Object.hasOwn(bundled, `stream-line__${value.type}`)) {
    const branch = firstIssue(shape(`stream-line#${value.type}`), value)
    if (branch) found = branch
  }
  let prefix = ""
  if (name === "catalog" && isObject(value) && isObject(value.data) && typeof value.data.kind === "string" && Object.hasOwn(bundled, `catalog__${value.data.kind}`)) {
    const branch = firstIssue(shape(`catalog#${value.data.kind}`), value.data)
    if (branch) {
      found = branch
      prefix = "/data "
    }
  }
  const last = found.issue.at.split("/").at(-1) ?? ""
  const grammar = NAME_MEMBERS.includes(last) && /pattern|format|Invalid string/i.test(found.issue.message)
  return bad(grammar ? SHAPE.grammar : ids[name], `${label}: ${prefix}${found.text}`)
}

const STP = { operation: rule("step.operation-unknown") }
/** A step `{operation, arguments}` of `meta.next`: its operation is in the catalog and its arguments are a complete input document of it. */
function stepProblems(cat: Catalog, step: JO, where: string): string[] {
  const op = cat.ops.get(String(step.operation))
  if (!op) return [bad(STP.operation, `${where}: ${String(step.operation)} is not an operation of the catalog`)]
  const why = inputProblems(cat, op, isObject(step.arguments) ? step.arguments : {})
  return why.map((w) => bad(ruleOf(w), `${where}: the arguments do not validate against ${String(step.operation)}: ${w.slice(w.indexOf(": ") + 2)}`))
}
const HNT = {
  operation: rule("hint.operation-unknown"),
  missingName: rule("hint.missing-not-argument"),
  both: rule("hint.argument-also-missing"),
  unfilled: rule("hint.required-unfilled"),
}
function hintProblems(cat: Catalog, hint: JO, where: string): string[] {
  if (hint.operation === undefined) return []
  const op = cat.ops.get(String(hint.operation))
  if (!op) return [bad(HNT.operation, `${where}: the hint's operation ${String(hint.operation)} is not in the catalog`)]
  const out: string[] = []
  const args = isObject(hint.arguments) ? hint.arguments : {}
  const missing = asList(hint.missing).map(String)
  const names = fullArguments(op, cat).map((a) => String(a.name))
  for (const m of missing) {
    if (!names.includes(m)) out.push(bad(HNT.missingName, `${where}: missing names ${m}, which is no argument of ${String(hint.operation)}`))
    if (Object.hasOwn(args, m)) out.push(bad(HNT.both, `${where}: ${m} is both given and missing`))
  }
  out.push(...inputProblems(cat, op, args, missing).map((w) => bad(w.startsWith(`${INP.missing}:`) ? HNT.unfilled : ruleOf(w), `${where}: the hint's arguments do not validate against ${String(hint.operation)} once missing is supplied: ${w.slice(w.indexOf(": ") + 2)}`)))
  const unfilled = fullArguments(op, cat).filter((a) => a.required === true && !Object.hasOwn(args, String(a.name)) && !missing.includes(String(a.name)))
  for (const a of unfilled) out.push(bad(HNT.unfilled, `${where}: required ${String(a.name)} is neither given nor in missing`))
  return out
}

const FLD = {
  unresolved: rule("error.field-unresolved"),
  missing: rule("error.field-missing-argument"),
  frame: rule("error.field-frame"),
  wrongTool: rule("error.field-wrong-tool"),
  notObject: rule("error.field-not-object"),
  unknownArgument: rule("error.field-names-no-argument"),
}
/** The RFC 6901 pointer of an error resolves in the request's input document (a missing argument names a declared one; a constraint's refusal may name an argument to add, ATIP-0023 1.1). */
function fieldProblems(cat: Catalog, error: JO, opId: string | undefined, request: Request | undefined, where: string): string[] {
  if (error.reason === "NOT_OBJECT" && cat.binding === "mcp" && opId !== undefined) return error.field === "/arguments" ? [] : [bad(FLD.notObject, `${where}: NOT_OBJECT on an MCP tool call names the arguments member: field "/arguments"`)]
  if (typeof error.field !== "string") return []
  const field = error.field
  if (error.reason === "WRONG_TOOL") return field === "/operation" ? [] : [bad(FLD.wrongTool, `${where}: WRONG_TOOL names the operation member of the tool arguments: field "/operation"`)]
  const op = opId ? cat.ops.get(opId) : undefined
  const names = op ? fullArguments(op, cat).map((a) => String(a.name)) : []
  const tokens = pointerTokens(field)
  const frame = ["SYNTAX", "NOT_JSON", "NOT_OBJECT", "EMPTY", "UNREADABLE", "STDIN_TTY", "BATCH_UNSUPPORTED"].includes(String(error.reason))
  if (error.reason === "NOT_OBJECT" && cat.binding === "mcp" && opId !== undefined) return field === "/arguments" ? [] : [bad(FLD.notObject, `${where}: NOT_OBJECT on an MCP tool call names the arguments member: field "/arguments"`)]
  if (error.reason === "NOT_OBJECT" && request?.batch !== undefined) {
    // a batch element that is not an object is named by its index: the first such element of the request's batch
    const first = request.batch.findIndex((item) => !isObject(item))
    if (first >= 0) return field === `/${first}` ? [] : [bad(FLD.frame, `${where}: a batch element that is not an object is named by its index ("/${first}"), not by field ${JSON.stringify(field)}`)]
  }
  if (field === "") return []
  if (frame && !(error.reason === "SYNTAX" && tokens.length === 1 && (CONTROL_ORDER.includes(tokens[0]) || tokens[0] === "idempotencyKey")))
    return [bad(FLD.frame, `${where}: a framing failure names the document as a whole ("")`)]
  if (frame) return []
  if (error.code === "OPERATION_NOT_FOUND") return []
  if (request) {
    const doc: J = request.batch ?? request.arguments
    const index = request.batch ? tokens[0] : undefined
    const inner = request.batch ? tokens.slice(1) : tokens
    const base: JO = request.batch ? ((request.batch[Number(index)] as JO | undefined) ?? {}) : request.arguments
    if (error.reason === "MISSING_ARGUMENT") {
      if (inner.length !== 1 || !names.includes(inner[0]) || Object.hasOwn(base, inner[0])) return [bad(FLD.missing, `${where}: field ${field} must name a declared argument the document lacks`)]
      return []
    }
    if (!pointerGet(doc, field).found) {
      const addable = inner.length === 1 && names.includes(inner[0]) && op !== undefined && addableArguments(op, fullArguments(op, cat), base, error).includes(inner[0])
      const schemaPointer = op !== undefined && opIsSchema(op) && inner.length === 1 && ["/operation", "/collection", "/error", "/warning", "/schemas"].includes(field)
      return addable || schemaPointer ? [] : [bad(FLD.unresolved, `${where}: field ${field} does not resolve in the input document`)]
    }
    return []
  }
  if (error.reason === "UNKNOWN_ARGUMENT") return []
  if (tokens.length && names.length && !names.includes(tokens[0])) return [bad(FLD.unknownArgument, `${where}: field ${field} names ${tokens[0]}, which is no argument of ${String(opId)}`)]
  return []
}

const codeEntry = (cat: Catalog, code: string) => cat.errors.find((e) => e.code === code)

const ENV = {
  tool: rule("meta.tool"),
  toolVersion: rule("meta.tool-version"),
  operationUnknown: rule("meta.operation-unknown"),
  operationAbsent: rule("meta.operation-absent"),
  notFoundOperation: rule("meta.operation-on-not-found"),
  requiredOperation: rule("meta.operation-on-required"),
  authOperation: rule("meta.operation-on-authentication"),
  resolved: rule("meta.operation-differs-from-request"),
  codeUnregistered: rule("error.code-unregistered"),
  refusedRegistry: rule("error.refused-differs-from-registry"),
  retryableRegistry: rule("error.retryable-differs-from-registry"),
  reason: rule("error.reason-unregistered"),
  refusalData: rule("error.refusal-with-data"),
  batchData: rule("error.batch-incomplete-without-data"),
  expectedUnknown: rule("error.expected-unknown"),
  expectedWrong: rule("error.expected-differs"),
  requiredOrNotFound: rule("error.operation-required-or-not-found"),
  expectedMissing: rule("error.expected-missing"),
  refusalWork: rule("meta.work-on-refusal"),
  detailsCode: rule("error.details-code-unregistered"),
  detailsReason: rule("error.details-reason-unregistered"),
  retired: rule("error.code-of-atip1"),
  retryAfter: rule("error.retry-after-not-retryable"),
  warning: rule("meta.warning-unregistered"),
}
/** All the rules over one envelope in the context of its tool's catalog, and of the request it answers when that is known. */
function envelopeProblems(env: JO, ctx: Ctx): string[] {
  const { cat } = ctx
  const shapeProblem = contractProblem("envelope", env)
  if (shapeProblem) return [shapeProblem]
  const meta = env.meta as JO
  const out: string[] = []
  const error = isObject(env.error) ? env.error : undefined
  if (error && RETIRED_CODES.includes(String(error.code))) return [bad(ENV.retired, `error.code ${String(error.code)} is a code name of atip/1 and no atip/2 code (ATIP-0002 4)`)]
  const opId = typeof meta.operation === "string" ? meta.operation : undefined
  const op = opId ? cat.ops.get(opId) : undefined
  let request = ctx.request
  if (!request?.arguments || (op && request && Object.keys(request.arguments).length === 0 && isObject(meta.page) && meta.page.nextCursor !== undefined)) {
    // a next-page step is the request's arguments plus the cursor (ATIP-0028 1.1)
    const step = objects(meta.next).find((s) => s.operation === opId && isObject(s.arguments) && Object.hasOwn(s.arguments, "cursor"))
    if (step && !request) request = { operation: opId, attempted: opId, arguments: omit(step.arguments as JO, ["cursor"]) }
  }
  if (meta.tool !== cat.tool) out.push(bad(ENV.tool, `meta.tool ${String(meta.tool)} is not ${cat.tool}`))
  if (meta.toolVersion !== cat.toolVersion) out.push(bad(ENV.toolVersion, `meta.toolVersion ${String(meta.toolVersion)} is not ${cat.toolVersion}`))
  if (opId !== undefined && !op && !(error && error.code === "OPERATION_REQUIRED" && cat.collections.has(opId))) out.push(bad(ENV.operationUnknown, `meta.operation ${opId} is not an operation of the catalog`))
  const unresolved = ["OPERATION_NOT_FOUND", "OPERATION_REQUIRED", "AUTHENTICATION_REQUIRED", "INPUT_TOO_LARGE", "INTERNAL", "INPUT_INVALID"]
  if (opId === undefined && !(error && unresolved.includes(String(error.code)))) out.push(bad(ENV.operationAbsent, "meta.operation is absent although an operation resolved"))
  if (opId !== undefined && opId !== "schema" && error && error.code === "OPERATION_NOT_FOUND") out.push(bad(ENV.notFoundOperation, `OPERATION_NOT_FOUND names no operation, yet meta.operation is ${opId}`))
  if (op && error && error.code === "OPERATION_REQUIRED") out.push(bad(ENV.requiredOperation, `OPERATION_REQUIRED names a collection or nothing, yet meta.operation is the operation ${opId}`))
  if (error && error.code === "AUTHENTICATION_REQUIRED" && opId !== undefined) out.push(bad(ENV.authOperation, `AUTHENTICATION_REQUIRED tells a caller without a credential nothing about the route, yet meta.operation is ${opId} (ATIP-0001 1.5)`))
  if (error && error.code === "OPERATION_REQUIRED") {
    const named = request ? request.attempted : undefined
    const fromExpected = named ?? [...cat.collections.keys(), ""].find((c) => same(expectedAt(cat, c === "" ? undefined : c), error.expected))
    if (fromExpected !== undefined) {
      const want = cat.collections.has(fromExpected) ? fromExpected : undefined
      if (opId !== want) out.push(bad(ENV.requiredOperation, want === undefined ? `OPERATION_REQUIRED at the root names no collection, yet meta.operation is ${String(opId)} (ATIP-0001 1.5)` : `OPERATION_REQUIRED names the collection ${want}, so meta.operation is ${want}, not ${String(opId)} (ATIP-0001 1.5)`))
    }
  }
  if (request?.operation !== undefined && cat.ops.has(request.operation) && opId !== undefined && opId !== request.operation) out.push(bad(ENV.resolved, `meta.operation is ${opId}, but the request resolved to ${request.operation} (ATIP-0001 1.5)`))

  const steps = asList(meta.next) as JO[]
  for (const [i, step] of steps.entries()) {
    out.push(...stepProblems(cat, step, `meta.next[${i}]`))
  }

  if (error) {
    const code = String(error.code)
    const entry = codeEntry(cat, code)
    if (!entry) out.push(bad(ENV.codeUnregistered, `error.code ${code} is not in the registry`))
    else {
      if (entry.refused !== error.refused) out.push(bad(ENV.refusedRegistry, `error.refused ${String(error.refused)} differs from the registry's ${String(entry.refused)} for ${code}`))
      if (entry.retryable !== error.retryable) out.push(bad(ENV.retryableRegistry, `error.retryable ${String(error.retryable)} differs from the registry's ${String(entry.retryable)} for ${code}`))
      if (error.reason !== undefined && !asList(entry.reasons).some((r) => isObject(r) && r.reason === error.reason)) out.push(bad(ENV.reason, `error.reason ${String(error.reason)} is not registered under ${code}`))
    }
    if (error.retryAfter !== undefined && error.retryable !== true) out.push(bad(ENV.retryAfter, "error.retryAfter only when retryable is true (ATIP-0002 1.1)"))
    if (error.refused === true && env.data !== undefined) out.push(bad(ENV.refusalData, "a refusal carries no data"))
    if (code === "BATCH_INCOMPLETE" && !(isObject(env.data) && Array.isArray(env.data.items))) out.push(bad(ENV.batchData, "BATCH_INCOMPLETE carries the batch report in data"))
    if (code === "OPERATION_NOT_FOUND" || code === "OPERATION_REQUIRED") {
      const attempted = request?.attempted
      if (attempted !== undefined && attempted !== "~" && !(request?.operation === "schema" && code === "OPERATION_NOT_FOUND")) {
        const names = cat.collections.has(attempted)
        if (code === "OPERATION_NOT_FOUND" && names && cat.binding !== "http") out.push(bad(ENV.requiredOrNotFound, `${attempted} is a collection: naming it without a verb is OPERATION_REQUIRED, not OPERATION_NOT_FOUND (ATIP-0018 1.2)`))
        if (code === "OPERATION_REQUIRED" && attempted !== "" && !names) out.push(bad(ENV.requiredOrNotFound, `${attempted} is no collection: OPERATION_REQUIRED names a collection or nothing, an unknown name is OPERATION_NOT_FOUND (ATIP-0018 1.2)`))
      }
      const known = new Set([...cat.ops.keys(), ...cat.collections.keys(), ...(cat.binding === "mcp" ? MCP_TOOL_NAMES : [])])
      for (const e of asList(error.expected)) if (!known.has(String(e))) out.push(bad(ENV.expectedUnknown, `error.expected lists ${String(e)}, which the catalog does not have`))
      if (code === "OPERATION_REQUIRED" && error.expected === undefined) out.push(bad(ENV.expectedMissing, "OPERATION_REQUIRED carries expected"))
      const named = !request ? undefined : request.operation === "schema" && code === "OPERATION_NOT_FOUND" ? (typeof request.arguments.operation === "string" ? request.arguments.operation : typeof request.arguments.collection === "string" ? request.arguments.collection : undefined) : request.attempted
      if (named !== undefined && error.expected !== undefined && !(cat.binding === "mcp" && MCP_TOOL_NAMES.every((t) => asList(error.expected).includes(t)))) {
        const want = expectedAt(cat, code === "OPERATION_REQUIRED" ? named : named)
        if (!same(error.expected, want)) out.push(bad(ENV.expectedWrong, `error.expected ${JSON.stringify(error.expected)} is not what is valid at ${JSON.stringify(named)}: ${JSON.stringify(want)} (ATIP-0018 1.2)`))
      }
      if (named === undefined && error.expected !== undefined && cat.binding !== "mcp" && asList(error.expected).every((e) => known.has(String(e))) && ![undefined, ...cat.collections.keys()].some((c) => same(error.expected, expectedAt(cat, c))))
        out.push(bad(ENV.expectedWrong, `error.expected ${JSON.stringify(error.expected)} is valid at no point of the catalog: the root operation ids then the collection names, or the operation ids of one collection, in tree order (ATIP-0018 1.2)`))
    }
    if (error.refused === true && meta.work !== undefined) out.push(bad(ENV.refusalWork, "a refusal carries no meta.work"))
    for (const [i, d] of asList(error.details).entries()) {
      if (!isObject(d)) continue
      const e = codeEntry(cat, String(d.code))
      if (!e) out.push(bad(ENV.detailsCode, `error.details[${i}].code ${String(d.code)} is not in the registry`))
      else if (d.reason !== undefined && !asList(e.reasons).some((r) => isObject(r) && r.reason === d.reason)) out.push(bad(ENV.detailsReason, `error.details[${i}].reason ${String(d.reason)} is not registered under ${String(d.code)}`))
      if (isObject(d.hint)) out.push(...hintProblems(cat, d.hint, `error.details[${i}].hint`))
      out.push(...fieldProblems(cat, d, opId, request, `error.details[${i}]`))
    }
    // a WRONG_TOOL hint reroutes arguments the tool never read: only its operation is judged (ATIP-0021 2.1, ATIP-0040 1.4 and 1.5)
    if (isObject(error.hint) && error.reason === "WRONG_TOOL") {
      if (error.hint.operation !== undefined && !cat.ops.has(String(error.hint.operation))) out.push(bad(HNT.operation, `error.hint: the hint's operation ${String(error.hint.operation)} is not in the catalog`))
    } else if (isObject(error.hint)) out.push(...hintProblems(cat, error.hint, "error.hint"))
    out.push(...fieldProblems(cat, error, opId, request, "error"))
  }

  for (const w of asList(meta.warnings)) if (isObject(w) && !cat.warnings.some((r) => r.code === w.code)) out.push(bad(ENV.warning, `warning ${String(w.code)} is not in the warning registry`))

  if (op) {
    out.push(...previewProblems(op, env, request))
    out.push(...pageProblems(cat, op, env, request))
    out.push(...workProblems(cat, op, env, request))
    out.push(...dataProblems(cat, op, env, request))
  }
  out.push(...includedProblems(cat, op, env, request))
  return out
}

const INC = {
  on20: rule("included.on-2-0"),
  pathDuplicate: rule("included.path-duplicate"),
  pathInvalid: rule("included.path-invalid"),
  order: rule("included.order"),
  total: rule("included.total"),
  limit: rule("included.limit"),
  nextOperation: rule("included.next-operation"),
  nextArguments: rule("included.next-arguments"),
}
/** ATIP-0032 2.2 & 2.3: `meta.included` and embedded `many: true` relation limits. */
function includedProblems(cat: Catalog, op: JO | undefined, env: JO, request: Request | undefined): string[] {
  const meta = env.meta as JO
  const out: string[] = []
  if (meta.included !== undefined && meta.contractVersion === "2.0") {
    out.push(bad(INC.on20, "meta.included is not allowed on contract 2.0 (ATIP-0032 2.2)"))
    return out
  }
  if (!op) return out
  type Candidate = { path: string; len: number; relation: JO }
  const candidates: Candidate[] = []
  if (env.ok === true) {
    const query = queryOf(cat, op)
    const manyRelations = query ? asList(query.relations).filter((r): r is JO => isObject(r) && r.many === true) : []
    if (manyRelations.length > 0) {
      const data = env.data as J
      const output = outputOf(op, meta)
      const recordsPtr = isObject(output?.fields) && typeof output.fields.records === "string" ? output.fields.records : undefined
      const records: [string, JO][] = []
      if (recordsPtr !== undefined) {
        const hit = pointerGet(data, recordsPtr)
        if (hit.found) {
          if (Array.isArray(hit.value)) hit.value.forEach((item, i) => { if (isObject(item)) records.push([`${recordsPtr}/${i}`, item]) })
          else if (isObject(hit.value)) records.push([recordsPtr, hit.value])
        }
      } else if (splitId(String(op.operation)).verb === "list" && isObject(data) && Array.isArray(data.items)) {
        data.items.forEach((item, i) => { if (isObject(item)) records.push([`/items/${i}`, item]) })
      } else if (isObject(data)) {
        records.push(["", data])
      }
      for (const [prefix, record] of records) {
        for (const relation of manyRelations) {
          const name = String(relation.name)
          const value = record[name]
          if (Array.isArray(value)) candidates.push({ path: `${prefix}/${escapePointer(name)}`, len: value.length, relation })
        }
      }
    }
  }
  const effectiveLimit = (relation: JO): number | undefined => {
    const name = String(relation.name)
    if (request) {
      const opts = isObject(request.arguments.include) ? request.arguments.include[name] : undefined
      if (isObject(opts) && typeof opts.limit === "number") return opts.limit
      if (typeof relation.defaultLimit === "number") return relation.defaultLimit
      return typeof relation.maxLimit === "number" ? relation.maxLimit : undefined
    }
    return typeof relation.maxLimit === "number" ? relation.maxLimit : undefined
  }
  for (const cand of candidates) {
    const name = String(cand.relation.name)
    if (request && !(isObject(request.arguments.include) && Object.hasOwn(request.arguments.include, name))) continue
    const lim = effectiveLimit(cand.relation)
    if (lim !== undefined && cand.len > lim) out.push(bad(INC.limit, `${cand.path}: embedded many-relation array has ${cand.len} items, over effective limit ${lim} (ATIP-0032 2.2)`))
  }
  const included = objects(meta.included)
  if (included.length === 0) return out
  const seen = new Set<string>()
  let lastIdx = -1
  for (const [i, entry] of included.entries()) {
    const path = String(entry.path)
    if (seen.has(path)) {
      out.push(bad(INC.pathDuplicate, `meta.included[${i}]: path ${path} appears twice (ATIP-0032 2.2)`))
      continue
    }
    seen.add(path)
    const candIdx = candidates.findIndex((c) => c.path === path)
    if (candIdx < 0) {
      out.push(bad(INC.pathInvalid, `meta.included[${i}]: path ${path} does not resolve to an included many-relation array in data (ATIP-0032 2.2)`))
      continue
    }
    const cand = candidates[candIdx]
    const relName = String(cand.relation.name)
    if (request && !(isObject(request.arguments.include) && Object.hasOwn(request.arguments.include, relName))) {
      out.push(bad(INC.pathInvalid, `meta.included[${i}]: relation ${relName} was not requested in include (ATIP-0032 2.2)`))
      continue
    }
    if (candIdx < lastIdx) out.push(bad(INC.order, `meta.included[${i}]: path ${path} is out of record and query.relations order (ATIP-0032 2.2)`))
    lastIdx = candIdx
    if (typeof entry.total === "number" && entry.total <= cand.len) out.push(bad(INC.total, `meta.included[${i}]: total ${entry.total} must be strictly greater than embedded array length ${cand.len} (ATIP-0032 2.2)`))
    if (request) {
      const lim = effectiveLimit(cand.relation)
      if (lim !== undefined && cand.len !== lim) out.push(bad(INC.limit, `meta.included[${i}]: cut array at ${path} has ${cand.len} items, expected effective limit ${lim} (ATIP-0032 2.2)`))
    } else if (cand.len === 0) {
      out.push(bad(INC.limit, `meta.included[${i}]: cut array at ${path} is empty (ATIP-0032 2.2)`))
    }
    const next = isObject(entry.next) ? entry.next : {}
    out.push(...stepProblems(cat, next, `meta.included[${i}].next`))
    const expectedOp = `${String(cand.relation.collection)}.list`
    const nextOp = String(next.operation)
    if (cat.ops.has(nextOp) && nextOp !== expectedOp) out.push(bad(INC.nextOperation, `meta.included[${i}].next: operation is ${nextOp}, expected ${expectedOp} (ATIP-0032 2.3)`))
    const nextArgs = isObject(next.arguments) ? next.arguments : {}
    if (Object.hasOwn(nextArgs, "cursor") || Object.hasOwn(nextArgs, "limit")) out.push(bad(INC.nextArguments, `meta.included[${i}].next: arguments must not carry cursor or limit (ATIP-0032 2.3)`))
  }
  return out
}

/** The output `data` follows: the one `meta.output` names, or the operation's only one. */
function outputOf(op: JO, meta: JO): JO | undefined {
  const outs = asList(op.outputs).filter((o): o is JO => isObject(o) && o.batch !== true)
  if (typeof meta.output === "string") return outs.find((o) => nameOfRef(String(o.schemaRef)) === meta.output)
  return outs.length === 1 ? outs[0] : undefined
}

const DAT = {
  output: rule("data.output-unknown"),
  schema: rule("data.schema"),
  fieldsOrder: rule("fields.meta-order"),
  fieldsNone: rule("fields.meta-without-declaration"),
  fieldsMeta: rule("fields.meta-differs"),
  fieldsRelationOnly: rule("fields.meta-relation-only"),
  fieldsLeak: rule("fields.record-holds-unselected"),
  fieldsRelation: rule("fields.relation-unprojected"),
  fieldsUndeclared: rule("fields.meta-lists-undeclared"),
  fieldsKeep: rule("fields.keep-missing-from-meta"),
  fieldsAbsent: rule("fields.projection-without-meta"),
}
/** Whether the paths of `meta.fields` are selectable or kept in the output and the target of each relation. */
function declaredFieldPaths(cat: Catalog, op: JO, output: JO): Set<string> {
  const fields = output.fields as JO
  const set = new Set([...asList(fields.paths), ...asList(fields.keep)].map(String))
  for (const rel of asList(queryOf(cat, op)?.relations) as JO[]) {
    const t = targetFields(cat, String(rel.collection))
    const member = rel.many === true ? `${String(rel.name)}[]` : String(rel.name)
    set.add(String(rel.name))
    for (const p of [...(t?.paths ?? []), ...(t?.keep ?? [])]) set.add(`${member}.${p}`)
  }
  return set
}
function dataProblems(cat: Catalog, op: JO, env: JO, request: Request | undefined): string[] {
  const meta = env.meta as JO
  const answer = cat.schemas.get(String(meta.operation)) as JO
  const out: string[] = []
  if (env.ok === true && opIsSchema(op)) return out
  const data = env.data
  const isBatch = isObject(data) && Array.isArray(data.items) && asList(op.outputs).some((o) => isObject(o) && o.batch === true)
  if (isBatch) return batchProblems(cat, op, env, request)
  if (env.ok === false && env.data === undefined) return out
  const output = outputOf(op, meta)
  if (!output) {
    if (asList(op.outputs).filter((o) => isObject(o) && o.batch !== true).length > 1) out.push(bad(DAT.output, "meta.output names none of the operation's outputs (more than one is declared)"))
    else if (meta.output !== undefined) out.push(bad(DAT.output, `meta.output ${String(meta.output)} names none of the operation's outputs`))
    return out
  }
  const schemas = answer.schemas as JO
  const fields = isObject(output.fields) ? output.fields : undefined
  // the projection the request asks for; without the request, read from meta.fields and the records
  let plan: Plan | undefined
  if (fields) {
    const args: JO = request ? request.arguments : inferArguments(cat, op, fields, meta, data as J)
    plan = selectionPlan(cat, op, output, args)
    if (!request && Array.isArray(meta.fields) && plan.meta === undefined) plan = undefined
  }
  const planned = plan !== undefined && plan.meta !== undefined ? plan : undefined
  const projected = planned !== undefined
  const root: JO = planned ? projectedRoot(schemas, output, planned) : { $ref: String(output.schemaRef) }
  const failure = firstIssue(compileUser(root, schemas), data as J)
  if (failure) {
    const bare = planned ? planned.relations.filter((r) => r.kept === undefined).map((r) => r.name) : []
    const unprojectedRelation = bare.length > 0 && new RegExp(`/(${bare.join("|")})(/|$)`).test(failure.issue.at)
    const id = unprojectedRelation ? DAT.fieldsRelation : DAT.schema
    const tolerated = env.ok === false && errorOf(env)?.refused === false
    if (env.ok === true || !tolerated) out.push(bad(id, `data does not follow ${String(output.schemaRef)}${projected ? " as projected" : ""}: ${failure.text}`))
  }
  if (Array.isArray(meta.fields)) {
    if (!fields) out.push(bad(DAT.fieldsNone, "meta.fields on an operation whose output declares no fields"))
    else out.push(...projectionProblems(cat, op, output, plan as Plan, data as J, meta.fields.map(String), !!request))
  } else if (plan && plan.meta !== undefined && request) out.push(bad(DAT.fieldsAbsent, "a projection ran, so meta.fields lists the kept paths (ATIP-0030 1.1)"))
  return out
}
/** The input arguments a projected answer implies when the request is unknown: `fields` from the paths outside the relations, `include` from the relation paths. */
function inferArguments(cat: Catalog, op: JO, fields: JO, meta: JO, data: J): JO {
  const listed = asList(meta.fields).map(String)
  const out: JO = {}
  const relations = asList(queryOf(cat, op)?.relations) as JO[]
  const names = relations.map((r) => String(r.name))
  const under = (p: string) => names.find((n) => p === n || p.startsWith(`${n}[`) || p.startsWith(`${n}.`))
  const keep = asList(fields.keep).map(String)
  const top = listed.filter((p) => !under(p))
  if (top.length) out.fields = top.filter((p) => !keep.includes(p))
  const include: JO = {}
  for (const n of names) {
    const mine = listed.filter((p) => under(p) === n)
    if (!mine.length) continue
    const decl = relations.find((r) => r.name === n) as JO
    const target = targetFields(cat, String(decl.collection))
    const selected = mine.filter((p) => p !== n).map((p) => p.replace(new RegExp(`^${n}(\\[\\])?\\.?`), "")).filter((p) => p !== "" && !(target?.keep ?? []).includes(p))
    include[n] = mine.includes(n) ? {} : { fields: selected }
  }
  if (Object.keys(include).length) out.include = include
  void data
  return out
}
/** Whether `p` is a key of a declared map: it extends a declared entry whose schema is a map, or an array of maps (ATIP-0030 3). */
function isMapKey(cat: Catalog, op: JO, output: JO, declared: Set<string>, p: string): boolean {
  const schemas = prop(cat.schemas.get(String(op.operation)), "schemas")
  if (!isObject(schemas)) return false
  let record = cutNode(schemas, schemas[nameOfRef(String(output.schemaRef))])
  for (const token of pointerTokens(String(prop(output.fields, "records")))) record = cutNode(schemas, prop(record?.properties, token))
  if (record?.type === "array") record = cutNode(schemas, record.items)
  const isMap = (node: JO | undefined): boolean => node !== undefined && (isObject(node.additionalProperties) || node.additionalProperties === true) && Object.keys(isObject(node.properties) ? node.properties : {}).length === 0
  return [...declared].some((e) => (p.startsWith(`${e}.`) || p.startsWith(`${e}[`)) && isMap(resolvePath(schemas, record, e)))
}
/** ATIP-0030 4: `meta.fields` and the records follow the plan. */
function projectionProblems(cat: Catalog, op: JO, output: JO, plan: Plan, data: J, fieldsMeta: string[], known: boolean): string[] {
  const fields = output.fields as JO
  const problems: string[] = []
  const declared = declaredFieldPaths(cat, op, output)
  for (const p of fieldsMeta) if (!declared.has(p) && !isMapKey(cat, op, output, declared, p)) problems.push(bad(DAT.fieldsUndeclared, `meta.fields lists ${p}, which the output does not declare`))
  if (problems.length) return problems
  if (new Set(fieldsMeta).size !== fieldsMeta.length) problems.push(bad(DAT.fieldsMeta, "meta.fields lists a path twice"))
  const expected = plan.meta
  if (expected === undefined) return [...problems, bad(DAT.fieldsMeta, "meta.fields on an answer that no projection ran for")]
  const relationOnly = !plan.top
  const inRelation = (p: string) => plan.relations.some((r) => p === r.name || p.startsWith(`${r.name}[`) || p.startsWith(`${r.name}.`))
  if (relationOnly && fieldsMeta.some((p) => !inRelation(p))) problems.push(bad(DAT.fieldsRelationOnly, "a relation-only selection lists only the relation's kept paths in meta.fields, nothing for the top level (ATIP-0032 2 rule 6)"))
  else if (plan.top && asList(fields.keep).map(String).some((k) => !fieldsMeta.includes(k))) problems.push(bad(DAT.fieldsKeep, `the kept path ${asList(fields.keep).map(String).find((k) => !fieldsMeta.includes(k))} is missing from meta.fields`))
  else if (!same([...new Set(fieldsMeta)].sort(), [...new Set(expected)].sort())) problems.push(bad(DAT.fieldsMeta, `meta.fields ${JSON.stringify(fieldsMeta)} is not the kept paths ${JSON.stringify(expected)}${known ? "" : " (as implied by the answer)"}`))
  else if (!same(fieldsMeta, expected)) problems.push(bad(DAT.fieldsOrder, `meta.fields ${JSON.stringify(fieldsMeta)} lists the kept paths in another order than the declarations give: ${JSON.stringify(expected)} (ATIP-0030 4 rule 5)`))
  if (problems.length) return problems
  const there = pointerGet(data, String(fields.records))
  if (!there.found) return problems
  const records = Array.isArray(there.value) ? there.value : [there.value]
  const walk = (value: J, path: string, i: number) => {
    if (Array.isArray(value)) return value.forEach((v) => walk(v, path, i))
    if (!isObject(value)) return
    for (const key of Object.keys(value)) {
      const at = keyPath(path, key)
      if (path === "" && plan.relations.length === 0 && !plan.top) continue
      if (!presentIn(plan, at) && !(path === "" && !plan.top)) problems.push(bad(DAT.fieldsLeak, `record ${i} holds ${at}, which no selected path covers (ATIP-0030 4)`))
      else if (isObject(value[key]) || Array.isArray(value[key])) walk(value[key], Array.isArray(value[key]) ? `${at}[]` : at, i)
    }
  }
  for (const [i, rec] of records.entries()) if (rec !== undefined) walk(rec, "", i)
  return problems
}
const errorOf = (env: JO) => (isObject(env.error) ? env.error : undefined)
const opIsSchema = (op: JO) => op.operation === "schema"

const PRV = {
  committed: rule("preview.committed-missing"),
  digest: rule("preview.digest-missing"),
  effects: rule("preview.effects-missing"),
  next: rule("preview.commit-step-missing"),
  nextWrong: rule("preview.commit-step-differs"),
  nextArgs: rule("preview.commit-step-arguments"),
  commitIsPreview: rule("preview.request-with-commit"),
  committedWithout: rule("preview.committed-without-commit"),
  stale: rule("preview.stale-next-missing"),
  staleWrong: rule("preview.stale-next-not-preview"),
  staleArgs: rule("preview.stale-next-arguments"),
}
/** ATIP-0041 1: preview and commit. */
function previewProblems(op: JO, env: JO, request: Request | undefined): string[] {
  const meta = env.meta as JO
  const out: string[] = []
  const next = asList(meta.next) as JO[]
  const args = request?.arguments
  if (env.ok === true && op.effect === "destructive") {
    const data = isObject(env.data) ? env.data : {}
    if (typeof data.committed !== "boolean") return [bad(PRV.committed, "a destructive operation reports data.committed")]
    if (data.committed === false) {
      if (typeof data.planDigest !== "string") out.push(bad(PRV.digest, "a preview answers data.planDigest"))
      if (!Array.isArray(data.effects)) out.push(bad(PRV.effects, "a preview answers data.effects"))
      const step = next[0]
      if (!step) return [...out, bad(PRV.next, "a preview's meta.next leads with the commit step")]
      const a = isObject(step.arguments) ? step.arguments : {}
      // where the plan is remembered for the party, the step leaves its digest out (ATIP-0041 1.6)
      const digestLeftOut = isObject(op.planMemory) && !Object.hasOwn(a, "planDigest")
      if (step.operation !== meta.operation || a.commit !== true || (!digestLeftOut && a.planDigest !== data.planDigest)) out.push(bad(PRV.nextWrong, "a preview's meta.next[0] is its operation with commit: true and the planDigest"))
      if (args) {
        if (!same(omit(a, ["commit", "planDigest"]), omit(args, ["commit", "planDigest"]))) out.push(bad(PRV.nextArgs, "a preview's commit step repeats the request's arguments"))
        if (given(args, "commit")) out.push(bad(PRV.commitIsPreview, "a request with commit is not a preview"))
      }
    } else if (args && !given(args, "commit")) out.push(bad(PRV.committedWithout, "committed: true answers a request without commit"))
  }
  if (env.ok === false && isObject(env.error) && env.error.code === "PLAN_STALE") {
    const step = next[0]
    if (!step) out.push(bad(PRV.stale, "PLAN_STALE's meta.next leads with the preview"))
    else {
      const a = isObject(step.arguments) ? step.arguments : {}
      if (step.operation !== meta.operation || Object.hasOwn(a, "commit") || Object.hasOwn(a, "planDigest")) out.push(bad(PRV.staleWrong, "PLAN_STALE's meta.next[0] is the preview: the operation without commit and planDigest"))
      if (args && !same(a, omit(args, ["commit", "planDigest", "cursor"]))) out.push(bad(PRV.staleArgs, "PLAN_STALE's preview step repeats the request's other arguments, without its cursor (ATIP-0041 1.3)"))
    }
  }
  return out
}

const PAG = {
  cursorStep: rule("page.cursor-step-without-next-cursor"),
  nextMissing: rule("page.next-cursor-without-step"),
  nextArguments: rule("page.step-arguments"),
  returned: rule("page.returned-differs"),
}
/** ATIP-0028 1: paging. On 2.0 `nextCursor` is present exactly when `meta.next` holds the same step with `cursor`; on 2.1 `nextCursor` carries it alone. */
function pageProblems(cat: Catalog, op: JO, env: JO, request: Request | undefined): string[] {
  const meta = env.meta as JO
  if (!isObject(meta.page)) return []
  const out: string[] = []
  const next = asList(meta.next) as JO[]
  // A preview's commit step echoes the page's own cursor with commit: true (ATIP-0041 1.1) and is no next page.
  const cursorSteps = next.filter((s) => isObject(s.arguments) && Object.hasOwn(s.arguments, "cursor") && s.arguments.commit !== true)
  const nextCursor = meta.page.nextCursor
  if (typeof nextCursor === "string") {
    const matching = cursorSteps.some((s) => s.operation === meta.operation && prop(s.arguments, "cursor") === nextCursor)
    const wanted = request ? { ...request.arguments, cursor: nextCursor } : undefined
    if (!matching && meta.contractVersion === "2.0") out.push(bad(PAG.nextMissing, "meta.page.nextCursor is present, but meta.next holds no step of this operation with that cursor"))
    else if (cursorSteps.some((s) => s.operation !== meta.operation || prop(s.arguments, "cursor") !== nextCursor || (wanted !== undefined && !same(s.arguments, wanted)))) out.push(bad(PAG.nextArguments, "the next-page step is the request's arguments plus cursor"))
  } else if (cursorSteps.length) out.push(bad(PAG.cursorStep, "meta.next holds a step with cursor, but meta.page has no nextCursor"))
  const records = isObject(env.data) && Array.isArray(env.data.items) ? env.data.items : undefined
  if (records && records.length !== meta.page.returned) out.push(bad(PAG.returned, `meta.page.returned ${String(meta.page.returned)} is not the number of records, ${records.length}`))
  void cat
  return out
}

const WRK = {
  accepted: rule("work.accepted-not-working"),
  acceptedNext: rule("work.accepted-next-not-monitor"),
  acceptedId: rule("work.monitor-step-other-work"),
  monitorWork: rule("work.monitor-without-work"),
  waitDone: rule("work.wait-ends-done"),
  failedDone: rule("work.failed-answer-state-done"),
  workingCode: rule("work.working-not-timeout"),
  timeoutState: rule("work.timeout-state"),
  timeoutNext: rule("work.timeout-next-not-wait"),
  endedCode: rule("work.ended-not-failed-or-incomplete"),
  noWait: rule("work.monitor-without-wait-fails"),
  stray: rule("work.on-other-operation"),
  stamps: rule("work.timestamps-order"),
  monitorNext: rule("work.monitor-next-missing"),
}
/** ATIP-0044 1: accepted work and its monitor. */
function workProblems(cat: Catalog, op: JO, env: JO, request: Request | undefined): string[] {
  const meta = env.meta as JO
  const work = isObject(meta.work) ? meta.work : undefined
  const out: string[] = []
  const monitors = [...cat.ops.values()].filter((o) => isObject(o.async)).map((o) => String(prop(o.async, "monitor")))
  const isMonitor = monitors.includes(String(op.operation))
  const refused = isObject(env.error) && env.error.refused === true
  if (work && Date.parse(String(work.updatedAt)) < Date.parse(String(work.createdAt))) out.push(bad(WRK.stamps, "meta.work.updatedAt is before createdAt"))
  // a preview or a dry run starts no work (ATIP-0044 1.1); without its request, an answer without work of an operation that takes dryRun may be one
  const tried =
    (op.effect === "destructive" && prop(env.data, "committed") === false) ||
    (request ? request.arguments.dryRun === true : !work && fullArguments(op, cat).some((a) => a.name === "dryRun"))
  if (isObject(op.async) && env.ok === true && tried) {
    if (work) out.push(bad(WRK.stray, "meta.work on a preview or a dry run, which starts no work"))
  } else if (isObject(op.async) && env.ok === true) {
    if (!work || work.state !== "working") out.push(bad(WRK.accepted, "an accepted answer carries meta.work with state working, never done"))
    const step = objects(meta.next)[0]
    const a = step && isObject(step.arguments) ? step.arguments : {}
    if (!step || step.operation !== prop(op.async, "monitor") || a.wait !== true) out.push(bad(WRK.acceptedNext, "an accepted answer's meta.next[0] is the monitor step with wait: true"))
    else if (work && a.id !== work.id) out.push(bad(WRK.acceptedId, "the monitor step names the work id"))
  }
  if (isMonitor) {
    if (!refused && !work) out.push(bad(WRK.monitorWork, "every answer of a monitor carries meta.work"))
    if (work && !refused) {
      const waiting = request ? request.arguments.wait === true : undefined
      const code = isObject(env.error) ? String(env.error.code) : undefined
      const condition = code ? conditionOf(code) : undefined
      if (env.ok === true) {
        if (waiting === true && work.state !== "done") out.push(bad(WRK.waitDone, "a successful wait ends with state done"))
        if (work.state === "working") {
          const step = objects(meta.next)[0]
          if (!step || step.operation !== op.operation) out.push(bad(WRK.monitorNext, "a monitor that reports working leads meta.next with the monitor step"))
        }
      } else {
        if (work.state === "done") out.push(bad(WRK.failedDone, "a failed answer never reports state done"))
        if (work.state === "working" && condition !== "TIMEOUT") out.push(bad(WRK.workingCode, "a wait that ends with state working is the tool's TIMEOUT code"))
        if (condition === "TIMEOUT") {
          if (work.state !== "working") out.push(bad(WRK.timeoutState, "a TIMEOUT answer keeps state working"))
          const step = objects(meta.next)[0]
          if (!step || step.operation !== op.operation || !isObject(step.arguments) || step.arguments.wait !== true) out.push(bad(WRK.timeoutNext, "a TIMEOUT's meta.next[0] is the same wait"))
        }
        if ((work.state === "failed" || work.state === "cancelled") && condition !== "FAILED" && condition !== "INCOMPLETE" && condition !== "TIMEOUT") out.push(bad(WRK.endedCode, "a wait that ends with failed or cancelled is a FAILED or INCOMPLETE code"))
        if (waiting === false && !refused) out.push(bad(WRK.noWait, "a monitor without wait succeeds in every state"))
      }
    }
  } else if (work && !isObject(op.async)) out.push(bad(WRK.stray, "meta.work on an operation that is neither accepted work nor a monitor"))
  return out
}

const BAT = {
  index: rule("batch.index"),
  order: rule("batch.order"),
  twoFailed: rule("batch.two-failed"),
  count: rule("batch.count"),
  itemError: rule("batch.item-error"),
  itemData: rule("batch.item-data"),
  incomplete: rule("batch.incomplete-code"),
  noFailure: rule("batch.success-with-failure"),
  skipped: rule("batch.skipped-without-failure"),
}
/** CLI batches: the report's shape, order and its relation to the error. */
function batchProblems(cat: Catalog, op: JO, env: JO, request: Request | undefined): string[] {
  const out: string[] = []
  const data = env.data as JO
  const why = contractProblem("batch-report", data)
  if (why) return [why]
  const items = data.items as JO[]
  items.forEach((it, i) => {
    if (it.index !== i) out.push(bad(BAT.index, `item ${i} has index ${String(it.index)}`))
  })
  const rank = (s: unknown) => (s === "written" || s === "unchanged" ? 0 : s === "failed" ? 1 : 2)
  for (let i = 1; i < items.length; i++) if (rank(items[i].status) < rank(items[i - 1].status)) out.push(bad(BAT.order, "items are written or unchanged, then at most one failed, then skipped"))
  const failed = items.filter((it) => it.status === "failed")
  if (failed.length > 1) out.push(bad(BAT.twoFailed, "at most one item failed"))
  if (request?.batch && items.length !== request.batch.length) out.push(bad(BAT.count, `the report has ${items.length} items for ${request.batch.length} submitted`))
  // An item's data follows one of the operation's single outputs (ATIP-0047 2.2 names no one output).
  const singles = asList(op.outputs).filter((o): o is JO => isObject(o) && o.batch !== true)
  const answer = cat.schemas.get(String(op.operation)) as JO
  for (const it of items) {
    if (isObject(it.error)) {
      const e = codeEntry(cat, String(it.error.code))
      if (!e) out.push(bad(BAT.itemError, `item ${String(it.index)}: ${String(it.error.code)} is not in the registry`))
      else if (e.refused !== it.error.refused || e.retryable !== it.error.retryable) out.push(bad(BAT.itemError, `item ${String(it.index)}: refused or retryable differs from the registry`))
      if (it.error.refused === true && it.error.code !== undefined && isRefusalCode(String(it.error.code)) === false) out.push(bad(BAT.itemError, `item ${String(it.index)}: refused contradicts the condition`))
    }
    if (it.data !== undefined && singles.length > 0) {
      const why: string[] = []
      for (const single of singles) {
        const w = rejection(namedShape(answer.schemas as JO, nameOfRef(String(single.schemaRef))), it.data)
        if (!w) break
        why.push(`${String(single.schemaRef)}: ${w}`)
      }
      if (why.length === singles.length) out.push(bad(BAT.itemData, `item ${String(it.index)}: data follows none of the operation's outputs (${why.join("; ")})`))
    }
  }
  const error = isObject(env.error) ? env.error : undefined
  if (failed.length === 1 && !(error && error.code === "BATCH_INCOMPLETE" && error.field === `/${String(failed[0].index)}` && error.refused === false)) out.push(bad(BAT.incomplete, "a failed item means BATCH_INCOMPLETE, refused false, field /<index>"))
  if (failed.length === 0 && env.ok === false) out.push(bad(BAT.noFailure, "a batch with no failed item is a success"))
  if (failed.length === 0 && env.ok === true && items.some((it) => it.status === "skipped")) out.push(bad(BAT.skipped, "a skipped item follows a failed one"))
  return out
}

const STR = {
  start: rule("stream.no-start"),
  end: rule("stream.cut-off"),
  after: rule("stream.line-after-end"),
  twice: rule("stream.start-or-end-twice"),
  operation: rule("stream.operation-unknown"),
  noOutput: rule("stream.operation-declares-no-stream"),
  agree: rule("stream.start-end-differ"),
  output: rule("stream.output"),
  event: rule("stream.event-schema"),
  compact: rule("stream.not-compact"),
}
/** A stream (ATIP-0045 1): `start`, events that follow `eventRef`, `end` with an envelope that agrees with the start line. */
function streamProblems(lines: J[], ctx: Ctx): string[] {
  const { cat } = ctx
  const out: string[] = []
  for (const [i, line] of lines.entries()) {
    const why = contractProblem("stream-line", line)
    if (why) return [bad(ruleOf(why), `line ${i}: ${why.slice(why.indexOf(": ") + 2)}`)]
  }
  const ls = lines as JO[]
  if (ls[0]?.type !== "start") return [bad(STR.start, "a stream begins with a start line")]
  const endAt = ls.findIndex((l) => l.type === "end")
  if (endAt < 0) return [bad(STR.end, "a stream without an end line was cut off")]
  if (endAt !== ls.length - 1) return [bad(STR.after, "no line follows the end line")]
  if (ls.filter((l) => l.type === "start").length !== 1 || ls.filter((l) => l.type === "end").length !== 1) return [bad(STR.twice, "a stream has one start and one end line")]
  const start = ls[0]
  const end = ls.at(-1) as JO
  const result = end.result as JO
  const meta = result.meta as JO
  const op = cat.ops.get(String(start.operation))
  if (!op) return [bad(STR.operation, `start.operation ${String(start.operation)} is not an operation of the catalog`)]
  const streams = asList(op.outputs).filter((o): o is JO => isObject(o) && o.kind === "stream")
  if (streams.length === 0) out.push(bad(STR.noOutput, `${String(start.operation)} declares no stream output`))
  for (const k of ["tool", "toolVersion", "contract", "contractVersion", "schemaVersion"]) if (start[k] !== meta[k]) out.push(bad(STR.agree, `the start line's ${k} ${String(start[k])} differs from the end result's ${String(meta[k])}`))
  if (start.operation !== meta.operation) out.push(bad(STR.agree, "the start line's operation differs from the end result's"))
  if (start.output !== meta.output) out.push(bad(STR.agree, "the start line's output differs from the end result's"))
  if (streams.length > 1 && start.output === undefined) out.push(bad(STR.output, "start.output names the stream output when the operation declares more than one output"))
  const output = start.output === undefined ? (streams.length === 1 ? streams[0] : undefined) : streams.find((o) => nameOfRef(String(o.schemaRef)) === start.output)
  if (!output) return [...out, bad(STR.output, `start.output ${String(start.output)} names none of the stream outputs`)]
  const answer = cat.schemas.get(String(start.operation)) as JO
  const events = namedShape(answer.schemas as JO, nameOfRef(String(output.eventRef)))
  for (const [i, line] of ls.entries())
    if (line.type === "event") {
      const why = rejection(events, line.data as J)
      if (why) out.push(bad(STR.event, `line ${i}: event data does not follow ${String(output.eventRef)}: ${why}`))
    }
  out.push(...envelopeProblems(result, ctx))
  return out
}

// ---- the bindings: rendering a step (T9), the CLI argv, the HTTP and MCP framing ----
const kebab = (name: string) => name.replace(/[A-Z]/g, (c) => `-${c.toLowerCase()}`)
const camel = (name: string) => name.replace(/-([a-z0-9])/g, (_, c: string) => c.toUpperCase())

/** T9 (ATIP-0034 4): the argv of a step in its two forms: `id` and `parent` as operand and flag, or left in `--input`. */
function renderCliForms(cat: Catalog, step: JO): string[][] {
  const args = isObject(step.arguments) ? step.arguments : {}
  const op = cat.ops.get(String(step.operation))
  const words = String(step.operation).split(".")
  const item = op !== undefined && isItemOperation(cat, op)
  const controls: string[] = []
  for (const name of CONTROL_ORDER) {
    if (!Object.hasOwn(args, name)) continue
    const v = args[name]
    if (v === true) controls.push(`--${kebab(name)}`)
    else if (v !== false) controls.push(`--${kebab(name)}=${Array.isArray(v) ? v.join(",") : String(v)}`)
  }
  const form = (inline: boolean): string[] => {
    const argv = [...words]
    const emitted: string[] = []
    if (inline) {
      if (item && Object.hasOwn(args, "id")) {
        argv.push(String(args.id))
        emitted.push("id")
      }
      if (Object.hasOwn(args, "parent")) {
        argv.push(`--parent=${String(args.parent)}`)
        emitted.push("parent")
      }
    }
    argv.push(...controls)
    const rest = Object.fromEntries(Object.entries(args).filter(([k]) => !CONTROL_ORDER.includes(k) && !emitted.includes(k)))
    if (Object.keys(rest).length) argv.push(`--input=${JSON.stringify(rest)}`)
    argv.push("--json")
    return argv
  }
  return [form(true), form(false)]
}

/** Why an argv is malformed: the reason and `field` of its case (ATIP-0033 2.4). */
type Malformed = { reason: "SYNTAX" | "UNKNOWN_ARGUMENT"; field: string; why: string }
/**
 * What a CLI argv gives. `opaque`: the recording does not tell the input document (the argv is malformed, `--input` names a file or stdin,
 * or a JSON source is broken), so nothing is judged by its arguments. `notJson`: the broken JSON source.
 */
type Parsed = { operation?: string; attempted: string; arguments: JO; batch?: JO[]; opaque?: boolean; malformed?: Malformed; notJson?: string }
/** `--name`, `--name=value` or `-` with one letter, `name` as in ATIP-0033 2.1. */
const OPTION = /^(?:--([a-z][a-z0-9]*(?:-[a-z0-9]+)*)(?:=(.*))?|-([a-zA-Z]))$/s
const HELP_OR_VERSION = ["--help", "-h", "--version", "-V"]
/**
 * The input document a CLI argv gives (ATIP-0033, ATIP-0034): the words of the id, flags by their kebab-case names, `-x` shorts, operands
 * by `cli.position`, comma lists, repeated flags, `--input` (merged over argv). A malformed argv is judged by the first element at fault,
 * operands last (ATIP-0033 2.4 and 2.5), and only an argv without a fault has its `--input` and values read.
 */
function parseArgv(cat: Catalog, argv: string[]): Parsed {
  let i = 0
  // `--json` may also stand before the command words (ATIP-0010 1.4)
  while (argv[i] === "--json") i++
  let id = ""
  let attempted = ""
  const w0 = argv[i] !== undefined && !argv[i].startsWith("-") ? argv[i] : undefined
  if (w0 !== undefined) {
    i++
    if (cat.collections.has(w0)) {
      const w1 = argv[i] !== undefined && !argv[i].startsWith("-") ? argv[i] : undefined
      if (w1 !== undefined) {
        i++
        attempted = `${w0}.${w1}`
        id = attempted
      } else attempted = w0
    } else {
      attempted = w0
      id = w0
    }
  }
  const op = cat.ops.get(id)
  // a request that names no operation is answered for that, whatever else argv holds (ATIP-0033 2.5)
  if (!op) return { attempted, arguments: {} }
  const result: Parsed = { operation: id, attempted, arguments: {} }
  // `--help` and `--version` are answered before argv is read further (ATIP-0035 1.2), so no argument decides that answer
  const end = argv.indexOf("--", i)
  if (argv.slice(i, end < 0 ? argv.length : end).some((w) => HELP_OR_VERSION.includes(w))) return { ...result, opaque: true }
  const args = fullArguments(op, cat)
  const operands = args.filter((a) => typeof prop(a.cli, "position") === "number").toSorted((a, b) => Number(prop(a.cli, "position")) - Number(prop(b.cli, "position")))
  const options = args.filter((a) => !operands.includes(a))
  const byName = new Map(options.map((a) => [kebab(String(a.name)), a]))
  const byShort = new Map(options.filter((a) => typeof prop(a.cli, "short") === "string").map((a) => [String(prop(a.cli, "short")), a]))
  const given: [JO, string | true][] = []
  const operandWords: string[] = []
  const once = new Set<string>()
  let source: string | undefined
  const fault = (reason: Malformed["reason"], field: string, why: string): Parsed => ({ ...result, arguments: field === "" ? {} : { [field.slice(1)]: true }, opaque: true, malformed: { reason, field, why } })
  for (; i < argv.length; i++) {
    const w = argv[i]
    if (w === "--") {
      operandWords.push(...argv.slice(i + 1))
      break
    }
    if (w === "-" || !w.startsWith("-")) {
      operandWords.push(w)
      continue
    }
    const match = OPTION.exec(w)
    if (!match) return fault("SYNTAX", "", `${w} is no option`)
    const [, long, joined, letter] = match
    // the transport switches; `--help` and `--version` reach here only with a joined value
    if (long === "json" || long === "help" || long === "version") {
      if (joined !== undefined) return fault("SYNTAX", "", `${w} joins a value to a switch`)
      continue
    }
    const a = long === undefined ? byShort.get(letter) : byName.get(long)
    if (!a && long !== "input") return fault("UNKNOWN_ARGUMENT", `/${long === undefined ? letter : camel(long)}`, `${w} is no option of ${id}`)
    if (a && (argType(a) === "boolean" || prop(a.cli, "count") === true)) {
      if (joined !== undefined) return fault("SYNTAX", "", `${w} joins a value to a switch`)
      given.push([a, true])
      continue
    }
    if (!a || !argRepeatable(a)) {
      const name = a ? String(a.name) : "input"
      if (once.has(name)) return fault("SYNTAX", "", `${w} gives an option that takes one value again`)
      once.add(name)
    }
    let value = joined
    if (value === undefined) {
      value = argv[i + 1]
      if (value === undefined || (value.startsWith("-") && value !== "-")) return fault("SYNTAX", "", `${w} has no value`)
      i++
    }
    if (a) given.push([a, value])
    else source = value
  }
  for (const a of operands) {
    if (operandWords.length === 0) break
    if (prop(a.cli, "variadic") === true) for (const w of operandWords.splice(0)) given.push([a, w])
    else given.push([a, operandWords.shift() as string])
  }
  if (operandWords.length) return fault("SYNTAX", "", `no position is left for the operand ${JSON.stringify(operandWords[0])}`)
  const parse = (what: string, text: string): J | undefined => {
    try {
      return JSON.parse(text) as J
    } catch {
      result.opaque = true
      result.notJson = `${what} is not JSON`
      return undefined
    }
  }
  const doc: JO = {}
  for (const [a, raw] of given) {
    const name = String(a.name)
    const type = argType(a)
    const one = (s: string): J => (type === "integer" || type === "number" ? (Number.isNaN(Number(s)) ? s : Number(s)) : type === "json" ? (parse(`--${kebab(name)}`, s) ?? s) : s)
    if (type === "boolean") doc[name] = true
    else if (prop(a.cli, "count") === true) doc[name] = Number(doc[name] ?? 0) + 1
    else if (raw !== true) {
      const values = prop(a.cli, "commaList") === true || name === "fields" ? raw.split(",").map(one) : [one(raw)]
      doc[name] = argRepeatable(a) ? [...asList(doc[name]), ...values] : values[0]
    }
  }
  let input: J | undefined
  // inline JSON is in the argv; the content of a file or of stdin (`-`) is not (ATIP-0034 1.2)
  if (source !== undefined) {
    if (source === "" || source.startsWith("{") || source.startsWith("[")) input = parse("--input", source)
    else result.opaque = true
  }
  if (Array.isArray(input)) result.batch = input as JO[]
  else result.arguments = isObject(input) ? { ...doc, ...input } : doc
  return result
}

type Exchange = { scenario?: string; from?: { exchange: number; next?: number; hint?: boolean }; request: JO; response: JO; notifications?: JO[] }
/** An HTTP session's `authentication`: the `Authorization` values the deployment accepts, and the operations that answer without a caller. */
type Authentication = { credentials?: string[]; open?: string[] }
type ExchangeFile = { binding: string; tool: string; title?: string; base?: string; transport?: string; authentication?: Authentication; catalog?: { operations?: JO[]; collections?: JO[]; schemas?: JO[] }; exchanges: Exchange[] }
type Reference = { cat: Catalog; envelopes: Map<string, JO>; streams: Map<string, JO[]> }

function sseEvents(body: string): { ids: string[]; event?: string; data?: string; other: string[] }[] {
  return body
    .split("\n\n")
    .filter((b) => b.length)
    .map((block) => {
      const ev: { ids: string[]; event?: string; data?: string; other: string[] } = { ids: [], other: [] }
      for (const line of block.split("\n")) {
        if (line.startsWith("id: ")) ev.ids.push(line.slice(4))
        else if (line.startsWith("event: ")) ev.event = line.slice(7)
        else if (line.startsWith("data: ")) ev.data = line.slice(6)
        else ev.other.push(line)
      }
      return ev
    })
}
/** The envelope an exchange recorded, whatever the binding. */
function recordedEnvelope(file: Pick<ExchangeFile, "binding">, ex: Exchange): JO | undefined {
  const r = ex.response
  if (file.binding === "cli") return asList(r.stdout as J).at(-1) as JO | undefined
  if (file.binding === "mcp") return isObject(r.result) ? (r.result.structuredContent as JO | undefined) : isObject(r.error) ? (prop(r.error, "data") as JO | undefined) : undefined
  const body = r.body
  if (!isObject(body)) return undefined
  return isObject(body.error) && typeof body.type === "string" ? (omit(body, ["type", "title", "status", "detail", "instance"]) as JO) : body
}
function renderedStep(file: ExchangeFile, ex: Exchange, all: Exchange[]): J | undefined {
  if (!ex.from) return undefined
  const source = all[ex.from.exchange]
  if (!source) return undefined
  const env = recordedEnvelope(file, source)
  if (!env) return undefined
  if (ex.from.hint) return isObject(env.error) && isObject(env.error.hint) ? env.error.hint : undefined
  return asList(prop(env.meta, "next"))[ex.from.next ?? 0]
}

const EXC = {
  binding: rule("exchange.binding"),
  shape: rule("exchange.shape"),
  argumentsDiffer: rule("cli.flags-and-input-differ"),
  step: rule("exchange.from-without-step"),
  rendering: rule("exchange.step-not-rendered"),
  scenario: rule("exchange.scenario-differs"),
  scenarioUnknown: rule("exchange.scenario-unknown"),
  sameArguments: rule("exchange.same-arguments-other-answer"),
}
/**
 * The acme operations whose answer is fixed by their arguments alone: an operation is listed only if nothing but its
 * arguments decides its answer (no store, no clock, no earlier request). `build` decides from `quiet` and `verbose`:
 * `quiet: true` is the quiet result, `verbose: 0` the failure after one event, otherwise three events and the result.
 * Within one session, equal arguments then get equal answers, whatever happens between. Left out of the comparison are the
 * requests refused before the operation runs, for a reason that is no argument of it (ATIP-0024 1.1 step 1): no credential or
 * an invalid one (`AUTHENTICATION_REQUIRED`), a framing failure (`INPUT_INVALID` with a framing reason, or
 * `INPUT_TOO_LARGE` with `TOO_MANY_BYTES`), and `WRONG_TOOL`. A refusal of the arguments themselves (step 2) is compared.
 */
const FIXED_BY_ARGUMENTS = ["build"]
const FRAMING_REASONS = ["SYNTAX", "NOT_JSON", "NOT_OBJECT", "EMPTY", "UNREADABLE", "STDIN_TTY", "BATCH_UNSUPPORTED"]
/** Whether an answer is a refusal before the operation ran (ATIP-0024 1.1 step 1), which no argument of the operation decides. */
function refusedBeforeTheOperation(env: JO | undefined): boolean {
  const error = env === undefined ? undefined : errorOf(env)
  if (!error) return false
  if (error.code === "AUTHENTICATION_REQUIRED") return true
  if (error.code === "INPUT_INVALID") return error.reason === "WRONG_TOOL" || FRAMING_REASONS.includes(String(error.reason))
  return error.code === "INPUT_TOO_LARGE" && error.reason === "TOO_MANY_BYTES"
}
/** The operation a recorded request names, and the request without what does not belong to the arguments (a CLI argv is compared as parsed, an MCP `_meta` is left out). */
function requestedOperation(file: ExchangeFile, ex: Exchange, cat: Catalog, base: string): { operation: string; request: J } | undefined {
  if (file.binding === "cli") {
    const parsed = Array.isArray(ex.request.argv) ? parseArgv(cat, ex.request.argv as string[]) : undefined
    return parsed?.operation && !parsed.opaque ? { operation: parsed.operation, request: parsed.arguments } : undefined
  }
  if (file.binding === "http") {
    const resolved = resolveRoute(cat, base, String(ex.request.path))
    const route = resolved.kind === "operation" ? resolved.routes.find((r) => r.methods.includes(String(ex.request.method)) || (ex.request.method === "HEAD" && r.methods.includes("GET"))) : undefined
    return route ? { operation: String(route.op.operation), request: requestOf(file, ex) } : undefined
  }
  const inner = isObject(ex.request.params) ? prop(ex.request.params, "arguments") : undefined
  return isObject(inner) && typeof inner.operation === "string" ? { operation: inner.operation, request: requestOf(file, ex) } : undefined
}
/** The rules over one exchange file of a binding (T1 to T11). */
function exchangeProblems(file: ExchangeFile, ref: Reference): string[] {
  const out: string[] = []
  if (!["cli", "http", "mcp"].includes(file.binding)) return [bad(EXC.binding, `binding ${file.binding} is none of cli, http, mcp`)]
  const stdio = file.binding === "mcp" && file.transport === "stdio"
  // a session may talk to the reference catalog with some operation documents replaced; that catalog is judged like any other
  const replaced = [...(file.catalog?.schemas ?? []), ...(file.catalog?.operations ?? []), ...(file.catalog?.collections ?? [])]
  const served = replaced.reduce((c, doc) => substitute(c, { data: doc }), ref.cat)
  if (file.catalog) out.push(...catalogProblems(served))
  const cat = projectCatalog(served, file.binding, stdio)
  const base = file.base ?? ""
  const argumentsOf = new Map<string, string>()
  let missing401: string | undefined
  const mcpState: McpState = { tasks: new Set(), unlooked: new Set() }
  const fixedAnswers = new Map<string, { answer: string; at: number }>()
  file.exchanges.forEach((ex, n) => {
    const where = `exchange ${n}`
    if (n === 0) {
      mcpState.tasks.clear()
      mcpState.unlooked.clear()
    }
    if (ex.scenario && file.binding === "cli" && Array.isArray(ex.request.argv)) {
      const parsed = parseArgv(cat, ex.request.argv as string[])
      if (!parsed.opaque) {
        const key = canonical([parsed.operation, parsed.arguments, parsed.batch])
        const first = argumentsOf.get(ex.scenario)
        if (first !== undefined && first !== key) out.push(bad(EXC.argumentsDiffer, `${where}: the argv gives other arguments than an earlier exchange with the same answer`))
        argumentsOf.set(ex.scenario, key)
      }
    }
    const problems = file.binding === "cli" ? cliExchange(ex, cat) : file.binding === "http" ? httpExchange(ex, cat, base, file.authentication) : mcpExchange(ex, cat, ref, mcpState)
    out.push(...problems.map((p) => bad(ruleOf(p), `${where}: ${p.slice(p.indexOf(": ") + 2)}`)))
    const step = renderedStep(file, ex, file.exchanges)
    if (ex.from && !step) out.push(bad(EXC.step, `${where}: from names a step that does not exist`))
    if (step && isObject(step)) {
      const rendered = renderRequest(file, step, base, cat)
      const actual = requestOf(file, ex)
      if (!rendered.some((r) => sameRequest(r, actual))) out.push(bad(EXC.rendering, `${where}: the request is not the rendering of the step it follows (T9): expected ${JSON.stringify(rendered[0])}`))
    }
    if (ex.scenario) out.push(...scenarioProblems(file, ex, ref, where))
    if (file.binding === "http" && isObject(ex.response.body) && isObject(ex.response.body.error) && ex.response.status === 401 && ex.response.body.error.code === "AUTHENTICATION_REQUIRED" && ex.response.body.error.reason === "MISSING") {
      const body = clone(ex.response.body) as JO
      if (isObject(body.meta)) for (const k of Object.keys(body.meta)) if (/^x-/.test(k)) delete body.meta[k]
      const key = canonical([ex.response.status, ex.response.headers ?? {}, body])
      if (missing401 !== undefined && missing401 !== key) out.push(bad(HTP.enumeration, `${where}: the 401 MISSING answer differs from an earlier one of the session; a caller without a credential could tell which routes exist (ATIP-0017 2.1)`))
      missing401 ??= key
    }
    const asked = requestedOperation(file, ex, cat, base)
    if (asked && FIXED_BY_ARGUMENTS.includes(asked.operation) && !refusedBeforeTheOperation(recordedEnvelope(file, ex))) {
      const key = canonical([asked.operation, asked.request])
      const answer = canonical(ex.response.result ?? ex.response.body ?? ex.response)
      const first = fixedAnswers.get(key)
      if (first === undefined) fixedAnswers.set(key, { answer, at: n })
      else if (first.answer !== answer) out.push(bad(EXC.sameArguments, `${where}: the request of exchange ${first.at}, answered otherwise: ${asked.operation} answers the same arguments the same way`))
    }
  })
  return out
}

const HTP = {
  enumeration: rule("http.401-missing-answers-differ"),
  challenge: rule("http.challenge-missing"),
  challengeBare: rule("http.challenge-bare"),
  challengeError: rule("http.challenge-error-attribute"),
  discoveryStatus: rule("http.discovery-status"),
  discoveryHead: rule("http.discovery-head"),
  discoveryType: rule("http.discovery-content-type"),
  apiCatalog: rule("http.api-catalog"),
  body: rule("http.body-is-not-one-envelope"),
  problemMembers: rule("http.problem-members"),
  problemType: rule("http.problem-type"),
  problemTitle: rule("http.problem-title"),
  problemStatus: rule("http.problem-status-differs"),
  problemDetail: rule("http.problem-detail"),
  contentType: rule("http.content-type"),
  sseFields: rule("http.sse-fields"),
  sseData: rule("http.sse-data-compact"),
  sseEvent: rule("http.sse-event-name"),
  sseStatus: rule("http.sse-status"),
  t10: rule("http.t10-order"),
  status: rule("http.status"),
  statusVerdict: rule("http.status.verdict"),
  status429: rule("http.status.limited"),
  status503: rule("http.status.unavailable"),
  status410: rule("http.status.expired-item"),
  status201: rule("http.status.created"),
  status202: rule("http.status.accepted"),
  statusPreview: rule("http.status.preview"),
  allow: rule("http.allow"),
  acceptQuery: rule("http.accept-query"),
  location: rule("http.location"),
  link: rule("http.link-next"),
  retryAfter: rule("http.retry-after"),
  cache: rule("http.cache-control"),
  etag: rule("http.etag"),
  options: rule("http.options"),
  fieldFraming: rule("http.framing-field"),
  schemaAnswer: rule("schema.answer-differs"),
  schemaMeta: rule("schema.answer-meta"),
  schemaBroken: rule("schema.answer-for-broken-input"),
  schemaRefusal: rule("schema.refusal-code"),
  schemaUnknown: rule("schema.answers-unknown"),
  schemaWarnings: rule("schema.empty-registry-expected"),
}

/** The `WWW-Authenticate` challenge of a 401 (ATIP-0017 2.2): a Bearer one follows RFC 6750 section 3; another scheme is the deployment's. */
function challengeProblems(value: string | undefined, reason: J | undefined): string[] {
  if (value === undefined) return [bad(HTP.challenge, "401 carries WWW-Authenticate")]
  const m = /^\s*bearer\b\s*(.*)$/is.exec(value)
  if (!m) return []
  const params = m[1].trim()
  if (params === "") return [bad(HTP.challengeBare, `the Bearer challenge ${JSON.stringify(value)} is bare: it carries at least a realm (RFC 6750 3, ATIP-0017 2.2)`)]
  const hasError = /(^|[\s,])error\s*=/i.test(params)
  if (reason === "MISSING" && hasError) return [bad(HTP.challengeError, `the challenge ${JSON.stringify(value)} carries an error attribute although the request presented no credential (RFC 6750 3.1, ATIP-0017 2.2)`)]
  if ((reason === "INVALID" || reason === "EXPIRED" || reason === "REPLAYED") && !/(^|[\s,])error\s*=\s*"invalid_token"/i.test(params)) return [bad(HTP.challengeError, `the challenge ${JSON.stringify(value)} for an invalid, expired or replayed credential carries error="invalid_token" (RFC 6750 3.1, ATIP-0017 2.2)`)]
  return []
}

/** Two requests are the same; the members inside a CLI `--input=<json>` word carry no meaning, so that word is compared as parsed JSON. */
function sameRequest(a: J, b: J): boolean {
  if (Array.isArray(a) && Array.isArray(b) && a.every(isStr) && b.every(isStr)) {
    const word = (w: string) => {
      if (!w.startsWith("--input=")) return w
      try {
        return canonical(JSON.parse(w.slice(8)))
      } catch {
        return w
      }
    }
    return a.length === b.length && a.every((w, i) => word(w as string) === word(b[i] as string))
  }
  return same(a, b)
}
/** An RFC 9651 Structured Field String. */
const sfString = (s: string): string => `"${s.replaceAll("\\", "\\\\").replaceAll('"', '\\"')}"`
/** T9 (ATIP-0037 4): the request a step renders to. */
function renderHttp(cat: Catalog, base: string, step: JO): JO {
  const op = cat.ops.get(String(step.operation)) as JO
  const args = isObject(step.arguments) ? step.arguments : {}
  const params: string[] = []
  for (const name of CONTROL_ORDER) {
    if (!Object.hasOwn(args, name)) continue
    const v = args[name]
    params.push(`${name}=${Array.isArray(v) ? v.map((x) => encodeURIComponent(String(x))).join(",") : encodeURIComponent(String(v))}`)
  }
  const skip = [...CONTROL_ORDER, "idempotencyKey", "parent", ...(isItemOperation(cat, op) ? ["id"] : [])]
  const body = Object.fromEntries(Object.entries(args).filter(([k]) => !skip.includes(k)))
  const verb = splitId(String(op.operation)).verb
  const method = op.effect === "read" ? (Object.keys(body).length ? "QUERY" : "GET") : verb === "update" ? "PATCH" : verb === "delete" ? "DELETE" : "POST"
  const out: JO = { method, path: `${renderPath(cat, base, op, args)}${params.length ? `?${params.join("&")}` : ""}` }
  if (typeof args.idempotencyKey === "string") out.idempotencyKey = sfString(args.idempotencyKey)
  if (method !== "GET" && method !== "DELETE") out.body = body
  return out
}
function renderRequest(file: ExchangeFile, step: JO, base: string, cat: Catalog): J[] {
  if (file.binding === "cli") return step.operation === undefined ? [[]] : renderCliForms(cat, step)
  if (file.binding === "http") return [renderHttp(cat, base, step)]
  return [{ name: cat.ops.get(String(step.operation))?.effect ?? "", arguments: { operation: step.operation, arguments: step.arguments ?? {} } }]
}
function requestOf(file: ExchangeFile, ex: Exchange): J {
  const r = ex.request
  if (file.binding === "cli") return r.argv as J
  if (file.binding === "http") {
    const headers = isObject(r.headers) ? r.headers : {}
    const out: JO = { method: r.method as J, path: r.path as J }
    const key = Object.entries(headers).find(([k]) => k.toLowerCase() === "idempotency-key")
    if (key) out.idempotencyKey = key[1]
    if (r.method !== "GET" && r.method !== "DELETE") out.body = (r.body ?? {}) as J
    return out
  }
  const p = isObject(r.params) ? r.params : {}
  const a = isObject(p.arguments) ? p.arguments : {}
  return { name: p.name as J, arguments: { operation: a.operation as J, arguments: (a.arguments ?? {}) as J } }
}

/** The envelope of a scenario of core/ equals the one the exchange records, on every binding. */
function scenarioProblems(file: ExchangeFile, ex: Exchange, ref: Reference, where: string): string[] {
  const stream = ref.streams.get(ex.scenario as string)
  const single = ref.envelopes.get(ex.scenario as string)
  if (!stream && !single) return [bad(EXC.scenarioUnknown, `${where}: scenario ${String(ex.scenario)} is no document of core/`)]
  const r = ex.response
  const differs = (what: string) => [bad(EXC.scenario, `${where}: ${what}`)]
  if (file.binding === "cli") {
    const lines = asList(r.stdout as J)
    if (stream) return same(lines, stream) ? [] : differs(`stdout differs from core/${String(ex.scenario)}.ndjson`)
    return same(lines, [single as J]) ? [] : differs(`the envelope differs from core/${String(ex.scenario)}.json`)
  }
  if (file.binding === "http") {
    if (stream) {
      const events = sseEvents(String(r.body)).map((e) => (e.data ? (JSON.parse(e.data) as J) : null))
      return same(events, stream) ? [] : differs(`the SSE events differ from core/${String(ex.scenario)}.ndjson`)
    }
    return same(recordedEnvelope(file, ex), single) ? [] : differs(`the envelope differs from core/${String(ex.scenario)}.json`)
  }
  if (stream) {
    const events = stream.filter((l) => l.type === "event").map((l) => JSON.stringify(l.data))
    const messages = (ex.notifications ?? []).map((nt) => {
      const message = isObject(nt.params) ? nt.params.message : undefined
      try {
        return JSON.stringify(JSON.parse(String(message)))
      } catch {
        return message
      }
    })
    if (messages.length && !same(messages, events)) return differs(`the progress messages are not the events of core/${String(ex.scenario)}.ndjson`)
    return same(recordedEnvelope(file, ex), prop(stream.at(-1), "result")) ? [] : differs(`the result differs from the end line of core/${String(ex.scenario)}.ndjson`)
  }
  if (isObject(r.result) && r.result.resultType === "task") return []
  if (isObject(r.result) && ex.request.method === "tasks/get") return []
  return same(recordedEnvelope(file, ex), single) ? [] : differs(`the envelope differs from core/${String(ex.scenario)}.json`)
}

/** The `schema` operation answers the catalog's own documents (ATIP-0022), in the binding's projection. Arguments that break the `schema` operation's own input rules are refused as input before any lookup (ATIP-0024 1.1). */
function schemaAnswerProblems(cat: Catalog, env: JO, args: JO): string[] {
  const schemaOp = cat.ops.get("schema")
  const broken = schemaOp !== undefined && inputProblems(cat, schemaOp, args).length > 0
  const expected = expectedSchemaData(cat, args)
  const meta = env.meta as JO
  if (env.ok === true) {
    if (broken) return [bad(HTP.schemaBroken, `the schema operation answers although ${JSON.stringify(args)} breaks its input rules`)]
    if (!expected.data) return [bad(HTP.schemaUnknown, `the schema operation answers although ${JSON.stringify(args)} names nothing`)]
    const out: string[] = []
    // a tree that may leave entries out may also be whole (ATIP-0022 3.1)
    const whole = expected.data.kind === "tree" && same(env.data, cat.tree)
    if (!whole && !same(env.data, expected.data)) out.push(bad(HTP.schemaAnswer, "the schema answer differs from the catalog's document"))
    if (meta.operation !== "schema" || meta.schemaVersion !== meta.contractVersion) out.push(bad(HTP.schemaMeta, "a schema answer has meta.operation schema and its contract minor as meta.schemaVersion"))
    return out
  }
  const code = prop(env.error, "code")
  if (broken) {
    const declared = asList(schemaOp?.constraints).some((c) => isObject(c) && c.code === code)
    return code === "INPUT_INVALID" || declared ? [] : [bad(HTP.schemaRefusal, `the schema operation refuses input that breaks its rules with ${String(code)}, expected INPUT_INVALID`)]
  }
  if (expected.code !== code) return [bad(HTP.schemaRefusal, `the schema operation refuses with ${String(code)}, expected ${String(expected.code)}`)]
  const e = env.error as JO
  if (expected.field !== undefined && e.field !== expected.field) return [bad(HTP.schemaRefusal, `the schema refusal names field ${JSON.stringify(e.field)}, expected ${expected.field}`)]
  const bare = e.expected !== undefined && args.warning !== undefined && cat.warnings.length === 0
  return bare ? [bad(HTP.schemaWarnings, "an unknown warning on an empty warning registry carries no expected (ATIP-0022 1.4)")] : []
}

const CLI = {
  argv: rule("cli.request-words"),
  json: rule("cli.no-json-flag"),
  exit: rule("cli.exit-status"),
  stdout: rule("cli.stdout"),
  stdoutCount: rule("cli.stdout-document-count"),
  streamOutput: rule("cli.stream-success-as-one-envelope"),
  malformedArgv: rule("cli.malformed-argv"),
}
/** A recorded answer to a malformed argv is the refusal of its case, or of a finer input code the tool registers in its place (ATIP-0002 4.2), whose reason is not judged. */
function malformedProblems(malformed: Malformed, env: JO): string[] {
  const error = env.ok === false ? errorOf(env) : undefined
  const code = String(error?.code)
  const exact = code === "INPUT_INVALID" && error?.reason === malformed.reason && error.field === malformed.field
  const finer = !CORE_CODES[code] && ["INVALID", "REQUIRED"].includes(String(conditionOf(code)))
  if (exact || finer) return []
  const answer = error ? `${code}, reason ${String(error.reason)}, field ${JSON.stringify(error.field)}` : "no refusal"
  return [bad(CLI.malformedArgv, `${malformed.why}: the argv is refused with INPUT_INVALID, reason ${malformed.reason}, field ${JSON.stringify(malformed.field)} (ATIP-0033 2.4, 2.5); the answer is ${answer}`)]
}
function cliExchange(ex: Exchange, cat: Catalog): string[] {
  const out: string[] = []
  const argv = ex.request.argv
  if (!Array.isArray(argv) || !argv.every(isStr)) return [bad(CLI.argv, "request.argv is a list of words without the tool name")]
  const parsed = parseArgv(cat, argv)
  if (!argv.includes("--json")) out.push(bad(CLI.json, "the request has no --json"))
  const r = ex.response
  const stdout = asList(r.stdout as J)
  if (typeof r.exit !== "number") return [...out, bad(CLI.exit, "the response has an exit status")]
  if (stdout.length === 0) return [...out, bad(CLI.stdout, "stdout holds at least one document")]
  const ctx: Ctx = { cat, request: { operation: parsed.operation, attempted: parsed.attempted, arguments: parsed.arguments, batch: parsed.batch } }
  const op = parsed.operation ? cat.ops.get(parsed.operation) : undefined
  let env: JO
  const streams = !!op && asList(op.outputs).some((o) => isObject(o) && o.kind === "stream")
  if (stdout.length > 1 && !streams) return [...out, bad(CLI.stdoutCount, "stdout holds exactly one document unless the operation streams")]
  if (stdout.length > 1 || (isObject(stdout[0]) && stdout[0].type === "start")) {
    out.push(...streamProblems(stdout, ctx))
    const end = prop(stdout.at(-1), "result")
    if (!isObject(end)) return out
    env = end
  } else {
    env = stdout[0] as JO
    if (!isObject(env) || typeof env.ok !== "boolean") return [...out, bad(CLI.stdout, "stdout is one envelope")]
    if (streams && env.ok === true) out.push(bad(CLI.streamOutput, "a stream operation's success is a stream"))
    if (op && opIsSchema(op)) {
      const shapeP = contractProblem("catalog", env)
      if (env.ok === true && shapeP) out.push(shapeP)
      else if (env.ok === false) out.push(...envelopeProblems(env, ctx))
      if (!parsed.opaque) out.push(...schemaAnswerProblems(cat, env, parsed.arguments))
    } else {
      out.push(...envelopeProblems(env, ctx))
      if (op && parsed.batch === undefined && !parsed.opaque) out.push(...requestAnswerProblems(cat, op, parsed.arguments, env))
    }
  }
  if (parsed.malformed) out.push(...malformedProblems(parsed.malformed, env))
  if (parsed.notJson !== undefined && env.ok === true) out.push(bad(REQ.accepted, `${parsed.notJson}, but the request is answered ok`))
  const exit = env.ok === true ? 0 : prop(env.error, "refused") === true ? 2 : 1
  if (r.exit !== exit) out.push(bad(CLI.exit, `exit ${String(r.exit)}, but the outcome is ${exit} (T3)`))
  return out
}

const REQ = {
  refusal: rule("input.refusal-reason-differs"),
  tooComplex: rule("query.limit-answered-invalid"),
  accepted: rule("input.accepted-though-invalid"),
  field: rule("input.refusal-field-differs"),
}
/** The refusal a problem of `inputProblems` calls for, when its class is fixed by the spec (query and identifier rules). */
function refusalOf(problem: string): { code: string; reason: string } | undefined {
  const id = ruleOf(problem)
  if ([QRY.conditions, QRY.depth, QRY.listItems].includes(id)) return { code: "INPUT_TOO_LARGE", reason: "TOO_COMPLEX" }
  const reasons: Record<string, string> = {
    [QRY.unknownField]: "UNKNOWN_FIELD",
    [QRY.operator]: "OPERATOR_NOT_ALLOWED",
    [QRY.sort]: "SORT_NOT_ALLOWED",
    [QRY.relation]: "RELATION_NOT_ALLOWED",
    [QRY.maxLimit]: "INVALID_VALUE",
    [QRY.operand]: "INVALID_VALUE",
    [QRY.nullValue]: "INVALID_VALUE",
    [QRY.empty]: "INVALID_VALUE",
    [QRY.bareArray]: "INVALID_VALUE",
    [QRY.sortTwice]: "INVALID_VALUE",
    [QRY.option]: "INVALID_VALUE",
    [QRY.includeFields]: "INVALID_VALUE",
    [IDR.idPattern]: "INVALID_VALUE",
    [IDR.idDot]: "INVALID_VALUE",
    [IDR.idVerb]: "INVALID_VALUE",
    [IDR.parentPattern]: "INVALID_VALUE",
    [IDR.parentDot]: "INVALID_VALUE",
    [IDR.parentVerb]: "INVALID_VALUE",
  }
  return reasons[id] === undefined ? undefined : { code: "INPUT_INVALID", reason: reasons[id] }
}
/** The recorded answer to a request agrees with the input rules: a request they refuse is not answered, and is refused as they say. */
function requestAnswerProblems(cat: Catalog, op: JO, args: JO, env: JO): string[] {
  const why = inputProblems(cat, op, args)
  if (env.ok === true) {
    if (!why.length) return []
    const id = ruleOf(why[0])
    return [bad([IDR.idVerb, IDR.parentVerb].includes(id) ? id : REQ.accepted, `the request breaks the input rules but is answered ok: ${why[0]}`)]
  }
  const refusal = why.length ? refusalOf(why[0]) : undefined
  const error = errorOf(env)
  // An answer that lists several errors in `details` is held to the same rule: its own code, reason and field are those of the first class that fails (ATIP-0024 1.1 step 2).
  if (!refusal || !error || isObject(error) === false) return []
  if (error.code === refusal.code && error.reason === refusal.reason) {
    const at = why[0].slice(why[0].indexOf(": ") + 2).split(" ")[0].replace(/:$/, "")
    return at.startsWith("/") && error.field !== at ? [bad(REQ.field, `the request is refused at ${at}, the first check that fails; the answer names ${JSON.stringify(error.field)} (ATIP-0024 1.1 step 2)`)] : []
  }
  if (!["INPUT_INVALID", "INPUT_TOO_LARGE"].includes(String(error.code))) return []
  return [bad(refusal.code === "INPUT_TOO_LARGE" ? REQ.tooComplex : REQ.refusal, `the request is refused with ${refusal.code}, reason ${refusal.reason}; the answer says ${String(error.code)}, reason ${String(error.reason)}`)]
}

const HEADER = (h: J | undefined): Record<string, string> => Object.fromEntries(Object.entries(isObject(h) ? h : {}).map(([k, v]) => [k.toLowerCase(), String(v)]))
const bodyBytes = (v: J | undefined): number => (typeof v === "string" ? new TextEncoder().encode(v).length : v === undefined ? 0 : new TextEncoder().encode(JSON.stringify(v)).length)
const SF_STRING = /^"(?:[ !#-\[\]-~]|\\["\\])*"$/
const parseSfString = (s: string): string => s.slice(1, -1).replace(/\\(["\\])/g, "$1")
const CACHE_PUBLIC = /^(public|private), max-age=[0-9]+$/

/** One request and response of the HTTP binding: authentication and the routes (T10 steps 1 to 5), framing (steps 6 to 11), then the outcome of ATIP-0014 Table T3 and its headers. */
function httpExchange(ex: Exchange, cat: Catalog, base: string, auth: Authentication | undefined): string[] {
  const out: string[] = []
  const req = ex.request
  const res = ex.response
  const rh = HEADER(req.headers as J)
  const sh = HEADER(res.headers as J)
  const method = String(req.method)
  const path = String(req.path)
  const queryString = path.includes("?") ? path.slice(path.indexOf("?") + 1) : undefined
  const surface = String(cat.tree.surface)
  const resolved = resolveRoute(cat, base, path)
  const credential = rh.authorization
  const caller = credential !== undefined && (auth?.credentials ?? []).includes(credential)
  const invalidCredential = auth !== undefined && credential !== undefined && !caller
  const open = (id: string) => (auth?.open ?? []).includes(id)
  const requiresCaller = auth !== undefined && [...cat.ops.keys()].some((id) => !open(id))
  const body = res.body
  const isSse = typeof body === "string" && sh["content-type"]?.startsWith("text/event-stream")
  const bytes = bodyBytes(req.body as J | undefined)
  const hasBody = bytes > 0 || rh["transfer-encoding"] !== undefined
  const media = rh["content-type"]?.split(";")[0]?.trim().toLowerCase()
  const routes = resolved.kind === "operation" ? resolved.routes : []
  const routeMethods = [...new Set([...routes.flatMap((r) => r.methods), "OPTIONS"])].toSorted((a, b) => METHOD_ORDER.indexOf(a) - METHOD_ORDER.indexOf(b))
  const discovery = ["openapi", "api-catalog", "error-entry"].includes(resolved.kind)
  const allowed = discovery ? ["GET", "HEAD", "OPTIONS"] : routeMethods
  const selected = routes.find((r) => r.methods.includes(method) || (method === "HEAD" && r.methods.includes("GET")))
  const op = selected?.op
  const acceptsQuery = routes.some((r) => r.methods.includes("QUERY"))
  type Expect = { status: number; code: string; reasons: string[]; field?: string; step: number; headers?: Record<string, string> }
  let expect: Expect | undefined
  const fail = (e: Expect) => (expect ??= e)
  if (invalidCredential) fail({ status: 401, code: "AUTHENTICATION_REQUIRED", reasons: ["INVALID", "EXPIRED", "REPLAYED"], step: 1 })
  else if (resolved.kind === "required" || resolved.kind === "not-found") {
    if (!caller && requiresCaller) fail({ status: 401, code: "AUTHENTICATION_REQUIRED", reasons: ["MISSING"], step: 2 })
    else fail(resolved.kind === "required" ? { status: 400, code: "OPERATION_REQUIRED", reasons: [], step: 2 } : { status: 404, code: "OPERATION_NOT_FOUND", reasons: [], step: 2 })
  } else if (discovery) {
    if (!caller && auth !== undefined && !open("schema")) fail({ status: 401, code: "AUTHENTICATION_REQUIRED", reasons: ["MISSING"], step: 3 })
    else if (!allowed.includes(method)) fail({ status: 405, code: "INPUT_INVALID", reasons: ["SYNTAX"], field: "", step: 4, headers: { allow: allowed.join(", ") } })
  } else {
    if (auth !== undefined && !caller && routes.every((r) => !open(String(r.op.operation)))) fail({ status: 401, code: "AUTHENTICATION_REQUIRED", reasons: ["MISSING"], step: 3 })
    else if (method !== "OPTIONS" && !(routeMethods.includes(method) || (method === "HEAD" && routeMethods.includes("GET")))) fail({ status: 405, code: "INPUT_INVALID", reasons: ["SYNTAX"], field: "", step: 4, headers: { allow: routeMethods.join(", ") } })
    else if (method !== "OPTIONS" && op && auth !== undefined && !caller && !open(String(op.operation))) fail({ status: 401, code: "AUTHENTICATION_REQUIRED", reasons: ["MISSING"], step: 5 })
  }
  // OPTIONS: 204 with the methods of the route (ATIP-0037 2.3)
  if (!expect && method === "OPTIONS") {
    if (res.status !== 204) out.push(bad(HTP.options, `OPTIONS answers 204, not ${String(res.status)}`))
    if (sh.allow !== allowed.join(", ")) out.push(bad(HTP.allow, `OPTIONS carries Allow: ${allowed.join(", ")}`))
    if (allowed.includes("QUERY") && sh["accept-query"] !== "application/json") out.push(bad(HTP.acceptQuery, "OPTIONS on a route that accepts QUERY carries Accept-Query: application/json"))
    if (sh.link !== `<${base}/${surface}/openapi.json>; rel="service-desc"`) out.push(bad(HTP.options, 'OPTIONS carries Link: <…/openapi.json>; rel="service-desc"'))
    if (res.body !== undefined) out.push(bad(HTP.options, "OPTIONS answers no body"))
    return out
  }
  // framing: steps 6 to 11
  let args: JO = {}
  const paramsFound: JO = resolved.kind === "operation" ? resolved.params : {}
  if (!expect && op) {
    const opId = String(op.operation)
    const names = fullArguments(op, cat).map((a) => String(a.name))
    const parsedQuery: JO = {}
    let queryProblem: string | undefined
    for (const piece of queryString === undefined || queryString === "" ? [] : queryString.split("&")) {
      const eq = piece.indexOf("=")
      const key = eq < 0 ? piece : piece.slice(0, eq)
      const raw = eq < 0 ? undefined : piece.slice(eq + 1)
      if (!CONTROL_ORDER.includes(key) || !names.includes(key) || Object.hasOwn(parsedQuery, key)) {
        queryProblem ??= CONTROL_ORDER.includes(key) ? `/${key}` : ""
        continue
      }
      let value: J | undefined
      try {
        const text = raw === undefined ? undefined : key === "fields" ? raw : decodeURIComponent(raw)
        if (text === undefined || text === "") throw new Error("empty")
        if (key === "limit") {
          if (!/^(0|[1-9][0-9]*)$/.test(text)) throw new Error("limit")
          value = Number(text)
        } else if (key === "all" || key === "commit") {
          if (text !== "true" && text !== "false") throw new Error("bool")
          value = text === "true"
        } else if (key === "fields") {
          const pieces = text.split(",").map((s) => decodeURIComponent(s))
          if (pieces.some((s) => s === "")) throw new Error("fields")
          value = pieces
        } else value = text
      } catch {
        queryProblem ??= `/${key}`
        continue
      }
      parsedQuery[key] = value as J
    }
    const bodyOk = method === "QUERY" ? media === "application/json" || (!hasBody && false) : true
    if (["GET", "HEAD", "DELETE"].includes(method) && hasBody) fail({ status: 400, code: "INPUT_INVALID", reasons: ["SYNTAX"], field: "", step: 6 })
    else if (method === "QUERY" && media === undefined) fail({ status: 400, code: "INPUT_INVALID", reasons: ["SYNTAX"], field: "", step: 6 })
    else if (method === "QUERY" && media !== "application/json") fail({ status: 415, code: "INPUT_INVALID", reasons: ["SYNTAX"], field: "", step: 6, headers: { "accept-query": "application/json" } })
    else if ((method === "POST" || method === "PATCH") && hasBody && media === undefined) fail({ status: 400, code: "INPUT_INVALID", reasons: ["SYNTAX"], field: "", step: 6 })
    else if ((method === "POST" || method === "PATCH") && hasBody && media !== "application/json") fail({ status: 415, code: "INPUT_INVALID", reasons: ["SYNTAX"], field: "", step: 6, headers: { [acceptsQuery ? "accept-query" : "accept"]: "application/json" } })
    else if (queryProblem !== undefined) fail({ status: 400, code: "INPUT_INVALID", reasons: ["SYNTAX"], field: queryProblem, step: 7 })
    else if (rh["idempotency-key"] !== undefined && !SF_STRING.test(rh["idempotency-key"])) fail({ status: 400, code: "INPUT_INVALID", reasons: ["SYNTAX"], field: "/idempotencyKey", step: 8 })
    else if (["QUERY", "POST", "PATCH"].includes(method) && bytes > (isObject(op.input) && typeof op.input.maxBytes === "number" ? op.input.maxBytes : Infinity)) fail({ status: 413, code: "INPUT_TOO_LARGE", reasons: ["TOO_MANY_BYTES"], field: "", step: 9 })
    else if (["QUERY", "POST", "PATCH"].includes(method) && typeof req.body === "string" && req.body.length > 0) fail({ status: 400, code: "INPUT_INVALID", reasons: ["NOT_JSON"], field: "", step: 10 })
    else if (["QUERY", "POST", "PATCH"].includes(method) && Object.hasOwn(req, "body") && typeof req.body !== "string" && !isObject(req.body)) fail({ status: 400, code: "INPUT_INVALID", reasons: ["NOT_OBJECT"], field: "", step: 10 })
    void bodyOk
    if (!expect) {
      const rawBody: JO = isObject(req.body) ? req.body : {}
      const own = bodyArguments(cat, op).map((a) => String(a.name))
      const misplaced = Object.keys(rawBody).filter((k) => bodyless(cat, op).includes(k))
      args = { ...paramsFound, ...parsedQuery, ...rawBody }
      if (rh["idempotency-key"] !== undefined) args.idempotencyKey = parseSfString(rh["idempotency-key"])
      if (misplaced.length) fail({ status: 422, code: "INPUT_INVALID", reasons: ["UNKNOWN_ARGUMENT"], field: `/${misplaced[0]}`, step: 11 })
    }
  }
  const request: Request | undefined = op ? { operation: String(op.operation), attempted: String(op.operation), arguments: args } : undefined

  // the response
  if (isSse) {
    const events = sseEvents(String(body))
    for (const e of events) {
      if (e.other.length) out.push(bad(HTP.sseFields, `an SSE event has fields other than id, event and data: ${e.other.join(" | ")}`))
      if (e.data === undefined || e.event === undefined) {
        out.push(bad(HTP.sseFields, "every SSE event has event: and data:"))
        continue
      }
      if (!isCompact(e.data)) out.push(bad(HTP.sseData, "an SSE event's data is compact JSON"))
      const line = JSON.parse(e.data) as JO
      if (line.type !== e.event) out.push(bad(HTP.sseEvent, `event: ${e.event} is not the line's type ${String(line.type)}`))
      if (e.ids.length > 1) {
        out.push(bad(HTP.sseFields, `an SSE event has ${String(e.ids.length)} id: lines, at most one is allowed`))
        continue
      }
      const expectedId = line.type === "event" && typeof line.id === "string" ? line.id : undefined
      const actualId = e.ids[0]
      if (expectedId !== undefined) {
        if (actualId === undefined) out.push(bad(HTP.sseFields, `an event with id ${JSON.stringify(expectedId)} carries an SSE id: line`))
        else if (expectedId.length === 0 || /[\r\n\0]/.test(expectedId)) out.push(bad(HTP.sseFields, `event id ${JSON.stringify(expectedId)} is not a valid single-line stream event id`))
        else if (actualId !== expectedId) out.push(bad(HTP.sseFields, `SSE id: ${JSON.stringify(actualId)} is not the line's id ${JSON.stringify(expectedId)}`))
      } else if (actualId !== undefined) {
        out.push(bad(HTP.sseFields, "only an event item with id carries an SSE id: line"))
      }
    }
    out.push(...streamProblems(events.filter((e) => e.data !== undefined).map((e) => JSON.parse(e.data as string) as J), { cat, request }))
    if (res.status !== 200) out.push(bad(HTP.sseStatus, "a stream answers 200; the end event decides the outcome"))
    if (sh["cache-control"] !== "no-store") out.push(bad(HTP.cache, "a stream answers Cache-Control: no-store"))
    return out
  }
  if (res.status === 204 || res.status === 304) return out
  const discoveryKind = resolved.kind
  const recorded = res.body
  if (discoveryKind === "openapi" || discoveryKind === "api-catalog") {
    if (expect) {
      out.push(...expectProblems(expect, res, sh, recorded, cat, undefined))
      return out
    }
    if (res.status !== 200) out.push(bad(HTP.discoveryStatus, "discovery answers 200"))
    if (method === "HEAD") {
      if (recorded !== undefined) out.push(bad(HTP.discoveryHead, "HEAD answers the headers of GET and no body (RFC 9110 9.3.2)"))
    } else if (discoveryKind === "openapi") {
      // a tool may declare 2.0 where nothing it shows needs 2.1: a TIMEOUT is then `504`
      const declared = prop(prop(prop(recorded, "info"), "x-atip"), "contractVersion")
      const diff = openApiDifference(recorded as J, deriveOpenApi(cat, declared === "2.0" && !declares21(cat) ? "2.0" : minorOf(cat)))
      if (diff) out.push(bad(ruleOf(diff), `openapi.json differs from the document derived from the catalog: ${diff.slice(diff.indexOf(": ") + 2)}`))
    } else {
      const link = isObject(recorded) && Array.isArray(recorded.linkset) ? (recorded.linkset[0] as JO) : undefined
      const sd = link && Array.isArray(link["service-desc"]) ? (link["service-desc"][0] as JO) : undefined
      if (!sd || !String(sd.href).endsWith(`${base}/${surface}/openapi.json`)) out.push(bad(HTP.apiCatalog, "the api-catalog links the service-desc openapi.json (RFC 9727)"))
    }
    if (!sh["content-type"]?.startsWith("application/")) out.push(bad(HTP.discoveryType, "a discovery route has an application/ content type"))
    if (!CACHE_PUBLIC.test(sh["cache-control"] ?? "")) out.push(bad(HTP.cache, "a discovery answer carries Cache-Control: public or private, max-age=<n>"))
    if (sh.etag === undefined) out.push(bad(HTP.etag, "a discovery answer carries an ETag"))
    return out
  }
  if (!isObject(recorded) || (typeof recorded.ok !== "boolean" && !(typeof recorded.type === "string" && isObject(recorded.error)))) return [...out, bad(HTP.body, "the response body is one envelope")]
  const env = recordedEnvelope({ binding: "http" }, ex) as JO
  const failure = typeof res.status === "number" && res.status >= 400
  if (env.ok === true === failure) out.push(bad(HTP.status, `status ${String(res.status)} does not fit ok ${String(env.ok)} (T3)`))
  if (failure) {
    const code = String(prop(env.error, "code"))
    // the problem details members (ATIP-0015 1.1)
    for (const k of ["type", "title", "status", "detail"]) if (!Object.hasOwn(recorded, k)) out.push(bad(HTP.problemMembers, `a failure body carries ${k} (RFC 9457)`))
    if (Object.hasOwn(recorded, "type") && recorded.type !== `${base}/${surface}/schema/errors/${code}`) out.push(bad(HTP.problemType, `type is ${base}/${surface}/schema/errors/${code}`))
    const entry = codeEntry(cat, code)
    if (entry && Object.hasOwn(recorded, "title") && recorded.title !== entry.meaning) out.push(bad(HTP.problemTitle, "title is the code's registered meaning"))
    if (Object.hasOwn(recorded, "status") && recorded.status !== res.status) out.push(bad(HTP.problemStatus, `status ${String(recorded.status)} in the body is not the response status ${String(res.status)}`))
    if (Object.hasOwn(recorded, "detail") && recorded.detail !== prop(env.error, "message")) out.push(bad(HTP.problemDetail, "detail is error.message"))
    if (sh["content-type"] !== "application/problem+json") out.push(bad(HTP.contentType, "a failure has Content-Type application/problem+json"))
  } else if (sh["content-type"] !== "application/json") out.push(bad(HTP.contentType, "a success has Content-Type application/json"))
  if (isObject(env.error) && !failure) out.push(bad(HTP.status, "a failure envelope is answered with a 4xx or 5xx status"))
  const err = errorOf(env)
  if (expect) {
    out.push(...expectProblems(expect, res, sh, recorded, cat, op))
    out.push(...envelopeProblems(env, { cat, request: expect.step >= 6 && op ? { operation: String(op.operation), attempted: String(op.operation), arguments: expect.step === 11 && isObject(req.body) ? req.body : {} } : { attempted: resolved.kind === "operation" ? "" : resolved.kind === "not-found" ? unresolvedPrefix(cat, base, String(req.path)) : "~", arguments: {} } }))
    if (expect.step <= 5 && prop(env.meta, "operation") !== undefined && !["OPERATION_REQUIRED", "OPERATION_NOT_FOUND", "AUTHENTICATION_REQUIRED"].includes(expect.code)) out.push(bad(HTP.t10, `meta.operation is omitted before the route resolves (T10 steps 1 to 5, ATIP-0038 1)`))
    if (expect.step >= 6 && op) {
      const meta = env.meta as JO
      // a `schema` answer follows its contract minor
      const version = opIsSchema(op) ? String(meta.contractVersion) : String(objects(op.outputs).find((o) => o.batch !== true)?.schemaVersion ?? "1.0")
      if (meta.schemaVersion !== version) out.push(bad(HTP.t10, `meta.schemaVersion is ${String(meta.schemaVersion)}, the version of the output the request would have produced is ${version} (ATIP-0001 1.7)`))
    }
    return out
  }
  if (err?.code === "AUTHENTICATION_REQUIRED" && auth !== undefined && (caller || (credential === undefined && op !== undefined && open(String(op.operation))))) out.push(bad(HTP.t10, "AUTHENTICATION_REQUIRED is not the answer to a request with a caller or to an open operation (T10 steps 3 and 5)"))
  if (discoveryKind === "error-entry") {
    const code = resolved.kind === "error-entry" ? (resolved.code ?? "") : ""
    const wanted = expectedSchemaData(cat, { error: code })
    if (!same(env.data, wanted.data) && env.ok === true) out.push(bad(HTP.schemaAnswer, "GET /schema/errors/{CODE} answers the entry of the error registry"))
    if (env.ok === false && wanted.code !== prop(env.error, "code")) out.push(bad(HTP.schemaRefusal, "an unknown code is INPUT_INVALID, field /error"))
    if (res.status !== (env.ok === true ? 200 : 422)) out.push(bad(HTP.status, `status ${String(res.status)}, expected ${env.ok === true ? 200 : 422}`))
    if (env.ok === true && !CACHE_PUBLIC.test(sh["cache-control"] ?? "")) out.push(bad(HTP.cache, "an error entry answer carries Cache-Control: public or private, max-age=<n>"))
    return out
  }
  if (!op) return out
  if (opIsSchema(op)) {
    if (env.ok === true) {
      const shapeP = contractProblem("catalog", env)
      if (shapeP) out.push(shapeP)
    } else out.push(...envelopeProblems(env, { cat, request }))
    out.push(...schemaAnswerProblems(cat, env, args))
  } else {
    out.push(...envelopeProblems(env, { cat, request }))
    out.push(...requestAnswerProblems(cat, op, args, env))
  }
  if (env.ok === true !== failure) out.push(...statusProblems(cat, op, env, res, sh, recorded, request, method, path, base))
  return out
}
/** The failure a framing step expects, against the response. */
function expectProblems(e: { status: number; code: string; reasons: string[]; field?: string; step: number; headers?: Record<string, string> }, res: JO, sh: Record<string, string>, recorded: J | undefined, cat: Catalog, op: JO | undefined): string[] {
  const out: string[] = []
  const env = isObject(recorded) && isObject(recorded.error) ? (omit(recorded, ["type", "title", "status", "detail", "instance"]) as JO) : undefined
  if (!env || !isObject(env.error)) return [bad(HTP.t10, `a request that fails T10 step ${e.step} gets a failure envelope`)]
  const err = env.error
  if (err.code !== e.code) out.push(bad(HTP.t10, `the failure of T10 step ${e.step} is ${e.code}, not ${String(err.code)} (the first step that fails answers)`))
  const reasonOk = err.reason === undefined ? e.reasons.length === 0 : e.reasons.includes(String(err.reason))
  if (!reasonOk) out.push(bad(HTP.t10, `the failure of T10 step ${e.step} has reason ${e.reasons.length ? e.reasons.join(" or ") : "none"}, not ${String(err.reason)}`))
  if (e.field !== undefined && err.field !== e.field) out.push(bad(HTP.fieldFraming, `a framing failure names field ${JSON.stringify(e.field)} (T10), not ${JSON.stringify(err.field)}`))
  if (res.status !== e.status) out.push(bad(HTP.t10, `status ${String(res.status)}, expected ${e.status} (T1, T10)`))
  for (const [k, v] of Object.entries(e.headers ?? {})) if (sh[k] !== v) out.push(bad(k === "allow" ? HTP.allow : HTP.acceptQuery, `${e.status} carries ${k}: ${v}`))
  if (e.status === 401) {
    out.push(...challengeProblems(sh["www-authenticate"], err.reason))
    if (err.reason === "MISSING") for (const m of ["hint", "field", "expected"]) if (Object.hasOwn(err, m)) out.push(bad(HTP.enumeration, `a 401 MISSING tells a caller without a credential nothing: no error.${m} (ATIP-0017 2.1)`))
    if (sh["accept-query"] !== undefined) out.push(bad(HTP.enumeration, "an unauthenticated 401 carries no Accept-Query (ATIP-0017 2.1)"))
  }
  if (e.status === 413 && sh.connection !== "close") out.push(bad(HTP.t10, "a 413 carries Connection: close"))
  if (sh["cache-control"] !== "no-store") out.push(bad(HTP.cache, "a failure carries Cache-Control: no-store"))
  void cat
  void op
  return out
}
/** The status of an outcome and the headers it needs (ATIP-0014 Table T3, ATIP-0014 2, ATIP-0016 1, ATIP-0051 1.1). */
function statusProblems(cat: Catalog, op: JO, env: JO, res: JO, sh: Record<string, string>, recorded: J | undefined, request: Request | undefined, method: string, path: string, base: string): string[] {
  const out: string[] = []
  const surface = String(cat.tree.surface)
  const verb = splitId(String(op.operation)).verb
  const args = request?.arguments ?? {}
  const meta = env.meta as JO
  let want: number
  let id = HTP.status
  if (env.ok === true) {
    const data = isObject(env.data) ? env.data : {}
    if (op.async !== undefined && isObject(meta.work)) {
      want = 202
      id = HTP.status202
    } else if (op.effect === "destructive" && data.committed === false) {
      want = 200
      id = HTP.statusPreview
    } else if (verb === "create" && args.dryRun !== true && op.async === undefined) {
      want = 201
      id = HTP.status201
    } else want = 200
  } else {
    want = failureStatus(cat, env)
    const code = String(prop(env.error, "code"))
    const condition = conditionOf(code)
    id = condition === "LIMITED" ? HTP.status429 : condition === "UNAVAILABLE" ? HTP.status503 : condition === "EXPIRED" && prop(env.error, "field") === "/id" ? HTP.status410 : condition === "FAILED" && codeEntry(cat, code)?.verdict === true ? HTP.statusVerdict : code === "UNVERIFIABLE" ? HTP.statusVerdict : HTP.status
  }
  if (res.status !== want) out.push(bad(id, `status ${String(res.status)}, but the outcome is ${want} (T3)`))
  const err = errorOf(env)
  if (res.status === 401 && !sh["www-authenticate"]) out.push(bad(HTP.challenge, "401 carries WWW-Authenticate"))
  if (err && err.retryAfter !== undefined && sh["retry-after"] !== String(err.retryAfter)) out.push(bad(HTP.retryAfter, `Retry-After is error.retryAfter, ${String(err.retryAfter)}`))
  if (err && err.retryAfter === undefined && sh["retry-after"] !== undefined) out.push(bad(HTP.retryAfter, "Retry-After only with error.retryAfter"))
  const cacheable = env.ok === true && res.status === 200 && (opIsSchema(op) || String(op.operation).startsWith("skills."))
  if (cacheable) {
    if (!CACHE_PUBLIC.test(sh["cache-control"] ?? "")) out.push(bad(HTP.cache, "a discovery or guide answer carries Cache-Control: public or private, max-age=<n>"))
    if (sh.etag === undefined) out.push(bad(HTP.etag, "a discovery or guide answer carries an ETag"))
  } else if (sh["cache-control"] !== "no-store") out.push(bad(HTP.cache, "an operation response carries Cache-Control: no-store"))
  const routeMethods = routesOf(cat).find((r) => r.op === op)?.methods ?? []
  if (routeMethods.includes("QUERY") && sh["accept-query"] !== "application/json" && res.status !== 401) out.push(bad(HTP.acceptQuery, "every response from a route that accepts QUERY carries Accept-Query: application/json (ATIP-0037 2.2)"))
  if (res.status === 201) {
    const data = isObject(env.data) ? env.data : {}
    const segs = ["", surface]
    const c = collectionOf(cat, String(op.operation))
    if (c && typeof c.parent === "string") segs.push(c.parent, String(args.parent))
    segs.push(String(c?.collection), String(data.id))
    if (sh.location !== `${base}${segs.slice(0, 2).join("/")}${segs.slice(2).map((s) => `/${s}`).join("")}`) out.push(bad(HTP.location, `201 carries Location: ${base}/${segs.slice(1).join("/")}`))
  } else if (res.status === 202) {
    const step = objects(meta.next)[0]
    if (step) {
      const monitor = cat.ops.get(String(step.operation))
      const stripped = omit(isObject(step.arguments) ? step.arguments : {}, ["wait", "timeout"])
      const rendered = monitor ? renderHttp(cat, base, { operation: step.operation, arguments: stripped }) : undefined
      const wantLoc = rendered && rendered.method === "GET" ? String(rendered.path) : undefined
      if (sh.location !== wantLoc) out.push(bad(HTP.location, wantLoc ? `202 carries Location: ${wantLoc}` : "202 carries no Location when the monitor step renders to a QUERY"))
    }
  } else if (sh.location !== undefined) out.push(bad(HTP.location, "Location only on 201 and 202"))
  const page = isObject(meta.page) ? meta.page : undefined
  if (method === "GET" || method === "HEAD") {
    if (page && typeof page.nextCursor === "string") {
      const [pathOnly, query = ""] = path.split("?")
      const params = query.split("&").filter((p) => p !== "" && !p.startsWith("cursor="))
      const wantLink = `<${pathOnly}?${[...params, `cursor=${encodeURIComponent(page.nextCursor)}`].join("&")}>; rel="next"`
      if (sh.link !== wantLink) out.push(bad(HTP.link, `a GET list with nextCursor carries Link: ${wantLink}`))
    } else if (sh.link !== undefined) out.push(bad(HTP.link, "Link rel=next only with nextCursor"))
  } else if (sh.link !== undefined && /rel="next"/.test(sh.link)) out.push(bad(HTP.link, "a QUERY list answer carries no rel=next Link (ATIP-0014 2)"))
  void recorded
  return out
}

const MCP = {
  rpc: rule("mcp.jsonrpc-id"),
  protocol: rule("mcp.protocol-fields"),
  version: rule("mcp.other-revision"),
  resultType: rule("mcp.result-type"),
  discover: rule("mcp.discover"),
  instructions: rule("mcp.discover-instructions"),
  toolsList: rule("mcp.tools-list"),
  toolsListEnum: rule("mcp.tools-list-operation-enum"),
  toolsListNext: rule("mcp.tools-list-next-cursor"),
  toolsListCache: rule("mcp.tools-list-cache"),
  method: rule("mcp.method-not-found"),
  unknownTool: rule("mcp.unknown-tool-name"),
  unknownToolData: rule("mcp.unknown-tool-data"),
  callResult: rule("mcp.call-answers-a-result"),
  content: rule("mcp.content-block"),
  mirror: rule("mcp.text-mirrors-structured-content"),
  compact: rule("mcp.text-compact"),
  structured: rule("mcp.structured-content"),
  isError: rule("mcp.is-error"),
  operation: rule("mcp.operation-member"),
  wrongTool: rule("mcp.wrong-tool"),
  size: rule("mcp.arguments-too-large"),
  notObject: rule("mcp.arguments-not-object"),
  notObjectEcho: rule("mcp.not-object-echo"),
  hint: rule("mcp.wrong-tool-hint"),
  progress: rule("mcp.progress"),
  progressToken: rule("mcp.progress-without-token"),
  taskWithout: rule("mcp.task-without-extension"),
  taskExpected: rule("mcp.task-expected"),
  taskShape: rule("mcp.task-shape"),
  taskResultType: rule("mcp.task-result-type"),
  taskUnknown: rule("mcp.task-unknown-id"),
  taskLookup: rule("mcp.task-lookup-failed"),
  subscriptionAck: rule("mcp.subscription-acknowledged"),
  subscriptionResult: rule("mcp.subscription-result"),
  taskCapability: rule("mcp.task-method-without-extension"),
  taskStatus: rule("mcp.task-status"),
  skills: rule("mcp.skills-surface"),
}
const CLIENT_CAPS = "io.modelcontextprotocol/clientCapabilities"
const PROTOCOL_VERSION = "io.modelcontextprotocol/protocolVersion"
const SERVER_INFO = "io.modelcontextprotocol/serverInfo"
const SUBSCRIPTION_ID = "io.modelcontextprotocol/subscriptionId"
type McpState = { tasks: Set<string>; unlooked: Set<string> }
const sha256 = (text: string): string => `sha256:${createHash("sha256").update(text, "utf8").digest("hex")}`

/** The guides of the reference tool, from the `skills.list` and `skills.get` answers of core/: id, description, text. */
function guidesOf(ref: Reference): { id: string; description: string; text: string }[] {
  const out: { id: string; description: string; text: string }[] = []
  for (const env of ref.envelopes.values()) {
    const meta = env.meta as JO
    if (env.ok !== true || meta.operation !== "skills.get" || !isObject(env.data) || env.data.full === true) continue
    out.push({ id: String(env.data.id), description: String(env.data.description), text: String(env.data.text) })
  }
  return out.toSorted((a, b) => a.id.localeCompare(b.id))
}
const skillFile = (g: { id: string; description: string; text: string }) => `---\nname: ${g.id}\ndescription: ${g.description}\n---\n\n${g.text}`
/** The Skills extension's view of the guides (ATIP-0053 1). */
function skillEntries(ref: Reference): JO[] {
  return guidesOf(ref).map((g) => {
    const text = skillFile(g)
    return { uri: `skill://${g.id}`, frontmatter: { name: g.id, description: g.description }, resources: [{ uri: `skill://${g.id}/SKILL.md`, digest: sha256(text), size: new TextEncoder().encode(text).length }] }
  })
}

/** The answer to `subscriptions/listen` (ATIP-0055 2.4): the acknowledgement listing no task id, then the graceful closure. */
function subscriptionProblems(ex: Exchange, res: JO): string[] {
  const id = ex.request.id
  const notes = ex.notifications ?? []
  const out: string[] = []
  const ack = { jsonrpc: "2.0", method: "notifications/subscriptions/acknowledged", params: { _meta: { [SUBSCRIPTION_ID]: id }, notifications: { taskIds: [] } } }
  if (notes.length !== 1 || !same(notes[0], ack)) out.push(bad(MCP.subscriptionAck, `subscriptions/listen is acknowledged first by ${JSON.stringify(ack)}, and nothing else precedes the response (ATIP-0055 2.4)`))
  if (!same(res.result, { resultType: "complete", _meta: { [SUBSCRIPTION_ID]: id } })) out.push(bad(MCP.subscriptionResult, `the response to subscriptions/listen is the graceful closure {"resultType":"complete","_meta":{"${SUBSCRIPTION_ID}":${JSON.stringify(id)}}} (ATIP-0055 2.4)`))
  return out
}
function mcpExchange(ex: Exchange, cat: Catalog, ref: Reference, state: McpState): string[] {
  const out: string[] = []
  const req = ex.request
  const res = ex.response
  const notes = ex.notifications ?? []
  if (req.jsonrpc !== "2.0" || res.jsonrpc !== "2.0" || req.id !== res.id) out.push(bad(MCP.rpc, "a JSON-RPC request and its response share the id"))
  const params = isObject(req.params) ? req.params : {}
  const protocol = isObject(params._meta) ? params._meta : {}
  const version = protocol[PROTOCOL_VERSION]
  const rpcError = isObject(res.error) ? res.error : undefined
  if (typeof version !== "string" || !isObject(protocol[CLIENT_CAPS])) {
    if (rpcError?.code !== -32602 || res.result !== undefined) out.push(bad(MCP.protocol, "a request without the protocol fields of MCP 2026-07-28 in _meta (an initialize among them) is the JSON-RPC error -32602, never a result (ATIP-0012 2.1)"))
    return out
  }
  if (version !== MCP_REVISION) {
    if (rpcError?.code !== -32022 || res.result !== undefined) out.push(bad(MCP.version, `a request of revision ${version} is the JSON-RPC error -32022, never a result (ATIP-0012 2.2)`))
    else if (!isObject(rpcError.data) || !same(rpcError.data.supported, [MCP_REVISION]) || rpcError.data.requested !== version)
      out.push(bad(MCP.version, `the -32022 error carries data {supported: ["${MCP_REVISION}"], requested: "${version}"}`))
    return out
  }
  const caps = protocol[CLIENT_CAPS] as JO
  const tasksOn = isObject(caps.extensions) && isObject(caps.extensions[TASKS])
  const isTask = isObject(res.result) && res.result.resultType === "task"
  if (isObject(res.result) && res.result.resultType !== "complete" && !isTask && !["tasks/update", "tasks/cancel"].includes(String(req.method))) out.push(bad(MCP.resultType, 'every result has resultType "complete" (ATIP-0013 1, ATIP-0039 2.4)'))
  const method = String(req.method)
  if (method === "server/discover") {
    if (!isObject(res.result)) return [...out, bad(MCP.discover, "server/discover answers a result (ATIP-0012 3.1)")]
    const found = res.result
    if (!same(found.supportedVersions, [MCP_REVISION])) out.push(bad(MCP.discover, `server/discover names the one supported version ${MCP_REVISION}`))
    const capabilities = isObject(found.capabilities) ? found.capabilities : {}
    const hasAsync = [...cat.ops.values()].some((o) => isObject(o.async))
    const wanted: JO = { tools: {} }
    if (cat.level === "L2") {
      wanted.resources = {}
      wanted.extensions = { [SKILLS]: {}, ...(hasAsync ? { [TASKS]: {} } : {}) }
    }
    if (!same(capabilities, wanted)) out.push(bad(MCP.discover, `server/discover declares the capabilities ${JSON.stringify(wanted)} (ATIP-0012 3.1, ATIP-0053 2.1, ATIP-0055 3.1)`))
    if (!isCacheScope(found.cacheScope) || !Number.isInteger(found.ttlMs) || (found.ttlMs as number) < 0) out.push(bad(MCP.discover, "server/discover has cacheScope public or private and an integer ttlMs of at least 0"))
    if (!isObject(found._meta) || !isObject(found._meta[SERVER_INFO])) out.push(bad(MCP.discover, "server/discover carries the server's name and version in _meta"))
    const first = String(found.instructions ?? "").split("\n")[0] ?? ""
    if (!first.includes("`read`") || !first.includes('{"operation":"schema"}') || (cat.level === "L2" && !(first.includes("skills.list") && first.includes("skills.get"))))
      out.push(bad(MCP.instructions, 'the first line of the server instructions points at read {"operation":"schema"} (and names skills.list and skills.get at L2)'))
    return out
  }
  if (method === "tools/list") {
    if (!isObject(res.result)) return [...out, bad(MCP.toolsList, "tools/list answers a result: the server takes no initialize first (ATIP-0012 2)")]
    const listed = Array.isArray(res.result.tools) ? res.result.tools : []
    const wanted = mcpTools(cat)
    if (!same(listed.map((tool) => withoutEnum(withoutLines(cat, tool))), wanted.map(withoutEnum))) out.push(bad(MCP.toolsList, `tools/list holds the tools of the effects the catalog has an operation of (${wanted.map((t) => t.name).join(", ") || "none"}), in that order, each as ATIP-0040 4.1 says, whose operation is an enum and no other member differs`))
    // `cat` is the catalog of the session, the one `schema` answers to its caller, so the enum is judged against what that caller sees
    for (const tool of wanted) {
      const actual = listed.find((t) => isObject(t) && t.name === tool.name)
      const operation = isObject(actual) && isObject(actual.inputSchema) && isObject(actual.inputSchema.properties) ? actual.inputSchema.properties.operation : undefined
      const given = isObject(operation) ? operation.enum : undefined
      if (actual !== undefined && !same(given, operationsOf(cat, String(tool.name)))) out.push(bad(MCP.toolsListEnum, `the operation of the tool ${String(tool.name)} is an enum of exactly the ${String(tool.name)} operations of the catalog, in the order of tree.operations (ATIP-0040 4.1)`))
    }
    if (Object.hasOwn(res.result, "nextCursor")) out.push(bad(MCP.toolsListNext, "tools/list has no nextCursor"))
    if (!Number.isInteger(res.result.ttlMs) || (res.result.ttlMs as number) < 0 || !isCacheScope(res.result.cacheScope)) out.push(bad(MCP.toolsListCache, "tools/list has cacheScope public or private and an integer ttlMs of at least 0 (ATIP-0040 4.1)"))
    return out
  }
  if (["tasks/get", "tasks/update", "tasks/cancel", "subscriptions/listen"].includes(method)) {
    if (!tasksOn) {
      const data = rpcError && isObject(rpcError.data) ? rpcError.data : undefined
      if (rpcError?.code !== -32021 || !data || !same(data.requiredCapabilities, { extensions: { [TASKS]: {} } })) out.push(bad(MCP.taskCapability, `${method} without the Tasks extension is the JSON-RPC error -32021 with requiredCapabilities (ATIP-0055 2.4)`))
      return out
    }
    const taskId = String(params.taskId)
    if (method !== "subscriptions/listen" && !state.tasks.has(taskId)) {
      // the id is no work a monitor answered: unknown (-32602), unless a monitor could not look at it (-32603)
      const lookupFailed = state.unlooked.has(taskId)
      const due = lookupFailed ? -32603 : -32602
      if (rpcError?.code !== due || res.result !== undefined) out.push(bad(lookupFailed ? MCP.taskLookup : MCP.taskUnknown, lookupFailed ? "a monitor could not look at the id (it answered UNAVAILABLE or the like): the task is not unknown but the lookup failed, the JSON-RPC error -32603 (ATIP-0055 2.4)" : "an unknown, lapsed or foreign taskId is the JSON-RPC error -32602 (ATIP-0055 2.4)"))
      return out
    }
    if (!isObject(res.result)) return [...out, bad(MCP.taskShape, `${method} answers a result`)]
    if (method === "tasks/update" || method === "tasks/cancel") {
      if (!same(res.result, { resultType: "complete" })) out.push(bad(MCP.taskShape, `${method} answers the empty acknowledgement {"resultType":"complete"}`))
      return out
    }
    if (method === "subscriptions/listen") return [...out, ...subscriptionProblems(ex, res)]
    const scenario = ex.scenario ? ref.envelopes.get(ex.scenario) : undefined
    const work = scenario && isObject(prop(scenario.meta, "work")) ? (prop(scenario.meta, "work") as JO) : undefined
    if (notes.length) out.push(bad(MCP.progress, "progress notifications are not sent on tasks (ATIP-0055 2.3)"))
    if (!work) return [...out, bad(MCP.taskShape, "tasks/get names the monitor answer it reports as its scenario")]
    const result = res.result
    const status = work.state === "working" ? "working" : work.state === "cancelled" ? "cancelled" : "completed"
    if (result.taskId !== work.id || result.taskId !== taskId) out.push(bad(MCP.taskShape, "taskId is meta.work.id"))
    if (result.status !== status) out.push(bad(MCP.taskStatus, `a work in state ${String(work.state)} is a task with status ${status}, not ${String(result.status)} (ATIP-0055 2.3)`))
    if (result.createdAt !== work.createdAt || result.lastUpdatedAt !== work.updatedAt) out.push(bad(MCP.taskShape, "createdAt and lastUpdatedAt are meta.work.createdAt and updatedAt"))
    if (!(result.ttlMs === null || Number.isInteger(result.ttlMs))) out.push(bad(MCP.taskShape, "ttlMs is an integer or null"))
    if (result.pollIntervalMs !== undefined && !(Number.isInteger(result.pollIntervalMs) && (result.pollIntervalMs as number) > 0)) out.push(bad(MCP.taskShape, "pollIntervalMs is a positive integer when present"))
    if (status === "completed") {
      const inner = isObject(result.result) ? result.result : undefined
      if (inner && inner.resultType !== undefined) out.push(bad(MCP.taskResultType, "the nested result of a completed task carries no resultType: resultType is a member of the tasks/get result itself (ATIP-0055 2.3)"))
      if (!inner || !same(inner.structuredContent, scenario) || inner.isError !== (scenario?.ok === false)) out.push(bad(MCP.taskShape, "a completed task's result is the monitor's CallToolResult, isError true exactly when ok is false"))
      else if (!Array.isArray(inner.content) || !same(JSON.parse(String(prop(asList(inner.content)[0], "text"))), scenario)) out.push(bad(MCP.mirror, "the task result's text block mirrors its structuredContent"))
    } else if (result.result !== undefined || result.error !== undefined) out.push(bad(MCP.taskShape, "a task that is not completed has neither result nor error"))
    out.push(...envelopeProblems(scenario as JO, { cat }))
    return out
  }
  if (["skills/list", "skills/get", "resources/list", "resources/templates/list", "resources/read"].includes(method)) {
    const entries = skillEntries(ref)
    const files = guidesOf(ref).flatMap((g) => [{ uri: `skill://${g.id}/SKILL.md`, name: g.id, description: g.description, text: skillFile(g) }])
    const fail = (why: string) => out.push(bad(MCP.skills, `${method}: ${why}`))
    if (method === "skills/get" || method === "resources/read") {
      const uri = String(params.uri)
      const known = method === "skills/get" ? entries.some((e) => e.uri === uri) : files.some((f) => f.uri === uri)
      if (!known) {
        if (rpcError?.code !== -32602 || res.result !== undefined) fail("an unknown URI is the JSON-RPC error -32602")
        return out
      }
    }
    if (!isObject(res.result)) return [...out, bad(MCP.skills, `${method} answers a result`)]
    const r = res.result
    if (method === "skills/list") {
      if (!same(r.skills, entries) || !isCacheScope(r.cacheScope) || !Number.isInteger(r.ttlMs) || Object.hasOwn(r, "nextCursor")) fail("the skills are the guides of skills.list, each with its static SKILL.md manifest (uri, sha256 digest, byte size), in one page with ttlMs and cacheScope public or private")
    } else if (method === "skills/get") {
      const want = entries.find((e) => e.uri === String(params.uri))
      if (!same(omit(r, ["resultType", "ttlMs", "cacheScope"]), want)) fail("the skill entry is the guide's")
    } else if (method === "resources/list") {
      const want = files.map((f) => ({ uri: f.uri, name: f.name, description: f.description, mimeType: "text/markdown" }))
      if (!same(r.resources, want) || !isCacheScope(r.cacheScope) || !Number.isInteger(r.ttlMs)) fail("the resources are the files of the guides")
    } else if (method === "resources/templates/list") {
      if (!same(r.resourceTemplates, [])) fail("resourceTemplates is empty")
    } else {
      const f = files.find((x) => x.uri === String(params.uri))
      if (!same(r.contents, [{ uri: f?.uri, mimeType: "text/markdown", text: f?.text }])) fail("the contents are the file's text")
    }
    return out
  }
  if (method !== "tools/call") {
    if (rpcError?.code !== -32601) out.push(bad(MCP.method, `method ${method} is none of server/discover, tools/list, tools/call or the extension methods: the JSON-RPC error -32601 (ATIP-0012 2.3)`))
    return out
  }
  const tool = String(params.name)
  const token = isObject(params._meta) ? params._meta.progressToken : undefined
  if (!MCP_TOOL_NAMES.includes(tool)) {
    if (!rpcError || rpcError.code !== -32602) return [...out, bad(MCP.unknownTool, "an unknown MCP tool name is the JSON-RPC error -32602 (T1)")]
    const env = rpcError.data as JO
    if (!isObject(env)) return [...out, bad(MCP.unknownToolData, "the -32602 error carries the failure envelope as data")]
    if (!isObject(env.error) || env.error.code !== "OPERATION_NOT_FOUND") out.push(bad(MCP.unknownToolData, "an unknown MCP tool name is OPERATION_NOT_FOUND"))
    else if (!same(env.error.expected, MCP_TOOL_NAMES)) out.push(bad(MCP.unknownToolData, "expected lists the three tool names"))
    out.push(...envelopeProblems(env, { cat }))
    if (isObject(res.result)) out.push(bad(MCP.unknownTool, "an unknown MCP tool name has no result"))
    return out
  }
  if (!isObject(res.result)) return [...out, bad(MCP.callResult, "a call of an umbrella tool answers a result")]
  const result = res.result
  const toolArguments = isObject(params.arguments) ? params.arguments : {}
  const operation = toolArguments.operation
  const op = typeof operation === "string" ? cat.ops.get(operation) : undefined
  if (isTask) {
    const scenario = ex.scenario ? ref.envelopes.get(ex.scenario) : undefined
    const work = scenario && isObject(prop(scenario.meta, "work")) ? (prop(scenario.meta, "work") as JO) : undefined
    if (work) state.tasks.add(String(work.id))
    if (notes.length) out.push(bad(MCP.progress, "progress notifications are not sent on tasks (ATIP-0055 2.3)"))
    if (!tasksOn) out.push(bad(MCP.taskWithout, "a task is returned only to a client that declared io.modelcontextprotocol/tasks on the request (ATIP-0055 2.1)"))
    else if (!op || !isObject(op.async) || !work) out.push(bad(MCP.taskShape, "a CreateTaskResult answers an async operation that accepted work"))
    else {
      if (result.taskId !== work.id || result.status !== "working" || result.createdAt !== work.createdAt || result.lastUpdatedAt !== work.updatedAt) out.push(bad(MCP.taskShape, "the task carries taskId, createdAt and lastUpdatedAt of meta.work, status working"))
      if (!(result.ttlMs === null || Number.isInteger(result.ttlMs))) out.push(bad(MCP.taskShape, "ttlMs is an integer or null"))
      if (result.pollIntervalMs !== undefined && !(Number.isInteger(result.pollIntervalMs) && (result.pollIntervalMs as number) > 0)) out.push(bad(MCP.taskShape, "pollIntervalMs is a positive integer when present"))
      if (result.content !== undefined || result.structuredContent !== undefined) out.push(bad(MCP.taskShape, "a CreateTaskResult carries no content"))
      out.push(...envelopeProblems(scenario as JO, { cat, request: { operation: String(operation), attempted: String(operation), arguments: isObject(toolArguments.arguments) ? toolArguments.arguments : {} } }))
    }
    return out
  }
  const sc = result.structuredContent as JO
  const content = asList(result.content)
  if (!isObject(sc)) return [...out, bad(MCP.structured, "structuredContent is the envelope")]
  if (content.length !== 1 || !isObject(content[0]) || content[0].type !== "text") out.push(bad(MCP.content, "content is one text block"))
  else {
    const text = String(prop(content[0], "text"))
    if (!same(JSON.parse(text), sc)) out.push(bad(MCP.mirror, "the text block mirrors structuredContent"))
    if (!isCompact(text)) out.push(bad(MCP.compact, "the text block holds compact JSON"))
  }
  if (result.isError !== (sc.ok === false)) out.push(bad(MCP.isError, "isError is true exactly when ok is false (T3)"))
  const err = isObject(sc.error) ? sc.error : undefined
  const fail = (code: string, reason?: string) => {
    if (!err || err.code !== code || err.reason !== reason) out.push(bad(MCP.operation, `the call is refused with ${code}${reason ? ` reason ${reason}` : ""}`))
    out.push(...envelopeProblems(sc, { cat, request: typeof operation === "string" ? { attempted: operation, arguments: {} } : undefined }))
    return out
  }
  if (typeof operation !== "string") return fail("INPUT_INVALID", operation === undefined ? "MISSING_ARGUMENT" : "INVALID_VALUE")
  if (!op) return fail(cat.collections.has(operation) ? "OPERATION_REQUIRED" : "OPERATION_NOT_FOUND")
  const inner = isObject(toolArguments.arguments) ? toolArguments.arguments : {}
  const watched = typeof inner.id === "string" && opIds(cat).some((id) => isObject(cat.ops.get(id)?.async) && prop(cat.ops.get(id)?.async, "monitor") === operation)
  // the monitor's answer says the id is no work of the caller's with NOT_FOUND, EXPIRED or DENIED, or INVALID on /id; any other answer without meta.work is "could not look" (ATIP-0055 2.4)
  if (watched && err && !isObject(prop(sc.meta, "work"))) {
    const condition = conditionOf(String(err.code))
    const notMine = ["NOT_FOUND", "EXPIRED", "DENIED"].includes(String(condition)) || (condition === "INVALID" && err.field === "/id")
    if (notMine) state.unlooked.delete(String(inner.id))
    else state.unlooked.add(String(inner.id))
  }
  const notObject = toolArguments.arguments !== undefined && !isObject(toolArguments.arguments)
  if (op.effect !== tool) {
    const hint = err && isObject(err.hint) ? err.hint : undefined
    if (!err || err.code !== "INPUT_INVALID" || err.reason !== "WRONG_TOOL" || err.refused !== true) out.push(bad(MCP.wrongTool, `${operation} has effect ${String(op.effect)}: through ${tool} it is INPUT_INVALID, reason WRONG_TOOL, refused`))
    if (err && err.code === "INPUT_INVALID" && err.reason === "WRONG_TOOL" && (!hint || hint.operation !== operation || !same(hint.arguments ?? {}, {}) || hint.missing !== undefined)) out.push(bad(MCP.hint, "the WRONG_TOOL hint is the step of the operation alone: it repeats none of the arguments, which the tool never read, and has no missing (ATIP-0040 1.4)"))
    out.push(...envelopeProblems(sc, { cat, request: { operation, arguments: inner } }))
    return out
  }
  if (err && err.reason === "WRONG_TOOL") out.push(bad(MCP.wrongTool, "WRONG_TOOL for an operation called through the tool of its effect"))
  const bytes = new TextEncoder().encode(JSON.stringify(toolArguments.arguments ?? {})).length
  const maxBytes = isObject(op.input) && typeof op.input.maxBytes === "number" ? op.input.maxBytes : Infinity
  if (bytes > maxBytes) {
    if (!err || err.code !== "INPUT_TOO_LARGE" || err.reason !== "TOO_MANY_BYTES" || err.field !== "") out.push(bad(MCP.size, `arguments of ${bytes} bytes, over input.maxBytes ${maxBytes}, is INPUT_TOO_LARGE, reason TOO_MANY_BYTES, field ""`))
    out.push(...envelopeProblems(sc, { cat, request: { operation: String(operation), arguments: {} } }))
    return out
  }
  if (notObject) {
    const given = toolArguments.arguments
    if (!err || err.code !== "INPUT_INVALID" || err.reason !== "NOT_OBJECT" || err.refused !== true) out.push(bad(MCP.notObject, "an `arguments` that is not an object is INPUT_INVALID, reason NOT_OBJECT, refused"))
    else if (err.received !== undefined) out.push(bad(MCP.notObjectEcho, "NOT_OBJECT carries no received: the value given is not repeated (ATIP-0006 1.1)"))
    out.push(...envelopeProblems(sc, { cat, request: { operation: String(operation), arguments: {} } }))
    return out
  }
  const ctx: Ctx = { cat, request: { operation, attempted: operation, arguments: inner } }
  if (opIsSchema(op)) {
    if (sc.ok === true) {
      const shapeP = contractProblem("catalog", sc)
      if (shapeP) out.push(shapeP)
    } else out.push(...envelopeProblems(sc, ctx))
    out.push(...schemaAnswerProblems(cat, sc, inner))
  } else {
    out.push(...envelopeProblems(sc, ctx))
    out.push(...requestAnswerProblems(cat, op, inner, sc))
  }
  // a client that declared the Tasks extension gets a task for accepted work, never the plain envelope (ATIP-0055 2.1)
  if (tasksOn && isObject(op.async) && sc.ok === true && isObject(prop(sc.meta, "work"))) out.push(bad(MCP.taskExpected, "an async operation that accepted work answers a client that declared the Tasks extension with a CreateTaskResult (ATIP-0055 2.1)"))
  const isStream = asList(op.outputs).some((o) => isObject(o) && o.kind === "stream")
  if (notes.length && token === undefined) out.push(bad(MCP.progressToken, "progress notifications without a progressToken"))
  if (token !== undefined && isStream) {
    notes.forEach((nt, i) => {
      const p = isObject(nt.params) ? nt.params : {}
      if (nt.method !== "notifications/progress" || p.progressToken !== token) out.push(bad(MCP.progress, `notification ${i} is notifications/progress for the caller's token`))
      if (p.progress !== i + 1) out.push(bad(MCP.progress, `notification ${i}: progress is the event count, ${i + 1}`))
      if (typeof p.message !== "string" || !isCompact(p.message)) out.push(bad(MCP.progress, `notification ${i}: message is the event's data as compact JSON`))
    })
  }
  const waits = inner.wait === true && [...cat.ops.values()].some((other) => isObject(other.async) && other.async.monitor === operation)
  if (waits && token !== undefined) {
    let last = 0
    notes.forEach((nt, i) => {
      const p = isObject(nt.params) ? nt.params : {}
      const progress = typeof p.progress === "number" ? p.progress : -1
      if (p.progressToken !== token || progress < last) out.push(bad(MCP.progress, `notification ${i} of a wait carries the caller's token and a progress that does not go back`))
      last = progress
    })
  } else if (!isStream && notes.length && token !== undefined) out.push(bad(MCP.progress, "progress notifications on an operation that neither streams nor waits"))
  return out
}

// ---- the examples ----
const EXAMPLES = join(repo, "examples")
const readLines = (path: string): J[] => readFileSync(path, "utf8").split("\n").filter((l) => l.length).map((l) => JSON.parse(l) as J)
const files = (dir: string) => (existsSync(dir) ? readdirSync(dir).filter((f) => /\.(nd)?json$/.test(f)).toSorted() : [])
const SCHEMA_FILE = /^schema-(tree|collection|operation|schemas|errors|error|warnings|warning)-([a-z][a-z0-9-]*)(?:\..*)?\.json$/
/** The tool the catalog of core/ describes. A `schema-*` answer of another tool (such as an empty warning registry) stands alone: it is judged by shape, not against this catalog. */
const REFERENCE_TOOL = "acme"
const isForeign = (name: string) => SCHEMA_FILE.exec(name)?.[2] !== REFERENCE_TOOL
const EXF = {
  inputOperation: rule("input.operation-unknown"),
  inputNotObject: rule("input.not-object"),
  batchAccepted: rule("cli-input.batch-not-accepted"),
  batchItems: rule("cli-input.batch-over-max-items"),
  entry: rule("registry.entry-differs"),
  searchEntry: rule("schema.search-lists-unknown"),
  searchDiffers: rule("schema.search-entry-differs"),
  schemaVersion: rule("schema.answer-schema-version"),
  foreignTool: rule("schema.foreign-tool"),
  compact: rule("document.not-compact"),
  object: rule("document.not-object"),
}

/** The catalog of the reference tool, from the valid `schema-*` answers of core/. */
function loadCatalog(docs: Iterable<[string, JO]>): Catalog {
  const cat: Catalog = { tool: "", toolVersion: "", binding: "cli", level: "L1", stdio: false, tree: {}, collections: new Map(), ops: new Map(), schemas: new Map(), errors: [], warnings: [], guides: [] }
  for (const [name, env] of docs) {
    const m = SCHEMA_FILE.exec(name)
    const data = env.data as JO
    const meta = env.meta as JO
    if (!m || !isObject(data)) continue
    cat.tool = String(meta.tool)
    cat.toolVersion = String(meta.toolVersion)
    if (data.kind === "tree" && data.query === undefined) {
      cat.tree = data
      cat.binding = String(data.binding)
      cat.level = String(data.level)
    }
    if (data.kind === "collection") cat.collections.set(String(data.collection), data)
    if (data.kind === "operation") cat.ops.set(String(data.operation), data)
    if (data.kind === "schemas") cat.schemas.set(String(data.operation), data)
    if (data.kind === "errors") cat.errors = asList(data.errors) as JO[]
    if (data.kind === "warnings") cat.warnings = asList(data.warnings) as JO[]
  }
  return cat
}

/** The document under test is judged on its own: the derived `Input` and query layers of the affected schemas answers follow it. */
function rederive(next: Catalog, ids: string[]): void {
  for (const id of ids) {
    const op = next.ops.get(id)
    const doc = next.schemas.get(id)
    if (!op || !doc || !isObject(doc.schemas)) continue
    try {
      const kept = Object.fromEntries(Object.entries(doc.schemas).filter(([name]) => !/^(Input|Include|Where.*)$/.test(name)))
      next.schemas.set(id, { ...doc, schemas: { ...kept, ...deriveOperationSchemas(next, op) } })
    } catch {
      // an operation document too broken to derive from keeps its schemas
    }
  }
}

/** A catalog with one answer of core/ replaced by an invalid example's. */
function substitute(base: Catalog, env: JO): Catalog {
  const data = env.data as JO
  // a tree of another binding is judged in that binding's catalog: the full catalog has cli members, batches and path arguments the binding omits (ATIP-0025 2.1)
  const cat = data.kind === "tree" && data.query === undefined && (data.binding === "http" || data.binding === "mcp") ? projectCatalog(base, data.binding) : base
  const next = { ...cat, collections: new Map(cat.collections), ops: new Map(cat.ops), schemas: new Map(cat.schemas) }
  if (data.kind === "tree") next.tree = data
  if (data.kind === "collection") {
    next.collections.set(String(data.collection), data)
    // the document is judged on its own: the tree entry follows it, and the tree/document agreement is judged by the tree examples
    const entry = { collection: data.collection, summary: data.summary, ...Object.fromEntries(["parent", "singleton", "item", "query"].filter((k) => data[k] !== undefined).map((k) => [k, data[k]])) }
    next.tree = { ...cat.tree, collections: asList(cat.tree.collections).map((c) => (isObject(c) && c.collection === data.collection ? entry : c)) }
    rederive(next, [...next.ops.keys()].filter((id) => id.startsWith(`${String(data.collection)}.`)))
  }
  if (data.kind === "operation") {
    const id = String(data.operation)
    next.ops.set(id, data)
    // the document is judged on its own: its tree entry follows it (the tree examples judge the agreement)
    const entry = { operation: id, summary: data.summary, effect: data.effect, ...(data.on === undefined ? {} : { on: data.on }) }
    const listed = asList(cat.tree.operations).some((e) => isObject(e) && e.operation === id)
    next.tree = { ...cat.tree, operations: listed ? asList(cat.tree.operations).map((e) => (isObject(e) && e.operation === id ? entry : e)) : [...asList(cat.tree.operations), entry] }
    const owner = splitId(id).collection
    const doc = owner === undefined ? undefined : cat.collections.get(owner)
    if (owner !== undefined && doc && Array.isArray(doc.operations)) {
      const own = asList(doc.operations).some((e) => isObject(e) && e.operation === id)
      next.collections.set(owner, { ...doc, operations: own ? asList(doc.operations).map((e) => (isObject(e) && e.operation === id ? entry : e)) : [...asList(doc.operations), entry] })
    }
    rederive(next, [id])
  }
  if (data.kind === "schemas") next.schemas.set(String(data.operation), data)
  if (data.kind === "errors") next.errors = asList(data.errors) as JO[]
  if (data.kind === "warnings") next.warnings = asList(data.warnings) as JO[]
  return next
}

/** A `schema-error-*` and `schema-warning-*` answer is the registry's entry. */
function entryProblems(cat: Catalog, data: JO): string[] {
  if (data.kind === "error") return cat.errors.some((e) => same(e, data.error)) ? [] : [bad(EXF.entry, "the entry is not the registry's")]
  if (data.kind === "warning") return cat.warnings.some((e) => same(e, data.warning)) ? [] : [bad(EXF.entry, "the entry is not the warning registry's")]
  return []
}
/** The operation an `input-<tool>.<operation>.<case>.json` file names: the longest operation id that begins its name. */
function inputOperation(cat: Catalog, name: string): JO | undefined {
  const m = /^(?:cli-)?input-[a-z][a-z0-9-]*\.(.+)\.json$/.exec(name)
  if (!m) return undefined
  const ids = [...cat.ops.keys()].toSorted((a, b) => b.length - a.length)
  const id = ids.find((x) => m[1].startsWith(`${x}.`))
  return id === undefined ? undefined : cat.ops.get(id)
}

function checkCoreFile(dir: string, name: string, cat: Catalog, substituted: boolean): string[] {
  const path = join(dir, name)
  if (name.endsWith(".ndjson")) {
    const text = readFileSync(path, "utf8")
    const lines = text.split("\n").filter((l) => l.length)
    if (!lines.every(isCompact)) return [bad(STR.compact, "a stream line holds white space outside strings (every document is compact)")]
    return streamProblems(lines.map((l) => JSON.parse(l) as J), { cat })
  }
  const text = readFileSync(path, "utf8")
  const doc = JSON.parse(text) as J
  if (name.startsWith("input-")) {
    const op = inputOperation(cat, name)
    if (!op) return [bad(EXF.inputOperation, `${name} names no operation of the catalog`)]
    if (!isObject(doc)) return [bad(EXF.inputNotObject, "an input document is an object")]
    return inputProblems(cat, op, doc)
  }
  if (!isObject(doc)) return [bad(EXF.object, "a document is an object")]
  if (!isCompact(text.trimEnd())) return [bad(EXF.compact, "the document holds white space outside strings (every document is compact)")]
  if (name.startsWith("schema-") && isForeign(name)) {
    const shapeProblem = contractProblem("catalog", doc)
    const tool = SCHEMA_FILE.exec(name)?.[2]
    if (shapeProblem) return [shapeProblem]
    return prop(doc.meta, "tool") === tool ? [] : [bad(EXF.foreignTool, `meta.tool is not ${String(tool)}, the tool the file name gives`)]
  }
  if (name.startsWith("schema-")) {
    const shapeProblem = contractProblem("catalog", doc)
    if (shapeProblem) return [shapeProblem]
    const data = doc.data as JO
    const problems = entryProblems(cat, data)
    const minor = prop(doc.meta, "contractVersion")
    if (prop(doc.meta, "schemaVersion") !== minor) problems.push(bad(EXF.schemaVersion, `a schema answer's schemaVersion is its contract minor ${String(minor)}, not ${String(prop(doc.meta, "schemaVersion"))}`))
    if (data.kind === "tree" && data.query !== undefined) {
      // each entry is an entry of the tool's tree, unchanged; the order is the tool's ranking and is not compared (ATIP-0026 1.1)
      const entries = new Map(objects(cat.tree.operations).map((e) => [String(e.operation), e]))
      for (const e of objects(data.operations)) {
        const own = entries.get(String(e.operation))
        if (!own) problems.push(bad(EXF.searchEntry, `the search answer lists ${String(e.operation)}, which the catalog lacks`))
        else if (!same(e, own)) problems.push(bad(EXF.searchDiffers, `the search answer's entry ${String(e.operation)} is not the tree's entry`))
      }
    } else if (substituted) problems.push(...catalogProblems(substitute(cat, doc)))
    return problems
  }
  return envelopeProblems(doc, { cat })
}

function checkExchangeFile(dir: string, name: string, cat: Catalog, ref: Reference): string[] {
  const doc = readJson(join(dir, name))
  if (name.startsWith("input-")) {
    const op = inputOperation(cat, name)
    const why = contractProblem("cli-input", doc)
    if (why) return [why]
    if (!op) return [bad(EXF.inputOperation, `${name} names no operation of the catalog`)]
    const docs = Array.isArray(doc) ? doc : [doc]
    const input = isObject(op.input) ? op.input : {}
    if (Array.isArray(doc) && input.batch !== true) return [bad(EXF.batchAccepted, `${String(op.operation)} accepts no batch`)]
    if (Array.isArray(doc) && input.maxItems !== undefined && doc.length > Number(input.maxItems)) return [bad(EXF.batchItems, "a batch has more items than input.maxItems")]
    return docs.flatMap((d, i) => inputProblems(cat, op, d as JO).map((p) => bad(ruleOf(p), `item ${i}: ${p.slice(p.indexOf(": ") + 2)}`)))
  }
  const shapeOk = isObject(doc) && Array.isArray(doc.exchanges) && typeof doc.binding === "string"
  if (!shapeOk) return [bad(EXC.shape, "an exchange file has binding, tool and exchanges")]
  return exchangeProblems(doc as unknown as ExchangeFile, ref)
}

// ---- the advisory on a tool's own schemas (ATIP-0052 1.1 item 5, a SHOULD) ----
const GENERATOR_KEYWORD = "oas.generator-keyword"
/** What a generator cannot type in the `schemas` answers of the catalog's operations, one line per keyword, sorted: `<rule>: <operation> <pointer>: <what>`. Advice, never a failure; `if`, `then`, `else`, `unevaluatedProperties` and `dependentSchemas` are refused in every schema by ATIP-0022 7 rule 17. */
function generatorAdvisories(cat: Catalog): string[] {
  const out: string[] = []
  const token = (name: string) => name.replaceAll("~", "~0").replaceAll("/", "~1")
  for (const id of opIds(cat)) {
    const schemas = (cat.schemas.get(id) as JO | undefined)?.schemas
    if (!isObject(schemas)) continue
    const todo: [J, string, boolean][] = Object.entries(schemas).map(([name, schema]) => [schema, `/${token(name)}`, false])
    for (let next = todo.pop(); next !== undefined; next = todo.pop()) {
      const [node, at, inUnion] = next
      if (!isObject(node)) continue
      const found = (keyword: string, what: string) => out.push(bad(GENERATOR_KEYWORD, `${id} ${at}/${keyword}: ${what}`))
      if ("not" in node) found("not", "not")
      if ("patternProperties" in node) found("patternProperties", "patternProperties")
      if (inUnion && "propertyNames" in node) found("propertyNames", "propertyNames in a union")
      if (Array.isArray(node.type) && node.type.filter((t) => t !== "null").length > 1) found("type", "a type of several types")
      if (Array.isArray(node.enum) && node.enum.some((v) => isObject(v) || Array.isArray(v))) found("enum", "an enum of objects or arrays")
      for (const key of ["items", "additionalProperties", "contains", "propertyNames", "not", "if", "then", "else", "unevaluatedProperties", "unevaluatedItems", "contentSchema"]) if (key in node) todo.push([node[key] as J, `${at}/${key}`, inUnion])
      for (const key of ["allOf", "anyOf", "oneOf", "prefixItems"]) {
        const list = node[key]
        if (Array.isArray(list)) list.forEach((child, i) => todo.push([child, `${at}/${key}/${i}`, inUnion || key === "anyOf" || key === "oneOf"]))
      }
      for (const key of ["properties", "patternProperties", "$defs", "dependentSchemas"]) {
        const map = node[key]
        if (isObject(map)) for (const [name, child] of Object.entries(map)) todo.push([child, `${at}/${key}/${token(name)}`, inUnion])
      }
    }
  }
  return out.toSorted()
}
/** The advisories of the HTTP catalog of acme, held to examples/advisories/generator-acme.tsv (`<operation> TAB <pointer> TAB <what>` per line): the record the crate's test `generator_advisories` holds `atip::check::generator_advisories` to as well. */
function generatorAdvisoryProblems(cat: Catalog): string[] {
  const recorded = readFileSync(join(EXAMPLES, "advisories", "generator-acme.tsv"), "utf8").split("\n").filter((line) => line !== "")
  const expected = recorded.map((line) => {
    const [operation, pointer, what] = line.split("\t")
    return bad(GENERATOR_KEYWORD, `${operation} ${pointer}: ${what}`)
  })
  const found = generatorAdvisories(projectCatalog(cat, "http"))
  const missing = expected.filter((line) => !found.includes(line)).map((line) => `${line} is recorded and not found`)
  const extra = found.filter((line) => !expected.includes(line)).map((line) => `${line} is found and not recorded`)
  return [...missing, ...extra].map((text) => bad("advisory.record", text))
}

// ---- the verdicts ----
// The ids below report the example tree itself (a manifest line without a file, a rule without a witness, a file's layout), never a document's content, so no example can break them and they are not in ALL_RULES.
const MANIFEST = "manifest.entry"
const WITNESS = "witness.entry"
const LAYOUT = "layout.indent"
/** Rules no document in `examples/` can express: rule id → why. Every other rule is the first problem of some invalid example, and an entry an example reaches is itself a failure. */
const RULES_WITHOUT_EXAMPLE: Record<string, string> = {
  "schema.empty-registry-expected":
    "an unknown warning answers without `expected` only when the tool's warning registry is empty; the sessions are of the tool `acme`, whose registry is not, and core/schema-warnings-bare.json (the empty registry) belongs to a tool with no operation to ask it",
  "query.layered-schema":
    "every `where` and `include` the layered schemas of the registry reject is rejected earlier by the query profile rules, which the checker applies by hand (a relation's `fields` that is no list, a `limit` below 1, an unknown option); the check holds the two to the same verdicts for the valid inputs and is reached only by a defect of the profile rules",
}
/** The rule ids that were the first problem of an invalid example. */
const reached = new Set<string>()
let passed = 0
let failed = 0
/**
 * `EXPECTED.tsv` of an `invalid/` directory: file, rule id, and optionally extra rule ids with a reason. A line that is
 * malformed or names a file a second time is a problem of the manifest; the first line of a file stands.
 */
function readManifest(dir: string): { entries: Map<string, { rule: string; extra: string[]; reason: string }>; problems: string[] } | undefined {
  const path = join(dir, "EXPECTED.tsv")
  if (!existsSync(path)) return undefined
  const entries = new Map<string, { rule: string; extra: string[]; reason: string }>()
  const problems: string[] = []
  readFileSync(path, "utf8").split("\n").forEach((line, index) => {
    if (line.length === 0) return
    const columns = line.split("\t")
    const [file = "", id = "", extra = "", reason = ""] = columns
    if (columns.length > 4 || file === "" || id === "") problems.push(bad(MANIFEST, `line ${index + 1} is not file, rule id and optionally extra ids and a reason, tab-separated`))
    else if (entries.has(file)) problems.push(bad(MANIFEST, `line ${index + 1} names ${file} a second time`))
    else entries.set(file, { rule: id, extra: extra.split(",").map((s) => s.trim()).filter(Boolean), reason })
  })
  return { entries, problems }
}
function report(rel: string, mustPass: boolean, problems: string[], expected?: { rule: string; extra: string[]; reason: string }) {
  if (mustPass) {
    const ok = problems.length === 0
    if (ok) passed++
    else failed++
    console.log(`${ok ? "ok  " : "FAIL"}  ${rel}${problems.map((p) => `\n      ${p}`).join("")}`)
    return
  }
  const rules = [...new Set(problems.map(ruleOf))]
  if (problems.length) reached.add(ruleOf(problems[0]))
  let why: string | undefined
  if (problems.length === 0) why = "accepted, but it must be rejected"
  else if (expected === undefined) why = `not in EXPECTED.tsv (first rule ${ruleOf(problems[0])}; rejected by ${rules.join(", ")})`
  else if (!ALL_RULES.has(expected.rule)) why = `EXPECTED.tsv names ${expected.rule}, which no check defines`
  else if (ruleOf(problems[0]) !== expected.rule) why = `first rejected by ${ruleOf(problems[0])}, EXPECTED.tsv says ${expected.rule}: ${problems[0]}`
  else {
    const others = rules.filter((r) => r !== expected.rule)
    const unlisted = others.filter((r) => !expected.extra.includes(r))
    const unseen = expected.extra.filter((r) => !others.includes(r))
    if (unlisted.length) why = `breaks more than one rule: ${rules.join(", ")} (list the extra ids with a reason in EXPECTED.tsv)`
    else if (unseen.length) why = `EXPECTED.tsv lists extra rule ids the example does not break: ${unseen.join(", ")}`
    else if (expected.extra.length && expected.reason === "") why = "extra rule ids need a reason in the fourth column"
    else if (expected.extra.length === 0 && expected.reason !== "") why = "a reason without extra rule ids: remove it"
  }
  if (why === undefined) passed++
  else failed++
  console.log(`${why === undefined ? "ok  " : "FAIL"}  ${rel.padEnd(78)} ${why === undefined ? `rejected: ${problems[0]}` : why}`)
}
/** Every invalid file has a line of the manifest and every line has a file. */
function manifestProblems(dir: string, label: string, present: string[]): void {
  const manifest = readManifest(dir)
  if (manifest === undefined) {
    if (present.length) report(`${label}/EXPECTED.tsv`, true, [bad(MANIFEST, "the directory has invalid examples and no EXPECTED.tsv")])
    return
  }
  for (const problem of manifest.problems) report(`${label}/EXPECTED.tsv`, true, [problem])
  for (const file of manifest.entries.keys()) if (!present.includes(file)) report(`${label}/EXPECTED.tsv ${file}`, true, [bad(MANIFEST, `${file} has a line in EXPECTED.tsv and no file`)])
}
/** An exchange file is `JSON.stringify(value, null, 2)` and a newline, so a person can read it and a diff shows what changed. */
function layoutProblems(dir: string, label: string): void {
  const unindented = files(dir).filter((f) => f.endsWith(".json")).filter((f) => {
    const text = readFileSync(join(dir, f), "utf8")
    return text !== `${JSON.stringify(JSON.parse(text), null, 2)}\n`
  })
  report(`${label}/ the layout of every file (two-space indent, one newline at the end)`, true, unindented.map((f) => bad(LAYOUT, `${f} is not JSON.stringify(value, null, 2) and a newline`)))
}
/** Every rule has an invalid example that it rejects first, or an entry of RULES_WITHOUT_EXAMPLE; no entry is reached by an example. */
function witnessProblems(): void {
  for (const id of [...ALL_RULES].sort())
    if (!reached.has(id) && !Object.hasOwn(RULES_WITHOUT_EXAMPLE, id))
      report(`rule ${id}`, true, [bad(WITNESS, "no invalid example's first problem is this rule: add an example, delete the check, or list it in RULES_WITHOUT_EXAMPLE with the reason")])
  for (const id of Object.keys(RULES_WITHOUT_EXAMPLE)) {
    if (!ALL_RULES.has(id)) report(`RULES_WITHOUT_EXAMPLE ${id}`, true, [bad(WITNESS, "no check defines this rule id")])
    else if (reached.has(id)) report(`RULES_WITHOUT_EXAMPLE ${id}`, true, [bad(WITNESS, "an invalid example reaches this rule: remove the entry")])
  }
}

function main() {
  report("schema (the contract schemas stay in the subset zod reads, refs resolve)", true, contractProblems)
  const names = [...loaded.values()].map((l) => l.stem)
  for (const n of names) {
    try {
      shape(n)
    } catch (e) {
      report(`schema/${n}.schema.json compiles with zod`, true, [e instanceof Error ? e.message : String(e)])
    }
  }
  const coreDir = join(EXAMPLES, "core")
  const docs = new Map<string, JO>()
  for (const f of files(coreDir)) if (f.startsWith("schema-") && f.endsWith(".json") && !isForeign(f)) docs.set(f, readJson(join(coreDir, f)) as JO)
  const cat = loadCatalog(docs)
  const envelopes = new Map<string, JO>()
  const streams = new Map<string, J[]>()
  for (const f of files(coreDir)) {
    if (f.endsWith(".ndjson")) streams.set(f.replace(/\.ndjson$/, ""), readLines(join(coreDir, f)))
    else if (!f.startsWith("input-") && !f.startsWith("schema-")) envelopes.set(f.replace(/\.json$/, ""), readJson(join(coreDir, f)) as JO)
  }
  cat.guides = [...envelopes.values()].filter((e) => e.ok === true && prop(e.meta, "tool") === cat.tool && prop(e.meta, "operation") === "skills.list").flatMap((e) => objects(prop(e.data, "items")).map((g) => String(g.id)))
  const ref: Reference = { cat, envelopes, streams: streams as Map<string, JO[]> }
  report("core/ the reference catalog of acme (ATIP-0022 7, the registries)", true, catalogProblems(cat))
  report("advisories/ the keywords a generator cannot type in the schemas of acme's operations (ATIP-0052 1.1 item 5)", true, generatorAdvisoryProblems(cat))
  for (const [bindingName, stdio] of [["http", false], ["mcp", true]] as const) {
    const projected = projectCatalog(cat, bindingName, stdio)
    report(`the ${bindingName} catalog projected from it (no cli, no batch${stdio ? "" : ", no path argument"}; ATIP-0025 4 rule 16)`, true, catalogProblems(projected))
  }
  for (const f of files(coreDir)) report(`core/${f}`, true, checkCoreFile(coreDir, f, cat, false))
  // a document of core/accepted/ takes the place of its counterpart in the catalog, as an invalid one does, and the catalog must have no problem
  for (const f of files(join(coreDir, "accepted"))) report(`core/accepted/${f}`, true, checkCoreFile(join(coreDir, "accepted"), f, cat, true))
  const dirs: [string, string, (f: string) => string[]][] = [["core", join(coreDir, "invalid"), (f) => checkCoreFile(join(coreDir, "invalid"), f, cat, true)]]
  for (const binding of ["cli", "http", "mcp"]) {
    const dir = join(EXAMPLES, binding)
    for (const f of files(dir)) report(`${binding}/${f}`, true, checkExchangeFile(dir, f, cat, ref))
    dirs.push([binding, join(dir, "invalid"), (f) => checkExchangeFile(join(dir, "invalid"), f, cat, ref)])
  }
  for (const [label, dir, check] of dirs) {
    const present = files(dir)
    const manifest = readManifest(dir)
    manifestProblems(dir, `${label}/invalid`, present)
    for (const f of present) report(`${label}/invalid/${f}`, false, check(f), manifest?.entries.get(f))
  }
  for (const binding of ["cli", "http", "mcp"]) for (const dir of [join(EXAMPLES, binding), join(EXAMPLES, binding, "invalid")]) layoutProblems(dir, relative(EXAMPLES, dir))
  witnessProblems()
  console.log(`\n${passed} passed, ${failed} failed`)
  process.exit(failed ? 1 : 0)
}

if (import.meta.main) main()

export { generatorAdvisories, failureStatus, routesOf, METHOD_ORDER, sfString, MCP_REVISION, TASKS, SKILLS, skillFile, sha256, expectedAt, deriveInput, deriveOpenApi, mcpTools, expectedSchemaData, fullArguments, opIds, projectCatalog, renderCliForms, renderHttp, selectionPlan, deriveOperationSchemas, loadCatalog, inputProblems, catalogProblems }
export type { Catalog }
