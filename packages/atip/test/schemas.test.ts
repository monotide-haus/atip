import { streamLineProblems } from "../src/validate.ts";
/**
 * The schemas `defineTool` refuses, whatever their library (D51): an argument check its JSON Schema leaves out (before
 * or after a transformation), an argument that is no value type, a default a caller could not send or that changes
 * from one decoding to the next, a domain outside ATIP-0020, a published schema outside the subset of ATIP-0022 7 rule 17,
 * and a shared argument declared two ways. Each refusal names the operation, the argument or schema, and the rule.
 */
import { describe, expect, test } from "bun:test";
import { Effect, Schema, SchemaTransformation } from "effect";
import { z } from "zod";
import {
  defineOperation,
  defineTool,
  fetchHandler,
  toWebHandler,
  forbids,
  type InputSchema,
  type OutputSchema,
  report,
  stream,
} from "../src/index.ts";
import { sharedArgument as effectShared } from "../src/effect.ts";
import type { JsonObject } from "../src/json.ts";
import { sharedArgument as zodShared } from "../src/zod.ts";
import { told } from "./support.ts";

const tool = (
  input: InputSchema,
  output: OutputSchema = { type: "object" },
  schemas: Record<string, OutputSchema & object> = {},
) =>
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
          outputs: [report("ProbeReport", output)],
          ...(Object.keys(schemas).length === 0
            ? {}
            : { schemas: schemas as Record<string, { readonly [key: string]: never }> }),
          examples: [{}],
        },
        () => Effect.succeed({}),
      ),
    ],
  });

describe("Effect Schema arguments", () => {
  test("a pattern without the u flag is refused: Effect publishes no pattern for it", () => {
    expect(() =>
      tool(
        Schema.Struct({
          name: Schema.String.check(Schema.isPattern(/^[a-z]+$/)).annotate({
            description: "A name",
          }),
        }),
      ),
    ).toThrow(
      /probe: argument name: its Effect Schema schema checks the check ".*", which its JSON Schema leaves out/,
    );
  });

  test("a filter without a JSON Schema is refused", () => {
    const even = Schema.makeFilter((value: number) => value % 2 === 0, {
      expected: "an even number",
    });
    expect(() =>
      tool(Schema.Struct({ count: Schema.Int.check(even).annotate({ description: "A count" }) })),
    ).toThrow(
      /argument count: .*checks the check "an even number", which its JSON Schema leaves out; .* make it a validator/,
    );
  });

  test("Schema.optional is refused for Schema.optionalKey: it admits undefined, a union with null in JSON", () => {
    expect(() =>
      tool(
        Schema.Struct({
          group: Schema.optional(Schema.String).annotate({ description: "A group" }),
        }),
      ),
    ).toThrow(/argument group: .* is no argument value type .*Schema\.optionalKey/);
  });

  test("Schema.Number is refused for Schema.Finite: it admits the non-finite numbers", () => {
    expect(() =>
      tool(Schema.Struct({ weight: Schema.Number.annotate({ description: "A weight" }) })),
    ).toThrow(/argument weight: .* is no argument value type .*Schema\.Finite/);
  });

  test("a pattern outside the I-Regexp profile is refused (ATIP-0020 3)", () => {
    expect(() =>
      tool(
        Schema.Struct({
          code: Schema.String.check(Schema.isPattern(/^a.b$/u)).annotate({ description: "A code" }),
        }),
      ),
    ).toThrow(
      /argument code: the pattern \^a\.b\$ \. outside a character class at offset 1 \(ATIP-0020 3\)/,
    );
  });

  test("an argument without a description is refused", () => {
    expect(() => tool(Schema.Struct({ page: Schema.String }))).toThrow(
      /argument page: give it a description/,
    );
  });

  test("a shared argument declared otherwise by one operation is refused", () => {
    const team = effectShared("team", Schema.String.annotate({ description: "The team" }));
    const operation = (id: string, input: InputSchema) =>
      defineOperation(
        {
          operation: id,
          summary: "Run",
          effect: "read",
          input,
          outputs: [report("Report", { type: "object" })],
          examples: [{}],
        },
        () => Effect.succeed({}),
      );
    expect(() =>
      defineTool({
        name: "probe",
        version: "1.0.0",
        level: "L1",
        surface: "v1",
        operations: [
          operation("show", Schema.Struct({ team })),
          operation("list", Schema.Struct({ team: Schema.optionalKey(team) })),
        ],
      }),
    ).toThrow(/list: shared argument team differs from its other uses; .* without sharedArgument/);
  });

  test("defineTool emits the object of an operation that declares its own argument under a shared name, and derives Input from it (ATIP-0019 5.1)", () => {
    const team = effectShared(
      "team",
      Schema.String.annotate({ description: "The team", cli: { short: "t" } }),
    );
    const operation = (
      id: string,
      input: InputSchema,
      examples: ReadonlyArray<Record<string, string>>,
    ) =>
      defineOperation(
        {
          operation: id,
          summary: "Run",
          effect: "read",
          input,
          outputs: [report("Report", { type: "object" })],
          examples,
        },
        () => Effect.succeed({}),
      );
    const own = Schema.optionalKey(
      Schema.String.annotate({ description: "The team to list, any when absent" }),
    );
    const probe = defineTool({
      name: "probe",
      version: "1.0.0",
      level: "L1",
      surface: "v1",
      operations: [
        operation("show", Schema.Struct({ team }), [{ team: "core" }]),
        operation("list", Schema.Struct({ team: own }), [{}]),
      ],
    }).catalog("cli");
    expect(probe.tree["arguments"]).toEqual([
      { name: "team", required: true, help: "The team", cli: { short: "t" } },
    ]);
    expect(probe.operations.get("show")?.document["arguments"]).toEqual(["team"]);
    expect(probe.operations.get("list")?.document["arguments"]).toEqual([
      { name: "team", help: "The team to list, any when absent" },
    ]);
    // the derived `Input` follows the operation's own object: `team` is optional here and required where the shared one is named
    const input = (id: string) => {
      const schemas = probe.operations.get(id)?.schemas["schemas"];
      if (schemas === undefined) throw new Error(`${id}: missing schemas`);
      return (schemas as { Input: { properties: object; required?: ReadonlyArray<string> } }).Input;
    };
    expect(input("list").properties).toMatchObject({
      team: { type: "string", description: "The team to list, any when absent" },
    });
    expect(input("list").required ?? []).not.toContain("team");
    expect(input("show").required).toContain("team");
  });
});

