// The atip/2 wire shapes in zod, written by hand one-to-one with schema/*.schema.json (the normative shapes; D47).
// `test/wire-parity.test.ts` holds them to the same verdict as the JSON Schemas on every example of examples.
//
// How the draft's keywords are read:
//  - A closed object (`additionalProperties: false`) is `z.strictObject`. One that also has the patternProperty
//    `^x-[a-z][a-z0-9-]*$` is `extensible`: unknown members must be `x-` members, whose values are any JSON.
//  - A pattern is a regular expression with the `u` flag, as the draft reads it. `minLength: 1` counts one code unit
//    where the draft counts one code point: the two agree on whether a string is empty.
//  - `integer` is `Number.isInteger`, as the draft has it (1e300 is an integer); zod's `.int()` stops at 2^53-1.
//  - `uniqueItems` compares scalars (every unique array of these schemas holds strings or scalars) with a `Set`.
//  - An optional member is `z.exactOptional`: absent, never `undefined`, as `exactOptionalPropertyTypes` has it.
//  - `{}` (any value) is `json`, the JSON values: a required `data` is never `undefined`.
//  - `default`, `description` and the other annotations assert nothing; a default is never filled in.
import { z } from "zod";

/** Any JSON value: the open `{}` positions of the schemas (envelope.schema.json `data`, stream-line.schema.json event `data`, a batch item's `data`, an argument's `default`). */
export type Json = null | boolean | number | string | Json[] | { [key: string]: Json };

// ---- building blocks ----

const EXTENSION = /^x-[a-z][a-z0-9-]*$/u;
type Extension = { [key: `x-${string}`]: Json };
type ExtensionConfig = { out: Extension; in: Extension };

/** An object with the patternProperty `^x-[a-z][a-z0-9-]*$` and `additionalProperties: false`: the members of `shape`, and any `x-` members. */
const extensible = <S extends z.core.$ZodShape>(shape: S): z.ZodObject<S, ExtensionConfig> =>
  z.looseObject(shape).superRefine((value, ctx) => {
    const unknownKeys = Object.keys(value).filter(
      (key) => !Object.hasOwn(shape, key) && !EXTENSION.test(key),
    );
    if (unknownKeys.length > 0)
      ctx.addIssue({ code: "unrecognized_keys", keys: unknownKeys, input: value });
  }) as unknown as z.ZodObject<S, ExtensionConfig>;

const json: z.ZodType<Json> = z.json();
/** One value that is not null: `type` is any of string, number, boolean, object, array. */
const nonNull = z.union([
  z.string(),
  z.number(),
  z.boolean(),
  z.array(json),
  z.record(z.string(), json),
]);
const text = z.string().min(1);
const integer = z.number().refine(Number.isInteger, { error: "Invalid input: expected integer" });
const count = integer.min(0);
const list = <T extends z.core.SomeType>(item: T, minItems = 0) => z.array(item).min(minItems);
/** `uniqueItems` of an array of scalars. */
const distinct = <T extends z.core.SomeType>(array: z.ZodArray<T>) =>
  array.refine((items) => new Set(items).size === items.length, {
    error: "Array items must be unique",
  });

const word = z.string().regex(/^[a-z][a-z0-9]*(-[a-z0-9]+)*$/u);
const operationId = z
  .string()
  .max(64)
  .regex(/^[a-z][a-z0-9]*(-[a-z0-9]+)*(\.[a-z][a-z0-9]*(-[a-z0-9]+)*)?$/u);
const argumentName = z.string().regex(/^[a-z][a-z0-9]*([A-Z][a-z0-9]*)*$/u);
const argumentValue = nonNull;
const inputDocument = z.record(argumentName, argumentValue);
const code = z.string().regex(/^[A-Z][A-Z0-9]*(_[A-Z0-9]+)*$/u);
const pointer = z.string().regex(/^(\/([^~/]|~[01])*)*$/u);
const contract = z.literal("atip/2");
const contractVersion = z.string().regex(/^2\.(0|[1-9][0-9]*)$/u);
const schemaVersion = z.string().regex(/^(0|[1-9][0-9]*)\.(0|[1-9][0-9]*)$/u);
const tool = word;
const toolVersion = text;
const outputName = z.string().regex(/^[A-Za-z][A-Za-z0-9]*$/u);
const fieldPath = z
  .string()
  .regex(
    /^([A-Za-z_][A-Za-z0-9_]*|\["(?:[^"\\\u0000]|\\["\\])*"\])(\[\])?((\.[A-Za-z_][A-Za-z0-9_]*|\["(?:[^"\\\u0000]|\\["\\])*"\])(\[\])?)*$/u,
  );
