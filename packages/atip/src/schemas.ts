/**
 * The library-neutral side of an operation's schemas (D51). A schema of zod or of Effect Schema reaches the package
 * through its `SchemaAdapter`; from there one code path derives the catalog's argument objects (ATIP-0019 5.1) and their
 * domains (ATIP-0020), publishes the output schemas, checks that everything published stays within ATIP-0022 7 rule 17 and
 * the domain profile of ATIP-0020, and decodes an input document for the handler.
 */
import { propertySchema } from "./input.ts";
import { domainProblem, memberNamed, orderedDomain, profilePattern } from "./domain.ts";
import { effectAdapter } from "./effect.ts";
import { walkRefs } from "./fields.ts";
import {
  isJson,
  isJsonObject,
  type Json,
  type JsonObject,
  pointerTokens,
  sameJson,
} from "./json.ts";
import {
  type ArgumentDocument,
  type CliFacts,
  RESERVED,
  SAFE_INTEGER,
  type ValueType,
} from "./operation.ts";
import {
  type DecodeIssue,
  type InputSchema,
  type JsonSchemaForm,
  merge,
  META_KEYS,
  type OutputSchema,
  type SchemaAdapter,
  TAG_KEY,
  type Tag,
} from "./schema-adapter.ts";
import { checkValue } from "./schema-check.ts";
import { zodAdapter } from "./zod.ts";

const ADAPTERS: ReadonlyArray<SchemaAdapter> = [zodAdapter, effectAdapter];

/** The adapter of a schema's library, or `undefined` when no library owns it (a JSON Schema as it stands). */
const adapterOf = (schema: unknown): SchemaAdapter | undefined =>
  ADAPTERS.find((adapter) => adapter.owns(schema));

const ARGUMENT_NAME = /^[a-z][a-z0-9]*([A-Z][a-z0-9]*)*$/;

/** An input schema's library and members; throws for a schema that is no zod object or Effect struct. */
const inputOf = (
  input: InputSchema,
): {
  readonly adapter: SchemaAdapter;
  readonly fields: ReadonlyArray<readonly [string, unknown]>;
} => {
  const adapter = adapterOf(input);
  const fields = adapter?.fields(input);
  if (adapter === undefined || fields === undefined)
    throw new Error("an operation's input is a zod object or an Effect Schema struct");
  return { adapter, fields };
};

/** The argument names of an input schema, in order. */
export const inputNames = (input: InputSchema): ReadonlyArray<string> =>
  inputOf(input).fields.map(([name]) => name);

/** An input document decoded for the handler: its value with the defaults, or the problems. */
export const decodeInput = (
  input: InputSchema,
  document: unknown,
): { readonly value: unknown } | { readonly issues: ReadonlyArray<DecodeIssue> } =>
  inputOf(input).adapter.decode(input, document);

// ---------------------------------------------------------------------------------------------------- publishing

/** Keywords outside the subset every published JSON Schema keeps to (ATIP-0022 7 rule 17). */
const OUTSIDE_SUBSET = [
  "if",
  "then",
  "else",
  "unevaluatedProperties",
  "unevaluatedItems",
  "dependentRequired",
  "dependentSchemas",
  "dependencies",
];

/** Throws when a published JSON Schema uses a keyword outside the subset of ATIP-0022 7 rule 17. */
export const assertPublishable = (schema: Json, where: string): void => {
  walkRefs(schema, (node) => {
    const keyword = OUTSIDE_SUBSET.find((key) => Object.hasOwn(node, key));
    if (keyword !== undefined)
      throw new Error(
        `${where}: its JSON Schema uses ${keyword}, outside the subset a catalog publishes (ATIP-0022 7 rule 17)`,
      );
  });
};

/**
 * An output schema as published: its JSON Schema and the schemas it names, refs rewritten to `#/schemas/<Name>`. A
 * root that is only a reference to a schema it names (an Effect schema with an `identifier`) is that schema, which
 * stays named only when another schema refers to it.
 */
