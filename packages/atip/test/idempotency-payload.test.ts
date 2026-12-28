/**
 * What an idempotency key is bound to (ATIP-0043 1 step 1): the document as sent on any binding, with the schema defaults
 * filled and `idempotencyKey` left out, never the decoded values. A key stored by 0.6.0, which bound the decoded values,
 * matches byte for byte for plain arguments.
 */
import { describe, expect, test } from "bun:test";
import { Effect, Schema, SchemaTransformation } from "effect";
import { z } from "zod";
import {
  defineOperation,
  defineTool,
  fetchHandler,
  toWebHandler,
  type IdempotencyStore,
  type InputSchema,
  type JsonObject,
  mcpHandler,
  memoryIdempotencyStore,
  report,
  runCli,
  type Tool,
} from "../src/index.ts";
import * as effect from "../src/effect.ts";
import * as zod from "../src/zod.ts";
import { told } from "./support.ts";

const BINDINGS = ["cli", "http", "mcp"] as const;
type Binding = (typeof BINDINGS)[number];
const LIBRARIES = ["zod", "effect"] as const;
type Library = (typeof LIBRARIES)[number];

/** A tool whose replay-safe `put` takes `input`; `rows` holds the fingerprints it reserved, `entered` counts its runs. */
const putting = (input: InputSchema, store: IdempotencyStore = memoryIdempotencyStore()) => {
  const rows: Array<string> = [];
  const entered = { count: 0 };
  const tool = defineTool({
    name: "p",
    version: "1.0.0",
    level: "L1",
    surface: "v1",
    idempotency: {
      ...store,
      reserve: (scope, fingerprint) => {
        rows.push(fingerprint);
        return store.reserve(scope, fingerprint);
      },
    },
    operations: [
      defineOperation(
        {
          operation: "put",
          summary: "Put an item",
          effect: "write",
          idempotency: "replay-safe",
          input,
          outputs: [
            report("Put", z.object({ id: z.string(), t: z.string() }), {
              fields: { records: "", keep: [], paths: ["id", "t"] },
            }),
          ],
          examples: [EXAMPLES.get(input) ?? {}],
        },
        () =>
          Effect.sync(() => {
            entered.count += 1;
            return { id: "1", t: "t" };
          }),
      ),
    ],
  });
  return { tool, rows, entered };
};

/** The envelope of `doc` under the key `k` over `binding`. */
const send = async (tool: Tool, binding: Binding, doc: JsonObject): Promise<JsonObject> => {
  const { fields, ...rest } = doc;
  if (binding === "http") {
    const query = fields === undefined ? "" : `?fields=${(fields as Array<string>).join(",")}`;
    const response = await toWebHandler(fetchHandler(tool))(
      new Request(`https://p.example/v1/put${query}`, {
        method: "POST",
        headers: { "content-type": "application/json", "idempotency-key": '"k"' },
        body: JSON.stringify(rest),
      }),
    );
    return (await response.json()) as JsonObject;
  }
  if (binding === "mcp") {
    const reply = await Effect.runPromise(
      mcpHandler(tool).handle({
        jsonrpc: "2.0",
        id: 1,
        method: "tools/call",
        params: {
          name: "write",
          arguments: { operation: "put", arguments: { ...doc, idempotencyKey: "k" } },
          _meta: {
            "io.modelcontextprotocol/protocolVersion": "2026-07-28",
            "io.modelcontextprotocol/clientCapabilities": {},
          },
        },
      }),
    );
    return ((reply as JsonObject)["result"] as JsonObject)["structuredContent"] as JsonObject;
  }
  let out = "";
  await Effect.runPromise(
    runCli(
      tool,
      [
        "put",
        "--input",
        JSON.stringify({ ...rest, idempotencyKey: "k" }),
        ...(fields === undefined ? [] : ["--fields", (fields as Array<string>).join(",")]),
        "--json",
      ],
      {
        env: {},
        stdinIsTty: true,
        readStdin: Effect.sync(() => new Uint8Array()),
        readFile: () => Effect.succeed(new Uint8Array()),
        stdout: told((chunk) => {
          out += String(chunk);
        }),
        stderr: () => Effect.void,
      },
    ),
  );
  return JSON.parse(out) as JsonObject;
};

/** `ok`, or the error code. */
const outcome = (envelope: JsonObject): unknown =>
  envelope["ok"] === true ? "ok" : (envelope["error"] as JsonObject)["code"];

/** The outcomes of `first` then `second` under one key, and how often the handler ran. */
const twice = async (
  input: InputSchema,
  first: JsonObject,
  second: JsonObject,
  bindings: readonly [Binding, Binding] = ["mcp", "mcp"],
) => {
  const { tool, entered } = putting(input);
  const one = outcome(await send(tool, bindings[0], first));
  const two = outcome(await send(tool, bindings[1], second));
  return [one, two, entered.count];
};

