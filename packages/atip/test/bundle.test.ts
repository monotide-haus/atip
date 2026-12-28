/**
 * The derived OpenAPI document names no schema by a published `$id` (ATIP-0052 1.1 item 5, ATIP-0004 2.5.1): what `schema`
 * and `skills.get` answer with is in `components.schemas` as `atip.<file>.<def>`, in the typed profile a generator can
 * type. And the module that carries the contract's schemas is what `schema/` holds.
 */
import { expect, test } from "bun:test";
import { readdirSync, readFileSync } from "node:fs";
import { Effect } from "effect";
import { z } from "zod";
import { contractComponents, markUnions, publishedRef } from "../src/bundle.ts";
import { CONTRACT_SCHEMAS } from "../src/contract-schemas.gen.ts";
import {
  bundleContract,
  defineCollection,
  defineOperation,
  defineTool,
  type JsonObject,
  report,
} from "../src/index.ts";
import { isJsonObject, type Json } from "../src/json.ts";
import { acme } from "./acme.ts";

const tool = defineTool({
  name: "notes",
  version: "1.0.0",
  level: "L2",
  surface: "v1",
  operations: [
    defineOperation(
      {
        operation: "ping",
        summary: "Answer pong",
        effect: "read",
        input: z.object({}),
        outputs: [report("Pong", z.object({}))],
        examples: [{}],
      },
      () => Effect.succeed({}),
    ),
  ],
  guides: [{ id: "start", description: "Start here", text: "# Start" }],
});

const schemasOf = (document: JsonObject): JsonObject => {
  const components = document["components"];
  const schemas = isJsonObject(components) ? components["schemas"] : undefined;
  if (!isJsonObject(schemas)) throw new Error("no components.schemas");
  return schemas;
};

/** Every `$ref` value of a document, wherever it is. */
const refs = (value: Json): ReadonlyArray<string> =>
  Array.isArray(value)
    ? value.flatMap(refs)
    : isJsonObject(value)
      ? Object.entries(value).flatMap(([key, member]) =>
          key === "$ref" && typeof member === "string" ? [member] : refs(member),
        )
      : [];

test("schema/ is what the module of the contract's schemas holds", () => {
  const files = readdirSync(new URL("../../../schema/", import.meta.url)).filter((name) =>
    name.endsWith(".schema.json"),
  );
  expect(
    Object.keys(CONTRACT_SCHEMAS).toSorted(),
    "regenerate with `bun run scripts/schemas.ts`",
  ).toEqual(files.map((name) => name.slice(0, -".schema.json".length)).toSorted());
  for (const name of files)
    expect(CONTRACT_SCHEMAS[name.slice(0, -".schema.json".length)], name).toEqual(
      JSON.parse(readFileSync(new URL(`../../../schema/${name}`, import.meta.url), "utf8")),
    );
});

test("the derived document refers to no published $id, and every reference resolves in it", () => {
  const document = tool.openApi();
  const schemas = schemasOf(document);
  expect(JSON.stringify(document)).not.toContain("atip.chorok.dev");
  expect(schemas["schema.SchemaAnswer"]).toEqual({
    $ref: "#/components/schemas/atip.catalog.data",
  });
  expect(schemas["skills.get.Guide"]).toEqual({ $ref: "#/components/schemas/atip.guide" });
  for (const reference of refs(document as Json)) {
    expect(reference.startsWith("#/components/schemas/"), reference).toBe(true);
    expect(
      Object.hasOwn(schemas, reference.slice("#/components/schemas/".length)),
      `${reference} dangles`,
    ).toBe(true);
  }
});