export const outputJson = (
  schema: OutputSchema,
  where: string,
): { readonly root: JsonObject; readonly named: Record<string, JsonObject> } => {
  const adapter = adapterOf(schema);
  const form: JsonSchemaForm =
    adapter === undefined
      ? { root: schema as JsonObject, defs: {} }
      : adapter.jsonSchema(schema, "output");
  const rewrite = (node: JsonObject): JsonObject => {
    const copy = structuredClone(node) as Record<string, Json>;
    walkRefs(copy, (at) => {
      const ref = at["$ref"];
      if (typeof ref === "string" && ref.startsWith("#/$defs/"))
        at["$ref"] = `#/schemas/${ref.slice("#/$defs/".length)}`;
    });
    assertPublishable(copy, where);
    return copy;
  };
  const ref = form.root["$ref"];
  const target =
    typeof ref === "string" && Object.keys(form.root).length === 1 && ref.startsWith("#/$defs/")
      ? ref.slice("#/$defs/".length)
      : undefined;
  const defs = Object.entries(form.defs);
  const referred = (name: string) =>
    defs.some(([, def]) => JSON.stringify(def).includes(JSON.stringify(`#/$defs/${name}`)));
  const root = target === undefined ? form.root : (form.defs[target] ?? form.root);
  const named = defs.filter(([name]) => name !== target || referred(name));
  return {
    root: rewrite(root),
    named: Object.fromEntries(named.map(([name, def]) => [name, rewrite(def)])),
  };
};

// ---------------------------------------------------------------------------------------------------- arguments

/** The keys of an argument's JSON Schema that are no domain keyword. */
const NOT_DOMAIN = new Set([
  "$schema",
  "default",
  "title",
  "description",
  "examples",
  "deprecated",
  "id",
  ...META_KEYS,
]);
/** Whether a key of an argument's JSON Schema is no domain keyword: an annotation, a metadata key or an `x-` member. */
const notDomain = (key: string): boolean => NOT_DOMAIN.has(key) || key.startsWith("x-");

/** `cli` with its default members left out (ATIP-0033 5.2 rule 4). */
const cliWithoutDefaults = (name: string, cli: CliFacts): CliFacts => {
  const upper = name.replace(/[A-Z]/g, (c) => `_${c}`).toUpperCase();
  return Object.fromEntries(
    Object.entries(cli).filter(
      ([key, value]) =>
        value !== undefined &&
        !(["variadic", "commaList", "count"].includes(key) && value === false) &&
        !(key === "valueName" && value === upper),
    ),
  ) as CliFacts;
};

const tagOf = (node: JsonObject | undefined): Tag | undefined => {
  const tag = node?.[TAG_KEY];
  return isJsonObject(tag) ? (tag as unknown as Tag) : undefined;
};

/** The member `name` of a decoded document: `undefined` when it has none or the document did not decode. */
const memberOf = (adapter: SchemaAdapter, object: unknown, name: string, document: object) => {
  const decoded = adapter.decode(object, document);
  return "value" in decoded ? (decoded.value as Record<string, unknown>)[name] : undefined;
};

/** How one argument of an input schema decodes on its own: what a key's fingerprint fills in (ATIP-0043 1 step 1). */
export interface ArgumentDecoding {
  /** Present when decoding a document without the argument gives it a value. */
  readonly schemaDefault?: { readonly value: unknown };
  /** Whether sending `value` as the argument gives the handler that same value. */
  decodesToItself(value: Json): boolean;
}

const decodings = new WeakMap<InputSchema, ReadonlyMap<string, ArgumentDecoding>>();

/** The decoding of the argument `name`, or `undefined` when the input schema has no such member. */
export const argumentDecoding = (
  input: InputSchema,
  name: string,
): ArgumentDecoding | undefined => {
  let known = decodings.get(input);
  if (known === undefined) {
    const { adapter, fields } = inputOf(input);
    known = new Map(
      fields.map(([member, field]) => {
        const object = adapter.objectOf(member, field);
        const value = memberOf(adapter, object, member, {});
        const decoding: ArgumentDecoding = {
          ...(value === undefined ? {} : { schemaDefault: { value } }),
          decodesToItself: (sent) => {
            if (!isJson(sent)) return false;
            const got = memberOf(adapter, object, member, { [member]: sent });
            return isJson(got) && sameJson(got, sent);
          },
        };
        return [member, decoding];
      }),
    );
    decodings.set(input, known);
  }
  return known.get(name);
};

