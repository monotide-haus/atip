/**
 * Collections (ATIP-0018 1.2, ATIP-0022 4.1) and their query registry (ATIP-0031 and ATIP-0032). A collection is declared once with
 * `defineCollection`; `defineTool` takes the collections in the order its catalog lists them, each parent before its
 * children, and `builtin.skills` where the package's guide collection stands (last when the tool does not place it).
 */
import type { CollectionSummary } from "./catalog/documents.ts";
import { domainProblem } from "./domain.ts";
import { parseFieldPath } from "./fields.ts";
import type { JsonObject } from "./json.ts";
import { isWord } from "./operation.ts";

/** A queryable field of a collection's items (ATIP-0031 2). */
export type QueryField = {
  /** An ATIP-0029 1 field path into the collection's item. */
  readonly name: string;
  readonly valueType?: "boolean" | "integer" | "number" | "enum";
  readonly possibleValues?: ReadonlyArray<string>;
  readonly domain?: JsonObject;
  readonly repeatable?: true;
  readonly operators: ReadonlyArray<string>;
  readonly sortable?: true;
  readonly help: string;
};

/** An includable relation (ATIP-0032 2): the member of the item that holds the related item or items. */
export type Relation = {
  readonly name: string;
  readonly collection: string;
  readonly many?: true;
  /** Required with `many`, the largest `include.<relation>.limit`. */
  readonly maxLimit?: number;
  /** Optional on `2.1` with `many`, at most `maxLimit`: the limit applied when `include.<relation>.limit` is omitted. */
  readonly defaultLimit?: number;
  /** The selectable paths of the target's item on this relation, and the default selection. */
  readonly fields?: ReadonlyArray<string>;
};

/** The query limits (ATIP-0031 4), every one a positive integer. */
export type QueryLimits = {
  readonly depth: number;
  readonly conditions: number;
  readonly listItems: number;
  readonly maxLimit: number;
};

/** A collection's query registry (ATIP-0022 4.1 `query`, ATIP-0031 and ATIP-0032). */
export type QueryRegistry = {
  readonly defaultSort?: ReadonlyArray<string>;
  readonly fields: ReadonlyArray<QueryField>;
  readonly relations?: ReadonlyArray<Relation>;
  readonly limits: QueryLimits;
};

export type CollectionSpec = {
  /** A plural kebab-case noun (a singular one for a singleton). */
  readonly collection: string;
  readonly summary: string;
  readonly parent?: string;
  readonly singleton?: true;
  /** The singular of a plural name that does not end in `s` (`person` of `people`). The tool declares contract `2.1`. */
  readonly singular?: string;
  /** The name of the item's JSON Schema in the `schemas` answers of the collection's operations (`Member`). */
  readonly item?: string;
  readonly query?: QueryRegistry;
  /** Ids of the tool's guides that apply to the collection; in its document, not in the tree. */
  readonly guides?: ReadonlyArray<string>;
};

/** A defined collection. */
export interface Collection {
  readonly kind: "collection";
  readonly spec: CollectionSpec;
}

/** The comparison operators (ATIP-0031 2) and the logical ones (ATIP-0031 3 rule 8). */
export const COMPARISON_OPERATORS: ReadonlyArray<string> = [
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
];
export const LOGICAL_OPERATORS: ReadonlyArray<string> = ["$and", "$or", "$not"];

/** The operators ATIP-0031 2 allows on a field of its value type. */
export const allowedOperators = (
  field: Pick<QueryField, "valueType" | "repeatable" | "domain">,
): ReadonlyArray<string> => {
  if (field.repeatable === true) return ["$exists", "$contains"];
  const equality = ["$eq", "$ne", "$in", "$nin", "$exists"];
  const valueType = field.valueType ?? "string";
  if (valueType === "enum") return equality;
  if (valueType === "boolean") return ["$eq", "$ne", "$exists"];
  if (valueType === "integer" || valueType === "number")
    return [...equality, "$lt", "$lte", "$gt", "$gte"];
  valueType satisfies "string";
  const format = field.domain?.["format"];
  return [
    ...equality,
    "$contains",
    "$startsWith",
    ...(format === "date" || format === "date-time" ? ["$lt", "$lte", "$gt", "$gte"] : []),
  ];
};

const positive = (value: number): boolean => Number.isSafeInteger(value) && value > 0;

