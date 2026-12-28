/**
 * What a declaration is refused for before it serves a request: a `create` whose answer can lack the top-level string
 * `id` its `201` puts in `Location` (ATIP-0018 1.5, ATIP-0014 Table T3, ATIP-0030 1.1), and
 * `IDEMPOTENCY_KEY_CONFLICT` without `idempotencyKey` (ATIP-0022 5.2, ATIP-0043 1 step 4).
 *
 * These tests carry the acceptance of the two rules: the status collector (`scripts/status.ts`) does not read canon
 * scenarios yet (issue #204).
 */
import { describe, expect, test } from "bun:test";
import { Effect, Schema } from "effect";
import { z } from "zod";
import {
  type AnyOperation,
  type AnyOutput,
  artifact,
  CoreErrors,
  defineCollection,
  defineError,
  defineOperation,
  defineTool,
  fetchHandler,
  toWebHandler,
  type JsonObject,
  type JsonSchema,
  memoryIdempotencyStore,
  report,
  stream,
} from "../src/index.ts";
import { reserved } from "../src/zod.ts";

// ---------------------------------------------------------------------------------------------------- creates

const collection = defineCollection({ collection: "things", summary: "Things: create, get" });

/** A `things.create` with these outputs, and whatever else its declaration says. */
const creation = (
  outputs: ReadonlyArray<AnyOutput>,
  spec: Record<string, unknown> = {},
  data: JsonObject = {},
): AnyOperation =>
  defineOperation(
    {
      operation: "things.create",
      summary: "Create a thing",
      effect: "write",
      idempotency: "appends",
      input: z.object({}),
      outputs,
      examples: [{}],
      ...spec,
    },
    () => Effect.succeed(data),
  );

const toolOf = (...operations: ReadonlyArray<AnyOperation>) =>
  defineTool({
    name: "acme",
    version: "1.0.0",
    level: "L1",
    surface: "v1",
    collections: [collection],
    operations,
  });

/** The tool whose `things.create` answers `Thing`, declared by `schema`. */
const defined =
  (schema: AnyOutput["schema"], schemas?: Readonly<Record<string, JsonSchema>>) => () =>
    toolOf(creation([report("Thing", schema)], schemas === undefined ? {} : { schemas }));

const noId = (output: string) =>
  `things.create: output ${output} is not an object with a required string id: a create answers the created item with its id (ATIP-0018 1.5, ATIP-0014 Table T3)`;
const droppable = (output: string) =>
  `things.create: output ${output} declares fields without id in keep, so a field selection can drop the id a create answers (ATIP-0014 Table T3, ATIP-0030 1.1)`;

const Item = z.object({ id: z.string(), name: z.string() });

/** The `201` of a `POST` to the collection, asking `query`. */
const post = async (fields: Parameters<typeof report>[2], query = "") => {
  const tool = toolOf(creation([report("Thing", Item, fields)], {}, { id: "t1", name: "Ada" }));
  const response = await toWebHandler(fetchHandler(tool))(
    new Request(`https://acme.example/v1/things${query}`, {
      method: "POST",
      headers: { "content-type": "application/json" },
      body: "{}",
    }),
  );
  return {
    status: response.status,
    location: response.headers.get("location"),
    body: await response.json(),
  };
};

describe("a create answers the created item with its id (ATIP-0018 1.5)", () => {
  test("an item with a required string id is defined, and POST answers 201 with its Location", async () => {
    expect(await post({})).toMatchObject({
      status: 201,
      location: "/v1/things/t1",
      body: { data: { id: "t1", name: "Ada" } },
    });
  });

  test("an Effect struct with a required string id is defined", () => {
    expect(defined(Schema.Struct({ id: Schema.String, name: Schema.String }))).not.toThrow();
  });

  test.each([
    ["{ruleId}", z.object({ ruleId: z.string() })],
    ["{holdId}", z.object({ holdId: z.string() })],
    ["{upload}", z.object({ upload: z.object({ url: z.string() }) })],
    ["a nested id", z.object({ channel: z.object({ id: z.string(), name: z.string() }) })],
    ["no member", z.object({})],
    ["an optional id", z.object({ id: z.string().optional() })],
    ["a nullable id", z.object({ id: z.string().nullable() })],
    ["an integer id", z.object({ id: z.int() })],
    ["an array of items", z.array(Item)],
    ["an Effect struct keyed otherwise", Schema.Struct({ ruleId: Schema.String })],
    ["an Effect item or null", Schema.NullOr(Schema.Struct({ id: Schema.String }))],
  ] as const)("%s is refused", (_, schema) => {
    expect(defined(schema)).toThrow(noId("Thing"));
  });

  test("a required id the schema does not describe is refused", () => {
    expect(defined({ type: "object", required: ["id"] })).toThrow(noId("Thing"));
  });
});

