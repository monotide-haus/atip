/**
 * The catalog (ATIP-0022): one declaration per operation and per collection becomes the CLI catalog, the full one (ATIP-0025 2.1); `projectCatalog` gives the catalog another binding serves (no `cli`, no batch, no artifact, no `path` argument
 * without a shared file system). The tree lists the collections and the operations in the order the tool declares them
 * (ATIP-0022 3.1), the package's own `schema`, `skills.list`, `skills.get` and `skills` where the tool places them with
 * `builtin`, else last. R1 to R5 and the shape rules of the standard verbs (ATIP-0018 1) are checked here, when the tool is
 * defined.
 */
import { Order } from "effect";
import { schemaOperation, SKILLS_COLLECTION, skillsGet, skillsList } from "./catalog/builtins.ts";
import { catalogOperation, type Context, impliedCodes } from "./catalog/declared.ts";
import type {
  CollectionDocument,
  CollectionGroup,
  DeclaredVerb,
  OperationDocument,
  SchemasDocument,
  TreeDocument,
} from "./catalog/documents.ts";
import { treeEntry } from "./catalog/search.ts";
import {
  type AnyDefinedError,
  conditionOf,
  type CoreCode,
  coreErrors,
  type DefinedWarning,
  type RegistryEntry,
  SkillNotFound,
  type WarningEntry,
} from "./codes.ts";
import { type Collection, type CollectionSpec, collectionSummary } from "./collection.ts";
import { boundsAList } from "./domain.ts";
import type { AnyArgument } from "./input.ts";
import { isJsonObject, type JsonObject } from "./json.ts";
import { declarationProblems } from "./names.ts";
import { type AnyOperation, type ArgumentDocument, splitId, WORD } from "./operation.ts";
import type { QueryScope } from "./query.ts";
import { argumentEntries } from "./schemas.ts";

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

/** An entry of a tool's `operations`: one of its own, whose code needs the services `R`, or the place of a builtin. */
export type OperationEntry<R = never> = AnyOperation<R> | Exclude<Builtin, typeof builtin.skills>;

/** What `defineTool` takes. */
export interface ToolSpec<R = unknown> {
  /** The tool name (ATIP-0001 1.5, `^[a-z][a-z0-9]*(-[a-z0-9]+)*$`). */
  readonly name: string;
  readonly version: string;
  readonly level: Level;
  /** The surface version segment (ATIP-0022 3.1, `v1`): the first path segment on HTTP. */
  readonly surface: string;
  /** The collections in catalog order, each parent before its children; `builtin.skills` places the guide collection. */
  readonly collections?: ReadonlyArray<Collection | typeof builtin.skills>;
  /**
   * The groups of the collections, as every tree answer lists them, in this order (ATIP-0022 3.1): each collection in at
   * most one. The tool declares contract `2.1`.
   */
  readonly groups?: ReadonlyArray<CollectionGroup>;
  /**
   * The verbs of the tool's own, as every tree answer lists them (ATIP-0022 3.1): words no listed verb names, each the
   * verb of an operation of a collection. The tool declares contract `2.1`.
   */
  readonly verbs?: ReadonlyArray<DeclaredVerb>;
  /** The operations in catalog order; `builtin.schema`, `builtin.skillsList` and `builtin.skillsGet` place the package's own. */
  readonly operations: ReadonlyArray<OperationEntry<R>>;
  /** Codes besides the operations' own: a core code here gives it the tool's own wording. */
  readonly errors?: ReadonlyArray<AnyDefinedError>;
  readonly warnings?: ReadonlyArray<DefinedWarning>;
  /** The guides of `skills.list` and `skills.get`, required at L2. */
  readonly guides?: ReadonlyArray<GuideSpec>;
  /** The operation the `schema` operation's examples name; default the first operation of the tool. */
  readonly schemaExample?: string;
  /**
   * The tool's MCP server gives idempotency keys itself (ATIP-0043 1 step 9): on MCP no operation shows
   * `idempotencyKey`, its name in `constraints` or an `IDEMPOTENCY_` code but the reconciliation's. Each request gets
   * a fresh key, but one that a constraint would then refuse: it runs without a key. A validator cannot name it. The
   * tool declares contract `2.1`.
   */
  readonly mcpFillsKeys?: boolean;
}

