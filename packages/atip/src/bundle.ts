/**
 * The contract's own schemas inside a derived OpenAPI document (ATIP-0052 1.1 item 5, ATIP-0004 2.5.1).
 *
 * The operations `schema` and `skills.get` answer with schemas of the contract: `$ref`s to a published `$id`
 * (`https://atip.chorok.dev/2/catalog.schema.json#/$defs/data`). A generic OpenAPI tool cannot resolve those, and could not
 * type them if it did: the hosted schemas are the contract a validator uses, written in the whole of JSON Schema 2020-12
 * (`patternProperties`, `not`, `propertyNames`, `type` arrays, conditional branches of `allOf`). So the derived document
 * carries a copy of what it names: each schema of the contract it reaches becomes the component `atip.<file>.<def>`
 * (`atip.<file>` for a whole file), with the typed profile of ATIP-0052 1.1 item 5 applied. The hosted schemas themselves are
 * not touched, and a tool's own schemas are copied as they are. The Rust crate does the same (`crates/atip/src/bundle.rs`);
 * the two derive one document.
 */
// git ignores ./contract-schemas.ts: `bun run generate` in this directory writes it from the wire declarations
import { CONTRACT_SCHEMAS } from "./contract-schemas.ts";
import { walkRefs } from "./fields.ts";
import { isJsonObject, type Json } from "./json.ts";

/** The base of every `$id` of the contract's schemas. */
const ID_BASE = "https://atip.chorok.dev/2/";

/** Where the components of a derived document are referred to from. */
export const COMPONENTS = "#/components/schemas/";

/** A schema of the contract: a whole file of `schema/` (by its stem), or one entry of its `$defs`. */
export type ContractRef = { readonly stem: string; readonly def: string | undefined };

/** The schemas of the contract a document names, by component name. */
export type Wanted = Map<string, ContractRef>;

/** The name of a reference's component: `atip.<file>.<def>`, `atip.<file>` for a whole file. The one naming function. */
export const componentName = (ref: ContractRef): string =>
  ref.def === undefined ? `atip.${ref.stem}` : `atip.${ref.stem}.${ref.def}`;

/** `/$defs/<name>` of `stem`, the name of letters and digits. */
const defOf = (stem: string, fragment: string): ContractRef | undefined => {
  const def = /^\/\$defs\/([A-Za-z0-9]+)$/.exec(fragment)?.[1];
  return def === undefined ? undefined : { stem, def };
};

/** The schema a `$ref` names by the published `$id`: `https://atip.chorok.dev/2/<stem>.schema.json` with an optional `#/$defs/<name>`. */
export const publishedRef = (reference: string): ContractRef | undefined => {
  if (!reference.startsWith(ID_BASE)) return undefined;
  const rest = reference.slice(ID_BASE.length);
  const hash = rest.indexOf("#");
  const file = hash < 0 ? rest : rest.slice(0, hash);
  if (!file.endsWith(".schema.json")) return undefined;
  const stem = file.slice(0, -".schema.json".length);
  if (!Object.hasOwn(CONTRACT_SCHEMAS, stem)) return undefined;
  return hash < 0 ? { stem, def: undefined } : defOf(stem, rest.slice(hash + 1));
};

/** The schema a `$ref` inside the file `home` names: `#` (the file), `#/$defs/<name>`, or a published `$id`. */
const withinRef = (reference: string, home: string): ContractRef | undefined => {
  if (!reference.startsWith("#")) return publishedRef(reference);
  return reference === "#" ? { stem: home, def: undefined } : defOf(home, reference.slice(1));
};

/** Every `$ref` of `schema` (in schema positions) that names a published `$id` rewritten in place to its component, and the schemas it named added to `wanted`. */
export const rewriteContractRefs = (schema: Json, wanted: Wanted): void => {
  walkRefs(schema, (node) => {
    const reference = node["$ref"];
    if (typeof reference !== "string") return;
    const found = publishedRef(reference);
    if (found === undefined) return;
    node["$ref"] = `${COMPONENTS}${componentName(found)}`;
    wanted.set(componentName(found), found);
  });
};