describe("zod arguments", () => {
  test("a .refine() check is refused: its JSON Schema leaves it out", () => {
    expect(() =>
      tool(
        z.object({
          count: z
            .int()
            .refine((value) => value % 2 === 0)
            .describe("A count"),
        }),
      ),
    ).toThrow(
      /probe: argument count: its zod schema checks a \.refine\(\) check, which its JSON Schema leaves out/,
    );
  });

  test("a pattern outside the I-Regexp profile is refused (ATIP-0020 3), as for Effect Schema", () => {
    expect(() => tool(z.object({ code: z.string().regex(/^a|b$/u).describe("A code") }))).toThrow(
      /argument code: the pattern \^a\|b\$ \| outside parentheses .* \(ATIP-0020 3\)/,
    );
  });

  test("a restriction of a repeatable argument's list is refused (ATIP-0020 2)", () => {
    expect(() => tool(z.object({ tag: z.array(z.string()).max(3).describe("A tag") }))).toThrow(
      /argument tag: maxItems restricts the list of a repeatable argument, which no domain states \(ATIP-0020 2\)/,
    );
  });

  test("a part of a template literal is not sent on its own, so an undefined part defines", () => {
    const code = z
      .templateLiteral(["a", z.literal("b").or(z.undefined())])
      .optional()
      .describe("A code");
    expect(() => tool(z.object({ code }))).not.toThrow();
  });

  test("a flag on a part of a template literal is refused", () => {
    const code = z
      .templateLiteral(["a", z.string().regex(/^b$/i)])
      .optional()
      .describe("A code");
    expect(() => tool(z.object({ code }))).toThrow(/argument code: .* has the flag i/);
  });

  test("a shared argument declared otherwise is refused", () => {
    const team = zodShared("team", z.string().describe("The team"));
    const operation = (id: string, input: InputSchema) =>
      defineOperation(
        {
          operation: id,
          summary: "Run",
          effect: "read",
          input,
          outputs: [report("Report", { type: "object" })],
          examples: [{}],
        },
        () => Effect.succeed({}),
      );
    expect(() =>
      defineTool({
        name: "probe",
        version: "1.0.0",
        level: "L1",
        surface: "v1",
        operations: [
          operation("show", z.object({ team })),
          operation("list", z.object({ team: team.optional() })),
        ],
      }),
    ).toThrow(/list: shared argument team differs from its other uses/);
  });
});

