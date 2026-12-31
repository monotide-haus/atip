/**
 * The decoders `decoderSource` prints (brief F2 to F4 and F7), loaded as an app loads the file and asked for their
 * verdict: what passes and what does not, by member; what a client with them answers; and the reference tool's own
 * answers. That the file type-checks is in types.test.ts.
 */
import { beforeAll, describe, expect, test } from "bun:test";
import { readdirSync, readFileSync } from "node:fs";
import { mkdtemp, rm, writeFile } from "node:fs/promises";
import { tmpdir } from "node:os";
import { join } from "node:path";
import type { ClientOptions, Decode } from "../../src/client/index.ts";
import { clientSource, decoderSource, type SavedCatalog } from "../../src/generate/index.ts";
import type { Json, JsonObject } from "../../src/json.ts";
import { catalogOf, EFFECT, loadDecoders, readAcme } from "./support.ts";

const ref = (name: string): JsonObject => ({ $ref: `#/components/schemas/${name}` });
const object = (properties: JsonObject, required = Object.keys(properties)): JsonObject => ({
  type: "object",
  required,
  properties,
  additionalProperties: false,
});
const text = { type: "string" };
const integer = { type: "integer" };
const circle = ref("shapes.read.Circle");
const square = ref("shapes.read.Square");

const BOARDS = catalogOf(
  { "shapes.read": { data: ref("shapes.read.Board") } },
  {
    "shapes.read.Circle": object({
      kind: { type: "string", const: "circle" },
      radius: { type: "number" },
    }),
    "shapes.read.Square": object({ kind: { const: "square" }, side: integer }),
    // as zod and Effect publish a union: `anyOf`, unmarked
    "shapes.read.Figure": { anyOf: [circle, square] },
    // as a derived document marks one
    "shapes.read.Marked": {
      oneOf: [
        circle,
        square,
        {
          title: "Unknown",
          type: "object",
          required: ["kind"],
          properties: { kind: text },
          additionalProperties: true,
        },
      ],
      discriminator: { propertyName: "kind" },
    },
    // one arm does not require the member
    "shapes.read.Output": {
      oneOf: [
        object({ kind: { const: "stream" }, url: text }),
        object({ kind: { enum: ["report"] }, title: text }, ["title"]),
      ],
    },
    "shapes.read.Node": object(
      { name: text, children: { type: "array", items: ref("shapes.read.Node") } },
      ["name"],
    ),
    "shapes.read.Board": object({
      figure: ref("shapes.read.Figure"),
      marked: ref("shapes.read.Marked"),
      output: ref("shapes.read.Output"),
      count: { type: "integer", minimum: 0, maximum: 10 },
      when: { type: "string", format: "date" },
      color: { type: "string", enum: ["red"] },
      owner: { anyOf: [object({ name: text }), { type: "null" }] },
      shape: { anyOf: [circle, square, { type: "null" }] },
      either: { anyOf: [object({ a: text }), object({ b: text })] },
      // a tool's own arm of that name, in a union no member selects
      titled: { anyOf: [object({ a: text }), { title: "Unknown", ...object({ why: text }) }] },
      open: { type: "object" },
      counts: { type: "object", additionalProperties: integer },
      tagged: {
        type: "object",
        required: ["id"],
        properties: { id: text },
        additionalProperties: integer,
      },
      labels: {
        type: "object",
        properties: { "x-id": text },
        patternProperties: { "^x-": integer },
        additionalProperties: text,
      },
      pair: { type: "array", prefixItems: [text, integer], items: false, minItems: 2 },
      code: { type: "string", allOf: [{ pattern: "^a+" }, { pattern: "b$" }] },
      tree: ref("shapes.read.Node"),
    }),
  },
);

const FIGURE = { kind: "circle", radius: 1 };
const GOOD = {
  figure: FIGURE,
  marked: { kind: "square", side: 2 },
  output: { kind: "stream", url: "u" },
  count: 3,
  when: "2026-01-01",
  color: "red",
  owner: { name: "Ada" },
  shape: null,
  either: { a: "x" },
  open: {},
  counts: { a: 1 },
  tagged: { id: "x", n: 2 },
  titled: { why: "x" },
  labels: { "x-id": "a", "x-n": 1, note: "b" },
  pair: ["a", 1],
  code: "ab",
  tree: { name: "root", children: [{ name: "leaf" }] },
};

type Change = Readonly<Record<string, unknown>>;