const schemaRef = z.string().regex(/^#\/schemas\/[A-Za-z][A-Za-z0-9]*$/u);

// ---- step.schema.json ----

/** step.schema.json: a runnable next step, an operation id and the arguments to call it with. */
const step = extensible({
  operation: operationId,
  arguments: inputDocument,
  reason: z.exactOptional(text),
});

// ---- error.schema.json ----

const hintText = extensible({ text });
const hintStep = extensible({
  text: z.exactOptional(text),
  operation: operationId,
  arguments: z.exactOptional(inputDocument),
  missing: z.exactOptional(distinct(list(argumentName, 1))),
});
/** error.schema.json `hint`: one sentence, or a step. */
const hint = z.union([hintText, hintStep]);

const errorMembers = {
  code,
  reason: z.exactOptional(code),
  message: text,
  hint: z.exactOptional(hint),
  field: z.exactOptional(pointer),
  expected: z.exactOptional(list(z.string(), 1)),
  received: z.exactOptional(nonNull),
  suggestions: z.exactOptional(list(z.string(), 1)),
};
/** error.schema.json `detail`: one of the several errors of one input. */
const detail = extensible(errorMembers);
/** error.schema.json: the `error` member of a failure envelope. */
const error = extensible({
  ...errorMembers,
  retryable: z.boolean(),
  retryAfter: z.exactOptional(count),
  refused: z.boolean(),
  details: z.exactOptional(list(detail, 2)),
});

// ---- envelope.schema.json ----

/** envelope.schema.json `timestamp`: an RFC 3339 date-time. */
const timestamp = z
  .string()
  .regex(
    /^[0-9]{4}-(0[1-9]|1[0-2])-(0[1-9]|[12][0-9]|3[01])T([01][0-9]|2[0-3]):[0-5][0-9]:([0-5][0-9]|60)(\.[0-9]+)?(Z|[+-]([01][0-9]|2[0-3]):[0-5][0-9])$/u,
  );
/** envelope.schema.json `work`: accepted work and every answer of its monitor. */
const work = extensible({
  id: text,
  state: z.enum(["working", "done", "failed", "cancelled"]),
  createdAt: timestamp,
  updatedAt: timestamp,
});
/** envelope.schema.json `warning`: a warning of an answer. */
const warning = z.strictObject({ code, message: text, field: z.exactOptional(pointer) });
/** envelope.schema.json `page`: paging. */
const page = z.strictObject({
  returned: count,
  nextCursor: z.exactOptional(text),
  total: z.exactOptional(count),
});
/** envelope.schema.json `truncated`: an answer cut by size. */
const truncated = z.strictObject({
  path: pointer,
  kept: count,
  total: z.exactOptional(count),
  bytes: z.exactOptional(count),
  maxBytes: z.exactOptional(count),
});

const metaShape = {
  operation: z.exactOptional(operationId),
  contract,
  contractVersion,
  schemaVersion,
  tool,
  toolVersion,
  output: z.exactOptional(outputName),
  context: z.exactOptional(
    z.record(z.string().regex(/^([a-z][a-zA-Z0-9]*|x-[a-z][a-z0-9-]*)$/u), nonNull),
  ),
  next: z.exactOptional(z.array(step)),
  work: z.exactOptional(work),
  warnings: z.exactOptional(list(warning, 1)),
  coverage: z.exactOptional(z.record(z.string(), json)),
  page: z.exactOptional(page),
  fields: z.exactOptional(distinct(list(fieldPath, 1))),
  truncated: z.exactOptional(truncated),
};
/** envelope.schema.json `meta`: the metadata of every answer. */
const meta = extensible(metaShape);
/** envelope.schema.json `success`: `ok` true, the output, its metadata. */
const success = z.strictObject({ ok: z.literal(true), data: json, meta });
/** envelope.schema.json `failure`: `ok` false, the error, the partial output of an operation that ran (never on a refusal), the metadata. */
const failure = z.strictObject({ ok: z.literal(false), error, data: z.exactOptional(json), meta });
/** envelope.schema.json: the document every operation answers on every binding. */
const envelope = z.discriminatedUnion("ok", [success, failure]);

// ---- registry-entry.schema.json and warning-entry.schema.json ----

/** registry-entry.schema.json `reason`: one situation under a registered code. */
const reasonEntry = extensible({ reason: code, meaning: text, fix: text });
/** registry-entry.schema.json: one row of a tool's error registry. */
const registryEntry = extensible({
  code,
  refused: z.boolean(),
  retryable: z.boolean(),
  verdict: z.exactOptional(z.boolean()),
  meaning: text,
  fix: text,
  reasons: z.exactOptional(list(reasonEntry, 1)),
});
/** warning-entry.schema.json: one row of a tool's warning registry. */
const warningEntry = extensible({ code, meaning: text, fix: text });

// ---- catalog.schema.json ----

const effect = z.enum(["read", "write", "destructive"]);
const idempotency = z.enum(["replay-safe", "content-keyed", "appends", "once"]);
const jsonType = z.enum(["null", "boolean", "object", "array", "number", "string", "integer"]);
const scalar = z.union([z.null(), z.boolean(), z.number(), z.string()]);

// A recursive shape: each reference to itself is a getter, as zod 4 has it.
const domainNode = z.strictObject({
  minimum: z.exactOptional(z.number()),
  maximum: z.exactOptional(z.number()),
  exclusiveMinimum: z.exactOptional(z.number()),
  exclusiveMaximum: z.exactOptional(z.number()),
  multipleOf: z.exactOptional(z.number().gt(0)),
  minLength: z.exactOptional(count),
  maxLength: z.exactOptional(count),
  pattern: z.exactOptional(z.string().regex(/^\^.*\$$/u)),
  type: z.exactOptional(z.union([jsonType, distinct(list(jsonType, 1))])),
  enum: z.exactOptional(distinct(list(scalar, 1))),
  const: z.exactOptional(scalar),
  get properties() {
    return z.exactOptional(z.record(z.string(), domainNode));
  },
  required: z.exactOptional(distinct(list(z.string()))),
  get additionalProperties() {
    return z.exactOptional(z.union([z.boolean(), domainNode]));
  },
  get items() {
    return z.exactOptional(domainNode);
  },
  title: z.exactOptional(z.string()),
  description: z.exactOptional(z.string()),
  $comment: z.exactOptional(z.string()),
  format: z.exactOptional(z.string()),
});
/** catalog.schema.json `domain`: the interoperable domain profile of an argument, at least one keyword. */
const domain = domainNode.refine((node) => Object.keys(node).length >= 1, {
  error: "Too small: expected object to have >=1 properties",
});

const cli = extensible({
  position: z.exactOptional(count),
  variadic: z.exactOptional(z.boolean()),
  short: z.exactOptional(z.string().regex(/^[a-zA-Z]$/u)),
  valueName: z.exactOptional(z.string().regex(/^[A-Z0-9_|:=@.-]*[A-Z][A-Z0-9_|:=@.-]*$/u)),
  env: z.exactOptional(z.string().regex(/^[A-Z][A-Z0-9_]*$/u)),
  commaList: z.exactOptional(z.boolean()),
  count: z.exactOptional(z.boolean()),
}).refine((value) => Object.keys(value).length >= 1, {
  error: "Too small: expected object to have >=1 properties",
});

const possibleValues = distinct(list(z.string(), 1));
const argumentMembers = {
  name: argumentName,
  default: z.exactOptional(json),
  defaultNote: z.exactOptional(text),
  domain: z.exactOptional(domain),
  help: text,
  cli: z.exactOptional(cli),
};
/** catalog.schema.json `argument`: one argument; the value types are closed branches (`enum` has `possibleValues`, no other type has them; `boolean` is never required or repeatable). */
const argument = z.union([
  extensible({
    ...argumentMembers,
    valueType: z.exactOptional(z.enum(["integer", "number", "string", "path", "json"])),
    required: z.exactOptional(z.boolean()),
    repeatable: z.exactOptional(z.boolean()),
  }),
  extensible({
    ...argumentMembers,
    valueType: z.literal("enum"),
    possibleValues,
    required: z.exactOptional(z.boolean()),
    repeatable: z.exactOptional(z.boolean()),
  }),
  extensible({
    ...argumentMembers,
    valueType: z.literal("boolean"),
    required: z.exactOptional(z.literal(false)),
    repeatable: z.exactOptional(z.literal(false)),
  }),
]);

const constraint = z.union([
  extensible({
    rule: z.enum(["atLeastOne", "exactlyOne", "atMostOne"]),
    names: distinct(list(argumentName, 2)),
    code: z.exactOptional(code),
    help: z.exactOptional(text),
  }),
  extensible({
    rule: z.literal("requires"),
    if: z.strictObject({
      name: argumentName,
      in: z.exactOptional(distinct(list(z.union([z.string(), z.number()]), 1))),
    }),
    require: distinct(list(argumentName, 1)),
    code: z.exactOptional(code),
    help: z.exactOptional(text),
  }),
  extensible({
    rule: z.literal("forbids"),
    if: z.strictObject({
      name: argumentName,
      in: z.exactOptional(distinct(list(z.union([z.string(), z.number()]), 1))),
    }),
    forbid: distinct(list(argumentName, 1)),
    code: z.exactOptional(code),
    help: z.exactOptional(text),
  }),
]);
const validator = extensible({
  arguments: distinct(list(argumentName, 1)),
  code,
  description: text,
});

const when = text;
const outputSchemaVersion = z.exactOptional(schemaVersion);
/** catalog.schema.json `output`: one form an operation answers, a `report` (the default), a `stream` or an `artifact`. */
const output = z.union([
  extensible({
    kind: z.exactOptional(z.literal("report")),
    schemaRef,
    schemaVersion: outputSchemaVersion,
    batch: z.exactOptional(z.boolean()),
    when: z.exactOptional(when),
    fields: z.exactOptional(
      z.strictObject({
        records: pointer,
        paths: distinct(list(fieldPath, 1)),
        keep: z.exactOptional(distinct(list(fieldPath))),
        default: z.exactOptional(distinct(list(fieldPath, 1))),
      }),
    ),
  }),
  extensible({
    kind: z.literal("stream"),
    schemaRef,
    eventRef: schemaRef,
    schemaVersion: outputSchemaVersion,
    when: z.exactOptional(when),
  }),
  extensible({
    kind: z.literal("artifact"),
    schemaRef,
    mediaType: z.string().regex(/^[a-z]+\/[a-zA-Z0-9.+-]+$/u),
    schemaVersion: outputSchemaVersion,
    when: z.exactOptional(when),
  }),
]);

const input = z.strictObject({
  batch: z.exactOptional(z.boolean()),
  maxBytes: integer.min(1),
  maxItems: z.exactOptional(integer.min(1)),
});

/** catalog.schema.json `on`: what a custom action of a collection acts on. */
const on = z.enum(["collection", "item"]);
/** catalog.schema.json `treeEntry`: one operation of the tree or of a collection document. */
const treeEntry = extensible({
  operation: operationId,
  summary: text,
  effect,
  on: z.exactOptional(on),
});

const operator = z.enum([
  "$eq",
  "$ne",
  "$lt",
  "$lte",
  "$gt",
  "$gte",
  "$in",
  "$nin",
  "$exists",
  "$contains",
  "$startsWith",
]);
const queryFieldMembers = {
  name: z.string(),
  domain: z.exactOptional(domain),
  repeatable: z.exactOptional(z.boolean()),
  operators: distinct(list(operator, 1)),
  sortable: z.exactOptional(z.boolean()),
  help: text,
};
/** catalog.schema.json `queryField`: a field `where` and `sort` may name; an `enum` field has `possibleValues`, no other has. */
const queryField = z.union([
  extensible({
    ...queryFieldMembers,
    valueType: z.exactOptional(z.enum(["boolean", "integer", "number", "string"])),
  }),
  extensible({ ...queryFieldMembers, valueType: z.literal("enum"), possibleValues }),
]);
/** catalog.schema.json `queryRelation`: a relation `include` may name. */
const queryRelation = extensible({
  name: z.string().regex(/^[A-Za-z_][A-Za-z0-9_]*$/u),
  collection: word,
  many: z.exactOptional(z.boolean()),
  maxLimit: z.exactOptional(integer.min(1)),
  fields: z.exactOptional(distinct(list(fieldPath, 1))),
});
const atLeastOne = integer.min(1);
/** catalog.schema.json `queryLimits`: the bounds of a query. */
const queryLimits = extensible({
  depth: atLeastOne,
  conditions: atLeastOne,
  listItems: atLeastOne,
  maxLimit: atLeastOne,
});
/** catalog.schema.json `query`: the query registry of a collection (ATIP-0031 and ATIP-0032). */
const query = extensible({
  defaultSort: z.exactOptional(distinct(list(z.string().min(1), 1))),
  fields: list(queryField, 1),
  relations: z.exactOptional(list(queryRelation, 1)),
  limits: queryLimits,
});

const collectionMembers = {
  collection: word,
  summary: text,
  parent: z.exactOptional(word),
  singleton: z.exactOptional(z.boolean()),
  item: z.exactOptional(schemaRef),
  query: z.exactOptional(query),
};
/** catalog.schema.json `collectionSummary`: one collection of the tree. */
const collectionSummary = extensible(collectionMembers);

const tree = extensible({
  kind: z.literal("tree"),
  binding: z.enum(["cli", "http", "mcp"]),
  level: z.enum(["L1", "L2"]),
  surface: z.string().regex(/^v[1-9][0-9]*$/u),
  arguments: z.exactOptional(list(argument, 1)),
  collections: z.exactOptional(list(collectionSummary, 1)),
  query: z.exactOptional(text),
  operations: list(treeEntry),
});
/** catalog.schema.json `collection`: a collection's document, its operations in declared order. */
const collection = extensible({
  kind: z.literal("collection"),
  ...collectionMembers,
  operations: list(treeEntry, 1),
});
const operation = extensible({
  kind: z.literal("operation"),
  operation: operationId,
  summary: text,
  effect,
  on: z.exactOptional(on),
  idempotency: z.exactOptional(idempotency),
  effectNote: z.exactOptional(text),
  async: z.exactOptional(extensible({ monitor: operationId })),
  arguments: z.exactOptional(list(z.union([argument, argumentName]), 1)),
  constraints: z.exactOptional(list(constraint, 1)),
  validators: z.exactOptional(list(validator, 1)),
  errors: z.exactOptional(distinct(list(code, 1))),
  outputs: list(output, 1),
  input,
  examples: list(inputDocument, 1),
});

/** `schemas`: JSON Schemas keyed by name, at least one. */
const schemaMap = z
  .record(outputName, z.union([z.boolean(), z.record(z.string(), json)]))
  .refine((map) => Object.keys(map).length >= 1, {
    error: "Too small: expected object to have >=1 properties",
  });
/** catalog.schema.json `schemas`: the JSON Schemas an operation document's refs reach, the derived `Input` schema, and the `rejects` of its validators. */
const schemas = z.strictObject({
  kind: z.literal("schemas"),
  operation: operationId,
  schemas: schemaMap,
  rejects: z.exactOptional(list(list(inputDocument, 1), 1)),
});
/** catalog.schema.json `errors`: the error registry. */
const errors = z.strictObject({ kind: z.literal("errors"), errors: list(registryEntry, 1) });

/** catalog.schema.json `data`: one of the eight documents `data.kind` selects. */
const catalogData = z.discriminatedUnion("kind", [
  tree,
  collection,
  operation,
  schemas,
  errors,
  z.strictObject({ kind: z.literal("error"), error: registryEntry }),
  z.strictObject({ kind: z.literal("warnings"), warnings: list(warningEntry) }),
  z.strictObject({ kind: z.literal("warning"), warning: warningEntry }),
]);
/** catalog.schema.json: a successful answer of the `schema` operation, a success envelope whose `meta.operation` is `schema`. */
const schemaAnswer = z.strictObject({
  ok: z.literal(true),
  data: catalogData,
  meta: extensible({ ...metaShape, operation: z.literal("schema") }),
});

// ---- batch-report.schema.json ----

const batchIndex = count;
/** batch-report.schema.json `item`: a closed branch of its status, `written` or `unchanged` with data, `failed` with its error, `skipped`. */
const batchItem = z.discriminatedUnion("status", [
  z.strictObject({ index: batchIndex, status: z.enum(["written", "unchanged"]), data: json }),
  z.strictObject({ index: batchIndex, status: z.literal("failed"), error }),
  z.strictObject({ index: batchIndex, status: z.literal("skipped") }),
]);
/** batch-report.schema.json: the shape every batch output's data shares. */
const batchReport = z.strictObject({ items: list(batchItem, 1) });

// ---- stream-line.schema.json ----

/** stream-line.schema.json `start`: the first line of a stream. */
const start = extensible({
  type: z.literal("start"),
  contract,
  contractVersion,
  tool,
  toolVersion,
  operation: operationId,
  schemaVersion,
  output: z.exactOptional(outputName),
});
/** Single-line event.id pattern (ATIP-0045 1.1): non-empty string with no CR, LF, or NUL. */
export const STREAM_EVENT_ID_PATTERN = /^[^\r\n\0]+$/;

/** Whether `id` is a valid ATIP-0045 1.1 stream `event.id`. */
export const isValidStreamEventId = (id: string): boolean =>
  id.length > 0 && STREAM_EVENT_ID_PATTERN.test(id);

/** stream-line.schema.json `event`: one event of a stream; its `data` follows the output's eventRef. */
const event = extensible({
  type: z.literal("event"),
  id: z.exactOptional(z.string().min(1).regex(STREAM_EVENT_ID_PATTERN)),
  data: json,
});
/** stream-line.schema.json `end`: the last line of a stream, carrying the answer's envelope. */
const end = z.strictObject({ type: z.literal("end"), result: envelope });
/** stream-line.schema.json: one line of a stream output. */
const streamLine = z.discriminatedUnion("type", [start, event, end]);

// ---- guide.schema.json and cli-input.schema.json ----

/** guide.schema.json: the `data` of the guide operation `skills.get`. */
const guide = extensible({
  id: word.max(64),
  description: text.max(1024),
  text,
  full: z.exactOptional(z.boolean()),
});

/** cli-input.schema.json `document`: the six control arguments are flags on the CLI and never keys of `--input`. */
const CONTROL_ARGUMENTS: ReadonlyArray<string> = [
  "commit",
  "planDigest",
  "limit",
  "cursor",
  "all",
  "fields",
];
const cliDocument = z.record(
  argumentName.refine((name) => !CONTROL_ARGUMENTS.includes(name), {
    error: "Invalid input: a control argument is a flag, never a key of --input",
  }),
  argumentValue,
);
/** cli-input.schema.json: what every `--input` value parses to, one input document or a non-empty array of them. */
const cliInput = z.union([cliDocument, list(cliDocument, 1)]);

/** The atip/2 wire shapes, one per contract in schema: envelope.schema.json, error.schema.json, step.schema.json, registry-entry.schema.json, warning-entry.schema.json, catalog.schema.json, batch-report.schema.json, stream-line.schema.json, guide.schema.json, cli-input.schema.json. */
export const Wire = {
  envelope,
  success,
  failure,
  meta,
  work,
  page,
  truncated,
  warning,
  error,
  detail,
  hint,
  step,
  registryEntry,
  reasonEntry,
  warningEntry,
  schemaAnswer,
  catalogData,
  tree,
  treeEntry,
  collection,
  collectionSummary,
  operation,
  argument,
  output,
  schemas,
  errors,
  batchReport,
  batchItem,
  streamLine,
  start,
  event,
  end,
  guide,
  cliInput,
} as const;

/** envelope.schema.json: the success or failure envelope. */
export type Envelope = z.output<typeof Wire.envelope>;
/** envelope.schema.json `success`. */
export type SuccessEnvelope = z.output<typeof Wire.success>;
/** envelope.schema.json `failure`. */
export type FailureEnvelope = z.output<typeof Wire.failure>;
/** envelope.schema.json `meta`. */
export type Meta = z.output<typeof Wire.meta>;
/** envelope.schema.json `work`. */
export type Work = z.output<typeof Wire.work>;
/** envelope.schema.json `page`. */
export type Page = z.output<typeof Wire.page>;
/** envelope.schema.json `truncated`. */
export type Truncated = z.output<typeof Wire.truncated>;
/** envelope.schema.json `warning`. */
export type Warning = z.output<typeof Wire.warning>;
/** error.schema.json: the `error` member of a failure envelope. */
export type ErrorObject = z.output<typeof Wire.error>;
/** error.schema.json `detail`. */
export type ErrorDetail = z.output<typeof Wire.detail>;
/** error.schema.json `hint`: `{text}` or a step. */
export type Hint = z.output<typeof Wire.hint>;
/** step.schema.json: an operation id and its arguments. */
export type Step = z.output<typeof Wire.step>;
/** registry-entry.schema.json: one row of the error registry. */
export type RegistryEntry = z.output<typeof Wire.registryEntry>;
/** registry-entry.schema.json `reason`: one situation under a code. */
export type ReasonEntry = z.output<typeof Wire.reasonEntry>;
/** warning-entry.schema.json: one row of the warning registry. */
export type WarningEntry = z.output<typeof Wire.warningEntry>;
/** catalog.schema.json `data`: one of the eight documents of a `schema` answer. */
export type CatalogData = z.output<typeof Wire.catalogData>;
/** catalog.schema.json `tree`. */
export type Tree = z.output<typeof Wire.tree>;
/** catalog.schema.json `treeEntry`: an operation's entry of the tree or of a collection. */
export type TreeEntry = z.output<typeof Wire.treeEntry>;
/** catalog.schema.json `collection`. */
export type CollectionDocument = z.output<typeof Wire.collection>;
/** catalog.schema.json `collectionSummary`. */
export type CollectionSummary = z.output<typeof Wire.collectionSummary>;
/** catalog.schema.json `operation`. */
export type OperationDocument = z.output<typeof Wire.operation>;
/** catalog.schema.json `argument`. */
export type ArgumentObject = z.output<typeof Wire.argument>;
/** catalog.schema.json `output`: a report, a stream or an artifact. */
export type Output = z.output<typeof Wire.output>;
/** catalog.schema.json `schemas`. */
export type SchemasDocument = z.output<typeof Wire.schemas>;
/** batch-report.schema.json: the data of a batch output. */
export type BatchReport = z.output<typeof Wire.batchReport>;
/** batch-report.schema.json `item`. */
export type BatchItem = z.output<typeof Wire.batchItem>;
/** stream-line.schema.json: a `start`, `event` or `end` line. */
export type StreamLine = z.output<typeof Wire.streamLine>;
/** stream-line.schema.json `start`. */
export type StartLine = z.output<typeof Wire.start>;
/** stream-line.schema.json `event`. */
export type EventLine = z.output<typeof Wire.event>;
/** stream-line.schema.json `end`. */
export type EndLine = z.output<typeof Wire.end>;
/** guide.schema.json: the data of `skills.get`. */
export type Guide = z.output<typeof Wire.guide>;
/** cli-input.schema.json: one input document or a batch of them. */
export type CliInput = z.output<typeof Wire.cliInput>;

/** The problems of `value` against a wire shape (any shape of schema): empty when it passes, else one line per zod issue, `<RFC 6901 pointer, "/" for the document> <message>`. */
export const wireProblems = (schema: z.ZodType, value: unknown): ReadonlyArray<string> => {
  const result = schema.safeParse(value);
  if (result.success) return [];
  return result.error.issues.map((issue) => {
    const at = issue.path
      .map((segment) => `/${String(segment).replaceAll("~", "~0").replaceAll("/", "~1")}`)
      .join("");
    return `${at === "" ? "/" : at} ${issue.message}`;
  });
};
