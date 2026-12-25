/**
 * The catalog (ATIP-0022): one declaration per operation and per collection becomes the CLI catalog, the full one (ATIP-0025 2.1); `projectCatalog` gives the catalog another binding serves (no `cli`, no batch, no artifact, no `path` argument
 * without a shared file system). The tree lists the collections and the operations in the order the tool declares them
 * (ATIP-0022 3.1), the package's own `schema`, `skills.list`, `skills.get` and `skills` where the tool places them with
 * `builtin`, else last. R1 to R5 and the shape rules of the standard verbs (ATIP-0018 1) are checked here, when the tool is
 * defined.
 */
import {
  type AnyDefinedError,
  coreErrors,
  type DefinedWarning,
  type RegistryEntry,
  SkillNotFound,
  type WarningEntry,
} from "./codes.ts";
import {
  type Collection,
  type CollectionSpec,
  collectionSummary,
  type QueryRegistry,
  type Relation,
} from "./collection.ts";
import type { FieldsDeclaration } from "./fields.ts";
import { reachable, refName } from "./fields.ts";
import { type AnyArgument, deriveInput } from "./input.ts";
import { isJsonObject, type Json, type JsonObject, omitKeys, sameJson } from "./json.ts";
import {
  type AnyOperation,
  type AnyOutput,
  type ArgumentDocument,
  type Constraint,
  RESERVED,
  reservedDocument,
  splitId,
} from "./operation.ts";
import { type QueryScope, querySchemas, type RelationTarget } from "./query.ts";
import { type ArgumentEntry, argumentEntries, assertPublishable, outputJson } from "./schemas.ts";

export type Binding = "cli" | "http" | "mcp";
export type Level = "L1" | "L2";

/** A guide of `skills.list` and `skills.get` (ATIP-0046 1). */
export interface GuideSpec {
  /** Its kebab-case name, at most 64 characters. */
  readonly id: string;
  /** What the guide covers and when to read it, 1 to 1,024 characters. */
  readonly description: string;
  /** The guide in Markdown. */
  readonly text: string;
  /** The full material, answered with `full: true`. */
  readonly full?: string;
}

/**
 * Where the package's own operations and collection stand in the tool's declared order (ATIP-0022 3.1): `schema`,
 * `skills.list` and `skills.get` in `operations`, `skills` in `collections`. One the tool does not place comes last.
 */
export const builtin = {
  schema: { builtin: "schema" },
  skillsList: { builtin: "skills.list" },
  skillsGet: { builtin: "skills.get" },
  skills: { builtin: "skills" },
} as const;
export type Builtin = (typeof builtin)[keyof typeof builtin];

const isBuiltin = (entry: unknown): entry is Builtin =>
  isJsonObject(entry) && typeof entry["builtin"] === "string";

/** What `defineTool` takes. */
export interface ToolSpec {
  /** The tool name (ATIP-0001 1.5, `^[a-z][a-z0-9]*(-[a-z0-9]+)*$`). */
  readonly name: string;
  readonly version: string;
  readonly level: Level;
  /** The surface version segment (ATIP-0022 3.1, `v1`): the first path segment on HTTP. */
  readonly surface: string;
  /** The collections in catalog order, each parent before its children; `builtin.skills` places the guide collection. */
  readonly collections?: ReadonlyArray<Collection | typeof builtin.skills>;
  /** The operations in catalog order; `builtin.schema`, `builtin.skillsList` and `builtin.skillsGet` place the package's own. */
  readonly operations: ReadonlyArray<AnyOperation | Exclude<Builtin, typeof builtin.skills>>;
  /** Codes besides the operations' own: a core code here gives it the tool's own wording. */
  readonly errors?: ReadonlyArray<AnyDefinedError>;
  readonly warnings?: ReadonlyArray<DefinedWarning>;
  /** The guides of `skills.list` and `skills.get`, required at L2. */
  readonly guides?: ReadonlyArray<GuideSpec>;
  /** The operation the `schema` operation's examples name; default the first operation of the tool. */
  readonly schemaExample?: string;
  /**
   * The tool's MCP server gives idempotency keys itself (ATIP-0043 1 step 9): on MCP no operation shows
   * `idempotencyKey`, and each request gets a fresh key. The tool declares contract `2.1`.
   */
  readonly mcpFillsKeys?: boolean;
}

/** One operation of a catalog: its document, its `schemas` answer and its full argument set. */
export interface CatalogOperation {
  readonly document: JsonObject;
  readonly schemas: JsonObject;
  /** The full argument set (ATIP-0022 7): own, shared and reserved ones, `fields` when implied. */
  readonly arguments: ReadonlyArray<AnyArgument>;
  /** The defined operation; absent for `schema`, `skills.list` and `skills.get`. */
  readonly definition?: AnyOperation;
  /** The query registry of its collection and how its relations resolve. */
  readonly scope?: QueryScope;
  /** The `schemaVersion` of its answers where no output says it: the declared minor, for `schema` (ATIP-0022 1.1). */
  readonly version?: string;
}

