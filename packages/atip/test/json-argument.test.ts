/**
 * `jsonArgument(schema)` on both libraries: what it publishes as the argument's domain and what the handler gets, what
 * `defineTool` refuses because a domain cannot say it, at any depth, and how a nested value is refused (ATIP-0020).
 */
import { describe, expect, test } from "bun:test";
import { Effect, Schema } from "effect";
import { z } from "zod";
import { jsonArgument as effectJson } from "../src/effect.ts";
import {
  defineOperation,
  defineTool,
  type InputSchema,
  type JsonObject,
  report,
  type Tool,
} from "../src/index.ts";
import { jsonArgument as zodJson } from "../src/zod.ts";

const probe = (input: InputSchema, example: JsonObject = {}, seen: unknown[] = []) =>
  defineTool({
    name: "probe",
    version: "1.0.0",
    level: "L1",
    surface: "v1",
    operations: [
      defineOperation(
        {
          operation: "probe",
          summary: "Run the probe",
          effect: "read",
          input,
          outputs: [report("ProbeReport", { type: "object" })],
          examples: [example],
        },
        ({ input }) => {
          seen.push(input);
          return Effect.succeed({});
        },
      ),
    ],
  });

const argumentsOf = (tool: Tool) =>
  tool.catalog("cli").operations.get("probe")?.document["arguments"] as ReadonlyArray<JsonObject>;

const domainOf = (tool: Tool): JsonObject => argumentsOf(tool)[0]?.["domain"] as JsonObject;

const send = async (tool: Tool, args: JsonObject) => {
  const answer = await Effect.runPromise(
    tool.handle("cli", { operation: "probe", arguments: args }),
  );
  return (answer.kind === "envelope" ? answer.envelope : {}) as {
    readonly ok?: boolean;
    readonly error?: Readonly<Record<string, unknown>>;
  };
};

const help = { description: "What to deploy" };

