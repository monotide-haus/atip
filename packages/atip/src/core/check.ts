/**
 * Steps 2 and 3 of ATIP-0024 1.1: an input document against the derived `Input`, the query profile, the constraints and the validators.
 */
import type { Catalog, CatalogOperation } from "../catalog.ts";
import type { OutputDocument } from "../catalog/documents.ts";
import { type FailureDetails, ToolFailure } from "../codes.ts";
import { failureOf, unknownArgument, type Validated } from "../core.ts";
import { type IncludedRelation, refName, selectable } from "../fields.ts";
import { propertySchema, valueSchema } from "../input.ts";
import {
  isJsonObject,
  isRecord,
  type Json,
  type JsonObject,
  pointer,
  sortedJson,
  stringsIn,
} from "../json.ts";
import { type Constraint, ID_PATTERN, namedBy, splitId } from "../operation.ts";
import { limitFailure, maxLimitProblems, queryProblems, relationSelectable } from "../query.ts";
import { violation, type Violation } from "../schema-check.ts";
import { argumentDecoding, decodeInput } from "../schemas.ts";

/** An argument is given when the document holds it with a value other than its default: `false` for a boolean (ATIP-0019 1.1). */
const given = (document: JsonObject, name: string, defaults: ReadonlyMap<string, Json>): boolean =>
  Object.hasOwn(document, name) &&
  !(defaults.has(name) && sortedJson(document[name]) === sortedJson(defaults.get(name)));

/** What the explicit arguments break of one constraint, and the argument to fix it at. */
const constraintBroken = (
  constraint: Constraint,
  explicit: JsonObject,
  defaults: ReadonlyMap<string, Json>,
): { readonly message: string; readonly field: string } | undefined => {
  switch (constraint.rule) {
    case "requires":
    case "forbids": {
      const { name, in: values } = constraint.if;
      const holds =
        given(explicit, name, defaults) &&
        (values === undefined ||
          [explicit[name]]
            .flat()
            .some((value) =>
              values.some((candidate) => sortedJson(candidate) === sortedJson(value)),
            ));
      if (!holds) return undefined;
      if (constraint.rule === "requires") {
        const other = constraint.require.find((named) => !given(explicit, named, defaults));
        return other === undefined
          ? undefined
          : { message: `${name} requires ${other}`, field: other };
      }
      const other = constraint.forbid.find((named) => given(explicit, named, defaults));
      return other === undefined
        ? undefined
        : { message: `${name} forbids ${other}`, field: other };
    }
    case "atLeastOne":
    case "exactlyOne":
    case "atMostOne": {
      const { rule, names } = constraint;
      const [first = "", second] = names.filter((name) => given(explicit, name, defaults));
      const list = names.join(", ");
      if (rule !== "atMostOne" && first === "")
        return {
          message: `give ${rule === "atLeastOne" ? "at least" : "exactly"} one of ${list}`,
          field: names[0] ?? "",
        };
      if (rule !== "atLeastOne" && second !== undefined)
        return {
          message: `give ${rule === "atMostOne" ? "at most" : "exactly"} one of ${list}`,
          field: second,
        };
      return undefined;
    }
    default:
      constraint satisfies never;
      return undefined;
  }
};

/**
 * The first declared constraint of `operation` (ATIP-0023 1.1, the pairing of `commit` and `planDigest` included) that
 * `args` break, as the refusal the core answers, or `undefined` when they break none. `args` are the arguments the
 * caller gives, not the ones a server fills. With `naming`, only the constraints that name that argument are judged:
 * what a server asks, with `args` holding it, before it adds an argument to a call.
 */
export const constraintFailure = (
  operation: CatalogOperation,
  args: JsonObject,
  naming?: string,
): ToolFailure | undefined => {
  const constraints = operation.document.constraints ?? [];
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
  const implied: ReadonlyArray<Constraint> =
    names.has("commit") && names.has("planDigest")
      ? [
          ...(operation.document.planMemory === undefined
            ? [{ rule: "requires", if: { name: "commit" }, require: ["planDigest"] } as const]
            : []),
          { rule: "requires", if: { name: "planDigest" }, require: ["commit"] },
        ]
      : [];
  for (const constraint of [...constraints, ...implied]) {
    if (naming !== undefined && !namedBy(constraint).includes(naming)) continue;
    const broken = constraintBroken(constraint, args, defaults);
    if (broken === undefined) continue;
    return failureOf(constraint.code ?? "INPUT_INVALID", {
      message:
        constraint.help === undefined ? broken.message : `${broken.message}: ${constraint.help}`,
      reason: "CONSTRAINT",
      field: `/${broken.field}`,
    });
  }
  return undefined;
};

/** The verbs of the actions with `on: "collection"` of a collection (ATIP-0018 1.3 R2). */
const actionVerbs = (catalog: Catalog, collection: string | undefined): ReadonlyArray<string> => {
  const document = collection === undefined ? undefined : catalog.collections.get(collection);
  return (document?.operations ?? [])
    .filter((entry) => entry.on === "collection")
    .map((entry) => splitId(entry.operation).verb);
};