const REPLAY = ["ok", "ok", 1];
const CONFLICT = ["ok", "IDEMPOTENCY_KEY_CONFLICT", 1];

const d = { description: "d" };
const EXAMPLES = new Map<InputSchema, JsonObject>();
/** The two libraries' forms of one input, each with `example` as its operation's example. */
const inputs = (
  example: JsonObject,
  zodInput: InputSchema,
  effectInput: InputSchema,
): Record<Library, InputSchema> => {
  EXAMPLES.set(zodInput, example);
  EXAMPLES.set(effectInput, example);
  return { zod: zodInput, effect: effectInput };
};

const key = zod.reserved.idempotencyKey;
const effectKey = effect.reserved.idempotencyKey;
const count = { ...d, cli: { count: true } };
/** An Effect member that is `value` when absent. */
const absentAs = <S extends Schema.Top>(schema: S, value: S["Encoded"]) =>
  schema.pipe(Schema.withDecodingDefaultKey(Effect.succeed(value))).annotate(d);
const Counted = Schema.Int.check(Schema.isGreaterThanOrEqualTo(0));

const plain = inputs(
  { a: "s" },
  z.object({
    a: z.string().meta(d),
    n: z.int().optional().meta(d),
    x: z.number().optional().meta(d),
    e: z.enum(["p", "q"]).optional().meta(d),
    l: z.array(z.string()).optional().meta(d),
    j: zod.jsonArgument({ type: "object" }).optional().meta(d),
    idempotencyKey: key,
  }),
  Schema.Struct({
    a: Schema.String.annotate(d),
    n: Schema.optionalKey(Schema.Int).annotate(d),
    x: Schema.optionalKey(Schema.Finite).annotate(d),
    e: Schema.optionalKey(Schema.Literals(["p", "q"])).annotate(d),
    l: Schema.optionalKey(Schema.Array(Schema.String)).annotate(d),
    j: Schema.optionalKey(effect.jsonArgument({ type: "object" })).annotate(d),
    idempotencyKey: effectKey,
  }),
);

const defaults = inputs(
  {},
  z.object({
    a: z.string().default("dd").meta(d),
    n: z.int().default(5).meta(d),
    l: z.array(z.string()).default(["z"]).meta(d),
    b: z.boolean().default(false).meta(d),
    v: z.int().min(0).default(0).meta(count),
    idempotencyKey: key,
  }),
  Schema.Struct({
    a: absentAs(Schema.String, "dd"),
    n: absentAs(Schema.Int, 5),
    l: absentAs(Schema.Array(Schema.String), ["z"]),
    b: absentAs(Schema.Boolean, false),
    v: absentAs(Counted, 0).annotate(count),
    idempotencyKey: effectKey,
  }),
);

/** Arguments that have no schema default, and `z`, a list that has one. */
const empties = inputs(
  {},
  z.object({
    b: z.boolean().optional().meta(d),
    v: z.int().min(0).optional().meta(count),
    l: z.array(z.string()).optional().meta(d),
    z: z.array(z.string()).default(["z"]).meta(d),
    idempotencyKey: key,
  }),
  Schema.Struct({
    b: Schema.optionalKey(Schema.Boolean).annotate(d),
    v: Schema.optionalKey(Counted).annotate(count),
    l: Schema.optionalKey(Schema.Array(Schema.String)).annotate(d),
    z: absentAs(Schema.Array(Schema.String), ["z"]),
    idempotencyKey: effectKey,
  }),
);

const bang = Schema.String.pipe(
  Schema.decodeTo(
    Schema.String,
    SchemaTransformation.transform({
      decode: (text: string) => `${text}!`,
      encode: (text: string) => text.slice(0, -1),
    }),
  ),
);
const transformedDefault = inputs(
  {},
  z.object({
    x: z
      .string()
      .default("a")
      .transform((text) => `${text}!`)
      .meta(d),
    idempotencyKey: key,
  }),
  Schema.Struct({ x: absentAs(bang, "a"), idempotencyKey: effectKey }),
);

const dated = inputs(
  { at: "2026-01-01" },
  z.object({
    at: z
      .string()
      .transform((text) => new Date(text))
      .meta(d),
    idempotencyKey: key,
  }),
  Schema.Struct({ at: Schema.DateFromString.annotate(d), idempotencyKey: effectKey }),
);

