/**
 * The types of a generated client and its decoders (brief F1, F4, F5, F6): they are written to a temporary folder and
 * the package's type checker runs on them there, with the code of a caller, under `lib: ES2024` alone. Each
 * `@ts-expect-error` line of that code must be an error, or the check fails.
 */
import { expect, test } from "bun:test";
import { mkdtempSync, realpathSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join, relative } from "node:path";
import { clientSource, decoderSource, readCatalog } from "../../src/generate/index.ts";
import type { JsonObject } from "../../src/json.ts";
import { fetchHandler, toWebHandler } from "../../src/index.ts";
import { till } from "../till.ts";
import { catalogOf, readAcme } from "./support.ts";

const PACKAGE = join(import.meta.dir, "../..");
const MODULES = join(PACKAGE, "../../node_modules");

/** The options this package's own callers may have on beside `strict`. */
const STRICTER = {
  exactOptionalPropertyTypes: true,
  noUncheckedIndexedAccess: true,
  noUnusedLocals: true,
  noUnusedParameters: true,
};

/** The diagnostics of the type check of `files`, and the files the program read. */
const typeCheck = (files: Readonly<Record<string, string>>, options: object = STRICTER) => {
  const folder = realpathSync(mkdtempSync(join(tmpdir(), "atip-client-types-")));
  try {
    for (const [name, text] of Object.entries(files)) writeFileSync(join(folder, name), text);
    const compilerOptions = {
      target: "ES2024",
      lib: ["ES2024"],
      module: "ESNext",
      moduleResolution: "Bundler",
      strict: true,
      noEmit: true,
      verbatimModuleSyntax: true,
      allowImportingTsExtensions: true,
      ...options,
      skipLibCheck: true,
      // `fetch` and `AbortSignal` without the DOM library
      types: ["bun"],
      typeRoots: [relative(folder, join(MODULES, "@types"))],
      paths: {
        "@monotide/atip/client": [relative(folder, join(PACKAGE, "src/client/index.ts"))],
        // what the decoders import
        effect: [relative(folder, join(MODULES, "effect/dist/index.d.ts"))],
      },
    };
    writeFileSync(
      join(folder, "tsconfig.json"),
      JSON.stringify({ compilerOptions, files: Object.keys(files) }),
    );
    const run = Bun.spawnSync([join(MODULES, ".bin/tsc"), "-p", "tsconfig.json", "--listFiles"], {
      cwd: folder,
    });
    const lines = `${run.stdout.toString()}${run.stderr.toString()}`.split("\n");
    return {
      exit: run.exitCode,
      errors: lines.filter((line) => line.includes("error TS")),
      read: lines.filter((line) => line.endsWith(".ts") && !line.includes("error TS")),
    };
  } finally {
    rmSync(folder, { recursive: true, force: true });
  }
};

/** The codes of `members.get`: its own, the implied core codes and those of the client. */
const CODES = [
  "AUTHENTICATION_REQUIRED",
  "INPUT_INVALID",
  "INPUT_TOO_LARGE",
  "INTERNAL",
  "OPERATION_NOT_FOUND",
  "OPERATION_REQUIRED",
  "aborted",
  "cut",
  "foreign",
  "malformed",
  "network",
  "unlisted",
  "unsent",
];
const cases = (codes: ReadonlyArray<string>) =>
  codes.map((code) => `    case "${code}":`).join("\n");

