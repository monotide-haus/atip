/**
 * Steps 2 and 3 of ATIP-0024 1.1: an input document against the derived `Input`, the query profile, the constraints and the validators.
 */
import type { Catalog, CatalogOperation } from "../catalog.ts";
import { type FailureDetails, ToolFailure } from "../codes.ts";
import { failureOf, outputsOf, unknownArgument, type Validated } from "../core.ts";
import { type FieldsDeclaration, type IncludedRelation, refName, selectable } from "../fields.ts";
import { propertySchema, valueSchema } from "../input.ts";
import { isJsonObject, type Json, type JsonObject, pointer, sortedJson } from "../json.ts";
import { ID_PATTERN, splitId } from "../operation.ts";
import { limitFailure, maxLimitProblems, queryProblems, relationSelectable } from "../query.ts";
import { violation, type Violation } from "../schema-check.ts";
import { decodeInput } from "../schemas.ts";

/** An argument is given when the document holds it with a value other than its default: `false` for a boolean (ATIP-0019 1.1). */
const given = (document: JsonObject, name: string, defaults: ReadonlyMap<string, Json>): boolean =>
  Object.hasOwn(document, name) &&
  !(
    defaults.has(name) &&
    sortedJson(document[name] as Json) === sortedJson(defaults.get(name) as Json)
  );

/** The first constraint of an operation the explicit arguments break (ATIP-0023 1.1), with the pointer to fix it. */
const constraintFailure = (
  operation: CatalogOperation,
  explicit: JsonObject,
): ToolFailure | undefined => {
  const constraints =
    (operation.document["constraints"] as ReadonlyArray<JsonObject> | undefined) ?? [];
  const names = new Set(operation.arguments.map((argument) => argument.name));
  const defaults = new Map<string, Json>(
    operation.arguments.flatMap((argument): Array<[string, Json]> =>
      argument.valueType === "boolean"
        ? [[argument.name, false]]
        : argument.default === undefined
          ? []
          : [[argument.name, argument.default]],
    ),
  );
  // `commit` requires `planDigest` unless the operation remembers the plan it showed (ATIP-0041 1.3)
  const implied: Array<JsonObject> =
    names.has("commit") && names.has("planDigest")
      ? [
          ...(operation.document["planMemory"] === undefined
            ? [{ rule: "requires", if: { name: "commit" }, require: ["planDigest"] }]
            : []),
          { rule: "requires", if: { name: "planDigest" }, require: ["commit"] },
        ]
      : [];
  for (const constraint of [...constraints, ...implied]) {
    const code = typeof constraint["code"] === "string" ? constraint["code"] : "INPUT_INVALID";
    const refuse = (message: string, field: string) =>
      failureOf(code, {
        message:
          typeof constraint["help"] === "string" ? `${message}: ${constraint["help"]}` : message,
        reason: "CONSTRAINT",
        field: `/${field}`,
      });
    const list = (constraint["names"] as ReadonlyArray<string> | undefined) ?? [];
    const present = list.filter((name) => given(explicit, name, defaults));
    const rule = constraint["rule"];
    if ((rule === "atLeastOne" || rule === "exactlyOne") && present.length === 0)
      return refuse(
        `give ${rule === "atLeastOne" ? "at least" : "exactly"} one of ${list.join(", ")}`,
        list[0] as string,
      );
    if ((rule === "atMostOne" || rule === "exactlyOne") && present.length > 1)
      return refuse(
        `give ${rule === "atMostOne" ? "at most" : "exactly"} one of ${list.join(", ")}`,
        present[1] as string,
      );
    if (rule === "requires" || rule === "forbids") {
      const condition = constraint["if"] as JsonObject;
      const name = condition["name"] as string;
      const values = condition["in"];
      const holds =
        given(explicit, name, defaults) &&
        (!Array.isArray(values) ||
          [explicit[name]]
            .flat()
            .some((value) =>
              values.some((candidate) => sortedJson(candidate) === sortedJson(value)),
            ));
      if (!holds) continue;
      for (const other of constraint[
        rule === "requires" ? "require" : "forbid"
      ] as ReadonlyArray<string>) {
        if (rule === "requires" && !given(explicit, other, defaults))
          return refuse(`${name} requires ${other}`, other);
        if (rule === "forbids" && given(explicit, other, defaults))
          return refuse(`${name} forbids ${other}`, other);
      }
    }
  }
  return undefined;
};

/** The verbs of the actions with `on: "collection"` of a collection (ATIP-0018 1.3 R2). */
const actionVerbs = (catalog: Catalog, collection: string | undefined): ReadonlyArray<string> => {
  const document = collection === undefined ? undefined : catalog.collections.get(collection);
  return ((document?.["operations"] as ReadonlyArray<JsonObject> | undefined) ?? [])
    .filter((entry) => entry["on"] === "collection")
    .map((entry) => splitId(entry["operation"] as string).verb);
};

const ID = new RegExp(ID_PATTERN, "u");

