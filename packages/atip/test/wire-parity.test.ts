// The parity test of decisions/D47: the zod wire shapes (src/wire.ts) and the JSON Schemas (schema) give the same
// verdict on every example of examples.
//
//  - JSON Schema side: schema/*.schema.json bundled and rewritten as scripts/check.ts does, read by z.fromJSONSchema.
//  - check side: `bun scripts/check.ts <repo>` runs once; its per-file lines say which invalid examples the contract
//    schemas reject (the others fail its semantic rules).
//  - Documents: every wire document an example file holds, with the shape it must have. Core `input-*` documents are
//    judged by the operation's derived `Input` schema, which is no contract shape: they are skipped.
import { describe, expect, test } from "bun:test";
import { existsSync, readFileSync, readdirSync } from "node:fs";
import { join } from "node:path";
import { fileURLToPath } from "node:url";
import { z } from "zod";
import { Wire, wireProblems } from "../src/wire.ts";

// ---- the contract schemas, bundled and read with zod ----
// Ported from scripts/check.ts (`walkSchemas`, `bundle`, `rewrite`, `withUnicodePatterns`, `compile`): it reads
// process.argv[2] at load, so it cannot be imported. Keep the two in step.

type J = string | number | boolean | null | J[] | { [key: string]: J };
type JO = { [key: string]: J };
type SchemaNode = JO | boolean;

const isObject = (v: unknown): v is JO => typeof v === "object" && v !== null && !Array.isArray(v);
const isStr = (v: unknown): v is string => typeof v === "string";
const omit = (o: JO, keys: string[]): JO =>
  Object.fromEntries(Object.entries(o).filter(([k]) => !keys.includes(k)));

const repo = fileURLToPath(new URL("../../../", import.meta.url));
const readJson = (path: string): J => JSON.parse(readFileSync(path, "utf8")) as J;

