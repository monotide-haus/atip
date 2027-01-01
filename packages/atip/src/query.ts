/**
 * The query profile (ATIP-0031, ATIP-0032): the checks of a request's `where`, `sort` and `include` against the
 * collection's `query` registry, and the layered `Where*` and `Include` schemas of an operation's `schemas` answer
 * (ATIP-0031 6 and ATIP-0032 3). The limits of ATIP-0031 4 are checked first, so that an overly deep or long `where` answers `INPUT_TOO_LARGE`
 * (`TOO_COMPLEX`) and never `INPUT_INVALID` (ATIP-0024 1.1 step 2).
 */
import { type FailureDetails, ToolFailure } from "./codes.ts";
import {
  LOGICAL_OPERATORS,
  type QueryField,
  type QueryRegistry,
  type Relation,
} from "./collection.ts";
import { valueSchema } from "./input.ts";
import { isJsonObject, type Json, type JsonObject, pointerToken } from "./json.ts";
import { checkValue } from "./schema-check.ts";
import { suggest } from "./suggest.ts";

/** What a relation's target collection offers a request: its registry and its selectable paths (ATIP-0032 2 rule 2). */
export interface RelationTarget {
  readonly query?: QueryRegistry;
  /** The `fields` the target's list (else get) output declares. */
  readonly fields?: { readonly keep: ReadonlyArray<string>; readonly paths: ReadonlyArray<string> };
}

/** The registry of an operation's collection and how its relations resolve. */
export interface QueryScope {
  readonly collection: string;
  readonly query: QueryRegistry;
  readonly target: (relation: Relation) => RelationTarget;
}

const refuse = (code: string, details: FailureDetails): ToolFailure =>
  new ToolFailure({ code, details });
/** One violation of a class of ATIP-0024 1.1 step 2 that is `INPUT_INVALID`: the core answers those of one class together. */
const invalid = (
  reason: string,
  message: string,
  field: string,
  extra: Partial<FailureDetails> = {},
): FailureDetails => ({ reason, message, field, ...extra });
/** A name that is none of `expected`, with the nearest of them (ATIP-0024 2.1). */
const noneOf = (
  reason: string,
  message: string,
  field: string,
  name: string,
  expected: ReadonlyArray<string>,
): FailureDetails =>
  invalid(reason, message, field, { expected, suggestions: suggest(name, expected) });
/** An operator that is none of `expected`: the nearest are found without the `$` every operator begins with, which `eq` lacks. */
const noOperator = (
  message: string,
  field: string,
  operator: string,
  expected: ReadonlyArray<string>,
): FailureDetails =>
  invalid("OPERATOR_NOT_ALLOWED", message, field, {
    expected,
    suggestions: suggest(
      operator.replace(/^\$/u, ""),
      expected.map((known) => known.slice(1)),
    ).map((word) => `$${word}`),
  });

// ---------------------------------------------------------------------------------------------------- schemas

const scalarSchema = (field: QueryField): JsonObject => valueSchema(field);

/** One operator's operand (ATIP-0031 2 rule 3, 6 rule 1). */
const operandSchema = (
  operator: string,
  field: QueryField,
  scalar: JsonObject,
  limits: QueryRegistry["limits"],
): JsonObject => {
  if (operator === "$in" || operator === "$nin")
    return {
      type: "array",
      items: scalar,
      minItems: 1,
      maxItems: limits.listItems,
      uniqueItems: true,
    };
  if (operator === "$exists") return { type: "boolean" };
  if (operator === "$contains")
    return field.repeatable === true ? scalar : { type: "string", minLength: 1 };
  if (operator === "$startsWith") return { type: "string", minLength: 1 };
  return scalar;
};