describe("jsonArgument of a schema (Effect Schema)", () => {
  const Member = Schema.Struct({ name: Schema.String }).annotate({ identifier: "Member" });
  class Owner extends Schema.Class<Owner, { readonly brand: unique symbol }>("Owner")({
    name: Schema.String,
  }) {}
  const Spec = Schema.Struct({
    lead: Member,
    members: Schema.Array(Member),
    owner: Owner,
    at: Schema.Date,
    size: Schema.BigInt,
    home: Schema.URL,
    note: Schema.optionalKey(Schema.String),
  });
  const sent = {
    lead: { name: "Ada" },
    members: [{ name: "Grace" }],
    owner: { name: "Edsger" },
    at: "2026-01-02T00:00:00.000Z",
    size: "12345678901234567890",
    home: "https://example.com/a",
  };

  test("publishes the wire form without references and hands the decoded value over", async () => {
    const seen: Array<{ spec: (typeof Spec)["Type"] }> = [];
    const tool = probe(
      Schema.Struct({ spec: effectJson(Spec).annotate(help) }),
      { spec: sent },
      seen,
    );
    expect(argumentsOf(tool)[0]).toMatchObject({
      name: "spec",
      valueType: "json",
      required: true,
      help: "What to deploy",
    });
    const domain = domainOf(tool);
    expect(JSON.stringify(domain)).not.toContain("$ref");
    expect(domain).not.toHaveProperty("description");
    const member = {
      type: "object",
      properties: { name: { type: "string" } },
      required: ["name"],
      additionalProperties: false,
    };
    expect(domain["properties"]).toMatchObject({
      lead: member,
      members: { type: "array", items: member },
      owner: member,
      at: { type: "string" },
      size: { type: "string", pattern: "^-?[0-9]+$" },
      home: { type: "string" },
    });
    expect((await send(tool, { spec: sent })).ok).toBe(true);
    const spec = seen[0]?.spec;
    expect(spec?.at).toEqual(new Date(sent.at));
    expect(spec?.size).toBe(12345678901234567890n);
    expect(spec?.home).toBeInstanceOf(URL);
    expect(spec?.owner).toBeInstanceOf(Owner);
  });

  test("the optional form and a plain BigInt argument define", async () => {
    const seen: unknown[] = [];
    const tool = probe(
      Schema.Struct({
        spec: Schema.optionalKey(effectJson(Member)).annotate(help),
        size: Schema.optionalKey(Schema.BigInt).annotate({ description: "A size" }),
      }),
      {},
      seen,
    );
    expect(argumentsOf(tool)[0]).not.toHaveProperty("required");
    expect(argumentsOf(tool)[1]).toMatchObject({ domain: { pattern: "^-?[0-9]+$" } });
    expect((await send(tool, { size: "7" })).ok).toBe(true);
    expect(seen).toEqual([{ size: 7n }]);
  });

  test("annotations that restrict nothing are dropped, a member of such a name stays", () => {
    const tool = probe(
      Schema.Struct({
        spec: effectJson(
          Schema.Struct({
            examples: Schema.String.annotate({
              title: "Examples",
              description: "Some",
              format: "uri",
              examples: ["a"],
              default: "a",
              "x-owner": "core",
              cli: { short: "e" },
            }),
          }).annotate({ examples: [{ examples: "a" }] }),
        ).annotate(help),
      }),
      { spec: { examples: "a" } },
    );
    expect(domainOf(tool)).toEqual({
      type: "object",
      properties: {
        examples: { type: "string", title: "Examples", description: "Some", format: "uri" },
      },
      required: ["examples"],
      additionalProperties: false,
    });
  });

  test("a one-value Literals defines, as a member and as a plain argument", async () => {
    const tool = probe(
      Schema.Struct({
        spec: effectJson(
          Schema.Struct({ mode: Schema.Literals(["fast"]).annotate({ description: "How" }) }),
        ).annotate(help),
        level: Schema.Literals(["a"]).annotate({ description: "A level" }),
      }),
      { spec: { mode: "fast" }, level: "a" },
    );
    expect(domainOf(tool)["properties"]).toEqual({
      mode: { type: "string", enum: ["fast"], description: "How" },
    });
    expect(argumentsOf(tool)[1]).toMatchObject({ valueType: "enum", possibleValues: ["a"] });
    expect((await send(tool, { spec: { mode: "slow" }, level: "a" })).error).toMatchObject({
      field: "/spec/mode",
    });
  });

  test("optional members, literals, an open map, unknown JSON and a sticky pattern define", async () => {
    const tool = probe(
      Schema.Struct({
        spec: effectJson(
          Schema.Struct({
            mode: Schema.Literal("fast"),
            level: Schema.Literals(["a", "b"]),
            labels: Schema.Record(Schema.String, Schema.String),
            extra: Schema.Unknown,
            code: Schema.optionalKey(Schema.String.check(Schema.isPattern(/^a+$/uy))),
          }),
        ).annotate(help),
      }),
      { spec: { mode: "fast", level: "a", labels: {}, extra: null } },
    );
    expect(domainOf(tool)["properties"]).toMatchObject({
      labels: { type: "object", additionalProperties: { type: "string" } },
      extra: {},
      code: { type: "string", pattern: "^a+$" },
    });
    const refused = await send(tool, {
      spec: { mode: "fast", level: "a", labels: {}, extra: 1, other: 1 },
    });
    expect(refused.error).toMatchObject({ reason: "INVALID_VALUE", field: "/spec/other" });
  });
});