const setted = inputs(
  { s: ["x"] },
  z.object({
    s: z
      .array(z.string())
      .transform((list) => new Set(list))
      .meta(d),
    idempotencyKey: key,
  }),
  Schema.Struct({
    s: Schema.Array(Schema.String)
      .pipe(
        Schema.decodeTo(
          Schema.instanceOf(Set),
          SchemaTransformation.transform({
            decode: (list: ReadonlyArray<string>) => new Set<unknown>(list),
            encode: (set: Set<unknown>) => [...set] as ReadonlyArray<string>,
          }),
        ),
      )
      .annotate(d),
    idempotencyKey: effectKey,
  }),
);

const big = inputs(
  { n: "1" },
  z.object({
    n: z
      .string()
      .transform((text) => BigInt(text))
      .meta(d),
    idempotencyKey: key,
  }),
  Schema.Struct({
    n: Schema.String.pipe(
      Schema.decodeTo(
        Schema.BigInt,
        SchemaTransformation.transform({
          decode: (text: string) => BigInt(text),
          encode: (value: bigint) => String(value),
        }),
      ),
    ).annotate(d),
    idempotencyKey: effectKey,
  }),
);

describe("the fingerprint of plain arguments is the one 0.6.0 stored", () => {
  const sent: ReadonlyArray<readonly [string, Record<Library, InputSchema>, JsonObject, string]> = [
    [
      "strings, numbers, lists and JSON",
      plain,
      { a: "s", n: 3, x: 1.5, e: "p", l: ["b", "a"], j: { b: 1, a: [null, { z: 1, y: 2 }] } },
      '{"a":"s","e":"p","j":{"a":[null,{"y":2,"z":1}],"b":1},"l":["b","a"],"n":3,"x":1.5}',
    ],
    [
      "absent arguments with plain defaults, a false and a 0 among them",
      defaults,
      {},
      '{"a":"dd","b":false,"l":["z"],"n":5,"v":0}',
    ],
    [
      "a default sent as a value",
      defaults,
      { a: "dd", n: 6 },
      '{"a":"dd","b":false,"l":["z"],"n":6,"v":0}',
    ],
    [
      "a given false, 0 and empty list",
      empties,
      { b: false, v: 0, l: [] },
      '{"b":false,"l":[],"v":0,"z":["z"]}',
    ],
  ];
  for (const library of LIBRARIES)
    for (const [name, input, doc, fingerprint] of sent)
      test(`${library}: ${name}, the same on CLI, HTTP and MCP`, async () => {
        const { tool, rows, entered } = putting(input[library]);
        for (const binding of BINDINGS) expect(outcome(await send(tool, binding, doc))).toBe("ok");
        expect(rows).toEqual([fingerprint, fingerprint, fingerprint]);
        expect(entered.count).toBe(1);
      });
});

const worded = inputs(
  { a: "s" },
  z.object({
    a: z.string().meta({ ...d, cli: { position: 0 } }),
    n: z.int().optional().meta(d),
    b: z.boolean().optional().meta(d),
    x: z
      .number()
      .optional()
      .meta({ ...d, cli: { env: "PUT_X" } }),
    idempotencyKey: key,
  }),
  Schema.Struct({
    a: Schema.String.annotate({ ...d, cli: { position: 0 } }),
    n: Schema.optionalKey(Schema.Int).annotate(d),
    b: Schema.optionalKey(Schema.Boolean).annotate(d),
    x: Schema.optionalKey(Schema.Finite).annotate({ ...d, cli: { env: "PUT_X" } }),
    idempotencyKey: effectKey,
  }),
);

describe("a document from an operand, flags and an environment variable", () => {
  for (const library of LIBRARIES)
    test(`${library}: is bound as the same document from HTTP and MCP`, async () => {
      const { tool, rows, entered } = putting(worded[library]);
      await Effect.runPromise(
        runCli(tool, ["put", "s", "--n", "3", "--b", "--idempotency-key", "k", "--json"], {
          env: { PUT_X: "1.50" },
          stdinIsTty: true,
          readStdin: Effect.sync(() => new Uint8Array()),
          readFile: () => Effect.succeed(new Uint8Array()),
          stdout: () => Effect.void,
          stderr: () => Effect.void,
        }),
      );
      const doc = { a: "s", n: 3, b: true, x: 1.5 };
      for (const binding of ["http", "mcp"] as const)
        expect(outcome(await send(tool, binding, doc))).toBe("ok");
      const fingerprint = '{"a":"s","b":true,"n":3,"x":1.5}';
      expect(rows).toEqual([fingerprint, fingerprint, fingerprint]);
      expect(entered.count).toBe(1);
    });
});

