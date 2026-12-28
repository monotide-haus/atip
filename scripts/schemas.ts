// Writes the repository's JSON Schema files from their declarations in Effect Schema: the ten wire shapes of
// packages/atip/src/wire/ and the five repository schemas of scripts/schemas/. It also writes the ten as the module
// packages/atip/src/contract-schemas.gen.ts, which the package bundles into a derived OpenAPI document and git ignores: the
// published package holds no schema/, and Node, Bun and a worker all load a module the same way.
//
//   bun run scripts/schemas.ts               writes every schema file and the module
//   bun run scripts/schemas.ts --module      writes the module alone (the package's script `generate` runs it)
//   bun run scripts/schemas.ts --check       writes nothing; fails on a file that differs, is missing or has no
//                                            declaration, and on a decision index decisions.schema.json's declaration refuses
//   bun run scripts/schemas.ts --self-test   proves those failures on a copy
//
// Every file is emitted before any file is written, so a declaration that cannot be named or emitted changes nothing.
import { existsSync, mkdirSync, mkdtempSync, readdirSync, readFileSync, rmSync, writeFileSync } from "node:fs"
import { tmpdir } from "node:os"
import { dirname, join } from "node:path"
import { Schema } from "effect"
import * as batchReport from "../packages/atip/src/wire/batch-report.ts"
import * as catalog from "../packages/atip/src/wire/catalog.ts"
import * as cliInput from "../packages/atip/src/wire/cli-input.ts"
import * as envelope from "../packages/atip/src/wire/envelope.ts"
import * as error from "../packages/atip/src/wire/error.ts"
import * as guide from "../packages/atip/src/wire/guide.ts"
import { wireProblems } from "../packages/atip/src/wire/index.ts"
import * as registryEntry from "../packages/atip/src/wire/registry-entry.ts"
import * as step from "../packages/atip/src/wire/step.ts"
import * as streamLine from "../packages/atip/src/wire/stream-line.ts"
import * as warningEntry from "../packages/atip/src/wire/warning-entry.ts"
import * as cliSnapshot from "./schemas/cli-snapshot.ts"
import * as decisions from "./schemas/decisions.ts"
import { type Document, emit } from "./schemas/emit.ts"
import * as registries from "./schemas/registries.ts"
import * as specHeader from "./schemas/spec-header.ts"
import * as status from "./schemas/status.ts"

const repo = join(import.meta.dir, "..")
const MODULE = "packages/atip/src/contract-schemas.gen.ts"

const wire = { "batch-report": batchReport, catalog, "cli-input": cliInput, envelope, error, guide, "registry-entry": registryEntry, step, "stream-line": streamLine, "warning-entry": warningEntry }

/** The fifteen schema files, at their published paths. */
const documents: ReadonlyArray<Document> = [
  ...Object.entries(wire).map(([name, { root, defs }]) => ({ path: `schema/${name}.schema.json`, id: `https://atip.chorok.dev/2/${name}.schema.json`, root, defs })),
  { path: "decisions/decisions.schema.json", ...decisions },
  { path: "docs/atip.cli.schema.json", ...cliSnapshot },
  { path: "spec/ATIP-0000.header.schema.json", ...specHeader },
  { path: "spec/registries.schema.json", ...registries },
  { path: "spec/status.schema.json", ...status },
]

/** The text of every schema file, by its path from the repository root. */
const generate = (from: ReadonlyArray<Document>): Map<string, string> =>
  new Map([...emit(from)].map(([path, schema]) => [path, `${JSON.stringify(schema, null, 2)}\n`]))

/** The text of the module: the files of schema/, by stem. */
function moduleOf(files: ReadonlyMap<string, string>): string {
  const entries = Object.keys(wire).map((name) => `  ${JSON.stringify(name)}: ${files.get(`schema/${name}.schema.json`)!.trimEnd().replaceAll("\n", "\n  ")},`)
  return `// Written by \`bun run scripts/schemas.ts\` from the declarations in ./wire/; ignored by git. The contract's JSON Schemas by file stem.
import type { JsonObject } from "./json.ts";

export const CONTRACT_SCHEMAS: Readonly<Record<string, JsonObject>> = {
${entries.join("\n")}
};
`
}

function write(root: string, files: ReadonlyMap<string, string>): void {
  for (const [path, text] of files) {
    mkdirSync(dirname(join(root, path)), { recursive: true })
    writeFileSync(join(root, path), text)
  }
}

/** Every schema file in the directories the generator writes to, as paths from `root`. */
const schemaFiles = (root: string): string[] =>
  [...new Set(documents.map(({ path }) => dirname(path)))].flatMap((directory) =>
    readdirSync(join(root, directory))
      .filter((name) => name.endsWith(".schema.json"))
      .sort()
      .map((name) => join(directory, name)),
  )