const SCHEMA_DIR = join(repo, "schema");
const REF =
  /^(?:https:\/\/atip\.chorok\.dev\/2\/([a-z0-9-]+)\.schema\.json)?(?:#\/\$defs\/([A-Za-z0-9]+))?$/;

/** Calls `visit` on every schema position of a schema, not on a property that merely has a keyword's name. */
function walkSchemas(
  node: J | undefined,
  visit: (schema: JO, path: string) => void,
  path = "#",
): void {
  if (!isObject(node)) return;
  visit(node, path);
  for (const key of [
    "items",
    "additionalProperties",
    "contains",
    "propertyNames",
    "not",
    "if",
    "then",
    "else",
    "unevaluatedProperties",
    "unevaluatedItems",
    "contentSchema",
  ])
    walkSchemas(node[key], visit, `${path}/${key}`);
  for (const key of ["allOf", "anyOf", "oneOf", "prefixItems"]) {
    const list = node[key];
    if (Array.isArray(list))
      list.forEach((child, i) => walkSchemas(child, visit, `${path}/${key}/${i}`));
  }
  for (const key of ["properties", "patternProperties", "$defs", "dependentSchemas"]) {
    const map = node[key];
    if (isObject(map))
      for (const [name, child] of Object.entries(map))
        walkSchemas(child, visit, `${path}/${key}/${name}`);
  }
}

/** The bundle: every schema file and every `$defs` entry of it as one `$defs` entry; a ref becomes `#/$defs/<file>` or `#/$defs/<file>__<def>`. */
function bundle(): Record<string, JO> {
  const loaded = new Map<string, JO>();
  for (const file of readdirSync(SCHEMA_DIR)
    .filter((f) => f.endsWith(".schema.json"))
    .sort())
    loaded.set(file.replace(/\.schema\.json$/, ""), readJson(join(SCHEMA_DIR, file)) as JO);
  const defs: Record<string, JO> = {};
  for (const [stem, doc] of loaded) {
    const fix = (schema: JO) => {
      const copy = structuredClone(schema);
      walkSchemas(copy, (node, path) => {
        if (node.$ref === undefined) return;
        const ref = String(node.$ref);
        const m = REF.exec(ref);
        if (!m || (m[1] === undefined && m[2] === undefined))
          throw new Error(
            `${stem} ${path}: $ref ${ref} is neither a local $defs ref nor a full $id URL`,
          );
        const file = m[1] ?? stem;
        if (!loaded.has(file))
          throw new Error(`${stem} ${path}: $ref ${ref} names no schema of schema/`);
        node.$ref = `#/$defs/${file}${m[2] !== undefined ? `__${m[2]}` : ""}`;
      });
      return copy;
    };
    defs[stem] = fix(omit(doc, ["$schema", "$id", "$defs", "title", "description"]));
    if (isObject(doc.$defs))
      for (const [name, def] of Object.entries(doc.$defs))
        defs[`${stem}__${name}`] = fix(def as JO);
  }
  return defs;
}

const ANNOTATIONS = [
  "title",
  "description",
  "default",
  "examples",
  "deprecated",
  "readOnly",
  "writeOnly",
  "$comment",
];
const JSON_TYPES = ["null", "boolean", "object", "array", "number", "string"];
const LIMITS = [
  "minimum",
  "maximum",
  "exclusiveMinimum",
  "exclusiveMaximum",
  "multipleOf",
  "minLength",
  "maxLength",
  "minItems",
  "maxItems",
  "minProperties",
  "maxProperties",
];
const TYPED_KEYWORDS = [
  "properties",
  "required",
  "additionalProperties",
  "patternProperties",
  "propertyNames",
  "minProperties",
  "maxProperties",
  "items",
  "prefixItems",
  "minItems",
  "maxItems",
  "uniqueItems",
  "contains",
  "minContains",
  "maxContains",
  "minLength",
  "maxLength",
  "pattern",
  "minimum",
  "maximum",
  "exclusiveMinimum",
  "exclusiveMaximum",
  "multipleOf",
];

/** `value` as a schema that only it satisfies: zod reads `const` and `enum` by identity, which no object or array has. */
const only = (value: J): SchemaNode =>
  Array.isArray(value)
    ? { type: "array", minItems: value.length, prefixItems: value.map(only), items: false }
    : isObject(value)
      ? {
          type: "object",
          required: Object.keys(value),
          properties: Object.fromEntries(Object.entries(value).map(([k, v]) => [k, only(v)])),
          additionalProperties: false,
        }
      : { const: value };

/** The schema as zod reads it as the draft does (the gaps of `z.fromJSONSchema` that check's `rewrite` closes; see its comment). */
function rewrite(node: SchemaNode): SchemaNode {
  if (typeof node === "boolean") return node;
  if (!isObject(node)) throw new Error("a schema is an object or a boolean");
  const sub = (child: J) => rewrite(child as SchemaNode);
  const parts: SchemaNode[] = [];
  const own: JO = {};
  for (const [key, value] of Object.entries(node)) {
    if (ANNOTATIONS.includes(key) || key === "format" || key === "$schema" || key === "$id")
      continue;
    if (
      LIMITS.includes(key)
        ? !(typeof value === "number" && Number.isFinite(value))
        : key === "pattern"
          ? typeof value !== "string"
          : key === "required" && !(Array.isArray(value) && value.every(isStr))
    )
      throw new Error(`${key} is not of the kind the draft allows`);
    if (key === "$ref") parts.push({ $ref: value });
    else if (key === "anyOf" || key === "oneOf") parts.push({ [key]: (value as J[]).map(sub) });
    else if (key === "allOf") parts.push(...(value as J[]).map(sub));
    else if (key === "not") parts.push({ oneOf: [sub(value), true] });
    else if (key === "const") parts.push(only(value));
    else if (key === "enum")
      parts.push(
        (value as J[]).every((v) => v === null || typeof v !== "object")
          ? { enum: value }
          : { anyOf: (value as J[]).map(only) },
      );
    else if (key === "properties" || key === "patternProperties")
      own[key] = Object.fromEntries(
        Object.entries(value as JO).map(([name, child]) => [name, sub(child)]),
      );
    else if (
      key === "items" ||
      key === "additionalProperties" ||
      key === "contains" ||
      key === "propertyNames"
    )
      own[key] = sub(value);
    else if (key === "prefixItems") own[key] = (value as J[]).map(sub);
    else own[key] = value;
  }
  if (Array.isArray(own.required)) {
    const properties = isObject(own.properties) ? own.properties : (own.properties = {});
    for (const name of own.required)
      if (!Object.hasOwn(properties, String(name))) properties[String(name)] = true;
  }
  if (own.patternProperties !== undefined && isObject(own.additionalProperties))
    throw new Error("zod ignores an additionalProperties schema beside patternProperties");
  if (own.type === undefined && Object.keys(own).some((k) => TYPED_KEYWORDS.includes(k)))
    own.type = JSON_TYPES;
  if (
    own.items === undefined &&
    own.prefixItems === undefined &&
    (own.minItems !== undefined || own.maxItems !== undefined)
  )
    own.items = true;
  if (Object.keys(own).length) parts.push(own);
  const [first, ...rest] = parts;
  return first === undefined
    ? {}
    : rest.length === 0
      ? first
      : { oneOf: [{ anyOf: parts.map((part) => ({ oneOf: [part, true] })) }, true] };
}

/** Runs `convert` with `new RegExp(source)` reading the source as the draft does, as ECMAScript with the `u` flag (zod builds a `pattern` without it). */
function withUnicodePatterns<T>(convert: () => T): T {
  const Native = RegExp;
  globalThis.RegExp = new Proxy(Native, {
    construct: (target, args) =>
      Reflect.construct(
        target,
        args.length === 1 && typeof args[0] === "string" ? [args[0], "u"] : args,
      ),
  });
  try {
    return convert();
  } finally {
    globalThis.RegExp = Native;
  }
}

/** The zod schema of a contract schema file `stem`, `$ref`s resolved in the bundle. */
function compile(stem: string, defs: Record<string, JO>): z.ZodType {
  const rewritten: Record<string, SchemaNode> = {};
  for (const [name, def] of Object.entries(defs)) {
    const node = rewrite(def);
    rewritten[name] = node === true ? {} : node === false ? { not: {} } : node;
  }
  const node = rewrite({ $ref: `#/$defs/${stem}` });
  return withUnicodePatterns(() =>
    z.fromJSONSchema(
      { allOf: [node], $defs: rewritten } as Parameters<typeof z.fromJSONSchema>[0],
      { registry: z.registry() },
    ),
  );
}

// ---- the shapes under test ----

type ShapeName = "envelope" | "schemaAnswer" | "streamLine" | "cliInput" | "batchReport";
const defs = bundle();
const SHAPES: Record<ShapeName, { wire: z.ZodType; json: z.ZodType }> = {
  envelope: { wire: Wire.envelope, json: compile("envelope", defs) },
  schemaAnswer: { wire: Wire.schemaAnswer, json: compile("catalog", defs) },
  streamLine: { wire: Wire.streamLine, json: compile("stream-line", defs) },
  cliInput: { wire: Wire.cliInput, json: compile("cli-input", defs) },
  batchReport: { wire: Wire.batchReport, json: compile("batch-report", defs) },
};

// ---- check, run once ----

const run = Bun.spawnSync([process.execPath, "scripts/check.ts", repo], { cwd: repo });
const check2Out = run.stdout.toString();
/** check's verdict per example file: `ok  <rel>` / `FAIL <rel>`, and `rejected: <reason>` after an invalid file. */
const check2 = new Map<string, { ok: boolean; reason?: string }>();
for (const line of check2Out.split("\n")) {
  const m = /^(ok|FAIL)\s+((?:core|cli|http|mcp)\/\S+\.(?:nd)?json)(?:\s+rejected: (.*))?$/.exec(
    line,
  );
  if (m)
    check2.set(m[2] as string, {
      ok: m[1] === "ok",
      ...(m[3] === undefined ? {} : { reason: m[3] }),
    });
}

/** A rejection by a contract schema, not by check's semantic rules; an exchange's reasons are prefixed `exchange <n>: `. */
const CONTRACT_REASON =
  /^(?:exchange \d+: )?(?:(?:envelope|catalog|stream-line|batch-report|cli-input): |line \d+: stream-line: )/;

// ---- the documents of the examples ----

type Doc = { where: string; shape: ShapeName; value: unknown };
type ExampleFile = { rel: string; invalid: boolean; docs: Doc[] };

const EXAMPLES = join(repo, "examples");
const jsonFiles = (dir: string) =>
  existsSync(dir)
    ? readdirSync(dir)
        .filter((f) => /\.(nd)?json$/.test(f))
        .toSorted()
    : [];

/** The names of the batch outputs of the reference catalog: the `data` of an envelope with such a `meta.output` is a batch report. */
const batchOutputs = new Set<string>();
for (const f of jsonFiles(join(EXAMPLES, "core")).filter((name) =>
  name.startsWith("schema-operation-"),
)) {
  const data = (readJson(join(EXAMPLES, "core", f)) as JO).data as JO;
  for (const out of (data.outputs ?? []) as JO[])
    if (out.batch === true) batchOutputs.add(String(out.schemaRef).replace("#/schemas/", ""));
}

/** The envelope `value` as documents: itself (a `schema` answer when it answers `schema`), and its `data` when that is a batch report. */
function envelopeDocs(where: string, value: unknown, answersSchema: boolean): Doc[] {
  const docs: Doc[] = [
    {
      where,
      shape: answersSchema && isObject(value) && value.ok === true ? "schemaAnswer" : "envelope",
      value,
    },
  ];
  if (
    isObject(value) &&
    isObject(value.meta) &&
    batchOutputs.has(String(value.meta.output)) &&
    isObject(value.data)
  )
    docs.push({ where: `${where}/data`, shape: "batchReport", value: value.data });
  return docs;
}

/** The `data:` lines of each event of a server-sent stream, JSON. */
function sseLines(body: string): unknown[] {
  return body
    .split("\n\n")
    .filter((block) => block.length)
    .flatMap((block) => {
      const data = block
        .split("\n")
        .filter((l) => l.startsWith("data: "))
        .map((l) => l.slice(6));
      return data.length ? [JSON.parse(data.join("\n")) as unknown] : [];
    });
}

function exchangeDocs(binding: string, file: JO): Doc[] {
  const docs: Doc[] = [];
  const exchanges = Array.isArray(file.exchanges) ? (file.exchanges as JO[]) : [];
  exchanges.forEach((ex, n) => {
    const at = `/exchanges/${n}`;
    const req = isObject(ex.request) ? ex.request : {};
    const res = isObject(ex.response) ? ex.response : {};
    if (binding === "cli") {
      const answersSchema = Array.isArray(req.argv) && req.argv[0] === "schema";
      if (!Array.isArray(res.stdout)) return;
      res.stdout.forEach((doc, i) => {
        const where = `${at}/response/stdout/${i}`;
        if (isObject(doc) && typeof doc.type === "string")
          docs.push({ where, shape: "streamLine", value: doc });
        else docs.push(...envelopeDocs(where, doc, answersSchema));
      });
    } else if (binding === "http") {
      const body = res.body;
      // a failure body is the envelope with the RFC 9457 members beside it, as scripts/check.ts reads it
      const envelope =
        isObject(body) && isObject(body.error) && typeof body.type === "string"
          ? omit(body, ["type", "title", "status", "detail", "instance"])
          : body;
      const answersSchema = /\/schema(\/|$)/.test(String(req.path).split("?")[0] ?? "");
      if (typeof body === "string")
        sseLines(body).forEach((line, i) =>
          docs.push({ where: `${at}/response/body/data/${i}`, shape: "streamLine", value: line }),
        );
      else if (isObject(envelope) && Object.hasOwn(envelope, "ok"))
        docs.push(...envelopeDocs(`${at}/response/body`, envelope, answersSchema));
    } else {
      const call =
        isObject(req.params) && isObject(req.params.arguments) ? req.params.arguments : {};
      const answersSchema = call.operation === "schema";
      if (isObject(res.result) && res.result.structuredContent !== undefined)
        docs.push(
          ...envelopeDocs(
            `${at}/response/result/structuredContent`,
            res.result.structuredContent,
            answersSchema,
          ),
        );
      // the -32602 of an unknown tool carries the failure envelope; a protocol error's data is MCP's own
      if (isObject(res.error) && isObject(res.error.data) && Object.hasOwn(res.error.data, "ok"))
        docs.push(...envelopeDocs(`${at}/response/error/data`, res.error.data, false));
    }
  });
  return docs;
}

function fileDocs(binding: string, dir: string, name: string): Doc[] {
  const path = join(dir, name);
  if (name.endsWith(".ndjson")) {
    const lines = readFileSync(path, "utf8")
      .split("\n")
      .filter((l) => l.length);
    return lines.map((l, i) => ({
      where: `/${i}`,
      shape: "streamLine" as const,
      value: JSON.parse(l) as unknown,
    }));
  }
  const doc = readJson(path);
  if (name.startsWith("input-"))
    return binding === "core" ? [] : [{ where: "", shape: "cliInput", value: doc }];
  if (binding === "core")
    return name.startsWith("schema-")
      ? [{ where: "", shape: "schemaAnswer", value: doc }]
      : envelopeDocs("", doc, false).map((d) =>
          d.shape === "schemaAnswer" ? { ...d, shape: "envelope" as const } : d,
        );
  return isObject(doc) ? exchangeDocs(binding, doc) : [];
}

const examples: ExampleFile[] = [];
for (const binding of ["core", "cli", "http", "mcp"])
  for (const invalid of [false, true]) {
    const dir = invalid ? join(EXAMPLES, binding, "invalid") : join(EXAMPLES, binding);
    for (const name of jsonFiles(dir))
      examples.push({
        rel: `${binding}/${invalid ? "invalid/" : ""}${name}`,
        invalid,
        docs: fileDocs(binding, dir, name),
      });
  }
// core/accepted/: documents that must pass, whose catalog scripts/check.ts judges with each in place of its counterpart
for (const name of jsonFiles(join(EXAMPLES, "core", "accepted")))
  examples.push({
    rel: `core/accepted/${name}`,
    invalid: false,
    docs: fileDocs("core", join(EXAMPLES, "core", "accepted"), name),
  });

const verdict = (shape: ShapeName, value: unknown) => ({
  wire: SHAPES[shape].wire.safeParse(value).success,
  json: SHAPES[shape].json.safeParse(value).success,
});
const label = (file: ExampleFile, doc: Doc) => `${file.rel}${doc.where}`;

describe("check", () => {
  test("reports every example and no failure", () => {
    expect(
      run.exitCode,
      check2Out
        .split("\n")
        .filter((l) => l.startsWith("FAIL"))
        .join("\n"),
    ).toBe(0);
    expect(check2Out).toContain(" 0 failed");
    expect([...check2.keys()].toSorted()).toEqual(examples.map((f) => f.rel).toSorted());
  });
});

describe(`zod and JSON Schema agree on ${examples.reduce((n, f) => n + f.docs.length, 0)} documents of ${examples.length} example files`, () => {
  for (const file of examples)
    describe(file.rel, () => {
      test("zod and JSON Schema give one verdict on each document", () => {
        const disagreements = file.docs.flatMap((doc) => {
          const v = verdict(doc.shape, doc.value);
          return v.wire === v.json
            ? []
            : [
                `${label(file, doc)} (${doc.shape}): zod ${v.wire ? "accepts" : "rejects"}, JSON Schema ${v.json ? "accepts" : "rejects"}; zod: ${wireProblems(SHAPES[doc.shape].wire, doc.value).slice(0, 3).join("; ")}`,
              ];
        });
        expect(disagreements).toEqual([]);
      });
      if (!file.invalid)
        test("both accept every document", () => {
          const rejected = file.docs.flatMap((doc) => {
            const v = verdict(doc.shape, doc.value);
            return v.wire && v.json
              ? []
              : [
                  `${label(file, doc)} (${doc.shape}): zod ${v.wire ? "accepts" : `rejects: ${wireProblems(SHAPES[doc.shape].wire, doc.value).slice(0, 3).join("; ")}`}; JSON Schema ${v.json ? "accepts" : "rejects"}`,
                ];
          });
          expect(rejected).toEqual([]);
        });
      else {
        const reason = check2.get(file.rel)?.reason;
        test("check rejects it with a reason", () => expect(reason).toBeString());
        if (reason !== undefined && CONTRACT_REASON.test(reason))
          test(`a contract schema rejects it (${reason.slice(0, 80)}): one document is rejected by both`, () => {
            const rejectedByBoth = file.docs.filter((doc) => {
              const v = verdict(doc.shape, doc.value);
              return !v.wire && !v.json;
            });
            expect(
              rejectedByBoth.length,
              `no document of ${file.rel} is rejected by both; check: ${reason}`,
            ).toBeGreaterThan(0);
          });
      }
    });
});

describe("the JSON pointer pattern (RFC 6901 3)", () => {
  const patterns = new Set<string>();
  for (const def of Object.values(defs))
    walkSchemas(def, (node) => {
      if (isStr(node.pattern) && node.pattern.includes("~[01]")) patterns.add(node.pattern);
    });
  const [source, ...others] = [...patterns];
  const published = new RegExp(String(source), "u");
  const verdicts = (field: string) => [
    published.test(field),
    Wire.warning.safeParse({ code: "NOTED", message: "noted", field }).success,
  ];

  test("the published schemas write it one way", () => {
    expect(source).toBeString();
    expect(others).toEqual([]);
  });
  for (const pointer of ["", "/", "//", "/a//b", "/a~0b", "/a~1b", "/tags/0"])
    test(`${JSON.stringify(pointer)} is a pointer`, () =>
      expect(verdicts(pointer)).toEqual([true, true]));
  for (const other of ["a", "/~", "/~2", "/a/~"])
    test(`${JSON.stringify(other)} is none`, () => expect(verdicts(other)).toEqual([false, false]));
  test("a run of slashes before a fault is refused at once (issue #227)", () => {
    const started = performance.now();
    expect(verdicts(`${"/".repeat(40)}~`)).toEqual([false, false]);
    expect(performance.now() - started).toBeLessThan(100);
  });
});