describe("jsonArgument of a schema (zod)", () => {
  const Member = z.object({ name: z.string() }).meta({ id: "ProbeMember" });
  const Spec = z.object({
    lead: Member,
    members: z.array(Member),
    day: z.iso.date(),
    moment: z.iso.datetime(),
    time: z.iso.time(),
    mail: z.email(),
    home: z.url(),
    since: z.iso.date().transform((text) => new Date(text)),
    labels: z.record(z.string(), z.number()),
    note: z.string().optional(),
  });
  const sent = {
    lead: { name: "Ada" },
    members: [{ name: "Grace" }],
    day: "2026-02-28",
    moment: "2026-01-02T03:04:05Z",
    time: "03:04:05",
    mail: "ada@example.com",
    home: "https://example.com/a",
    since: "2026-01-02",
    labels: { a: 1 },
  };

  test("publishes the wire form without references and hands the decoded value over", async () => {
    const seen: Array<{ spec: z.output<typeof Spec> }> = [];
    const tool = probe(z.object({ spec: zodJson(Spec).meta(help) }), { spec: sent }, seen);
    expect(argumentsOf(tool)[0]).toMatchObject({
      name: "spec",
      valueType: "json",
      required: true,
      help: "What to deploy",
    });
    const domain = domainOf(tool);
    const text = JSON.stringify(domain);
    for (const left of ["$ref", "propertyNames", "x-atip", "\\\\d", "(?:"])
      expect(text).not.toContain(left);
    const member = { type: "object", properties: { name: { type: "string" } }, required: ["name"] };
    expect(domain["properties"]).toMatchObject({
      lead: member,
      members: { type: "array", items: member },
      home: { type: "string", format: "uri" },
      mail: { type: "string", format: "email" },
      labels: { type: "object", additionalProperties: { type: "number" } },
    });
    expect((await send(tool, { spec: { ...sent, ignored: 1 } })).ok).toBe(true);
    expect(seen[0]?.spec).toEqual({ ...sent, since: new Date("2026-01-02") });
  });

  test("the optional form, a named schema as the argument and plain date strings define", async () => {
    const seen: unknown[] = [];
    const tool = probe(
      z.object({
        spec: zodJson(Member).optional().meta(help),
        day: z.iso.date().optional().describe("A day"),
      }),
      {},
      seen,
    );
    expect(argumentsOf(tool)[0]).not.toHaveProperty("required");
    expect(domainOf(tool)).toMatchObject({ type: "object", required: ["name"] });
    expect((await send(tool, { day: "2026-01-02" })).ok).toBe(true);
    expect(seen).toEqual([{ day: "2026-01-02" }]);
  });

  test("annotations that restrict nothing are dropped, a member of such a name stays", () => {
    const tool = probe(
      z.object({
        spec: zodJson(
          z
            .strictObject({
              examples: z.string().meta({
                title: "Examples",
                description: "Some",
                format: "uri",
                examples: ["a"],
                "x-owner": "core",
                cli: { short: "e" },
              }),
              list: z.array(z.string()).readonly().default([]),
            })
            .meta({ deprecated: true }),
        ).meta(help),
      }),
      { spec: { examples: "a" } },
    );
    expect(domainOf(tool)).toEqual({
      type: "object",
      properties: {
        examples: { type: "string", title: "Examples", description: "Some", format: "uri" },
        list: { type: "array", items: { type: "string" } },
      },
      required: ["examples"],
      additionalProperties: false,
    });
  });

  test("literals, an open map, unknown JSON, a nullable string and g or u patterns define", () => {
    expect(() =>
      probe(
        z.object({
          spec: zodJson(
            z.object({
              mode: z.literal("fast"),
              level: z.enum(["a", "b"]),
              labels: z.record(z.string(), z.string()),
              extra: z.unknown(),
              name: z.string().nullable(),
              code: z.string().regex(/^a+$/g).optional(),
              key: z
                .string()
                .regex(/^\p{L}[\d-]+$/u)
                .optional(),
            }),
          ).meta(help),
          any: zodJson(z.unknown()).optional().meta(help),
        }),
        { spec: { mode: "fast", level: "a", labels: {}, extra: 1, name: null } },
      ),
    ).not.toThrow();
  });
});

/** `schema` two members down in the argument `spec`, the whole declaration thrown by `defineTool`. */
const effectDeep = (schema: Schema.Top) => () =>
  probe(
    Schema.Struct({
      spec: effectJson(Schema.Struct({ outer: Schema.Struct({ inner: schema }) })).annotate(help),
    }),
  );
const zodDeep = (schema: z.ZodType) => () =>
  probe(
    z.object({
      spec: zodJson(z.object({ outer: z.object({ inner: schema }) })).meta(help),
    }),
  );

const named = (reason: string) =>
  new RegExp(`probe: argument spec: member outer\\.inner[^ ]*: .*${reason}`);

const keyword = (name: string) => `the domain keyword ${name} is outside the profile`;
const flag = (letter: string) => `has the flag ${letter}, which a domain cannot state`;
const LEFT_OUT = "which its JSON Schema leaves out";
const NO_FORM = "has no JSON form on the wire side";
const RECURSIVE = "it is a recursive schema, whose reference cannot be replaced";

interface EffectTree {
  readonly kids: ReadonlyArray<EffectTree>;
}
const EffectTree: Schema.Codec<EffectTree> = Schema.Struct({
  kids: Schema.Array(Schema.suspend((): Schema.Codec<EffectTree> => EffectTree)),
});