const PASSES: ReadonlyArray<readonly [what: string, change: Change]> = [
  ["what it declares", {}],
  [
    "members it does not declare, at every depth",
    {
      added: true,
      figure: { ...FIGURE, added: { deep: 1 } },
      owner: { name: "Ada", added: 1 },
      tree: { name: "root", added: 1, children: [{ name: "leaf", added: [1] }] },
    },
  ],
  ["a value outside an enum", { color: "blue" }],
  ["an integer past 2^53", { count: 2 ** 60 }],
  ["a number out of its bounds", { count: -5 }],
  ["a string that breaks its format or pattern", { when: "soon", code: "zzz" }],
  [
    "an unknown kind, in anyOf and in oneOf",
    {
      figure: { kind: "hexagon" },
      marked: { kind: "hexagon" },
      output: { kind: "poll" },
      shape: { kind: "hexagon" },
    },
  ],
  ["the arm that does not require the member", { output: { title: "t" } }],
  ["that arm with the member", { output: { kind: "report", title: "t" } }],
  ["more than a closed tuple holds", { pair: ["a", 1, true] }],
  ["the other arm of a union without a selector", { either: { b: "x" } }],
  ["a known arm of a nullable union", { shape: { kind: "square", side: 1 } }],
];

const absent = "expected a value, found none";
const FAILS: ReadonlyArray<readonly [change: Change, member: string, message: string]> = [
  [{ figure: { kind: "circle" } }, "/figure/radius", absent],
  // a known kind passes neither as another arm nor as an unknown one
  [{ figure: { kind: "circle", side: 1 } }, "/figure/radius", absent],
  [{ marked: { kind: "square", radius: 1 } }, "/marked/side", absent],
  [{ figure: { kind: 5 } }, "/figure/kind", "expected string, found number"],
  [{ figure: {} }, "/figure/kind", "expected string, found none"],
  [{ figure: "circle" }, "/figure", "expected object, found string"],
  [{ figure: [] }, "/figure", "expected object, found array"],
  [{ output: { kind: "stream" } }, "/output/url", absent],
  [{ output: {} }, "/output/title", absent],
  [{ count: 1.5 }, "/count", "expected integer, found a number with a fraction"],
  [{ count: "3" }, "/count", "expected integer, found string"],
  [{ color: 1 }, "/color", "expected string, found number"],
  [{ when: null }, "/when", "expected string, found null"],
  [{ owner: { name: 1 } }, "/owner/name", "expected string, found number"],
  [{ owner: "Ada" }, "/owner", "expected null or object, found string"],
  [{ shape: { kind: "square" } }, "/shape/side", absent],
  [{ either: { c: 1 } }, "/either", "no arm of the union takes this object"],
  [{ open: "x" }, "/open", "expected object, found string"],
  [{ counts: { "a/b~": "1" } }, "/counts/a~1b~0", "expected integer, found string"],
  [{ tagged: { id: "x", n: "2" } }, "/tagged/n", "expected integer, found string"],
  [{ labels: { "x-n": "1" } }, "/labels/x-n", "expected integer, found string"],
  [{ labels: { "x-id": 1 } }, "/labels/x-id", "expected string, found number"],
  [{ labels: { note: 1 } }, "/labels/note", "expected string, found number"],
  [{ pair: ["a"] }, "/pair/1", absent],
  [{ code: 1 }, "/code", "expected string, found number"],
  [
    { tree: { name: "root", children: [{ name: 1 }] } },
    "/tree/children/0/name",
    "expected string, found number",
  ],
];

let decode: Decode;
beforeAll(async () => {
  decode = await loadDecoders(decoderSource(BOARDS));
});
const verdict = (value: unknown) => decode("shapes.read", "data", value);

describe("F3: what passes", () => {
  test.each(PASSES)("%s", (_, change) => {
    expect(verdict({ ...GOOD, ...change })).toBeUndefined();
  });
});

describe("F4: the first mismatch", () => {
  test.each(FAILS)("%j is wrong at %s", (change, member, message) => {
    expect(verdict({ ...GOOD, ...change })).toEqual({ member, message });
  });

  test("a required member that is left out, and a value that is no object at all", () => {
    const { figure: _, ...rest } = GOOD;
    expect(verdict(rest)).toEqual({ member: "/figure", message: absent });
    expect(verdict("GOOD")).toEqual({ member: "", message: "expected object, found string" });
  });

  test("the message never holds the value", () => {
    const wrong = verdict({ ...GOOD, figure: { kind: "circle", radius: "hunter2" } });
    expect(wrong?.member).toBe("/figure/radius");
    expect(JSON.stringify(wrong)).not.toContain("hunter2");
  });

  test("an operation, or a part of one, that the decoders do not know", () => {
    for (const wrong of [decode("shapes.find", "data", GOOD), decode("shapes.read", "event", GOOD)])
      expect(wrong).toMatchObject({ member: "" });
  });
});

const META = {
  contract: "atip/2",
  contractVersion: "2.0",
  schemaVersion: "1.0",
  tool: "shapes",
  toolVersion: "1.0.0",
};