describe("another document under the same key is refused, and the handler ran once", () => {
  const cases: ReadonlyArray<
    readonly [string, Record<Library, InputSchema>, JsonObject, JsonObject]
  > = [
    ["another date", dated, { at: "2026-01-01" }, { at: "2030-01-01" }],
    ["another set", setted, { s: ["x"] }, { s: ["y"] }],
    ["another bigint", big, { n: "1" }, { n: "2" }],
    ["other fields", plain, { a: "s", fields: ["id"] }, { a: "s", fields: ["t"] }],
    ["no fields after some", plain, { a: "s", fields: ["id"] }, { a: "s" }],
  ];
  for (const library of LIBRARIES)
    for (const [name, input, first, second] of cases)
      test(`${library}: ${name}; the first one replays`, async () => {
        expect(await twice(input[library], first, second)).toEqual(CONFLICT);
        expect(await twice(input[library], first, first, ["http", "cli"])).toEqual(REPLAY);
      });
});

describe("a transformed default is not filled", () => {
  for (const library of LIBRARIES)
    test(`${library}: the same document replays; {} and the decoded default sent as a value conflict`, async () => {
      const input = transformedDefault[library];
      expect(await twice(input, {}, {})).toEqual(REPLAY);
      expect(await twice(input, { x: "a!" }, { x: "a!" })).toEqual(REPLAY);
      expect(await twice(input, {}, { x: "a!" })).toEqual(CONFLICT);
      expect(await twice(input, { x: "a!" }, {})).toEqual(CONFLICT);
    });
});

describe("an omitted argument and an empty one (ATIP-0019 1.1)", () => {
  const same: ReadonlyArray<readonly [JsonObject, JsonObject]> = [
    [{}, { b: false }],
    [{}, { v: 0 }],
    [{}, { l: [] }],
    [{ b: false, v: 0 }, { l: [] }],
  ];
  for (const library of LIBRARIES)
    for (const binding of BINDINGS) {
      test(`${library} on ${binding}: without a schema default they are one request, in either order`, async () => {
        for (const [one, two] of same) {
          expect(await twice(empties[library], one, two, [binding, binding])).toEqual(REPLAY);
          expect(await twice(empties[library], two, one, [binding, binding])).toEqual(REPLAY);
        }
      });

      test(`${library} on ${binding}: true, 1, a list, and [] against a schema default, are other requests`, async () => {
        for (const other of [{ b: true }, { v: 1 }, { l: ["x"] }, { z: [] }]) {
          expect(await twice(empties[library], {}, other, [binding, binding])).toEqual(CONFLICT);
        }
      });
    }

  test("an empty list that decodes to another value is not the omitted one", async () => {
    const input = z.object({
      l: z
        .array(z.string())
        .transform((list) => new Set(list))
        .optional()
        .meta(d),
      idempotencyKey: key,
    });
    expect(await twice(input, {}, { l: [] })).toEqual(CONFLICT);
  });
});

describe("a key stored by 0.6.0", () => {
  /** A store that holds `fingerprint`, settled, under the first scope asked for. */
  const upgraded = (fingerprint: string): IdempotencyStore => {
    const kept = memoryIdempotencyStore();
    let seeded = false;
    return {
      ...kept,
      reserve: Effect.fnUntraced(function* (scope, next) {
        if (!seeded) {
          seeded = true;
          yield* kept.reserve(scope, fingerprint);
          yield* kept.settle(scope, { ok: true, data: { id: "0.6.0" }, meta: {} });
        }
        return yield* kept.reserve(scope, next);
      }),
    };
  };
  const repeat = async (input: InputSchema, stored: string, doc: JsonObject) => {
    const { tool, entered } = putting(input, upgraded(stored));
    const answered = await send(tool, "mcp", doc);
    return [answered["ok"] === true ? answered["data"] : outcome(answered), entered.count];
  };
  const REPLAYED = [{ id: "0.6.0" }, 0];
  const REFUSED = ["IDEMPOTENCY_KEY_CONFLICT", 0];

  for (const library of LIBRARIES) {
    test(`${library}: replays for plain arguments, an empty value spelled either way`, async () => {
      expect(await repeat(plain[library], '{"a":"s","n":3}', { n: 3, a: "s" })).toEqual(REPLAYED);
      expect(await repeat(empties[library], '{"z":["z"]}', { b: false })).toEqual(REPLAYED);
      expect(await repeat(empties[library], '{"b":false,"z":["z"]}', {})).toEqual(REPLAYED);
      expect(await repeat(empties[library], '{"l":[],"v":0,"z":["z"]}', {})).toEqual(REPLAYED);
    });

    test(`${library}: is refused for a date and for a transformed default`, async () => {
      expect(await repeat(dated[library], '{"at":{}}', { at: "2026-01-01" })).toEqual(REFUSED);
      expect(await repeat(transformedDefault[library], '{"x":"a!"}', {})).toEqual(REFUSED);
      // the decoded default sent as a value reads like the stored text and is another payload
      expect(await repeat(transformedDefault[library], '{"x":"a!"}', { x: "a!" })).toEqual(REFUSED);
    });
  }
});