export interface Catalog {
  readonly tool: string;
  /** The minor the tool declares on every binding (ATIP-0004 2.4): `2.1` when it uses something of it. */
  readonly contractVersion: "2.0" | "2.1";
  readonly mcpFillsKeys: boolean;
  readonly toolVersion: string;
  readonly binding: Binding;
  readonly level: Level;
  readonly stdio: boolean;
  readonly surface: string;
  readonly tree: JsonObject;
  /** The collection documents (ATIP-0022 4.1), in tree order. */
  readonly collections: ReadonlyMap<string, JsonObject>;
  /** The operations, in tree order. */
  readonly operations: ReadonlyMap<string, CatalogOperation>;
  readonly errors: ReadonlyArray<RegistryEntry>;
  readonly warnings: ReadonlyArray<WarningEntry>;
  readonly guides: ReadonlyArray<GuideSpec>;
}

// ---------------------------------------------------------------------------------------------------- builtins

const SCHEMA_ARGUMENTS: ReadonlyArray<ArgumentDocument> = [
  {
    name: "operation",
    help: "An operation or a collection; without it, the tree",
    cli: { position: 0 },
  },
  { name: "collection", help: "A collection: its document, query registry and operations" },
  {
    name: "schemas",
    valueType: "boolean",
    help: "The JSON Schemas of the operation: its input and its outputs",
  },
  { name: "errors", valueType: "boolean", help: "The error registry" },
  { name: "error", help: "One entry of the error registry, by code", cli: { valueName: "CODE" } },
  { name: "warnings", valueType: "boolean", help: "The warning registry" },
  {
    name: "warning",
    help: "One entry of the warning registry, by code",
    cli: { valueName: "CODE" },
  },
  { name: "search", help: "Operations ranked for a task", cli: { valueName: "TASK" } },
];
const SCHEMA_CONSTRAINTS: ReadonlyArray<Constraint> = [
  {
    rule: "atMostOne",
    names: ["operation", "collection", "errors", "error", "warnings", "warning", "search"],
  },
  { rule: "requires", if: { name: "schemas" }, require: ["operation"] },
];
const CATALOG_DATA = "https://atip.chorok.dev/2/catalog.schema.json#/$defs/data";
const GUIDE = "https://atip.chorok.dev/2/guide.schema.json";

const schemaOperation = (example: string, collection: string | undefined): CatalogOperation => ({
  arguments: SCHEMA_ARGUMENTS,
  document: {
    kind: "operation",
    operation: "schema",
    summary: "Describe the tool: its collections, operations, arguments, schemas and errors",
    effect: "read",
    arguments: SCHEMA_ARGUMENTS as unknown as Json,
    constraints: SCHEMA_CONSTRAINTS as unknown as Json,
    outputs: [{ schemaRef: "#/schemas/SchemaAnswer" }],
    input: { maxBytes: 4096 },
    examples: [
      {},
      { operation: example },
      ...(collection === undefined ? [] : [{ collection }]),
      { operation: example, schemas: true },
      { errors: true },
    ],
  },
  schemas: {
    kind: "schemas",
    operation: "schema",
    schemas: { SchemaAnswer: { $ref: CATALOG_DATA }, Input: deriveInput(SCHEMA_ARGUMENTS) },
  },
});

const SKILLS_COLLECTION: CollectionSpec = {
  collection: "skills",
  summary: "Guides for agents: get, list",
};
const GUIDE_FIELDS: FieldsDeclaration = { records: "/items", keep: ["id"], paths: ["description"] };
const GUIDE_LIST: JsonObject = {
  type: "object",
  required: ["items"],
  properties: {
    items: {
      type: "array",
      items: {
        type: "object",
        required: ["id", "description"],
        properties: { id: { type: "string" }, description: { type: "string" } },
        additionalProperties: false,
      },
    },
  },
  additionalProperties: false,
};

const skillsList = (): CatalogOperation => {
  const args: ReadonlyArray<AnyArgument> = [
    reservedDocument("limit"),
    reservedDocument("cursor"),
    reservedDocument("all"),
    reservedDocument("fields"),
  ];
  return {
    arguments: args,
    document: {
      kind: "operation",
      operation: "skills.list",
      summary: "List the guides for agents",
      effect: "read",
      arguments: ["limit", "cursor", "all"],
      outputs: [{ schemaRef: "#/schemas/GuideList", fields: GUIDE_FIELDS as unknown as Json }],
      input: { maxBytes: 4096 },
      examples: [{}, { limit: 1 }],
    },
    schemas: {
      kind: "schemas",
      operation: "skills.list",
      schemas: { GuideList: GUIDE_LIST, Input: deriveInput(args) },
    },
  };
};

const skillsGet = (guides: ReadonlyArray<GuideSpec>): CatalogOperation => {
  const id: AnyArgument = { ...reservedDocument("id"), required: true, cli: { position: 0 } };
  const full: ArgumentDocument = {
    name: "full",
    valueType: "boolean",
    help: "Include the full material",
  };
  const first = guides[0]?.id ?? "guide";
  const second = guides[1]?.id ?? first;
  return {
    arguments: [id, full],
    document: {
      kind: "operation",
      operation: "skills.get",
      summary: "Show one guide for agents",
      effect: "read",
      arguments: ["id", full as unknown as Json],
      errors: ["SKILL_NOT_FOUND"],
      outputs: [{ schemaRef: "#/schemas/Guide" }],
      input: { maxBytes: 4096 },
      examples: [{ id: first }, { id: second, full: true }],
    },
    schemas: {
      kind: "schemas",
      operation: "skills.get",
      schemas: { Guide: { $ref: GUIDE }, Input: deriveInput([id, full]) },
    },
  };
};

