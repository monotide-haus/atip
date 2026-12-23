// The atip/2 JSON Schemas read with zod, as `z.fromJSONSchema` reads them: the cross-file `$ref`s of a set of schemas
// bundled into one `$defs`, and each schema first put into a form zod reads as the draft does (`rewrite`). scripts/check.ts
// reads the examples with it, and packages/atip/test/decoder-parity.test.ts compares the package's decoders with it.
import { z } from "zod"

export type J = string | number | boolean | null | J[] | { [key: string]: J }
export type JO = { [key: string]: J }
export type SchemaNode = JO | boolean

export const isObject = (v: unknown): v is JO => typeof v === "object" && v !== null && !Array.isArray(v)
export const isStr = (v: unknown): v is string => typeof v === "string"
export const asList = (v: J | undefined): J[] => (Array.isArray(v) ? v : [])
export const clone = <T>(v: T): T => structuredClone(v)
/** `o` without the members `keys` name. */
export const omit = (o: JO, keys: string[]): JO => Object.fromEntries(Object.entries(o).filter(([k]) => !keys.includes(k)))

/** Calls `visit` on every schema position of a schema (a keyword's value that is a schema), not on a property that merely has a keyword's name. */
export function walkSchemas(node: J | undefined, visit: (schema: JO, path: string) => void, path = "#"): void {
  if (!isObject(node)) return
  visit(node, path)
  for (const key of ["items", "additionalProperties", "contains", "propertyNames", "not", "if", "then", "else", "unevaluatedProperties", "unevaluatedItems", "contentSchema"])
    walkSchemas(node[key], visit, `${path}/${key}`)
  for (const key of ["allOf", "anyOf", "oneOf", "prefixItems"]) {
    const list = node[key]
    if (Array.isArray(list)) list.forEach((child, i) => walkSchemas(child, visit, `${path}/${key}/${i}`))
  }
  for (const key of ["properties", "patternProperties", "$defs", "dependentSchemas"]) {
    const map = node[key]
    if (isObject(map)) for (const [name, child] of Object.entries(map)) walkSchemas(child, visit, `${path}/${key}/${name}`)
  }
}

