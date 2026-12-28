/**
 * What the package needs from a schema library (D51): an operation's input and outputs come from zod or from Effect
 * Schema, and each library plugs in through one `SchemaAdapter` (`zod.ts`, `effect.ts`). Everything else, the
 * argument objects of the catalog, the domains, the published JSON Schemas and the decoding of an input document, is
 * library-neutral and lives in `schemas.ts`.
 *
 * A library reaches the package through Standard Schema (decoding) and its JSON Schema form (draft 2020-12). The facts
 * JSON Schema has no keyword for, `help`, the CLI facts and the package's own tags, travel as metadata: zod's
 * `.meta({...})` and Effect's `.annotate({...})` under the keys `description`, `cli`, `defaultNote` and `x-atip`.
 */
import type { Schema, StandardSchema } from "effect";
import type { z } from "zod";
import { isRecord, type Json, type JsonObject, sameJson } from "./json.ts";

/** The metadata key of the package's own tags on an argument schema. */
export const TAG_KEY = "x-atip";

/** The metadata keys an argument schema carries beside its JSON Schema keywords. */
export const META_KEYS: ReadonlyArray<string> = ["description", "cli", "defaultNote", TAG_KEY];

/**
 * A tag the package puts on an argument schema: a shared argument (`tree.arguments`), a reserved one, a `path`, or a
 * `json` argument, with the domain its author wrote or, without one, the domain its schema publishes.
 */
export type Tag =
  | { readonly kind: "shared"; readonly name: string }
  | { readonly kind: "reserved"; readonly name: string }
  | { readonly kind: "path" }
  | { readonly kind: "json"; readonly domain?: JsonObject };

const TAG_KINDS: ReadonlyArray<unknown> = ["shared", "reserved", "path", "json"];

/** Whether metadata under `TAG_KEY` is a tag: the package alone writes there. */
const isTag = (value: unknown): value is Tag =>
  isRecord(value) && TAG_KINDS.includes(value["kind"]);

/** The package's tag among the metadata of an argument schema. */
export const tagIn = (metadata: Readonly<Record<string, unknown>> | undefined): Tag | undefined => {
  const tag = metadata?.[TAG_KEY];
  return isTag(tag) ? tag : undefined;
};

/** 1 to 255 printable ASCII characters, no space, no control character (ATIP-0019 4.1). */
export const IDEMPOTENCY_KEY_PATTERN = "^[!-~]{1,255}$";

/** One problem of a decoded document: where (its path's tokens) and why. */
export interface DecodeIssue {
  readonly path: ReadonlyArray<string>;
  readonly message: string;
}

/** A decoded document, or its problems. */
export type Decoded = { readonly value: unknown } | { readonly issues: ReadonlyArray<DecodeIssue> };

/** A JSON Schema with the schemas it names under `$defs`, refs as `#/$defs/<Name>`. */
export interface JsonSchemaForm {
  readonly root: JsonObject;
  readonly defs: Readonly<Record<string, JsonObject>>;
}

/** What of an argument schema no domain can state, and at which member of the argument (`""` is the argument itself). */
export interface Refusal {
  readonly member: string;
  readonly reason: string;
}

/** A check the JSON Schema of `library` leaves out; `fix` says what to write instead. */
export const leftOut = (library: string, check: string, fix = "make it a validator"): string =>
  `its ${library} schema checks ${check}, which its JSON Schema leaves out; a domain states every check (ATIP-0020 2), so ${fix}`;

/** Why a pattern is refused for its flags: JSON Schema has none, and `i`, `m` and `s` change what a pattern matches. */
export const flagProblem = (source: string, flags: string): string | undefined => {
  const flag = /[ims]/.exec(flags)?.[0];
  return flag === undefined
    ? undefined
    : `its pattern /${source}/${flags} has the flag ${flag}, which a domain cannot state (ATIP-0020 3); write both cases, as in [Aa], and drop the flag`;
};

/** Why a schema, `what`, is refused when a caller sends it: it takes no JSON value. */
export const noJsonForm = (what: string): string =>
  `${what} has no JSON form on the wire side, so a domain cannot say what to send; convert from a string or a list`;

