/**
 * `@monotide/atip/effect`: Effect Schema (Effect 4) as an operation's schema library. The adapter decodes through
 * `Schema.toStandardSchemaV1` and publishes `Schema.toJsonSchemaDocument` (draft 2020-12, objects closed with
 * `onExcessProperty: "error"`, the metadata keys kept), and decodes through `Schema.toCodecJson`, which reads the form
 * that is published; the argument helpers give the reserved arguments in their fixed shapes, `path` and `json`
 * arguments, and shared arguments, as Effect schemas. Metadata is `.annotate({ description, cli, defaultNote })`.
 *
 * An optional argument is a `Schema.optionalKey` field (`Schema.optional` admits `undefined`, which JSON Schema writes as
 * `null`), a default is `Schema.withDecodingDefaultKey`, a number is `Schema.Finite` (`Schema.Number` admits the
 * non-finite numbers as strings), and a pattern carries the `u` flag (Effect publishes no pattern without it).
 */
import { Schema, SchemaAST, SchemaTransformation, type StandardSchema } from "effect";
import {
  isJsonObject,
  isRecord,
  isString,
  type Json,
  type JsonObject,
  objectIn,
  objectsIn,
} from "./json.ts";
import type { CliFacts } from "./operation.ts";
import {
  flagProblem,
  fromStandard,
  IDEMPOTENCY_KEY_PATTERN,
  type JsonSchemaForm,
  leftOut,
  merge,
  META_KEYS,
  noJsonForm,
  type Refusal,
  type SchemaAdapter,
  TAG_KEY,
  type Tag,
  tagIn,
} from "./schema-adapter.ts";
import { checkValue } from "./schema-check.ts";

const OPTIONS = {
  onExcessProperty: "error",
  includeAnnotationKey: (key: string) => META_KEYS.includes(key) || key.startsWith("x-"),
} as const;

const standards = new WeakMap<Schema.Top, StandardSchema.StandardSchemaV1<unknown, unknown>>();

/** The schema the adapter was handed: `owns` chose the adapter by it. */
const schemaOf = (value: unknown): Schema.Top => {
  if (!Schema.isSchema(value)) throw new Error("not an Effect schema");
  return value;
};

/** A JSON Schema Effect made, as the package types one. */
const jsonOf = (schema: object): Json =>
  // unchecked-cast: a JSON Schema document is JSON, of whose members Effect's `JsonSchema` says `unknown`
  schema as Json;

/** The filters of a check, a group's members included. */
const filtersOf = (check: SchemaAST.Check<unknown>): ReadonlyArray<SchemaAST.Filter<unknown>> =>
  check._tag === "FilterGroup" ? check.checks.flatMap((member) => filtersOf(member)) : [check];

const filtersOn = (node: SchemaAST.AST): ReadonlyArray<SchemaAST.Filter<unknown>> =>
  (node.checks ?? []).flatMap((check) => filtersOf(check));

/** The schemas directly inside `node`, each with the member of a value it restricts. */
const childrenOf = (node: SchemaAST.AST): ReadonlyArray<readonly [string, SchemaAST.AST]> => {
  if (SchemaAST.isObjects(node))
    return [
      ...node.propertySignatures.map((field) => [`.${String(field.name)}`, field.type] as const),
      ...node.indexSignatures.flatMap((index) => [
        ["[key]", index.parameter] as const,
        ["[member]", index.type] as const,
      ]),
    ];
  if (SchemaAST.isArrays(node))
    return [
      ...node.elements.map((element, index) => [`[${index}]`, element] as const),
      ...node.rest.map((element) => ["[]", element] as const),
    ];
  if (SchemaAST.isUnion(node)) return node.types.map((type) => ["", type] as const);
  if (SchemaAST.isSuspend(node)) return [["", node.thunk()]];
  return [];
};