describe("checks around a transformation", () => {
  test("zod: a .refine() before a .transform() is refused", () => {
    const name = z
      .string()
      .refine((value) => value.length % 2 === 0)
      .transform((value) => value.trim())
      .describe("A name");
    expect(() => tool(z.object({ name }))).toThrow(
      /argument name: its zod schema checks a \.refine\(\) check, which its JSON Schema leaves out/,
    );
  });

  test("zod: a check on the out side of a .pipe() is refused", () => {
    const count = z.string().transform(Number).pipe(z.number().min(1)).describe("A count");
    expect(() => tool(z.object({ count }))).toThrow(
      /argument count: its zod schema checks a \w+ check after a \.transform\(\) or \.pipe\(\)/,
    );
  });

  test("Effect Schema: a check on the decoded side of a transformation is refused", () => {
    const count = Schema.NumberFromString.check(Schema.isGreaterThan(0)).annotate({
      description: "A count",
    });
    expect(() => tool(Schema.Struct({ count }))).toThrow(
      /argument count: its Effect Schema schema checks the check ".*" on the decoded side of a transformation/,
    );
  });

  test("Effect Schema: a filter without a JSON Schema on the encoded side is refused", () => {
    const even = Schema.makeFilter((value: string) => value.length % 2 === 0, {
      expected: "an even length",
    });
    const count = Schema.String.check(even)
      .pipe(Schema.decodeTo(Schema.Number, SchemaTransformation.numberFromString))
      .annotate({ description: "A count" });
    expect(() => tool(Schema.Struct({ count }))).toThrow(
      /argument count: .*checks the check "an even length", which its JSON Schema leaves out/,
    );
  });

  test("Effect Schema: a transformation without checks publishes its wire type", () => {
    const count = Schema.optionalKey(Schema.NumberFromString).annotate({ description: "A count" });
    expect(() => tool(Schema.Struct({ count }))).not.toThrow();
  });
});

describe("defaults", () => {
  test("zod: a default transformed off the wire type is refused", () => {
    const count = z.string().default("42").transform(Number).describe("A count");
    expect(() => tool(z.object({ count }))).toThrow(
      /argument count: its default 42 must be a string; a default is a value a caller could send, so declare it on the wire type/,
    );
  });

  test("zod: a default that is no JSON value is refused", () => {
    const since = z
      .string()
      .default("2024-01-01")
      .transform((value) => new Date(value))
      .describe("Since");
    expect(() => tool(z.object({ since }))).toThrow(
      /argument since: its default .* is no JSON value; .*defaultNote/,
    );
  });

  test("zod: a default outside the argument's domain is refused", () => {
    expect(() => tool(z.object({ limit: z.int().min(1).default(0).describe("At most") }))).toThrow(
      /argument limit: its default 0 must be/,
    );
  });

  test("Effect Schema: a default decoded off the wire type is refused", () => {
    const count = Schema.NumberFromString.pipe(
      Schema.withDecodingDefaultKey(Effect.succeed("42")),
    ).annotate({ description: "A count" });
    expect(() => tool(Schema.Struct({ count }))).toThrow(
      /argument count: its default 42 must be a string; .*declare it on the wire type/,
    );
  });

  test("zod: a default computed at each decoding is refused", () => {
    const token = z
      .string()
      .default(() => crypto.randomUUID())
      .describe("A token");
    expect(() => tool(z.object({ token }))).toThrow(
      /argument token: its default differs from one decoding to the next; .*optional .*defaultNote/,
    );
  });

  test("Effect Schema: a default computed at each decoding is refused", () => {
    const token = Schema.String.pipe(
      Schema.withDecodingDefaultKey(Effect.sync(() => crypto.randomUUID())),
    ).annotate({
      description: "A token",
    });
    expect(() => tool(Schema.Struct({ token }))).toThrow(
      /argument token: its default differs from one decoding to the next/,
    );
  });
});