const ZodTree = z.object({
  get kids() {
    return z.array(ZodTree);
  },
});

describe("what a domain cannot say throws, naming the member (Effect Schema)", () => {
  const even = Schema.makeFilter((value: string) => value.length % 2 === 0);
  test.each<[string, Schema.Top, string]>([
    ["NullOr", Schema.NullOr(Schema.String), `${keyword("anyOf")}.*optionalKey or Schema.Finite`],
    ["optional", Schema.optional(Schema.String), keyword("anyOf")],
    ["Number", Schema.Number, keyword("anyOf")],
    [
      "a tagged union",
      Schema.Union([Schema.TaggedStruct("A", {}), Schema.TaggedStruct("B", {})]),
      keyword("anyOf"),
    ],
    ["a tuple", Schema.Tuple([Schema.String]), `${keyword("prefixItems")}.*make it a validator`],
    ["ReadonlyMap", Schema.ReadonlyMap(Schema.String, Schema.String), keyword("prefixItems")],
    ["a unique list", Schema.Array(Schema.String).check(Schema.isUnique()), keyword("uniqueItems")],
    [
      "a patterned key",
      Schema.Record(Schema.String.check(Schema.isPattern(/^a+$/u)), Schema.String),
      `${keyword("patternProperties")}.*write an object with those members`,
    ],
    [
      "a bounded key",
      Schema.Record(Schema.String.check(Schema.isMaxLength(2)), Schema.String),
      keyword("propertyNames"),
    ],
    [
      "a pattern without anchors",
      Schema.String.check(Schema.isStartingWith("a")),
      "the pattern \\^a is not \\^…\\$ \\(ATIP-0020 3\\)",
    ],
    ["the flag i", Schema.String.check(Schema.isPattern(/^a$/iu)), flag("i")],
    ["the flag m", Schema.String.check(Schema.isPattern(/^a$/mu)), flag("m")],
    ["the flag s", Schema.String.check(Schema.isPattern(/^a$/su)), flag("s")],
    [
      "two patterns",
      Schema.String.check(Schema.isPattern(/^a+$/u), Schema.isPattern(/^b+$/u)),
      `${keyword("allOf")}.*write one pattern`,
    ],
    ["bytes", Schema.Uint8ArrayFromBase64, `${keyword("contentEncoding")}.*take a string`],
    ["a recursive schema", EffectTree, `${RECURSIVE}.*Schema\\.Unknown`],
    ["a filter", Schema.String.check(even), `${LEFT_OUT}.*make it a validator`],
    [
      "a pattern without u",
      Schema.String.check(Schema.isPattern(/^a+$/)),
      `${LEFT_OUT}.*add the u flag`,
    ],
    ["a filtered key", Schema.Record(Schema.String.check(even), Schema.String), LEFT_OUT],
    [
      "a filter in a set",
      Schema.ReadonlySet(Schema.Struct({ a: Schema.String.check(even) })),
      LEFT_OUT,
    ],
    [
      "a check after a transformation",
      Schema.NumberFromString.check(Schema.isGreaterThan(0)),
      "on the decoded side of a transformation",
    ],
    [
      "a hand-written member",
      effectJson({ type: "string" }),
      `jsonArgument\\(domain\\), ${LEFT_OUT}.*write the member as a schema`,
    ],
    ["instanceOf", Schema.instanceOf(Map), `Schema\\.instanceOf.*${NO_FORM}`],
  ])("%s", (_name, schema, reason) => {
    expect(effectDeep(schema)).toThrow(named(reason));
  });
});