// ---------------------------------------------------------------------------------------------------- operations

/** The codes an operation document leaves implied (ATIP-0022 5.2), CLI-only ones included. */
export const impliedCodes = (
  document: JsonObject,
  args: ReadonlyArray<AnyArgument>,
): ReadonlyArray<string> => {
  const names = new Set(args.map((argument) => argument.name));
  const input = isJsonObject(document["input"]) ? document["input"] : {};
  return [
    "INPUT_INVALID",
    "INPUT_CONFLICT",
    "INPUT_TOO_LARGE",
    "OPERATION_NOT_FOUND",
    "OPERATION_REQUIRED",
    "AUTHENTICATION_REQUIRED",
    "INTERNAL",
    ...(names.has("commit") || names.has("planDigest") ? ["PLAN_STALE"] : []),
    ...(names.has("cursor") ? ["CURSOR_INVALID"] : []),
    ...(names.has("idempotencyKey") ? ["IDEMPOTENCY_KEY_CONFLICT"] : []),
    ...(input["batch"] === true ? ["BATCH_INCOMPLETE"] : []),
  ];
};

const outputDocument = (output: AnyOutput): JsonObject => {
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
    ...(output.fields === undefined ? {} : { fields: output.fields as unknown as Json }),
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
  operations: ReadonlyArray<AnyOperation>,
  collection: string,
): FieldsDeclaration | undefined => {
  for (const verb of ["list", "get"]) {
    const operation = operations.find(
      (candidate) => candidate.spec.operation === `${collection}.${verb}`,
    );
    for (const output of (operation?.spec.outputs ?? []) as ReadonlyArray<AnyOutput>)
      if (output.kind === "report" && output.fields !== undefined) return output.fields;
  }
  return collection === "skills" ? GUIDE_FIELDS : undefined;
};

interface Context {
  readonly shared: ReadonlyMap<string, ArgumentDocument>;
  readonly collections: ReadonlyMap<string, CollectionSpec>;
  readonly operations: ReadonlyArray<AnyOperation>;
}

/** The registry scope of a collection's operations (ATIP-0031 and ATIP-0032), when the collection declares `query`. */
const scopeOf = (
  context: Context,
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

// ---------------------------------------------------------------------------------------------------- the created item

/**
 * Whether a schema states a fact of every value it admits: itself, through the named schema its `$ref` points to,
 * through a member of its `allOf`, or through every branch of its `oneOf` or `anyOf`. A reference to no named schema,
 * or back to one already being read, states nothing.
 */
const states = (
  schemas: JsonObject,
  node: Json | undefined,
  fact: (node: JsonObject) => boolean,
  reading: ReadonlySet<string> = new Set(),
): boolean => {
  if (!isJsonObject(node)) return false;
  if (fact(node)) return true;
  const ref = node["$ref"];
  if (typeof ref === "string" && ref.startsWith("#/schemas/") && !reading.has(ref)) {
    const name = refName(ref);
    if (
      Object.hasOwn(schemas, name) &&
      states(schemas, schemas[name], fact, new Set(reading).add(ref))
    )
      return true;
  }
  const through = (member: Json) => states(schemas, member, fact, reading);
  const { allOf, oneOf, anyOf } = node;
  return (
    (Array.isArray(allOf) && allOf.some(through)) ||
    [oneOf, anyOf].some(
      (branches) => Array.isArray(branches) && branches.length > 0 && branches.every(through),
    )
  );
};

/** Whether a schema's `type` is exactly this one, written as a string or as an array of one. */
const isType = (node: JsonObject, type: string): boolean =>
  node["type"] === type ||
  (Array.isArray(node["type"]) && node["type"].length === 1 && node["type"][0] === type);

const isString = (node: JsonObject): boolean =>
  isType(node, "string") ||
  typeof node["const"] === "string" ||
  (Array.isArray(node["enum"]) && node["enum"].every((value) => typeof value === "string"));

/** Whether an object schema gives its member `id` a string: by `properties.id`, or as a record by `additionalProperties`. */
const statesStringId = (schemas: JsonObject, node: JsonObject): boolean => {
  const properties = node["properties"];
  if (isJsonObject(properties) && Object.hasOwn(properties, "id"))
    return states(schemas, properties["id"], isString);
  // a key that `patternProperties` takes is not held to `additionalProperties`
  return (
    node["patternProperties"] === undefined &&
    states(schemas, node["additionalProperties"], isString)
  );
};

/** Whether the schema named `name` admits only objects with a required string `id`. */
const carriesId = (schemas: JsonObject, name: string): boolean =>
  [
    (node: JsonObject) => isType(node, "object"),
    (node: JsonObject) => Array.isArray(node["required"]) && node["required"].includes("id"),
    (node: JsonObject) => statesStringId(schemas, node),
  ].every((fact) => states(schemas, schemas[name], fact));

/**
 * A `create` answers the created item, whose `id` the `201` puts in `Location` (ATIP-0018 1.5, ATIP-0014 Table T3),
 * read after field selection has cut the answer (ATIP-0030 1.1). With `dryRun` an output may be the report of what
 * would change (ATIP-0042 1), so one output with the item's `id` is enough; without it every output answers a creation.
 */
const assertCreatedId = (
  id: string,
  outputs: ReadonlyArray<AnyOutput>,
  schemas: JsonObject,
  dryRun: boolean,
): void => {
  const lacking = outputs.filter((output) => !carriesId(schemas, output.name));
  const [first] = lacking;
  if (first !== undefined && (!dryRun || lacking.length === outputs.length)) {
    const subject =
      dryRun && outputs.length > 1
        ? `no output of ${outputs.map((output) => output.name).join(", ")} is`
        : `output ${first.name} is not`;
    throw new Error(
      `${id}: ${subject} an object with a required string id: a create answers the created item with its id (ATIP-0018 1.5, ATIP-0014 Table T3)`,
    );
  }
  for (const output of outputs)
    if (
      output.kind === "report" &&
      output.fields?.records === "" &&
      !output.fields.keep?.includes("id")
    )
      throw new Error(
        `${id}: output ${output.name} declares fields without id in keep, so a field selection can drop the id a create answers (ATIP-0014 Table T3, ATIP-0030 1.1)`,
      );
};

/** One defined operation in the CLI catalog. */
const catalogOperation = (definition: AnyOperation, context: Context): CatalogOperation => {
  const spec = definition.spec;
  const id = spec.operation as string;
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
    const document: Record<string, Json> = {
      ...(reservedDocument(entry) as unknown as JsonObject),
    };
    if ((entry === "id" && item) || entry === "parent") document["required"] = true;
    const cli =
      entry === "id" && item ? { position: 0 } : entry === "sort" ? { commaList: true } : undefined;
    return { ...(document as unknown as AnyArgument), ...(cli === undefined ? {} : { cli }) };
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
  const outputs = spec.outputs as ReadonlyArray<AnyOutput>;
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
  const documents = [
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
    .flatMap((output) => [output["schemaRef"], output["eventRef"]])
    .filter((ref) => typeof ref === "string");
  for (const root of roots.map((ref) => refName(String(ref))))
    if (!Object.hasOwn(schemas, root)) throw new Error(`${id}: no schema ${root}`);
  if (collection !== undefined && verb === "create" && spec.async === undefined)
    assertCreatedId(id, outputs, schemas, names.includes("dryRun"));
  const keep = reachable(
    schemas,
    roots.map((ref) => refName(String(ref))),
  );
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
    if (!implied.includes(code) && !errors.includes(code)) errors.push(code);
  const document: JsonObject = {
    kind: "operation",
    operation: id,
    summary: spec.summary,
    effect: spec.effect,
    ...(spec.on === undefined ? {} : { on: spec.on }),
    ...(spec.idempotency === undefined ? {} : { idempotency: spec.idempotency }),
    ...(spec.effectNote === undefined ? {} : { effectNote: spec.effectNote }),
    ...(spec.async === undefined ? {} : { async: { monitor: spec.async.monitor } }),
    ...(spec.planMemory === undefined ? {} : { planMemory: { ...spec.planMemory } }),
    ...(entries.length > 0 ? { arguments: entries as unknown as Json } : {}),
    ...(spec.constraints === undefined || spec.constraints.length === 0
      ? {}
      : { constraints: spec.constraints as unknown as Json }),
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
    examples: spec.examples as unknown as Json,
    ...(spec.extensions ?? {}),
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
        : { rejects: validators.map((validator) => validator.rejects as unknown as Json) }),
    },
  };
};