describe("published schemas (ATIP-0022 7 rule 17)", () => {
  const input = Schema.Struct({});

  test("an output JSON Schema with if/then is refused", () => {
    const schemaWithIfThen = JSON.parse(
      '{"type":"object","if":{"required":["a"]},"then":{"required":["b"]}}',
    ) as JsonObject;
    expect(() => tool(input, schemaWithIfThen)).toThrow(
      /probe: output schema ProbeReport: its JSON Schema uses if, outside the subset a catalog publishes \(ATIP-0022 7 rule 17\)/,
    );
  });

  test("a named schema with unevaluatedProperties is refused", () => {
    expect(() =>
      tool(
        input,
        { $ref: "#/schemas/Row" },
        { Row: { type: "object", unevaluatedProperties: false } },
      ),
    ).toThrow(/probe: schema Row: its JSON Schema uses unevaluatedProperties/);
  });

  test("an Effect Schema output keeps to the subset", () => {
    expect(() =>
      tool(
        input,
        Schema.Struct({
          total: Schema.Int,
          rows: Schema.Array(Schema.Struct({ id: Schema.String })),
        }),
      ),
    ).not.toThrow();
  });
});

describe("stream event.id (ATIP-0045 1.1, ATIP-0050 1.1)", () => {
  test("accepts valid single-line event.id and rejects empty or control characters", () => {
    expect(streamLineProblems({ type: "event", id: "evt-42", data: { n: 1 } })).toEqual([]);
    expect(streamLineProblems({ type: "event", data: { n: 1 } })).toEqual([]);
    expect(streamLineProblems({ type: "event", id: "", data: { n: 1 } }).length).toBeGreaterThan(0);
    expect(
      streamLineProblems({ type: "event", id: "bad\nid", data: { n: 1 } }).length,
    ).toBeGreaterThan(0);
    expect(
      streamLineProblems({ type: "event", id: "bad\rid", data: { n: 1 } }).length,
    ).toBeGreaterThan(0);
    expect(
      streamLineProblems({ type: "event", id: "bad\0id", data: { n: 1 } }).length,
    ).toBeGreaterThan(0);
  });

  test("context.emit rejects invalid event.id and index re-exports forbids", async () => {
    expect(typeof forbids).toBe("function");
    let badId = "";
    const streamTool = defineTool({
      name: "probe",
      version: "1.0.0",
      level: "L1",
      surface: "v1",
      operations: [
        defineOperation(
          {
            operation: "tail",
            summary: "Stream events",
            effect: "read",
            input: z.strictObject({}),
            examples: [{}],
            outputs: [
              stream(
                "TailEnd",
                {
                  type: "object",
                  properties: { done: { type: "boolean" } },
                  required: ["done"],
                },
                "TailEvent",
                {
                  type: "object",
                  properties: { n: { type: "integer" } },
                  required: ["n"],
                },
              ),
            ],
          },
          ({ call }) => Effect.as(call.emit({ n: 1 }, { id: badId }), { done: true }),
        ),
      ],
    });
    const defects: unknown[] = [];
    const handler = toWebHandler(
      fetchHandler(streamTool, {
        observe: told((event) => {
          if (event.error !== undefined) defects.push(event.error);
        }),
      }),
    );
    for (const candidate of ["", "bad\nid", "bad\rid", "bad\0id"]) {
      badId = candidate;
      defects.length = 0;
      const response = await handler(
        new Request("https://probe.example/v1/tail", { method: "GET" }),
      );
      let readError: unknown;
      try {
        await response.text();
      } catch (thrown) {
        readError = thrown;
      }
      expect(readError !== undefined || defects.length > 0).toBe(true);
    }
  });
});