/** One collection (ATIP-0018 1.2, ATIP-0022 4.1); throws on what its document or query registry cannot say. */
export const defineCollection = (spec: CollectionSpec): Collection => {
  const name = spec.collection;
  if (!isWord(name))
    throw new Error(`${name}: a collection name is a kebab-case noun (ATIP-0018 1.1)`);
  if (name === "schema" || name === "skills")
    throw new Error(`${name}: the name is reserved (ATIP-0018 1.3 R5)`);
  if (name === "atip")
    throw new Error(
      `${name}: the name is reserved: the components atip.* of the derived OpenAPI document are the contract's (ATIP-0052 1.1 item 5)`,
    );
  if (spec.summary === "") throw new Error(`${name}: a collection has a summary (ATIP-0022 4.1)`);
  if (spec.item !== undefined && !/^[A-Za-z][A-Za-z0-9]*$/.test(spec.item))
    throw new Error(`${name}: item names a schema (ATIP-0022 4.1)`);
  const guides = spec.guides;
  if (guides !== undefined && (guides.length === 0 || new Set(guides).size !== guides.length))
    throw new Error(`${name}: guides names each guide once and at least one (ATIP-0022 4.1)`);
  const query = spec.query;
  if (query !== undefined) {
    const where = `${name}: query`;
    const { limits } = query;
    if (![limits.depth, limits.conditions, limits.listItems, limits.maxLimit].every(positive))
      throw new Error(`${where}: limits are positive integers (ATIP-0031 4)`);
    if (query.fields.length === 0)
      throw new Error(`${where}: a query registry has a field (ATIP-0022 4.1)`);
    const names = new Set<string>();
    for (const field of query.fields) {
      const label = `${where} field ${field.name}`;
      if (typeof parseFieldPath(field.name) === "string")
        throw new Error(`${label}: the name is an ATIP-0029 1 field path`);
      if (names.has(field.name)) throw new Error(`${label} is declared twice`);
      names.add(field.name);
      if (field.help === "") throw new Error(`${label}: a field has help (ATIP-0031 2)`);
      if ((field.valueType === "enum") !== (field.possibleValues !== undefined))
        throw new Error(`${label}: possibleValues is declared exactly by an enum (ATIP-0019 1.1)`);
      if (field.domain !== undefined) {
        const problem = domainProblem(field.valueType ?? "string", field.domain);
        if (problem !== undefined) throw new Error(`${label}: ${problem}`);
      }
      const allowed = allowedOperators(field);
      if (field.operators.length === 0)
        throw new Error(`${label}: a field has an operator (ATIP-0031 2)`);
      const outside = field.operators.find((operator) => !allowed.includes(operator));
      if (outside !== undefined)
        throw new Error(`${label}: ${outside} is not an operator of its type (ATIP-0031 2)`);
      if (field.repeatable === true && field.sortable === true)
        throw new Error(`${label}: a repeatable field is not sortable (ATIP-0031 5)`);
    }
    const sortable = new Set([
      "id",
      ...query.fields.filter((field) => field.sortable === true).map((field) => field.name),
    ]);
    const sorted = new Set<string>();
    for (const entry of query.defaultSort ?? []) {
      const path = entry.startsWith("-") ? entry.slice(1) : entry;
      if (!sortable.has(path) || sorted.has(path))
        throw new Error(
          `${where}: defaultSort ${entry} is a sortable field named once (ATIP-0031 5)`,
        );
      sorted.add(path);
    }
    const relations = new Set<string>();
    for (const relation of query.relations ?? []) {
      const label = `${where} relation ${relation.name}`;
      if (relations.has(relation.name)) throw new Error(`${label} is declared twice`);
      relations.add(relation.name);
      if ((relation.many === true) !== (relation.maxLimit !== undefined))
        throw new Error(
          `${label}: maxLimit is declared exactly by a relation with many (ATIP-0032 2)`,
        );
      if (relation.maxLimit !== undefined && !positive(relation.maxLimit))
        throw new Error(`${label}: maxLimit is a positive integer`);
      if (relation.defaultLimit !== undefined) {
        if (relation.many !== true)
          throw new Error(
            `${label}: defaultLimit is declared only on a relation with many (ATIP-0032 2)`,
          );
        if (!positive(relation.defaultLimit))
          throw new Error(`${label}: defaultLimit is a positive integer (ATIP-0032 2)`);
        if (relation.maxLimit !== undefined && relation.defaultLimit > relation.maxLimit)
          throw new Error(
            `${label}: defaultLimit (${relation.defaultLimit}) exceeds maxLimit (${relation.maxLimit}) (ATIP-0032 2)`,
          );
      }
    }
  }
  return { kind: "collection", spec };
};

/** The collection document a collection summary of the tree holds (ATIP-0022 3.1, 4.1), members at their default omitted. */
export const collectionSummary = (spec: CollectionSpec): CollectionSummary => ({
  collection: spec.collection,
  summary: spec.summary,
  ...(spec.parent === undefined ? {} : { parent: spec.parent }),
  ...(spec.singleton === true ? { singleton: true } : {}),
  ...(spec.singular === undefined ? {} : { singular: spec.singular }),
  ...(spec.item === undefined ? {} : { item: `#/schemas/${spec.item}` }),
  ...(spec.query === undefined ? {} : { query: spec.query }),
});