test("F3, F4: a client with the decoders answers what was sent, or malformed with the pointer", async () => {
  const folder = await mkdtemp(join(tmpdir(), "atip-checked-client-"));
  try {
    const path = join(folder, "client.ts");
    const runtime = JSON.stringify(join(import.meta.dir, "../../src/client/index.ts"));
    await writeFile(path, clientSource(BOARDS).replaceAll('"@monotide/atip/client"', runtime));
    // dynamic: the module is the file written above
    const { createClient } = (await import(path)) as {
      createClient: (options: ClientOptions) => { shapes: { read(): Promise<unknown> } };
    };
    let data: unknown;
    const client = createClient({
      baseUrl: "https://shapes.test",
      decode,
      fetch: async () => ({
        status: 200,
        text: async () => JSON.stringify({ ok: true, data, meta: META }),
      }),
    });
    for (const [, change] of PASSES) {
      data = { ...GOOD, ...change };
      expect(await client.shapes.read()).toEqual({ ok: true, data, meta: META });
    }
    data = { ...GOOD, owner: { name: 7 } };
    expect(await client.shapes.read()).toEqual({
      ok: false,
      error: {
        code: "malformed",
        operation: "shapes.read",
        member: "/data/owner/name",
        message: "expected string, found number",
        refused: false,
        retryable: false,
      },
      meta: META,
    });
  } finally {
    await rm(folder, { recursive: true, force: true });
  }
});

/** Effect as the decoders take it, counting each schema and decoder that is made. */
const COUNTING = `
import * as effect from ${JSON.stringify(EFFECT)};
export let built = 0;
const counting = (namespace, names) => {
  const copy = { ...namespace };
  for (const name of names)
    copy[name] = (...args) => {
      built++;
      return namespace[name](...args);
    };
  return copy;
};
export const Result = effect.Result;
export const Schema = counting(effect.Schema, [
  "Array", "Record", "Struct", "StructWithRest", "Tuple", "TupleWithRest", "Union", "makeFilter", "optionalKey", "suspend",
]);
export const SchemaParser = counting(effect.SchemaParser, ["decodeUnknownResult"]);
`;

test("F7: no schema is built in a call, and a suspend thunk only returns a constant", async () => {
  const source = decoderSource(BOARDS);
  const thunks = source.split("Schema.suspend(").slice(1);
  expect(thunks.length).toBeGreaterThan(0);
  for (const thunk of thunks) expect(thunk).toMatch(/^\(\): Schema\.Codec<unknown> => \w+Schema\)/);

  const folder = await mkdtemp(join(tmpdir(), "atip-counting-"));
  try {
    const effect = join(folder, "effect.ts");
    await writeFile(effect, COUNTING);
    const counted = await loadDecoders(source, effect);
    // dynamic: the module is the file written above
    const counter = (await import(effect)) as { readonly built: number };
    const loaded = counter.built;
    expect(loaded).toBeGreaterThan(0);
    for (const [, change] of PASSES) counted("shapes.read", "data", { ...GOOD, ...change });
    for (const [change] of FAILS) counted("shapes.read", "data", { ...GOOD, ...change });
    expect(counter.built).toBe(loaded);
  } finally {
    await rm(folder, { recursive: true, force: true });
  }
});

/**
 * A process where no code can be built at run time and the globals a phone engine lacks are gone. Effect uses a
 * TextEncoder and a TextDecoder as it loads, for which an app has a polyfill; no verdict may use either.
 */
const BARE = `
const forbidden = () => {
  throw new EvalError("code was built at run time");
};
const inert = new Proxy(Function, { apply: forbidden, construct: forbidden });
Reflect.set(Function.prototype, "constructor", inert);
Reflect.set(globalThis, "Function", inert);
Reflect.set(globalThis, "eval", forbidden);
for (const name of ["URL", "URLSearchParams", "TextEncoder", "TextDecoder"])
  Reflect.deleteProperty(globalThis, name);
let loading = true;
const whileLoading = (codec) => (value) => {
  if (!loading) throw new Error("a verdict used a text codec");
  return codec(value);
};
globalThis.TextEncoder = class {
  encode = whileLoading((ascii) => Uint8Array.from(ascii, (letter) => letter.charCodeAt(0)));
};
globalThis.TextDecoder = class {
  decode = whileLoading((bytes) => String.fromCharCode(...bytes));
};
// dynamic: nothing may be loaded before the globals are gone
const { decode } = await import("./decoders.js");
loading = false;
const members = JSON.parse(process.argv[2]).map((value) => decode("shapes.read", "data", value)?.member ?? null);
process.stdout.write(JSON.stringify(members));
`;

