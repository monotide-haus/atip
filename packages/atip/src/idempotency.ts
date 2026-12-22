/**
 * What an idempotency key is bound to (ATIP-0043 1 step 1): the input document as sent, the JSON values a binding hands
 * the core before anything is decoded, with the schema defaults filled and `idempotencyKey` left out. Decoded values are
 * not the payload: two dates, two sets or two maps would read alike as JSON.
 */
import type { CatalogOperation } from "./catalog.ts";
import type { Validated } from "./core.ts";
import { isJson, type Json, type JsonObject, sameJson, sortedJson } from "./json.ts";
import type { AnyOperation } from "./operation.ts";
import { argumentDecoding } from "./schemas.ts";

/** What the input schema of an operation gives an argument a document leaves out. */
interface SchemaDefaults {
  /** The arguments the handler then gets a value for. */
  readonly defaulted: ReadonlySet<string>;
  /** Those whose value, sent in the document, gives the handler that same value: what step 1 fills. */
  readonly filled: ReadonlyArray<readonly [string, Json]>;
}

const known = new WeakMap<CatalogOperation, SchemaDefaults>();

/** The schema defaults of a defined operation, found once. */
const defaultsOf = (operation: CatalogOperation): SchemaDefaults => {
  let found = known.get(operation);
  if (found !== undefined) return found;
  const { input } = (operation.definition as AnyOperation).spec;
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
export const fingerprintOf = (operation: CatalogOperation, validated: Validated): string => {
  const document: Record<string, Json> = {};
  for (const [name, value] of defaultsOf(operation).filled) document[name] = value;
  for (const [name, value] of Object.entries(validated.echo))
    if (value !== undefined) document[name] = value;
  delete document["idempotencyKey"];
  const values = Object.fromEntries(
    Object.entries(validated.values as Record<string, unknown>).filter(
      ([name, value]) => name !== "idempotencyKey" && value !== undefined,
    ),
  );
  const text = sortedJson(document);
  return isJson(values) && sortedJson(values) === text ? text : `[${text}]`;
};

/** A fingerprint without the empty values of the arguments that have no schema default. */
const withoutEmpties = (operation: CatalogOperation, fingerprint: string): string => {
  const parsed = JSON.parse(fingerprint) as Json;
  const listed = Array.isArray(parsed);
  const document = { ...((listed ? parsed[0] : parsed) as JsonObject) } as Record<string, Json>;
  const { defaulted } = defaultsOf(operation);
  const { input } = (operation.definition as AnyOperation).spec;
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
