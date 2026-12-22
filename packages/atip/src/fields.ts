/**
 * Field selection (ATIP-0030, ATIP-0029 1). A field path is a dot path into a record with `[]` into array elements; a member
 * whose name is not an identifier is a bracketed key `["…"]` in which only `\"` and `\\` are escapes, so each member has
 * one spelling and paths compare as text (ATIP-0029 1). `project` keeps the selected and kept paths of every record (ATIP-0030 4);
 * `selectable` says whether an output declares a path, a map key one deep included (ATIP-0030 3); `relaxSchemas` gives the
 * schemas a projected `data` validates against (ATIP-0030 5), which the derived OpenAPI and `tools/list` carry.
 */
import {
  isJsonObject,
  type Json,
  type JsonObject,
  type JsonSchema,
  pointerTokens,
  setMember,
} from "./json.ts";

export interface FieldStep {
  readonly name: string;
  /** `[]`: the step descends into each element of the array `name`. */
  readonly list: boolean;
}

/** What an output declares of its field selection (ATIP-0022 5.3 `fields`). */
export interface FieldsDeclaration {
  /** RFC 6901 pointer of the records in `data`, through object members; `""` is `data` itself. */
  readonly records: string;
  readonly paths: ReadonlyArray<string>;
  readonly keep?: ReadonlyArray<string>;
  readonly default?: ReadonlyArray<string>;
}

const IDENTIFIER = /^[A-Za-z_][A-Za-z0-9_]*$/;

/** One step in its single spelling: `.name` (or `name` first) for an identifier, else `["…"]`. */
const formatStep = (step: FieldStep, first: boolean): string => {
  const name = IDENTIFIER.test(step.name)
    ? `${first ? "" : "."}${step.name}`
    : `["${step.name.replaceAll("\\", "\\\\").replaceAll('"', '\\"')}"]`;
  return step.list ? `${name}[]` : name;
};

/** The path of `steps` in its single spelling. */
export const formatFieldPath = (steps: ReadonlyArray<FieldStep>): string =>
  steps.map((step, index) => formatStep(step, index === 0)).join("");

