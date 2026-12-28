/**
 * The check of one argument value against its property in the derived `Input` schema (ATIP-0019 3.1): the keywords a
 * value type and a domain can hold (ATIP-0020 2). Returns why the value fails, as the end of a sentence that starts with
 * the argument's name (`must be an integer`), or nothing when it passes. Annotations (`format`, `description`, …)
 * assert nothing.
 */
import { Number as Numbers } from "effect";
import { isJsonObject, isString, type JsonObject, sameJson } from "./json.ts";

const article = (type: string): string =>
  ({
    integer: "an integer",
    number: "a number",
    string: "a string",
    boolean: "true or false",
    object: "an object",
    array: "a list",
    null: "null",
  })[type] ?? type;

const typeOf = (value: unknown): string =>
  value === null
    ? "null"
    : Array.isArray(value)
      ? "array"
      : typeof value === "number"
        ? Number.isInteger(value)
          ? "integer"
          : "number"
        : typeof value;

const patterns = new Map<string, RegExp>();

/**
 * Where a value breaks its schema (ATIP-0019 3.1): the path to the member at fault below the value (member names and
 * list indexes), why in words that hold no input value (`must be an integer`, `must have harness`), and `missing` when a
 * required member is absent (the path then names that member).
 */
export interface Violation {
  readonly path: ReadonlyArray<string>;
  /** The path as words: `.name` for a member the schema lists, `[0]` for a list item, `[member]` for a member of an open map (its key is the caller's). */
  readonly shown: string;
  readonly why: string;
  readonly missing: boolean;
}

const under = (segment: string, shown: string, inner: Violation): Violation => ({
  ...inner,
  path: [segment, ...inner.path],
  shown: shown + inner.shown,
});

/**
 * The first break of `value` in `schema`, at the deepest member that is at fault, or nothing when it passes. A message
 * holds the schema's own names and numbers, never a piece of the value: the value may hold a secret.
 */
export const violation = (value: unknown, schema: JsonObject): Violation | undefined => {
  const at = (why: string): Violation => ({ path: [], shown: "", why, missing: false });
  const type = schema["type"];
  if (type !== undefined) {
    const types = Array.isArray(type) ? type.filter(isString) : [String(type)];
    const actual = typeOf(value);
    if (!types.includes(actual) && !(actual === "integer" && types.includes("number")))
      return at(`must be ${types.map(article).join(" or ")}`);
  }
  const choices = schema["enum"];
  if (Array.isArray(choices) && !choices.some((choice) => sameJson(choice, value)))
    return at(
      `must be one of ${choices.map((choice) => (typeof choice === "string" ? choice : JSON.stringify(choice))).join(", ")}`,
    );
  if (Object.hasOwn(schema, "const") && !sameJson(schema["const"], value))
    return at(`must be ${JSON.stringify(schema["const"])}`);
  if (typeof value === "number") {
    const { minimum, maximum, exclusiveMinimum, exclusiveMaximum, multipleOf } = schema;
    if (typeof minimum === "number" && value < minimum) return at(`must be at least ${minimum}`);
    if (typeof maximum === "number" && value > maximum) return at(`must be at most ${maximum}`);
    if (typeof exclusiveMinimum === "number" && value <= exclusiveMinimum)
      return at(`must be more than ${exclusiveMinimum}`);
    if (typeof exclusiveMaximum === "number" && value >= exclusiveMaximum)
      return at(`must be less than ${exclusiveMaximum}`);
    // decimal arithmetic: 0.3 is a multiple of 0.1, though 0.3 / 0.1 is no integer
    if (typeof multipleOf === "number" && Numbers.remainder(value, multipleOf) !== 0)
      return at(`must be a multiple of ${multipleOf}`);
  }
  if (typeof value === "string") {
    const length = [...value].length;
    const { minLength, maxLength, pattern } = schema;
    if (typeof minLength === "number" && length < minLength)
      return at(minLength === 1 ? "must not be empty" : `must be at least ${minLength} characters`);
    if (typeof maxLength === "number" && length > maxLength)
      return at(`must be at most ${maxLength} characters`);
    if (typeof pattern === "string") {
      let regex = patterns.get(pattern);
      if (regex === undefined) {
        regex = new RegExp(pattern, "u");
        patterns.set(pattern, regex);
      }
      if (!regex.test(value)) return at(`must match ${pattern}`);
    }
  }
  if (Array.isArray(value)) {
    const { minItems, maxItems, items } = schema;
    if (typeof minItems === "number" && value.length < minItems)
      return at(
        minItems === 1 ? "must be a non-empty list" : `must hold at least ${minItems} items`,
      );
    if (typeof maxItems === "number" && value.length > maxItems)
      return at(`must hold at most ${maxItems} items`);
    if (isJsonObject(items))
      for (const [index, element] of value.entries()) {
        const inner = violation(element, items);
        if (inner !== undefined) return under(String(index), `[${index}]`, inner);
      }
  }
  if (isJsonObject(value)) {
    const properties = isJsonObject(schema["properties"]) ? schema["properties"] : {};
    const required = schema["required"];
    if (Array.isArray(required))
      for (const name of required)
        if (typeof name === "string" && !Object.hasOwn(value, name))
          return { path: [name], shown: "", why: `must have ${name}`, missing: true };
    for (const [name, member] of Object.entries(value)) {
      // a caller names the member: `toString` is none the schema lists
      const own = Object.hasOwn(properties, name) ? properties[name] : undefined;
      const rule = own ?? schema["additionalProperties"];
      if (rule === false)
        return {
          path: [name],
          shown: "[member]",
          why: "is no member the schema lists",
          missing: false,
        };
      if (isJsonObject(rule)) {
        const inner = violation(member, rule);
        if (inner !== undefined)
          return under(name, own === undefined ? "[member]" : `.${name}`, inner);
      }
    }
  }
  return undefined;
};

/**
 * Why a value fails its schema, as the end of a sentence that starts with the argument's name, or nothing when it passes:
 * the break `violation` finds, said from the member it is at (`.harness must be a string`), for a check that only needs the words.
 */
export const checkValue = (value: unknown, schema: JsonObject): string | undefined => {
  const found = violation(value, schema);
  if (found === undefined) return undefined;
  return found.shown === "" ? found.why : `${found.shown} ${found.why}`;
};