const treeEntry = (document: JsonObject): JsonObject => ({
  operation: document["operation"] as string,
  summary: document["summary"] as string,
  effect: document["effect"] as string,
  ...(document["on"] === undefined ? {} : { on: document["on"] }),
});

// ---------------------------------------------------------------------------------------------------- the catalog

/** The CLI catalog of a tool: every operation and collection in declared order, `cli` members included. */
export const buildCatalog = (spec: ToolSpec): Catalog => {
  if (!/^[a-z][a-z0-9]*(-[a-z0-9]+)*$/.test(spec.name))
    throw new Error(`${spec.name}: a tool name is kebab-case (ATIP-0001 1.5)`);
  if (!/^v[1-9][0-9]*$/.test(spec.surface))
    throw new Error(`${spec.surface}: the surface is v1, v2, … (ATIP-0022 3.1)`);
  const l2 = spec.level === "L2";
  const guides = spec.guides ?? [];
  if (l2 && guides.length === 0)
    throw new Error(
      `${spec.name}: an L2 tool serves skills.list and skills.get and has a guide (ATIP-0046 1)`,
    );
  for (const guide of guides)
    if (
      !/^[a-z][a-z0-9]*(-[a-z0-9]+)*$/.test(guide.id) ||
      guide.id.length > 64 ||
      guide.description.length < 1 ||
      guide.description.length > 1024
    )
      throw new Error(
        `guide ${guide.id}: an id is kebab-case, at most 64 characters, and a description 1 to 1,024 characters (ATIP-0046 1.1)`,
      );
  // the collections, in declared order: each parent before its children (ATIP-0022 3.1)
  const collectionOrder: Array<CollectionSpec> = [];
  for (const entry of spec.collections ?? []) {
    if (isBuiltin(entry)) {
      if (!l2)
        throw new Error(`${spec.name}: builtin.skills places the guide collection of an L2 tool`);
      collectionOrder.push(SKILLS_COLLECTION);
      continue;
    }
    const collection = entry.spec;
    const name = collection.collection;
    if (collectionOrder.some((seen) => seen.collection === name))
      throw new Error(`collection ${name} is declared twice (ATIP-0018 1.3 R4)`);
    if (collection.parent !== undefined) {
      const parent = collectionOrder.find((seen) => seen.collection === collection.parent);
      if (parent === undefined)
        throw new Error(
          `collection ${name}: its parent ${collection.parent} is declared before it (ATIP-0022 3.1)`,
        );
      if (
        parent.parent !== undefined ||
        parent.singleton === true ||
        parent.collection === "skills"
      )
        throw new Error(
          `collection ${name}: its parent ${parent.collection} has no parent, is no singleton and is not skills (ATIP-0018 1.2)`,
        );
    }
    collectionOrder.push(collection);
  }
  if (l2 && !collectionOrder.some((collection) => collection.collection === "skills"))
    collectionOrder.push(SKILLS_COLLECTION);
  const collectionSpecs = new Map(
    collectionOrder.map((collection) => [collection.collection, collection]),
  );
  for (const collection of collectionOrder)
    for (const relation of collection.query?.relations ?? [])
      if (!collectionSpecs.has(relation.collection))
        throw new Error(
          `collection ${collection.collection}: relation ${relation.name} names the undeclared collection ${relation.collection} (ATIP-0032 2)`,
        );
  const defined = spec.operations.filter((entry): entry is AnyOperation => !isBuiltin(entry));
  // shared arguments, in the order of their first use
  const shared = new Map<string, ArgumentDocument>();
  for (const definition of defined)
    for (const argument of argumentEntries(definition.spec.input, definition.spec.operation)
      .shared) {
      const seen = shared.get(argument.name);
      if (seen !== undefined && JSON.stringify(seen) !== JSON.stringify(argument))
        throw new Error(
          `${definition.spec.operation}: shared argument ${argument.name} differs from its other uses; an operation that changes a shared argument declares its own, without sharedArgument`,
        );
      shared.set(argument.name, argument);
    }
  const context: Context = { shared, collections: collectionSpecs, operations: defined };
  const exampleId = spec.schemaExample ?? defined[0]?.spec.operation ?? "schema";
  const exampleCollection = splitId(exampleId).collection ?? collectionOrder[0]?.collection;
  const contractVersion =
    spec.mcpFillsKeys === true || defined.some((entry) => entry.spec.planMemory !== undefined)
      ? "2.1"
      : "2.0";
  if (spec.mcpFillsKeys === true)
    for (const { spec: operation } of defined)
      if (
        (operation.constraints ?? []).flatMap(namedBy).includes("idempotencyKey") ||
        (operation.validators ?? []).some((validator) =>
          validator.arguments.includes("idempotencyKey"),
        )
      )
        throw new Error(
          `${operation.operation}: a constraint or validator names idempotencyKey, which the MCP server gives (ATIP-0043 1 step 9)`,
        );
  const operations = new Map<string, CatalogOperation>();
  const add = (id: string, operation: CatalogOperation) => {
    if (operations.has(id)) throw new Error(`${id} is defined twice`);
    operations.set(id, operation);
  };
  const placeBuiltin = (name: string) => {
    if (name === "schema")
      add("schema", {
        ...schemaOperation(exampleId, exampleCollection),
        version: contractVersion,
      });
    else if (!l2)
      throw new Error(`${spec.name}: ${name} is an operation of an L2 tool (ATIP-0046 1)`);
    else if (name === "skills.list") add(name, skillsList());
    else add(name, skillsGet(guides));
  };
  for (const entry of spec.operations) {
    if (isBuiltin(entry)) placeBuiltin(entry.builtin);
    else add(entry.spec.operation as string, catalogOperation(entry, context));
  }
  for (const name of ["schema", ...(l2 ? ["skills.list", "skills.get"] : [])])
    if (!operations.has(name)) placeBuiltin(name);
  // the collision and reservation rules (ATIP-0018 1.3) over the whole catalog
  for (const [id, operation] of operations) {
    const { collection, verb } = splitId(id);
    if (collection === undefined && collectionSpecs.has(verb))
      throw new Error(`${id}: a root operation has the name of a collection (ATIP-0018 1.3 R1)`);
    const children = collectionOrder
      .filter((other) => other.parent === collection)
      .map((other) => other.collection);
    if (operation.document["on"] === "item" && children.includes(verb))
      throw new Error(
        `${id}: an action on an item has the name of a child collection of ${String(collection)} (ATIP-0018 1.3 R3)`,
      );
    const owner = collection === undefined ? undefined : collectionSpecs.get(collection);
    if (
      owner?.singleton === true &&
      (["list", "create", "delete"].includes(verb) || operation.document["on"] === "item")
    )
      throw new Error(
        `${id}: a singleton offers get, update and actions on the collection (ATIP-0018 1.2)`,
      );
  }
  const entries = [...operations.values()].map((operation) => treeEntry(operation.document));
  const collectionDocuments = new Map<string, JsonObject>();
  for (const collection of collectionOrder) {
    const own = entries.filter(
      (entry) => splitId(entry["operation"] as string).collection === collection.collection,
    );
    if (own.length === 0)
      throw new Error(`collection ${collection.collection} has no operation (ATIP-0022 4.1)`);
    if (collection.item !== undefined) {
      const name = collection.item;
      const holds = [...operations.entries()].some(
        ([id, operation]) =>
          splitId(id).collection === collection.collection &&
          Object.hasOwn(operation.schemas["schemas"] as JsonObject, name),
      );
      if (!holds)
        throw new Error(
          `collection ${collection.collection}: item ${name} is in the schemas of none of its operations (ATIP-0022 4.1)`,
        );
    }
    collectionDocuments.set(collection.collection, {
      kind: "collection",
      ...collectionSummary(collection),
      operations: own,
    });
  }
  // the registries: the tool's own rows replace the package's wording of a core code
  const registry = new Map<string, RegistryEntry>();
  const core = coreErrors(spec.name);
  const featureCodes = new Set([
    "INPUT_INVALID",
    "INPUT_CONFLICT",
    "INPUT_TOO_LARGE",
    "OPERATION_NOT_FOUND",
    "OPERATION_REQUIRED",
    "AUTHENTICATION_REQUIRED",
    "INTERNAL",
  ]);
  for (const operation of operations.values())
    for (const code of impliedCodes(operation.document, operation.arguments))
      featureCodes.add(code);
  for (const code of featureCodes) registry.set(code, core[code as keyof typeof core].entry);
  if (l2) registry.set(SkillNotFound.code, SkillNotFound.entry);
  for (const operation of defined)
    for (const error of [
      ...(operation.spec.errors ?? []),
      ...(operation.spec.validators ?? []).map(
        (validator: { error: AnyDefinedError }) => validator.error,
      ),
      ...(operation.spec.reconciliation === undefined ? [] : [operation.spec.reconciliation.error]),
    ] as ReadonlyArray<AnyDefinedError>)
      if (!registry.has(error.code) || Object.hasOwn(core, error.code))
        registry.set(error.code, error.entry);
  for (const error of spec.errors ?? []) registry.set(error.code, error.entry);
  const byCode = (a: { readonly code: string }, b: { readonly code: string }): number =>
    a.code < b.code ? -1 : a.code > b.code ? 1 : 0;
  const warnings = (spec.warnings ?? []).map((warning) => warning.entry).toSorted(byCode);
  const tree: JsonObject = {
    kind: "tree",
    binding: "cli",
    level: spec.level,
    surface: spec.surface,
    ...(shared.size > 0 ? { arguments: [...shared.values()] as unknown as Json } : {}),
    ...(collectionOrder.length > 0 ? { collections: collectionOrder.map(collectionSummary) } : {}),
    operations: entries,
  };
  return {
    contractVersion,
    mcpFillsKeys: spec.mcpFillsKeys ?? false,
    tool: spec.name,
    toolVersion: spec.version,
    binding: "cli",
    level: spec.level,
    stdio: true,
    surface: spec.surface,
    tree,
    collections: collectionDocuments,
    operations,
    errors: [...registry.values()].toSorted(byCode),
    warnings,
    guides,
  };
};