/** `WhereField<k>`: the bare scalar (when `$eq` is allowed) or a closed object of the field's operators. */
const fieldCondition = (field: QueryField, limits: QueryRegistry["limits"]): JsonObject => {
  const scalar = scalarSchema(field);
  const object: JsonObject = {
    type: "object",
    minProperties: 1,
    additionalProperties: false,
    properties: Object.fromEntries(
      field.operators.map((operator) => [operator, operandSchema(operator, field, scalar, limits)]),
    ),
  };
  return field.operators.includes("$eq") ? { anyOf: [scalar, object] } : object;
};

/** The field conditions and the levels `0..depth` of one registry, under `field(k)` and `level(d)` (ATIP-0031 6 rule 1). */
const whereLayers = (
  query: QueryRegistry,
  field: (k: number) => string,
  level: (d: number) => string,
): Record<string, JsonObject> => {
  const { limits } = query;
  const out: Record<string, JsonObject> = {};
  const base: Record<string, Json> = {};
  query.fields.forEach((entry, k) => {
    out[field(k)] = fieldCondition(entry, limits);
    base[entry.name] = { $ref: `#/schemas/${field(k)}` };
  });
  // every level below the root refuses an empty object (ATIP-0031 3 rule 5); the root level takes `{}` (ATIP-0031 3 rule 4)
  const closed = (d: number): JsonObject =>
    d < limits.depth
      ? { type: "object", minProperties: 1, additionalProperties: false }
      : { type: "object", additionalProperties: false };
  out[level(0)] = { ...closed(0), properties: { ...base } };
  for (let d = 1; d <= limits.depth; d++) {
    const below = { $ref: `#/schemas/${level(d - 1)}` };
    const list = { type: "array", minItems: 1, maxItems: limits.listItems, items: below };
    out[level(d)] = { ...closed(d), properties: { ...base, $and: list, $or: list, $not: below } };
  }
  return out;
};

/** The `Where*` and `Include` schemas an operation that takes `where` or `include` publishes (ATIP-0031 6 and ATIP-0032 3). */
export const querySchemas = (
  scope: QueryScope,
  want: { readonly where: boolean; readonly include: boolean },
): Record<string, JsonObject> => {
  const out: Record<string, JsonObject> = {};
  if (want.where) {
    Object.assign(
      out,
      whereLayers(
        scope.query,
        (k) => `WhereField${k}`,
        (d) => `Where${d}`,
      ),
    );
    out["Where"] = { $ref: `#/schemas/Where${scope.query.limits.depth}` };
  }
  if (want.include) {
    const properties: Record<string, Json> = {};
    (scope.query.relations ?? []).forEach((relation, m) => {
      const options: Record<string, Json> = {
        fields: { type: "array", items: { type: "string" } },
      };
      if (relation.many === true) {
        options["limit"] = {
          type: "integer",
          minimum: 1,
          ...(relation.maxLimit === undefined ? {} : { maximum: relation.maxLimit }),
          ...(relation.defaultLimit === undefined ? {} : { default: relation.defaultLimit }),
        };
        const target = scope.target(relation).query;
        if (target !== undefined) {
          Object.assign(
            out,
            whereLayers(
              target,
              (k) => `WhereRelation${m}Field${k}`,
              (d) => `WhereRelation${m}Level${d}`,
            ),
          );
          options["where"] = { $ref: `#/schemas/WhereRelation${m}Level${target.limits.depth}` };
        }
      }
      properties[relation.name] = {
        type: "object",
        additionalProperties: false,
        properties: options,
      };
    });
    out["Include"] = { type: "object", additionalProperties: false, properties };
  }
  return out;
};

// ---------------------------------------------------------------------------------------------------- limits

