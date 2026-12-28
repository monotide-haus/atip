/**
 * `@monotide/atip/zod`: zod 4 as an operation's schema library. The adapter reads a zod schema through Standard
 * Schema and `z.toJSONSchema`; the argument helpers give the reserved arguments in their fixed shapes, `path` and `json`
 * arguments, and shared arguments, as zod schemas. Metadata is `.meta({ description, cli, defaultNote })` or
 * `.describe(...)`.
 */
import { z } from "zod";
import { isJson, isJsonObject, type Json, type JsonObject, objectsIn, omitKeys } from "./json.ts";
import {
  flagProblem,
  fromStandard,
  IDEMPOTENCY_KEY_PATTERN,
  type JsonSchemaForm,
  leftOut,
  noJsonForm,
  type Refusal,
  type SchemaAdapter,
  TAG_KEY,
  type Tag,
  tagIn,
} from "./schema-adapter.ts";
import { checkValue } from "./schema-check.ts";

const isZod = (value: unknown): value is z.ZodType => value instanceof z.ZodType;

/** The schema the adapter was handed: `owns` chose the adapter by it. */
const zodOf = (value: unknown): z.ZodType => {
  if (!isZod(value)) throw new Error("not a zod schema");
  return value;
};

/** A check of a schema's definition, or the definition itself for a format schema (`z.email()`). */
type ZodCheck = { readonly check?: string; readonly pattern?: unknown };
type ZodDef = ZodCheck & {
  readonly type: string;
  readonly checks?: ReadonlyArray<{ readonly _zod: { readonly def: ZodCheck } }>;
  readonly innerType?: z.ZodType;
  readonly element?: z.ZodType;
  readonly in?: z.ZodType;
  readonly out?: z.ZodType;
  readonly shape?: Readonly<Record<string, z.ZodType>>;
  readonly catchall?: z.ZodType;
  readonly keyType?: z.ZodType;
  readonly valueType?: z.ZodType;
  readonly options?: ReadonlyArray<z.ZodType>;
  readonly left?: z.ZodType;
  readonly right?: z.ZodType;
  readonly items?: ReadonlyArray<z.ZodType>;
  readonly rest?: z.ZodType | null;
  readonly parts?: ReadonlyArray<unknown>;
  readonly values?: ReadonlyArray<unknown>;
};

/** The schema types no JSON value can be. */
const NO_JSON = new Set([
  "date",
  "bigint",
  "map",
  "set",
  "custom",
  "symbol",
  "undefined",
  "void",
  "nan",
  "function",
]);

/**
 * Where a schema stands: the member of the argument, whether a transformation ran before it (`decoded`), and whether it
 * reads what the caller sends (`wire`).
 */
type Place = { readonly member: string; readonly decoded: boolean; readonly wire: boolean };

/** The schemas directly inside `schema`, each where it stands. */
const childrenOf = (
  schema: z.ZodType,
  def: ZodDef,
  at: Place,
): ReadonlyArray<readonly [unknown, Place]> => {
  const step = (segment: string): Place => ({ ...at, member: at.member + segment });
  if (def.type === "pipe") {
    // the wire side of a pipe is what its JSON Schema of the input reads: the `out` side after a preprocessing
    const preprocessed = def.in?._zod.traits.has("$ZodTransform") === true;
    return [
      [def.in, { ...at, wire: at.wire && !preprocessed }],
      [def.out, { ...at, decoded: true, wire: at.wire && preprocessed }],
    ];
  }
  if (def.type === "lazy") return [[Reflect.get(schema._zod, "innerType"), at]];
  return [
    [def.innerType, at],
    [def.element, step("[]")],
    ...Object.entries(def.shape ?? {}).map(([name, field]) => [field, step(`.${name}`)] as const),
    [def.catchall, step("[member]")],
    [def.keyType, step("[key]")],
    [def.valueType, step("[member]")],
    ...(def.options ?? []).map((option) => [option, at] as const),
    [def.left, at],
    [def.right, at],
    ...(def.items ?? []).map((item, index) => [item, step(`[${index}]`)] as const),
    [def.rest, step("[]")],
    // a part of a template literal is not sent on its own
    ...(def.parts ?? []).map((part) => [part, { ...at, wire: false }] as const),
  ];
};

/**
 * The first thing of `schema` its input-side JSON Schema does not say: a `.refine()` anywhere, any check after a
 * transformation (the `out` side of a `.transform()` or `.pipe()`), which JSON Schema of the input never sees, a pattern
 * flag, and, on the wire side, a schema no JSON value can be.
 */