test("every schema of the contract comes out in the typed profile", () => {
  const wanted = new Map();
  for (const [stem, file] of Object.entries(CONTRACT_SCHEMAS)) {
    wanted.set(`atip.${stem}`, { stem, def: undefined });
    for (const def of Object.keys((file["$defs"] ?? {}) as object))
      wanted.set(`atip.${stem}.${def}`, { stem, def });
  }
  const made = contractComponents(wanted);
  expect(Object.keys(made).length).toBeGreaterThan(60);
  // a keyword where it is a keyword, not a property that has its name: `domainNode` has a property `const`
  const check = (name: string, node: Json): void => {
    if (!isJsonObject(node)) return;
    for (const key of ["$id", "$schema", "$defs", "not", "propertyNames", "patternProperties"])
      expect(Object.hasOwn(node, key), `${name} keeps ${key}`).toBe(false);
    expect(node["additionalProperties"], `${name} stays closed`).not.toBe(false);
    const kinds = node["type"];
    if (Array.isArray(kinds))
      expect(
        kinds.filter((kind) => kind !== "null").length,
        `${name} keeps a type of several types`,
      ).toBeLessThanOrEqual(1);
    for (const branch of (node["allOf"] ?? []) as ReadonlyArray<Json>)
      expect(
        ["properties", "$ref", "type", "items", "enum", "const", "additionalProperties"].some(
          (key) => isJsonObject(branch) && Object.hasOwn(branch, key),
        ),
        `${name} keeps a constraint-only allOf branch`,
      ).toBe(true);
    for (const key of ["items", "additionalProperties", "contains"]) check(name, node[key] as Json);
    for (const key of ["allOf", "anyOf", "oneOf", "prefixItems"])
      for (const child of (node[key] ?? []) as ReadonlyArray<Json>) check(name, child);
    if (isJsonObject(node["properties"]))
      for (const child of Object.values(node["properties"])) check(name, child);
  };
  for (const [name, schema] of Object.entries(made)) {
    check(name, schema);
    for (const reference of refs(schema))
      expect(
        Object.hasOwn(made, reference.slice("#/components/schemas/".length)),
        `${name}: ${reference}`,
      ).toBe(true);
  }
});

test("a published reference is named by file and def", () => {
  expect(
    publishedRef("https://atip.chorok.dev/2/registry-entry.schema.json#/$defs/reason"),
  ).toEqual({ stem: "registry-entry", def: "reason" });
  expect(publishedRef("https://atip.chorok.dev/2/guide.schema.json")).toEqual({
    stem: "guide",
    def: undefined,
  });
  expect(
    publishedRef("https://atip.chorok.dev/2/guide.schema.json#/properties/id"),
  ).toBeUndefined();
  expect(publishedRef("https://example.com/2/guide.schema.json")).toBeUndefined();
});

test("no operation is named atip and no collection, since the components of its operations would be the contract's", () => {
  const ping = {
    summary: "Answer pong",
    effect: "read",
    input: z.object({}),
    outputs: [report("Pong", z.object({}))],
    examples: [{}],
  } as const;
  expect(() => defineOperation({ operation: "atip", ...ping }, () => Effect.succeed({}))).toThrow(
    "ATIP-0052 1.1 item 5",
  );
  expect(() =>
    defineOperation({ operation: "atip.list", ...ping }, () => Effect.succeed({})),
  ).toThrow("ATIP-0052 1.1 item 5");
  expect(() => defineCollection({ collection: "atip", summary: "Atip" })).toThrow(
    "ATIP-0052 1.1 item 5",
  );
});

test("a document written elsewhere is bundled as the derivation bundles it, inline schemas included, the input untouched", () => {
  const derived = tool.openApi();
  // the document a tool writes by hand: the derivation's, with the two discovery answers back on the published $id
  const written = structuredClone(derived) as Record<string, Json>;
  const schemas = schemasOf(written as JsonObject) as Record<string, Json>;
  for (const name of Object.keys(schemas)) if (name.startsWith("atip.")) delete schemas[name];
  schemas["schema.SchemaAnswer"] = {
    $ref: "https://atip.chorok.dev/2/catalog.schema.json#/$defs/data",
  };
  schemas["skills.get.Guide"] = { $ref: "https://atip.chorok.dev/2/guide.schema.json" };
  const before = structuredClone(written);
  expect(bundleContract(written)).toEqual(derived);
  expect(written, "the input is not changed").toEqual(before);

  // an inline schema under a path and one under properties
  const inline = {
    openapi: "3.2.1",
    paths: {
      "/v1/step": {
        post: {
          requestBody: {
            content: {
              "application/json": {
                schema: { $ref: "https://atip.chorok.dev/2/step.schema.json" },
              },
            },
          },
          responses: {
            "200": {
              description: "OK",
              content: {
                "application/json": {
                  schema: {
                    type: "object",
                    properties: { guide: { $ref: "https://atip.chorok.dev/2/guide.schema.json" } },
                  },
                },
              },
            },
          },
        },
      },
    },
  };
  const bundled = bundleContract(inline) as unknown as Json;
  expect(JSON.stringify(bundled)).not.toContain("atip.chorok.dev");
  const made = schemasOf(bundled as JsonObject);
  expect(Object.hasOwn(made, "atip.step")).toBe(true);
  expect(Object.hasOwn(made, "atip.guide")).toBe(true);
  for (const reference of refs(bundled))
    expect(
      Object.hasOwn(made, reference.slice("#/components/schemas/".length)),
      `${reference} dangles`,
    ).toBe(true);
});

