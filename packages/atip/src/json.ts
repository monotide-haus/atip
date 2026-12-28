/**
 * JSON values as the protocol's documents hold them, and the few operations on them every module needs: equality
 * independent of member order, RFC 6901 pointers, and the compact text every binding prints (ATIP-0001 1).
 *
 * It imports nothing: the types of `./client` come from here, and what compiles a generated client compiles this file.
 */

/** A JSON value. */
export type Json =
  | null
  | boolean
  | number
  | string
  | ReadonlyArray<Json>
  | { readonly [key: string]: Json };

/** A JSON object. */
export type JsonObject = { readonly [key: string]: Json };

/** A JSON Schema (draft 2020-12) as a JSON object. */
export type JsonSchema = JsonObject;

export const isJsonObject = (value: unknown): value is JsonObject =>
  typeof value === "object" && value !== null && !Array.isArray(value);

/** An object that is no array, whatever its members are: what a schema library decodes an input document to. */
export const isRecord = (value: unknown): value is Readonly<Record<string, unknown>> =>
  typeof value === "object" && value !== null && !Array.isArray(value);

/** `value` where it is an object, else the empty one: how a member of an envelope or of a document is read. */
export const objectIn = (value: unknown): JsonObject => (isJsonObject(value) ? value : {});

/** The members of `value` that are objects, by name: the `$defs` of a JSON Schema. */
export const objectsIn = (value: unknown): Record<string, JsonObject> =>
  Object.fromEntries(
    Object.entries(objectIn(value)).flatMap(([name, member]) =>
      isJsonObject(member) ? [[name, member]] : [],
    ),
  );

export const isString = (value: unknown): value is string => typeof value === "string";

/** The strings of a list; `undefined` where `value` is no list. */
export const stringsIn = (value: unknown): ReadonlyArray<string> | undefined =>
  Array.isArray(value) ? value.filter(isString) : undefined;

/** A handler's value as the package sends it. */
export const asSent = (value: unknown): Json =>
  // unchecked-cast: a handler's data goes out as JSON.stringify writes it; its output schema types it, the core does not check it again
  value as Json;

/** Gives `object` a member of its own: an assignment to `__proto__` would set the object's prototype instead. */
export const setMember = (object: Record<string, Json>, name: string, value: Json): void => {
  Object.defineProperty(object, name, {
    value,
    writable: true,
    enumerable: true,
    configurable: true,
  });
};

/**
 * Whether `value` is a JSON value: null, a boolean, a finite number, a string, or an array or plain object of them. It
 * walks with a stack of its own, as `writeSorted` does, for values nested as deep as their bytes allow.
 */
export const isJson = (value: unknown): value is Json => {
  const pending: Array<unknown> = [value];
  while (pending.length > 0) {
    const node = pending.pop();
    if (node === null || typeof node === "boolean" || typeof node === "string") continue;
    if (typeof node === "number") {
      if (!Number.isFinite(node)) return false;
      continue;
    }
    if (typeof node !== "object") return false;
    const prototype: unknown = Object.getPrototypeOf(node);
    if (!Array.isArray(node) && prototype !== Object.prototype && prototype !== null) return false;
    for (const member of Array.isArray(node) ? node : Object.values(node)) pending.push(member);
  }
  return true;
};

/**
 * A value's JSON text with the members of every object in name order (UTF-16 code units), no white space, a member
 * whose value is `undefined` absent and an `undefined` element `null`; `scalar` writes every other value. It walks
 * with a stack of its own, not the call stack: request values reach it nested as deep as their bytes allow.
 */
export const writeSorted = (value: unknown, scalar: (value: unknown) => string): string => {
  let out = "";
  const pending: Array<{ readonly text: string } | { readonly value: unknown }> = [{ value }];
  for (let next = pending.pop(); next !== undefined; next = pending.pop()) {
    if ("text" in next) {
      out += next.text;
      continue;
    }
    const node = next.value;
    // the parts go on the stack last first
    if (Array.isArray(node)) {
      pending.push({ text: "]" });
      for (let index = node.length - 1; index >= 0; index--) {
        const element: unknown = node[index];
        pending.push(element === undefined ? { text: "null" } : { value: element });
        if (index > 0) pending.push({ text: "," });
      }
      pending.push({ text: "[" });
    } else if (isJsonObject(node)) {
      const keys = Object.keys(node)
        .filter((key) => node[key] !== undefined)
        .toSorted();
      pending.push({ text: "}" });
      for (let index = keys.length - 1; index >= 0; index--) {
        const key = keys[index] ?? "";
        pending.push({ value: node[key] });
        pending.push({ text: `${index > 0 ? "," : ""}${JSON.stringify(key)}:` });
      }
      pending.push({ text: "{" });
    } else out += scalar(node);
  }
  return out;
};

/** A JSON value's text with the members of every object in name order: two values are equal when their keys are. */
export const sortedJson = (value: unknown): string =>
  writeSorted(value, (scalar) => JSON.stringify(scalar) ?? "null");

/** Whether two JSON values are equal, member order aside. */
export const sameJson = (a: unknown, b: unknown): boolean => sortedJson(a) === sortedJson(b);

/** The compact text of a document (ATIP-0001 1: no white space outside strings). */
export const compact = (value: unknown): string => JSON.stringify(value);

/** One RFC 6901 reference token, escaped. */
export const pointerToken = (token: string | number): string =>
  String(token).replaceAll("~", "~0").replaceAll("/", "~1");

/** The RFC 6901 pointer of a path of tokens (`[]` is `""`, the whole document). */
export const pointer = (...tokens: ReadonlyArray<string | number>): string =>
  tokens.map((token) => `/${pointerToken(token)}`).join("");

/** The tokens of an RFC 6901 pointer, unescaped. */
export const pointerTokens = (value: string): ReadonlyArray<string> =>
  value === ""
    ? []
    : value
        .slice(1)
        .split("/")
        .map((token) => token.replaceAll("~1", "/").replaceAll("~0", "~"));

/** `object` without the members `keys` names. */
export const omitKeys = <V extends Json>(
  object: Readonly<Record<string, V>>,
  keys: ReadonlyArray<string>,
): Record<string, V> =>
  Object.fromEntries(Object.entries(object).filter(([key]) => !keys.includes(key)));