/** Class (b) of ATIP-0024 1.1 step 2: the pattern, dot-segment and R2 rules on `id`, then `parent` (ATIP-0018 1.4, 1.3), on every binding. */
const identifierProblems = (
  catalog: Catalog,
  operation: CatalogOperation,
  document: JsonObject,
): ReadonlyArray<FailureDetails> => {
  const own = splitId(operation.document["operation"] as string).collection;
  const parent =
    own === undefined
      ? undefined
      : (catalog.collections.get(own)?.["parent"] as string | undefined);
  return (
    [
      ["id", own],
      ["parent", parent],
    ] as const
  ).flatMap(([name, scope]) => {
    const value = document[name];
    if (typeof value !== "string") return [];
    const broken = (message: string) => [{ reason: "INVALID_VALUE", message, field: `/${name}` }];
    if (!ID.test(value)) return broken(`${name} must match ${ID_PATTERN}`);
    if (value === "." || value === "..")
      return broken(`${name} is a dot-segment and names no item`);
    if (actionVerbs(catalog, scope).includes(value))
      return broken(`${name} is the verb of an action on ${String(scope)} and names no item`);
    return [];
  });
};

/**
 * The refusal of the first of `paths` that none of `outputs` selects (ATIP-0030 1.1) and no relation of the collection
 * holds (ATIP-0032 2), `expected` their declared paths; `undefined` when every path is selected.
 */
export const fieldsFailure = (
  operation: CatalogOperation,
  outputs: ReadonlyArray<JsonObject>,
  paths: ReadonlyArray<string>,
): ToolFailure | undefined => {
  const schemas = operation.schemas["schemas"] as JsonObject;
  const scope = operation.scope;
  const underRelations = (scope?.query.relations ?? []).flatMap((relation) => {
    const member = relation.many === true ? `${relation.name}[]` : relation.name;
    const { fields: _declared, ...open } = relation;
    return relationSelectable(open, scope?.target(relation) ?? {}).map(
      (path) => `${member}.${path}`,
    );
  });
  const unknown = paths.findIndex(
    (path) =>
      !underRelations.includes(path) &&
      !outputs.some((output) =>
        selectable(
          schemas,
          refName(output["schemaRef"] as string),
          // the catalog wrote an output's `fields` from its `FieldsDeclaration`; `outputs` are those that have one
          output["fields"] as FieldsDeclaration,
          path,
        ),
      ),
  );
  if (unknown < 0) return undefined;
  return failureOf("INPUT_INVALID", {
    message: "a requested path is no field path of this answer",
    reason: "INVALID_VALUE",
    field: `/fields/${unknown}`,
    expected: [
      ...new Set(
        // as above: every one of `outputs` has the `FieldsDeclaration` the catalog wrote
        outputs.flatMap((output) => (output["fields"] as FieldsDeclaration).paths),
      ),
    ],
  });
};

/** The declared relations of an operation's collection as a selection plan reads them (ATIP-0032 2). */
export const relationsOf = (
  operation: CatalogOperation,
  include: Json | undefined,
): ReadonlyArray<IncludedRelation> => {
  const scope = operation.scope;
  if (scope === undefined) return [];
  const options = isJsonObject(include) ? include : {};
  return (scope.query.relations ?? []).map((relation) => {
    const target = scope.target(relation).fields;
    const given = options[relation.name];
    const requested =
      isJsonObject(given) && Array.isArray(given["fields"])
        ? (given["fields"] as ReadonlyArray<string>)
        : undefined;
    const selection = requested ?? relation.fields;
    return {
      name: relation.name,
      many: relation.many === true,
      included: Object.hasOwn(options, relation.name),
      ...(selection === undefined ? {} : { selection }),
      ...(target === undefined ? {} : { target }),
    };
  });
};

/**
 * The problems of one class of ATIP-0024 1.1 step 2 as one refusal (ATIP-0002 1.1): a problem that is alone as it is,
 * else the first one's reason, field, `expected` and `suggestions` with every problem in `details`.
 */
const refusalOf = (problems: ReadonlyArray<FailureDetails>): ToolFailure | undefined => {
  const [first] = problems;
  if (first === undefined) return undefined;
  if (problems.length === 1) return failureOf("INPUT_INVALID", first);
  const { hint: _hint, ...top } = first;
  return failureOf("INPUT_INVALID", {
    ...top,
    message: `the request has ${problems.length} problems`,
    details: problems.map(({ hint: _own, ...detail }) => ({ code: "INPUT_INVALID", ...detail })),
  });
};

/**
 * Steps 2 and 3 of ATIP-0024 1.1 for one input document. Step 2 runs its classes in the fixed order of the spec, and the
 * answer is the first class that fails, with every problem of that class (`refusalOf`): (a) `query.limits` on `where` and
 * `include`, which names the first alone; (b) on `id`, then `parent`, the pattern, the dot-segment rule, then R2; (c) the
 * query profile on `where`, `sort`, then `include`; (d) `maxLimit` on `limit`, then on each relation's `limit` in declared
 * order; (e) the `Input` schema: required arguments, unknown keys, then values. Then step 3, the constraints and
 * validators.
 */