test("a hand-written document with a component named atip.* is refused", () => {
  expect(() =>
    bundleContract({ components: { schemas: { "atip.mine": { type: "object" } } } }),
  ).toThrow("ATIP-0052 1.1 item 5");
});

test("a value shaped like a published reference inside example data is left as it is", () => {
  const value = { $ref: "https://atip.chorok.dev/2/guide.schema.json" };
  const bundled = bundleContract({
    components: { schemas: { Shown: { type: "object", example: value, default: value } } },
  });
  expect(bundled.components.schemas.Shown.example).toEqual(value);
  expect(bundled.components.schemas.Shown.default).toEqual(value);
});

test("a property named like a data member is still a schema", () => {
  const bundled = bundleContract({
    components: {
      schemas: {
        Shown: {
          type: "object",
          properties: { default: { $ref: "https://atip.chorok.dev/2/guide.schema.json" } },
        },
      },
    },
  });
  expect(bundled.components.schemas.Shown.properties.default).toEqual({
    $ref: "#/components/schemas/atip.guide",
  });
});

// ---- the unions of the derived document (ATIP-0052 1.1 item 5) ----

type Doc = Record<string, Json>;

/** The value at `path` of `root`; throws where the path leaves the document. */
const at = (root: Json, ...path: ReadonlyArray<string | number>): Json => {
  let node: Json | undefined = root;
  for (const key of path) {
    node = Array.isArray(node)
      ? node[Number(key)]
      : isJsonObject(node)
        ? node[String(key)]
        : undefined;
    if (node === undefined) throw new Error(`nothing at ${path.join("/")}`);
  }
  return node;
};

/** A document of every component of the contract, its selector unions marked. */
const openedContract = (): Doc => {
  const wanted = new Map();
  for (const [stem, file] of Object.entries(CONTRACT_SCHEMAS)) {
    wanted.set(`atip.${stem}`, { stem, def: undefined });
    for (const def of Object.keys((file["$defs"] ?? {}) as object))
      wanted.set(`atip.${stem}.${def}`, { stem, def });
  }
  const document: Doc = { components: { schemas: contractComponents(wanted) } };
  markUnions(document);
  return document;
};

const component = (name: string): string => `#/components/schemas/${name}`;

test("every selector union of the contract names its arms by the member and ends in Unknown", () => {
  const document = openedContract();
  const marked: ReadonlyArray<readonly [string, string, ReadonlyArray<readonly [string, string]>]> =
    [
      [
        "atip.catalog.data",
        "kind",
        [
          ["tree", "atip.catalog.tree"],
          ["collection", "atip.catalog.collection"],
          ["operation", "atip.catalog.operation"],
          ["schemas", "atip.catalog.schemas"],
          ["errors", "atip.catalog.errors"],
          ["error", "atip.catalog.error"],
          ["warnings", "atip.catalog.warnings"],
          ["warning", "atip.catalog.warning"],
        ],
      ],
      [
        "atip.stream-line",
        "type",
        [
          ["start", "atip.stream-line.start"],
          ["event", "atip.stream-line.event"],
          ["end", "atip.stream-line.end"],
        ],
      ],
      [
        "atip.batch-report.item",
        "status",
        [
          ["written", "atip.batch-report.done"],
          ["unchanged", "atip.batch-report.done"],
          ["failed", "atip.batch-report.failed"],
          ["skipped", "atip.batch-report.skipped"],
        ],
      ],
      [
        "atip.catalog.constraint",
        "rule",
        [
          ["atLeastOne", "atip.catalog.constraintNames"],
          ["exactlyOne", "atip.catalog.constraintNames"],
          ["atMostOne", "atip.catalog.constraintNames"],
          ["requires", "atip.catalog.constraintRequires"],
          ["forbids", "atip.catalog.constraintForbids"],
        ],
      ],
    ];
  for (const [name, member, arms] of marked) {
    const distinct = new Set(arms.map(([, arm]) => arm));
    const listed = at(document, "components", "schemas", name, "oneOf");
    expect(Array.isArray(listed) ? listed.length : -1, `${name}: its arms and Unknown`).toBe(
      distinct.size + 1,
    );
    expect(at(document, "components", "schemas", name, "discriminator"), name).toEqual({
      propertyName: member,
      mapping: Object.fromEntries(arms.map(([value, arm]) => [value, component(arm)])),
      defaultMapping: `${component(name)}/oneOf/${distinct.size}`,
    });
    const pattern = `^(?!(?:${arms.map(([value]) => value).join("|")})$)`;
    expect(at(listed, distinct.size), name).toEqual({
      title: "Unknown",
      type: "object",
      required: [member],
      properties: { [member]: { type: "string", pattern } },
      additionalProperties: true,
    });
    // a value no arm names is the Unknown arm's alone: its pattern excludes every named one and reads any other
    const unknown = new RegExp(pattern);
    expect(arms.map(([value]) => unknown.test(value)).includes(true), name).toBe(false);
    expect(unknown.test("websocket"), name).toBe(true);
  }
});