/** Every filter `node` runs, on either side of its transformations. */
const filtersWithin = (
  node: SchemaAST.AST,
  seen = new Set<SchemaAST.AST>(),
): ReadonlyArray<SchemaAST.Filter<unknown>> => {
  if (seen.has(node)) return [];
  seen.add(node);
  return [
    ...filtersOn(node),
    ...[
      ...(node.encoding ?? []).map((link) => link.to),
      ...childrenOf(node).map(([, to]) => to),
    ].flatMap((child) => filtersWithin(child, seen)),
  ];
};

const nameOf = (filter: SchemaAST.Filter<unknown>): string => {
  const annotations: Readonly<Record<string, unknown>> = filter.annotations ?? {};
  return `the check "${String(annotations["expected"] ?? annotations["title"] ?? annotations["description"] ?? "a filter")}"`;
};

/** The `RegExp` of an `isPattern` filter. */
const patternOf = (
  filter: SchemaAST.Filter<unknown>,
): { readonly source: string; readonly flags: string } | undefined => {
  const representation: unknown = filter.annotations?.["representation"];
  if (!isRecord(representation) || representation["id"] !== "effect/schema/isPattern")
    return undefined;
  const payload = representation["payload"];
  if (!isRecord(payload)) return undefined;
  const { source, flags } = payload;
  return isString(source) && isString(flags) ? { source, flags } : undefined;
};

/**
 * Whether a filter's JSON Schema leaves it out: it has no `toJsonSchema` annotation, or its fragment is an
 * approximation that drops the constraint (`[{}, true]`, as `isPattern` gives a pattern without the `u` flag). A
 * looser fragment that keeps its bound (`isMaxLength` counts UTF-16 code units, JSON Schema code points, as zod's
 * `.max()` does) is published.
 */
const dropped = (filter: SchemaAST.Filter<unknown>): boolean => {
  const callback: unknown = filter.annotations?.["toJsonSchema"];
  if (typeof callback !== "function") return true;
  const fragment: unknown = callback({ type: undefined, schemas: [] });
  return (
    Array.isArray(fragment) && isJsonObject(fragment[0]) && Object.keys(fragment[0]).length === 0
  );
};

/** Whether `Schema.toCodecJson` had no JSON form for a declaration (`Schema.instanceOf`) and put any JSON in its place. */
const isOpaque = (node: SchemaAST.AST): boolean => {
  if (!SchemaAST.isDeclaration(node)) return false;
  const annotations: Readonly<Record<string, unknown>> = node.annotations ?? {};
  return (
    typeof (annotations["toCodecJson"] ?? annotations["toCodec"]) !== "function" &&
    node.encoding?.length === 1 &&
    node.encoding[0].transformation === SchemaTransformation.passthrough()
  );
};

/**
 * The first thing of an argument schema its JSON Schema does not say. `node` is the schema's JSON codec, whose encoded
 * side Effect publishes, so a check on the decoded side of a transformation (`Schema.NumberFromString.check(...)`) is
 * left out, unless the encoded side runs the same filter (as `withDecodingDefaultKey` keeps them); on the encoded side,
 * a filter its JSON Schema drops.
 */
const refusalIn = (
  node: SchemaAST.AST,
  member: string,
  open: Set<SchemaAST.AST>,
): Refusal | undefined => {
  if (open.has(node)) return undefined;
  const refuse = (reason: string): Refusal => ({ member, reason });
  const tag = tagIn(SchemaAST.resolve(node));
  if (tag?.kind === "json" && tag.domain !== undefined)
    return refuse(leftOut("Effect Schema", "jsonArgument(domain)", "write the member as a schema"));
  const filters = filtersOn(node);
  // the flags first: a flagged pattern is left out of the JSON Schema too, and the flag is what to change
  for (const filter of filters) {
    const pattern = patternOf(filter);
    const problem = pattern && flagProblem(pattern.source, pattern.flags);
    if (problem !== undefined) return refuse(problem);
  }
  if (isOpaque(node)) return refuse(noJsonForm("its Schema.instanceOf schema"));
  const wire = node.encoding?.map((link) => ["", link.to] as const);
  if (wire !== undefined) {
    const published = new Set(
      wire.flatMap(([, to]) => filtersWithin(to)).map((filter) => filter.run),
    );
    const decoded = [...filters, ...childrenOf(node).flatMap(([, to]) => filtersWithin(to))].find(
      (filter) => !published.has(filter.run),
    );
    if (decoded !== undefined)
      return refuse(
        leftOut("Effect Schema", `${nameOf(decoded)} on the decoded side of a transformation`),
      );
  } else {
    const left = filters.find(dropped);
    if (left !== undefined)
      return refuse(
        leftOut(
          "Effect Schema",
          nameOf(left),
          patternOf(left) === undefined ? undefined : "add the u flag",
        ),
      );
  }
  open.add(node);
  for (const [segment, child] of wire ?? childrenOf(node)) {
    const found = refusalIn(child, member + segment, open);
    if (found !== undefined) return found;
  }
  open.delete(node);
  return undefined;
};