const SCHEMA_KEYWORDS = [
  "items",
  "additionalProperties",
  "contains",
  "propertyNames",
  "not",
  "if",
  "then",
  "else",
  "unevaluatedProperties",
  "unevaluatedItems",
  "contentSchema",
];
const LIST_KEYWORDS = ["allOf", "anyOf", "oneOf", "prefixItems"];
const MAP_KEYWORDS = ["properties", "patternProperties", "$defs", "dependentSchemas"];

/** The keywords that say what shape a branch of an `allOf` has: a branch with none of them only constrains. */
const SHAPE_KEYWORDS = [
  "properties",
  "$ref",
  "type",
  "items",
  "enum",
  "const",
  "additionalProperties",
];

/**
 * `node` as the typed profile of ATIP-0052 1.1 item 5 has it, in place, in a schema of the file `home`; the schemas its
 * references name are added to `found`:
 *
 * - a `$ref` names the component of what it refers to;
 * - `not` and `propertyNames` are dropped, and `additionalProperties: false` and `patternProperties` (the `x-` members
 *   of a closed object) become `additionalProperties: true`: the component is open, as a caller reads the schema;
 * - a `type` array of several types becomes a `oneOf` of one schema per type;
 * - a branch of an `allOf` that only constrains (it has none of `properties`, `$ref`, `type`, `items`, `enum`, `const`,
 *   `additionalProperties`) is dropped.
 */
const typed = (node: unknown, home: string, found: Wanted): void => {
  if (!isJsonObject(node)) return;
  const object = node as Record<string, Json>;
  delete object["not"];
  delete object["propertyNames"];
  const closed = object["additionalProperties"] === false;
  if (Object.hasOwn(object, "patternProperties") || closed) {
    delete object["patternProperties"];
    object["additionalProperties"] = true;
  }
  const reference = object["$ref"];
  if (typeof reference === "string") {
    const target = withinRef(reference, home);
    if (target !== undefined) {
      object["$ref"] = `${COMPONENTS}${componentName(target)}`;
      found.set(componentName(target), target);
    }
  }
  for (const key of SCHEMA_KEYWORDS) typed(object[key], home, found);
  for (const key of LIST_KEYWORDS) {
    const children = object[key];
    if (Array.isArray(children)) for (const child of children) typed(child, home, found);
  }
  for (const key of MAP_KEYWORDS) {
    const children = object[key];
    if (isJsonObject(children))
      for (const child of Object.values(children)) typed(child, home, found);
  }
  const kinds = object["type"];
  if (Array.isArray(kinds) && kinds.filter((kind) => kind !== "null").length > 1) {
    delete object["type"];
    object["oneOf"] = kinds.map((kind) => ({ type: kind }));
  }
  const branches = object["allOf"];
  if (Array.isArray(branches)) {
    const kept = branches.filter(
      (branch) => isJsonObject(branch) && SHAPE_KEYWORDS.some((key) => Object.hasOwn(branch, key)),
    );
    if (kept.length === 0) delete object["allOf"];
    else object["allOf"] = kept;
  }
};

/** A copy of the schema as the file holds it, without the `$id`, `$schema` and `$defs` of a whole file; `undefined` when the file has no such entry. */
const contractSchema = (ref: ContractRef): Json | undefined => {
  const file = CONTRACT_SCHEMAS[ref.stem];
  if (file === undefined) return undefined;
  if (ref.def !== undefined) {
    const defs = file["$defs"];
    const def = isJsonObject(defs) ? defs[ref.def] : undefined;
    return def === undefined ? undefined : structuredClone(def);
  }
  const { $id: _id, $schema: _schema, $defs: _defs, ...whole } = file;
  return structuredClone(whole);
};