/**
 * The keys of a member's JSON Schema that restrict nothing and that a domain leaves out: annotations but `title` and
 * `description`, metadata keys and `x-` members (ATIP-0020 2 keeps `$comment` and `format`).
 */
const droppedInside = (key: string): boolean =>
  key === "readOnly" ||
  key === "writeOnly" ||
  (notDomain(key) && key !== "title" && key !== "description");

/** Keywords that hold one schema, and a member segment each; a list or a map of schemas holds one per entry. */
const ONE_SCHEMA: Readonly<Record<string, string>> = {
  items: "[]",
  additionalProperties: "[member]",
  propertyNames: "[key]",
};
const SCHEMA_LISTS = new Set(["allOf", "anyOf", "oneOf", "prefixItems"]);
const SCHEMA_MAPS = new Set(["properties", "patternProperties"]);

/** Whether a schema of a map's keys says only that they are strings, which every key is. */
const restrictsNoKey = (keys: Json | undefined): boolean =>
  isJsonObject(keys) &&
  keys["type"] === "string" &&
  Object.keys(keys).every((key) => ["type", "title", "description"].includes(key));

/**
 * The domain a member's JSON Schema states, at every depth: each `$ref` replaced by its definition (a domain holds no
 * reference, ATIP-0020 2) and what restricts nothing left out. Every other keyword stays, for `domainProblem` to judge.
 * Throws on a reference that cannot be replaced: a recursive schema's.
 */
const inlined = (
  node: JsonObject,
  defs: Readonly<Record<string, JsonObject>>,
  open: ReadonlySet<string>,
  member: string,
  refuse: (member: string, why: string) => never,
): Record<string, Json> => {
  const inside = (child: Json, segment: string): Json =>
    isJsonObject(child) ? inlined(child, defs, open, member + segment, refuse) : child;
  const out: Record<string, Json> = {};
  for (const [key, value] of Object.entries(node)) {
    if (key === "$ref" || droppedInside(key)) continue;
    const segment = ONE_SCHEMA[key];
    if (segment !== undefined) out[key] = inside(value, segment);
    else if (SCHEMA_LISTS.has(key) && Array.isArray(value))
      out[key] = value.map((child: Json) => inside(child, ""));
    else if (SCHEMA_MAPS.has(key) && isJsonObject(value))
      out[key] = Object.fromEntries(
        Object.entries(value).map(([name, child]) => [name, inside(child, `.${name}`)]),
      );
    else out[key] = value;
  }
  if (restrictsNoKey(out["propertyNames"])) delete out["propertyNames"];
  const ref = node["$ref"];
  if (typeof ref !== "string") return out;
  const name = ref.startsWith("#/$defs/") ? pointerTokens(ref.slice(1))[1] : undefined;
  const def = name === undefined ? undefined : defs[name];
  if (name === undefined || def === undefined || open.has(name))
    return refuse(member, "it is a recursive schema, whose reference cannot be replaced");
  const target = inlined(def, defs, new Set(open).add(name), member, refuse);
  // what the reference's own place says about the value wins over the definition; a second restriction applies too
  for (const key of ["title", "description", "$comment"])
    if (out[key] !== undefined) delete target[key];
  return (
    merge(target, out) ??
    refuse(
      member,
      "its schema restricts a reference again, and a domain has no allOf (ATIP-0020 2)",
    )
  );
};

/**
 * The argument object one member of an input schema derives under `name` (ATIP-0019 5.1), whatever its library: the value
 * type and domain from the member's JSON Schema, `required` and `default` from decoding a document without it, `help`
 * and the CLI facts from its metadata. Throws, naming the argument, on what the catalog cannot say.
 */