/** The arguments a constraint speaks of. */
const namedBy = (constraint: Constraint): ReadonlyArray<string> => {
  switch (constraint.rule) {
    case "requires":
      return [constraint.if.name, ...constraint.require];
    case "forbids":
      return [constraint.if.name, ...constraint.forbid];
    default:
      return constraint.names;
  }
};

/** Whether an operation takes a `path` argument. */
const takesPath = (operation: CatalogOperation): boolean =>
  operation.arguments.some((argument) => argument.valueType === "path");

/**
 * `operation` as shown without its argument `name`: not in the document's arguments and examples, nor in `Input`
 * (ATIP-0025 2.1). Validation is the catalog's it was taken from.
 */
const withoutArgument = (operation: CatalogOperation, name: string): CatalogOperation => {
  const named = (entry: Json) => (isJsonObject(entry) ? entry["name"] : entry) === name;
  const { arguments: listed, examples, ...rest } = operation.document;
  const args = ((listed ?? []) as ReadonlyArray<Json>).filter((entry) => !named(entry));
  const all = operation.schemas["schemas"] as JsonObject;
  const input = all["Input"] as JsonObject;
  const properties = omitKeys(input["properties"] as JsonObject, [name]);
  return {
    ...operation,
    arguments: operation.arguments.filter((argument) => argument.name !== name),
    document: {
      ...rest,
      ...(args.length === 0 ? {} : { arguments: args }),
      examples: (examples as ReadonlyArray<JsonObject>).map((example) => omitKeys(example, [name])),
    },
    schemas: {
      ...operation.schemas,
      schemas: { ...all, Input: { ...input, properties } },
    },
  };
};

