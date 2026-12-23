// The Effect decoder of each wire file (src/wire/), of each `$defs` entry of it, and `@monotide/atip/validate` give the
// verdict of the published file in schema/ on every document:
//
//  - every wire document an example of examples/ holds, the invalid ones included;
//  - documents built from the published schema and from the schema its declaration emits, so that what only one of the
//    two says (a branch, a listed value) has a document;
//  - each of those changed by one step: at every place one value of every JSON type, a value near a limit or a pattern, a
//    member dropped or added.
//
// Every example also has the verdict scripts/check.ts gives it, and the published JSON pointer pattern holds.
//
// The published file is read by zod (scripts/zod-reading.ts), with `integer` read as a whole `number`: zod's `int()`
// stops at 2^53-1.
import { afterAll, describe, expect, test } from "bun:test";
import { existsSync, readdirSync, readFileSync } from "node:fs";
import { join } from "node:path";
import { fileURLToPath } from "node:url";
import type { Schema } from "effect";
import type { z } from "zod";
import {
  batchReportProblems,
  envelopeProblems,
  guideProblems,
  registryEntryProblems,
  schemaAnswerProblems,
  streamLineProblems,
  warningEntryProblems,
} from "../src/validate.ts";
import * as batchReport from "../src/wire/batch-report.ts";
import * as catalog from "../src/wire/catalog.ts";
import * as cliInput from "../src/wire/cli-input.ts";
import * as envelope from "../src/wire/envelope.ts";
import * as error from "../src/wire/error.ts";
import * as guide from "../src/wire/guide.ts";
import { Wire, wireProblems } from "../src/wire/index.ts";
import * as registryEntry from "../src/wire/registry-entry.ts";
import * as step from "../src/wire/step.ts";
import * as streamLine from "../src/wire/stream-line.ts";
import * as warningEntry from "../src/wire/warning-entry.ts";

type J = string | number | boolean | null | J[] | { [key: string]: J };
type JO = { [key: string]: J };

const isObject = (v: unknown): v is JO => typeof v === "object" && v !== null && !Array.isArray(v);

const repo = fileURLToPath(new URL("../../../", import.meta.url));
const readJson = (path: string): J => JSON.parse(readFileSync(path, "utf8")) as J;

// A static import cannot work: scripts/ has its own type settings, and this package's check refuses its modules (TS1295).
// The computed paths are ones the type check does not follow.
type Reading = {
  bundle: (files: ReadonlyMap<string, JO>, problem: (line: string) => void) => Record<string, JO>;
  compile: (root: JO, defs: Record<string, JO>) => z.ZodType;
  omit: (object: JO, keys: string[]) => JO;
  walkSchemas: (node: J, visit: (schema: JO) => void) => void;
};
type Emitter = {
  emit: (
    documents: Array<{ path: string; id: string; root: Declaration; defs: Module["defs"] }>,
  ) => Map<string, JO>;
};
const { bundle, compile, omit, walkSchemas } = (await import(
  join(repo, "scripts", "zod-reading.ts")
)) as Reading;
const { emit } = (await import(join(repo, "scripts", "schemas", "emit.ts"))) as Emitter;

// ---- the published files and their declarations ----

type Declaration = Schema.Constraint & Schema.ConstraintDecoder<unknown>;
type Module = { root: Declaration; defs: Readonly<Record<string, Declaration>> };

const MODULES: Record<string, Module> = {
  "batch-report": batchReport,
  catalog,
  "cli-input": cliInput,
  envelope,
  error,
  guide,
  "registry-entry": registryEntry,
  step,
  "stream-line": streamLine,
  "warning-entry": warningEntry,
};

const VALIDATE: Record<string, (value: unknown) => ReadonlyArray<string>> = {
  "batch-report": batchReportProblems,
  catalog: schemaAnswerProblems,
  envelope: envelopeProblems,
  guide: guideProblems,
  "registry-entry": registryEntryProblems,
  "stream-line": streamLineProblems,
  "warning-entry": warningEntryProblems,
};

const published = new Map(
  readdirSync(join(repo, "schema"))
    .filter((f) => f.endsWith(".schema.json"))
    .toSorted()
    .map((f) => [f.slice(0, -".schema.json".length), readJson(join(repo, "schema", f)) as JO]),
);