const CALLER = `
import { type Client, createClient } from "./client.ts";

export const made: Client = createClient({ baseUrl: "https://acme.test/api" });
declare const client: Client;

export const optionalArguments = async () => {
  await client.members.get({ id: "1" });
  await client.members.get({ id: "1", fields: ["name"], include: { owners: { limit: 1 } } });
  // @ts-expect-error a required argument is missing
  await client.members.get({ fields: ["name"] });
  // @ts-expect-error an argument the operation does not have
  await client.members.get({ id: "1", team: "core" });
  // @ts-expect-error a wrong type
  await client.members.get({ id: 1 });
  // @ts-expect-error the input of an operation with a required argument is not optional
  await client.members.get();
};

export const everyCode = async () => {
  const answer = await client.members.get({ id: "1" });
  if (answer.ok) return answer.data.name;
  switch (answer.error.code) {
    case "MEMBER_NOT_FOUND":
${cases(CODES)}
      return answer.error.message;
    default: {
      const left: never = answer.error;
      return left;
    }
  }
};

export const oneCodeMissing = async () => {
  const answer = await client.members.get({ id: "1" });
  if (answer.ok) return;
  switch (answer.error.code) {
${cases(CODES)}
      return;
    // @ts-expect-error a code of another operation
    case "PLAN_STALE":
      return;
    default: {
      // @ts-expect-error MEMBER_NOT_FOUND is not handled
      const left: never = answer.error;
      return left;
    }
  }
};

export const previewThenCommit = async () => {
  const prune = { team: "core", before: "2026-01-01" };
  const plan = await client.members.prune(prune);
  if (plan.ok && plan.data.planDigest !== undefined)
    await client.members.prune({ ...prune, commit: true, planDigest: plan.data.planDigest });
  await client.members.prune({ ...prune, commit: false });
  await client.members.prune({ ...prune, commit: undefined, planDigest: undefined });
  // @ts-expect-error commit: true only together with a planDigest
  await client.members.prune({ team: "core", before: "2026-01-01", commit: true });
  // @ts-expect-error a planDigest only together with commit: true
  await client.members.prune({ team: "core", before: "2026-01-01", planDigest: "sha256:0" });
};

export const stream = async () => {
  const build = await client.build();
  if (!build.ok) return build.error.code;
  for await (const event of build.events) event.data.step satisfies string;
  const end = await build.end();
  return end.ok ? end.data.artifacts satisfies number : end.error.code;
};
`;

test("where the plan is remembered, a commit goes without its digest", async () => {
  const acme = await readAcme();
  const remembering = {
    ...acme,
    operations: acme.operations.map((operation) =>
      operation["operation"] === "members.prune" ? { ...operation, planMemory: {} } : operation,
    ),
  };
  const caller = `
import type { Client } from "./client.ts";
declare const client: Client;
declare const digest: string | undefined;

export const commits = async () => {
  await client.members.prune({ team: "core", before: "2026-01-01", commit: true });
  await client.members.prune({ team: "core", before: "2026-01-01", commit: true, planDigest: digest });
  // @ts-expect-error a planDigest only together with commit: true
  await client.members.prune({ team: "core", before: "2026-01-01", planDigest: "sha256:0" });
};
`;
  const checked = typeCheck({ "client.ts": clientSource(remembering), "caller.ts": caller });
  expect(checked.errors).toEqual([]);
}, 60_000);

test("a caller of the reference tool's client is typed by operation", async () => {
  const checked = typeCheck({ "client.ts": clientSource(await readAcme()), "caller.ts": CALLER });
  expect(checked.errors).toEqual([]);
  expect(checked.exit).toBe(0);
  // neither a schema library nor the DOM library is part of what a caller compiles
  const barred = /\/node_modules\/(effect|zod)\/|lib\.dom/;
  expect(checked.read.filter((file) => barred.test(file))).toEqual([]);
  expect(checked.read.some((file) => file.endsWith("src/client/index.ts"))).toBe(true);
}, 60_000);

test("idempotency.required-key.08: a client of an operation that requires the key does not compile without it", async () => {
  const catalog = await readCatalog({
    url: "http://till.test/api/v1",
    fetch: toWebHandler(fetchHandler(till().tool, { base: "/api" })),
  });
  const caller = `
import type { Client } from "./client.ts";
declare const client: Client;

export const charges = async () => {
  await client.charge({ amount: 5, idempotencyKey: "k-1" });
  // @ts-expect-error the key is required
  const answer = await client.charge({ amount: 5 });
  return !answer.ok && answer.error.code === "IDEMPOTENCY_KEY_REQUIRED";
};
`;
  const checked = typeCheck({ "client.ts": clientSource(catalog), "caller.ts": caller });
  expect(checked.errors).toEqual([]);
  expect(checked.exit).toBe(0);
}, 60_000);

