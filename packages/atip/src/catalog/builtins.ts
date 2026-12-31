/**
 * The package's own operations `schema`, `skills.list` and `skills.get`, and the collection `skills` (ATIP-0022 1,
 * ATIP-0046 1), as the catalog declares them.
 */
import type { CatalogOperation, GuideSpec } from "../catalog.ts";
import type { CollectionSpec } from "../collection.ts";
import type { FieldsDeclaration } from "../fields.ts";
import { type AnyArgument, deriveInput } from "../input.ts";
import type { JsonObject } from "../json.ts";
import { type ArgumentDocument, type Constraint, reservedDocument } from "../operation.ts";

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

export const schemaOperation = (
  example: string,
  collection: string | undefined,
): CatalogOperation<never> => ({
  arguments: SCHEMA_ARGUMENTS,
  document: {
    kind: "operation",
    operation: "schema",
    summary: "Describe the tool: its collections, operations, arguments, schemas and errors",
    effect: "read",
    arguments: SCHEMA_ARGUMENTS,
    constraints: SCHEMA_CONSTRAINTS,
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

export const SKILLS_COLLECTION: CollectionSpec = {
  collection: "skills",
  summary: "Guides for agents: get, list",
};
export const GUIDE_FIELDS: FieldsDeclaration = {
  records: "/items",
  keep: ["id"],
  paths: ["description"],
};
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

export const skillsList = (): CatalogOperation<never> => {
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
      outputs: [{ schemaRef: "#/schemas/GuideList", fields: GUIDE_FIELDS }],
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

export const skillsGet = (guides: ReadonlyArray<GuideSpec>): CatalogOperation<never> => {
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
      arguments: ["id", full],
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