/** One line for each schema file of `root` that is not what its declaration writes. */
function check(root: string): string[] {
  const files = generate(documents)
  const problems: string[] = []
  for (const [path, text] of files) {
    if (!existsSync(join(root, path))) problems.push(`${path}: is missing`)
    else if (readFileSync(join(root, path), "utf8") !== text) problems.push(`${path}: differs from what its declaration writes`)
  }
  for (const path of schemaFiles(root)) if (!files.has(path)) problems.push(`${path}: has no declaration`)
  return problems
}

function selfTest(): number {
  const copy = mkdtempSync(join(tmpdir(), "atip-schemas-"))
  let failed = 0
  const expect = (name: string, holds: boolean, got: unknown) => {
    if (holds) console.log(`ok    ${name}`)
    else {
      failed++
      console.log(`FAIL  ${name}: ${JSON.stringify(got)}`)
    }
  }
  /** The check of the copy names `path`, and nothing else. */
  const names = (name: string, path: string) => {
    const problems = check(copy)
    expect(name, problems.length === 1 && problems[0]!.startsWith(`${path}: `), problems)
  }
  const snapshot = () => JSON.stringify(schemaFiles(copy).map((path) => [path, readFileSync(join(copy, path), "utf8")]))
  const files = generate(documents)
  try {
    write(copy, files)
    const clean = check(copy)
    expect("a fresh copy passes", clean.length === 0, clean)

    // one file of each directory the generator writes to
    const kinds = new Map(schemaFiles(copy).map((path) => [dirname(path), path]))
    for (const path of kinds.values()) {
      const bytes = readFileSync(join(copy, path))
      bytes[bytes.indexOf('"') + 1]! ^= 1
      writeFileSync(join(copy, path), bytes)
      names(`one byte edited in ${path} is named`, path)
      write(copy, files)
    }

    const [removed] = kinds.values()
    rmSync(join(copy, removed!))
    names(`${removed} removed is named`, removed!)
    write(copy, files)

    const added = "schema/added.schema.json"
    writeFileSync(join(copy, added), "{}\n")
    names(`${added} added is named`, added)
    rmSync(join(copy, added))

    type Loop = { readonly next?: Loop }
    const loop: Schema.Codec<Loop> = Schema.suspend(() => Schema.Struct({ next: Schema.optionalKey(loop) }))
    const bad = {
      "cannot be named": Schema.Struct({ loop }),
      "cannot be emitted": Schema.Struct({ when: Schema.Date }),
    }
    // an edited file a write would restore: it shows that the failed run wrote nothing
    writeFileSync(join(copy, removed!), "edited\n")
    const before = snapshot()
    for (const [reason, root] of Object.entries(bad)) {
      let message = ""
      try {
        write(copy, generate([...documents, { path: "schema/undeclared.schema.json", id: "https://example.com/undeclared", root, defs: {} }]))
      } catch (thrown) {
        message = String(thrown)
      }
      expect(`a declaration that ${reason} fails the run by its name`, message.includes(`undeclared: ${reason}`), message)
      expect(`and no file changes`, snapshot() === before, "the copy changed")
    }
  } finally {
    rmSync(copy, { recursive: true, force: true })
  }
  return failed
}

function main(): void {
  const [mode, ...more] = process.argv.slice(2)
  if (more.length > 0 || (mode !== undefined && mode !== "--module" && mode !== "--check" && mode !== "--self-test")) {
    console.error("Usage: bun run scripts/schemas.ts [--module | --check | --self-test]")
    process.exit(2)
  }
  if (mode === "--self-test") {
    process.exit(selfTest() === 0 ? 0 : 1)
  }
  if (mode !== "--check") {
    const files = generate(documents)
    const module = new Map([[MODULE, moduleOf(files)]])
    write(repo, mode === "--module" ? module : new Map([...files, ...module]))
    return
  }
  const index = JSON.parse(readFileSync(join(repo, "decisions", "decisions.json"), "utf8")) as unknown
  const problems = [...check(repo), ...wireProblems(decisions.root, index).map((problem) => `decisions/decisions.json: ${problem}`)]
  for (const problem of problems) console.log(`FAIL  ${problem}`)
  if (problems.length > 0) {
    console.error("scripts/schemas.ts: edit the declaration, not the generated file, and run `bun run scripts/schemas.ts`")
    process.exit(1)
  }
  console.log(`ok    ${documents.length} schema files are what their declarations write`)
}

if (import.meta.main) main()