/** A path's steps, or why it is not a field path in its one spelling (ATIP-0029 1). */
export const parseFieldPath = (path: string): ReadonlyArray<FieldStep> | string => {
  const steps: Array<FieldStep> = [];
  let index = 0;
  while (index < path.length || steps.length === 0) {
    let name: string;
    if (path[index] === "[" && path[index + 1] === '"') {
      index += 2;
      name = "";
      for (;;) {
        const char = path[index];
        if (char === undefined) return `${path}: a bracketed key is not closed`;
        if (char === "\u0000") return `${path}: a key cannot hold U+0000`;
        if (char === "\\") {
          const escaped = path[index + 1];
          if (escaped !== '"' && escaped !== "\\")
            return `${path}: only \\" and \\\\ are escapes in a bracketed key`;
          name += escaped;
          index += 2;
        } else if (char === '"') {
          if (path[index + 1] !== "]") return `${path}: a bracketed key ends with "]`;
          index += 2;
          break;
        } else {
          name += char;
          index += 1;
        }
      }
      if (IDENTIFIER.test(name))
        return `${path}: ${name} is an identifier, written with a dot, never in brackets`;
    } else {
      if (steps.length > 0) {
        if (path[index] !== ".") return `${path}: a step starts with . or [" at ${index}`;
        index += 1;
      }
      const match = IDENTIFIER.exec(path.slice(index).split(/[.[]/, 1)[0] ?? "");
      if (match === null) return `${path}: a name is letters, digits and _, or a bracketed key`;
      name = match[0];
      index += name.length;
    }
    const list = path.startsWith("[]", index);
    if (list) index += 2;
    steps.push({ name, list });
  }
  return steps;
};

/** The paths of a CLI `--fields` value: split at commas outside bracketed keys (ATIP-0033 4); `undefined` when a key is not closed. */
export const splitFieldList = (value: string): ReadonlyArray<string> | undefined => {
  const paths: Array<string> = [];
  let current = "";
  let quoted = false;
  for (let index = 0; index < value.length; index++) {
    const char = value[index] ?? "";
    if (quoted) {
      current += char;
      if (char === "\\") {
        current += value[index + 1] ?? "";
        index += 1;
      } else if (char === '"') quoted = false;
    } else if (char === ",") {
      paths.push(current);
      current = "";
    } else {
      if (char === '"' && current.endsWith("[")) quoted = true;
      current += char;
    }
  }
  if (quoted) return undefined;
  paths.push(current);
  return paths;
};

// ---------------------------------------------------------------------------------------------------- schemas

/** A schema node through `$ref` into `schemas` and the null-admitting union, to the object or array it is (ATIP-0030 5). */
export const cutNode = (schemas: JsonObject, node: Json | undefined): JsonObject | undefined => {
  let current = node;
  for (let guard = 0; guard < 64 && isJsonObject(current); guard++) {
    const reference = current["$ref"];
    const anyOf = current["anyOf"];
    if (typeof reference === "string" && reference.startsWith("#/schemas/"))
      current = schemas[reference.slice("#/schemas/".length)];
    else if (
      Array.isArray(anyOf) &&
      anyOf.length === 2 &&
      anyOf.some((branch) => isJsonObject(branch) && branch["type"] === "null")
    )
      current = anyOf.find((branch) => !(isJsonObject(branch) && branch["type"] === "null"));
    else return current;
  }
  return undefined;
};

const propertiesOf = (node: JsonObject | undefined): JsonObject =>
  node !== undefined && isJsonObject(node["properties"]) ? node["properties"] : {};

/** The record schema of an output: through `records`, then into the elements of an array there (ATIP-0030 2). */
export const recordSchema = (
  schemas: JsonObject,
  root: string,
  records: string,
): JsonObject | undefined => {
  let current = cutNode(schemas, schemas[root]);
  for (const token of pointerTokens(records))
    current = cutNode(schemas, propertiesOf(current)[token]);
  return current?.["type"] === "array" ? cutNode(schemas, current["items"]) : current;
};

/** A map (ATIP-0030 3): an object schema whose `additionalProperties` is a schema and whose `properties` is absent or empty. */
const isMap = (node: JsonObject | undefined): boolean =>
  node !== undefined &&
  (isJsonObject(node["additionalProperties"]) || node["additionalProperties"] === true) &&
  Object.keys(propertiesOf(node)).length === 0;

/** The schema the steps of a path reach from a record schema. */
const schemaAt = (
  schemas: JsonObject,
  record: JsonObject | undefined,
  steps: ReadonlyArray<FieldStep>,
): JsonObject | undefined => {
  let current = record;
  for (const step of steps) {
    current = cutNode(schemas, propertiesOf(current)[step.name]);
    if (step.list)
      current = current?.["type"] === "array" ? cutNode(schemas, current["items"]) : undefined;
  }
  return current;
};

/**
 * Whether an output selects `path` (ATIP-0030 3, 4 rule 6): a declared or kept path, or one key of a declared map, one deep
 * (`labels[].region` through the declared `labels[]`).
 */
export const selectable = (
  schemas: JsonObject,
  root: string,
  fields: FieldsDeclaration,
  path: string,
): boolean => {
  const declared = [...fields.paths, ...(fields.keep ?? [])];
  if (declared.includes(path)) return true;
  const steps = parseFieldPath(path);
  if (typeof steps === "string" || steps.length < 2) return false;
  const last = steps.at(-1);
  if (last === undefined || last.list || last.name.includes("\u0000")) return false;
  const base = steps.slice(0, -1);
  if (!declared.includes(formatFieldPath(base))) return false;
  return isMap(schemaAt(schemas, recordSchema(schemas, root, fields.records), base));
};

/**
 * The schemas a projected `data` validates against (ATIP-0030 5, ATIP-0032 2 rule 5): `required` dropped from every object cut node
 * at and below the records of each output that declares `fields`, the items of each declared relation and their
 * selectable paths (`relations`: each relation's member name and the target's selectable paths) included.
 */
export const relaxSchemas = (
  schemas: JsonObject,
  outputs: ReadonlyArray<{ readonly schemaRef: string; readonly fields?: FieldsDeclaration }>,
  relations: ReadonlyArray<{ readonly name: string; readonly paths: ReadonlyArray<string> }> = [],
): JsonObject => {
  const copy = structuredClone(schemas) as Record<string, Json>;
  const relax = (node: JsonObject | undefined): JsonObject | undefined => {
    if (node !== undefined && node["type"] !== "array")
      delete (node as Record<string, Json>)["required"];
    return node;
  };
  const walkPaths = (record: JsonObject | undefined, paths: ReadonlyArray<string>): void => {
    for (const path of paths) {
      const steps = parseFieldPath(path);
      if (typeof steps === "string") continue;
      let at = record;
      for (const step of steps) {
        if (at === undefined) break;
        const properties = propertiesOf(at);
        const next = Object.hasOwn(properties, step.name)
          ? properties[step.name]
          : isJsonObject(at["additionalProperties"])
            ? at["additionalProperties"]
            : undefined;
        at = relax(cutNode(copy, next));
        if (step.list && at !== undefined) at = relax(cutNode(copy, at["items"]));
      }
    }
  };
  for (const output of outputs) {
    if (output.fields === undefined) continue;
    const record = relax(
      recordSchema(copy, output.schemaRef.replace("#/schemas/", ""), output.fields.records),
    );
    walkPaths(record, [
      ...output.fields.paths,
      ...(output.fields.keep ?? []),
      ...(output.fields.default ?? []),
    ]);
    for (const relation of relations) {
      let item = cutNode(copy, propertiesOf(record)[relation.name]);
      if (item?.["type"] === "array") item = cutNode(copy, item["items"]);
      walkPaths(relax(item), relation.paths);
    }
  }
  return copy;
};

// ---------------------------------------------------------------------------------------------------- projection

/** The path of member `key` under `parent`, in its one spelling (ATIP-0029 1). */
const keyPath = (parent: string, key: string): string =>
  `${parent}${IDENTIFIER.test(key) ? (parent === "" ? key : `.${key}`) : `["${key.replaceAll("\\", "\\\\").replaceAll('"', '\\"')}"]`}`;

/** Whether a kept path covers `path`: the path equals or extends it (ATIP-0030 4 rule 2). */
const covers = (kept: ReadonlyArray<string>, path: string): boolean =>
  kept.some((k) => path === k || path.startsWith(`${k}.`) || path.startsWith(`${k}[`));
/** Whether `path` is a proper ancestor of a kept path. */
const ancestorOf = (kept: ReadonlyArray<string>, path: string): boolean =>
  kept.some((k) => k !== path && (k.startsWith(`${path}.`) || k.startsWith(`${path}[`)));

/** What a selection keeps of one included relation (ATIP-0032 2 rule 3): its kept paths, or the related items whole. */
export interface RelationSelection {
  readonly name: string;
  /** `owners[]` for a relation with `many`, else `owner`. */
  readonly member: string;
  /** The kept paths under `member`; absent when the relation has no effective selection. */
  readonly kept?: ReadonlyArray<string>;
}

/** The projection a request asks for (ATIP-0030 4 rule 1, ATIP-0032 2 rule 3): two independent scopes. */
export interface Selection {
  /** Whether the top level is projected: the request gives `fields`, or the output declares `fields.default`. */
  readonly top: boolean;
  readonly topKept: ReadonlyArray<string>;
  /** The relations the request includes. */
  readonly included: ReadonlyArray<RelationSelection>;
  /** The declared relations the request does not include: absent from every record (ATIP-0032 2 rule 1). */
  readonly excluded: ReadonlyArray<string>;
  /** `meta.fields`, when a projection runs (ATIP-0030 4 rule 5). */
  readonly meta?: ReadonlyArray<string>;
}

/**
 * `paths` in the order of ATIP-0030 4 rule 5: the `keep` paths first, in `keep` order; each other path at the position in
 * `paths` of the declared entry it equals or extends (the longest; a map key takes its map's place); paths under one
 * entry in their given order; each path once.
 */
export const declarationOrder = (
  paths: ReadonlyArray<string>,
  declaration:
    | { readonly keep: ReadonlyArray<string>; readonly paths: ReadonlyArray<string> }
    | undefined,
): ReadonlyArray<string> => {
  const entryOf = (path: string): number => {
    if (declaration === undefined) return 0;
    const kept = declaration.keep.indexOf(path);
    if (kept >= 0) return kept;
    let best = -1;
    declaration.paths.forEach((entry, index) => {
      if (
        (path === entry || path.startsWith(`${entry}.`) || path.startsWith(`${entry}[`)) &&
        (best < 0 || entry.length > (declaration.paths[best] ?? "").length)
      )
        best = index;
    });
    return declaration.keep.length + (best >= 0 ? best : declaration.paths.length);
  };
  return [...new Set(paths)]
    .map((path, index) => ({ path, index }))
    .toSorted((a, b) => entryOf(a.path) - entryOf(b.path) || a.index - b.index)
    .map((entry) => entry.path);
};

/** One declared relation of the collection, as a selection plan reads it. */
export interface IncludedRelation {
  readonly name: string;
  readonly many: boolean;
  /** Whether the request names the relation in `include`. */
  readonly included: boolean;
  /** The effective selection: `include.<relation>.fields`, else the relation's declared `fields`. */
  readonly selection?: ReadonlyArray<string>;
  /** The target collection's `keep` and `paths`. */
  readonly target?: { readonly keep: ReadonlyArray<string>; readonly paths: ReadonlyArray<string> };
}

/** The selection plan of a request (ATIP-0030 4 rule 1, ATIP-0032 2 rule 3), over the declared relations in registry order. */
export const selectionPlan = (
  fields: FieldsDeclaration | undefined,
  requested: ReadonlyArray<string> | undefined,
  relations: ReadonlyArray<IncludedRelation>,
): Selection => {
  const selected = requested ?? fields?.default;
  const top = selected !== undefined;
  const included: Array<RelationSelection> = [];
  for (const relation of relations) {
    if (!relation.included) continue;
    const member = relation.many ? `${relation.name}[]` : relation.name;
    const kept =
      relation.selection === undefined
        ? undefined
        : declarationOrder(
            [...relation.selection, ...(relation.target?.keep ?? [])],
            relation.target,
          ).map((path) => `${member}${path.startsWith("[") ? "" : "."}${path}`);
    included.push({ name: relation.name, member, ...(kept === undefined ? {} : { kept }) });
  }
  const keep = fields?.keep ?? [];
  const topKept = top
    ? [
        ...new Set([
          ...declarationOrder(
            [...keep, ...(selected ?? [])],
            fields === undefined ? undefined : { keep, paths: fields.paths },
          ),
          ...included.flatMap((relation) => relation.kept ?? [relation.name]),
        ]),
      ]
    : [];
  const projected = included.filter((relation) => relation.kept !== undefined);
  const meta = top
    ? topKept
    : projected.length > 0
      ? projected.flatMap((relation) => relation.kept ?? [])
      : undefined;
  return {
    top,
    topKept,
    included,
    excluded: relations.filter((relation) => !relation.included).map((relation) => relation.name),
    ...(meta === undefined ? {} : { meta }),
  };
};

const under = (name: string, path: string): boolean =>
  path === name || path.startsWith(`${name}[`) || path.startsWith(`${name}.`);

/** Whether the member at `path` is present, and whether it is kept whole, in its scope (ATIP-0030 4 rule 2). */
const scopeOf = (
  plan: Selection,
  path: string,
): { readonly present: boolean; readonly whole: boolean } => {
  if (plan.excluded.some((name) => under(name, path))) return { present: false, whole: false };
  for (const relation of plan.included) {
    if (!under(relation.name, path)) continue;
    const kept = relation.kept;
    if (kept === undefined) return { present: true, whole: true };
    if (path === relation.name || path === relation.member) return { present: true, whole: false };
    return { present: covers(kept, path) || ancestorOf(kept, path), whole: covers(kept, path) };
  }
  if (!plan.top) return { present: true, whole: true };
  return {
    present: covers(plan.topKept, path) || ancestorOf(plan.topKept, path),
    whole: covers(plan.topKept, path),
  };
};

/**
 * A record projected by the plan (ATIP-0030 4 rules 2-4): arrays keep every element, `null` stays. It walks with a stack of
 * its own: a record may carry a request's value back, nested as deep as the request's bytes allowed.
 */
const projectAt = (record: Json, recordPath: string, plan: Selection): Json => {
  let projected: Json = null;
  const pending: Array<{
    readonly value: Json;
    readonly path: string;
    readonly put: (value: Json) => void;
  }> = [{ value: record, path: recordPath, put: (value) => (projected = value) }];
  for (let next = pending.pop(); next !== undefined; next = pending.pop()) {
    const { value, path, put } = next;
    if (Array.isArray(value)) {
      const out: Array<Json> = [...value];
      put(out);
      out.forEach((element, index) =>
        pending.push({
          value: element,
          path: `${path}[]`,
          put: (element_) => (out[index] = element_),
        }),
      );
    } else if (isJsonObject(value)) {
      const out: Record<string, Json> = {};
      put(out);
      for (const [key, member] of Object.entries(value)) {
        const at = keyPath(path, key);
        const scope = scopeOf(plan, at);
        if (!scope.present) continue;
        // the member takes its place now, so the projection keeps the record's member order
        setMember(out, key, member);
        if (!scope.whole)
          pending.push({ value: member, path: at, put: (member_) => (out[key] = member_) });
      }
    } else put(value);
  }
  return projected;
};

/** `data` with every record at `records` projected by the plan (ATIP-0030 4); members above the records stay as they are. */
export const project = (data: Json, records: string, plan: Selection): Json => {
  const visit = (value: Json, tokens: ReadonlyArray<string>): Json => {
    const [head, ...rest] = tokens;
    if (head === undefined)
      return Array.isArray(value)
        ? value.map((record: Json) => projectAt(record, "", plan))
        : projectAt(value, "", plan);
    if (!isJsonObject(value) || !Object.hasOwn(value, head)) return value;
    return { ...value, [head]: visit(value[head] as Json, rest) };
  };
  return visit(data, pointerTokens(records));
};

/** The `#/schemas/<Name>` an output's `schemaRef` names. */
export const refName = (ref: string): string => ref.replace("#/schemas/", "");

/** Every `$ref` of a schema, in schema positions. */
export const walkRefs = (schema: Json, visit: (node: Record<string, Json>) => void): void => {
  if (!isJsonObject(schema)) return;
  visit(schema as Record<string, Json>);
  for (const key of [
    "items",
    "additionalProperties",
    "contains",
    "propertyNames",
    "not",
    "if",
    "then",
    "else",
  ])
    walkRefs(schema[key] as Json, visit);
  for (const key of ["allOf", "anyOf", "oneOf", "prefixItems"]) {
    const list = schema[key];
    if (Array.isArray(list)) for (const child of list) walkRefs(child as Json, visit);
  }
  for (const key of ["properties", "patternProperties", "$defs"]) {
    const map = schema[key];
    if (isJsonObject(map)) for (const child of Object.values(map)) walkRefs(child, visit);
  }
};

/** The names of `schemas` the roots reach through `#/schemas/` refs. */
export const reachable = (schemas: JsonSchema, roots: ReadonlyArray<string>): Set<string> => {
  const seen = new Set<string>();
  const todo = [...roots];
  while (todo.length > 0) {
    const name = todo.pop() as string;
    if (seen.has(name) || !Object.hasOwn(schemas, name)) continue;
    seen.add(name);
    walkRefs(schemas[name] as Json, (node) => {
      const ref = node["$ref"];
      if (typeof ref === "string" && ref.startsWith("#/schemas/"))
        todo.push(ref.slice("#/schemas/".length));
    });
  }
  return seen;
};