/**
 * The components of the schemas `wanted` and of every schema of the contract they refer to, by component name in name
 * order: the typed copies of the contract's schemas.
 */
export const contractComponents = (wanted: Wanted): Record<string, Json> => {
  const out: Record<string, Json> = {};
  const todo = [...wanted.values()];
  for (let next = todo.pop(); next !== undefined; next = todo.pop()) {
    const name = componentName(next);
    if (Object.hasOwn(out, name)) continue;
    const schema = contractSchema(next);
    if (schema === undefined) continue;
    const found: Wanted = new Map();
    typed(schema, next.stem, found);
    todo.push(...found.values());
    out[name] = schema;
  }
  return Object.fromEntries(
    Object.entries(out).toSorted(([a], [b]) => (a < b ? -1 : a > b ? 1 : 0)),
  );
};

/** Members whose values are data, not schemas: a `$ref` in them is a value and stays as it is. */
const DATA_MEMBERS: Record<string, true> = {
  example: true,
  examples: true,
  default: true,
  enum: true,
  const: true,
};

/** Members whose values are maps of name to schema: a member named `default` there is a schema, not data. */
const NAMED_SCHEMAS: Record<string, true> = {
  properties: true,
  patternProperties: true,
  $defs: true,
  schemas: true,
  dependentSchemas: true,
};

/** Every `$ref` anywhere in `value` (outside data members) that names a published `$id`, rewritten in place, its schema added to `wanted`. */
const rewriteEverywhere = (value: Json, wanted: Wanted, named = false): void => {
  if (Array.isArray(value)) {
    for (const member of value) rewriteEverywhere(member, wanted);
    return;
  }
  if (!isJsonObject(value)) return;
  const node = value as Record<string, Json>;
  const reference = node["$ref"];
  const found = typeof reference === "string" && !named ? publishedRef(reference) : undefined;
  if (found !== undefined) {
    node["$ref"] = `${COMPONENTS}${componentName(found)}`;
    wanted.set(componentName(found), found);
  }
  for (const [key, member] of Object.entries(node))
    if (named || !Object.hasOwn(DATA_MEMBERS, key))
      rewriteEverywhere(member, wanted, !named && Object.hasOwn(NAMED_SCHEMAS, key));
};

/** The title, so the name a generator gives, of the arm that reads a selector value no arm names. */
const UNKNOWN = "Unknown";

/** The member of a union that selects its arm (ATIP-0052 1.1 item 5, unions). */
export type Selector = {
  /** The member every arm declares as a string `const` or `enum`. */
  readonly member: string;
  /** The values each arm names, in the order of the arms. */
  readonly values: ReadonlyArray<ReadonlyArray<string>>;
  /** The arm that does not require the member (a report has no `kind`), if there is one. */
  readonly optional: number | undefined;
};

/** Compares strings by UTF-16 code units, the order of `<`; the Rust crate compares `encode_utf16` the same way. */
const byCodeUnit = (a: string, b: string): number => (a < b ? -1 : a > b ? 1 : 0);

/** The strings a property schema allows by a string `const` or a non-empty `enum` of strings; `undefined` for any other schema. */
const valuesOf = (schema: unknown): ReadonlyArray<string> | undefined => {
  if (!isJsonObject(schema)) return undefined;
  if (Object.hasOwn(schema, "const"))
    return typeof schema["const"] === "string" ? [schema["const"]] : undefined;
  const list = schema["enum"];
  return Array.isArray(list) && list.length > 0 && list.every((item) => typeof item === "string")
    ? (list as ReadonlyArray<string>)
    : undefined;
};

/**
 * The selector of a union of `arms`, when it has one: two or more arms (a `$ref` to a component other than `home`, the
 * one that holds the union, or inline), each an object, that all declare one member as strings, no string for two arms,
 * and of which at most one does not require it. The member that sorts first is the selector when several qualify.
 */