describe("what a domain cannot say throws, naming the member (zod)", () => {
  test.each<[string, z.ZodType, string]>([
    ["a nullable object", z.object({ a: z.string() }).nullable(), keyword("anyOf")],
    [
      "a tagged union",
      z.discriminatedUnion("t", [z.object({ t: z.literal("a") }), z.object({ t: z.literal("b") })]),
      keyword("oneOf"),
    ],
    ["a tuple", z.tuple([z.string()]), keyword("prefixItems")],
    ["an enum key", z.record(z.enum(["a"]), z.string()), keyword("propertyNames")],
    ["a patterned key", z.record(z.string().regex(/^a+$/), z.string()), keyword("propertyNames")],
    ["a bounded key", z.record(z.string().max(2), z.string()), keyword("propertyNames")],
    ["startsWith", z.string().startsWith("a"), "the pattern \\^a\\.\\* is not"],
    ["a hostname", z.hostname(), "\\? without an atom"],
    ["a duration", z.iso.duration(), "\\(ATIP-0020 3\\)"],
    ["a lookahead", z.string().regex(/^(?=a)a$/), "\\(ATIP-0020 3\\)"],
    ["the flag i", z.string().regex(/^a$/i), flag("i")],
    ["the flag m", z.string().regex(/^a$/m), flag("m")],
    ["the flag s", z.string().regex(/^a$/s), flag("s")],
    ["a flag of a format", z.email({ pattern: /^a@b$/i }), flag("i")],
    ["two patterns", z.string().regex(/^a+$/).regex(/^b+$/), keyword("allOf")],
    ["base64", z.base64(), `${keyword("contentEncoding")}.*take a string`],
    ["a file", z.file(), keyword("contentEncoding")],
    ["a recursive schema", ZodTree, `${RECURSIVE}.*z\\.unknown\\(\\)`],
    ["z.json", z.json(), RECURSIVE],
    ["a .refine()", z.string().refine((value) => value !== ""), LEFT_OUT],
    [
      "a refined key",
      z.record(
        z.string().refine((value) => value !== ""),
        z.string(),
      ),
      LEFT_OUT,
    ],
    [
      "a check after a transformation",
      z.string().transform(Number).pipe(z.number().min(1)),
      "after a \\.transform\\(\\) or \\.pipe\\(\\)",
    ],
    [
      "a hand-written member",
      zodJson({ type: "string" }),
      `jsonArgument\\(domain\\), ${LEFT_OUT}.*write the member as a schema`,
    ],
    ["z.date", z.date(), `z\\.date\\(\\).*${NO_FORM}`],
    ["z.coerce.date", z.coerce.date().optional(), NO_FORM],
    ["z.bigint", z.bigint(), NO_FORM],
    ["z.map", z.map(z.string(), z.string()), NO_FORM],
    ["z.set", z.set(z.string()), NO_FORM],
    ["z.custom", z.custom<string>(), NO_FORM],
  ])("%s", (_name, schema, reason) => {
    expect(zodDeep(schema)).toThrow(named(reason));
  });

  test("a flagged pattern of a plain argument names the flag", () => {
    expect(() =>
      probe(
        z.object({
          code: z
            .string()
            .regex(/^id-\d+$/i)
            .describe("A code"),
        }),
      ),
    ).toThrow(/probe: argument code: its pattern \/\^id-\\d\+\$\/i has the flag i/);
  });
});

describe("a hand-written domain is checked at every depth and not rewritten", () => {
  const deep =
    (inner: JsonObject, example: JsonObject = {}) =>
    () =>
      probe(
        z.object({
          spec: zodJson({
            type: "object",
            properties: { outer: { type: "object", properties: { inner } } },
          }).meta(help),
        }),
        example,
      );

  test.each<[string, JsonObject, string]>([
    ["anyOf", { anyOf: [{ type: "string" }] }, keyword("anyOf")],
    ["$ref", { $ref: "#/x" }, keyword("\\$ref")],
    ["a shorthand", { type: "string", pattern: "^\\d+$" }, "escape \\\\d is not I-Regexp"],
  ])("%s throws", (_name, inner, reason) => {
    expect(deep(inner)).toThrow(named(reason));
  });

  test.each<[string, JsonObject]>([
    ["anyOf", { anyOf: [{ type: "string" }] }],
    ["allOf", { allOf: [{ type: "string" }] }],
  ])("of an Effect input, a one-member %s stays as written and throws", (name, inner) => {
    expect(() =>
      probe(
        Schema.Struct({
          spec: effectJson({ type: "object", properties: { inner } }).annotate(help),
        }),
      ),
    ).toThrow(`member inner: the domain keyword ${name} is outside the profile`);
  });

  test("a member named $ref is a member", () => {
    expect(
      deep({ type: "object", properties: { $ref: { type: "string" } } }, { spec: {} }),
    ).not.toThrow();
  });
});

