/**
 * JSON Schema (2020-12, as the served documents use it, ATIP-0052 1.1) as TypeScript type text: what goes over the wire.
 * A constraint a type cannot state, such as `pattern`, is left to the server. An unconstrained schema is `Json`; a shape
 * the printer does not know is refused, never printed as `Json`.
 *
 * `walk` reads the keywords for this printer and for that of the decoders (decoders.ts), so the two hold to one reading.
 *
 * The members of an object, the arms of a union and the parts of an intersection are printed in text order, so the order
 * of the declarations they came from changes nothing.
 */
import { Order } from "effect";
import { type Selector, selectorOf } from "../bundle.ts";
import { isJsonObject, isString, type Json, type JsonObject } from "../json.ts";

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

/** What the type printer asks of the catalog around a schema. */
export interface Scope {
  /** The type name of what a `$ref` refers to. It throws when the reference leads nowhere. */
  readonly resolve: (reference: string) => string;
  readonly components: JsonObject;
  /** Whether the type is of an answer. A member an input may leave out also takes `undefined`, sent as nothing. */
  readonly answer: boolean;
  /** Whether a union selected by a member also has the arm of a value unknown here. */
  readonly unlisted: boolean;
  /** Told of each member that may be left out. */
  readonly optional: () => void;
  /** Told of each union selected by a member. */
  readonly selected: () => void;
}

/** What a printer makes of a schema, part by part. */
export interface Target<T> {
  readonly components: JsonObject;
  /** Every value: the schema says nothing of it. */
  readonly any: T;
  readonly never: T;
  /** Every value but `null`. */
  readonly nonNull: T;
  readonly reference: (reference: string) => T;
  /** A `$ref` under `not`, which states no shape: only that it leads somewhere is asked. */
  readonly follow: (reference: string) => void;
  readonly scalar: (type: "string" | "boolean" | "null" | "integer" | "number") => T;
  readonly object: (schema: JsonObject) => T;
  readonly array: (schema: JsonObject) => T;
  /** The values of `const` or `enum`; `typed` reads what `type` says of them, where the schema has one. */
  readonly values: (values: ReadonlyArray<Json>, typed: (() => T) | undefined) => T;
  readonly union: (parts: ReadonlyArray<T>) => T;
  /** A union of `arms` that a member selects among. */
  readonly select: (arms: ReadonlyArray<Json>, selector: Selector) => T;
  /** What a branch of `allOf` adds to the value. */
  readonly branch: (part: T) => T;
  /** What one value is at once: a `$ref` beside other keywords, the branches of `allOf`. */
  readonly intersection: (parts: ReadonlyArray<T>) => T;
}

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
  const sorted = [...arms].sort(Order.String);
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
      .sort(Order.String)
      .join(" & "),
    level: 1,
    json: [first, ...rest].some((part) => part.json),
  };
};

export const propertyKey = (name: string): string =>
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
    Object.entries(value)
      .sort(Order.mapInput(Order.String, ([name]: [string, Json]) => name))
      .map(([name, member]) => `readonly ${propertyKey(name)}: ${literal(member).text}`),
    false,
  );
};

/** The keyword's value as a list; `undefined` when the schema lacks the keyword. */
export const list = (schema: JsonObject, keyword: string): ReadonlyArray<Json> | undefined => {
  const value = schema[keyword];
  if (value === undefined) return undefined;
  if (!Array.isArray(value)) throw new Unprintable(`${keyword} that is no array`);
  return value;
};

/** The keyword's value as a map of names to schemas; empty when the schema lacks the keyword. */
export const map = (schema: JsonObject, keyword: string): JsonObject => {
  const value = schema[keyword];
  if (value === undefined) return {};
  if (!isJsonObject(value)) throw new Unprintable(`${keyword} that is no object`);
  return value;
};