const wholeNumbers = (schema: JO): JO => {
  const copy = structuredClone(schema);
  walkSchemas(copy, (node) => {
    if (node.type !== "integer") return;
    node.type = "number";
    node.multipleOf ??= 1;
  });
  return copy;
};

const bundled = bundle(
  new Map([...published].map(([stem, schema]) => [stem, wholeNumbers(schema)])),
  (line) => {
    throw new Error(line);
  },
);

/** One schema held to one declaration: a whole file, or one entry of its `$defs`. */
type Target = {
  readonly name: string;
  readonly stem: string;
  readonly def: string | undefined;
  readonly declaration: Declaration;
  readonly schema: JO;
  readonly file: JO;
  readonly reading: string;
};

const targets: Target[] = [...published].flatMap(([stem, file]) => {
  const module = MODULES[stem];
  if (module === undefined) return [];
  const defs = Object.entries((file.$defs ?? {}) as Record<string, JO>);
  return [
    {
      name: stem,
      stem,
      def: undefined,
      declaration: module.root,
      schema: file,
      file,
      reading: stem,
    },
    ...defs.flatMap(([def, schema]) => {
      const declaration = module.defs[def];
      return declaration === undefined
        ? []
        : [
            {
              name: `${stem}#${def}`,
              stem,
              def,
              declaration,
              schema,
              file,
              reading: `${stem}__${def}`,
            },
          ];
    }),
  ];
});

// ---- the documents of the examples ----

type Doc = { where: string; stem: string; value: J };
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
function envelopeDocs(where: string, value: J, answersSchema: boolean): Doc[] {
  const stem = answersSchema && isObject(value) && value.ok === true ? "catalog" : "envelope";
  const docs: Doc[] = [{ where, stem, value }];
  if (
    isObject(value) &&
    isObject(value.meta) &&
    batchOutputs.has(String(value.meta.output)) &&
    isObject(value.data)
  )
    docs.push({ where: `${where}/data`, stem: "batch-report", value: value.data });
  return docs;
}