const ID = new RegExp(ID_PATTERN, "u");

/** Class (b) of ATIP-0024 1.1 step 2: the pattern, dot-segment and R2 rules on `id`, then `parent` (ATIP-0018 1.4, 1.3), on every binding. */
const identifierProblems = (
  catalog: Catalog,
  operation: CatalogOperation,
  document: JsonObject,
): ReadonlyArray<FailureDetails> => {
  const own = splitId(operation.document.operation).collection;
  const parent = own === undefined ? undefined : catalog.collections.get(own)?.parent;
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
  outputs: ReadonlyArray<OutputDocument>,
  paths: ReadonlyArray<string>,
): ToolFailure | undefined => {
  const { schemas } = operation.schemas;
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
      !outputs.some(
        (output) =>
          output.fields !== undefined &&
          selectable(schemas, refName(output.schemaRef), output.fields, path),
      ),
  );
  if (unknown < 0) return undefined;
  return failureOf("INPUT_INVALID", {
    message: "a requested path is no field path of this answer",
    reason: "INVALID_VALUE",
    field: `/fields/${unknown}`,
    expected: [...new Set(outputs.flatMap((output) => output.fields?.paths ?? []))],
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
    const requested = isJsonObject(given) ? stringsIn(given["fields"]) : undefined;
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

/** The reasons whose `expected` is every declared argument of the operation (ATIP-0002 1.1). */
const LISTS_ARGUMENTS: ReadonlySet<string> = new Set(["MISSING_ARGUMENT", "UNKNOWN_ARGUMENT"]);

/** The tool's own code for a request without the key its operation requires, where the operation lists it (ATIP-0043 1 step 10). */
const KEY_REQUIRED = "IDEMPOTENCY_KEY_REQUIRED";

/** One problem of an input document: `INPUT_INVALID`, or the finer `code` that takes its place (ATIP-0002 4.2). */
type Problem = FailureDetails & { readonly code?: string };

/**
 * The problems of one class of ATIP-0024 1.1 step 2 as one refusal (ATIP-0002 1.1): a problem that is alone as it is,
 * else the first one's code, reason, field, `expected` and `suggestions` with every problem in `details`, each with its
 * own code. The declared arguments are listed once, on the refusal, and not again on each item.
 */
const refusalOf = (problems: ReadonlyArray<Problem>): ToolFailure | undefined => {
  const [first] = problems;
  if (first === undefined) return undefined;
  const { code = "INPUT_INVALID", ...alone } = first;
  if (problems.length === 1) return failureOf(code, alone);
  const { hint: _hint, ...top } = alone;
  return failureOf(code, {
    ...top,
    message: `the request has ${problems.length} problems`,
    details: problems.map(({ hint: _own, code: own = "INPUT_INVALID", expected, ...detail }) => ({
      code: own,
      ...detail,
      ...(expected === undefined ||
      (expected === top.expected && LISTS_ARGUMENTS.has(detail.reason ?? ""))
        ? {}
        : { expected }),
    })),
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
  const id = operation.document.operation;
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
  const problems: Array<Problem> = [];
  const keyHasCode = operation.document.errors?.includes(KEY_REQUIRED) === true;
  for (const argument of args) {
    if (!argument.required || Object.hasOwn(document, argument.name)) continue;
    const missing = {
      message: `${argument.name} is required`,
      field: `/${argument.name}`,
      hint: { text: `give the ${argument.name}` },
    };
    problems.push(
      argument.name === "idempotencyKey" && keyHasCode
        ? { ...missing, code: KEY_REQUIRED }
        : { ...missing, reason: "MISSING_ARGUMENT", expected: names },
    );
  }
  for (const key of Object.keys(document))
    if (!names.includes(key)) problems.push(unknownArgument(id, names, key));
  for (const argument of args) {
    if (!Object.hasOwn(document, argument.name)) continue;
    const value = document[argument.name];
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
          hint: { text: `give ${found.path.at(-1) ?? ""}` },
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
  let values: Validated["values"] = document;
  if (definition !== undefined) {
    // the server gives the key after this (ATIP-0043 1 step 9) and a schema may require one: it is decoded with a
    // stand-in, which nothing after the decoding sees
    const standIn =
      catalog.binding === "mcp" &&
      catalog.mcpFillsKeys &&
      argumentDecoding(definition.spec.input, "idempotencyKey") !== undefined;
    const decoded = decodeInput(
      definition.spec.input,
      standIn ? { ...document, idempotencyKey: "mcp:" } : document,
    );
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
    // an object schema decodes to an object
    if (!isRecord(decoded.value)) throw new Error(`${id}: its input decoded to no object`);
    if (standIn) {
      const { idempotencyKey: _standIn, ...given } = decoded.value;
      values = given;
    } else values = decoded.value;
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
  const requested = stringsIn(document["fields"]);
  if (requested !== undefined) {
    const declaring = operation.document.outputs.filter((output) => output.fields !== undefined);
    const unknown = fieldsFailure(operation, declaring, requested);
    if (unknown !== undefined) return unknown;
  }
  return { values, echo: document };
};
