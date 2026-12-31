/**
 * The catalog a binding serves, projected from the CLI catalog (ATIP-0025 2.1), and as a party that is shown no
 * `planDigest` reads it (ATIP-0041 1.7).
 */
import type { Binding, Catalog, CatalogOperation } from "../catalog.ts";
import { reachable, refName } from "../fields.ts";
import type { AnyArgument } from "../input.ts";
import { isJsonObject, isString, type Json, omitKeys, sameJson } from "../json.ts";
import { type Constraint, namedBy, splitId } from "../operation.ts";
import type {
  CollectionDocument,
  OperationDocument,
  SchemasDocument,
  TreeDocument,
} from "./documents.ts";

/** Whether an operation takes a `path` argument. */
const takesPath = (operation: CatalogOperation): boolean =>
  operation.arguments.some((argument) => argument.valueType === "path");

/**
 * `operation` as shown without its argument `name`: not in the document's arguments and examples, nor in `Input` or a
 * `rejects` document (ATIP-0025 2.1). Validation is the catalog's it was taken from.
 */
const withoutArgument = <R>(operation: CatalogOperation<R>, name: string): CatalogOperation<R> => {
  const { arguments: listed, examples, ...rest } = operation.document;
  const args = (listed ?? []).filter(
    (entry) => (typeof entry === "string" ? entry : entry.name) !== name,
  );
  const all = operation.schemas.schemas;
  const { required, ...input } = all.Input;
  const properties = omitKeys(input.properties, [name]);
  const demanded = (required ?? []).filter((other) => other !== name);
  const { rejects } = operation.schemas;
  return {
    ...operation,
    arguments: operation.arguments.filter((argument) => argument.name !== name),
    document: {
      ...rest,
      ...(args.length === 0 ? {} : { arguments: args }),
      examples: examples.map((example) => omitKeys(example, [name])),
    },
    schemas: {
      ...operation.schemas,
      schemas: {
        ...all,
        Input: { ...input, properties, ...(demanded.length === 0 ? {} : { required: demanded }) },
      },
      ...(rejects === undefined
        ? {}
        : {
            rejects: rejects.map((refused) =>
              refused.map((document) => omitKeys(document, [name])),
            ),
          }),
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
    const held = schemas[name];
    if (held !== undefined) schemas[name] = unrequired(schemas, held, seen);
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
const withoutDigest = <R>(operation: CatalogOperation<R>): CatalogOperation<R> => {
  const shown = withoutArgument(operation, "planDigest");
  const { constraints, ...document } = shown.document;
  const kept = (constraints ?? []).filter(
    (constraint) => !namedBy(constraint).includes("planDigest"),
  );
  const schemas: SchemasDocument["schemas"] = { ...shown.schemas.schemas };
  const seen = new Set<string>();
  for (const output of document.outputs)
    if (output.kind === "report") unrequired(schemas, { $ref: output.schemaRef }, seen);
  return {
    ...shown,
    document: { ...document, ...(kept.length === 0 ? {} : { constraints: kept }) },
    schemas: { ...shown.schemas, schemas },
  };
};

/**
 * `constraint` as it reads where the server gives the argument `name` (ATIP-0043 1 step 9), which the caller never gives
 * and the server leaves out of a call the rule would refuse with it. `undefined` when it asks nothing of the caller.
 */
const withoutName = (constraint: Constraint, name: string): Constraint | undefined => {
  if (!namedBy(constraint).includes(name)) return constraint;
  switch (constraint.rule) {
    // the server's meets it
    case "atLeastOne":
      return undefined;
    case "exactlyOne":
    case "atMostOne": {
      const names = constraint.names.filter((other) => other !== name);
      return names.length < 2 ? undefined : { ...constraint, rule: "atMostOne", names };
    }
    case "requires": {
      const require = constraint.require.filter((other) => other !== name);
      return constraint.if.name === name || require.length === 0
        ? undefined
        : { ...constraint, require };
    }
    case "forbids": {
      const forbid = constraint.forbid.filter((other) => other !== name);
      return constraint.if.name === name || forbid.length === 0
        ? undefined
        : { ...constraint, forbid };
    }
    default:
      constraint satisfies never;
      return constraint;
  }
};

/** An operation as an MCP server that gives idempotency keys shows it: nothing of the key (ATIP-0043 1 step 9). */
const withoutKey = <R>(operation: CatalogOperation<R>): CatalogOperation<R> => {
  if (!operation.arguments.some((argument) => argument.name === "idempotencyKey")) return operation;
  const shown = withoutArgument(operation, "idempotencyKey");
  const { constraints, errors, ...document } = shown.document;
  const kept: Array<Constraint> = [];
  for (const constraint of constraints ?? []) {
    const left = withoutName(constraint, "idempotencyKey");
    // two rules may read alike once the key is out, and a relation is stated once (ATIP-0023 2 rule 5)
    if (left !== undefined && !kept.some((seen) => sameJson(seen, left))) kept.push(left);
  }
  const named = new Set([...kept, ...(document.validators ?? [])].map((rule) => rule.code));
  // a call delivered twice has one key, so it can still be answered that its first outcome is unknown
  const reconciliation = operation.definition?.spec.reconciliation?.error.code;
  const codes = (errors ?? []).filter(
    (code) => code === reconciliation || named.has(code) || !code.startsWith("IDEMPOTENCY_"),
  );
  return {
    ...shown,
    document: {
      ...document,
      ...(kept.length === 0 ? {} : { constraints: kept }),
      ...(codes.length === 0 ? {} : { errors: codes }),
    },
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
          operation.document.planMemory === undefined ? operation : withoutDigest(operation),
        ] as const,
    );
    found = { ...catalog, operations: new Map(operations) };
    undigested.set(catalog, found);
  }
  return found;
};

/** An argument as a binding other than the CLI shows it: without `cli`. */
const withoutCli = <A extends AnyArgument>(argument: A): Omit<A, "cli"> => {
  const { cli: _cli, ...rest } = argument;
  return rest;
};

/** The operation document a binding other than the CLI serves: no `cli`, no batch, no artifact (ATIP-0025 2.1). */
const projectOperation = <R>(operation: CatalogOperation<R>): CatalogOperation<R> => {
  const document = operation.document;
  const outputs = document.outputs.filter(
    (output) => output.batch !== true && output.kind !== "artifact",
  );
  const args = document.arguments?.map((entry) =>
    typeof entry === "string" ? entry : withoutCli(entry),
  );
  const memory = document.planMemory;
  const { batch: _batch, maxItems: _maxItems, ...input } = document.input;
  const projected: OperationDocument = {
    ...document,
    ...(memory === undefined ? {} : { planMemory: omitKeys(memory, ["directory"]) }),
    ...(args === undefined ? {} : { arguments: args }),
    outputs,
    input,
  };
  const all = operation.schemas.schemas;
  const inputRefs = Object.values(all.Input.properties).flatMap((property) => {
    const ref = property["$ref"];
    return typeof ref === "string" ? [refName(ref)] : [];
  });
  const keep = reachable(all, [
    ...outputs
      .flatMap((output) => [output.schemaRef, output.eventRef])
      .filter(isString)
      .map(refName),
    ...inputRefs,
  ]);
  return {
    ...operation,
    arguments: operation.arguments.map(withoutCli),
    document: projected,
    schemas: {
      ...operation.schemas,
      schemas: {
        ...Object.fromEntries(
          Object.entries(all).filter(([name]) => name === "Input" || keep.has(name)),
        ),
        Input: all.Input,
      },
    },
  };
};

/**
 * The catalog `binding` serves (ATIP-0025 2.1): the CLI catalog as it is; on HTTP and MCP without `cli` members, batches
 * and artifacts, and without the operations that take a `path` argument unless an MCP server runs over stdio; a
 * collection none of whose operations remain is left out, of the groups too, and a group left without one.
 */
export const projectCatalog = <R>(cli: Catalog<R>, binding: Binding, stdio = false): Catalog<R> => {
  if (binding === "cli") return cli;
  const keepPath = binding === "mcp" && stdio;
  const fills = binding === "mcp" && cli.mcpFillsKeys;
  const operations = new Map<string, CatalogOperation<R>>();
  for (const [id, operation] of cli.operations)
    if (keepPath || !takesPath(operation)) {
      const projected = projectOperation(operation);
      operations.set(id, fills ? withoutKey(projected) : projected);
    }
  const collections = new Map<string, CollectionDocument>();
  for (const [name, document] of cli.collections) {
    const own = document.operations.filter((entry) => operations.has(entry.operation));
    if (own.length > 0) collections.set(name, { ...document, operations: own });
  }
  const treeArguments = cli.tree.arguments;
  const summaries = (cli.tree.collections ?? []).filter((summary) =>
    collections.has(summary.collection),
  );
  const groups = (cli.tree.groups ?? []).flatMap((group) => {
    const kept = group.collections.filter((name) => collections.has(name));
    return kept.length === 0 ? [] : [{ ...group, collections: kept }];
  });
  const served = cli.tree.operations.filter((entry) => operations.has(entry.operation));
  // a declared word no operation of this binding uses is left out (ATIP-0022 3.1)
  const used = new Set(
    served.flatMap((entry) => {
      const { collection, verb } = splitId(entry.operation);
      return collection === undefined ? [] : [verb];
    }),
  );
  const verbs = (cli.tree.verbs ?? []).filter((row) => used.has(row.verb));
  const { collections: _collections, groups: _groups, verbs: _verbs, ...rest } = cli.tree;
  const tree: TreeDocument = {
    ...rest,
    binding,
    ...(treeArguments === undefined ? {} : { arguments: treeArguments.map(withoutCli) }),
    ...(summaries.length > 0 ? { collections: summaries } : {}),
    ...(groups.length > 0 ? { groups } : {}),
    ...(verbs.length > 0 ? { verbs } : {}),
    operations: served,
  };
  return { ...cli, binding, stdio, tree, collections, operations };
};