const deriveArgument = (
  adapter: SchemaAdapter,
  where: string,
  name: string,
  field: unknown,
  property: JsonObject,
  defs: Readonly<Record<string, JsonObject>>,
  meta: Readonly<Record<string, unknown>>,
): ArgumentDocument => {
  if (!ARGUMENT_NAME.test(name) || name.endsWith("Id"))
    throw new Error(
      `${where}: an argument name is lower camelCase and does not end in Id (ATIP-0018 1.4)`,
    );
  if (["json", "input", "help", "version"].includes(name))
    throw new Error(`${where}: the name is reserved for a CLI flag (ATIP-0019 4.3)`);
  const object = adapter.objectOf(name, field);
  const tag = tagOf(meta as JsonObject);
  // required and the default: what decoding a document without the argument gives, twice, so a default computed at
  // each decoding shows itself
  const empty = adapter.decode(object, {});
  let optional = false;
  let hasDefault = false;
  let defaultValue: unknown;
  if ("value" in empty) {
    defaultValue = (empty.value as Record<string, unknown>)[name];
    if (defaultValue === undefined) optional = true;
    else hasDefault = true;
  }
  if (
    hasDefault &&
    isJson(defaultValue) &&
    !sameJson(memberOf(adapter, object, name, {}), defaultValue)
  )
    throw new Error(
      `${where}: its default differs from one decoding to the next; a catalog states one default, so make the argument optional and say what the handler uses in defaultNote`,
    );
  let valueType: ValueType;
  let possibleValues: ReadonlyArray<string> | undefined;
  let repeatable = false;
  let domain: Record<string, Json> = {};
  // a hand-written domain stands as written; every other argument's schema is read for what its JSON Schema does not say
  const written = tag?.kind === "json" ? tag.domain : undefined;
  if (written === undefined) {
    const refusal = adapter.unpublished(field);
    if (refusal !== undefined)
      throw new Error(`${where}: ${memberNamed(refusal.member)}${refusal.reason}`);
  }
  if (tag?.kind === "json") {
    valueType = "json";
    if (written !== undefined) domain = { ...written };
    else {
      domain = inlined(property, defs, new Set(), "", (member, why) => {
        const any = adapter.library === "zod" ? "z.unknown()" : "Schema.Unknown";
        throw new Error(
          `${where}: ${memberNamed(member)}${why}; hand-write a domain, or use ${any} for any JSON`,
        );
      });
      // the argument's own description is its help
      delete domain["description"];
    }
  } else {
    let element: JsonObject = property;
    if (element["type"] === "array" && isJsonObject(element["items"])) {
      // a repeatable argument restricts each value; a restriction of the list (minItems, uniqueItems) has no domain
      const listKeyword = Object.keys(element).find(
        (key) => key !== "type" && key !== "items" && !notDomain(key),
      );
      if (listKeyword !== undefined)
        throw new Error(
          `${where}: ${listKeyword} restricts the list of a repeatable argument, which no domain states (ATIP-0020 2); make it a validator`,
        );
      repeatable = true;
      element = element["items"];
    }
    const elementTag = tagOf(element) ?? tag;
    const json: Record<string, Json> = Object.fromEntries(
      Object.entries(element).filter(([key]) => !notDomain(key)),
    );
    const type = json["type"];
    delete json["type"];
    if (Array.isArray(json["enum"]) && type === "string") {
      valueType = "enum";
      possibleValues = json["enum"] as ReadonlyArray<string>;
      delete json["enum"];
    } else if (type === "boolean" || type === "number" || type === "string")
      valueType = elementTag?.kind === "path" ? "path" : type;
    else if (type === "integer") {
      valueType = "integer";
      if (json["minimum"] === -SAFE_INTEGER) delete json["minimum"];
      if (json["maximum"] === SAFE_INTEGER) delete json["maximum"];
    } else
      throw new Error(
        `${where}: its JSON Schema ${JSON.stringify(element)} is no argument value type (ATIP-0019 1.1); a union is no argument (in Effect Schema, Schema.optional and Schema.Number are unions: use Schema.optionalKey and Schema.Finite), and JSON is a jsonArgument`,
      );
    domain = json;
  }
  const problem = domainProblem(valueType, domain);
  if (problem !== undefined) throw new Error(`${where}: ${problem}`);
  if (hasDefault) {
    // the default is checked as a caller's value is: against the argument's property in Input (ATIP-0019 3.1)
    const inputProperty = propertySchema({
      name,
      ...(valueType === "string" ? {} : { valueType }),
      ...(possibleValues === undefined ? {} : { possibleValues }),
      ...(repeatable ? { repeatable: true as const } : {}),
      ...(Object.keys(domain).length > 0 ? { domain } : {}),
    });
    const why = isJson(defaultValue) ? checkValue(defaultValue, inputProperty) : "is no JSON value";
    if (why !== undefined)
      throw new Error(
        `${where}: its default ${isJson(defaultValue) ? JSON.stringify(defaultValue) : String(defaultValue)} ${why}; a default is a value a caller could send, so declare it on the wire type (before any transformation), or make the argument optional and say what the handler uses in defaultNote`,
      );
  }
  const cli = isJsonObject(meta["cli"]) ? (meta["cli"] as CliFacts) : undefined;
  const help = meta["description"];
  if (typeof help !== "string" || help === "")
    throw new Error(`${where}: give it a description (help, ATIP-0019 5.1)`);
  if (cli?.count === true) {
    if (valueType !== "integer" || repeatable)
      throw new Error(`${where}: cli.count is for one integer`);
    if (hasDefault && defaultValue === 0) hasDefault = false;
    optional = true;
  }
  if (valueType === "boolean") {
    if (hasDefault && defaultValue !== false)
      throw new Error(`${where}: a boolean defaults to false (ATIP-0019 1.1)`);
    hasDefault = false;
    optional = true;
  }
  const defaultNote = meta["defaultNote"];
  return {
    name,
    ...(valueType === "string" ? {} : { valueType }),
    ...(possibleValues === undefined ? {} : { possibleValues }),
    ...(optional || hasDefault ? {} : { required: true as const }),
    ...(repeatable ? { repeatable: true as const } : {}),
    ...(hasDefault ? { default: defaultValue as Json } : {}),
    ...(typeof defaultNote === "string" ? { defaultNote } : {}),
    ...(Object.keys(domain).length > 0 ? { domain: orderedDomain(valueType, domain) } : {}),
    help,
    ...(cli === undefined ? {} : { cli: cliWithoutDefaults(name, cli) }),
  };
};

