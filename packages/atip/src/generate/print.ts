/**
 * JSON Schema (2020-12, as the served documents use it, ATIP-0052 1.1) as TypeScript type text: what goes over the wire.
 * A constraint a type cannot state, such as `pattern`, is left to the server. An unconstrained schema is `Json`; a shape
 * the printer does not know is refused, never printed as `Json`.
 *
 * The members of an object, the arms of a union and the parts of an intersection are printed in text order, so the order
 * of the declarations they came from changes nothing.
 */
import { isJsonObject, type Json, type JsonObject } from "../json.ts";

/** A printed type. */
export interface Printed {
  readonly text: string;
  /** What `text` is at the top: 0 a union, 1 an intersection, 2 what never needs parentheses. */
  readonly level: 0 | 1 | 2;
  /** Whether `text` names the type `Json`. */
  readonly json: boolean;
  /** The members of an object type, for a declaration that puts each on its own line. */
  readonly members?: ReadonlyArray<string>;
  /** The arms of a union, likewise. */
  readonly arms?: ReadonlyArray<string>;
}

/** A schema the printer has no type for; the message says which part of it. */
export class Unprintable extends Error {}

/** The type text of a `$ref`: the name of what it refers to. It throws when the reference leads nowhere. */
export type Resolve = (reference: string) => string;

/** Keywords under which a schema means something the printer does not read. */
const REFUSED = ["$dynamicRef", "$recursiveRef", "additionalItems", "nullable"];

/** Keywords that leave a schema open to every value a type can tell apart: annotations, and constraints on a value. */
const UNCONSTRAINING: Readonly<Record<string, true>> = {
  $anchor: true,
  $comment: true,
  $defs: true,
  $id: true,
  $schema: true,
  contains: true,
  contentEncoding: true,
  contentMediaType: true,
  contentSchema: true,
  default: true,
  definitions: true,
  dependentRequired: true,
  dependentSchemas: true,
  deprecated: true,
  description: true,
  discriminator: true,
  else: true,
  example: true,
  examples: true,
  exclusiveMaximum: true,
  exclusiveMinimum: true,
  externalDocs: true,
  format: true,
  if: true,
  maxContains: true,
  maxItems: true,
  maxLength: true,
  maxProperties: true,
  maximum: true,
  minContains: true,
  minItems: true,
  minLength: true,
  minProperties: true,
  minimum: true,
  multipleOf: true,
  not: true,
  pattern: true,
  propertyNames: true,
  readOnly: true,
  required: true,
  then: true,
  title: true,
  unevaluatedItems: true,
  unevaluatedProperties: true,
  uniqueItems: true,
  writeOnly: true,
  xml: true,
  allOf: true,
  anyOf: true,
  oneOf: true,
};

const atom = (text: string, json = false): Printed => ({ text, level: 2, json });
const JSON_TYPE = atom("Json", true);
const NEVER = atom("never");

const byText = (a: string, b: string): number => (a < b ? -1 : a > b ? 1 : 0);

/** `printed` where the text around it binds as tightly as `level`. */
const wrap = (printed: Printed, level: 1 | 2): string =>
  printed.level < level ? `(${printed.text})` : printed.text;

/** The union of `parts`: `Json` takes in every other, `never` adds nothing. */
const union = (parts: ReadonlyArray<Printed>): Printed => {
  const arms = new Set<string>();
  let json = false;
  let only: Printed = NEVER;
  for (const part of parts) {
    if (part.text === "Json") return JSON_TYPE;
    if (part.text === "never") continue;
    for (const arm of part.arms ?? [part.text]) arms.add(arm);
    json ||= part.json;
    only = part;
  }
  if (arms.size <= 1) return only;
  const sorted = [...arms].sort(byText);
  return { text: sorted.join(" | "), level: 0, json, arms: sorted };
};

/** The intersection of `parts`: `Json` adds nothing to another, `never` takes all. */
const intersection = (parts: ReadonlyArray<Printed>): Printed => {
  const kept = new Map<string, Printed>();
  for (const part of parts) {
    if (part.text === "never") return NEVER;
    if (part.text !== "Json") kept.set(part.text, part);
  }
  const [first = JSON_TYPE, ...rest] = [...kept.values()];
  if (rest.length === 0) return first;
  return {
    text: [first, ...rest]
      .map((part) => wrap(part, 1))
      .sort(byText)
      .join(" & "),
    level: 1,
    json: [first, ...rest].some((part) => part.json),
  };
};

const propertyKey = (name: string): string =>
  /^[A-Za-z_$][A-Za-z0-9_$]*$/.test(name) ? name : JSON.stringify(name);

