// Turns Effect Schema declarations into the JSON Schema files they stand for. A file is a root and its definitions, each
// one declaration; the generator names every definition by its declaration and refuses a name Effect would choose itself,
// and anything Effect would emit loosely or not at all. A reference to another file is written by that file's `$id`.
import { type Schema, SchemaRepresentation } from "effect"

export type Json = null | boolean | number | string | Json[] | { [key: string]: Json }
export type JO = { [key: string]: Json }

/** One schema file: its path from the repository root, its `$id`, its root and its `$defs` in the order they are written. */
export type Document = {
  readonly path: string
  readonly id: string
  readonly root: Schema.ConstraintDecoder<unknown>
  readonly defs: Readonly<Record<string, Schema.Constraint>>
}

/** A declaration: the root of a file (`def` undefined) or one of its `$defs`. */
type Declared = { readonly document: Document; readonly def: string | undefined }

const DRAFT = "https://json-schema.org/draft/2020-12/schema"
const REFERENCE = "#/$defs/"
const ANNOTATIONS = ["title", "description", "default"]
/** The keywords a schema object is written with first; the others follow in the order Effect emits them. */
const LEADING = ["$schema", "$id", "title", "description", "$ref", "type", "format", "required", "properties"]
const SUPPORTED: Partial<Record<SchemaRepresentation.Representation["_tag"], true>> = { Reference: true, Null: true, Unknown: true, String: true, Number: true, Boolean: true, Literal: true, Arrays: true, Objects: true, Union: true, Suspend: true }

const isObject = (value: Json | undefined): value is JO => typeof value === "object" && value !== null && !Array.isArray(value)
const stem = (path: string): string => path.slice(path.lastIndexOf("/") + 1).replace(/(\.schema)?\.json$/, "")

/** Throws, naming `name`, where `node` or a check on it would be named by Effect, or emitted loosely or not at all. */
function verify(node: SchemaRepresentation.Representation, name: string, declared: ReadonlyMap<string, Declared>): void {
  const fail = (what: string): never => {
    throw new Error(`${name}: ${what}`)
  }
  const sub = (child: SchemaRepresentation.Representation) => verify(child, name, declared)
  if (!SUPPORTED[node._tag]) fail(`cannot be emitted: it holds a ${node._tag} schema`)
  if (node._tag === "Reference") {
    if (!declared.has(node.$ref)) fail(`cannot be named: a part of it recurs, or is shared, under no declaration (Effect calls it ${node.$ref})`)
    return
  }
  const check = (entry: SchemaRepresentation.Check): void => {
    entry.representation?.schemas?.forEach(sub)
    if (entry._tag === "FilterGroup") return entry.checks.forEach(check)
    const annotations = entry.annotations as { toJsonSchema?: SchemaRepresentation.ToJsonSchema.Check } | undefined
    const compile = annotations?.toJsonSchema
    if (annotations === undefined || compile === undefined) return fail("cannot be emitted: a check of it has no JSON Schema keyword")
    annotations.toJsonSchema = (input) => {
      const output = compile(input)
      return Array.isArray(output) ? fail("cannot be emitted exactly: a check of it has only an approximate keyword") : output
    }
  }
  node.checks.forEach(check)
  if (node._tag === "Suspend") sub(node.thunk)
  else if (node._tag === "Union") node.types.forEach(sub)
  else if (node._tag === "Arrays") [...node.elements.map((element) => element.type), ...node.rest].forEach(sub)
  else if (node._tag === "Objects") {
    for (const property of node.propertySignatures) sub(property.type)
    for (const index of node.indexSignatures) [index.parameter, index.type].forEach(sub)
  }
}

const only = (node: Json, ...keys: string[]): node is JO => isObject(node) && Object.keys(node).every((key) => keys.includes(key))

/** Alternatives that are types: one `type` array, or an `enum` with `null`; `undefined` when they are neither. */
function merged(alternatives: Json[]): JO | undefined {
  if (!alternatives.every(isObject)) return undefined
  const nullable = alternatives.findIndex((one) => only(one, "type") && one.type === "null")
  if (nullable >= 0 && alternatives.length === 2) {
    const other = alternatives[1 - nullable] as JO
    if (only(other, "enum") && Array.isArray(other.enum)) return { enum: [...other.enum, null] }
  }
  const types = alternatives.map((one) => one.type)
  if (types.some((type) => typeof type !== "string") || new Set(types).size !== types.length || (types.includes("integer") && types.includes("number"))) return undefined
  // at most one alternative has keywords of its own, and each of them constrains values of its own type alone
  const narrowed = alternatives.filter((one) => Object.keys(one).length > 1)
  if (narrowed.length > 1) return undefined
  const rest = { ...narrowed[0] }
  delete rest.type
  if (["$ref", "enum", "const", "allOf", "anyOf", "oneOf", "not", "if", "then"].some((key) => key in rest)) return undefined
  return { type: types as string[], ...rest }
}