/** A `$ref` of the contract: a local `$defs` entry, a file by its `$id`, or an entry of that file. */
export const REF = /^(?:https:\/\/atip\.chorok\.dev\/2\/([a-z0-9-]+)\.schema\.json)?(?:#\/\$defs\/([A-Za-z0-9]+))?$/

/**
 * The bundle: every schema and every `$defs` entry of it as one `$defs` entry; a ref becomes `#/$defs/<file>` or
 * `#/$defs/<file>__<def>`. `files` holds each schema by its stem; `problem` takes a line for each ref that names none.
 */
export function bundle(files: ReadonlyMap<string, JO>, problem: (line: string) => void): Record<string, JO> {
  const defs: Record<string, JO> = {}
  for (const [stem, doc] of files) {
    const root = omit(doc, ["$schema", "$id", "$defs", "title", "description"])
    const $defs = doc.$defs
    const fix = (schema: JO) => {
      const copy = clone(schema)
      walkSchemas(copy, (node, path) => {
        if (node.$ref === undefined) return
        const ref = String(node.$ref)
        const m = REF.exec(ref)
        if (!m || (m[1] === undefined && m[2] === undefined)) return void problem(`${stem} ${path}: $ref ${ref} is neither a local $defs ref nor a full $id URL`)
        const file = m[1] ?? stem
        if (!files.has(file)) return void problem(`${stem} ${path}: $ref ${ref} names no schema of schema/`)
        node.$ref = `#/$defs/${file}${m[2] !== undefined ? `__${m[2]}` : ""}`
      })
      return copy
    }
    defs[stem] = fix(root)
    if (isObject($defs)) for (const [name, def] of Object.entries($defs)) defs[`${stem}__${name}`] = fix(def as JO)
  }
  return defs
}

const ANNOTATIONS = ["title", "description", "default", "examples", "deprecated", "readOnly", "writeOnly", "$comment"]
const JSON_TYPES = ["null", "boolean", "object", "array", "number", "string"]
const LIMITS = ["minimum", "maximum", "exclusiveMinimum", "exclusiveMaximum", "multipleOf", "minLength", "maxLength", "minItems", "maxItems", "minProperties", "maxProperties"]
const TYPED_KEYWORDS = [
  "properties", "required", "additionalProperties", "patternProperties", "propertyNames", "minProperties", "maxProperties",
  "items", "prefixItems", "minItems", "maxItems", "uniqueItems", "contains", "minContains", "maxContains",
  "minLength", "maxLength", "pattern", "minimum", "maximum", "exclusiveMinimum", "exclusiveMaximum", "multipleOf",
]

/** `value` as a schema that only it satisfies: zod reads `const` and `enum` by identity, which no object or array has. */
const only = (value: J): SchemaNode =>
  Array.isArray(value)
    ? { type: "array", minItems: value.length, prefixItems: value.map(only), items: false }
    : isObject(value)
      ? { type: "object", required: Object.keys(value), properties: Object.fromEntries(Object.entries(value).map(([k, v]) => [k, only(v)])), additionalProperties: false }
      : { const: value }

/**
 * The schema as zod reads it as the draft does. The gaps of `z.fromJSONSchema` that the rewrites close:
 *  - `$ref` with sibling keywords, an `anyOf`, `oneOf` or `allOf` beside another one, and `enum` or `const` beside `type`, `properties`, …:
 *    zod keeps one of them and drops the rest. Each keyword becomes a member of one conjunction.
 *  - `not`: zod refuses all but `{}`. `not S` is `oneOf [S, true]`: exactly one matches, and `true` always does, so S must not.
 *  - `enum` and `const` of an object or array: zod compares by identity. `only` spells the value as a schema.
 *  - `properties`, `items`, `required`, `pattern`, … without a `type`: zod reads the schema as `any`, and the draft applies each keyword to the
 *    instances of its own type. The schema gets every JSON type, so each keyword meets its own instances.
 *  - `required` names that `properties` lacks: zod ignores them. They become properties that accept anything.
 *  - `minItems` and `maxItems` without `items` or `prefixItems`: zod drops them. `items: true` makes it read them.
 *  - `format`: an annotation here, but zod asserts the formats it knows. It is left out.
 *  - `allOf`: zod's z.intersection merges the members' results, and then a key that a closed member refuses is no error when another
 *    member knows it. The draft judges the keys of each member by that member alone, so the members are joined as
 *    `oneOf [anyOf [not A, not B], true]`.
 *  - a keyword whose value is of the wrong kind (`maximum: null`): zod reads the schema as if the keyword were absent; the draft's
 *    meta-schema refuses it, so does `rewrite`.
 * Refs are already `#/$defs/<name>` (`bundle`) and stay as they are.
 */
function rewrite(node: SchemaNode): SchemaNode {
  if (typeof node === "boolean") return node
  if (!isObject(node)) throw new Error("a schema is an object or a boolean")
  const sub = (child: J) => rewrite(child as SchemaNode)
  const parts: SchemaNode[] = []
  const own: JO = {}
  for (const [key, value] of Object.entries(node)) {
    if (ANNOTATIONS.includes(key) || key === "format" || key === "$schema" || key === "$id") continue
    if (LIMITS.includes(key) ? !(typeof value === "number" && Number.isFinite(value)) : key === "pattern" ? typeof value !== "string" : key === "required" && !(Array.isArray(value) && value.every(isStr)))
      throw new Error(`${key} is not of the kind the draft allows`)
    if (key === "$ref") parts.push({ $ref: value })
    else if (key === "anyOf" || key === "oneOf") parts.push({ [key]: asList(value).map(sub) })
    else if (key === "allOf") parts.push(...asList(value).map(sub))
    else if (key === "not") parts.push({ oneOf: [sub(value), true] })
    else if (key === "const") parts.push(only(value))
    else if (key === "enum") parts.push(asList(value).every((v) => v === null || typeof v !== "object") ? { enum: value } : { anyOf: asList(value).map(only) })
    else if (key === "properties" || key === "patternProperties") own[key] = isObject(value) ? Object.fromEntries(Object.entries(value).map(([name, child]) => [name, sub(child)])) : {}
    else if (key === "items" || key === "additionalProperties" || key === "contains" || key === "propertyNames") own[key] = sub(value)
    else if (key === "prefixItems") own[key] = asList(value).map(sub)
    else own[key] = value
  }
  if (Array.isArray(own.required)) {
    const properties = isObject(own.properties) ? own.properties : (own.properties = {})
    for (const name of own.required) if (!Object.hasOwn(properties, String(name))) properties[String(name)] = true
  }
  if (own.patternProperties !== undefined && isObject(own.additionalProperties)) throw new Error("zod ignores an additionalProperties schema beside patternProperties")
  if (own.type === undefined && Object.keys(own).some((k) => TYPED_KEYWORDS.includes(k))) own.type = JSON_TYPES
  if (own.items === undefined && own.prefixItems === undefined && (own.minItems !== undefined || own.maxItems !== undefined)) own.items = true
  if (Object.keys(own).length) parts.push(own)
  return parts.length === 0 ? {} : parts.length === 1 ? parts[0] : { oneOf: [{ anyOf: parts.map((part) => ({ oneOf: [part, true] })) }, true] }
}

/** Runs `convert` with `new RegExp(source)` reading the source as the draft does, as ECMAScript with the `u` flag (zod builds a `pattern` without it). */
function withUnicodePatterns<T>(convert: () => T): T {
  const Native = RegExp
  globalThis.RegExp = new Proxy(Native, {
    construct: (target, args) => Reflect.construct(target, args.length === 1 && typeof args[0] === "string" ? [args[0], "u"] : args),
  })
  try {
    return convert()
  } finally {
    globalThis.RegExp = Native
  }
}

/** The zod schema of a JSON Schema `root` whose `$ref`s resolve in `defs` (`#/$defs/<name>`). Throws when zod cannot read it. */
export function compile(root: SchemaNode, defs: Record<string, SchemaNode>): z.ZodType {
  const rewritten: Record<string, SchemaNode> = {}
  for (const [name, def] of Object.entries(defs)) {
    const node = rewrite(def)
    rewritten[name] = node === true ? {} : node === false ? { not: {} } : node
  }
  const node = rewrite(root)
  return withUnicodePatterns(() => z.fromJSONSchema({ allOf: [node], $defs: rewritten } as Parameters<typeof z.fromJSONSchema>[0], { registry: z.registry() }))
}