test("F7: the verdicts are the same without eval, Function and URL, and use no text codec", async () => {
  const folder = await mkdtemp(join(tmpdir(), "atip-bare-"));
  try {
    const source = decoderSource(BOARDS);
    await writeFile(
      join(folder, "decoders.ts"),
      source.replace('from "effect";', `from ${JSON.stringify(EFFECT)};`),
    );
    // bundled as an app ships it: only the modules of Effect that the decoders reach are loaded
    const built = await Bun.build({
      entrypoints: [join(folder, "decoders.ts")],
      target: "browser",
      minify: true,
    });
    await writeFile(join(folder, "decoders.js"), await built.outputs[0]!.text());
    await writeFile(join(folder, "bare.ts"), BARE);
    const values = [...PASSES.map(([, change]) => change), ...FAILS.map(([change]) => change)].map(
      (change) => ({ ...GOOD, ...change }),
    );
    const child = Bun.spawnSync([process.execPath, "bare.ts", JSON.stringify(values)], {
      cwd: folder,
    });
    expect(child.exitCode, child.stderr.toString()).toBe(0);
    expect(JSON.parse(child.stdout.toString())).toEqual([
      ...PASSES.map(() => null),
      ...FAILS.map(([, member]) => member),
    ]);
  } finally {
    await rm(folder, { recursive: true, force: true });
  }
}, 30_000);

const EXAMPLES = new URL("../../../../examples/http/", import.meta.url);

/** The operation a recorded request is for, by the paths of the catalog's document. */
const router = (catalog: SavedCatalog) => {
  type Item = Readonly<Record<string, { readonly operationId: string } | undefined>>;
  const routes = Object.entries(catalog.openapi["paths"] as unknown as Record<string, Item>)
    // a literal path before a template that would take it too
    .sort(([a], [b]) => a.split("{").length - b.split("{").length)
    .map(
      ([path, item]) => [new RegExp(`^/api${path.replace(/\{[^}]+\}/g, "[^/]+")}$`), item] as const,
    );
  return (method: string, path: string): string | undefined => {
    const item = routes.find(([pattern]) => pattern.test(path))?.[1];
    const verb = method.toLowerCase();
    // a read with both methods has the id of its `query`
    return (verb === "get" ? item?.["query"]?.operationId : undefined) ?? item?.[verb]?.operationId;
  };
};

interface Exchange {
  readonly request: { readonly method: string; readonly path: string };
  readonly response: { readonly body?: string | { readonly ok?: boolean; readonly data?: Json } };
}

type Recorded = readonly [operation: string, part: "data" | "event", value: unknown];

/** The data of every success answer of `examples/http`, and of every stream its events and its end. */
const recorded = (catalog: SavedCatalog): ReadonlyArray<Recorded> => {
  const operationOf = router(catalog);
  return readdirSync(EXAMPLES)
    .filter((name) => name.endsWith(".json"))
    .flatMap(
      (name) =>
        JSON.parse(readFileSync(new URL(name, EXAMPLES), "utf8")).exchanges as Array<Exchange>,
    )
    .flatMap(({ request, response: { body } }): ReadonlyArray<Recorded> => {
      const operation = operationOf(request.method, request.path.split("?")[0] as string);
      if (operation === undefined || body === undefined) return [];
      if (typeof body !== "string") return body.ok === true ? [[operation, "data", body.data]] : [];
      return body
        .split("\n")
        .filter((line) => line.startsWith("data: "))
        .flatMap((line): ReadonlyArray<Recorded> => {
          const item = JSON.parse(line.slice("data: ".length));
          if (item.type === "event") return [[operation, "event", item.data]];
          return item.type === "end" && item.result.ok
            ? [[operation, "data", item.result.data]]
            : [];
        });
    });
};

test("F2: every recorded success answer of the reference tool passes", async () => {
  const catalog = await readAcme();
  const acme = await loadDecoders(decoderSource(catalog));
  const answers = recorded(catalog);
  // the recorded answers reach most of the 25 operations, and a stream's events
  expect(new Set(answers.map(([operation]) => operation)).size).toBeGreaterThan(20);
  expect(answers.some(([, part]) => part === "event")).toBe(true);
  const wrong = answers.flatMap(([operation, part, value]) => {
    const mismatch = acme(operation, part, value);
    return mismatch === undefined ? [] : [{ operation, part, mismatch }];
  });
  expect(wrong).toEqual([]);
});

test("F2: a wrong answer of each operation of the reference tool is a mismatch", async () => {
  const catalog = await readAcme();
  const acme = await loadDecoders(decoderSource(catalog));
  const taken = catalog.operations
    .map((document) => document["operation"] as string)
    .filter((operation) => acme(operation, "data", "wrong") === undefined);
  expect(taken).toEqual([]);
  expect(acme("build", "event", "wrong")).toMatchObject({ member: "" });
});