/** One entry of an operation's `arguments`: a reserved or shared argument by name, or its own argument object. */
export type ArgumentEntry = string | ArgumentDocument;

/** The entries of an input schema: a reserved or shared argument by name, any other member as its argument object. */
export const argumentEntries = (
  input: InputSchema,
  operation: string,
): {
  readonly entries: ReadonlyArray<ArgumentEntry>;
  readonly shared: ReadonlyArray<ArgumentDocument>;
} => {
  const { adapter, fields } = inputOf(input);
  const entries: Array<ArgumentEntry> = [];
  const shared: Array<ArgumentDocument> = [];
  for (const [name, field] of fields) {
    const where = `${operation}: argument ${name}`;
    const { root, defs } = adapter.jsonSchema(adapter.objectOf(name, field), "argument");
    for (const schema of [root, ...Object.values(defs)])
      walkRefs(schema, (node) => {
        if (typeof node["pattern"] === "string") node["pattern"] = profilePattern(node["pattern"]);
      });
    const properties = root["properties"];
    const property =
      isJsonObject(properties) && isJsonObject(properties[name]) ? properties[name] : {};
    // metadata: what the JSON Schema carries, then what the library keeps beside it
    const meta: Record<string, unknown> = { ...adapter.metadata(field) };
    for (const key of META_KEYS) if (property[key] !== undefined) meta[key] = property[key];
    const tag = tagOf(meta as JsonObject);
    if (tag?.kind === "reserved" || tag?.kind === "shared") {
      if (tag.name !== name)
        throw new Error(`${where}: the ${tag.kind} argument ${tag.name} keeps its name`);
      entries.push(name);
      // a reserved argument in its fixed shape is named, never derived: it has no help of its own (ATIP-0019 3.1)
      if (tag.kind === "shared")
        shared.push(deriveArgument(adapter, where, name, field, property, defs, meta));
      continue;
    }
    const document = deriveArgument(adapter, where, name, field, property, defs, meta);
    const fixed = RESERVED[name];
    if (fixed !== undefined && (document.valueType ?? "string") !== fixed.valueType)
      throw new Error(
        `${where}: the reserved argument keeps its value type ${fixed.valueType} (ATIP-0019 4.1)`,
      );
    entries.push(document);
  }
  return { entries, shared };
};