describe("a wrong nested value is refused at its member", () => {
  const effect = () =>
    probe(
      Schema.Struct({
        spec: effectJson(
          Schema.Struct({
            members: Schema.Array(Schema.Struct({ name: Schema.String, joined: Schema.Date })),
          }),
        ).annotate(help),
      }),
      { spec: { members: [] } },
    );
  const zod = () =>
    probe(
      z.object({
        spec: zodJson(
          z.object({
            members: z.array(
              z.object({ name: z.string(), joined: z.iso.date(), home: z.url().optional() }),
            ),
          }),
        ).meta(help),
      }),
      { spec: { members: [] } },
    );
  const good = { name: "Ada", joined: "2026-01-02" };

  test.each<[string, () => Tool, JsonObject, string, string]>([
    ["Effect: a wrong type", effect, { ...good, name: 7 }, "INVALID_VALUE", "name"],
    ["Effect: a missing member", effect, { joined: good.joined }, "MISSING_ARGUMENT", "name"],
    ["Effect: a bad date", effect, { ...good, joined: "abc" }, "INVALID_VALUE", "joined"],
    ["zod: a wrong type", zod, { ...good, name: 7 }, "INVALID_VALUE", "name"],
    ["zod: a missing member", zod, { joined: good.joined }, "MISSING_ARGUMENT", "name"],
    ["zod: a day that is none", zod, { ...good, joined: "2026-02-30" }, "INVALID_VALUE", "joined"],
    ["zod: what only the decoder knows", zod, { ...good, home: "abc" }, "INVALID_VALUE", "home"],
  ])("%s", async (_name, tool, member, reason, field) => {
    expect((await send(tool(), { spec: { members: [good] } })).ok).toBe(true);
    const refused = await send(tool(), { spec: { members: [member] } });
    expect(refused.error).toMatchObject({
      code: "INPUT_INVALID",
      reason,
      field: `/spec/members/0/${field}`,
      refused: true,
    });
    expect(String(refused.error?.["message"])).not.toMatch(/abc|02-30/);
  });
});

describe("a member named after an inherited property is a member like any other", () => {
  const written = (domain: JsonObject) => () =>
    probe(z.object({ spec: zodJson(domain).meta(help) }), { spec: {} });
  test.each<[string, () => Tool]>([
    [
      "a hand-written closed domain",
      written({
        type: "object",
        properties: { a: { type: "string" } },
        additionalProperties: false,
      }),
    ],
    [
      "a hand-written map of strings",
      written({ type: "object", additionalProperties: { type: "string" } }),
    ],
    [
      "an Effect struct",
      () =>
        probe(
          Schema.Struct({
            spec: effectJson(Schema.Struct({ a: Schema.optionalKey(Schema.String) })).annotate(
              help,
            ),
          }),
          { spec: {} },
        ),
    ],
    [
      "z.strictObject",
      () =>
        probe(
          z.object({ spec: zodJson(z.strictObject({ a: z.string().optional() })).meta(help) }),
          {
            spec: {},
          },
        ),
    ],
  ])("%s refuses it at the member", async (_name, tool) => {
    for (const name of ["toString", "constructor", "__proto__", "hasOwnProperty"]) {
      // parsed, so that `__proto__` is a member of the document, as a binding reads it
      const sent = JSON.parse(`{"spec":{"${name}":{"x":1}}}`) as JsonObject;
      expect((await send(tool(), sent)).error, name).toMatchObject({
        code: "INPUT_INVALID",
        reason: "INVALID_VALUE",
        field: `/spec/${name}`,
      });
    }
  });
});

describe("null and a literal false inside a JSON argument", () => {
  test.each<[string, InputSchema, JsonObject]>([
    [
      "zod: a nullable string and a literal false",
      z.object({
        spec: zodJson(z.strictObject({ name: z.string().nullable(), off: z.literal(false) })).meta(
          help,
        ),
      }),
      { name: null, off: false },
    ],
    [
      "Effect Schema: null and a literal false",
      Schema.Struct({
        spec: effectJson(Schema.Struct({ name: Schema.Null, off: Schema.Literal(false) })).annotate(
          help,
        ),
      }),
      { name: null, off: false },
    ],
  ])("are values the handler gets (%s)", async (_name, input, spec) => {
    const seen: unknown[] = [];
    const tool = probe(input, { spec }, seen);
    expect((await send(tool, { spec })).ok).toBe(true);
    expect(seen).toEqual([{ spec }]);
    expect((await send(tool, { spec: { ...spec, off: true } })).error?.["field"]).toBe("/spec/off");
  });
});