const objectType = (schema: JsonObject, target: Target<Printed>, scope: Scope): Printed => {
  const properties = map(schema, "properties");
  const required = new Set(list(schema, "required")?.filter(isString));
  const extra = schema["additionalProperties"];
  const matched = Object.entries(map(schema, "patternProperties")).map(([pattern, value]) => ({
    pattern,
    type: walk(value, target),
  }));
  const additional =
    extra === false
      ? NEVER
      : extra === undefined || extra === true
        ? JSON_TYPE
        : walk(extra, target);
  const fields = [...new Set([...Object.keys(properties), ...required])]
    .sort(Order.String)
    .map((name) => {
      const property = Object.hasOwn(properties, name) ? properties[name] : undefined;
      return { name, type: property === undefined ? additional : walk(property, target) };
    });
  const members = fields.map(({ name, type }) => {
    const key = `readonly ${propertyKey(name)}`;
    if (required.has(name)) return `${key}: ${type.text}`;
    scope.optional();
    return `${key}?: ${type.text}${scope.answer ? "" : " | undefined"}`;
  });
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

const arrayType = (schema: JsonObject, target: Target<Printed>): Printed => {
  const items = schema["items"];
  if (Array.isArray(items)) throw new Unprintable("items that is an array");
  const prefix = list(schema, "prefixItems");
  if (prefix === undefined) {
    if (items === false) return atom("readonly []");
    const element = walk(items ?? true, target);
    return atom(`ReadonlyArray<${element.text}>`, element.json);
  }
  const least = typeof schema["minItems"] === "number" ? schema["minItems"] : 0;
  let json = false;
  const elements = prefix.map((item, index) => {
    const element = walk(item, target);
    json ||= element.json;
    return index < least ? element.text : `${wrap(element, 2)}?`;
  });
  const most = schema["maxItems"];
  if (items !== false && !(typeof most === "number" && most <= prefix.length)) {
    const rest = walk(items ?? true, target);
    json ||= rest.json;
    elements.push(`...ReadonlyArray<${rest.text}>`);
  }
  return atom(`readonly [${elements.join(", ")}]`, json);
};

/** The type of `schema`. */
export const printSchema = (schema: Json, scope: Scope): Printed => {
  const target: Target<Printed> = {
    components: scope.components,
    any: JSON_TYPE,
    never: NEVER,
    nonNull: atom("NonNullable<Json>", true),
    reference: (reference) => atom(scope.resolve(reference)),
    follow: (reference) => {
      scope.resolve(reference);
    },
    scalar: (type) => atom(type === "integer" ? "number" : type),
    object: (node) => objectType(node, target, scope),
    array: (node) => arrayType(node, target),
    values: (values) => union(values.map(literal)),
    union,
    select: (arms, { member }) => {
      scope.selected();
      const parts = arms.map((arm) => walk(arm, target));
      if (scope.unlisted) parts.push(object([`readonly ${propertyKey(member)}: Unlisted`], false));
      return union(parts);
    },
    branch: (part) => part,
    intersection,
  };
  return walk(schema, target);
};

const has = (schema: JsonObject, keywords: ReadonlyArray<string>): boolean =>
  keywords.some((keyword) => schema[keyword] !== undefined);

/**
 * What `type` and the keywords of objects and arrays say; `undefined` when they say nothing. `bare` marks an object or an
 * array of which nothing else is said, which another part of the same schema (a `$ref`, a union) says better.
 */
const shape = <T>(
  schema: JsonObject,
  withoutNull: boolean,
  target: Target<T>,
): { readonly printed: T; readonly bare: boolean } | undefined => {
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
      case "integer":
      case "number":
        return target.scalar(type);
      case "object":
        return target.object(schema);
      case "array":
        return target.array(schema);
      default:
        throw new Unprintable(`the type ${JSON.stringify(type)}`);
    }
  });
  const bare =
    types.length === 1 &&
    ((types[0] === "object" && !has(schema, [...objectKeys, "required"])) ||
      (types[0] === "array" && !has(schema, arrayKeys)));
  return { printed: target.union(kinds), bare };
};

/** What `target` makes of `schema`. */
export const walk = <T>(schema: Json, target: Target<T>): T => {
  if (schema === true) return target.any;
  if (schema === false) return target.never;
  if (!isJsonObject(schema)) throw new Unprintable("a value that is no schema");
  const refused = REFUSED.find((keyword) => Object.hasOwn(schema, keyword));
  if (refused !== undefined) throw new Unprintable(`the keyword ${refused}`);
  const not = schema["not"];
  if (not === true || (isJsonObject(not) && Object.keys(not).length === 0)) return target.never;
  const withoutNull = isJsonObject(not) && not["type"] === "null" && Object.keys(not).length === 1;
  // any other `not` rules values out, which no type states: the server holds it, and only its reference is followed here
  if (isJsonObject(not) && typeof not["$ref"] === "string") target.follow(not["$ref"]);

  const parts: Array<T> = [];
  const reference = schema["$ref"];
  if (reference !== undefined) {
    if (typeof reference !== "string") throw new Unprintable("a $ref that is no string");
    parts.push(target.reference(reference));
  }
  for (const keyword of ["oneOf", "anyOf"]) {
    const arms = list(schema, keyword);
    if (arms === undefined) continue;
    if (arms.length === 0) throw new Unprintable(`${keyword} with no arm`);
    // the arm a marked union reads an unknown value with would stop its selector from telling the others apart
    const known = arms.filter((arm) => !(isJsonObject(arm) && arm["title"] === "Unknown"));
    // the generator's own rule, marked by the document or not; a `null` arm does not tell the others apart
    const objects = known.filter((arm) => !(isJsonObject(arm) && arm["type"] === "null"));
    const selector = selectorOf(objects, target.components);
    parts.push(
      target.union(
        selector === undefined
          ? arms.map((arm) => walk(arm, target))
          : [
              target.select(objects, selector),
              ...known.filter((arm) => !objects.includes(arm)).map((arm) => walk(arm, target)),
            ],
      ),
    );
  }
  for (const branch of list(schema, "allOf") ?? []) parts.push(target.branch(walk(branch, target)));

  const constant = Object.hasOwn(schema, "const") ? schema["const"] : undefined;
  const values = constant === undefined ? list(schema, "enum") : [constant];
  if (values !== undefined)
    parts.push(
      target.values(
        values,
        schema["type"] === undefined
          ? undefined
          : () => shape(schema, withoutNull, target)?.printed ?? target.any,
      ),
    );
  else {
    const own = shape(schema, withoutNull, target);
    if (own !== undefined && !(own.bare && parts.some((part) => part !== target.any)))
      parts.push(own.printed);
  }

  if (parts.length > 0) return target.intersection(parts);
  // nothing says what the value is: it is any value only when every keyword here is known to say nothing about that
  const unknown = Object.keys(schema).find(
    (keyword) => !Object.hasOwn(UNCONSTRAINING, keyword) && !keyword.startsWith("x-"),
  );
  if (unknown !== undefined) throw new Unprintable(`the keyword ${unknown}`);
  return withoutNull ? target.nonNull : target.any;
};

/** The words of a component's or an operation's name as one type name: `members.get.Member` is `MembersGetMember`. */
export const typeName = (name: string): string =>
  name
    .split(/[^A-Za-z0-9]+/)
    .map((word) => word.charAt(0).toUpperCase() + word.slice(1))
    .join("");