export const selectorOf = (
  arms: ReadonlyArray<Json>,
  components: Readonly<Record<string, Json>>,
  home?: string,
): Selector | undefined => {
  if (arms.length < 2) return undefined;
  const schemas: Array<Record<string, Json>> = [];
  for (const arm of arms) {
    if (!isJsonObject(arm)) return undefined;
    const reference = arm["$ref"];
    let schema: Json | undefined = arm;
    if (reference !== undefined) {
      if (typeof reference !== "string" || !reference.startsWith(COMPONENTS)) return undefined;
      const name = reference.slice(COMPONENTS.length);
      schema = name !== home && Object.hasOwn(components, name) ? components[name] : undefined;
    }
    if (!isJsonObject(schema) || schema["type"] !== "object") return undefined;
    schemas.push(schema as Record<string, Json>);
  }
  const first = (schemas[0] as Record<string, Json>)["properties"];
  if (!isJsonObject(first)) return undefined;
  for (const member of Object.keys(first).toSorted(byCodeUnit)) {
    const values: Array<ReadonlyArray<string>> = [];
    for (const schema of schemas) {
      const properties = schema["properties"];
      const own = isJsonObject(properties) ? valuesOf(properties[member]) : undefined;
      if (own === undefined) break;
      values.push(own);
    }
    if (values.length !== schemas.length) continue;
    const flat = values.flat();
    if (new Set(flat).size !== flat.length) continue;
    const missing = schemas.flatMap((schema, index) => {
      const required = schema["required"];
      return Array.isArray(required) && required.includes(member) ? [] : [index];
    });
    if (missing.length > 1) continue;
    return { member, values, optional: missing[0] };
  }
  return undefined;
};

