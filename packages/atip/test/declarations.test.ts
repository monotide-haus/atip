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
  type ToolSpec,
} from "../src/index.ts";
import { Wire, wireProblems } from "../src/wire/index.ts";
import { pathArgument, reserved } from "../src/zod.ts";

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
  const prune = (spec: Record<string, unknown>, keyed: boolean) =>
    defineOperation(
      {
        operation: "prune",
        summary: "Delete the old files",
        effect: "write",
        idempotency: "replay-safe",
        input: z.object({
          name: z.string().optional().describe("The files' name"),
          ...(keyed ? { idempotencyKey: reserved.idempotencyKey } : {}),
        }),
        outputs: [report("Pruned", z.object({}))],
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
    expect(() => prune(spec, false)).toThrow(
      "prune: IDEMPOTENCY_KEY_CONFLICT is declared only by an operation that takes idempotencyKey (ATIP-0022 5.2, ATIP-0043 1 step 4)",
    );
  });

  test.each(declarations)("with the key, %s naming it is defined", (_, spec) => {
    expect(() => prune(spec, true)).not.toThrow();
  });

  test("the catalog of a keyed operation leaves the implied code out of its errors", () => {
    const tool = defineTool({
      name: "acme",
      version: "1.0.0",
      level: "L1",
      surface: "v1",
      idempotency: memoryIdempotencyStore(),
      operations: [prune({ errors: [conflict, Busy] }, true)],
    });
    expect(tool.catalog("cli").operations.get("prune")?.document["errors"]).toEqual([Busy.code]);
  });
});

// ---------------------------------------------------------------------------------------------------- groups and guides

const action = (id: string, path = false) =>
  defineOperation(
    {
      operation: id,
      summary: `Check ${id}`,
      effect: "read",
      on: "collection",
      input: z.object(path ? { file: pathArgument().describe("The file to check") } : {}),
      outputs: [report("Done", z.object({}))],
      examples: [path ? { file: "a.txt" } : {}],
    },
    () => Effect.succeed({}),
  );

const members = (guides?: ReadonlyArray<string>) =>
  defineCollection({
    collection: "members",
    summary: "Members",
    ...(guides === undefined ? {} : { guides }),
  });

/** `members` and `users` answer on every binding; `files` only where a path argument can be taken. */
const desk = (
  spec: Partial<Pick<ToolSpec, "collections" | "groups" | "verbs">> & {
    readonly operations?: ReadonlyArray<ReturnType<typeof action>>;
  } = {},
) =>
  defineTool({
    name: "desk",
    version: "1.0.0",
    level: "L2",
    surface: "v1",
    guides: [{ id: "joining", description: "How to add a member", text: "# joining\n" }],
    collections: [
      members(["joining"]),
      defineCollection({ collection: "files", summary: "Files" }),
      defineCollection({ collection: "users", summary: "Users" }),
    ],
    operations: [action("members.check"), action("files.check", true), action("users.check")],
    ...spec,
  });

const PEOPLE = {
  group: "people",
  summary: "Who is in the team",
  collections: ["users", "members"],
};
const DISK = { group: "disk", summary: "Files on disk", collections: ["files"] };
const GROUPS = [PEOPLE, DISK];

/** The `data` of a `schema` answer. */
const described = async (tool: ReturnType<typeof desk>, args: JsonObject, binding = "cli") => {
  const answered = await Effect.runPromise(
    tool.handle(binding as "cli" | "http" | "mcp", { operation: "schema", arguments: args }),
  );
  if (answered.kind !== "envelope") throw new Error(answered.kind);
  expect(wireProblems(Wire.schemaAnswer, answered.envelope)).toEqual([]);
  return answered.envelope["data"] as JsonObject;
};

describe("the words of a tool of contract 2.1 (ATIP-0018 1.7, ATIP-0022 3.1)", () => {
  const TAG = {
    verb: "tag",
    like: "update",
    meaning: "Add a tag",
    why: "update replaces the tags",
  };

  test("a declared word is carried, and left out where no operation of the binding has it", async () => {
    const tool = desk({
      verbs: [TAG],
      operations: [action("members.check"), action("files.tag", true), action("users.check")],
    });
    expect((await described(tool, {}))["verbs"]).toEqual([TAG]);
    expect(await described(tool, {}, "http")).not.toHaveProperty("verbs");
  });

  test("an empty list of verbs is refused", () => {
    expect(() => desk({ verbs: [] })).toThrow("verbs is absent or has a verb");
  });

  test.each([
    ["a blank meaning", [{ ...TAG, meaning: " " }], "the `meaning` of `tag` is empty"],
    ["a blank why", [{ ...TAG, why: "" }], "the `why` of `tag` is empty"],
    ["a verb that is no word", [TAG, { ...TAG, verb: "Tag" }], "`Tag` is no word"],
  ])("%s is refused", (_, verbs, says) => {
    expect(() =>
      desk({
        verbs,
        operations: [action("members.check"), action("files.tag", true), action("users.check")],
      }),
    ).toThrow(says);
  });

  test("a singular that is no word is refused", () => {
    const collections = [
      defineCollection({ collection: "people", summary: "People", singular: "Person" }),
    ];
    expect(() => desk({ collections, operations: [action("people.check")] })).toThrow(
      "the singular `Person` is no word",
    );
  });

  test.each([
    ["members.show", "use `get`"],
    ["members.purge", "use `prune`"],
    ["members.delete-all", "use `clear`"],
    ["members.tag", "no listed verb"],
    ["members.list-changes", "a noun on the standard verb `list`"],
  ])("%s is refused where the tool is defined", (id, says) => {
    expect(() =>
      desk({ operations: [action(id), action("files.check", true), action("users.check")] }),
    ).toThrow(says);
  });

  test("a tool of 2.0 is defined with any word", () => {
    const collections = ["members", "files", "users"].map((collection) =>
      defineCollection({ collection, summary: collection }),
    );
    expect(() =>
      desk({
        collections,
        operations: [action("members.show"), action("files.check", true), action("users.check")],
      }),
    ).not.toThrow();
  });
});