/**
 * `node`, a schema of `schemas` that describes a report, where it no longer requires the member `planDigest`: in itself,
 * in the branches of its composition and in the named schemas these refer to, which are replaced in `schemas`. The member
 * stays described, since a preview whose commit step keeps the digest answers it.
 */
const unrequired = (schemas: Record<string, Json>, node: Json, seen: Set<string>): Json => {
  if (!isJsonObject(node)) return node;
  const ref = node["$ref"];
  if (typeof ref === "string" && ref.startsWith("#/schemas/") && !seen.has(refName(ref))) {
    const name = refName(ref);
    seen.add(name);
    schemas[name] = unrequired(schemas, schemas[name] as Json, seen);
  }
  const { required } = node;
  const branches = ["allOf", "anyOf", "oneOf"].flatMap((key) => {
    const list = node[key];
    return Array.isArray(list)
      ? [[key, list.map((branch: Json) => unrequired(schemas, branch, seen))] as const]
      : [];
  });
  return {
    ...node,
    ...Object.fromEntries(branches),
    ...(Array.isArray(required)
      ? { required: required.filter((name: Json) => name !== "planDigest") }
      : {}),
  };
};

/** An operation with `planMemory` as a connection whose party is known is shown it (ATIP-0041 1.7). */
const withoutDigest = (operation: CatalogOperation): CatalogOperation => {
  const shown = withoutArgument(operation, "planDigest");
  const { constraints, outputs } = shown.document;
  const kept = ((constraints ?? []) as ReadonlyArray<Json>).filter(
    (constraint) => !namedBy(constraint as unknown as Constraint).includes("planDigest"),
  );
  const schemas = { ...(shown.schemas["schemas"] as Record<string, Json>) };
  const seen = new Set<string>();
  for (const output of outputs as ReadonlyArray<JsonObject>)
    if (output["kind"] === "report")
      unrequired(schemas, { $ref: output["schemaRef"] as string }, seen);
  const { constraints: _all, ...document } = shown.document;
  return {
    ...shown,
    document: { ...document, ...(kept.length === 0 ? {} : { constraints: kept }) },
    schemas: { ...shown.schemas, schemas },
  };
};