/** One schema object as the file writes it, its subschemas already rewritten. */
function simplify(node: JO): JO {
  let out: JO = { ...node }
  if (typeof out.pattern === "string") out.pattern = out.pattern.replaceAll("\\/", "/")
  // a definition that renames or extends another is a union of one: the reference itself
  if (Array.isArray(out.anyOf) && out.anyOf.length === 1 && only(out.anyOf[0]!, "$ref")) {
    Object.assign(out, out.anyOf[0])
    delete out.anyOf
  }
  if (Array.isArray(out.anyOf)) {
    const one = merged(out.anyOf)
    if (one !== undefined && Object.keys(one).every((key) => !(key in out))) {
      delete out.anyOf
      out = { ...out, ...one }
    }
  }
  if (Array.isArray(out.allOf)) {
    const kept: Json[] = []
    for (const member of out.allOf) {
      // a member that only leaves an object open constrains nothing
      const open =
        only(member, "type", "additionalProperties") &&
        (member.type === undefined || member.type === "object") &&
        (member.additionalProperties === undefined || member.additionalProperties === true || only(member.additionalProperties))
      if (open) continue
      if (only(member, ...ANNOTATIONS) && Object.keys(member).every((key) => !(key in out))) Object.assign(out, member)
      else kept.push(member)
    }
    if (kept.length === 1 && only(kept[0]!, "$ref") && !("$ref" in out)) Object.assign(out, kept.pop())
    if (kept.length === 0) delete out.allOf
    else out.allOf = kept
  }
  if (Array.isArray(out.enum)) {
    delete out.type
    if (out.enum.length === 1) {
      out.const = out.enum[0]!
      delete out.enum
    }
  }
  const leading = LEADING.filter((key) => key in out)
  return Object.fromEntries([...leading, ...Object.keys(out).filter((key) => !LEADING.includes(key))].map((key) => [key, out[key]!]))
}

/** `node` with its subschemas rewritten and each `$ref` pointing where the file `home` refers. */
function rewrite(node: Json, home: Document, declared: ReadonlyMap<string, Declared>): Json {
  if (!isObject(node)) return node
  const sub = (child: Json) => rewrite(child, home, declared)
  const out: JO = {}
  for (const [key, value] of Object.entries(node)) {
    if (key === "$ref" && typeof value === "string") {
      const { document, def } = declared.get(value.slice(REFERENCE.length))!
      const fragment = def === undefined ? "" : `${REFERENCE}${def}`
      out[key] = document === home ? fragment || "#" : `${document.id}${fragment}`
    } else if (["items", "additionalProperties", "propertyNames", "not", "if", "then"].includes(key)) out[key] = sub(value)
    else if (["allOf", "anyOf", "oneOf", "prefixItems"].includes(key) && Array.isArray(value)) out[key] = value.map(sub)
    else if ((key === "properties" || key === "patternProperties") && isObject(value)) out[key] = Object.fromEntries(Object.entries(value).map(([name, child]) => [name, sub(child)]))
    else out[key] = value
  }
  return simplify(out)
}

/** The JSON Schema of each document, by its path. Throws, naming the declaration, before anything is returned. */
export function emit(documents: ReadonlyArray<Document>): Map<string, JO> {
  const declared = new Map<string, Declared>()
  const names = new Map<Schema.Constraint["ast"], string>()
  const declare = (name: string, schema: Schema.Constraint, document: Document, def: string | undefined) => {
    const other = names.get(schema.ast)
    if (other !== undefined) throw new Error(`${name}: cannot be named: it is the same declaration as ${other}`)
    if (declared.has(name)) throw new Error(`${name}: cannot be named: two files have this name`)
    names.set(schema.ast, name)
    declared.set(name, { document, def })
  }
  for (const document of documents) {
    declare(stem(document.path), document.root, document, undefined)
    for (const [def, schema] of Object.entries(document.defs)) declare(`${stem(document.path)}.${def}`, schema, document, def)
  }

  const [first, ...rest] = [...names.keys()]
  if (first === undefined) return new Map()
  const representations = SchemaRepresentation.toRepresentations([first, ...rest], { referencePolicy: ({ ast }) => names.get(ast) })
  for (const name of declared.keys()) {
    const node = representations.references[name]
    if (node === undefined) throw new Error(`${name}: cannot be emitted: Effect wrote no definition of it`)
    verify(node, name, declared)
  }
  const { definitions } = SchemaRepresentation.toJsonSchemaMultiDocument(representations, { onExcessProperty: "error" })

  const body = (name: string, document: Document) => rewrite(definitions[name] as JO, document, declared) as JO
  return new Map(
    documents.map((document) => {
      const root = stem(document.path)
      const defs = Object.keys(document.defs).map((def) => [def, body(`${root}.${def}`, document)] as const)
      const { title, description, ...rest } = body(root, document)
      return [
        document.path,
        {
          $schema: DRAFT,
          $id: document.id,
          ...(title === undefined ? {} : { title }),
          ...(description === undefined ? {} : { description }),
          ...rest,
          ...(defs.length === 0 ? {} : { $defs: Object.fromEntries(defs) }),
        },
      ]
    }),
  )
}