/** The conditions of a `where` (ATIP-0031 4), and the first depth or list-length violation. */
const countWhere = (
  where: Json,
  limits: QueryRegistry["limits"],
  at: string,
): { readonly conditions: number; readonly failure?: ToolFailure } => {
  let conditions = 0;
  let deepest = 0;
  let failure: ToolFailure | undefined;
  const tooMany = (pointer: string, length: number) => {
    failure ??= refuse("INPUT_TOO_LARGE", {
      reason: "TOO_COMPLEX",
      message: `a list of the where has ${length} items; the limit is ${limits.listItems}`,
      field: pointer,
      expected: [String(limits.listItems)],
    });
  };
  // the walk stops below `limits.depth`: one level past it is all the refusal needs, so a deep nest costs no stack
  const walk = (node: Json, depth: number, pointer: string): void => {
    if (!isJsonObject(node)) return;
    deepest = Math.max(deepest, depth);
    if (depth > limits.depth) return;
    for (const [key, value] of Object.entries(node)) {
      const here = `${pointer}/${pointerToken(key)}`;
      if (key === "$and" || key === "$or") {
        if (!Array.isArray(value)) continue;
        if (value.length > limits.listItems) tooMany(here, value.length);
        value.forEach((element, index) => walk(element, depth + 1, `${here}/${index}`));
      } else if (key === "$not") walk(value, depth + 1, here);
      else if (isJsonObject(value))
        for (const [operator, operand] of Object.entries(value)) {
          conditions++;
          if (
            (operator === "$in" || operator === "$nin") &&
            Array.isArray(operand) &&
            operand.length > limits.listItems
          )
            tooMany(`${here}/${pointerToken(operator)}`, operand.length);
        }
      else conditions++;
    }
  };
  walk(where, 0, at);
  if (deepest > limits.depth)
    return {
      conditions,
      failure: refuse("INPUT_TOO_LARGE", {
        reason: "TOO_COMPLEX",
        message: `the where is ${deepest} logical operators deep; the limit is ${limits.depth}`,
        field: at,
        expected: [String(limits.depth)],
      }),
    };
  return failure === undefined ? { conditions } : { conditions, failure };
};

/** The first violation of `query.limits` by a request's `where` and `include.<relation>.where` (ATIP-0031 4). */
export const limitFailure = (scope: QueryScope, document: JsonObject): ToolFailure | undefined => {
  let conditions = 0;
  let pointer = "/where";
  if (document["where"] !== undefined) {
    const counted = countWhere(document["where"], scope.query.limits, "/where");
    if (counted.failure !== undefined) return counted.failure;
    conditions += counted.conditions;
  }
  const include = document["include"];
  if (isJsonObject(include))
    for (const [name, options] of Object.entries(include)) {
      const relation = (scope.query.relations ?? []).find((candidate) => candidate.name === name);
      const target = relation === undefined ? undefined : scope.target(relation).query;
      if (!isJsonObject(options) || options["where"] === undefined || target === undefined)
        continue;
      const at = `/include/${pointerToken(name)}/where`;
      const counted = countWhere(options["where"], target.limits, at);
      if (counted.failure !== undefined) return counted.failure;
      conditions += counted.conditions;
      if (conditions > scope.query.limits.conditions) pointer = at;
    }
  if (conditions > scope.query.limits.conditions)
    return refuse("INPUT_TOO_LARGE", {
      reason: "TOO_COMPLEX",
      message: `the query has ${conditions} conditions; the limit is ${scope.query.limits.conditions}`,
      field: pointer,
      expected: [String(scope.query.limits.conditions)],
    });
  return undefined;
};

/**
 * Class (d) of ATIP-0024 1.1 step 2: `limit` over `query.limits.maxLimit` (ATIP-0031 4), then `include.<relation>.limit` over the
 * relation's `maxLimit` (ATIP-0032 2) in the order `query.relations` declares the relations, whatever order the request
 * names them in. Refused before the `Input` schema reports it; a relation's limit that is no integer of at least 1 is
 * class (c), `queryProblems`.
 */