const undigested = new WeakMap<Catalog, Catalog>();

/** `catalog` as a connection whose party is known is shown it, where the server hides `planDigest` (ATIP-0041 1.7). */
export const withoutPlanDigest = (catalog: Catalog): Catalog => {
  let found = undigested.get(catalog);
  if (found === undefined) {
    const operations = [...catalog.operations].map(
      ([id, operation]) =>
        [
          id,
          operation.document["planMemory"] === undefined ? operation : withoutDigest(operation),
        ] as const,
    );
    found = { ...catalog, operations: new Map(operations) };
    undigested.set(catalog, found);
  }
  return found;
};

/** The operation document a binding other than the CLI serves: no `cli`, no batch, no artifact (ATIP-0025 2.1). */
const projectOperation = (operation: CatalogOperation): CatalogOperation => {
  const document = operation.document;
  const outputs = (document["outputs"] as ReadonlyArray<JsonObject>).filter(
    (output) => output["batch"] !== true && output["kind"] !== "artifact",
  );
  const args = Array.isArray(document["arguments"])
    ? (document["arguments"] as ReadonlyArray<Json>).map((entry) =>
        isJsonObject(entry) ? omitKeys(entry, ["cli"]) : entry,
      )
    : undefined;
  const memory = document["planMemory"];
  const projected: JsonObject = {
    ...document,
    ...(memory === undefined ? {} : { planMemory: omitKeys(memory as JsonObject, ["directory"]) }),
    ...(args === undefined ? {} : { arguments: args }),
    outputs,
    input: omitKeys(document["input"] as JsonObject, ["batch", "maxItems"]),
  };
  const all = operation.schemas["schemas"] as JsonObject;
  const inputRefs: Array<string> = [];
  for (const property of Object.values((all["Input"] as JsonObject)["properties"] as JsonObject))
    if (isJsonObject(property) && typeof property["$ref"] === "string")
      inputRefs.push(refName(property["$ref"]));
  const keep = reachable(all, [
    ...outputs
      .flatMap((output) => [output["schemaRef"], output["eventRef"]])
      .filter((ref) => typeof ref === "string")
      .map((ref) => refName(String(ref))),
    ...inputRefs,
  ]);
  return {
    ...operation,
    arguments: operation.arguments.map(
      (argument) => omitKeys(argument as unknown as JsonObject, ["cli"]) as unknown as AnyArgument,
    ),
    document: projected,
    schemas: {
      ...operation.schemas,
      schemas: Object.fromEntries(
        Object.entries(all).filter(([name]) => name === "Input" || keep.has(name)),
      ),
    },
  };
};

/**
 * The catalog `binding` serves (ATIP-0025 2.1): the CLI catalog as it is; on HTTP and MCP without `cli` members, batches
 * and artifacts, and without the operations that take a `path` argument unless an MCP server runs over stdio; a
 * collection none of whose operations remain is left out.
 */
export const projectCatalog = (cli: Catalog, binding: Binding, stdio = false): Catalog => {
  if (binding === "cli") return cli;
  const keepPath = binding === "mcp" && stdio;
  const fills = binding === "mcp" && cli.mcpFillsKeys;
  const operations = new Map<string, CatalogOperation>();
  for (const [id, operation] of cli.operations)
    if (keepPath || !takesPath(operation)) {
      const projected = projectOperation(operation);
      operations.set(id, fills ? withoutArgument(projected, "idempotencyKey") : projected);
    }
  const collections = new Map<string, JsonObject>();
  for (const [name, document] of cli.collections) {
    const own = (document["operations"] as ReadonlyArray<JsonObject>).filter((entry) =>
      operations.has(entry["operation"] as string),
    );
    if (own.length > 0) collections.set(name, { ...document, operations: own });
  }
  const treeArguments = cli.tree["arguments"];
  const summaries = (
    (cli.tree["collections"] as ReadonlyArray<JsonObject> | undefined) ?? []
  ).filter((summary) => collections.has(summary["collection"] as string));
  const { collections: _collections, ...rest } = cli.tree;
  const tree: JsonObject = {
    ...rest,
    binding,
    ...(Array.isArray(treeArguments)
      ? { arguments: treeArguments.map((argument) => omitKeys(argument as JsonObject, ["cli"])) }
      : {}),
    ...(summaries.length > 0 ? { collections: summaries } : {}),
    operations: (cli.tree["operations"] as ReadonlyArray<JsonObject>).filter((entry) =>
      operations.has(entry["operation"] as string),
    ),
  };
  return { ...cli, binding, stdio, tree, collections, operations };
};