describe("field selection cannot drop the id (ATIP-0014 Table T3, ATIP-0030 1.1)", () => {
  const answered = { status: 201, location: "/v1/things/t1" };

  test("with id in keep, a request for other fields answers the same Location", async () => {
    const fields = { fields: { records: "", keep: ["id"], paths: ["name"] } };
    expect(await post(fields, "?fields=name")).toMatchObject({
      ...answered,
      body: { data: { id: "t1", name: "Ada" } },
    });
  });

  test("with id in keep, a default without id answers the same Location", async () => {
    const fields = { fields: { records: "", keep: ["id"], paths: ["name"], default: ["name"] } };
    expect(await post(fields)).toMatchObject({
      ...answered,
      body: { data: { id: "t1", name: "Ada" } },
    });
  });

  test("records below the top never cut the id, so keep need not list it", () => {
    const schema = z.object({ id: z.string(), tags: z.array(z.object({ name: z.string() })) });
    const output = report("Thing", schema, { fields: { records: "/tags", paths: ["name"] } });
    expect(() => toolOf(creation([output]))).not.toThrow();
  });

  test.each([
    ["paths that list id, open to ?fields=name", { records: "", paths: ["name", "id"] }],
    ["a default without id", { records: "", paths: ["name", "id"], default: ["name"] }],
    ["a keep without id", { records: "", keep: ["name"], paths: ["id"] }],
  ])("%s is refused", (_, fields) => {
    expect(() => toolOf(creation([report("Thing", Item, { fields })]))).toThrow(droppable("Thing"));
  });
});