test("an output without kind is the default arm, and no arm of it is changed", () => {
  const document = openedContract();
  const schema = (...path: ReadonlyArray<string>) => at(document, "components", "schemas", ...path);
  expect(schema("atip.catalog.output", "discriminator")).toEqual({
    propertyName: "kind",
    mapping: {
      report: component("atip.catalog.outputReport"),
      stream: component("atip.catalog.outputStream"),
      artifact: component("atip.catalog.outputArtifact"),
    },
    defaultMapping: component("atip.catalog.outputReport"),
  });
  // no Unknown arm: a report without kind would match it as well as the report
  expect(at(schema("atip.catalog.output", "oneOf"), 2)).toEqual({
    $ref: component("atip.catalog.outputArtifact"),
  });
  expect(() => at(schema("atip.catalog.output", "oneOf"), 3)).toThrow();
  for (const [arm, kind] of [
    ["outputReport", "report"],
    ["outputStream", "stream"],
    ["outputArtifact", "artifact"],
  ] as const)
    expect(schema(`atip.catalog.${arm}`, "properties", "kind"), arm).toEqual({ const: kind });
});

test("the envelope is selected by a boolean and gets no discriminator", () => {
  const document = openedContract();
  expect(() => at(document, "components", "schemas", "atip.envelope", "discriminator")).toThrow();
  expect(at(document, "components", "schemas", "atip.envelope", "oneOf")).toEqual([
    { $ref: component("atip.envelope.success") },
    { $ref: component("atip.envelope.failure") },
  ]);
  expect(
    at(document, "components", "schemas", "atip.envelope.success", "properties", "ok"),
  ).toEqual({ const: true });
});

test("exactly the selector unions of the contract are marked, and its enums stay closed and typed", () => {
  const document = openedContract();
  const schemas = at(document, "components", "schemas");
  const marked: string[] = [];
  const visit = (name: string, value: Json, named = false): void => {
    if (Array.isArray(value)) {
      for (const item of value) visit(name, item);
      return;
    }
    if (!isJsonObject(value)) return;
    if (!named && Object.hasOwn(value, "discriminator")) marked.push(name);
    for (const [key, member] of Object.entries(value))
      if (named || !["example", "examples", "default", "enum", "const"].includes(key))
        visit(
          name,
          member,
          !named && ["properties", "patternProperties", "dependentSchemas"].includes(key),
        );
  };
  if (!isJsonObject(schemas)) throw new Error("no components.schemas");
  for (const [name, schema] of Object.entries(schemas)) visit(name, schema);
  expect(marked.toSorted()).toEqual([
    "atip.batch-report.item",
    "atip.catalog.constraint",
    "atip.catalog.data",
    "atip.catalog.output",
    "atip.stream-line",
  ]);
  expect(JSON.stringify(document)).not.toContain("x-atip-enum");
  for (const typed of [
    "atip.catalog.binding",
    "atip.catalog.effect",
    "atip.catalog.level",
    "atip.catalog.jsonType",
  ])
    expect(Array.isArray(at(schemas, typed, "enum")), `${typed} stays an enum`).toBe(true);
  expect(Array.isArray(at(schemas, "atip.envelope.work", "properties", "state", "enum"))).toBe(
    true,
  );
  expect(
    Array.isArray(at(schemas, "atip.catalog.argument", "properties", "valueType", "enum")),
  ).toBe(true);
});

test("the pass changes nothing when it runs again", () => {
  const once = openedContract();
  const twice = structuredClone(once);
  markUnions(twice);
  expect(twice).toEqual(once);
});

test("an inline arm is named by a pointer whose tokens are escaped", () => {
  const arm = (tag: string) => ({
    type: "object",
    required: ["t"],
    properties: { t: { const: tag } },
  });
  const document: Doc = {
    components: {
      schemas: {
        "x.Event": { type: "object", properties: { "a/b c": { oneOf: [arm("a"), arm("b")] } } },
      },
    },
  };
  markUnions(document);
  const base = "#/components/schemas/x.Event/properties/a~1b%20c/oneOf";
  expect(
    at(document, "components", "schemas", "x.Event", "properties", "a/b c", "discriminator"),
  ).toEqual({
    propertyName: "t",
    mapping: { a: `${base}/0`, b: `${base}/1` },
    defaultMapping: `${base}/2`,
  });
});