const node = { $ref: "#/components/schemas/shapes.read.Node" };
const SHAPES = catalogOf(
  {
    "shapes.read": {
      summary: "Ends */ early",
      input: {
        type: "object",
        additionalProperties: false,
        properties: { note: { type: "string" } },
      },
      data: { $ref: "#/components/schemas/shapes.read.Shapes" },
    },
  },
  {
    "shapes.read.Node": {
      type: "object",
      required: ["name"],
      properties: { name: { type: "string" }, children: { type: "array", items: node } },
    },
    "shapes.read.Shapes": {
      type: "object",
      required: [
        "origin",
        "shape",
        "pair",
        "row",
        "counts",
        "tagged",
        "labelled",
        "annotated",
        "never",
        "nothing",
        "anything",
        "free",
        "maybe",
        "both",
        "tree",
      ],
      properties: {
        origin: { enum: [{ kind: "gold" }, { kind: "silver", since: 2024 }] },
        shape: {
          oneOf: [
            {
              type: "object",
              required: ["kind", "radius"],
              properties: { kind: { const: "circle" }, radius: { type: "number" } },
            },
            {
              type: "object",
              required: ["kind", "side"],
              properties: { kind: { const: "square" }, side: { type: "number" } },
            },
            {
              title: "Unknown",
              type: "object",
              required: ["kind"],
              properties: { kind: { type: "string" } },
              additionalProperties: true,
            },
          ],
        },
        pair: {
          type: "array",
          prefixItems: [{ type: "string" }, { type: "integer" }],
          items: false,
          minItems: 2,
        },
        row: {
          type: "array",
          prefixItems: [{ type: "string" }],
          items: { type: "boolean" },
          minItems: 1,
        },
        counts: { type: "object", additionalProperties: { type: "integer" } },
        tagged: {
          type: "object",
          required: ["id"],
          properties: { id: { type: "string" } },
          additionalProperties: { type: "integer" },
        },
        labelled: {
          type: "object",
          properties: { note: { type: "string" } },
          additionalProperties: { type: "string" },
        },
        annotated: {
          type: "object",
          properties: { note: { type: "string" }, "x-own": { type: "integer" } },
          patternProperties: { "^x-": {} },
          additionalProperties: false,
        },
        never: { not: {} },
        nothing: false,
        anything: true,
        free: {},
        maybe: { type: ["string", "null"] },
        both: {
          allOf: [
            { type: "object", required: ["a"], properties: { a: { type: "string" } } },
            { type: "object", required: ["b"], properties: { b: { type: "number" } } },
          ],
        },
        tree: node,
      },
    },
  },
);

const READER = `
import type { Json } from "@monotide/atip/client";
import { createClient, type ShapesReadNode, type ShapesReadShapes } from "./client.ts";

export const read = (shapes: ShapesReadShapes) => {
  shapes.origin satisfies { readonly kind: "gold" } | { readonly kind: "silver"; readonly since: 2024 };
  // the arm named Unknown is left out, so kind tells the others apart, and a kind the client does not know from both
  if (shapes.shape.kind === "circle") shapes.shape.radius satisfies number;
  else if (shapes.shape.kind === "square") shapes.shape.side satisfies number;
  const [name, count] = shapes.pair;
  name satisfies string;
  count satisfies number;
  // @ts-expect-error a tuple of two has no third element
  shapes.pair[2];
  shapes.row[0] satisfies string;
  shapes.row[1] satisfies boolean | undefined;
  shapes.counts["any"] satisfies number | undefined;
  shapes.tagged.id satisfies string;
  shapes.labelled.note satisfies string | undefined;
  shapes.labelled["any"] satisfies string | undefined;
  shapes.annotated["x-own"] satisfies number | undefined;
  shapes.annotated["x-any"] satisfies Json | undefined;
  shapes.never satisfies never;
  shapes.nothing satisfies never;
  shapes.anything satisfies Json;
  shapes.free satisfies Json;
  // @ts-expect-error an unconstrained value is no string
  shapes.free satisfies string;
  shapes.maybe satisfies string | null;
  // @ts-expect-error it may be null
  shapes.maybe satisfies string;
  shapes.both.a satisfies string;
  shapes.both.b satisfies number;
  shapes.tree.children?.[0]?.children?.[0]?.name satisfies string | undefined;
};

const client = createClient({ baseUrl: "https://written.test" });

declare const maybe: string | undefined;

export const optionalMember = async () => {
  await client.shapes.read();
  await client.shapes.read({ note: "a" });
  await client.shapes.read({ note: maybe });
};

// @ts-expect-error an answer's optional member is left out, never undefined
export const answered: ShapesReadNode = { name: "a", children: undefined };
`;

