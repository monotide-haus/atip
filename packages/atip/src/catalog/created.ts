/**
 * The created item (ATIP-0018 1.5, ATIP-0014 Table T3): a `create` answers an object with the `id` its `201` puts in
 * `Location`, which its output schemas and its field selection have to keep.
 */
import { refName } from "../fields.ts";
import { isJsonObject, type Json, type JsonObject } from "../json.ts";
import type { AnyOutput } from "../operation.ts";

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
export const assertCreatedId = (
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