test("arms that no string member selects get no discriminator", () => {
  const arm = (member: Json, required: string[] = ["t"]) => ({
    type: "object",
    required,
    properties: { t: member },
  });
  const judged = (arms: Json[]): boolean => {
    const document: Doc = { components: { schemas: { u: { oneOf: arms } } } };
    markUnions(document);
    const union = at(document, "components", "schemas", "u");
    return isJsonObject(union) && Object.hasOwn(union, "discriminator");
  };
  expect(judged([arm({ const: "a" }), arm({ const: "b" })])).toBe(true);
  expect(judged([arm({ const: "a" }), arm({ const: "a" })]), "one string, two arms").toBe(false);
  expect(judged([arm({ const: true }), arm({ const: false })]), "a boolean is not a tag").toBe(
    false,
  );
  expect(judged([arm({ enum: [1, 2] }), arm({ const: "b" })]), "not strings").toBe(false);
  expect(
    judged([arm({ const: "a" }, []), arm({ const: "b" }, [])]),
    "two arms may lack it: which is the default?",
  ).toBe(false);
  expect(judged([arm({ const: "a" })]), "one arm is not a union").toBe(false);
  expect(judged([arm({ const: "a" }), { type: "string" }]), "an arm that is not an object").toBe(
    false,
  );
});
test("the selector is the member that sorts first by UTF-16 code units", () => {
  // U+10000 is the surrogates D800 DC00 in UTF-16, which sort before U+FF5E; in UTF-8 it sorts after (the Rust crate agrees)
  const arm = (tag: string) => ({
    type: "object",
    required: ["\uFF5E", "\u{10000}"],
    properties: { "\uFF5E": { const: tag }, "\u{10000}": { const: tag } },
  });
  const document: Doc = { components: { schemas: { u: { oneOf: [arm("a"), arm("b")] } } } };
  markUnions(document);
  expect(at(document, "components", "schemas", "u", "discriminator", "propertyName")).toBe(
    "\u{10000}",
  );
});

test("an arm that refers to its own component is no selector arm", () => {
  const arm = (tag: string) => ({
    type: "object",
    required: ["t"],
    properties: { t: { const: tag } },
  });
  const own: Doc = {
    components: { schemas: { x: { oneOf: [{ $ref: component("x") }, arm("b")] } } },
  };
  markUnions(own);
  expect(() => at(own, "components", "schemas", "x", "discriminator")).toThrow();
  const other: Doc = {
    components: { schemas: { x: { oneOf: [{ $ref: component("y") }, arm("b")] }, y: arm("a") } },
  };
  markUnions(other);
  expect(at(other, "components", "schemas", "x", "discriminator", "propertyName")).toBe("t");
});

test("the names an Unknown arm excludes are escaped in its pattern", () => {
  const arm = (tag: string) => ({
    type: "object",
    required: ["t"],
    properties: { t: { const: tag } },
  });
  const document: Doc = { components: { schemas: { x: { oneOf: [arm("a.b"), arm("c|d")] } } } };
  markUnions(document);
  const pattern = at(
    document,
    "components",
    "schemas",
    "x",
    "oneOf",
    2,
    "properties",
    "t",
    "pattern",
  );
  expect(pattern).toBe(String.raw`^(?!(?:a\.b|c\|d)$)`);
  const unknown = new RegExp(String(pattern));
  expect(["a.b", "c|d"].map((value) => unknown.test(value))).toEqual([false, false]);
  expect(["aXb", "c", "d", "websocket"].map((value) => unknown.test(value))).toEqual([
    true,
    true,
    true,
    true,
  ]);
});

test("the derived stream item of a tool is marked by its inline arms", () => {
  const document = acme().openApi();
  const base = "#/components/schemas/build.StreamItem/oneOf";
  const arms = at(document, "components", "schemas", "build.StreamItem", "oneOf");
  expect(Array.isArray(arms) ? arms.map((arm) => at(arm, "title")) : []).toEqual([
    "Start",
    "Event",
    "End",
    "Unknown",
  ]);
  expect(at(document, "components", "schemas", "build.StreamItem", "discriminator")).toEqual({
    propertyName: "type",
    mapping: { start: `${base}/0`, event: `${base}/1`, end: `${base}/2` },
    defaultMapping: `${base}/3`,
  });
});