/**
 * A JSON Schema with each `allOf`, and each `anyOf` of one member, merged into its node where the merge says the same:
 * Effect writes a check that carries annotations (`.check(...).annotate({ description })`) as an `allOf` member, and
 * `Schema.Literals` of one value as such an `anyOf`. Merged, an argument's property reads as one schema and an output
 * as written by hand. A hand-written domain, which the schema carries in its tag, stands as written.
 */
const flattened = (node: Json): Json => {
  if (Array.isArray(node)) return node.map(flattened);
  if (!isJsonObject(node)) return node;
  let out: Record<string, Json> = Object.fromEntries(
    Object.entries(node).map(([key, value]) => [key, key === TAG_KEY ? value : flattened(value)]),
  );
  for (const key of ["allOf", "anyOf"]) {
    const members = out[key];
    if (!Array.isArray(members) || !members.every(isJsonObject)) continue;
    if (key === "anyOf" && members.length !== 1) continue;
    let merged: Record<string, Json> | undefined = Object.fromEntries(
      Object.entries(out).filter(([name]) => name !== key),
    );
    for (const member of members) merged = merged === undefined ? undefined : merge(merged, member);
    out = merged ?? out;
  }
  return out;
};

export const effectAdapter: SchemaAdapter = {
  library: "Effect Schema",
  owns: (value) => Schema.isSchema(value),
  decode: (schema, value) => {
    const top = schemaOf(schema);
    let standard = standards.get(top);
    if (standard === undefined) {
      standard = Schema.toStandardSchemaV1(
        // unchecked-cast: an operation's schemas decode without services, which `Schema.Top` does not say
        Schema.toCodecJson(top as Schema.Codec<unknown, unknown>),
      );
      standards.set(top, standard);
    }
    return fromStandard("Effect Schema", standard["~standard"].validate(value));
  },
  jsonSchema: (schema): JsonSchemaForm => {
    const document = Schema.toJsonSchemaDocument(schemaOf(schema), OPTIONS);
    return {
      root: objectIn(flattened(jsonOf(document.schema))),
      defs: objectsIn(
        Object.fromEntries(
          Object.entries(document.definitions).map(([name, def]) => [name, flattened(jsonOf(def))]),
        ),
      ),
    };
  },
  fields: (schema) => {
    if (!Schema.isSchema(schema) || !("fields" in schema)) return undefined;
    return isRecord(schema.fields) ? Object.entries(schema.fields) : undefined;
  },
  objectOf: (name, field) => Schema.Struct({ [name]: schemaOf(field) }),
  metadata: (field) => {
    const annotations: Readonly<Record<string, unknown>> =
      SchemaAST.resolve(schemaOf(field).ast) ?? {};
    return Object.fromEntries(
      META_KEYS.filter((key) => annotations[key] !== undefined).map((key) => [
        key,
        annotations[key],
      ]),
    );
  },
  unpublished: (field) => refusalIn(Schema.toCodecJson(schemaOf(field)).ast, "", new Set()),
};

declare module "effect/Schema" {
  namespace Annotations {
    interface Augment {
      /** The command-line facts of an argument (ATIP-0033 3): `position`, `short`, `env`, `valueName`, … */
      readonly cli?: CliFacts | undefined;
      /** What an argument's default means when its value alone does not say it (ATIP-0019 5.1). */
      readonly defaultNote?: string | undefined;
    }
  }
}