const refusalIn = (schema: z.ZodType, at: Place, open: Set<z.ZodType>): Refusal | undefined => {
  if (open.has(schema)) return undefined;
  // zod's def of a schema of any type holds these members under these names, those its type has
  const def: ZodDef = schema._zod.def;
  const refuse = (reason: string): Refusal => ({ member: at.member, reason });
  const tag = tagIn(schema.meta());
  if (tag?.kind === "json" && tag.domain !== undefined)
    return refuse(leftOut("zod", "jsonArgument(domain)", "write the member as a schema"));
  const checks = (def.checks ?? []).map((check) => check._zod.def);
  for (const { pattern } of [def, ...checks]) {
    const problem =
      pattern instanceof RegExp ? flagProblem(pattern.source, pattern.flags) : undefined;
    if (problem !== undefined) return refuse(problem);
  }
  if (checks.some(({ check }) => check === "custom" || check === "property"))
    return refuse(leftOut("zod", "a .refine() check"));
  const after = checks[0];
  if (at.decoded && after !== undefined)
    return refuse(leftOut("zod", `a ${after.check} check after a .transform() or .pipe()`));
  if (at.wire && (NO_JSON.has(def.type) || (def.type === "literal" && !def.values?.every(isJson))))
    return refuse(noJsonForm(`its z.${def.type}() schema`));
  open.add(schema);
  for (const [child, place] of childrenOf(schema, def, at)) {
    const found = isZod(child) ? refusalIn(child, place, open) : undefined;
    if (found !== undefined) return found;
  }
  open.delete(schema);
  return undefined;
};

export const zodAdapter: SchemaAdapter = {
  library: "zod",
  owns: isZod,
  decode: (schema, value) => fromStandard("zod", zodOf(schema)["~standard"].validate(value)),
  jsonSchema: (schema, use): JsonSchemaForm => {
    const options = {
      target: "draft-2020-12",
      io: use === "argument" ? "input" : "output",
      unrepresentable: "any",
    } as const;
    const json: unknown = z.toJSONSchema(zodOf(schema), options);
    if (!isJsonObject(json)) throw new Error("zod made no JSON Schema object");
    return { root: omitKeys(json, ["$schema", "$defs"]), defs: objectsIn(json["$defs"]) };
  },
  fields: (schema) =>
    schema instanceof z.ZodObject ? Object.entries<unknown>(schema.shape) : undefined,
  objectOf: (name, field) => z.object({ [name]: zodOf(field) }),
  // zod's JSON Schema carries the metadata itself
  metadata: () => ({}),
  unpublished: (field) =>
    refusalIn(zodOf(field), { member: "", decoded: false, wire: true }, new Set()),
};

const tagged = <S extends z.ZodType>(schema: S, tag: Tag): S => schema.meta({ [TAG_KEY]: tag });

/**
 * An argument shared by several operations (ATIP-0022 3.1 `tree.arguments`): every operation that uses it refers to it by
 * name. An operation that changes it (`.optional()`, another default) declares a schema of its own instead.
 */
export const sharedArgument = <S extends z.ZodType>(name: string, schema: S): S =>
  tagged(schema, { kind: "shared", name });

/** A `path` argument (ATIP-0019 1.1): a string naming a file-system path, only in catalogs whose caller shares the files. */
export const pathArgument = (): z.ZodString => tagged(z.string(), { kind: "path" });

/**
 * A `json` argument (ATIP-0019 1.1). With a schema, its domain is what the schema publishes, and the handler gets the
 * decoded value; with a hand-written `domain`, any JSON value but a top-level `null` that the domain admits
 * (ATIP-0020 2).
 */
export function jsonArgument<S extends z.ZodType>(schema: S): S;
export function jsonArgument(domain?: JsonObject): z.ZodType<Json>;
export function jsonArgument(source: z.ZodType | JsonObject = {}): z.ZodType {
  if (isZod(source)) return tagged(source, { kind: "json" });
  return tagged(
    z.custom<Json>(
      (value) => value !== null && value !== undefined && checkValue(value, source) === undefined,
    ),
    { kind: "json", domain: source },
  );
}

const reservedArgument = <S extends z.ZodType>(name: string, schema: S): S =>
  tagged(schema, { kind: "reserved", name });

/** A `where` or `include` value: a JSON object, checked in full against the collection's query registry (ATIP-0031 and ATIP-0032). */
const queryObject = () => z.custom<JsonObject>(isJsonObject);

/**
 * The reserved arguments in their fixed shapes (ATIP-0019 4.1), listed by name in the operation document. An operation
 * that gives one a default or its own help declares it in full under the same name instead (ATIP-0019 5.1). `id` is the
 * item an operation on one item acts on, `parent` the item of the parent collection (ATIP-0018 1.2); `where`, `sort` and
 * `include` are the query arguments of a read on a collection with a query registry (ATIP-0031 1.1).
 */
export const reserved = {
  id: reservedArgument("id", z.string()),
  parent: reservedArgument("parent", z.string()),
  where: reservedArgument("where", queryObject().optional()),
  sort: reservedArgument("sort", z.array(z.string()).optional()),
  include: reservedArgument("include", queryObject().optional()),
  commit: reservedArgument("commit", z.boolean().optional()),
  // an empty planDigest or cursor is refused by its own code, PLAN_STALE or CURSOR_INVALID (ATIP-0019 4.1)
  planDigest: reservedArgument("planDigest", z.string().optional()),
  limit: reservedArgument("limit", z.int().min(1).optional()),
  cursor: reservedArgument("cursor", z.string().optional()),
  all: reservedArgument("all", z.boolean().optional()),
  dryRun: reservedArgument("dryRun", z.boolean().optional()),
  idempotencyKey: reservedArgument(
    "idempotencyKey",
    z.string().regex(new RegExp(IDEMPOTENCY_KEY_PATTERN, "u")).optional(),
  ),
  wait: reservedArgument("wait", z.boolean().optional()),
  timeout: reservedArgument("timeout", z.string().optional()),
} as const;