export const maxLimitProblems = (
  scope: QueryScope,
  document: JsonObject,
): ReadonlyArray<FailureDetails> => {
  const out: Array<FailureDetails> = [];
  const limit = document["limit"];
  const max = scope.query.limits.maxLimit;
  if (typeof limit === "number" && limit > max)
    out.push(
      invalid("INVALID_VALUE", `limit is over the page size of ${max}`, "/limit", {
        expected: [String(max)],
      }),
    );
  const include = document["include"];
  if (!isJsonObject(include)) return out;
  for (const relation of scope.query.relations ?? []) {
    const options = include[relation.name];
    const given = isJsonObject(options) ? options["limit"] : undefined;
    if (relation.maxLimit !== undefined && typeof given === "number" && given > relation.maxLimit)
      out.push(
        invalid(
          "INVALID_VALUE",
          `limit is over the maxLimit of ${relation.name}`,
          `/include/${pointerToken(relation.name)}/limit`,
          { expected: [String(relation.maxLimit)] },
        ),
      );
  }
  return out;
};

// ---------------------------------------------------------------------------------------------------- the profile

/** The pointer of the first `null` in a value, found without recursion: a field's value may nest as deep as its bytes allow. */
const nullAt = (value: Json, pointer: string): string | undefined => {
  const pending: Array<readonly [Json, string]> = [[value, pointer]];
  for (let next = pending.pop(); next !== undefined; next = pending.pop()) {
    const [node, at] = next;
    if (node === null) return at;
    // children go on the stack last first, so the first null in document order is the one found
    if (Array.isArray(node))
      for (let index = node.length - 1; index >= 0; index--) {
        const element: Json | undefined = node[index];
        if (element !== undefined) pending.push([element, `${at}/${index}`]);
      }
    else if (isJsonObject(node))
      for (const [key, element] of Object.entries(node).toReversed())
        pending.push([element, `${at}/${pointerToken(key)}`]);
  }
  return undefined;
};

const scalarFits = (field: QueryField, value: Json): boolean =>
  value !== null &&
  typeof value !== "object" &&
  checkValue(value, scalarSchema(field)) === undefined;

/** Whether the operand of `operator` is one or more values of the field itself. */
const takesValues = (field: QueryField, operator: string): boolean =>
  operator !== "$exists" &&
  operator !== "$startsWith" &&
  (operator !== "$contains" || field.repeatable === true);

/** A refused value of a field whose values are a list is answered with the list. */
const valuesOf = ({ possibleValues }: QueryField): { expected?: ReadonlyArray<string> } =>
  possibleValues === undefined ? {} : { expected: possibleValues };

/** What is wrong with the operand of an operator the field declares; `undefined` when it fits. */
const operandProblem = (field: QueryField, operator: string, operand: Json): string | undefined => {
  if (operator === "$exists")
    return typeof operand === "boolean" ? undefined : `${operator} takes true or false`;
  if (operator === "$in" || operator === "$nin") {
    if (!Array.isArray(operand) || operand.length === 0)
      return `${operator} takes a non-empty list of values of ${field.name}`;
    // the values are scalars before they are compared, so the comparison never descends into a nested value
    return operand.every((element) => scalarFits(field, element)) &&
      new Set(operand).size === operand.length
      ? undefined
      : `${operator} takes distinct values of ${field.name}`;
  }
  if (operator === "$contains") {
    const fits =
      field.repeatable === true
        ? scalarFits(field, operand)
        : typeof operand === "string" && operand.length > 0;
    return fits
      ? undefined
      : `${operator} takes ${field.repeatable === true ? "one value" : "a non-empty string"} on ${field.name}`;
  }
  if (operator === "$startsWith")
    return typeof operand === "string" && operand.length > 0
      ? undefined
      : `${operator} takes a non-empty string`;
  return scalarFits(field, operand) ? undefined : `the operand is no value of ${field.name}`;
};

