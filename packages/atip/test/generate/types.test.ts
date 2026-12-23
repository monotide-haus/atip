/**
 * The types of a generated client (brief F1, F4, F5, F6): it is written to a temporary folder and the package's type
 * checker runs on it there, with the code of a caller, under `lib: ES2024` alone. Each `@ts-expect-error` line of that
 * code must be an error, or the check fails.
 */
import { expect, test } from "bun:test";
import { mkdtempSync, realpathSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join, relative } from "node:path";
import { clientSource } from "../../src/generate/index.ts";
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
  const purge = { team: "core", before: "2026-01-01" };
  const plan = await client.members.purge(purge);
  if (plan.ok && plan.data.planDigest !== undefined)
    await client.members.purge({ ...purge, commit: true, planDigest: plan.data.planDigest });
  await client.members.purge({ ...purge, commit: false });
  // @ts-expect-error commit: true only together with a planDigest
  await client.members.purge({ team: "core", before: "2026-01-01", commit: true });
  // @ts-expect-error a planDigest only together with commit: true
  await client.members.purge({ team: "core", before: "2026-01-01", planDigest: "sha256:0" });
};

export const stream = async () => {
  const build = await client.build();
  if (!build.ok) return build.error.code;
  for await (const event of build.events) event.data.step satisfies string;
  const end = await build.end();
  return end.ok ? end.data.artifacts satisfies number : end.error.code;
};
`;

test("a caller of the reference tool's client is typed by operation", async () => {
  const checked = typeCheck({ "client.ts": clientSource(await readAcme()), "caller.ts": CALLER });
  expect(checked.errors).toEqual([]);
  expect(checked.exit).toBe(0);
  // neither a schema library nor the DOM library is part of what a caller compiles
  const barred = /\/node_modules\/(effect|zod)\/|lib\.dom/;
  expect(checked.read.filter((file) => barred.test(file))).toEqual([]);
  expect(checked.read.some((file) => file.endsWith("src/client/index.ts"))).toBe(true);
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
import { createClient, type ShapesReadShapes } from "./client.ts";

export const read = (shapes: ShapesReadShapes) => {
  shapes.origin satisfies { readonly kind: "gold" } | { readonly kind: "silver"; readonly since: 2024 };
  // the arm named Unknown is left out, so kind tells the others apart
  (shapes.shape.kind === "circle" ? shapes.shape.radius : shapes.shape.side) satisfies number;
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

export const optionalMember = async () => {
  await client.shapes.read();
  await client.shapes.read({ note: "a" });
  // @ts-expect-error an optional member is left out, not given as undefined
  await client.shapes.read({ note: undefined });
};
`;

test("each shape of the served schemas has its type", () => {
  const checked = typeCheck({ "client.ts": clientSource(SHAPES), "reader.ts": READER });
  expect(checked.errors).toEqual([]);
  expect(checked.exit).toBe(0);
}, 60_000);

test("a generated client compiles in an app that has only `strict` on", async () => {
  const files = { "acme.ts": clientSource(await readAcme()), "shapes.ts": clientSource(SHAPES) };
  const checked = typeCheck(files, {});
  expect(checked.errors).toEqual([]);
  expect(checked.exit).toBe(0);
}, 60_000);