test("each shape of the served schemas has its type", () => {
  const checked = typeCheck({ "client.ts": clientSource(SHAPES), "reader.ts": READER });
  expect(checked.errors).toEqual([]);
  expect(checked.exit).toBe(0);
}, 60_000);

const thing = (name: string) => ({ $ref: `#/components/schemas/things.put.${name}` });

/** `Item` is of an input and an answer, `Box` names it and `Label` is of an input alone. */
const THINGS = catalogOf(
  {
    "things.put": {
      input: {
        type: "object",
        additionalProperties: false,
        required: ["items"],
        properties: {
          items: { type: "array", items: thing("Item") },
          box: thing("Box"),
          label: thing("Label"),
        },
      },
      data: {
        type: "object",
        required: ["box", "item"],
        properties: { box: thing("Box"), item: thing("Item") },
      },
    },
  },
  {
    "things.put.Item": {
      type: "object",
      required: ["name"],
      properties: { name: { type: "string" }, note: { type: "string" } },
    },
    "things.put.Box": { type: "object", required: ["item"], properties: { item: thing("Item") } },
    "things.put.Label": { type: "object", properties: { text: { type: "string" } } },
  },
);

const PUTTER = `
import { createClient, type ThingsPutItem } from "./client.ts";

const client = createClient({ baseUrl: "https://written.test" });
declare const maybe: string | undefined;

export const put = async () => {
  await client.things.put({ items: [{ name: "a", note: maybe }], label: { text: maybe } });
  await client.things.put({ items: [], box: { item: { name: "a", note: maybe } }, label: undefined });
  const answer = await client.things.put({ items: [] });
  // what was answered is given back as it came
  if (answer.ok) await client.things.put({ items: [answer.data.item], box: answer.data.box });
  // @ts-expect-error a required member takes no undefined
  await client.things.put({ items: undefined });
};

// @ts-expect-error an answer's optional member is left out, never undefined
export const answered: ThingsPutItem = { name: "a", note: undefined };
`;

test("an input takes undefined for a member it may leave out, at any depth, and an answer does not", () => {
  const checked = typeCheck({ "client.ts": clientSource(THINGS), "putter.ts": PUTTER });
  expect(checked.errors).toEqual([]);
  expect(checked.exit).toBe(0);
}, 60_000);

test("a generated client compiles in an app that has only `strict` on", async () => {
  const files = { "acme.ts": clientSource(await readAcme()), "shapes.ts": clientSource(SHAPES) };
  const checked = typeCheck(files, {});
  expect(checked.errors).toEqual([]);
  expect(checked.exit).toBe(0);
}, 60_000);

const CHECKED = `
import { createClient } from "./client.ts";
import { decode } from "./decoders.ts";

export const client = createClient({ baseUrl: "https://acme.test/api", decode });
`;

test("the client and the decoders of the reference tool pass the type check together", async () => {
  const catalog = await readAcme();
  const files = {
    "client.ts": clientSource(catalog),
    "decoders.ts": decoderSource(catalog),
    "caller.ts": CHECKED,
  };
  for (const options of [STRICTER, {}]) {
    const checked = typeCheck(files, options);
    expect(checked.errors).toEqual([]);
    expect(checked.exit).toBe(0);
  }
}, 240_000);

test("the decoders of each shape that has one pass the type check, a schema that refers to itself among them", () => {
  const catalog = structuredClone(SHAPES);
  const components = (catalog.openapi["components"] as { schemas: Record<string, JsonObject> })
    .schemas;
  const shapes = components["shapes.read.Shapes"] as unknown as {
    required: Array<string>;
    properties: Record<string, unknown>;
  };
  // two shapes under `allOf`, which has a type and no decoder
  delete shapes.properties["both"];
  shapes.required = shapes.required.filter((name) => name !== "both");
  Object.assign(shapes.properties, {
    some: { not: { type: "null" } },
    open: { type: "object" },
    keyed: { type: "object", patternProperties: { "^k-": { type: "string" } } },
  });
  const checked = typeCheck({ "decoders.ts": decoderSource(catalog) });
  expect(checked.errors).toEqual([]);
  expect(checked.exit).toBe(0);
}, 120_000);