export const validate = (
  catalog: Catalog,
  operation: CatalogOperation,
  document: unknown,
  filled: ReadonlyArray<string> = [],
): Validated | ToolFailure => {
  const id = operation.document["operation"] as string;
  if (!isJsonObject(document))
    return failureOf("INPUT_INVALID", {
      message: "the input document is not an object",
      reason: "NOT_OBJECT",
      field: "",
    });
  const scope = operation.scope;
  const early =
    (scope === undefined ? undefined : limitFailure(scope, document)) ??
    refusalOf(identifierProblems(catalog, operation, document)) ??
    (scope === undefined
      ? undefined
      : (refusalOf(queryProblems(scope, document)) ??
        refusalOf(maxLimitProblems(scope, document))));
  if (early !== undefined) return early;
  const args = operation.arguments;
  const names = args.map((argument) => argument.name);
  const problems: Array<FailureDetails> = [];
  for (const argument of args)
    if (argument.required && !Object.hasOwn(document, argument.name))
      problems.push({
        reason: "MISSING_ARGUMENT",
        message: `${argument.name} is required`,
        field: `/${argument.name}`,
        expected: names,
        hint: { text: `give the ${argument.name}` },
      });
  for (const key of Object.keys(document))
    if (!names.includes(key)) problems.push(unknownArgument(id, names, key));
  for (const argument of args) {
    if (!Object.hasOwn(document, argument.name)) continue;
    const value = document[argument.name] as Json;
    // what is wrong is said by the schema's own words and the pointer to the deepest member at fault, never by a piece of the value (ATIP-0006 1.1)
    const invalid = (why: string, field: string) =>
      problems.push({ reason: "INVALID_VALUE", message: `${argument.name} ${why}`, field });
    const broken = (found: Violation, ...base: ReadonlyArray<string>) => {
      const field = pointer(argument.name, ...base, ...found.path);
      // `shown` starts with the member's own punctuation (`.harness`, `[1]`), so it follows the argument's name without a space
      const message = `${argument.name}${found.shown} ${found.why}`;
      if (found.missing)
        problems.push({
          reason: "MISSING_ARGUMENT",
          message,
          field,
          hint: { text: `give ${found.path.at(-1) as string}` },
        });
      else problems.push({ reason: "INVALID_VALUE", message, field });
    };
    if (argument.repeatable) {
      if (!Array.isArray(value)) invalid("must be a list", `/${argument.name}`);
      else if (value.length === 0 && argument.required)
        invalid("must be a non-empty list", `/${argument.name}`);
      else
        for (const [index, element] of value.entries()) {
          const found = violation(element, valueSchema(argument));
          if (found !== undefined) {
            broken(found, String(index));
            break;
          }
        }
    } else {
      if (value === null) invalid("must not be null", `/${argument.name}`);
      else {
        const found = violation(value, propertySchema(argument, scope?.query));
        if (found !== undefined) broken(found);
      }
    }
  }
  const refused = refusalOf(problems);
  if (refused !== undefined) return refused;
  const explicit = Object.fromEntries(
    Object.entries(document).filter(([name]) => !filled.includes(name)),
  );
  const broken = constraintFailure(operation, explicit);
  if (broken !== undefined) return broken;
  const definition = operation.definition;
  let values: unknown = document;
  if (definition !== undefined) {
    const decoded = decodeInput(definition.spec.input, document);
    if ("issues" in decoded) {
      const issue = decoded.issues[0];
      const path = issue?.path ?? [];
      // the library's own text may quote the value it refused (an Effect Schema issue does), so the answer says only where
      return failureOf("INPUT_INVALID", {
        message: path.length === 0 ? "the input document is not valid" : "an argument is not valid",
        reason: "INVALID_VALUE",
        field: pointer(...path),
      });
    }
    values = decoded.value;
    for (const validator of definition.spec.validators ?? []) {
      const refusal = validator.check(values);
      if (refusal === undefined) continue;
      return failureOf(validator.error.code, {
        message: refusal.message,
        ...(refusal.reason === undefined ? {} : { reason: refusal.reason }),
        field: refusal.field ?? `/${validator.arguments[0] ?? ""}`,
      });
    }
  }
  // field selection (ATIP-0030 1.1): `fields` is read against the output the request selects (ATIP-0030 6), which only
  // the answer names (`selectionOf`), so before the run only a path that no output of the operation selects is refused
  const requested = document["fields"] as ReadonlyArray<string> | undefined;
  if (requested !== undefined) {
    const declaring = outputsOf(operation).filter((output) => isJsonObject(output["fields"]));
    const unknown = fieldsFailure(operation, declaring, requested);
    if (unknown !== undefined) return unknown;
  }
  return { values, echo: document };
};
