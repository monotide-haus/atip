/**
 * `@monotide/atip/zod`: zod 4 as an operation's schema library. The adapter reads a zod schema through Standard
 * Schema and `z.toJSONSchema`; the argument helpers give the reserved arguments in their fixed shapes, `path` and `json`
 * arguments, and shared arguments, as zod schemas. Metadata is `.meta({ description, cli, defaultNote })` or
 * `.describe(...)`.
 */
import { z } from "zod";
import type { Json, JsonObject } from "./json.ts";
import {
  fromStandard,
  IDEMPOTENCY_KEY_PATTERN,
  type JsonSchemaForm,
  type SchemaAdapter,
  TAG_KEY,
  type Tag,
} from "./schema-adapter.ts";
import { checkValue } from "./schema-check.ts";

const isZod = (value: unknown): value is z.ZodType => value instanceof z.ZodType;

type ZodCheck = { readonly _zod: { readonly def: { readonly check: string } } };

const member = (schema: z.ZodType, key: string): z.ZodType | undefined => {
  const value: unknown = Reflect.get(schema._zod.def, key);
  return isZod(value) ? value : undefined;
};

/**
 * The first check of `schema` its input-side JSON Schema leaves out: a `.refine()` anywhere, and any check after a
 * transformation (the `out` side of a `.transform()` or `.pipe()`), which JSON Schema of the input never sees.
 */
const unpublishedCheck = (schema: z.ZodType, decoded: boolean): string | undefined => {
  const checks: ReadonlyArray<ZodCheck> = Reflect.get(schema._zod.def, "checks") ?? [];
  if (checks.some((check) => check._zod.def.check === "custom")) return "a .refine() check";
  const after = checks[0];
  if (decoded && after !== undefined)
    return `a ${after._zod.def.check} check after a .transform() or .pipe()`;
  // the wrapped schema (optional, default, …) and an array's element are on the same side; a pipe's out is decoded
  const sides: ReadonlyArray<readonly [z.ZodType | undefined, boolean]> = [
    [member(schema, "innerType"), decoded],
    [member(schema, "element"), decoded],
    [member(schema, "in"), decoded],
    [member(schema, "out"), true],
  ];
  for (const [child, side] of sides) {
    const found = child === undefined ? undefined : unpublishedCheck(child, side);
    if (found !== undefined) return found;
  }
  return undefined;
};

export const zodAdapter: SchemaAdapter = {
  library: "zod",
  owns: isZod,
  decode: (schema, value) =>
    fromStandard("zod", (schema as z.ZodType)["~standard"].validate(value)),
  jsonSchema: (schema, use): JsonSchemaForm => {
    const options = {
      target: "draft-2020-12",
      io: use === "argument" ? "input" : "output",
      unrepresentable: "any",
    } as const;
    const json = z.toJSONSchema(schema as z.ZodType, options) as Record<string, Json>;
    const defs = json["$defs"];
    delete json["$schema"];
    delete json["$defs"];
    return { root: json, defs: (defs ?? {}) as Record<string, JsonObject> };
  },
  fields: (schema) =>
    schema instanceof z.ZodObject
      ? Object.entries(schema.shape as Record<string, unknown>)
      : undefined,
  objectOf: (name, field) => z.object({ [name]: field as z.ZodType }),
  // zod's JSON Schema carries the metadata itself
  metadata: () => ({}),
  unpublished: (field) => unpublishedCheck(field as z.ZodType, false),
};

const tagged = <S extends z.ZodType>(schema: S, tag: Tag): S =>
  schema.meta({ [TAG_KEY]: tag as unknown as Json }) as S;

/**
 * An argument shared by several operations (ATIP-0022 3.1 `tree.arguments`): every operation that uses it refers to it by
 * name. An operation that changes it (`.optional()`, another default) declares a schema of its own instead.
 */
export const sharedArgument = <S extends z.ZodType>(name: string, schema: S): S =>
  tagged(schema, { kind: "shared", name });

/** A `path` argument (ATIP-0019 1.1): a string naming a file-system path, only in catalogs whose caller shares the files. */
export const pathArgument = (): z.ZodString => tagged(z.string(), { kind: "path" });

/** A `json` argument (ATIP-0019 1.1): any JSON value but a top-level `null`, restricted by `domain` (ATIP-0020 2). */
export const jsonArgument = (domain: JsonObject = {}): z.ZodType<Json> =>
  tagged(
    z.custom<Json>(
      (value) =>
        value !== null &&
        value !== undefined &&
        checkValue(value as Json, { ...domain }) === undefined,
    ),
    { kind: "json", domain },
  );

const reservedArgument = <S extends z.ZodType>(name: string, schema: S): S =>
  tagged(schema, { kind: "reserved", name });

/** A `where` or `include` value: a JSON object, checked in full against the collection's query registry (ATIP-0031 and ATIP-0032). */
const queryObject = () =>
  z.custom<JsonObject>(
    (value) => typeof value === "object" && value !== null && !Array.isArray(value),
  );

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