/** The `data:` lines of each event of a server-sent stream, JSON. */
const sseLines = (body: string): J[] =>
  body.split("\n\n").flatMap((block) => {
    const data = block
      .split("\n")
      .filter((l) => l.startsWith("data: "))
      .map((l) => l.slice(6));
    return data.length ? [JSON.parse(data.join("\n")) as J] : [];
  });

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
          docs.push({ where, stem: "stream-line", value: doc });
        else docs.push(...envelopeDocs(where, doc, answersSchema));
      });
    } else if (binding === "http") {
      const body = res.body;
      // a failure body is the envelope with the RFC 9457 members beside it, as scripts/check.ts reads it
      const answer =
        isObject(body) && isObject(body.error) && typeof body.type === "string"
          ? omit(body, ["type", "title", "status", "detail", "instance"])
          : body;
      const answersSchema = /\/schema(\/|$)/.test(String(req.path).split("?")[0] ?? "");
      if (typeof body === "string")
        sseLines(body).forEach((line, i) =>
          docs.push({ where: `${at}/response/body/data/${i}`, stem: "stream-line", value: line }),
        );
      else if (isObject(answer) && Object.hasOwn(answer, "ok"))
        docs.push(...envelopeDocs(`${at}/response/body`, answer, answersSchema));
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

/** The wire documents of an example file. Core `input-*` documents follow an operation's derived `Input`, no contract shape. */
function fileDocs(binding: string, path: string, name: string): Doc[] {
  if (name.endsWith(".ndjson"))
    return readFileSync(path, "utf8")
      .split("\n")
      .filter((l) => l.length)
      .map((l, i) => ({ where: `/${i}`, stem: "stream-line", value: JSON.parse(l) as J }));
  const doc = readJson(path);
  if (name.startsWith("input-"))
    return binding === "core" ? [] : [{ where: "", stem: "cli-input", value: doc }];
  if (binding === "core")
    return name.startsWith("schema-")
      ? [{ where: "", stem: "catalog", value: doc }]
      : envelopeDocs("", doc, false);
  return isObject(doc) ? exchangeDocs(binding, doc) : [];
}

// core/accepted/: documents that must pass, whose catalog scripts/check.ts judges with each in place of its counterpart
const examples: ExampleFile[] = ["core", "cli", "http", "mcp"]
  .flatMap((binding) => [
    { binding, sub: "" },
    { binding, sub: "invalid/" },
    ...(binding === "core" ? [{ binding, sub: "accepted/" }] : []),
  ])
  .flatMap(({ binding, sub }) =>
    jsonFiles(join(EXAMPLES, binding, sub)).map((name) => ({
      rel: `${binding}/${sub}${name}`,
      invalid: sub === "invalid/",
      docs: fileDocs(binding, join(EXAMPLES, binding, sub, name), name),
    })),
  );

// ---- documents built from a schema ----

/** The files the declarations emit: a second source of documents, so that a value only a declaration lists has one. */
const emitted = new Map(
  [
    ...emit(
      Object.entries(MODULES).map(([stem, { root, defs }]) => ({
        path: `schema/${stem}.schema.json`,
        id: `https://atip.chorok.dev/2/${stem}.schema.json`,
        root,
        defs,
      })),
    ).values(),
  ].map((schema) => [String(schema.$id), schema]),
);

/** The strings a constrained string is picked from. */
const strings = new Set(["x", "x-own", "a".repeat(64)]);
for (const schema of [...published.values(), ...emitted.values()])
  walkSchemas(schema, (node) => {
    for (const value of [node.const, ...(Array.isArray(node.enum) ? node.enum : [])])
      if (typeof value === "string") strings.add(value);
  });
const collect = (node: J): void => {
  if (typeof node === "string") strings.add(node);
  else if (Array.isArray(node)) node.forEach(collect);
  else if (isObject(node)) Object.values(node).forEach(collect);
};
for (const file of examples) for (const doc of file.docs) collect(doc.value);

const byId = new Map([...published.values()].map((schema) => [String(schema.$id), schema]));

/** `one` with the members of `other`, member by member into the objects both hold. */
const merge = (one: J, other: J): J => {
  if (!isObject(one) || !isObject(other)) return other;
  const out: JO = { ...one };
  for (const [name, value] of Object.entries(other))
    out[name] = Object.hasOwn(out, name) ? merge(out[name]!, value) : value;
  return out;
};

const built = new Map<JO, J[]>();

/**
 * Values of the shape of `schema`, a schema of the file `file` of the set `files`, the plainest first: each alternative,
 * each listed value, the required members alone, each optional member, every member, and what a `not` forbids. Empty when
 * `schema` constrains nothing. A schema inside itself adds nothing the second time.
 */
function build(schema: J | undefined, file: JO, files: ReadonlyMap<string, JO>): J[] {
  if (!isObject(schema)) return [];
  const known = built.get(schema);
  if (known !== undefined) return known;
  built.set(schema, []);
  const beside: J[][] = [];
  if (typeof schema.$ref === "string") {
    const [id = "", fragment = ""] = schema.$ref.split("#");
    const home = id === "" ? file : files.get(id)!;
    const target = fragment === "" ? home : (home.$defs as JO)[fragment.slice("/$defs/".length)];
    // the referred definition is judged by itself: its plainest and its fullest value stand for it here
    const all = build(target, home, files);
    beside.push(all.length > 1 ? [all[0]!, all.at(-1)!] : all);
  }
  for (const one of (schema.allOf ?? []) as J[]) beside.push(build(one, file, files));
  const alternatives = (schema.oneOf ?? schema.anyOf ?? []) as J[];
  beside.push(alternatives.flatMap((one) => build(one, file, files)));
  const conjuncts = [ofKeywords(schema, file, files), ...beside].filter(
    (values) => values.length > 0,
  );
  let out = conjuncts[0] ?? [];
  if (conjuncts.length > 1) {
    const base = conjuncts.reduce<J>((all, values) => merge(all, values[0]!), {});
    out = [base, ...conjuncts.flatMap((values) => values.map((value) => merge(base, value)))];
  }
  const forbidden = build(schema.not, file, files);
  if (forbidden.length > 0) {
    const base = out[0] ?? "x";
    out = [base, ...out.slice(1), ...forbidden.map((value) => merge(base, value))];
  }
  built.set(schema, out);
  return out;
}

/** The values the keywords of `schema` itself describe. */
function ofKeywords(schema: JO, file: JO, files: ReadonlyMap<string, JO>): J[] {
  if (schema.const !== undefined) return [schema.const];
  if (Array.isArray(schema.enum)) return schema.enum;
  const types =
    schema.type ??
    (schema.properties || schema.required ? "object" : (schema.items && "array") || []);
  return [types].flat().flatMap((type): J[] => {
    const values = (one: J | undefined): J[] => {
      const all = build(one, file, files);
      return all.length > 0 ? all : ["x"];
    };
    switch (type) {
      case "object": {
        const properties = (schema.properties ?? {}) as JO;
        const least: JO = Object.fromEntries(
          ((schema.required ?? []) as string[]).map((name) => [name, values(properties[name])[0]!]),
        );
        const names = Object.keys(properties);
        const keys = build(schema.propertyNames, file, files).filter(
          (key) => typeof key === "string",
        );
        const others = [
          ...(isObject(schema.additionalProperties)
            ? [["x", schema.additionalProperties] as const]
            : []),
          ...Object.entries((schema.patternProperties ?? {}) as JO).map(
            ([pattern, one]) => [sample({ pattern })[0]!, one] as const,
          ),
        ];
        return [
          least,
          ...names.flatMap((name) =>
            values(properties[name]).map((value) => ({ ...least, [name]: value })),
          ),
          ...others.flatMap(([key, one]) =>
            values(one).map((value) => ({ ...least, [keys[0] ?? key]: value })),
          ),
          ...keys.map((key) => ({ ...least, [key]: values(others[0]?.[1])[0]! })),
          Object.fromEntries(names.map((name) => [name, values(properties[name])[0]!])),
        ];
      }
      case "array": {
        const items = values(schema.items);
        const length = Number(schema.minItems ?? 1);
        // distinct items where there are some, for `uniqueItems`
        const filled = items.map((item) => {
          const list = [item, ...items.filter((other) => other !== item)].slice(0, length);
          while (list.length < length) list.push(item);
          return list;
        });
        return [...filled, []];
      }
      case "string":
        return sample(schema);
      case "integer":
      case "number":
        return [
          typeof schema.exclusiveMinimum === "number"
            ? schema.exclusiveMinimum + 1
            : Number(schema.minimum ?? 0),
        ];
      case "boolean":
        return [true, false];
      default:
        return [null];
    }
  });
}

/** Two strings of the pool that the keywords of a string schema take. */
function sample(schema: JO): string[] {
  const pattern = typeof schema.pattern === "string" ? new RegExp(schema.pattern, "u") : undefined;
  const found: string[] = [];
  for (const one of strings) {
    const length = [...one].length;
    if (
      (pattern?.test(one) ?? true) &&
      length >= Number(schema.minLength ?? 0) &&
      length <= Number(schema.maxLength ?? Infinity)
    )
      found.push(one);
    if (found.length === 2) break;
  }
  return found.length > 0 ? found : ["x"];
}

// ---- one-step changes ----

/** The member names the schemas declare; any other member name is data, and its place is `*`. */
const declared = new Set<string>();
for (const schema of published.values())
  walkSchemas(schema, (node) => {
    if (isObject(node.properties))
      for (const name of Object.keys(node.properties)) declared.add(name);
  });

/** The members of an object that select a branch of its schema. */
const SELECTORS = ["kind", "valueType", "rule", "ok", "status", "type"];
const branchOf = (node: JO): string =>
  SELECTORS.map((name) =>
    name in node ? `{${name}=${String(node[name]).slice(0, 24)}}` : "",
  ).join("");

/**
 * How many of the last steps to a value name its place. A definition is met under many ancestors; its own documents are
 * judged by its own test, so a longer path would only change the same definition again.
 */
const STEPS = 2;

/** Visits `node` and every value inside it: its last steps with the branches on them, its plain path, and its change. */
function walkValues(
  node: J,
  steps: ReadonlyArray<string>,
  path: string,
  replace: (to: J) => J,
  visit: (node: J, steps: ReadonlyArray<string>, path: string, replace: (to: J) => J) => boolean,
): void {
  if (!visit(node, steps, path, replace)) return;
  const near = steps.slice(1 - STEPS);
  if (Array.isArray(node))
    node.forEach((item, at) =>
      walkValues(item, [...near, "[]"], `${path}[]`, (to) => replace(node.with(at, to)), visit),
    );
  else if (isObject(node)) {
    const branch = branchOf(node);
    for (const [name, member] of Object.entries(node)) {
      const key = `/${declared.has(name) ? name : "*"}`;
      walkValues(
        member,
        [...near, `${branch}${key}`],
        `${path}${key}`,
        (to) => replace({ ...node, [name]: to }),
        visit,
      );
    }
  }
}

/** `node` with each array cut to its first two items and those that hold a place of their own: a change needs no more. */
function shorten(node: J): J {
  if (isObject(node))
    return Object.fromEntries(Object.entries(node).map(([name, one]) => [name, shorten(one)]));
  if (!Array.isArray(node)) return node;
  const seen = new Set<string>();
  return node.map(shorten).filter((item, at) => {
    let adds = false;
    walkValues(
      item,
      [],
      "",
      (to) => to,
      (value, steps) => {
        const place = `${steps.join("")}${isObject(value) ? branchOf(value) : ""}`;
        adds ||= !seen.has(place);
        seen.add(place);
        return true;
      },
    );
    return at < 2 || adds;
  });
}

/** One value of every JSON type. */
const EVERY_TYPE: J[] = [null, true, 0, "x", [], {}];
const NUMBERS = [-1, 1, 0.5, -1.5, 1e300, -0];
// past the length limits of the schemas in code points, and within them in code points but past them in code units
const LONG = ["", "a".repeat(65), "a".repeat(1025), "😀".repeat(64), "😀".repeat(600)];

/**
 * Gives `judge` every seed and its one-step changes, each change once for each place: on the shortest accepted seed that
 * has the place, else on the shortest one, because a change to a rejected document seldom changes its verdict. A place
 * that takes a value of every JSON type is free: nothing below it is changed.
 */
function mutate(seeds: J[], judge: (value: J) => boolean): void {
  const ordered = [...new Map(seeds.map((value) => [JSON.stringify(value), value]))]
    .map(([text, seed]) => {
      const value = shorten(seed);
      const size = JSON.stringify(value).length;
      const valid = judge(seed);
      return { value, size, valid: size === text.length ? valid : judge(value) };
    })
    .toSorted((a, b) => Number(b.valid) - Number(a.valid) || a.size - b.size);

  // what each path has held anywhere: the strings, and the members beside one another
  const held = new Map<string, Set<string>>();
  const members = new Map<string, Map<string, J>>();
  for (const { value } of ordered)
    walkValues(
      value,
      [],
      "",
      (to) => to,
      (node, _steps, path) => {
        if (typeof node === "string") held.set(path, (held.get(path) ?? new Set()).add(node));
        if (!isObject(node)) return true;
        const known = members.get(path) ?? new Map<string, J>();
        members.set(path, known);
        for (const [name, member] of Object.entries(node))
          if (declared.has(name) && !known.has(name)) known.set(name, member);
        return true;
      },
    );

  const done = new Set<string>();
  const free = new Set<string>();
  for (const { value } of ordered)
    walkValues(
      value,
      [],
      "",
      (to) => to,
      (node, steps, path, replace) => {
        // the branch an object selects tells its changes apart, as it does the places below it
        const at = `${steps.join("")}${isObject(node) ? branchOf(node) : ""}`;
        const change = (kind: string, to: () => J) => {
          const id = `${at} ${kind}`;
          if (done.has(id)) return;
          done.add(id);
          judge(replace(to()));
        };
        if (!done.has(`${at} types`)) {
          done.add(`${at} types`);
          if (EVERY_TYPE.map((other) => judge(replace(other))).every(Boolean)) free.add(at);
        }
        if (typeof node === "boolean") change("negated", () => !node);
        else if (typeof node === "number")
          NUMBERS.forEach((other, i) => change(`number ${i}`, () => other));
        else if (typeof node === "string") {
          const near = [`${node}\n`, ` ${node}`, `-${node}`, node.toUpperCase()];
          [...near, ...LONG].forEach((other, i) => change(`string ${i}`, () => other));
          for (const other of [...held.get(path)!].slice(0, 16))
            change(`held ${other}`, () => other);
        } else if (Array.isArray(node)) {
          if (node.length > 0) {
            change("first item twice", () => [...node, node[0]!]);
            change("first item alone", () => [node[0]!]);
          }
          change("wrapped", () => [node]);
        } else if (isObject(node)) {
          for (const name of Object.keys(node))
            change(`without ${declared.has(name) ? name : "*"}`, () => omit(node, [name]));
          // a new member holds what another holds, so that its name alone can be at fault
          const other = Object.values(node)[0] ?? 1;
          for (const name of ["zz", "x-zz", "X-zz", "x-"])
            change(`with ${name}`, () => ({ ...node, [name]: other }));
          for (const [name, member] of members.get(path)!)
            if (!(name in node)) change(`with ${name}`, () => ({ ...node, [name]: member }));
        }
        return !free.has(at);
      },
    );
}

// ---- the decoder against the published file ----

let documents = 0;
const started = performance.now();
afterAll(() => {
  console.log(
    `decoder parity: ${documents} documents in ${((performance.now() - started) / 1000).toFixed(1)} s`,
  );
});

test("every published file and every $defs entry of it has its declaration", () => {
  expect([...published.keys()]).toEqual(Object.keys(MODULES).toSorted());
  for (const [stem, file] of published)
    expect(Object.keys((file.$defs ?? {}) as JO).toSorted(), stem).toEqual(
      Object.keys(MODULES[stem]!.defs).toSorted(),
    );
});

describe("the decoder gives the published file's verdict", () => {
  for (const target of targets)
    test(
      target.name,
      () => {
        const reading = compile({ $ref: `#/$defs/${target.reading}` }, bundled);
        const accepts = (value: J) => reading.safeParse(value).success;
        // `@monotide/atip/validate` is the decoder of a whole file that has a function there
        const validate = VALIDATE[target.name];
        const problems = validate ?? ((value: J) => wireProblems(target.declaration, value));
        const differing: string[] = [];
        const file = emitted.get(String(target.file.$id))!;
        const schema = target.def === undefined ? file : (file.$defs as JO)[target.def];
        const seeds = [
          ...build(target.schema, target.file, byId),
          ...build(schema, file, emitted),
          ...examples.flatMap((example) =>
            example.docs.flatMap((doc) => (doc.stem === target.name ? [doc.value] : [])),
          ),
        ];
        mutate(seeds, (value) => {
          documents++;
          const expected = accepts(value);
          const found = problems(value);
          if ((found.length === 0) !== expected && differing.length < 5)
            differing.push(
              `the decoder ${expected ? `rejects (${found.slice(0, 3).join("; ")})` : "accepts"} ${JSON.stringify(value).slice(0, 600)}`,
            );
          return expected;
        });
        expect(differing).toEqual([]);
      },
      // the catalog's root takes several times bun's default 5 s on a shared runner
      60_000,
    );
});

// ---- the verdicts of scripts/check.ts ----

// check's verdict on an invalid example is the rule its directory's EXPECTED.tsv names: check itself, run by
// scripts/validate.sh, fails on any other. These rules are the rejections of a contract schema.
const CONTRACT_RULE = /^(?:shape\.|name\.grammar$)/;

test("every example has the verdict scripts/check.ts gives it", () => {
  const rules = new Map<string, string>(
    ["core", "cli", "http", "mcp"].flatMap((binding) =>
      readFileSync(join(EXAMPLES, binding, "invalid", "EXPECTED.tsv"), "utf8")
        .split("\n")
        .filter((line) => line.includes("\t"))
        .map((line) => {
          const [name, rule = ""] = line.split("\t");
          return [`${binding}/invalid/${name}`, rule] as const;
        }),
    ),
  );
  let contract = 0;
  const wrong = examples.flatMap((file) => {
    const rejected = file.docs.filter(
      (doc) => wireProblems(MODULES[doc.stem]!.root, doc.value).length > 0,
    );
    if (!file.invalid)
      return rejected.map(
        (doc) => `${file.rel}${doc.where}: check accepts it, the decoder does not`,
      );
    const rule = rules.get(file.rel);
    if (rule === undefined) return [`${file.rel}: EXPECTED.tsv names no rule`];
    if (!CONTRACT_RULE.test(rule)) return [];
    contract++;
    return rejected.length === 0 ? [`${file.rel}: no document is rejected, check: ${rule}`] : [];
  });
  expect(wrong).toEqual([]);
  expect(contract).toBeGreaterThan(0);
});

describe("the JSON pointer pattern (RFC 6901 3)", () => {
  const patterns = new Set<string>();
  for (const schema of published.values())
    walkSchemas(schema, (node) => {
      if (typeof node.pattern === "string" && node.pattern.includes("~[01]"))
        patterns.add(node.pattern);
    });
  const [source, ...others] = [...patterns];
  const pattern = new RegExp(String(source), "u");
  const verdicts = (field: string) => [
    pattern.test(field),
    wireProblems(Wire.warning, { code: "NOTED", message: "noted", field }).length === 0,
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
    const before = performance.now();
    expect(verdicts(`${"/".repeat(40)}~`)).toEqual([false, false]);
    expect(performance.now() - before).toBeLessThan(100);
  });
});