describe("the groups of a tool's collections (ATIP-0022 3.1)", () => {
  test("every tree answer carries them in the declared order", async () => {
    const tool = desk({ groups: GROUPS });
    for (const [args, binding] of [
      [{}, "cli"],
      [{ search: "users" }, "cli"],
    ] as const)
      expect((await described(tool, args, binding))["groups"]).toEqual(GROUPS);
  });

  test("a binding without a collection drops it from its group, and a group left empty", async () => {
    const tool = desk({ groups: GROUPS });
    for (const binding of ["http", "mcp"])
      expect((await described(tool, {}, binding))["groups"]).toEqual([PEOPLE]);
    const onlyFiles = desk({ groups: [DISK] });
    expect(await described(onlyFiles, {}, "http")).not.toHaveProperty("groups");
  });

  test.each([
    [
      "a collection the tool does not declare",
      [{ group: "people", summary: "People", collections: ["teams"] }],
      "group people: the collection teams is not declared (ATIP-0022 3.1)",
    ],
    [
      "a collection in two groups",
      [
        { group: "people", summary: "People", collections: ["members"] },
        { group: "staff", summary: "Staff", collections: ["members"] },
      ],
      "group staff: the collection members is in the group people already (ATIP-0022 3.1)",
    ],
    [
      "a group name twice",
      [
        { group: "people", summary: "People", collections: ["members"] },
        { group: "people", summary: "Users", collections: ["users"] },
      ],
      "group people is declared twice (ATIP-0022 3.1)",
    ],
    [
      "a group without a collection",
      [{ group: "people", summary: "People", collections: [] }],
      "group people: a group has a collection (ATIP-0022 3.1)",
    ],
    [
      "a group without a summary",
      [{ group: "people", summary: "", collections: ["members"] }],
      "group people: a group is a kebab-case word with a summary (ATIP-0022 3.1)",
    ],
    ["no group at all", [], "desk: groups is absent or has a group (ATIP-0022 3.1)"],
  ])("%s is refused", (_name, groups, message) => {
    expect(() => desk({ groups })).toThrow(message);
  });
});

describe("the guides of a collection (ATIP-0022 4.1)", () => {
  test("its document names them and its summary in the tree does not", async () => {
    const tool = desk();
    expect((await described(tool, { collection: "members" }))["guides"]).toEqual(["joining"]);
    expect((await described(tool, { collection: "members" }, "http"))["guides"]).toEqual([
      "joining",
    ]);
    const [first] = (await described(tool, {}))["collections"] as ReadonlyArray<JsonObject>;
    expect(first).toEqual({ collection: "members", summary: "Members" });
  });

  test("an id skills.list does not list is refused", () => {
    expect(() => desk({ collections: [members(["leaving"])] })).toThrow(
      "collection members: skills.list lists no guide leaving (ATIP-0022 4.1)",
    );
    // an L1 tool serves no skills.list
    expect(() =>
      defineTool({
        name: "desk",
        version: "1.0.0",
        level: "L1",
        surface: "v1",
        guides: [{ id: "joining", description: "How to add a member", text: "# joining\n" }],
        collections: [members(["joining"])],
        operations: [action("members.check")],
      }),
    ).toThrow("collection members: skills.list lists no guide joining (ATIP-0022 4.1)");
  });

  test.each([
    ["no guide", []],
    ["a guide twice", ["joining", "joining"]],
  ])("a collection declaring %s is refused", (_name, guides) => {
    expect(() => members(guides)).toThrow(
      "members: guides names each guide once and at least one (ATIP-0022 4.1)",
    );
  });
});

test("a tool that declares groups or guides declares contract 2.1", () => {
  const plain = { collections: [members()], operations: [action("members.check")] };
  expect(desk(plain).catalog("cli").contractVersion).toBe("2.0");
  const grouped = desk({
    ...plain,
    groups: [{ group: "people", summary: "People", collections: ["members"] }],
  });
  expect(grouped.catalog("http").contractVersion).toBe("2.1");
  expect(
    desk({ ...plain, collections: [members(["joining"])] }).catalog("cli").contractVersion,
  ).toBe("2.1");
});