const named = (name: string) => ({ $ref: `#/components/schemas/shapes.read.${name}` });
const circle = {
  type: "object",
  required: ["kind", "radius"],
  properties: { kind: { type: "string", const: "circle" }, radius: { type: "number" } },
};
const square = {
  type: "object",
  required: ["kind", "side"],
  properties: { kind: { type: "string", const: "square" }, side: { type: "number" } },
};

const FIGURES = catalogOf(
  {
    "shapes.read": {
      input: {
        type: "object",
        additionalProperties: false,
        properties: { figure: named("Figure"), board: named("Board") },
      },
      data: {
        type: "object",
        required: ["board", "figure", "marked", "maybe"],
        properties: {
          board: named("Board"),
          figure: named("Figure"),
          marked: named("Marked"),
          maybe: { anyOf: [circle, square, { type: "null" }] },
        },
      },
    },
  },
  {
    // as zod and Effect publish a union: `anyOf`, unmarked
    "shapes.read.Figure": { anyOf: [circle, square] },
    "shapes.read.Marked": {
      oneOf: [
        circle,
        square,
        {
          title: "Unknown",
          type: "object",
          required: ["kind"],
          properties: { kind: { type: "string" } },
          additionalProperties: true,
        },
      ],
      discriminator: { propertyName: "kind" },
    },
    // a type that only names the union, and that an input uses too
    "shapes.read.Board": {
      type: "object",
      required: ["figure"],
      properties: { figure: named("Figure") },
    },
  },
);

const SWITCHER = `
import type { Unlisted } from "@monotide/atip/client";
import {
  createClient,
  type ShapesReadBoard,
  type ShapesReadBoardInput,
  type ShapesReadFigure,
  type ShapesReadFigureInput,
  type ShapesReadMarked,
} from "./client.ts";

export const size = (figure: ShapesReadFigure): number => {
  if (figure.kind === "circle") return figure.radius;
  switch (figure.kind) {
    case "square":
      return figure.side;
    default:
      figure satisfies { readonly kind: Unlisted };
      return figure.kind.length;
  }
};

export const markedSize = (figure: ShapesReadMarked): number => {
  switch (figure.kind) {
    case "circle":
      return figure.radius;
    case "square":
      return figure.side;
    default:
      return figure.kind.length;
  }
};

export const leftOut = (figure: ShapesReadFigure) => {
  switch (figure.kind) {
    case "circle":
      return figure.radius;
    case "square":
      return figure.side;
    default: {
      // @ts-expect-error the arm of an unknown kind is left
      const left: never = figure;
      return left;
    }
  }
};

declare const answered: ShapesReadFigure;
declare const board: ShapesReadBoard;
// @ts-expect-error the union of an input has no arm of an unknown kind
export const closed: ShapesReadFigureInput = answered;
// @ts-expect-error nor through a named type that holds it
export const closedBoard: ShapesReadBoardInput = board;

const client = createClient({ baseUrl: "https://written.test" });

export const send = async () => {
  await client.shapes.read({ figure: { kind: "circle", radius: 1 } });
  await client.shapes.read({ board: { figure: { kind: "square", side: 1 } } });
  // @ts-expect-error an input takes no unknown kind
  await client.shapes.read({ figure: { kind: "hexagon" } });
  const answer = await client.shapes.read();
  if (!answer.ok) return;
  const { maybe } = answer.data;
  if (maybe !== null && maybe.kind === "circle") maybe.radius satisfies number;
  // @ts-expect-error a nullable union has the arm of an unknown kind too
  maybe satisfies { readonly kind: "circle" | "square" } | null;
};
`;

test("F6: a switch or === narrows each known arm, the unknown one is asked for, and inputs stay closed", () => {
  const checked = typeCheck({ "client.ts": clientSource(FIGURES), "switcher.ts": SWITCHER });
  expect(checked.errors).toEqual([]);
  expect(checked.exit).toBe(0);
}, 60_000);