const tagged = <S extends Schema.Top>(schema: S, tag: Tag): S =>
  // unchecked-cast: `annotate` answers the schema's `Rebuild`, the same schema with annotations, which no type names `S`
  schema.annotate({ [TAG_KEY]: tag }) as S;

/**
 * An argument shared by several operations (ATIP-0022 3.1 `tree.arguments`): every operation that uses it refers to it by
 * name. An operation that changes it declares a schema of its own instead.
 */
export const sharedArgument = <S extends Schema.Top>(name: string, schema: S): S =>
  tagged(schema, { kind: "shared", name });

/** A `path` argument (ATIP-0019 1.1): a string naming a file-system path, only in catalogs whose caller shares the files. */
export const pathArgument = (): Schema.String => tagged(Schema.String, { kind: "path" });

/**
 * A `json` argument (ATIP-0019 1.1). With a schema, its domain is what the schema publishes, and the handler gets the
 * decoded value; with a hand-written `domain`, any JSON value but a top-level `null` that the domain admits
 * (ATIP-0020 2).
 */
export function jsonArgument<S extends Schema.Top>(schema: S): S;
export function jsonArgument(domain?: JsonObject): (typeof Schema.Json)["Rebuild"];
export function jsonArgument(source: Schema.Top | JsonObject = {}): Schema.Top {
  if (Schema.isSchema(source)) return tagged(source, { kind: "json" });
  const domain = objectIn(source);
  return tagged(
    Schema.Json.check(
      Schema.makeFilter(
        (value: unknown) => value !== null && checkValue(value, domain) === undefined,
        { toJsonSchema: () => ({}) },
      ),
    ),
    { kind: "json", domain },
  );
}

const reservedArgument = <S extends Schema.Top>(name: string, schema: S): S =>
  tagged(schema, { kind: "reserved", name });

/** A `where` or `include` value: a JSON object, checked in full against the collection's query registry (ATIP-0031 and ATIP-0032). */
const queryObject = Schema.Record(Schema.String, Schema.Json);

/**
 * The reserved arguments in their fixed shapes (ATIP-0019 4.1), listed by name in the operation document. An operation
 * that gives one a default or its own help declares it in full under the same name instead (ATIP-0019 5.1). `id` is the
 * item an operation on one item acts on, `parent` the item of the parent collection (ATIP-0018 1.2); `where`, `sort` and
 * `include` are the query arguments of a read on a collection with a query registry (ATIP-0031 1.1).
 */
export const reserved = {
  id: reservedArgument("id", Schema.String),
  parent: reservedArgument("parent", Schema.String),
  where: reservedArgument("where", Schema.optionalKey(queryObject)),
  sort: reservedArgument("sort", Schema.optionalKey(Schema.Array(Schema.String))),
  include: reservedArgument("include", Schema.optionalKey(queryObject)),
  commit: reservedArgument("commit", Schema.optionalKey(Schema.Boolean)),
  // an empty planDigest or cursor is refused by its own code, PLAN_STALE or CURSOR_INVALID (ATIP-0019 4.1)
  planDigest: reservedArgument("planDigest", Schema.optionalKey(Schema.String)),
  limit: reservedArgument(
    "limit",
    Schema.optionalKey(Schema.Int.check(Schema.isGreaterThanOrEqualTo(1))),
  ),
  cursor: reservedArgument("cursor", Schema.optionalKey(Schema.String)),
  all: reservedArgument("all", Schema.optionalKey(Schema.Boolean)),
  dryRun: reservedArgument("dryRun", Schema.optionalKey(Schema.Boolean)),
  idempotencyKey: reservedArgument(
    "idempotencyKey",
    Schema.optionalKey(
      Schema.String.check(Schema.isPattern(new RegExp(IDEMPOTENCY_KEY_PATTERN, "u"))),
    ),
  ),
  wait: reservedArgument("wait", Schema.optionalKey(Schema.Boolean)),
  timeout: reservedArgument("timeout", Schema.optionalKey(Schema.String)),
} as const;
