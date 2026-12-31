/**
 * One defined operation in the CLI catalog: its document, its full argument set and its `schemas` answer (ATIP-0022 5
 * and 6), checked against the shape rules of the standard verbs (ATIP-0018 1).
 */
import type { CatalogOperation } from "../catalog.ts";
import type { AnyDefinedError, CoreCode } from "../codes.ts";
import type { CollectionSpec, QueryRegistry, Relation } from "../collection.ts";
import { type FieldsDeclaration, reachable, refName } from "../fields.ts";
import { type AnyArgument, deriveInput } from "../input.ts";
import { isJsonObject, isString, type Json, type JsonObject, sameJson } from "../json.ts";
import {
  type AnyOperation,
  type AnyOutput,
  type ArgumentDocument,
  RESERVED,
  reservedDocument,
  splitId,
} from "../operation.ts";
import { type QueryScope, querySchemas, type RelationTarget } from "../query.ts";
import { type ArgumentEntry, argumentEntries, assertPublishable, outputJson } from "../schemas.ts";
import { GUIDE_FIELDS } from "./builtins.ts";
import { assertCreatedId } from "./created.ts";
import type { OperationDocument, OutputDocument } from "./documents.ts";

/** The codes an operation document leaves implied (ATIP-0022 5.2), CLI-only ones included. */
export const impliedCodes = (
  document: JsonObject,
  args: ReadonlyArray<Pick<AnyArgument, "name">>,
): ReadonlyArray<CoreCode> => {
  const names = new Set(args.map((argument) => argument.name));
  const input = isJsonObject(document["input"]) ? document["input"] : {};
  const codes: Array<CoreCode> = [
    "INPUT_INVALID",
    "INPUT_CONFLICT",
    "INPUT_TOO_LARGE",
    "OPERATION_NOT_FOUND",
    "OPERATION_REQUIRED",
    "AUTHENTICATION_REQUIRED",
    "INTERNAL",
  ];
  if (names.has("commit") || names.has("planDigest")) codes.push("PLAN_STALE");
  if (names.has("cursor")) codes.push("CURSOR_INVALID");
  if (names.has("idempotencyKey")) codes.push("IDEMPOTENCY_KEY_CONFLICT");
  if (input["batch"] === true) codes.push("BATCH_INCOMPLETE");
  return codes;
};

const outputDocument = (output: AnyOutput): OutputDocument => {
  const common = {
    ...(output.schemaVersion === undefined || output.schemaVersion === "1.0"
      ? {}
      : { schemaVersion: output.schemaVersion }),
    ...(output.when === undefined ? {} : { when: output.when }),
  };
  if (output.kind === "stream")
    return {
      kind: "stream",
      schemaRef: `#/schemas/${output.name}`,
      eventRef: `#/schemas/${output.eventName}`,
      ...common,
    };
  if (output.kind === "artifact")
    return {
      kind: "artifact",
      schemaRef: `#/schemas/${output.name}`,
      mediaType: output.mediaType,
      ...common,
    };
  return {
    schemaRef: `#/schemas/${output.name}`,
    ...common,
    ...(output.fields === undefined ? {} : { fields: output.fields }),
  };
};

/** Whether an operation acts on one item of a non-singleton collection (ATIP-0018 1.5). */
export const isItemOperation = (
  id: string,
  on: string | undefined,
  collection: CollectionSpec | undefined,
): boolean => {
  if (collection === undefined || collection.singleton === true) return false;
  const verb = splitId(id).verb;
  return verb === "get" || verb === "update" || verb === "delete" || on === "item";
};

/** The `fields` a collection's items declare: its list output's, else its get output's (ATIP-0032 2 rule 2). */
const itemFields = (
  operations: ReadonlyArray<AnyOperation<unknown>>,
  collection: string,
): FieldsDeclaration | undefined => {
  for (const verb of ["list", "get"]) {
    const operation = operations.find(
      (candidate) => candidate.spec.operation === `${collection}.${verb}`,
    );
    const outputs: ReadonlyArray<AnyOutput> = operation?.spec.outputs ?? [];
    for (const output of outputs)
      if (output.kind === "report" && output.fields !== undefined) return output.fields;
  }
  return collection === "skills" ? GUIDE_FIELDS : undefined;
};

export interface Context<R = unknown> {
  readonly shared: ReadonlyMap<string, ArgumentDocument>;
  readonly collections: ReadonlyMap<string, CollectionSpec>;
  readonly operations: ReadonlyArray<AnyOperation<R>>;
}