/** An object type of `members`; with none, the object that has no member. */
const object = (members: ReadonlyArray<string>, json: boolean): Printed =>
  members.length === 0
    ? atom("{ readonly [key: string]: never }")
    : { text: `{ ${members.join("; ")} }`, level: 2, json, members };

/** A value of `const` or `enum` as its literal type. */
const literal = (value: Json): Printed => {
  if (Array.isArray(value))
    return atom(`readonly [${value.map((item) => literal(item).text).join(", ")}]`);
  if (!isJsonObject(value)) return atom(JSON.stringify(value));
  return object(
    Object.keys(value)
      .sort(byText)
      .map((name) => `readonly ${propertyKey(name)}: ${literal(value[name] as Json).text}`),
    false,
  );
};

/** The keyword's value as a list; `undefined` when the schema lacks the keyword. */
const list = (schema: JsonObject, keyword: string): ReadonlyArray<Json> | undefined => {
  const value = schema[keyword];
  if (value === undefined) return undefined;
  if (!Array.isArray(value)) throw new Unprintable(`${keyword} that is no array`);
  return value;
};

/** The keyword's value as a map of names to schemas; empty when the schema lacks the keyword. */
const map = (schema: JsonObject, keyword: string): JsonObject => {
  const value = schema[keyword];
  if (value === undefined) return {};
  if (!isJsonObject(value)) throw new Unprintable(`${keyword} that is no object`);
  return value;
};

const objectType = (schema: JsonObject, resolve: Resolve): Printed => {
  const properties = map(schema, "properties");
  const required = new Set(list(schema, "required") as ReadonlyArray<string> | undefined);
  const extra = schema["additionalProperties"];
  const matched = Object.entries(map(schema, "patternProperties")).map(([pattern, value]) => ({
    pattern,
    type: printSchema(value, resolve),
  }));
  const additional =
    extra === false
      ? NEVER
      : extra === undefined || extra === true
        ? JSON_TYPE
        : printSchema(extra, resolve);
  const fields = [...new Set([...Object.keys(properties), ...required])]
    .sort(byText)
    .map((name) => ({
      name,
      type: Object.hasOwn(properties, name)
        ? printSchema(properties[name] as Json, resolve)
        : additional,
    }));
  const members = fields.map(
    ({ name, type }) =>
      `readonly ${propertyKey(name)}${required.has(name) ? "" : "?"}: ${type.text}`,
  );
  let json = fields.some((field) => field.type.json);
  // an open object with named members is typed by those: TypeScript lets a value hold more
  if (matched.length > 0 || isJsonObject(extra) || (extra !== false && fields.length === 0)) {
    const extensions = extra === false && matched.every((entry) => entry.pattern.startsWith("^x-"));
    // every member an index signature covers has to fit it, the named ones included
    const covered = fields.filter((field) => !extensions || field.name.startsWith("x-"));
    const values = union([
      ...matched.map((entry) => entry.type),
      additional,
      ...covered.map((field) => field.type),
    ]);
    // without `exactOptionalPropertyTypes`, which `strict` does not turn on, an optional member may hold `undefined`
    const absent = covered.some((field) => !required.has(field.name)) ? " | undefined" : "";
    members.push(
      `readonly [key: ${extensions ? "`x-${string}`" : "string"}]: ${values.text}${absent}`,
    );
    json ||= values.json;
  }
  return object(members, json);
};

const arrayType = (schema: JsonObject, resolve: Resolve): Printed => {
  const items = schema["items"];
  if (Array.isArray(items)) throw new Unprintable("items that is an array");
  const prefix = list(schema, "prefixItems");
  if (prefix === undefined) {
    if (items === false) return atom("readonly []");
    const element = printSchema(items ?? true, resolve);
    return atom(`ReadonlyArray<${element.text}>`, element.json);
  }
  const least = typeof schema["minItems"] === "number" ? schema["minItems"] : 0;
  let json = false;
  const elements = prefix.map((item, index) => {
    const element = printSchema(item, resolve);
    json ||= element.json;
    return index < least ? element.text : `${wrap(element, 2)}?`;
  });
  const most = schema["maxItems"];
  if (items !== false && !(typeof most === "number" && most <= prefix.length)) {
    const rest = printSchema(items ?? true, resolve);
    json ||= rest.json;
    elements.push(`...ReadonlyArray<${rest.text}>`);
  }
  return atom(`readonly [${elements.join(", ")}]`, json);
};