/** One field's condition (ATIP-0031 2, 3 rules 5 and 7): its violations go to `out`. */
const checkCondition = (
  field: QueryField,
  value: Json,
  pointer: string,
  out: Array<FailureDetails>,
): void => {
  const operators = field.operators;
  if (Array.isArray(value)) {
    out.push(
      invalid(
        "INVALID_VALUE",
        `${field.name} takes one value or a condition; use $in or $contains for several`,
        pointer,
      ),
    );
    return;
  }
  if (!isJsonObject(value)) {
    if (!operators.includes("$eq"))
      out.push(
        invalid("OPERATOR_NOT_ALLOWED", `${field.name} takes no bare value`, pointer, {
          expected: operators,
        }),
      );
    else if (!scalarFits(field, value))
      out.push(
        invalid(
          "INVALID_VALUE",
          `the value is no value of ${field.name}`,
          pointer,
          valuesOf(field),
        ),
      );
    return;
  }
  const conditions = Object.entries(value);
  if (conditions.length === 0)
    out.push(invalid("INVALID_VALUE", `the condition on ${field.name} is empty`, pointer));
  for (const [operator, operand] of conditions) {
    const here = `${pointer}/${pointerToken(operator)}`;
    if (!operators.includes(operator)) {
      out.push(
        noOperator(`an operator that is none of those of ${field.name}`, here, operator, operators),
      );
      continue;
    }
    const why = operandProblem(field, operator, operand);
    if (why !== undefined)
      out.push(
        invalid("INVALID_VALUE", why, here, takesValues(field, operator) ? valuesOf(field) : {}),
      );
  }
};

/** A `where` object, or one nested in it, against a registry (ATIP-0031 2, 3): its violations go to `out`. */
const checkConditions = (
  collection: string,
  query: QueryRegistry,
  where: Json,
  pointer: string,
  out: Array<FailureDetails>,
  root = true,
): void => {
  if (!isJsonObject(where)) {
    out.push(invalid("INVALID_VALUE", "where is an object of conditions", pointer));
    return;
  }
  const members = Object.entries(where);
  if (!root && members.length === 0)
    out.push(invalid("INVALID_VALUE", "a nested where is not empty", pointer));
  for (const [key, value] of members) {
    const here = `${pointer}/${pointerToken(key)}`;
    if (key === "$not") checkConditions(collection, query, value, here, out, false);
    else if (LOGICAL_OPERATORS.includes(key)) {
      if (!Array.isArray(value) || value.length === 0)
        out.push(invalid("INVALID_VALUE", `${key} takes a non-empty list of where objects`, here));
      else
        for (const [index, element] of value.entries())
          checkConditions(collection, query, element, `${here}/${index}`, out, false);
    } else if (key.startsWith("$"))
      out.push(noOperator("a $ key is none of $and, $or, $not", here, key, LOGICAL_OPERATORS));
    else {
      const field = query.fields.find((candidate) => candidate.name === key);
      if (field === undefined)
        out.push(
          noneOf(
            "UNKNOWN_FIELD",
            `a key is no queryable field of ${collection}`,
            here,
            key,
            query.fields.map((candidate) => candidate.name),
          ),
        );
      else checkCondition(field, value, here, out);
    }
  }
};

/** A whole `where`: the first `null` alone when it holds one, else every violation of its conditions. */
const checkWhere = (
  collection: string,
  query: QueryRegistry,
  where: Json,
  pointer: string,
  out: Array<FailureDetails>,
): void => {
  const at = nullAt(where, pointer);
  if (at === undefined) checkConditions(collection, query, where, pointer, out);
  else
    out.push(
      invalid("INVALID_VALUE", "where holds no null; test for absence with $exists: false", at),
    );
};

/** The selectable paths of `include.<relation>.fields` (ATIP-0032 2 rule 2). */
export const relationSelectable = (
  relation: Relation,
  target: RelationTarget,
): ReadonlyArray<string> =>
  relation.fields ?? [...(target.fields?.paths ?? []), ...(target.fields?.keep ?? [])];