/** The registry scope of a collection's operations (ATIP-0031 and ATIP-0032), when the collection declares `query`. */
const scopeOf = <R>(
  context: Context<R>,
  collection: CollectionSpec | undefined,
): QueryScope | undefined => {
  const query = collection?.query;
  if (collection === undefined || query === undefined) return undefined;
  return {
    collection: collection.collection,
    query,
    target: (relation: Relation): RelationTarget => {
      const target = context.collections.get(relation.collection);
      const fields = itemFields(context.operations, relation.collection);
      return {
        ...(target?.query === undefined ? {} : { query: target.query }),
        ...(fields === undefined
          ? {}
          : { fields: { keep: fields.keep ?? [], paths: fields.paths } }),
      };
    },
  };
};

/** One defined operation in the CLI catalog. */
export const catalogOperation = <R>(
  definition: AnyOperation<R>,
  context: Context<R>,
): CatalogOperation<R> => {
  const spec = definition.spec;
  const id: string = spec.operation;
  const { collection: name, verb } = splitId(id);
  const collection = name === undefined ? undefined : context.collections.get(name);
  if (name !== undefined && collection === undefined)
    throw new Error(`${id}: its collection ${name} is not declared in defineTool({ collections })`);
  const item = isItemOperation(id, spec.on, collection);
  const query: QueryRegistry | undefined = collection?.query;
  const { entries } = argumentEntries(spec.input, id);
  const resolve = (entry: ArgumentEntry): AnyArgument => {
    if (typeof entry !== "string") return entry;
    const shared = context.shared.get(entry);
    if (shared !== undefined) return shared;
    const required = (entry === "id" && item) || entry === "parent";
    const cli =
      entry === "id" && item ? { position: 0 } : entry === "sort" ? { commaList: true } : undefined;
    // a reserved argument has no `help`: its members, `required` and `cli`
    return {
      ...reservedDocument(entry),
      ...(required ? { required: true as const } : {}),
      ...(cli === undefined ? {} : { cli }),
    };
  };
  const args = entries.map(resolve);
  const names = args.map((argument) => argument.name);
  const own = (argument: string) =>
    entries.some((entry) => typeof entry !== "string" && entry.name === argument);
  if (item && (!names.includes("id") || own("id")))
    throw new Error(
      `${id}: an operation on one item takes the reserved argument id, as reserved.id (ATIP-0018 1.5)`,
    );
  // a shared argument named id comes back from `resolve` as it was declared: the reserved shape of id on an item is required
  if (item && args.some((argument) => argument.name === "id" && argument.required !== true))
    throw new Error(
      `${id}: the argument id of an operation on one item is required (ATIP-0018 1.5 and 2, ATIP-0019 4.1)`,
    );
  if (collection?.singleton === true && names.includes("id"))
    throw new Error(`${id}: an operation of a singleton takes no id (ATIP-0018 1.2)`);
  if (collection?.parent !== undefined && (!names.includes("parent") || own("parent")))
    throw new Error(
      `${id}: every operation of a collection with a parent takes the reserved argument parent (ATIP-0018 1.2)`,
    );
  if (collection?.parent === undefined && names.includes("parent"))
    throw new Error(`${id}: parent is taken only in a collection with a parent (ATIP-0018 1.2)`);
  for (const reserved of ["where", "sort", "include"])
    if (names.includes(reserved) && (query === undefined || spec.effect !== "read"))
      throw new Error(
        `${id}: ${reserved} is taken by a read operation of a collection that declares query (ATIP-0031 1.1)`,
      );
  if (names.includes("include") && (query?.relations ?? []).length === 0)
    throw new Error(
      `${id}: include is taken only where the collection declares query.relations (ATIP-0031 1.1)`,
    );
  for (const argument of args) {
    const fixed = RESERVED[argument.name];
    if (fixed !== undefined && (argument.valueType ?? "string") !== fixed.valueType)
      throw new Error(
        `${id}: the reserved argument ${argument.name} keeps its value type ${fixed.valueType} (ATIP-0019 4.1)`,
      );
  }
  const outputs: ReadonlyArray<AnyOutput> = spec.outputs;
  if (outputs.some((output) => output.kind === "report" && output.fields !== undefined)) {
    if (names.includes("fields"))
      throw new Error(
        `${id}: fields is implied by an output's fields and not declared (ATIP-0019 5.1)`,
      );
    args.push(reservedDocument("fields"));
  }
  const schemas: Record<string, Json> = {};
  for (const [schemaName, schema] of Object.entries(spec.schemas ?? {})) {
    assertPublishable(schema, `${id}: schema ${schemaName}`);
    schemas[schemaName] = schema;
  }
  // the names the `$defs` of a written schema take: each has one schema, or a `$ref` to it reads another (ATIP-0022 6.1)
  const lifted = new Set<string>();
  const nameTaken = (name: string) =>
    new Error(
      `${id}: the $ref #/$defs/${name} cannot be published: the operation's schemas hold another ${name} (ATIP-0022 6.1); name the schema in spec.schemas, under a name of its own, and refer to it as #/schemas/<Name>`,
    );
  const publish = (outputName: string, schema: AnyOutput["schema"]): void => {
    const where = `${id}: output schema ${outputName}`;
    const json = outputJson(schema, where, spec.schemas ?? {});
    if (json.written) for (const name of Object.keys(json.named)) lifted.add(name);
    for (const [name, published] of [
      ...Object.entries(json.named),
      [outputName, json.root] as const,
    ]) {
      if (lifted.has(name) && Object.hasOwn(schemas, name) && !sameJson(schemas[name], published))
        throw nameTaken(name);
      schemas[name] = published;
    }
  };
  for (const output of outputs) {
    publish(output.name, output.schema);
    if (output.kind === "stream") publish(output.eventName, output.event);
  }
  if (spec.batch !== undefined) publish(spec.batch.name, spec.batch.schema);
  const documents: ReadonlyArray<OutputDocument> = [
    ...outputs.map(outputDocument),
    ...(spec.batch === undefined
      ? []
      : [
          {
            schemaRef: `#/schemas/${spec.batch.name}`,
            batch: true,
            ...(spec.batch.when === undefined ? {} : { when: spec.batch.when }),
          },
        ]),
  ];
  const roots = documents
    .flatMap((output) => [output.schemaRef, output.eventRef])
    .filter(isString)
    .map(refName);
  for (const root of roots)
    if (!Object.hasOwn(schemas, root)) throw new Error(`${id}: no schema ${root}`);
  if (collection !== undefined && verb === "create" && spec.async === undefined)
    assertCreatedId(id, outputs, schemas, names.includes("dryRun"));
  const keep = reachable(schemas, roots);
  const validators = spec.validators ?? [];
  const input = {
    ...(spec.batch === undefined ? {} : { batch: true }),
    maxBytes: spec.maxBytes ?? 65536,
    ...(spec.batch === undefined ? {} : { maxItems: spec.batch.maxItems }),
  };
  const implied = impliedCodes({ input }, args);
  const errors: Array<string> = [];
  for (const code of [
    ...(spec.errors ?? []).map((error: AnyDefinedError) => error.code),
    ...validators.map((validator) => validator.error.code),
    ...(spec.reconciliation === undefined ? [] : [spec.reconciliation.error.code]),
    ...(spec.constraints ?? []).flatMap((constraint) =>
      constraint.code === undefined ? [] : [constraint.code],
    ),
  ])
    if (!implied.some((known) => known === code) && !errors.includes(code)) errors.push(code);
  const document: OperationDocument = {
    kind: "operation",
    operation: id,
    summary: spec.summary,
    effect: spec.effect,
    ...(spec.on === undefined ? {} : { on: spec.on }),
    ...(spec.idempotency === undefined ? {} : { idempotency: spec.idempotency }),
    ...(spec.effectNote === undefined ? {} : { effectNote: spec.effectNote }),
    ...(spec.async === undefined ? {} : { async: { monitor: spec.async.monitor } }),
    ...(spec.planMemory === undefined ? {} : { planMemory: { ...spec.planMemory } }),
    ...(entries.length > 0 ? { arguments: entries } : {}),
    ...(spec.constraints === undefined || spec.constraints.length === 0
      ? {}
      : { constraints: spec.constraints }),
    ...(validators.length === 0
      ? {}
      : {
          validators: validators.map((validator) => ({
            arguments: [...validator.arguments],
            code: validator.error.code,
            description: validator.description,
          })),
        }),
    ...(errors.length > 0 ? { errors } : {}),
    outputs: documents,
    input,
    examples: spec.examples,
    ...spec.extensions,
  };
  const scope = scopeOf(context, collection);
  const layers =
    scope === undefined
      ? {}
      : querySchemas(scope, { where: names.includes("where"), include: names.includes("include") });
  const taken = [...lifted].find((name) => name === "Input" || Object.hasOwn(layers, name));
  if (taken !== undefined) throw nameTaken(taken);
  return {
    definition,
    arguments: args,
    document,
    ...(scope === undefined ? {} : { scope }),
    schemas: {
      kind: "schemas",
      operation: id,
      schemas: {
        ...Object.fromEntries(
          Object.entries(schemas).filter(([schemaName]) => keep.has(schemaName)),
        ),
        ...layers,
        Input: deriveInput(args, query),
      },
      ...(validators.length === 0
        ? {}
        : { rejects: validators.map((validator) => validator.rejects) }),
    },
  };
};