/** A reference token of a JSON pointer written in a URI fragment: `~` and `/` escaped (RFC 6901 3), every byte a fragment does not hold as it is percent-encoded (RFC 6901 6). */
const token = (name: string): string => {
  let out = "";
  for (const byte of new TextEncoder().encode(name)) {
    const char = String.fromCharCode(byte);
    if (char === "~") out += "~0";
    else if (char === "/") out += "~1";
    else if (/^[A-Za-z0-9\-._$&'()*+,;=:@]$/.test(char)) out += char;
    else out += `%${byte.toString(16).toUpperCase().padStart(2, "0")}`;
  }
  return out;
};

/** `value` as a regular expression (ECMA-262) that matches that string and no other. */
const exactly = (value: string): string => value.replace(/[\\^$.*+?()[\]{}|]/g, "\\$&");

/** The `oneOf` `node`, at `pointer`, marked with its discriminator. */
const mark = (node: Record<string, Json>, selector: Selector, pointer: string): void => {
  const arms = node["oneOf"] as Array<Record<string, Json>>;
  const target = (index: number, arm: Record<string, Json>): string =>
    typeof arm["$ref"] === "string" ? arm["$ref"] : `${pointer}/oneOf/${index}`;
  const mapping: Record<string, Json> = {};
  arms.forEach((arm, index) => {
    for (const value of selector.values[index] as ReadonlyArray<string>)
      mapping[value] = target(index, arm);
  });
  let defaultMapping: string;
  if (selector.optional !== undefined)
    defaultMapping = target(selector.optional, arms[selector.optional] as Record<string, Json>);
  else {
    const named = selector.values.flat().map(exactly).join("|");
    arms.push({
      title: UNKNOWN,
      type: "object",
      required: [selector.member],
      properties: { [selector.member]: { type: "string", pattern: `^(?!(?:${named})$)` } },
      additionalProperties: true,
    });
    defaultMapping = `${pointer}/oneOf/${arms.length - 1}`;
  }
  node["discriminator"] = { propertyName: selector.member, mapping, defaultMapping };
};

/** Every selector union of the schema `node` of the component `home`, at `pointer`, marked, and of the schemas inside it. */
const markIn = (
  node: Json,
  pointer: string,
  components: Record<string, Json>,
  home: string,
): void => {
  if (!isJsonObject(node)) return;
  const object = node as Record<string, Json>;
  const arms = object["oneOf"];
  if (Array.isArray(arms) && !Object.hasOwn(object, "discriminator")) {
    const found = selectorOf(arms, components, home);
    if (found !== undefined) mark(object, found, pointer);
  }
  for (const key of SCHEMA_KEYWORDS)
    if (Object.hasOwn(object, key))
      markIn(object[key] as Json, `${pointer}/${token(key)}`, components, home);
  for (const key of LIST_KEYWORDS) {
    const children = object[key];
    if (Array.isArray(children))
      children.forEach((child, index) =>
        markIn(child, `${pointer}/${key}/${index}`, components, home),
      );
  }
  for (const key of MAP_KEYWORDS) {
    const children = object[key];
    if (isJsonObject(children))
      for (const [name, child] of Object.entries(children))
        markIn(child, `${pointer}/${key}/${token(name)}`, components, home);
  }
};

/**
 * The derived document's selector unions marked for a generator (ATIP-0052 1.1 item 5, unions), in place: a `oneOf` in a
 * component whose arms all declare one member as a string `const` or `enum` (its selector) gets a `discriminator`. Each
 * string maps to the arm that names it. The arm that does not require the selector (a report has no `kind`) is the
 * `defaultMapping`; with none, a last arm `Unknown` is, which requires the selector and allows only a string no arm names,
 * so that the arms stay mutually exclusive for a validator that ignores `discriminator`. No arm and no component is
 * changed. It only loosens: every document the schema admits is still admitted, by the one arm that admitted it. Applying
 * it again changes nothing. A selector that is not a string (`ok`) gives no discriminator: a tag is a string. Enums stay
 * closed and typed: reading an unknown enum value is the generated client's option.
 */
export const markUnions = (document: Record<string, Json>): void => {
  const components = isJsonObject(document["components"])
    ? (document["components"] as Record<string, Json>)["schemas"]
    : undefined;
  if (!isJsonObject(components)) return;
  const schemas = components as Record<string, Json>;
  for (const name of Object.keys(schemas).toSorted(byCodeUnit))
    markIn(schemas[name] as Json, `${COMPONENTS}${token(name)}`, schemas, name);
};

/**
 * An OpenAPI document a tool writes itself, with the contract's schemas carried as the derivation carries them: a copy of
 * `document` in which every `$ref` to a published `$id` (in `components.schemas`, in an inline schema under `paths`,
 * anywhere) names the component `atip.<file>.<def>`, and those components, in the typed profile, added to
 * `components.schemas` (ATIP-0052 1.1 item 5), and its selector unions marked as the derivation has them (`markUnions`).
 * `document` itself is not changed. A document that already has a component whose name begins `atip.` is refused, since
 * those names are the contract's.
 */
export const bundleContract = <D extends Record<string, unknown>>(document: D): D => {
  const copy = structuredClone(document) as Record<string, Json>;
  const components = isJsonObject(copy["components"])
    ? (copy["components"] as Record<string, Json>)
    : {};
  const schemas = isJsonObject(components["schemas"])
    ? (components["schemas"] as Record<string, Json>)
    : {};
  const taken = Object.keys(schemas).find((name) => name.startsWith("atip."));
  if (taken !== undefined)
    throw new Error(
      `components.schemas.${taken}: a component name beginning "atip." is the contract's (ATIP-0052 1.1 item 5)`,
    );
  const wanted: Wanted = new Map();
  rewriteEverywhere(copy as Json, wanted);
  if (wanted.size > 0) {
    Object.assign(schemas, contractComponents(wanted));
    components["schemas"] = schemas;
    copy["components"] = components;
  }
  markUnions(copy);
  return copy as D;
};