/** The options of one relation of `include` (ATIP-0032 2 rules 2, 7 and 8): its violations go to `out`. */
const checkRelation = (
  scope: QueryScope,
  relation: Relation,
  options: Json,
  at: string,
  out: Array<FailureDetails>,
): void => {
  const name = relation.name;
  if (!isJsonObject(options)) {
    out.push(invalid("INVALID_VALUE", `the options of ${name} are an object`, at));
    return;
  }
  const target = scope.target(relation);
  const taken =
    relation.many === true
      ? target.query === undefined
        ? ["fields", "limit"]
        : ["fields", "where", "limit"]
      : ["fields"];
  for (const key of Object.keys(options))
    if (!taken.includes(key))
      out.push(
        noneOf(
          "INVALID_VALUE",
          `${name} takes ${taken.join(", ")}`,
          `${at}/${pointerToken(key)}`,
          key,
          taken,
        ),
      );
  const where = options["where"];
  if (where !== undefined && target.query !== undefined && taken.includes("where"))
    checkWhere(relation.collection, target.query, where, `${at}/where`, out);
  // what the `Include` schema says of the options, said here: `checkValue` follows no `$ref` (ATIP-0032 3); the upper
  // bound of `limit` is class (d), `maxLimitProblems`
  const limit = options["limit"];
  if (
    limit !== undefined &&
    taken.includes("limit") &&
    !(typeof limit === "number" && Number.isSafeInteger(limit) && limit >= 1)
  )
    out.push(
      invalid("INVALID_VALUE", `the limit of ${name} is an integer of at least 1`, `${at}/limit`),
    );
  const fields = options["fields"];
  if (fields === undefined) return;
  if (!Array.isArray(fields)) {
    out.push(
      invalid("INVALID_VALUE", `the fields of ${name} are a list of field paths`, `${at}/fields`),
    );
    return;
  }
  const selectable = relationSelectable(relation, target);
  for (const [index, path] of fields.entries()) {
    const here = `${at}/fields/${index}`;
    if (typeof path !== "string")
      out.push(invalid("INVALID_VALUE", `the fields of ${name} are field paths`, here));
    else if (!selectable.includes(path))
      out.push(
        noneOf(
          "INVALID_VALUE",
          `a path is not a selectable path of ${name}`,
          here,
          path,
          selectable,
        ),
      );
  }
};

/**
 * Class (c) of ATIP-0024 1.1 step 2: every violation of the query profile by a request's `where`, then `sort`, then
 * `include` (ATIP-0031 2 to 5 and ATIP-0032 2).
 */
export const queryProblems = (
  scope: QueryScope,
  document: JsonObject,
): ReadonlyArray<FailureDetails> => {
  const { query, collection } = scope;
  const out: Array<FailureDetails> = [];
  const where = document["where"];
  if (where !== undefined) checkWhere(collection, query, where, "/where", out);
  const sort = document["sort"];
  if (Array.isArray(sort)) {
    const sortable = [
      "id",
      ...query.fields.filter((field) => field.sortable === true).map((field) => field.name),
    ];
    const seen = new Set<string>();
    for (const [index, entry] of sort.entries()) {
      if (typeof entry !== "string") continue;
      const path = entry.startsWith("-") ? entry.slice(1) : entry;
      const at = `/sort/${index}`;
      if (!sortable.includes(path))
        out.push(noneOf("SORT_NOT_ALLOWED", "a path of sort is not sortable", at, path, sortable));
      else if (seen.has(path)) out.push(invalid("INVALID_VALUE", "a path is in sort twice", at));
      seen.add(path);
    }
  }
  const include = document["include"];
  if (include === undefined) return out;
  if (!isJsonObject(include)) {
    out.push(invalid("INVALID_VALUE", "include is an object of relations", "/include"));
    return out;
  }
  const relations = query.relations ?? [];
  for (const [name, options] of Object.entries(include)) {
    const at = `/include/${pointerToken(name)}`;
    const relation = relations.find((candidate) => candidate.name === name);
    if (relation === undefined)
      out.push(
        noneOf(
          "RELATION_NOT_ALLOWED",
          `a key of include is no relation of ${collection}`,
          at,
          name,
          relations.map((candidate) => candidate.name),
        ),
      );
    else checkRelation(scope, relation, options, at, out);
  }
  return out;
};
