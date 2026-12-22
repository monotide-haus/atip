// The status of this repository, on its own status schema (spec/status.schema.json).
//
//   bun scripts/status.ts --write     collect, then render: writes spec/status.json and spec/STATUS.md from the specifications,
//                                     MINORS.md, the manifests, the canon section and the run of the checker that the file holds.
//                                     It asks canon (`bun x` reaches the pinned canon) only when a canon input changed since the
//                                     stored section was made, and builds nothing: a PR that changes specifications runs it.
//   bun scripts/status.ts --run       builds and runs the checker against atip (`cargo build`, then `atip check` with the built
//                                     binary first on PATH, as the CI job "atip check of atip" does), stores the run when it
//                                     passed, then does what --write does: a release PR runs it.
//   bun scripts/status.ts --check     what scripts/validate.sh runs, offline: spec/status.json validates against the vendored
//                                     schema, its stored run is well formed, a fresh collect (with the canon section and the run
//                                     the file holds) equals it, and a fresh render of it equals spec/STATUS.md
//   bun scripts/status.ts --render    prints the page of spec/status.json (it reads nothing else)
//
// `collect` reads the headers of spec/ATIP-*.md, spec/MINORS.md, the manifests of the Cargo workspace and of the TypeScript
// package and the canon section. The run of the checker is the one spec/status.json holds, from the last --run: a run is
// older than the head until someone refreshes it (a release PR at least), and the page says which checker version made it.
// `render` reads spec/status.json only.
import { createHash } from "node:crypto"
import { existsSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs"
import { tmpdir } from "node:os"
import { delimiter, dirname, join, resolve } from "node:path"
import { type JO, type Json, validate } from "./specs.ts"

const repo = join(import.meta.dir, "..")
const statusFile = "spec/status.json"
const pageFile = "spec/STATUS.md"
const schemaFile = "spec/status.schema.json"
const minorsFile = "spec/MINORS.md"
const cargoFile = "Cargo.toml"
const npmFile = "packages/atip/package.json"
const fixtureFile = "crates/atip-check/tests/self/atip.fixture.json"
const generatedBy = { name: "atip-status", version: "3.0.0" }
// The canon this repository is on, and the `statusVersion` of its `canon status --json` that this collector reads.
const canonVersion = "0.57.0"
const canonStatusVersion = 4
const regenerate = "run bun scripts/status.ts --write"
const refreshRun = "run bun scripts/status.ts --run"
// The run of the CI job "atip check of atip (ATIP 2.0 CLI L2)", whose result the states of the rows come from.
const checkArgs = ["--bin", "atip", "--fixture", fixtureFile, "--level", "L2", "--deep"]
const checkCommand = `atip check ${checkArgs.join(" ")}`

const statuses = ["draft", "candidate", "stable", "deprecated", "withdrawn"] as const
const levels = ["L0", "L1", "L2"] as const
// The run states of the shared schema, in canon's words.
const states = ["passed", "failed", "uncovered"] as const
// A part of the specifications is a layer of the page. A specification with `wire: none` is governance, outside the contract: its
// layer has no counts.
const layers = [
  { id: "core", part: "Core" },
  { id: "cli", part: "CLI binding" },
  { id: "http", part: "HTTP binding" },
  { id: "mcp", part: "MCP binding" },
  { id: "governance", part: "Governance" },
] as const

const stateKey = "**State**: `passed` = at least one check that cites the specification ran and passed, and none that cites it failed or is unprovided; `failed` = a check that cites it failed; `uncovered` = no check of it ran (none cites it, or the checks that cite it do not apply to atip). **Checks** is `passed/cited`, with the checks that did not run after it."

const readingGuide = [
  "- **State** comes from the checker's own run against atip (`atip check` at L2, deep, command line binding: the CI job \"atip check of atip\"); the key is above the layer summary. It says that checks cite the specification and passed, not that every sentence of it is checked.",
  "- **Checks** is `passed/cited`: how many of the checks that cite the specification passed, out of all that cite it, or `not cited` when none does. A check that does not apply to atip (the tool does not offer the feature, such as dry runs) or that could not be proved is named after it, as `not run`.",
  "- **Status** is the status in the specification's own header (`draft`, `candidate`, `stable`, `deprecated`, `withdrawn`). **Level** is the conformance level of its body; individual rules can name another level (see [Levels](LEVELS.md)). **Requirement** says whether a party the specification binds may omit it (`optional`) or not (`mandatory`). **Revision** is the latest revision of the header.",
  "- The layer summary counts the specifications of each layer: `12/30` is 12 of the 30 specifications of the layer. Governance, the specifications outside the `atip/2` contract (`wire: none`), is not counted.",
  "- An open minor closes when all its listed specifications are `candidate` ([D61](../decisions/D61-release-as-draft.md)). Each open minor is counted from [MINORS.md](MINORS.md).",
  "- The packages are the published crates of the Cargo workspace, where `publish` is read through `workspace.package` for a crate that says `publish.workspace = true`, and the npm package. A crate that is not published is left out. `atip-check` takes its state from the run above, since the run checks its binary; the other packages have none, because nothing here records a verification result for them.",
  "- The run is kept in `x-checkRun` of [status.json](status.json), stamped with the version of `atip-check` that ran, and refreshed only by `bun scripts/status.ts --run`, which builds the checker and refuses a run that did not pass. `--write` keeps it. It may be older than the head: `scripts/validate.sh` does not ask for a new run when a crate changes, so a release PR refreshes it (README, Releases).",
  "- What changed is read with `git diff <rev> -- spec/status.json`. The history of the specifications is in [CHANGES.md](CHANGES.md) and the decisions are in `decisions/`.",
]

type Level = (typeof levels)[number]
type State = (typeof states)[number]
type SpecHeader = {
  id: string
  title: string
  wire: string
  status: (typeof statuses)[number]
  requirement: string
  binds: string[]
  "x-level"?: Level
  revisions: { rev: string }[]
}
type Spec = { file: string; header: SpecHeader; part: string; revision: string }
type Package = { name: string; version: string; dir: string; manifest: string }
type OpenMinor = { wire: string; minor: string; total: number; candidates: number }
type Check = { id: string; strength: string; result: string; rules: string[] }
/** The result of the run of the checker, as `atip check --json` printed it, less what the fixture says. */
type CheckRun = { command: string; checkerVersion: string; binding: string; level: string; contractVersion: string; mode: string; passed: boolean; checks: Check[] }
/** The checks that cite a row, by result. */
type Verification = { checks: number; passed: number; failed: number; unprovided: number; unsupported: number; entailed: number }
type Row = {
  kind: string
  id: string
  title: string
  status: State | null
  level?: Level
  requirement?: string
  revision?: string
  part?: string
  file?: string
  binds?: string[]
  specStatus?: string
  "x-wire"?: string
  "x-version"?: string
  "x-manifest"?: string
  "x-verification"?: Verification
}
type Denominator = { label: string; num: number; den: number; group?: string }
type Layer = { id: string; title: string; denominators: Denominator[]; rows: Row[] }
type OpenRow = { id: string; question: string; answer: string; waitsOn: string; touches: string[] }
type CanonChange = { change: string; brief: string | null; ticket: number | null; approvedAt: string | null }
type CanonSubject = {
  id: string
  status: string
  scenarios: number
  evidenced: number
  reviewed: number
  divergent: number
  openBlockers: number
  changes: CanonChange[]
}
type Canon = { version: string; statusVersion: number; subjects: CanonSubject[]; scenarios: Record<string, string>; reviewedScenarios: string[]; inputsDigest: string }
type Status = {
  $schema: "status.schema.json"
  schemaVersion: 3
  generatedBy: { name: string; version: string }
  readingGuide: string[]
  canon: Canon
  "x-checkRun": CheckRun
  repository: { layers: Layer[]; open: OpenRow[]; "x-minors": OpenMinor[] }
}

const fail = (message: string): never => {
  throw new Error(message)
}
const read = (file: string) => readFileSync(join(repo, file), "utf8")
const sha256 = (bytes: string | Uint8Array) => createHash("sha256").update(bytes).digest("hex")
const row = (cells: readonly (string | number)[]) => `| ${cells.join(" | ")} |`
const table = (head: readonly string[]) => [row(head), row(head.map(() => "---"))]
const cellText = (text: string) => text.replace(/\|/g, "\\|").replace(/\s*\n\s*/g, " ")

// ---- collect ----

function readSpec(file: string, text: string): Spec {
  const yaml = /^---\n([\s\S]*?)\n---\n/.exec(text)?.[1]
  if (yaml === undefined) return fail(`${file}: no YAML front matter`)
  // The checked headers give the wire, but not the binding. Binding specs have a cli-, http- or mcp- slug.
  const header = Bun.YAML.parse(yaml) as SpecHeader
  const binding = /^spec\/ATIP-\d{4}-(cli|http|mcp)-/.exec(file)?.[1]
  const part = header.wire === "none" ? "Governance" : binding === undefined ? "Core" : `${binding.toUpperCase()} binding`
  const revision = header.revisions.at(-1)?.rev ?? fail(`${file}: no revision`)
  return { file, header, part, revision }
}

function readMinors(text: string): OpenMinor[] {
  return text.split(/^## /m).slice(1).map((section) => {
    const heading = /^`([^`]+)`, minor `(\d+\.\d+)`\n/.exec(section)
    if (heading === null) return fail(`${minorsFile}: expected a wire and minor heading`)
    const [, wire = "", minor = ""] = heading
    let total = 0
    let candidates = 0
    for (const [, status] of section.matchAll(/^\| `ATIP-\d{4}` \| [\d.]+ \| (\w+) \|/gm)) {
      total++
      if (status === "candidate") candidates++
    }
    return { wire, minor, total, candidates }
  })
}

type Publish = boolean | string[] | { workspace: true }
type CargoManifest = { workspace?: { members?: string[]; package?: { publish?: Publish } }; package?: { name: string; version?: string | { workspace: true }; publish?: Publish } }

/** The members of the Cargo workspace that are published. */
function readCrates(): { packages: Package[] } {
  const root = Bun.TOML.parse(read(cargoFile)) as CargoManifest
  const members = root.workspace?.members ?? fail(`${cargoFile}: no [workspace] members`)
  const inherited = root.workspace?.package?.publish
  const packages: Package[] = []
  for (const dir of members) {
    if (dir.includes("*")) fail(`${cargoFile}: the member ${dir} is a glob; scripts/status.ts reads the members one by one`)
    const manifest = `${dir}/Cargo.toml`
    const { package: pkg } = Bun.TOML.parse(read(manifest)) as CargoManifest
    if (pkg === undefined) return fail(`${manifest}: no [package]`)
    // `publish` is a bool, a list of registries (empty: not published) or `{ workspace = true }`, which is the workspace's value;
    // a manifest that says nothing is published, as Cargo reads it.
    const own = pkg.publish
    const publish = own !== undefined && typeof own === "object" && !Array.isArray(own) ? inherited : own
    const published = publish === undefined || (Array.isArray(publish) ? publish.length > 0 : publish)
    if (!published) continue
    if (typeof pkg.version !== "string") return fail(`${manifest}: the version of a published crate must be a string`)
    packages.push({ name: pkg.name, version: pkg.version, dir, manifest })
  }
  return { packages }
}

const glob = (pattern: string) => [...new Bun.Glob(pattern).scanSync({ cwd: repo, dot: true })]
const present = (files: string[]) => files.filter((file) => existsSync(join(repo, file))).sort()

/** What canon reads: its configuration and policy, the specification corpus, the changes and the committed records. */
function canonFiles(): string[] {
  return present([
    "canon.yaml",
    ".canon/policy.yaml",
    ...glob(".canon/{changes,specs}/**"),
    // The scenario index under ledger/kind=scenario/ is derived from the .feature files and not committed (.gitignore).
    ...glob(".canon/ledger/**").filter((file) => !file.startsWith(".canon/ledger/kind=scenario/")),
  ])
}

/**
 * The sha256 of the lines `<sha256 of the file's bytes>  <path>` in path order over the files canon reads: the `sha256sum` of them,
 * hashed once more. A checker without canon recomputes it, so a canon section made from other files is seen.
 */
function canonDigest(): string {
  return sha256(canonFiles().map((file) => `${sha256(readFileSync(join(repo, file)))}  ${file}\n`).join(""))
}

/** Extracts the ISO-8601 timestamp from a canon `Approved:` line, when present. */
function approvalTime(line: string | undefined): string | null {
  const match = line === undefined ? null : /\b(\d{4}-\d{2}-\d{2}T\d{2}:\d{2}:\d{2}Z)\b/.exec(line)
  return match?.[1] ?? null
}

/** The canon section, from the pinned canon. Scenarios remain uncollected while atip has none. */
function askCanon(digest: string): Canon {
  const run = Bun.spawnSync([process.execPath, "x", `@monotide/canon@${canonVersion}`, "status", "--json"], { cwd: repo, stdout: "pipe", stderr: "pipe" })
  if (!run.success) return fail(`canon ${canonVersion} status --json failed: ${run.stderr.toString().trim()}`)
  type RawBrief = { change: string; brief?: string; briefExists?: boolean; approval?: string }
  type RawSubject = {
    id: string
    status: string
    scenarios: number
    evidenced: number
    reviewed: number
    divergent: number
    openBlockers: number
    briefs?: RawBrief[]
  }
  const { data, meta } = JSON.parse(run.stdout.toString()) as { data: { statusVersion: number; canonVersion: string; subjects: RawSubject[] }; meta: { coverage?: { scenarios?: number } } }
  if (data.canonVersion !== canonVersion) fail(`canon says ${data.canonVersion}; this collector is on canon ${canonVersion}`)
  if (data.statusVersion !== canonStatusVersion) fail(`canon status has statusVersion ${data.statusVersion}; this collector reads ${canonStatusVersion}`)
  const scenarios = meta.coverage?.scenarios
  if (scenarios !== 0) {
    fail(`canon status lists ${String(scenarios)} scenarios: scripts/status.ts does not collect scenarios yet; teaching it to read scenarios and reviews is the change that adds the first`)
  }
  const subjects: CanonSubject[] = [...data.subjects]
    .sort((a, b) => (a.id < b.id ? -1 : a.id > b.id ? 1 : 0))
    .map((subject) => ({
      id: subject.id,
      status: subject.status,
      scenarios: subject.scenarios,
      evidenced: subject.evidenced,
      reviewed: subject.reviewed,
      divergent: subject.divergent,
      openBlockers: subject.openBlockers,
      changes: (subject.briefs ?? []).map((entry) => ({
        change: entry.change,
        brief: entry.briefExists === true && typeof entry.brief === "string" ? entry.brief : null,
        ticket: null,
        approvedAt: approvalTime(entry.approval),
      })),
    }))
  return { version: data.canonVersion, statusVersion: data.statusVersion, subjects, scenarios: {}, reviewedScenarios: [], inputsDigest: digest }
}

/** The canon section: the stored one while no canon input changed since it was made, else canon's answer. */
function canonFor(prior: Status | undefined): Canon {
  const digest = canonDigest()
  const stored = prior?.canon
  return stored?.version === canonVersion && stored.inputsDigest === digest ? stored : askCanon(digest)
}

/** A MUST check that failed or is unprovided: it blocks the level. */
const blocksLevel = (check: Check) => check.strength === "MUST" && (check.result === "fail" || check.result === "unprovided")

/**
 * Builds the checker as the CI job does and runs it against atip, with the built `atip` first on PATH: the fixture's own `check`
 * request runs `atip` by name. A run that did not pass is a defect of atip or of the fixture, and is not returned.
 */
function runChecker(): CheckRun {
  const build = Bun.spawnSync(["cargo", "build", "--release", "--locked", "-p", "atip-check", "--bin", "atip"], { cwd: repo, stdout: "pipe", stderr: "pipe" })
  if (!build.success) return fail(`cargo build of atip-check failed: ${build.stderr.toString().trim().split("\n").slice(-5).join(" | ")}`)
  const bin = join(resolve(repo, process.env["CARGO_TARGET_DIR"] ?? "target"), "release", "atip")
  const env = { ...process.env, PATH: `${dirname(bin)}${delimiter}${process.env["PATH"] ?? ""}` }
  // The fixture's `prepare` writes its files into the working directory: a scratch one.
  const scratch = mkdtempSync(join(tmpdir(), "atip-status-"))
  try {
    const args = ["check", "--json", ...checkArgs.map((arg) => (arg === fixtureFile ? join(repo, fixtureFile) : arg))]
    const run = Bun.spawnSync([bin, ...args], { cwd: scratch, env, stdout: "pipe", stderr: "pipe" })
    const { data } = JSON.parse(run.stdout.toString()) as { data?: { binding: string; level: string; contractVersion: string; mode: string; passed: boolean; checks?: (Check & { skipped?: string[] })[] } }
    if (data?.checks === undefined) return fail(`${checkCommand} exited ${run.exitCode} and printed no checks: ${run.stderr.toString().trim() || run.stdout.toString().trim().slice(0, 200)}`)
    const { binding, level, contractVersion, mode, passed, checks } = data
    if (!passed) fail(`${checkCommand} did not pass (${checks.filter(blocksLevel).map(({ id, result }) => `${id} ${result}`).join(", ")}): fix atip or its fixture; a failing run is not stored`)
    const checkerVersion = readCrates().packages.find(({ name }) => name === "atip-check")?.version ?? fail("crates/atip-check/Cargo.toml: no published crate atip-check")
    return { command: checkCommand, checkerVersion, binding, level, contractVersion, mode, passed, checks: checks.map(({ id, strength, result, rules }) => ({ id, strength, result, rules })) }
  } finally {
    rmSync(scratch, { recursive: true, force: true })
  }
}

const results = ["pass", "fail", "unprovided", "unsupported", "entailed"]
const newer = (a: string, b: string) => {
  const [x, y] = [a, b].map((version) => version.split(".").map(Number))
  for (let at = 0; at < 3; at++) if ((x?.[at] ?? 0) !== (y?.[at] ?? 0)) return (x?.[at] ?? 0) > (y?.[at] ?? 0)
  return false
}

/** What a stored run must be, read without the checker: its stamp, the shape of every check, the specifications they cite and `passed`. */
function checkRunProblems(value: unknown): string[] {
  const where = `${statusFile}: x-checkRun`
  if (typeof value !== "object" || value === null) return [`${where} is missing; ${refreshRun}`]
  const run = value as Partial<CheckRun>
  const problems: string[] = []
  if (run.command !== checkCommand) problems.push(`${where}.command is ${show(run.command)}, not ${show(checkCommand)}; ${refreshRun}`)
  const manifest = readCrates().packages.find(({ name }) => name === "atip-check")?.version
  if (typeof run.checkerVersion !== "string" || !/^\d+\.\d+\.\d+/.test(run.checkerVersion)) problems.push(`${where}.checkerVersion is ${show(run.checkerVersion)}, not a version; ${refreshRun}`)
  else if (manifest !== undefined && newer(run.checkerVersion, manifest)) problems.push(`${where}.checkerVersion ${run.checkerVersion} is newer than the ${manifest} of crates/atip-check/Cargo.toml; ${refreshRun}`)
  if (!Array.isArray(run.checks) || run.checks.length === 0) return [...problems, `${where}.checks is not a list of checks; ${refreshRun}`]
  const specs = new Set(glob("spec/ATIP-*.md").map((file) => file.slice("spec/".length, "spec/ATIP-0000".length)))
  const seen = new Set<string>()
  for (const [at, item] of run.checks.entries()) {
    const check = (typeof item === "object" && item !== null ? item : {}) as Partial<Check>
    const name = `${where}.checks[${at}]${typeof check.id === "string" ? ` (${check.id})` : ""}`
    const rules = Array.isArray(check.rules) && check.rules.every((rule) => typeof rule === "string") ? check.rules : undefined
    const missing = rules?.map((rule) => rule.split(" ")[0] ?? "").find((id) => /^ATIP-\d{4}$/.test(id) && !specs.has(id))
    const wrong =
      typeof check.id !== "string" || check.id === "" ? "has no id"
      : seen.has(check.id) ? "repeats an id"
      : check.strength !== "MUST" && check.strength !== "SHOULD" ? `has the strength ${show(check.strength)}, not MUST or SHOULD`
      : typeof check.result !== "string" || !results.includes(check.result) ? `has the result ${show(check.result)}`
      : rules === undefined ? "has no list of rules"
      : missing !== undefined ? `cites ${missing}, which is no specification of spec/`
      : undefined
    if (wrong !== undefined) problems.push(`${name} ${wrong}; ${refreshRun}`)
    if (typeof check.id === "string") seen.add(check.id)
  }
  if (problems.length === 0 && run.passed !== !(run.checks as Check[]).some(blocksLevel)) problems.push(`${where}.passed is ${show(run.passed)}, but ${(run.checks as Check[]).some(blocksLevel) ? "a MUST check failed or is unprovided" : "no MUST check failed or is unprovided"}; ${refreshRun}`)
  return problems
}

/** The checks that cite a specification (by id, in their `rules` as `ATIP-0001 1.4`), counted by result. */
function verification(id: string, checks: Check[]): Verification {
  const cites = checks.filter(({ rules }) => rules.some((rule) => rule.split(" ")[0] === id))
  const count = (result: string) => cites.filter((check) => check.result === result).length
  const found = { checks: cites.length, passed: count("pass"), failed: count("fail"), unprovided: count("unprovided"), unsupported: count("unsupported"), entailed: count("entailed") }
  if (found.passed + found.failed + found.unprovided + found.unsupported + found.entailed !== found.checks) fail(`${id}: a check cites it with a result this collector does not know`)
  return found
}

/** A row's run state: a failed check stops it, a pass with nothing unprovided runs it, and anything else is not verified. */
function stateOf({ failed, passed, unprovided }: Verification): State {
  return failed > 0 ? "failed" : passed > 0 && unprovided === 0 ? "passed" : "uncovered"
}

function specRow({ file, header, part, revision }: Spec, run: CheckRun): Row {
  const level = header["x-level"]
  const found = verification(header.id, run.checks)
  return {
    kind: "spec",
    id: header.id,
    title: header.title,
    status: stateOf(found),
    ...(level === undefined ? {} : { level }),
    requirement: header.requirement,
    revision,
    part,
    file: file.slice("spec/".length),
    binds: header.binds,
    specStatus: header.status,
    "x-wire": header.wire,
    "x-verification": found,
  }
}

function denominators(rows: Row[]): Denominator[] {
  const count = (has: (row: Row) => boolean) => rows.filter(has).length
  return [
    ...states.map((label) => ({ label, num: count((r) => r.status === label), den: rows.length })),
    ...statuses.map((label) => ({ label, num: count((r) => r.specStatus === label), den: rows.length })),
    ...levels.map((label) => ({ label, num: count((r) => r.level === label), den: rows.length })),
  ]
}

/** The document, from the files, the canon section and the run of the checker. `check` passes what the committed file holds. */
function collect(canon: Canon, run: CheckRun): Status {
  const specs = [...new Bun.Glob("spec/ATIP-*.md").scanSync({ cwd: repo })].sort().map((file) => readSpec(file, read(file)))
  const { packages: crates } = readCrates()
  const { name, version } = JSON.parse(read(npmFile)) as { name: string; version: string }
  // The crates by name, then the npm package.
  const packages: Package[] = [...crates.sort((a, b) => a.name.localeCompare(b.name, "en")), { name, version, dir: "packages/atip", manifest: npmFile }]
  const minors = readMinors(read(minorsFile))
  const known = new Set<string>(layers.map(({ part }) => part))
  for (const { file, part } of specs) if (!known.has(part)) fail(`${file}: the part ${part} has no layer`)
  const specLayers = layers.map(({ id, part }): Layer => {
    const rows = specs.filter((spec) => spec.part === part).map((spec) => specRow(spec, run))
    return { id, title: part, denominators: id === "governance" ? [] : denominators(rows), rows }
  })
  const packageLayer: Layer = {
    id: "packages",
    title: "Packages",
    denominators: [],
    // The checker run checks the binary of `atip-check`: its state is the run's, as a package's `tests` would be. The other
    // packages have no run in this repository.
    rows: packages.map((p): Row => ({
      kind: "package",
      id: p.dir,
      title: p.name,
      status: p.name === "atip-check" ? (run.passed ? "passed" : "failed") : null,
      "x-version": p.version,
      "x-manifest": p.manifest,
      ...(p.name === "atip-check" ? { "x-verification": { checks: run.checks.length, ...tally(run.checks) } } : {}),
    })),
  }
  return {
    $schema: "status.schema.json",
    schemaVersion: 3,
    generatedBy,
    readingGuide,
    canon,
    "x-checkRun": run,
    repository: { layers: [...specLayers, packageLayer], open: [], "x-minors": minors },
  }
}

/** The results of the checks, counted. */
function tally(checks: Check[]): Omit<Verification, "checks"> {
  const count = (result: string) => checks.filter((check) => check.result === result).length
  return { passed: count("pass"), failed: count("fail"), unprovided: count("unprovided"), unsupported: count("unsupported"), entailed: count("entailed") }
}

// ---- render ----

/** The cells of the layer summary: one column per label, in the order the labels first appear. A layer without counts has no row. */
function summary(status: Status): string[] {
  const counted = status.repository.layers.filter((layer) => layer.denominators.length > 0)
  const labels = [...new Set(counted.flatMap((layer) => layer.denominators.map(({ label }) => label)))]
  if (labels.length === 0) return []
  const show = (items: Denominator[]) => (items.length === 0 ? "—" : items.map(({ group, num, den }) => `${group === undefined ? "" : `${group} `}${num}/${den}`).join(" · "))
  const out = ["## Layer summary", "", stateKey, "", ...table(["Layer", ...labels])]
  for (const layer of counted) out.push(row([layer.title, ...labels.map((label) => show(layer.denominators.filter((item) => item.label === label)))]))
  // The total sums the counts of the items with one label (and group) over the layers.
  const total = labels.map((label) => {
    const sums = new Map<string | undefined, Denominator>()
    for (const { denominators } of counted) {
      for (const item of denominators.filter((d) => d.label === label)) {
        const sum = sums.get(item.group) ?? { ...item, num: 0, den: 0 }
        sums.set(item.group, { ...sum, num: sum.num + item.num, den: sum.den + item.den })
      }
    }
    return show([...sums.values()])
  })
  out.push(row(["**Total**", ...total]), "")
  return out
}

/** `passed/cited`, then what is neither passed nor failed. */
function checksCell({ checks, passed, failed, unprovided, unsupported, entailed }: Verification): string {
  if (checks === 0) return "not cited"
  const notRun = unprovided + unsupported + entailed
  return `${passed}/${checks}${failed > 0 ? `, ${failed} failed` : ""}${notRun > 0 ? `, ${notRun} not run` : ""}`
}

function render(status: Status): string {
  const { layers: pageLayers, open, "x-minors": minors } = status.repository
  const closure = minors.find(({ wire, minor }) => wire === "atip/2" && minor === "2.0")
  const lead = closure === undefined
    ? (minors.length === 0 ? "No minors are open." : "See [Open minors](#open-minors) for the current revision lists.")
    : `**${closure.candidates} of ${closure.total}** specifications in minor \`2.0\` are \`candidate\`; the minor closes when all are ([D61](../decisions/D61-release-as-draft.md)).`
  const run = status["x-checkRun"]
  const found = tally(run.checks)
  const out = [
    "# ATIP status",
    "",
    lead,
    "",
    `Last verification, the checker's own run against atip (\`${run.command}\` by atip-check ${run.checkerVersion}, ${run.binding} binding, contract ${run.contractVersion}): **${found.passed} of ${run.checks.length}** checks passed, **${found.failed}** failed, **${found.unprovided}** unprovided, **${found.unsupported + found.entailed}** do not apply or are entailed. It may be older than the head; see Reading.`,
    "",
    "Generated from `spec/status.json` by `bun scripts/status.ts --write`. Do not edit by hand. How to read the tables is at the end.",
    "",
    ...summary(status),
  ]
  if (open.length > 0) {
    out.push(`## Open questions (${open.length})`, "", ...table(["Id", "Question", "Answer", "Waits on", "Touches"]))
    for (const { id, question, answer, waitsOn, touches } of open) out.push(row([id, cellText(question), cellText(answer), waitsOn, touches.join(", ") || "—"]))
    out.push("")
  }
  for (const layer of pageLayers) {
    out.push(`## ${layer.title}`, "")
    const specs = layer.rows.filter(({ kind }) => kind === "spec")
    const packages = layer.rows.filter(({ kind }) => kind === "package")
    if (specs.length + packages.length !== layer.rows.length) fail(`${layer.id}: a row is neither a spec nor a package`)
    // A layer of one kind of row needs no sub-heading under its own.
    const split = specs.length > 0 && packages.length > 0
    if (specs.length > 0) {
      out.push(...(split ? ["### Specifications", ""] : []), ...table(["Id", "Title", "State", "Checks", "Level", "Status", "Requirement", "Revision"]))
      for (const r of specs) {
        const id = `[${r.id}](${r.file ?? fail(`${r.id}: no file`)})`
        out.push(row([id, cellText(r.title), r.status ?? "—", r["x-verification"] === undefined ? "—" : checksCell(r["x-verification"]), r.level ?? "—", r.specStatus ?? "—", r.requirement ?? "—", r.revision ?? "—"]))
      }
      out.push("")
    }
    if (packages.length > 0) {
      out.push(...(split ? ["### Packages", ""] : []), ...table(["Package", "Version", "State", "Checks", "Manifest"]))
      for (const r of packages) {
        out.push(row([`\`${r.title}\``, r["x-version"] ?? "—", r.status ?? "—", r["x-verification"] === undefined ? "—" : checksCell(r["x-verification"]), `[\`${r["x-manifest"]}\`](../${r["x-manifest"]})`]))
      }
      out.push("")
    }
  }
  out.push("## Open minors", "", "See [MINORS.md](MINORS.md) for the specifications and revisions in each open minor.")
  for (const { wire, minor, total, candidates } of minors) {
    out.push("", `### \`${wire}\`, minor \`${minor}\``, "")
    const count = `**${candidates} of ${total}** listed specifications are \`candidate\`.`
    out.push(wire === "atip/2" && minor === "2.0" ? `${count} **${total - candidates}** remain before the minor can close.` : count)
  }
  out.push("", "## Reading", "", ...status.readingGuide)
  return `${out.join("\n")}\n`
}

// ---- check ----

const show = (value: unknown) => {
  const text = value === undefined ? "(none)" : JSON.stringify(value)
  return text.length > 80 ? `${text.slice(0, 80)}…` : text
}

/** The places where two documents differ: `repository.layers[0].rows[1].specStatus: stored "draft", recomputed "candidate"`. */
function differences(path: string, stored: unknown, fresh: unknown, out: string[]): void {
  const object = (v: unknown): v is Record<string, unknown> => typeof v === "object" && v !== null && !Array.isArray(v)
  if (object(stored) && object(fresh)) {
    for (const key of new Set([...Object.keys(stored), ...Object.keys(fresh)])) differences(`${path}.${key}`, stored[key], fresh[key], out)
  } else if (Array.isArray(stored) && Array.isArray(fresh)) {
    for (let at = 0; at < Math.max(stored.length, fresh.length); at++) differences(`${path}[${at}]`, stored[at], fresh[at], out)
  } else if (JSON.stringify(stored) !== JSON.stringify(fresh)) {
    out.push(`${path}: stored ${show(stored)}, recomputed ${show(fresh)}`)
  }
}

/** The problems of the committed files, each a line; empty when they are what a fresh run would write. Needs no canon and no build. */
function check(): string[] {
  const shown = 10
  const schemaText = read(schemaFile)
  if (!existsSync(join(repo, statusFile))) return [`${statusFile}: is missing; ${regenerate}`]
  const stored = JSON.parse(read(statusFile)) as Status
  const errors: string[] = []
  const schema = JSON.parse(schemaText) as JO
  validate(schema, stored as unknown as Json, schema, "", errors)
  if (errors.length > 0) return errors.slice(0, shown).map((error) => `${statusFile}: does not validate against ${schemaFile}: ${error}`)
  const runProblems = checkRunProblems(stored["x-checkRun"])
  if (runProblems.length > 0) return runProblems.slice(0, shown)
  if (stored.canon.inputsDigest !== canonDigest()) return [`${statusFile}: a canon input (canon.yaml, .canon/) changed since canon was last asked; ${regenerate}`]
  const found: string[] = []
  differences("", stored, collect(stored.canon, stored["x-checkRun"]), found)
  // A specification, MINORS.md or a manifest that changed since the last collect shows as the member it moves.
  const problems = found.slice(0, shown).map((line) => `${statusFile}: ${line.replace(/^\./, "")}; ${regenerate}`)
  if (found.length > shown) problems.push(`${statusFile}: ${found.length - shown} more members differ; ${regenerate}`)
  const page = existsSync(join(repo, pageFile)) ? read(pageFile) : ""
  const fresh = render(stored)
  if (page !== fresh) {
    const [have, want] = [page.split("\n"), fresh.split("\n")]
    const line = have.findIndex((text, at) => text !== want[at])
    problems.push(`${pageFile}:${(line === -1 ? Math.min(have.length, want.length) : line) + 1}: is not the page of ${statusFile} (it has ${show(have[line])}, the page has ${show(want[line])}); ${regenerate}`)
  }
  return problems
}

// ---- main ----

const json = (status: Status) => `${JSON.stringify(status, null, 2)}\n`
const load = (): Status => JSON.parse(read(statusFile)) as Status
const modes = ["--write", "--run", "--check", "--render"]
const mode = process.argv[2]
if (process.argv.length !== 3 || mode === undefined || !modes.includes(mode)) {
  console.error(`Usage: bun scripts/status.ts ${modes.join(" | ")}`)
  process.exit(2)
}
try {
  if (mode === "--write" || mode === "--run") {
    const prior = existsSync(join(repo, statusFile)) ? load() : undefined
    const run = mode === "--run" ? runChecker() : prior?.["x-checkRun"]
    const problems = checkRunProblems(run)
    if (problems[0] !== undefined) fail(problems[0])
    writeFileSync(join(repo, statusFile), json(collect(canonFor(prior), run as CheckRun)))
    writeFileSync(join(repo, pageFile), render(load()))
    console.log(`wrote ${statusFile} and ${pageFile}`)
  } else if (mode === "--render") {
    process.stdout.write(render(load()))
  } else {
    const problems = check()
    for (const problem of problems) console.error(`scripts/status.ts: ${problem}`)
    if (problems.length > 0) process.exit(1)
    console.log(`ok  ${statusFile} validates, equals a fresh collect, and ${pageFile} equals its render`)
  }
} catch (error) {
  // A run that cannot go on (a file that is not there, canon or the build failing) is one line, not a stack.
  console.error(`scripts/status.ts: ${error instanceof Error ? error.message : String(error)}`)
  process.exit(2)
}