const has = (schema: JsonObject, keywords: ReadonlyArray<string>): boolean =>
  keywords.some((keyword) => schema[keyword] !== undefined);

/**
 * What `type` and the keywords of objects and arrays say; `undefined` when they say nothing. `bare` marks an object or an
 * array of which nothing else is said, which another part of the same schema (a `$ref`, a union) says better.
 */
const shape = (
  schema: JsonObject,
  withoutNull: boolean,
  resolve: Resolve,
): { readonly printed: Printed; readonly bare: boolean } | undefined => {
  const objectKeys = ["properties", "additionalProperties", "patternProperties"];
  const arrayKeys = ["items", "prefixItems"];
  const declared = schema["type"];
  let types: ReadonlyArray<Json>;
  if (declared !== undefined) types = Array.isArray(declared) ? declared : [declared];
  else if (has(schema, objectKeys)) types = ["object"];
  else if (has(schema, arrayKeys)) types = ["array"];
  else return undefined;
  if (withoutNull) types = types.filter((type) => type !== "null");
  const kinds = types.map((type) => {
    switch (type) {
      case "string":
      case "boolean":
      case "null":
        return atom(type);
      case "integer":
      case "number":
        return atom("number");
      case "object":
        return objectType(schema, resolve);
      case "array":
        return arrayType(schema, resolve);
      default:
        throw new Unprintable(`the type ${JSON.stringify(type)}`);
    }
  });
  const bare =
    types.length === 1 &&
    ((types[0] === "object" && !has(schema, [...objectKeys, "required"])) ||
      (types[0] === "array" && !has(schema, arrayKeys)));
  return { printed: union(kinds), bare };
};

/** The type of `schema`; `resolve` names what a `$ref` in it refers to. */
export const printSchema = (schema: Json, resolve: Resolve): Printed => {
  if (schema === true) return JSON_TYPE;
  if (schema === false) return NEVER;
  if (!isJsonObject(schema)) throw new Unprintable("a value that is no schema");
  const refused = REFUSED.find((keyword) => Object.hasOwn(schema, keyword));
  if (refused !== undefined) throw new Unprintable(`the keyword ${refused}`);
  const not = schema["not"];
  if (not === true || (isJsonObject(not) && Object.keys(not).length === 0)) return NEVER;
  const withoutNull = isJsonObject(not) && not["type"] === "null" && Object.keys(not).length === 1;
  // any other `not` rules values out, which no type states: the server holds it, and only its reference is followed here
  if (isJsonObject(not) && typeof not["$ref"] === "string") resolve(not["$ref"]);

  const parts: Array<Printed> = [];
  const reference = schema["$ref"];
  if (reference !== undefined) {
    if (typeof reference !== "string") throw new Unprintable("a $ref that is no string");
    parts.push(atom(resolve(reference)));
  }
  for (const keyword of ["oneOf", "anyOf"]) {
    const arms = list(schema, keyword);
    if (arms === undefined) continue;
    // the arm a marked union reads an unknown value with would stop its selector from telling the others apart
    const known = arms.filter((arm) => !(isJsonObject(arm) && arm["title"] === "Unknown"));
    if (known.length === 0) throw new Unprintable(`${keyword} with no arm`);
    parts.push(union(known.map((arm) => printSchema(arm, resolve))));
  }
  for (const branch of list(schema, "allOf") ?? []) parts.push(printSchema(branch, resolve));

  if (Object.hasOwn(schema, "const")) parts.push(literal(schema["const"] as Json));
  else {
    const values = list(schema, "enum");
    if (values !== undefined) parts.push(union(values.map(literal)));
    else {
      const own = shape(schema, withoutNull, resolve);
      if (own !== undefined && !(own.bare && parts.some((part) => part.text !== "Json")))
        parts.push(own.printed);
    }
  }

  if (parts.length > 0) return intersection(parts);
  // nothing says what the value is: it is `Json` only when every keyword here is known to say nothing about that
  const unknown = Object.keys(schema).find(
    (keyword) => !Object.hasOwn(UNCONSTRAINING, keyword) && !keyword.startsWith("x-"),
  );
  if (unknown !== undefined) throw new Unprintable(`the keyword ${unknown}`);
  return withoutNull ? atom("NonNullable<Json>", true) : JSON_TYPE;
};

/** The words of a component's or an operation's name as one type name: `members.get.Member` is `MembersGetMember`. */
export const typeName = (name: string): string =>
  name
    .split(/[^A-Za-z0-9]+/)
    .map((word) => word.charAt(0).toUpperCase() + word.slice(1))
    .join("");