describe("a composed answer is an object with a required string id in every case it admits", () => {
  const text = { type: "string" } as const;
  const object = { type: "object", required: ["id"], properties: { id: text } } as const;
  const ref = (name: string) => ({ $ref: `#/schemas/${name}` });
  const withId = (id: JsonObject) => ({ type: "object", required: ["id"], properties: { id } });
  /** The named schemas the cases refer to. */
  const named: Record<string, JsonSchema> = {
    Item: object,
    Id: text,
    Tail: { allOf: [ref("Tail"), object] },
    Loop: ref("Loop"),
    Node: { anyOf: [object, ref("Node")] },
  };

  test.each<[string, JsonSchema]>([
    ["a $ref to an item", ref("Item")],
    [
      "an allOf that splits the facts",
      { allOf: [{ type: "object" }, { required: ["id"] }, { properties: { id: text } }] },
    ],
    ["a oneOf of two items", { oneOf: [object, ref("Item")] }],
    ["an anyOf of two items", { anyOf: [object, ref("Item")] }],
    ["a reference back to itself beside the facts", ref("Tail")],
    ["an id that is a $ref to a string", withId(ref("Id"))],
    ["an id that is a string const", withId({ const: "t1" })],
    ["an id that is a string enum", withId({ enum: ["t1", "t2"] })],
    ["an id that is a union of strings", withId({ anyOf: [text, { const: "t1" }] })],
    ["an item whose type is an array of one", { ...object, type: ["object"] }],
    ["an id whose type is an array of one", withId({ type: ["string"] })],
  ])("%s is defined", (_, schema) => {
    expect(defined(schema, named)).not.toThrow();
  });

  test.each<[string, AnyOutput["schema"]]>([
    ["a union with one branch lacking id", z.union([Item, z.object({ name: z.string() })])],
    ["item | null", Item.nullable()],
    ["a type that admits null", { ...object, type: ["object", "null"] }],
    ["a schema with no type", { required: ["id"], properties: { id: text } }],
    ["a reference to no named schema", ref("Missing")],
    ["a reference that only circles back", ref("Loop")],
    ["a union with itself", ref("Node")],
    ["an empty union", { anyOf: [] }],
    ["an id that may be null", withId({ type: ["string", "null"] })],
    ["an id enum that holds a number", withId({ enum: ["t1", 2] })],
  ])("%s is refused", (_, schema) => {
    expect(defined(schema, named)).toThrow(noId("Thing"));
  });

  /** An item defined in the schema's own `$defs`. */
  const inline = (item: JsonObject) => ({ $ref: "#/$defs/Made", $defs: { Made: item } });

  test.each<[string, AnyOutput["schema"]]>([
    ["a record keyed by the literal id", z.record(z.enum(["id"]), z.string())],
    ["a root $ref into $defs", inline(object)],
  ])("%s is defined", (_, schema) => {
    expect(defined(schema)).not.toThrow();
  });

  test.each<[string, AnyOutput["schema"]]>([
    ["a record keyed by id whose values are numbers", z.record(z.enum(["id"]), z.number())],
    ["a record of strings that does not require id", z.record(z.string(), z.string())],
    ["a $defs item whose id is not required", inline({ type: "object", properties: { id: text } })],
    ["a $defs item whose id is a number", inline(withId({ type: "number" }))],
  ])("%s is refused", (_, schema) => {
    expect(defined(schema)).toThrow(noId("Thing"));
  });

  test("the $defs a create answers with are published as schemas, and POST answers 201", async () => {
    const schema = {
      $ref: "#/$defs/Made",
      $defs: {
        Made: { ...object, properties: { id: text, owner: { $ref: "#/$defs/Owner" } } },
        Owner: { type: "object" },
      },
    };
    const tool = toolOf(creation([report("Thing", schema)], {}, { id: "t1" }));
    expect(
      await Effect.runPromise(
        tool.handle("http", {
          operation: "schema",
          arguments: { operation: "things.create", schemas: true },
        }),
      ),
    ).toMatchObject({
      envelope: {
        data: {
          schemas: {
            Thing: { properties: { owner: { $ref: "#/schemas/Owner" } } },
            Owner: { type: "object" },
          },
        },
      },
    });
    const response = await toWebHandler(fetchHandler(tool))(
      new Request("https://acme.example/v1/things", {
        method: "POST",
        headers: { "content-type": "application/json" },
        body: "{}",
      }),
    );
    expect(response.status).toBe(201);
    expect(response.headers.get("location")).toBe("/v1/things/t1");
  });

  test.each<[string, AnyOutput["schema"], string]>([
    ["a $ref to no definition", { $ref: "#/$defs/Gone", $defs: { Made: object } }, "#/$defs/Gone"],
    [
      "a definition that points into the schema holding it",
      {
        ...object,
        properties: { id: text, again: { $ref: "#/$defs/Again" } },
        $defs: { Again: { $ref: "#/properties/id" } },
      },
      "#/properties/id",
    ],
    [
      "a definition named as another schema of the operation",
      { ...withId({ $ref: "#/$defs/Id" }), $defs: { Id: { type: "string", minLength: 1 } } },
      "#/$defs/Id",
    ],
  ])("%s is refused by its reference, pointing at spec.schemas", (_, schema, reference) => {
    expect(defined(schema, named)).toThrow(`$ref ${reference} `);
    expect(defined(schema, named)).toThrow("spec.schemas");
  });
});

describe("several outputs and dryRun (ATIP-0042 1)", () => {
  const Report = z.object({ changes: z.int() });
  const dry = { input: z.object({ dryRun: reserved.dryRun }) };
  const created = report("Thing", Item, { when: "without dryRun" });
  const preview = report("Report", Report, { when: "with dryRun" });

  test("a dryRun create with an item output and a report output is defined, in either order", () => {
    expect(() => toolOf(creation([created, preview], dry))).not.toThrow();
    expect(() => toolOf(creation([preview, created], dry))).not.toThrow();
  });

  test("a dryRun create none of whose outputs is the item is refused", () => {
    const other = report("Thing", z.object({ ruleId: z.string() }), { when: "without dryRun" });
    expect(() => toolOf(creation([other, preview], dry))).toThrow(
      "things.create: no output of Thing, Report is an object with a required string id: a create answers the created item with its id (ATIP-0018 1.5, ATIP-0014 Table T3)",
    );
  });

  test("one output that is a union of the item and a dry-run report is refused", () => {
    const union = report("Thing", z.union([Item, Report]));
    expect(() => toolOf(creation([union], dry))).toThrow(noId("Thing"));
  });

  test("a dry-run report without id that declares fields is refused", () => {
    const selected = report("Report", Report, {
      when: "with dryRun",
      fields: { records: "", paths: ["changes"] },
    });
    expect(() => toolOf(creation([created, selected], dry))).toThrow(droppable("Report"));
  });

  test("without dryRun, every output is held to the rule", () => {
    const later = report("Later", Report, { when: "the thing already exists" });
    expect(() => toolOf(creation([created, later]))).toThrow(noId("Later"));
  });
});