/** The ids of a catalog's root operations, in tree order. */
const rootIds = (catalog: Catalog): ReadonlyArray<string> =>
  [...catalog.operations.keys()].filter((id) => splitId(id).collection === undefined);

/**
 * The ids valid where a request stopped (ATIP-0018 1.2): the operation ids of the collection it named (or of an id's
 * collection prefix), in tree order; otherwise the root operation ids followed by the collection names.
 */
export const expectedAt = (catalog: Catalog, named?: string): ReadonlyArray<string> => {
  const collection = named === undefined ? undefined : (splitId(named).collection ?? named);
  const document = collection === undefined ? undefined : catalog.collections.get(collection);
  if (document !== undefined)
    return (document["operations"] as ReadonlyArray<JsonObject>).map(
      (entry) => entry["operation"] as string,
    );
  return [...rootIds(catalog), ...catalog.collections.keys()];
};

// ---------------------------------------------------------------------------------------------------- searching

/** The words of `text`: runs of letters and digits of any script. A combining mark belongs to its letter. */
const wordsOf = (text: string): ReadonlyArray<string> =>
  text
    .normalize("NFC")
    .toLowerCase()
    .split(/[^\p{L}\p{M}\p{N}]+/u);

/** The letters a word needs to be told from a particle: three in ASCII, two in another script (`메일`, `会議`). */
const lettersNeeded = (word: string) => (/^[a-z0-9]*$/.test(word) ? 3 : 2);

/**
 * `schema` with `search` (ATIP-0026 1.1): the operations whose words best cover the task's. Each word of the task counts
 * once for the summary and once for the id; the answer is the group with the best score, in declared order, so that it
 * stays shorter than the tree. No match is an empty answer.
 */
export const search = (catalog: Catalog, query: string): ReadonlyArray<JsonObject> => {
  const words = [...new Set(wordsOf(query).filter((word) => word.length >= lettersNeeded(word)))];
  const matches = (text: string) => {
    const vocabulary = wordsOf(text);
    return words.filter((word) =>
      vocabulary.some(
        (term) =>
          term.startsWith(word) ||
          // A task's `notes` holds `note`, and `메일에서` holds `메일`.
          (word.startsWith(term) && term.length > (lettersNeeded(term) === 3 ? 3 : 1)),
      ),
    ).length;
  };
  const scored = [...catalog.operations.values()].map((operation) => ({
    operation,
    score:
      matches(operation.document["summary"] as string) +
      matches(operation.document["operation"] as string),
  }));
  const best = Math.max(0, ...scored.map((entry) => entry.score));
  return best === 0
    ? []
    : scored
        .filter((entry) => entry.score === best)
        .map((entry) => treeEntry(entry.operation.document));
};

// ---------------------------------------------------------------------------------------------------- MCP tools

/** The three MCP tools (ATIP-0040 1.1): one per effect, each serving the operations of its effect. */
export const MCP_TOOLS = ["read", "write", "destructive"] as const;
export type McpTool = (typeof MCP_TOOLS)[number];

/** The entry of one operation, and the listings only when no name fits: `enum` holds the names already. */
const DISCOVER =
  'For the arguments of an operation, call read with {"operation":"schema","arguments":{"operation":"<id>"}}. Only when no name fits, call read with {"operation":"schema"} for the collections, then {"operation":"schema","arguments":{"collection":"<name>"}} for the operations of one.';
const MCP_DESCRIPTIONS: Readonly<Record<McpTool, string>> = {
  read: `read: run an operation that only reads. ${DISCOVER}`,
  write: `write: run an operation that writes. ${DISCOVER}`,
  destructive: `destructive: run an operation that deletes or rewrites data; without commit it only previews. ${DISCOVER}`,
};

/**
 * The MCP `tools/list` entries of a catalog (ATIP-0040 4.1): the tools `read`, `write` and `destructive` that have an
 * operation, each taking `{operation, arguments}` with `operation` an `enum` of the ids of its effect in the order of
 * the tree, and answering the envelope; the catalog is reached through `read` with `{"operation": "schema"}`.
 */
export const toolsList = (catalog: Catalog): ReadonlyArray<JsonObject> =>
  MCP_TOOLS.flatMap((name) => {
    const operations = [...catalog.operations]
      .filter(([, operation]) => operation.document["effect"] === name)
      .map(([id]) => id);
    if (operations.length === 0) return [];
    return [
      {
        name,
        description: MCP_DESCRIPTIONS[name],
        inputSchema: {
          type: "object",
          required: ["operation"],
          additionalProperties: false,
          properties: {
            operation: { type: "string", enum: operations, "x-mcp-header": "Operation" },
            arguments: { type: "object" },
          },
        },
        outputSchema: {
          type: "object",
          required: ["ok", "meta"],
          properties: { ok: { type: "boolean" } },
        },
        annotations:
          name === "read"
            ? { readOnlyHint: true }
            : {
                readOnlyHint: false,
                destructiveHint: name === "destructive",
                idempotentHint: false,
              },
      },
    ];
  });