/** One operation of a catalog: its document, its `schemas` answer and its full argument set. */
export interface CatalogOperation<R = unknown> {
  readonly document: OperationDocument;
  readonly schemas: SchemasDocument;
  /** The full argument set (ATIP-0022 7): own, shared and reserved ones, `fields` when implied. */
  readonly arguments: ReadonlyArray<AnyArgument>;
  /** The defined operation; absent for `schema`, `skills.list` and `skills.get`. */
  readonly definition?: AnyOperation<R>;
  /** The query registry of its collection and how its relations resolve. */
  readonly scope?: QueryScope;
  /** The `schemaVersion` of its answers where no output says it: the declared minor, for `schema` (ATIP-0022 1.1). */
  readonly version?: string;
}

export interface Catalog<R = unknown> {
  readonly tool: string;
  /** The minor the tool declares on every binding (ATIP-0004 2.4): `2.1` when it uses something of it. */
  readonly contractVersion: "2.0" | "2.1";
  readonly mcpFillsKeys: boolean;
  readonly toolVersion: string;
  readonly binding: Binding;
  readonly level: Level;
  readonly stdio: boolean;
  readonly surface: string;
  readonly tree: TreeDocument;
  /** The collection documents (ATIP-0022 4.1), in tree order. */
  readonly collections: ReadonlyMap<string, CollectionDocument>;
  /** The operations, in tree order. */
  readonly operations: ReadonlyMap<string, CatalogOperation<R>>;
  readonly errors: ReadonlyArray<RegistryEntry>;
  readonly warnings: ReadonlyArray<WarningEntry>;
  readonly guides: ReadonlyArray<GuideSpec>;
}

// ---------------------------------------------------------------------------------------------------- the catalog

/** The errors an operation's code, its validators and its reconciliation can raise. */
const raisedBy = ({ spec }: AnyOperation<unknown>): ReadonlyArray<AnyDefinedError> => [
  ...(spec.errors ?? []),
  ...(spec.validators ?? []).map((validator: { error: AnyDefinedError }) => validator.error),
  ...(spec.reconciliation === undefined ? [] : [spec.reconciliation.error]),
];

/** The groups of a tool's tree (ATIP-0022 3.1): each named once, of declared collections, a collection in at most one. */
const checkGroups = (
  tool: string,
  groups: ReadonlyArray<CollectionGroup>,
  collections: ReadonlyMap<string, CollectionSpec>,
): void => {
  if (groups.length === 0)
    throw new Error(`${tool}: groups is absent or has a group (ATIP-0022 3.1)`);
  const names = new Set<string>();
  const grouped = new Map<string, string>();
  for (const { group, summary, collections: members } of groups) {
    if (!WORD.test(group) || summary === "")
      throw new Error(
        `group ${group}: a group is a kebab-case word with a summary (ATIP-0022 3.1)`,
      );
    if (names.has(group)) throw new Error(`group ${group} is declared twice (ATIP-0022 3.1)`);
    names.add(group);
    if (members.length === 0)
      throw new Error(`group ${group}: a group has a collection (ATIP-0022 3.1)`);
    for (const name of members) {
      if (!collections.has(name))
        throw new Error(`group ${group}: the collection ${name} is not declared (ATIP-0022 3.1)`);
      const other = grouped.get(name);
      if (other !== undefined)
        throw new Error(
          `group ${group}: the collection ${name} is in the group ${other} already (ATIP-0022 3.1)`,
        );
      grouped.set(name, group);
    }
  }
};