/** Bounds two schemas that both apply may each state: the tighter one is their intersection. */
const LOWER = ["minimum", "exclusiveMinimum", "minLength", "minItems", "minProperties"];
const UPPER = ["maximum", "exclusiveMaximum", "maxLength", "maxItems", "maxProperties"];

/** `node` with the keywords of `other` merged in, or `undefined` when a keyword of both differs in a way a merge cannot say. */
export const merge = (
  node: Readonly<Record<string, Json>>,
  other: JsonObject,
): Record<string, Json> | undefined => {
  const out: Record<string, Json> = { ...node };
  for (const [key, value] of Object.entries(other)) {
    const held = out[key];
    if (held === undefined || sameJson(held, value)) out[key] = value;
    else if (typeof held === "number" && typeof value === "number" && LOWER.includes(key))
      out[key] = Math.max(held, value);
    else if (typeof held === "number" && typeof value === "number" && UPPER.includes(key))
      out[key] = Math.min(held, value);
    else return undefined;
  }
  return out;
};

/** One schema library, as the package uses it. */
export interface SchemaAdapter {
  /** The library's name, for messages. */
  readonly library: string;
  /** Whether `value` is a schema of this library. */
  owns(value: unknown): boolean;
  /** Decodes `value` through Standard Schema `validate`, synchronously. */
  decode(schema: unknown, value: unknown): Decoded;
  /**
   * The JSON Schema (draft 2020-12) of the schema: what a caller sends for an `argument`, what the tool answers for an
   * `output` (zod's output type, Effect's encoded form). The metadata keys of `META_KEYS` stay in it.
   */
  jsonSchema(schema: unknown, use: "argument" | "output"): JsonSchemaForm;
  /** The members of an object schema in order, or `undefined` when the schema is no object. */
  fields(schema: unknown): ReadonlyArray<readonly [string, unknown]> | undefined;
  /** An object schema of one member, `field` under `name`. */
  objectOf(name: string, field: unknown): unknown;
  /** Metadata (`META_KEYS`) the library keeps outside the JSON Schema it publishes. */
  metadata(field: unknown): Readonly<Record<string, unknown>>;
  /**
   * What the JSON Schema of an argument schema does not say, read from the schema itself, at any depth: a check it
   * leaves out, a pattern flag, a member with no JSON form. `undefined` when it says everything.
   */
  unpublished(field: unknown): Refusal | undefined;
}

/** A Standard Schema `validate` result as the package reads it; an asynchronous one is refused. */
export const fromStandard = (
  library: string,
  result: StandardSchema.StandardSchemaV1.Result<unknown> | Promise<unknown>,
): Decoded => {
  if (result instanceof Promise)
    throw new Error(`a ${library} schema of an operation decodes synchronously`);
  if (result.issues === undefined) return { value: result.value };
  return {
    issues: result.issues.map((issue) => ({
      message: issue.message,
      path: (issue.path ?? []).map((segment) =>
        String(typeof segment === "object" ? segment.key : segment),
      ),
    })),
  };
};

// ---------------------------------------------------------------------------------------------------- types

/** An operation's input: a zod object or an Effect Schema struct. */
// biome-ignore lint/suspicious/noExplicitAny: any struct of fields
export type InputSchema = z.ZodObject | Schema.Struct<any>;

/** An output schema: zod, Effect Schema, or a JSON Schema as it stands. */
export type OutputSchema = z.ZodType | Schema.Top | JsonObject;

/** The arguments a handler gets: the decoded input. */
export type ArgumentsOf<I> = I extends z.ZodType
  ? z.output<I>
  : I extends Schema.Top
    ? I["Type"]
    : never;

/**
 * The `data` of an output, as the package sends it and its published JSON Schema says: zod's output type, Effect's
 * encoded form, any JSON for a JSON Schema.
 */
export type DataOf<S> = S extends z.ZodType
  ? z.output<S>
  : S extends Schema.Top
    ? S["Encoded"]
    : Json;
