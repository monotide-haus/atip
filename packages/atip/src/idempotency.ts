/**
 * What an idempotency key is bound to (ATIP-0043 1 step 1): the input document as sent, the JSON values a binding hands
 * the core before anything is decoded, with the schema defaults filled and `idempotencyKey` left out. Decoded values are
 * not the payload: two dates, two sets or two maps would read alike as JSON.
 */
import { Option } from "effect";
import { type CatalogOperation, definitionOf } from "./catalog.ts";
import type { Validated } from "./core.ts";
import { isJson, type Json, objectIn, sameJson, sortedJson } from "./json.ts";
import { jsonText } from "./json-text.ts";
import { argumentDecoding } from "./schemas.ts";

/** What the input schema of an operation gives an argument a document leaves out. */
interface SchemaDefaults {
  /** The arguments the handler then gets a value for. */
  readonly defaulted: ReadonlySet<string>;
  /** Those whose value, sent in the document, gives the handler that same value: what step 1 fills. */
  readonly filled: ReadonlyArray<readonly [string, Json]>;
}

const known = new WeakMap<CatalogOperation, SchemaDefaults>();

/** What a key is not bound to: itself. */
const OF_THE_KEY: ReadonlySet<string> = new Set(["idempotencyKey"]);
/** What determines no plan (ATIP-0041 1.5, 1.6): the two that commit it, the listing controls and the key. */
const NOT_OF_A_PLAN: ReadonlySet<string> = new Set([
  "commit",
  "planDigest",
  "limit",
  "cursor",
  "all",
  "fields",
  "idempotencyKey",
]);

/** The schema defaults of a defined operation, found once. */
const defaultsOf = (operation: CatalogOperation): SchemaDefaults => {
  let found = known.get(operation);
  if (found !== undefined) return found;
  const { input } = definitionOf(operation).spec;
  const defaulted = new Set<string>();
  const filled: Array<readonly [string, Json]> = [];
  for (const { name } of operation.arguments) {
    const decoding = argumentDecoding(input, name);
    if (decoding?.schemaDefault === undefined) continue;
    defaulted.add(name);
    const { value } = decoding.schemaDefault;
    // a default the handler would read otherwise when sent (a transformed one) would make two documents one payload
    if (isJson(value) && decoding.decodesToItself(value)) filled.push([name, value]);
  }
  found = { defaulted, filled };
  known.set(operation, found);
  return found;
};

/**
 * The payload a key is bound to: the document of a validated request with the schema defaults filled and
 * `idempotencyKey` left out, as JSON with the members in name order. When the handler does not get exactly that document
 * (a date, a trimmed string, `fields`), it is written as the one element of a list. 0.6.0 bound the decoded values and
 * stored no list, so a key of it is never read as the same document with other values. `operation` is the CLI catalog's.
 */
export const fingerprintOf = (
  operation: CatalogOperation,
  validated: Validated,
  omitted: ReadonlySet<string> = OF_THE_KEY,
): string => {
  const document: Record<string, Json> = {};
  for (const [name, value] of defaultsOf(operation).filled) document[name] = value;
  for (const [name, value] of Object.entries(validated.echo))
    if (value !== undefined) document[name] = value;
  for (const name of omitted) delete document[name];
  const values = Object.fromEntries(
    Object.entries(validated.values).filter(
      ([name, value]) => !omitted.has(name) && value !== undefined,
    ),
  );
  const text = sortedJson(document);
  return isJson(values) && sortedJson(values) === text ? text : `[${text}]`;
};

/** A fingerprint without the empty values of the arguments that have no schema default. */
const withoutEmpties = (operation: CatalogOperation, fingerprint: string): string => {
  // `fingerprintOf` wrote the text, so it is JSON
  const parsed = Option.getOrThrow(jsonText(fingerprint));
  const listed = Array.isArray(parsed);
  const document: Record<string, Json> = { ...objectIn(listed ? parsed[0] : parsed) };
  const { defaulted } = defaultsOf(operation);
  const { input } = definitionOf(operation).spec;
  for (const argument of operation.arguments) {
    const { name } = argument;
    if (!Object.hasOwn(document, name) || defaulted.has(name)) continue;
    const empty: Json | undefined = argument.repeatable
      ? []
      : argument.valueType === "boolean"
        ? false
        : // only the CLI catalog keeps `cli`
          argument.cli?.count === true
          ? 0
          : undefined;
    if (
      empty !== undefined &&
      sameJson(document[name], empty) &&
      argumentDecoding(input, name)?.decodesToItself(empty) === true
    )
      delete document[name];
  }
  return listed ? `[${sortedJson(document)}]` : sortedJson(document);
};

/**
 * Whether a key bound to `stored` takes a request whose fingerprint is `sent`: the texts are equal, or differ only where
 * one leaves out an argument without a schema default and the other gives it empty (`false`, a count of `0`, `[]`), which
 * ATIP-0019 1.1 gives one meaning, and the empty value decodes to itself. The texts stay as sent. `operation` is the CLI
 * catalog's.
 */
export const samePayload = (operation: CatalogOperation, stored: string, sent: string): boolean =>
  stored === sent || withoutEmpties(operation, stored) === withoutEmpties(operation, sent);

/**
 * What a note of a shown plan is bound to (ATIP-0041 1.6): the arguments without those that only commit the plan or
 * shape what an answer lists of it, and without `idempotencyKey`; an argument left out and given empty read the same.
 * `operation` is the CLI catalog's.
 */
export const planPayload = (operation: CatalogOperation, validated: Validated): string =>
  withoutEmpties(operation, fingerprintOf(operation, validated, NOT_OF_A_PLAN));