/** The CLI catalog of a tool: every operation and collection in declared order, `cli` members included. */
export const buildCatalog = <R = unknown>(spec: ToolSpec<R>): Catalog<R> => {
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
  if (spec.groups !== undefined) checkGroups(spec.name, spec.groups, collectionSpecs);
  if (spec.verbs?.length === 0)
    throw new Error(`${spec.name}: verbs is absent or has a verb (ATIP-0022 3.1)`);
  // the guides `skills.list` lists, which an L2 tool alone serves
  const listed = new Set(l2 ? guides.map((guide) => guide.id) : []);
  for (const collection of collectionOrder)
    for (const id of collection.guides ?? [])
      if (!listed.has(id))
        throw new Error(
          `collection ${collection.collection}: skills.list lists no guide ${id} (ATIP-0022 4.1)`,
        );
  const defined = spec.operations.filter((entry): entry is AnyOperation<R> => !isBuiltin(entry));
  // shared arguments, in the order of their first use, and whether the domain of any argument bounds a list
  const shared = new Map<string, ArgumentDocument>();
  let boundedList = false;
  for (const definition of defined) {
    const derived = argumentEntries(definition.spec.input, definition.spec.operation);
    boundedList ||= [...derived.entries, ...derived.shared].some(
      (argument) => typeof argument !== "string" && boundsAList(argument.domain),
    );
    for (const argument of derived.shared) {
      const seen = shared.get(argument.name);
      if (seen !== undefined && JSON.stringify(seen) !== JSON.stringify(argument))
        throw new Error(
          `${definition.spec.operation}: shared argument ${argument.name} differs from its other uses; an operation that changes a shared argument declares its own, without sharedArgument`,
        );
      shared.set(argument.name, argument);
    }
  }
  const context: Context<R> = { shared, collections: collectionSpecs, operations: defined };
  const exampleId = spec.schemaExample ?? defined[0]?.spec.operation ?? "schema";
  const exampleCollection = splitId(exampleId).collection ?? collectionOrder[0]?.collection;
  // 2.1: a plan remembered, keys the MCP server gives, a TIMEOUT code, which is answered 503 (ATIP-0014 3), groups of
  // collections or the guides of one, declared verbs or a declared singular, a domain that bounds a list (ATIP-0020 2),
  // or a many-relation that declares defaultLimit (ATIP-0032 2)
  const contractVersion =
    boundedList ||
    spec.mcpFillsKeys === true ||
    spec.groups !== undefined ||
    spec.verbs !== undefined ||
    collectionOrder.some(
      (collection) =>
        collection.guides !== undefined ||
        collection.singular !== undefined ||
        (collection.query?.relations ?? []).some((relation) => relation.defaultLimit !== undefined),
    ) ||
    defined.some((entry) => entry.spec.planMemory !== undefined) ||
    [...defined.flatMap(raisedBy), ...(spec.errors ?? [])].some(
      (error) => conditionOf(error.code) === "TIMEOUT",
    )
      ? "2.1"
      : "2.0";
  // a constraint is data, which the MCP catalog rewrites without the key; a validator is code over the caller's values
  if (spec.mcpFillsKeys === true)
    for (const { spec: operation } of defined)
      if (
        (operation.validators ?? []).some((validator) =>
          validator.arguments.includes("idempotencyKey"),
        )
      )
        throw new Error(
          `${operation.operation}: a validator names idempotencyKey, which the MCP server gives (ATIP-0043 1 step 9): state the rule in constraints`,
        );
  const operations = new Map<string, CatalogOperation<R>>();
  const add = (id: string, operation: CatalogOperation<R>) => {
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
    else add(entry.spec.operation, catalogOperation(entry, context));
  }
  for (const name of ["schema", ...(l2 ? ["skills.list", "skills.get"] : [])])
    if (!operations.has(name)) placeBuiltin(name);
  if (contractVersion === "2.1")
    for (const collection of collectionOrder)
      for (const relation of collection.query?.relations ?? [])
        if (relation.many === true && !operations.has(`${relation.collection}.list`))
          throw new Error(
            `collection ${collection.collection}: relation ${relation.name} targets ${relation.collection}, which offers no ${relation.collection}.list (ATIP-0032 2.1)`,
          );
  // the collision and reservation rules (ATIP-0018 1.3) over the whole catalog
  for (const [id, operation] of operations) {
    const { collection, verb } = splitId(id);
    if (collection === undefined && collectionSpecs.has(verb))
      throw new Error(`${id}: a root operation has the name of a collection (ATIP-0018 1.3 R1)`);
    const children = collectionOrder
      .filter((other) => other.parent === collection)
      .map((other) => other.collection);
    if (operation.document.on === "item" && children.includes(verb))
      throw new Error(
        `${id}: an action on an item has the name of a child collection of ${String(collection)} (ATIP-0018 1.3 R3)`,
      );
    const owner = collection === undefined ? undefined : collectionSpecs.get(collection);
    if (
      owner?.singleton === true &&
      (["list", "create", "delete"].includes(verb) || operation.document.on === "item")
    )
      throw new Error(
        `${id}: a singleton offers get, update and actions on the collection (ATIP-0018 1.2)`,
      );
  }
  const entries = [...operations.values()].map((operation) => treeEntry(operation.document));
  const collectionDocuments = new Map<string, CollectionDocument>();
  for (const collection of collectionOrder) {
    const own = entries.filter(
      (entry) => splitId(entry.operation).collection === collection.collection,
    );
    if (own.length === 0)
      throw new Error(`collection ${collection.collection} has no operation (ATIP-0022 4.1)`);
    if (collection.item !== undefined) {
      const name = collection.item;
      const holds = [...operations.entries()].some(
        ([id, operation]) =>
          splitId(id).collection === collection.collection &&
          Object.hasOwn(operation.schemas.schemas, name),
      );
      if (!holds)
        throw new Error(
          `collection ${collection.collection}: item ${name} is in the schemas of none of its operations (ATIP-0022 4.1)`,
        );
    }
    collectionDocuments.set(collection.collection, {
      kind: "collection",
      ...collectionSummary(collection),
      ...(collection.guides === undefined ? {} : { guides: collection.guides }),
      operations: own,
    });
  }
  // the registries: the tool's own rows replace the package's wording of a core code
  const registry = new Map<string, RegistryEntry>();
  const core = coreErrors(spec.name);
  const featureCodes = new Set<CoreCode>([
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
  for (const code of featureCodes) registry.set(code, core[code].entry);
  if (l2) registry.set(SkillNotFound.code, SkillNotFound.entry);
  for (const error of defined.flatMap(raisedBy))
    if (!registry.has(error.code) || Object.hasOwn(core, error.code))
      registry.set(error.code, error.entry);
  for (const error of spec.errors ?? []) registry.set(error.code, error.entry);
  const byCode = Order.mapInput(Order.String, (entry: { readonly code: string }) => entry.code);
  const warnings = (spec.warnings ?? []).map((warning) => warning.entry).toSorted(byCode);
  const tree: TreeDocument = {
    kind: "tree",
    binding: "cli",
    level: spec.level,
    surface: spec.surface,
    ...(shared.size > 0 ? { arguments: [...shared.values()] } : {}),
    ...(collectionOrder.length > 0 ? { collections: collectionOrder.map(collectionSummary) } : {}),
    ...(spec.groups === undefined ? {} : { groups: spec.groups }),
    ...(spec.verbs === undefined ? {} : { verbs: spec.verbs }),
    operations: entries,
  };
  const [problem] = declarationProblems(tree);
  if (problem !== undefined) throw new Error(`${spec.name}: ${problem}`);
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
  if (document !== undefined) return document.operations.map((entry) => entry.operation);
  return [...rootIds(catalog), ...catalog.collections.keys()];
};

/** The operation `id` of a catalog; throws by its name when the catalog has none. */
export const operationOf = <R>(catalog: Catalog<R>, id: string): CatalogOperation<R> => {
  const operation = catalog.operations.get(id);
  if (operation === undefined)
    throw new Error(`${id} is no operation of the ${catalog.binding} catalog`);
  return operation;
};

/** The definition of a tool's own operation; throws for one of the package's builtins, which has none. */
export const definitionOf = <R>(operation: CatalogOperation<R>): AnyOperation<R> => {
  const definition = operation.definition;
  if (definition === undefined)
    throw new Error(`${operation.document.operation} is the package's own and has no definition`);
  return definition;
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

/** The most characters the lines of one tool's operations hold (ATIP-0040 4.1 item 2). */
const OPERATION_LINES_MAX = 4000;

/** The first sentence of a summary, on one line (ATIP-0040 4.1 item 2). */
const firstSentence = (summary: string): string => {
  const end = summary.search(/\n|\. /);
  return end === -1 ? summary : summary.slice(0, end);
};

/** What each operation does, one line each, or nothing when the lines are too long for a description. */
const operationLines = (catalog: Catalog, operations: ReadonlyArray<string>): string => {
  const lines = operations
    .map((id) => `${id}: ${firstSentence(catalog.operations.get(id)?.document.summary ?? "")}`)
    .join("\n");
  return [...lines].length > OPERATION_LINES_MAX ? "" : `\nOperations:\n${lines}`;
};

/**
 * The MCP `tools/list` entries of a catalog (ATIP-0040 4.1): the tools `read`, `write` and `destructive` that have an
 * operation, each taking `{operation, arguments}` with `operation` an `enum` of the ids of its effect in the order of
 * the tree, and answering the envelope; the catalog is reached through `read` with `{"operation": "schema"}`. With
 * `describeOperations`, a tool whose operations fit says what each one does.
 */
export const toolsList = (
  catalog: Catalog,
  describeOperations = false,
): ReadonlyArray<JsonObject> =>
  MCP_TOOLS.flatMap((name) => {
    const operations = [...catalog.operations]
      .filter(([, operation]) => operation.document.effect === name)
      .map(([id]) => id);
    if (operations.length === 0) return [];
    return [
      {
        name,
        description: describeOperations
          ? MCP_DESCRIPTIONS[name] + operationLines(catalog, operations)
          : MCP_DESCRIPTIONS[name],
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