describe("accepted work, streams and a root create", () => {
  const Progress = z.object({ step: z.string() });
  const Accepted = z.object({ state: z.string() });

  test("an async create whose answer lacks id is defined", () => {
    const get = defineOperation(
      {
        operation: "things.get",
        summary: "Show a thing",
        effect: "read",
        input: z.object({ id: reserved.id, wait: reserved.wait, timeout: reserved.timeout }),
        outputs: [report("Item", Item)],
        examples: [{ id: "t1" }],
      },
      ({ input }) => Effect.succeed({ id: input.id, name: "Ada" }),
    );
    const accepted = creation([report("Accepted", Accepted)], {
      async: { monitor: "things.get" },
    });
    expect(() => toolOf(accepted, get)).not.toThrow();
  });

  test("a root create whose answer lacks id is defined", () => {
    const root = creation([report("Done", Accepted)], { operation: "create" });
    expect(() =>
      defineTool({
        name: "acme",
        version: "1.0.0",
        level: "L1",
        surface: "v1",
        operations: [root],
      }),
    ).not.toThrow();
  });

  test("a stream create whose end result lacks id is refused", () => {
    expect(() => toolOf(creation([stream("Thing", Accepted, "Progress", Progress)]))).toThrow(
      noId("Thing"),
    );
  });

  test("the events of a stream create need no id", () => {
    expect(() => toolOf(creation([stream("Thing", Item, "Progress", Progress)]))).not.toThrow();
  });

  test("an artifact create whose data lacks id is refused", () => {
    expect(() => toolOf(creation([artifact("Thing", "text/plain", Accepted)]))).toThrow(
      noId("Thing"),
    );
  });

  test("the report of a CLI batch needs no id", () => {
    const batch = { name: "Batch", schema: z.object({ items: z.array(z.string()) }), maxItems: 2 };
    expect(() => toolOf(creation([report("Thing", Item)], { batch }))).not.toThrow();
  });
});

// ---------------------------------------------------------------------------------------------------- the conflict code

describe("IDEMPOTENCY_KEY_CONFLICT is declared only with idempotencyKey (ATIP-0022 5.2)", () => {
  const Busy = defineError({
    code: "QUEUE_UNAVAILABLE",
    meaning: "The queue does not answer",
    fix: "Repeat later",
  });
  const conflict = CoreErrors.IDEMPOTENCY_KEY_CONFLICT;
  const validator = {
    arguments: ["name"],
    error: conflict,
    description: "The name is not taken",
    rejects: [{ name: "taken" }],
    check: () => undefined,
  };
  const constraint = { rule: "atMostOne", names: ["name"], code: conflict.code };
  const purge = (spec: Record<string, unknown>, keyed: boolean) =>
    defineOperation(
      {
        operation: "purge",
        summary: "Delete the old files",
        effect: "write",
        idempotency: "replay-safe",
        input: z.object({
          name: z.string().optional().describe("The files' name"),
          ...(keyed ? { idempotencyKey: reserved.idempotencyKey } : {}),
        }),
        outputs: [report("Purged", z.object({}))],
        examples: [{}],
        ...spec,
      },
      () => Effect.succeed({}),
    );
  const declarations = [
    ["errors", { errors: [conflict] }],
    ["a validator", { validators: [validator] }],
    ["a constraint", { constraints: [constraint] }],
  ] as const;

  test.each(declarations)("without the key, %s naming it is refused", (_, spec) => {
    expect(() => purge(spec, false)).toThrow(
      "purge: IDEMPOTENCY_KEY_CONFLICT is declared only by an operation that takes idempotencyKey (ATIP-0022 5.2, ATIP-0043 1 step 4)",
    );
  });

  test.each(declarations)("with the key, %s naming it is defined", (_, spec) => {
    expect(() => purge(spec, true)).not.toThrow();
  });

  test("the catalog of a keyed operation leaves the implied code out of its errors", () => {
    const tool = defineTool({
      name: "acme",
      version: "1.0.0",
      level: "L1",
      surface: "v1",
      idempotency: memoryIdempotencyStore(),
      operations: [purge({ errors: [conflict, Busy] }, true)],
    });
    expect(tool.catalog("cli").operations.get("purge")?.document["errors"]).toEqual([Busy.code]);
  });
});
