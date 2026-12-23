// The check of ATIP-0000 for this repository. It reads the headers of the specifications in `spec/` and applies the seven
// rules of ATIP-0000 11 as that section words them (R1 to R7), generates spec/INDEX.md, spec/CHANGES.md and spec/LEVELS.md (ATIP-0000 5.1, 6.5),
// holds the registries of spec/registries/ (ATIP-0000 5) to the tables of the specification they were taken from, and holds
// spec/coverage.json to the MUSTs of the specifications. Bun reads YAML itself (YAML 1.2 core schema), so the script needs no
// package.
//
//   bun run scripts/specs.ts [repo] [--base <git ref>]   one line per problem, led by its rule; exits 1 on any
//   bun run scripts/specs.ts [repo] --write              writes spec/INDEX.md, spec/CHANGES.md, spec/MINORS.md and spec/LEVELS.md from the headers
//   bun run scripts/specs.ts [repo] --self-test          runs the sets of scripts/fixtures/specs/
//
// A part of a rule that compares with the base (R1: an id the base has; R5: a retired key reused; R6: a revision, a decision, a
// level the base has) needs one. `--base <ref>` reads it from git; a fixture names it (below). Without a base those parts are not
// applied and the run says so.
//
// Checks beyond the seven, which ATIP-0000 11 lets a repository add, carry the letter X:
//   X1  a registry: its shape (spec/registries.schema.json), and its rows against the table, the list or the rules
//       of the specification each was taken from (`source`)
//   X2  the parameters (spec/PARAMETERS.md): a parameter that is not set where a present specification needs it
//   X3  the level a header states (`x-level`)
//   X4  the minors of a wire contract (ATIP-0004 5): spec/MINORS.md, the list of each open minor, is generated from the headers;
//       a closed minor is written once in the specification of versions, and its rows must hold
//   X5  a specification that owns a row of a registry names that registry in `registers` (ATIP-0000 3.3; R5 holds the other way)
//   X6  the levels of the bodies (ATIP-0009 1.2): spec/LEVELS.md is generated from the `x-level` headers and the phrases "At L0", "At L1"
//       and "At L2"; a body names a level in a phrase and in no other words, outside code
//   X7  the coverage file (spec/coverage.json): each of its rows names a specification, a section and a sentence of it (`text`),
//       with the checker rules (`checks`) and the test files (`tests`) that judge the sentence, what they do not reach (`gap`) or
//       why no program can judge it (`reason`). Every sentence with MUST or MUST NOT of a specification whose wire is not `none`
//       and that is not `withdrawn`, a `draft` included, has a row that quotes it. A passing run prints how many rows are judged
//       whole (a check or a test and no `gap`), in part (a `gap`) and carry only a `reason`
//
// The sentences X7 reads. The body is cut into blocks: a paragraph, a heading, a list item and a numbered item each begin one, a
// blank line and fenced code end one, and every cell of a table row is a block of its own. A block is cut into sentences after
// `.`, `!` or `?` (and the closing quote, bracket or `*` after it) outside code spans, where a space and a capital, a backtick,
// `*`, `"`, `(` or `[` follow, and never after "e.g.", "i.e.", "vs." or "cf.". A list therefore gives the sentence that leads
// to it and then the sentences of each item. MUST counts in capitals outside code spans and fenced code; the line that names
// the BCP 14 key words holds no obligation. The section of a sentence is the number of the heading or numbered paragraph it
// stands under, followed by " step N" in the row or item N of a numbered list there, as spec/LEVELS.md names them. A row quotes
// a MUST of its section when, with runs of white space read as one space, its text is a part of the sentence that holds this
// MUST, or holds the whole sentence. A sentence with two MUSTs therefore has a row that quotes it whole, or a row for each.
//
// Fixtures. Each directory of scripts/fixtures/specs/ is a set of files laid over the files of `valid/`. Its file `expect` lists,
// one per line, every problem the check must find in it, as the check words it (rule, file, message; empty for a valid set); the
// self-test compares the lines, not only the rules. A file `counts` holds the line of X7's counts, which the self-test compares
// too. A file `against-base` says the set is checked against a base: `valid/` with the files of the set's own `base/` directory
// laid over it. A file `delete` lists paths removed from `valid/`. spec/INDEX.md and spec/CHANGES.md, spec/MINORS.md and
// spec/LEVELS.md of a set are generated from its headers, except in the sets named `r4-*` (INDEX.md and CHANGES.md), `x4-stale-*`
// (MINORS.md) and `x6-table-*` (LEVELS.md), which carry their own.
import { existsSync, readdirSync, readFileSync, statSync, writeFileSync } from "node:fs"
import { join } from "node:path"

type Json = null | boolean | number | string | Json[] | { [key: string]: Json }
type JO = { [key: string]: Json }
const isObject = (v: Json | undefined): v is JO => typeof v === "object" && v !== null && !Array.isArray(v)
const asList = (v: Json | undefined): Json[] => (Array.isArray(v) ? v : [])
const asString = (v: Json | undefined): string => (typeof v === "string" ? v : "")
/** JSON with the members of every object in key order, so that two values are the same whatever order their members came in. */
const canonical = (v: Json | undefined): string =>
  v === undefined ? "undefined" : JSON.stringify(v, (_key, x: unknown) => (typeof x === "object" && x !== null && !Array.isArray(x) ? Object.fromEntries(Object.entries(x).sort(([a], [b]) => (a < b ? -1 : a > b ? 1 : 0))) : x))
const same = (a: Json | undefined, b: Json | undefined) => canonical(a) === canonical(b)

// ---- the files of a repository, of its base, or of a fixture ----
type Root = { read(rel: string): string | undefined; list(rel: string): string[]; exists(rel: string): boolean }
const dirRoot = (dir: string): Root => ({
  read: (rel) => (existsSync(join(dir, rel)) && statSync(join(dir, rel)).isFile() ? readFileSync(join(dir, rel), "utf8") : undefined),
  list: (rel) => (existsSync(join(dir, rel)) && statSync(join(dir, rel)).isDirectory() ? readdirSync(join(dir, rel)).sort() : []),
  exists: (rel) => existsSync(join(dir, rel)),
})
const gitRoot = (dir: string, ref: string): Root => {
  const run = (args: string[]) => Bun.spawnSync(["git", "-C", dir, ...args], { stdout: "pipe", stderr: "pipe" })
  return {
    read: (rel) => {
      const r = run(["show", `${ref}:${rel}`])
      return r.exitCode === 0 ? r.stdout.toString() : undefined
    },
    list: (rel) => {
      const base = rel.replace(/\/$/, "")
      const r = run(["ls-tree", "--name-only", ref, `${base}/`])
      return r.exitCode === 0 ? r.stdout.toString().split("\n").filter((l) => l !== "").map((l) => l.slice(base.length + 1)).sort() : []
    },
    exists: (rel) => run(["cat-file", "-e", `${ref}:${rel}`]).exitCode === 0,
  }
}
const memRoot = (files: Map<string, string>): Root => ({
  read: (rel) => files.get(rel),
  list: (rel) => {
    const prefix = `${rel.replace(/\/$/, "")}/`
    return [...new Set([...files.keys()].filter((k) => k.startsWith(prefix)).map((k) => k.slice(prefix.length).split("/")[0] ?? ""))].sort()
  },
  exists: (rel) => files.has(rel) || [...files.keys()].some((k) => k.startsWith(`${rel.replace(/\/$/, "")}/`)),
})
const walk = (dir: string, prefix = "", into = new Map<string, string>()): Map<string, string> => {
  for (const name of readdirSync(join(dir, prefix)).sort()) {
    const rel = prefix === "" ? name : `${prefix}/${name}`
    if (statSync(join(dir, rel)).isDirectory()) walk(dir, rel, into)
    else into.set(rel, readFileSync(join(dir, rel), "utf8"))
  }
  return into
}

// ---- YAML front matter ----
const frontMatter = (text: string): { header?: JO; body: string; offset: number; error?: string } => {
  const m = /^---\n([\s\S]*?)\n---\n?/.exec(text)
  if (m === null) return { body: text, offset: 0, error: "no YAML front matter" }
  const body = text.slice(m[0].length)
  const offset = m[0].split("\n").length - 1
  try {
    const header = Bun.YAML.parse(m[1] ?? "") as Json
    return isObject(header) ? { header, body, offset } : { body, offset, error: "the front matter is not a mapping" }
  } catch (e) {
    return { body, offset, error: `the front matter does not parse: ${e instanceof Error ? e.message : String(e)}` }
  }
}

// ---- JSON Schema 2020-12: the keywords the schemas of spec/ use; any other keyword stops the run ----
const KEYWORDS = new Set(["$schema", "$id", "title", "description", "type", "required", "additionalProperties", "patternProperties", "properties", "enum", "const", "pattern", "minLength", "minimum", "minItems", "uniqueItems", "items", "oneOf", "anyOf", "allOf", "if", "then", "$ref", "$defs"])
const typeOf = (v: Json): string => (v === null ? "null" : Array.isArray(v) ? "array" : typeof v)
const validate = (schema: Json, value: Json, root: JO, path: string, out: string[]): void => {
  if (schema === true) return
  const at = path === "" ? "/" : path
  if (schema === false || !isObject(schema)) return void out.push(`${at}: nothing is allowed here`)
  for (const key of Object.keys(schema)) if (!KEYWORDS.has(key)) throw new Error(`scripts/specs.ts does not read the JSON Schema keyword ${key}`)
  const ref = schema["$ref"]
  if (typeof ref === "string") {
    const target = ref.startsWith("#/$defs/") ? (isObject(root["$defs"]) ? root["$defs"][ref.slice("#/$defs/".length)] : undefined) : undefined
    if (target === undefined) throw new Error(`unresolved $ref ${ref}`)
    validate(target, value, root, path, out)
  }
  const type = schema["type"]
  const types = Array.isArray(type) ? type : typeof type === "string" ? [type] : undefined
  if (types !== undefined && !types.some((t) => (t === "integer" ? Number.isInteger(value) : typeOf(value) === t))) return void out.push(`${at}: is a ${typeOf(value)}, not ${types.join(" or ")}`)
  if (Array.isArray(schema["enum"]) && !schema["enum"].some((e) => same(e, value))) out.push(`${at}: is not one of ${JSON.stringify(schema["enum"])}`)
  if ("const" in schema && !same(schema["const"], value)) out.push(`${at}: is not ${JSON.stringify(schema["const"])}`)
  if (typeof value === "string") {
    if (typeof schema["pattern"] === "string" && !new RegExp(schema["pattern"], "u").test(value)) out.push(`${at}: ${JSON.stringify(value)} does not match ${schema["pattern"]}`)
    if (typeof schema["minLength"] === "number" && value.length < schema["minLength"]) out.push(`${at}: is shorter than ${schema["minLength"]}`)
  }
  if (typeof value === "number" && typeof schema["minimum"] === "number" && value < schema["minimum"]) out.push(`${at}: is less than ${schema["minimum"]}`)
  if (Array.isArray(value)) {
    if (typeof schema["minItems"] === "number" && value.length < schema["minItems"]) out.push(`${at}: has fewer than ${schema["minItems"]} items`)
    if (schema["uniqueItems"] === true && new Set(value.map((v) => canonical(v))).size !== value.length) out.push(`${at}: has an item twice`)
    if (schema["items"] !== undefined) value.forEach((item, i) => validate(schema["items"] as Json, item, root, `${path}/${i}`, out))
  }
  if (isObject(value)) {
    for (const name of asList(schema["required"])) if (typeof name === "string" && !(name in value)) out.push(`${at}: lacks ${name}`)
    const properties = isObject(schema["properties"]) ? schema["properties"] : {}
    const patterns = isObject(schema["patternProperties"]) ? Object.entries(schema["patternProperties"]) : []
    for (const [name, member] of Object.entries(value)) {
      const named = name in properties
      const matched = patterns.filter(([p]) => new RegExp(p, "u").test(name))
      if (named) validate(properties[name] as Json, member, root, `${path}/${name}`, out)
      for (const [, sub] of matched) validate(sub, member, root, `${path}/${name}`, out)
      if (!named && matched.length === 0 && schema["additionalProperties"] === false) out.push(`${path}/${name}: is a member the schema does not name`)
    }
  }
  for (const sub of asList(schema["allOf"])) validate(sub, value, root, path, out)
  if (Array.isArray(schema["oneOf"])) {
    const hits = schema["oneOf"].filter((sub) => {
      const probe: string[] = []
      validate(sub, value, root, path, probe)
      return probe.length === 0
    }).length
    if (hits !== 1) out.push(`${at}: matches ${hits} of the alternatives, not one`)
  }
  if (Array.isArray(schema["anyOf"]) && !schema["anyOf"].some((sub) => {
    const probe: string[] = []
    validate(sub, value, root, path, probe)
    return probe.length === 0
  })) out.push(`${at}: matches none of the alternatives`)
  if (schema["if"] !== undefined) {
    const probe: string[] = []
    validate(schema["if"] as Json, value, root, path, probe)
    if (probe.length === 0 && schema["then"] !== undefined) validate(schema["then"] as Json, value, root, path, out)
  }
}

// ---- the specifications of a set ----
type Spec = { file: string; id: string; header: JO; body: string; offset: number; problems: string[] }
const STATUS_RANK: Record<string, number> = { draft: 0, candidate: 1, stable: 2 }
const STABILITY_RANK: Record<string, number> = { alpha: 0, beta: 1, stable: 2 }
/** The statuses from `candidate` on that are not a withdrawn stub: they need a conformance artefact (R7) and name the current MAJOR of a dependency (R3). */
const FROM_CANDIDATE = ["candidate", "stable", "deprecated"]
const statusOf = (s: Spec): string => asString(s.header["status"])
const revisionsOf = (s: Spec): JO[] => asList(s.header["revisions"]).filter(isObject)
const lastRev = (s: Spec): string => asString(revisionsOf(s).at(-1)?.["rev"])
const listOf = (v: Json | undefined): string[] => asList(v).map(asString)

const loadSpecs = (root: Root): Spec[] =>
  root
    .list("spec")
    .filter((f) => /^[A-Z]{2,4}-.*\.md$/.test(f))
    .map((file) => {
      const fm = frontMatter(root.read(`spec/${file}`) ?? "")
      const header = fm.header ?? {}
      const id = typeof header["id"] === "string" ? header["id"] : (/^([A-Z]{2,4}-\d{4})/.exec(file)?.[1] ?? file)
      return { file, id, header, body: fm.body, offset: fm.offset, problems: fm.error === undefined ? [] : [fm.error] }
    })

/** The groups of ATIP-0000 3.9, read from `depends`: the specifications that depend on each other, directly or through others. */
const groupsOf = (byId: Map<string, Spec>): Spec[][] => {
  const reaches = new Map<string, Set<string>>()
  for (const [id, spec] of byId) {
    const seen = new Set<string>()
    const next = [spec]
    for (let at = next.pop(); at !== undefined; at = next.pop()) {
      for (const dep of listOf(at.header["depends"])) {
        const target = byId.get(dep.split("@")[0] ?? "")
        if (target === undefined || seen.has(target.id)) continue
        seen.add(target.id)
        next.push(target)
      }
    }
    reaches.set(id, seen)
  }
  const groups: Spec[][] = []
  const grouped = new Set<string>()
  for (const id of [...byId.keys()].sort()) {
    if (grouped.has(id)) continue
    const members = [...(reaches.get(id) ?? [])].filter((other) => reaches.get(other)?.has(id) === true).sort()
    if (members.length < 2) continue
    for (const member of members) grouped.add(member)
    groups.push(members.flatMap((member) => byId.get(member) ?? []))
  }
  return groups
}

// ---- the registries of a set ----
type Row = { key: string; spec: string; anchor?: string; state: string; stability: string; levels: JO; "replaced-by"?: string; data?: JO }
type Registry = { file: string; name: string; doc: JO; rows: Row[] }
const loadRegistries = (root: Root, problems: string[], label: string): Registry[] => {
  const out: Registry[] = []
  for (const file of root.list("spec/registries").filter((f) => f.endsWith(".json"))) {
    try {
      const doc = JSON.parse(root.read(`spec/registries/${file}`) ?? "") as Json
      if (!isObject(doc)) throw new Error("not an object")
      out.push({ file, name: asString(doc["registry"]), doc, rows: asList(doc["rows"]).filter(isObject) as unknown as Row[] })
    } catch (e) {
      problems.push(`X1 ${label}spec/registries/${file}: does not parse as JSON: ${e instanceof Error ? e.message : String(e)}`)
    }
  }
  return out
}

// ---- the table, the list or the numbered rules a registry was taken from ----
const escapeRe = (s: string) => s.replace(/[.*+?^${}()|[\]\\]/g, "\\$&")
const isHeading = (l: string) => /^#{1,6}\s/.test(l)
const sectionLines = (text: string, anchor: string): string[] | undefined => {
  const lines = text.split("\n")
  const heading = new RegExp(String.raw`^#{1,6}\s+${escapeRe(anchor)}\.?\s`)
  const paragraph = new RegExp(String.raw`^${escapeRe(anchor)}\.\s`)
  // a heading names a section; a numbered paragraph is the fall-back (the number `2.` also opens the second item of a list)
  const byName = lines.findIndex((l) => heading.test(l))
  const start = byName >= 0 ? byName : lines.findIndex((l) => paragraph.test(l))
  if (start < 0) return undefined
  const byHeading = isHeading(lines[start] ?? "")
  const out = [lines[start] ?? ""]
  for (const l of lines.slice(start + 1)) {
    if (isHeading(l) || (!byHeading && /^\d+(?:\.\d+)+\.\s/.test(l))) break
    out.push(l)
  }
  return out
}
const splitRow = (line: string): string[] => line.replace(/^\|\s?/, "").replace(/\s?\|\s*$/, "").split(/(?<!\\)\|/).map((c) => c.trim().replace(/\\\|/g, "|"))
/** What a registry's `source` names in the text of its specification: a table (its header cells and the cells of each row), or rows keyed by the registry's keys (`bullets`: the reasons under each code; `numbered`: the bold-titled items of a numbered list). */
type Source = { table: { header: string[]; rows: string[][] } } | { keyed: Map<string, JO> } | string
const readSource = (text: string, source: JO): Source => {
  const anchor = asString(source["anchor"])
  const lines = sectionLines(text, anchor)
  if (lines === undefined) return `no section ${anchor}`
  const form = asString(source["form"])
  if (form === "table") {
    const first = lines.findIndex((l) => l.startsWith("|"))
    if (first < 0) return `no table under ${anchor}`
    const rows: string[][] = []
    for (let i = first + 2; i < lines.length && (lines[i] ?? "").startsWith("|"); i++) rows.push(splitRow(lines[i] ?? ""))
    return { table: { header: splitRow(lines[first] ?? ""), rows } }
  }
  const keyed = new Map<string, JO>()
  if (form === "bullets") {
    let code = ""
    let current: { key: string; data: { code: string; qualifier: string; text: string } } | undefined
    const flush = () => {
      if (current !== undefined) keyed.set(current.key, { ...current.data, text: current.data.text.replace(/\s+/g, " ").trim() })
      current = undefined
    }
    for (const line of lines.slice(1)) {
      const top = /^- `([A-Z_]+)`:\s*(.*)$/.exec(line)
      const sub = /^ {2}- `([A-Z_]+)`(?: \(([^)]*)\))?:\s*(.*)$/.exec(line)
      if (top !== null) {
        flush()
        code = top[1] ?? ""
        const rest = top[2] ?? ""
        if (/^(?:`[A-Z_]+`(?:, )?)+\.$/.test(rest)) for (const m of rest.matchAll(/`([A-Z_]+)`/g)) keyed.set(`${code}/${m[1]}`, { code, qualifier: "", text: "" })
      } else if (sub !== null) {
        flush()
        current = { key: `${code}/${sub[1]}`, data: { code, qualifier: sub[2] ?? "", text: sub[3] ?? "" } }
      } else if (current !== undefined && /^ {4}\S/.test(line)) current.data.text = `${current.data.text} ${line.trim()}`
      else if (line.trim() === "") flush()
    }
    flush()
  } else if (form === "numbered") {
    for (const line of lines.slice(1)) {
      const m = /^(\d+)\. \*\*(.*?)\*\*/.exec(line)
      if (m !== null) keyed.set(`${asString(source["label"]) || anchor} rule ${m[1]}`, { number: Number(m[1]), title: m[2] ?? "" })
    }
  } else return `unknown form ${form}`
  return { keyed }
}

// The cell a registry's column makes of a row: the column mapping is stated once, in the head of the registry file (`columns`).
const renderCell = (column: JO, row: Row): string => {
  const member = asString(column["member"])
  const value: Json = member === "$key" ? row.key : (row.data?.[member] ?? null)
  switch (asString(column["format"])) {
    case "text": return asString(value)
    case "code": return `\`${asString(value)}\``
    case "code-or-dash": return value === null ? "—" : `\`${asString(value)}\``
    case "yes-no": return value === true ? "Yes" : "No"
    case "bool": return `\`${String(value)}\``
    case "bool-or-dash": return value === null ? "—" : `\`${String(value)}\``
    case "status-line": return `\`${String(value)} ${asString(row.data?.["phrase"])}\``
    default: throw new Error(`unknown column format ${asString(column["format"])}`)
  }
}
/** The table a registry renders to: one row of cells for each row, or for each run of rows with the same data when the registry is `grouped` (their keys then share the first cell). */
const renderTable = (registry: Registry): { header: string[]; rows: Array<{ key: string; cells: string[] }> } => {
  const columns = asList(registry.doc["columns"]).filter(isObject)
  const groups: Row[][] = []
  for (const row of registry.rows) {
    const last = groups.at(-1)
    if (registry.doc["grouped"] === true && last !== undefined && same(last[0]?.data, row.data)) last.push(row)
    else groups.push([row])
  }
  return {
    header: columns.map((c) => asString(c["header"])),
    rows: groups.map((group) => ({
      key: group[0]?.key ?? "",
      cells: columns.map((c) => (asString(c["member"]) === "$key" ? group.map((r) => renderCell(c, r)).join(", ") : renderCell(c, group[0] as Row))),
    })),
  }
}

// ---- the parameters (spec/PARAMETERS.md) ----
type Params = { present: boolean; error?: string; prefix: string; parties: string[]; gaps: string[]; unset: string[]; registries: string[]; implementations?: number }
const UNSETTABLE = ["deprecation-window", "admissions", "implementations-other-parties"]
const loadParams = (root: Root): Params => {
  const text = root.read("spec/PARAMETERS.md")
  if (text === undefined) return { present: false, prefix: "ATIP", parties: [], gaps: [], unset: [], registries: [] }
  const fm = frontMatter(text)
  const h = fm.header ?? {}
  const params: Params = {
    present: true,
    prefix: asString(h["prefix"]) || "ATIP",
    parties: listOf(h["parties"]),
    gaps: asList(h["gaps"]).map((g) => asString(isObject(g) ? g["id"] : g)),
    unset: listOf(h["unset"]),
    registries: listOf(h["registries"]),
  }
  if (typeof h["implementations"] === "number") params.implementations = h["implementations"]
  if (fm.error !== undefined) params.error = fm.error
  return params
}

// ---- INDEX.md and CHANGES.md (ATIP-0000 5.1, 6.5) ----
const GENERATED = "<!-- Generated by scripts/specs.ts from the headers of spec/ATIP-*.md. Nobody edits it by hand: run `bun run scripts/specs.ts --write`. -->"
const cell = (s: string) => s.replace(/\|/g, "\\|")
/** The reason a spec is no longer current: the one line of a withdrawn stub (4.4), else the summary of the entry that deprecated it. */
const reasonOf = (s: Spec): string => {
  if (statusOf(s) === "withdrawn") return /^Withdrawn [^:]*: (.*?)\. (?:Replaced by|Moved to) /m.exec(s.body)?.[1] ?? ""
  return asString([...revisionsOf(s)].reverse().find((e) => asString(e["status"]) === statusOf(s))?.["summary"])
}
const generate = (specs: Spec[]): Record<string, string> => {
  const sorted = [...specs].sort((a, b) => a.id.localeCompare(b.id))
  const index = ["# Index of specifications", "", GENERATED, "", "| Id | Title | Status | Requirement | Binds | Successor | Path |", "| --- | --- | --- | --- | --- | --- | --- |"]
  for (const s of sorted) {
    const gone = ["deprecated", "withdrawn"].includes(statusOf(s))
    const strike = (t: string) => (gone ? `~~${t}~~` : t)
    const successor = gone ? ([listOf(s.header["replaced-by"]).join(", "), reasonOf(s)].filter((x) => x !== "").join(": ") || "none") : "—"
    index.push(`| ${strike(s.id)} | ${strike(cell(asString(s.header["title"])))} | ${statusOf(s)} | ${asString(s.header["requirement"])} | ${listOf(s.header["binds"]).join(", ")} | ${cell(successor)} | [${s.file}](${s.file}) |`)
  }
  const entries = sorted.flatMap((s) => revisionsOf(s).map((e) => ({ id: s.id, e })))
  const line = ({ id, e }: { id: string; e: JO }) => {
    const reviewers = Array.isArray(e["reviewer"]) ? listOf(e["reviewer"]).join(", ") : asString(e["reviewer"])
    const extra = [asString(e["status"]) === "" ? "" : `status ${asString(e["status"])}`, asString(e["decision"]) === "" ? "" : `decision ${asString(e["decision"])}`, asString(e["migration"]) === "" ? "" : `migration: ${asString(e["migration"])}`].filter((x) => x !== "")
    return `- ${asString(e["date"])} · ${id}@${asString(e["rev"])} · ${asString(e["summary"])} (author ${asString(e["author"])}; reviewer ${reviewers}${extra.length > 0 ? `; ${extra.join("; ")}` : ""})`
  }
  const newest = (a: { id: string; e: JO }, b: { id: string; e: JO }) => asString(b.e["date"]).localeCompare(asString(a.e["date"])) || a.id.localeCompare(b.id) || asString(b.e["rev"]).localeCompare(asString(a.e["rev"]), undefined, { numeric: true })
  const section = (title: string, cls: string) => {
    const list = entries.filter(({ e }) => asString(e["class"]) === cls).sort(newest)
    return [`## ${title}`, "", ...(list.length === 0 ? ["None."] : list.map(line)), ""]
  }
  const changes = ["# Changes to the specifications", "", GENERATED, "", ...section("Major changes", "major"), ...section("Minor changes", "minor")]
  return { "INDEX.md": `${index.join("\n")}\n`, "CHANGES.md": `${changes.join("\n").replace(/\n+$/, "")}\n` }
}

// ---- spec/LEVELS.md (ATIP-0009 1.2): the level of each body, and the sentences of another level ----
// X6 reads the numbered specifications (`spec/ATIP-*.md`) and no other file of spec/. The four documents they were divided from
// (`spec/core.md`, `spec/binding-*.md`) and the annexes have no `x-level`, so no level is theirs to state. Most of what they hold is a
// pointer to the specification a section moved to.
// The exception is the lists of what the checker verifies (`binding-mcp.md` 8.2, `binding-cli.md` 10.2): informative, they name levels
// ("at L2", "(L1)") of checks. Those levels are the checker's, held by the table of `approaches/checker.md` 6, which `scripts/levels.ts`
// measures against the specifications; the lists themselves are not measured, so they are kept true by review, and when a rule of the
// checker changes level its entry in them is read again. The levels table lists specifications, not those documents.
// When their sections are removed, so are these sentences.
// The `x-level` of a header is the level of the body of its document. A sentence of another level says so with the words "At L0", "At L1"
// or "At L2" ("at" in either case; levels joined by commas, "and" or "or", with or without a comma before them: "At L0, L1, and L2", "At L1, or L2"), and a body names a level in no other words outside code.
const LEVEL_PHRASE = /\b[Aa]t\s+L[0-2](?:(?:,?\s+(?:and|or)|,)\s+L[0-2])*\b/g
const LEVEL_TOKEN = /\bL[0-2]\b/g
const LEVEL_NAMES = ["L0", "L1", "L2"]
const BINDINGS = ["Core", "CLI", "HTTP", "MCP"]
const levelOf = (s: Spec): string => asString(s.header["x-level"])
/** A specification in the table: one that states a level and is not replaced or withdrawn. */
const levelled = (s: Spec): boolean => s.problems.length === 0 && LEVEL_NAMES.includes(levelOf(s)) && !["deprecated", "withdrawn"].includes(statusOf(s))
/** The binding a specification belongs to, read from its slug (`ATIP-0035-cli-help`); a file with none of the three is the core. */
const bindingOf = (s: Spec): string => {
  const word = /^[A-Z]{2,4}-\d{4}-(cli|http|mcp)-/.exec(s.file)?.[1]
  return word === undefined ? "Core" : word.toUpperCase()
}
/** A line that begins a block of its own: a table row, a heading, a list item or a numbered item. */
const BLOCK_START = /^\s*(?:\||#{1,6}\s|[-*+]\s|\d+(?:\.\d+)*\.\s)/
/** `text` with every code span (which may run over several lines of one paragraph, list item or table row) and every line of fenced code replaced by spaces, line by line. */
const withoutCode = (text: string): string[] => {
  const lines = text.split("\n")
  const out = lines.map(() => "")
  const blank = (s: string): string => {
    let result = ""
    let i = 0
    while (i < s.length) {
      if (s[i] === "\\") {
        result += s.slice(i, i + 2)
        i += 2
      } else if (s[i] !== "`") result += s[i++]
      else {
        let n = 0
        while (s[i + n] === "`") n++
        let close = -1
        for (let j = i + n; j < s.length && close < 0; ) {
          if (s[j] !== "`") j++
          else {
            let m = 0
            while (s[j + m] === "`") m++
            if (m === n) close = j
            j += m
          }
        }
        if (close < 0) {
          result += s.slice(i, i + n)
          i += n
        } else {
          result += s.slice(i, close + n).replace(/[^\n]/g, " ")
          i = close + n
        }
      }
    }
    return result
  }
  let unit: number[] = []
  const flush = () => {
    if (unit.length === 0) return
    const blanked = blank(unit.map((i) => lines[i] ?? "").join("\n")).split("\n")
    unit.forEach((i, k) => {
      out[i] = blanked[k] ?? ""
    })
    unit = []
  }
  let fenced = false
  lines.forEach((line, i) => {
    if (/^\s*(```|~~~)/.test(line)) {
      flush()
      fenced = !fenced
    } else if (fenced || line.trim() === "") flush()
    else {
      if (BLOCK_START.test(line)) flush()
      unit.push(i)
    }
  })
  flush()
  return out
}
/** For each line of a body (as `withoutCode` leaves it), the place it stands in: the number of the heading or numbered paragraph it is under, followed by ` step N` in the row or item N of a numbered list there. */
const placesOf = (lines: string[]): string[] => {
  let section = ""
  let step = ""
  return lines.map((line, i) => {
    const previousBlank = i === 0 || (lines[i - 1] ?? "").trim() === ""
    const heading = /^#{1,6}\s+(\d+(?:\.\d+)*)\.?\s/.exec(line)
    const paragraph = /^\s*(?:[-*]\s+)?(\d+(?:\.\d+)+)\.\s/.exec(line)
    const numbered = /^\s*\|\s*(\d+)\.\s/.exec(line) ?? /^\s{0,3}(\d+)\.\s/.exec(line)
    if (heading !== null || paragraph !== null) {
      section = (heading ?? paragraph)?.[1] ?? ""
      step = ""
    } else if (numbered !== null) step = numbered[1] ?? ""
    else if ((previousBlank && /^\S/.test(line)) || /^\s*\|/.test(line)) step = ""
    return step === "" ? section : `${section} step ${step}`
  })
}
type LevelPhrase = { levels: string[]; where: string }
/** The phrases of a body that name a level (with the section, or the step of a table row or numbered item, each stands in) and the tokens `L0`, `L1`, `L2` outside code that are no part of a phrase (line number in the body, text around it). */
const levelMentions = (body: string): { phrases: LevelPhrase[]; stray: Array<{ line: number; token: string; near: string }> } => {
  const lines = withoutCode(body)
  const where = placesOf(lines)
  const text = lines.join("\n")
  const lineAt = (index: number) => text.slice(0, index).split("\n").length - 1
  const phrases = [...text.matchAll(LEVEL_PHRASE)].map((m) => ({ levels: [...m[0].matchAll(LEVEL_TOKEN)].map((t) => t[0]), where: where[lineAt(m.index)] ?? "" }))
  const rest = text.replace(LEVEL_PHRASE, (m) => m.replace(/[^\n]/g, " "))
  const source = body.split("\n")
  const stray = [...rest.matchAll(LEVEL_TOKEN)].map((m) => {
    const line = lineAt(m.index)
    return { line, token: m[0], near: (source[line] ?? "").trim().slice(0, 100) }
  })
  return { phrases, stray }
}
/** `ATIP-0001` to `ATIP-0007`, `ATIP-0009`: runs of three or more consecutive numbers are written as a range; a requirement other than `mandatory` follows its specification in parentheses, and ends a run. */
const idList = (list: Spec[]): string => {
  const items = list.map((s) => ({ id: s.id, n: Number(/(\d+)$/.exec(s.id)?.[1] ?? "-1"), mark: asString(s.header["requirement"]) === "mandatory" ? "" : ` (${asString(s.header["requirement"])})` }))
  const out: string[] = []
  for (let i = 0; i < items.length; ) {
    let j = i
    while (j + 1 < items.length && items[j]?.mark === "" && items[j + 1]?.mark === "" && (items[j + 1]?.n ?? 0) === (items[j]?.n ?? 0) + 1) j++
    const first = items[i]
    const last = items[j]
    if (first === undefined || last === undefined) break
    if (j - i >= 2) out.push(`\`${first.id}\` to \`${last.id}\``)
    else for (let k = i; k <= j; k++) out.push(`\`${items[k]?.id ?? ""}\`${items[k]?.mark ?? ""}`)
    i = j + 1
  }
  return out.join(", ")
}
/** `ATIP-0009` 1.2, 1.4; `ATIP-0038` 1 step 2, step 4: the sentences of one level in the specifications of another, by section. */
const sentenceList = (list: Array<{ spec: Spec; where: string[] }>): string =>
  list
    .map(({ spec, where }) => {
      const bySection = new Map<string, string[]>()
      for (const w of where) {
        const [section = "", step = ""] = w.split(" step ")
        bySection.set(section, [...(bySection.get(section) ?? []), ...(step === "" ? [] : [`step ${step}`])])
      }
      const parts = [...bySection].flatMap(([section, steps]) => (steps.length === 0 ? [section] : [`${section} ${steps.join(", ")}`])).filter((p) => p !== "")
      return `\`${spec.id}\`${parts.length === 0 ? "" : ` ${parts.join(", ")}`}`
    })
    .join("; ")
const generateLevels = (specs: Spec[]): string => {
  const current = specs.filter(levelled).sort((a, b) => a.id.localeCompare(b.id))
  const mentions = new Map(current.map((s) => [s.id, levelMentions(s.body).phrases]))
  const rows: string[] = []
  for (const level of LEVEL_NAMES) {
    for (const binding of BINDINGS) {
      const own = current.filter((s) => levelOf(s) === level && bindingOf(s) === binding)
      const other = current
        .filter((s) => bindingOf(s) === binding && levelOf(s) !== level)
        .map((s) => ({ spec: s, where: [...new Set((mentions.get(s.id) ?? []).filter((p) => p.levels.includes(level)).map((p) => p.where))] }))
        .filter(({ where }) => where.length > 0)
      rows.push(`| ${level} | ${binding} | ${own.length === 0 ? "—" : idList(own)} | ${other.length === 0 ? "—" : sentenceList(other)} |`)
    }
  }
  return `${[
    "# Levels of the specifications",
    "",
    GENERATED,
    "",
    "The `x-level` of a specification is the level of the body of its document: every sentence of it that does not say \"At Lx\". A sentence of another level says so with the words \"At L0\", \"At L1\" or \"At L2\" (`ATIP-0009` 1.2). Levels are cumulative and mean the same capability set on every binding. A specification is listed under the binding its file name gives (`cli-`, `http-`, `mcp-`; none is the core); one that is not `mandatory` carries its requirement.",
    "",
    "| Level | Binding | Specifications whose body is of this level | Sentences of this level in a specification of another |",
    "| --- | --- | --- | --- |",
    ...rows,
  ].join("\n")}\n`
}

// ---- the minors of a wire contract (ATIP-0004 5) ----
// A closed minor is written once, in a section "The minors of `<wire>`" of a specification of that wire, as a paragraph
// "N.M. **The list of `X.Y`.**" and a table of `Specification` and `Revision`; it is fixed and is only checked. The open minor of a
// wire is the one after the last closed (`N.0` when none is closed); its list is generated into spec/MINORS.md from the headers.
const MINORS_HEADING = /^## \d+\. The minors of `([^`]+)`$/
const CLOSED_LEAD = /^\d+\.\d+\. \*\*The list of `(\d+\.\d+)`\.\*\*$/
const CLOSED_PREFIX = /^\d+\.\d+\. \*\*The list of/
const CLOSED_HEADER = "| Specification | Revision |"
const CLOSED_SEPARATOR = "| --- | --- |"
const CLOSED_ROW = /^\| `([A-Z]+-\d{4})` \| (\d+\.\d+) \|$/
type ClosedMinor = { wire: string; minor: string; file: string; rows: Array<{ id: string; rev: string }> }
/** The closed minors the specifications write, and what is wrong with the way they write them (a problem is `[file, text]`). */
const closedMinors = (specs: Spec[]): { minors: ClosedMinor[]; problems: Array<[string, string]> } => {
  const minors: ClosedMinor[] = []
  const problems: Array<[string, string]> = []
  for (const s of specs) {
    const lines = s.body.split("\n")
    lines.forEach((line, at) => {
      const heading = MINORS_HEADING.exec(line)
      if (heading === null) return
      const wire = heading[1] ?? ""
      let end = lines.findIndex((l, k) => k > at && l.startsWith("## "))
      if (end < 0) end = lines.length
      for (let k = at + 1; k < end; k++) {
        const text = lines[k] ?? ""
        if (CLOSED_PREFIX.test(text) && !CLOSED_LEAD.test(text)) problems.push([s.file, `${JSON.stringify(text)} starts a closed list and does not read "N.M. **The list of \`X.Y\`.**"`])
        const lead = CLOSED_LEAD.exec(text)
        if (lead === null) continue
        const minor = lead[1] ?? ""
        const rows: Array<{ id: string; rev: string }> = []
        let n = k + 1
        while ((lines[n] ?? "") === "") n++
        if (lines[n] !== CLOSED_HEADER || lines[n + 1] !== CLOSED_SEPARATOR) problems.push([s.file, `the closed minor ${minor} has no table headed ${CLOSED_HEADER}`])
        else {
          for (n += 2; n < end && (lines[n] ?? "").startsWith("|"); n++) {
            const row = CLOSED_ROW.exec(lines[n] ?? "")
            if (row === null) problems.push([s.file, `the closed minor ${minor} has the row ${JSON.stringify(lines[n])}, which is not \`| \`<ID>\` | <revision> |\``])
            else rows.push({ id: row[1] ?? "", rev: row[2] ?? "" })
          }
        }
        minors.push({ wire, minor, file: s.file, rows })
      }
    })
  }
  return { minors, problems }
}
/** The minor a wire has open: the one after its last closed, or `N.0` for `atip/N`. */
const openMinor = (wire: string, closed: ClosedMinor[]): string | undefined => {
  const major = /^[a-z]+\/(\d+)$/.exec(wire)?.[1]
  if (major === undefined) return undefined
  const numbers = closed.filter((c) => c.wire === wire && c.minor.startsWith(`${major}.`)).map((c) => Number(c.minor.split(".")[1]))
  return `${major}.${numbers.length === 0 ? 0 : Math.max(...numbers) + 1}`
}
/** spec/MINORS.md: for each wire, the list of its open minor as the headers give it. */
const generateMinors = (specs: Spec[]): string => {
  const { minors } = closedMinors(specs)
  const wires = [...new Set(specs.map((s) => asString(s.header["wire"])).filter((w) => w !== "none" && w !== ""))].sort()
  const out = [
    "# Open minors of the wire contracts",
    "",
    GENERATED,
    "",
    "The working list of each wire contract's open minor, generated from the headers of the specifications. An open minor is not fixed and binds no one (`ATIP-0004` 5.2); the list of a closed minor is in `ATIP-0004` 5.",
    "",
  ]
  for (const wire of wires) {
    const minor = openMinor(wire, minors)
    if (minor === undefined) continue
    out.push(`## \`${wire}\`, minor \`${minor}\``, "", "| Specification | Revision | Status | Title |", "| --- | --- | --- | --- |")
    for (const s of [...specs].filter((x) => asString(x.header["wire"]) === wire && statusOf(x) !== "withdrawn").sort((a, b) => a.id.localeCompare(b.id))) out.push(`| \`${s.id}\` | ${lastRev(s)} | ${statusOf(s)} | ${cell(asString(s.header["title"]))} |`)
    out.push("")
  }
  return `${out.join("\n").replace(/\n+$/, "")}\n`
}

// ---- the slugs of the split: a registry row names the specification that will own it by slug until the number exists ----
const slugsOf = (root: Root): string[] => {
  const text = root.read("proposals/spec-split.md") ?? ""
  const from = text.indexOf("## 3. The list")
  if (from < 0) return []
  const to = text.indexOf("\n## ", from + 5)
  return [...text.slice(from, to < 0 ? undefined : to).matchAll(/^\| `([a-z][a-z0-9-]*)` \| \d+ \|/gm)].map((m) => m[1] ?? "")
}

// ---- the coverage file (spec/coverage.json): every MUST of a wire contract, and what judges it ----
const COVERAGE = "spec/coverage.json"
const RULES = "crates/atip-check/src/checks/mod.rs"
const NAMES: JO = { type: "array", minItems: 1, items: { type: "string" } }
const WORDS: JO = { type: "string", pattern: "\\S" }
const COVERAGE_SCHEMA: JO = {
  type: "object",
  required: ["rows"],
  additionalProperties: false,
  properties: { rows: { type: "array", items: { type: "object", required: ["spec", "section", "text"], additionalProperties: false, properties: { spec: WORDS, section: WORDS, text: WORDS, checks: NAMES, tests: NAMES, gap: WORDS, reason: WORDS } } } },
}
type Cover = { spec: string; section: string; text: string; checks?: string[]; tests?: string[]; gap?: string; reason?: string }
/** The first words of a sentence, as a message names it. */
const opening = (sentence: string) => {
  const words = sentence.split(" ")
  return JSON.stringify(words.length > 8 ? `${words.slice(0, 8).join(" ")}…` : sentence)
}
/** A sentence, and the places in its text of the MUSTs that bind. */
type Sentence = { place: string; text: string; musts: number[] }
/** The sentences of a body, in its order, as the head of this file cuts them. */
const sentencesOf = (body: string): Sentence[] => {
  const source = body.split("\n")
  const code = withoutCode(body)
  const places = placesOf(code)
  const out: Sentence[] = []
  // a block, and the same block with its code blanked: the two have one length, so a position in one is that position in the other
  let text = ""
  let bare = ""
  let place = ""
  const add = (part: string, blanked: string) => {
    text += text === "" ? part : ` ${part}`
    bare += bare === "" ? blanked : ` ${blanked}`
  }
  const flush = () => {
    const marker = /^(?:(?:#{1,6}|[-*+]|\d+(?:\.\d+)*\.)\s+)*/.exec(text)?.[0].length ?? 0
    let from = marker
    const cut = (to: number) => {
      const oneSpace = (s: string) => s.replace(/\s+/g, " ").trim()
      const sentence = oneSpace(text.slice(from, to))
      // the sentence with every character of its code masked and none taken out, so that a MUST keeps its place
      const masked = oneSpace(text.slice(from, to).split("").map((c, i) => (bare[from + i] === " " && c.trim() !== "" ? "\0" : c)).join(""))
      const musts = /^The key words MUST\b.*\bBCP 14\b/.test(sentence) ? [] : [...masked.matchAll(/\bMUST\b/g)].map((m) => m.index)
      if (sentence !== "") out.push({ place, text: sentence, musts })
      from = to
    }
    for (const m of bare.slice(marker).matchAll(/[.!?]["')\]*]*(?=\s)/g)) {
      const end = marker + m.index + m[0].length
      if (/^\s+[A-Z`*"([]/.test(text.slice(end)) && !/\b(?:e\.g|i\.e|vs|cf)\.$/.test(bare.slice(0, end))) cut(end)
    }
    cut(text.length)
    text = ""
    bare = ""
  }
  source.forEach((line, i) => {
    const blanked = code[i] ?? ""
    // a blank line, a fence and a line of fenced code are empty without their code
    if (blanked === "") return flush()
    if (BLOCK_START.test(line)) flush()
    if (text === "") place = places[i] ?? ""
    const start = line.length - line.trimStart().length
    if (line[start] !== "|") return add(line.trim(), blanked.slice(start, line.trimEnd().length))
    const bars = [...line.matchAll(/(?<!\\)\|/g)].map((m) => m.index)
    bars.forEach((bar, n) => {
      const to = bars[n + 1] ?? line.length
      add(line.slice(bar + 1, to), blanked.slice(bar + 1, to))
      flush()
    })
  })
  flush()
  return out
}
/** X7: the rows of spec/coverage.json against the specifications, the checker's rules and the test files. `counts` is the line a passing run prints. */
const checkCoverage = (head: Root, specs: Spec[], bad: (where: string, text: string) => void): { counts: string } => {
  let rows: Cover[] = []
  const file = head.read(COVERAGE)
  if (file === undefined) bad(COVERAGE, "does not exist")
  else {
    try {
      const doc = JSON.parse(file) as Json
      const errors: string[] = []
      validate(COVERAGE_SCHEMA, doc, COVERAGE_SCHEMA, "", errors)
      for (const e of errors) bad(COVERAGE, `is not a list of rows: ${e}`)
      // COVERAGE_SCHEMA has just held the document to this shape
      const held = doc as { rows: Cover[] }
      if (errors.length === 0) rows = held.rows
    } catch (e) {
      bad(COVERAGE, `does not parse as JSON: ${e instanceof Error ? e.message : String(e)}`)
    }
  }
  const rules = new Set([...(head.read(RULES) ?? "").matchAll(/\bdef\(\s*"([^"]+)"/g)].map((m) => m[1]))
  const read = new Map(specs.filter((s) => s.problems.length === 0).map((s) => [s.id, { spec: s, sentences: sentencesOf(s.body) }]))
  const sections = new Map<string, string>()
  for (const [id, { sentences }] of read) {
    for (const { place, text } of sentences) {
      const at = `${id} ${place}`
      const before = sections.get(at)
      sections.set(at, before === undefined ? text : `${before} ${text}`)
    }
  }
  const quotes = new Map<string, string[]>()
  let whole = 0
  let part = 0
  let reasoned = 0
  for (const row of rows) {
    const at = `${row.spec} ${row.section}`
    const quoted = row.text.replace(/\s+/g, " ").trim()
    const named = `${at} ${opening(quoted)}:`
    quotes.set(at, [...(quotes.get(at) ?? []), quoted])
    if (!(sections.get(at) ?? "").includes(quoted)) bad(COVERAGE, `${named} the text is not in section ${row.section} of ${row.spec}`)
    for (const id of row.checks ?? []) if (!rules.has(id)) bad(COVERAGE, `${named} names the check ${id}, which ${RULES} does not define`)
    for (const path of row.tests ?? []) if (!head.exists(path)) bad(COVERAGE, `${named} names the test ${path}, which does not exist`)
    const judged = row.checks !== undefined || row.tests !== undefined
    if (!judged && row.reason === undefined) bad(COVERAGE, `${named} has no check, no test and no reason`)
    if (!judged && row.gap !== undefined) bad(COVERAGE, `${named} has a gap and no check or test`)
    if (row.gap !== undefined) part++
    else if (judged) whole++
    else reasoned++
  }
  for (const [id, { spec, sentences }] of read) {
    if (asString(spec.header["wire"]) === "none" || statusOf(spec) === "withdrawn") continue
    for (const { place, text, musts } of sentences) {
      const held = quotes.get(`${id} ${place}`) ?? []
      const missed = musts.filter((at) => !held.some((q) => q.includes(text) || [...text.matchAll(new RegExp(RegExp.escape(q), "g"))].some((m) => m.index <= at && at < m.index + q.length)))
      if (missed.length > 0 && missed.length === musts.length) bad(COVERAGE, `${id} ${place} ${opening(text)}: no row quotes this sentence of spec/${spec.file}`)
      else for (const at of missed) bad(COVERAGE, `${id} ${place} ${opening(text)}: no row quotes its ${opening(text.slice(at))} of spec/${spec.file}`)
    }
  }
  return { counts: `coverage: ${whole} judged whole, ${part} judged in part, ${reasoned} only a reason` }
}

// ---- the check ----
type Result = { problems: string[]; notes: string[]; counts: string }
const RULE_ORDER = ["R1", "R2", "R3", "R4", "R5", "R6", "R7", "X1", "X2", "X3", "X4", "X5", "X6", "X7"]
const PINNED_REFERENCE = /^[\w.-]+\/[\w.-]+@[0-9a-f]{7,64}$/

const check = (head: Root, base: Root | undefined, schemas: Root, slugs: string[]): Result => {
  const problems: string[] = []
  const notes: string[] = []
  const bad = (rule: string, where: string, text: string) => problems.push(`${rule} ${where}: ${text}`)
  const specs = loadSpecs(head)
  const baseSpecs = base === undefined ? [] : loadSpecs(base)
  const params = loadParams(head)
  const headerSchema = JSON.parse(schemas.read("spec/ATIP-0000.header.schema.json") ?? "{}") as JO
  const registrySchema = JSON.parse(schemas.read("spec/registries.schema.json") ?? "{}") as JO
  const byId = new Map<string, Spec>()
  const regProblems: string[] = []
  const registries = loadRegistries(head, regProblems, "")
  problems.push(...regProblems)
  const baseRegistries = base === undefined ? [] : loadRegistries(base, [], "base ")
  const number = (id: string) => Number(id.slice(params.prefix.length + 1))
  const idOf = (n: number) => `${params.prefix}-${String(n).padStart(4, "0")}`
  const mine = (id: string) => id.startsWith(`${params.prefix}-`)
  const exists = (path: string) => head.exists(path.replace(/#.*$/, ""))

  // R1
  const files = new Map<string, string>()
  for (const s of specs) {
    const prior = files.get(s.id)
    if (prior !== undefined) bad("R1", `spec/${s.file}`, `the id ${s.id} is also the id of ${prior}`)
    files.set(s.id, s.file)
    if (!byId.has(s.id)) byId.set(s.id, s)
    if (!(s.file === `${s.id}.md` || s.file.startsWith(`${s.id}-`))) bad("R1", `spec/${s.file}`, `the file name does not begin with the header's id ${s.id}`)
  }
  const numbers = [...byId.keys()].filter(mine).map(number).sort((a, b) => a - b)
  const top = Math.max(-1, ...baseSpecs.filter((s) => mine(s.id)).map((s) => number(s.id)))
  for (let n = 0; n < (numbers.at(-1) ?? -1); n++) {
    if (!numbers.includes(n) && !params.gaps.includes(idOf(n))) bad("R1", "spec/", `the number ${idOf(n)} is missing: a number is the previous highest plus one, unless the parameters declare the gap`)
  }
  if (base !== undefined) {
    for (const s of baseSpecs) if (!byId.has(s.id)) bad("R1", `spec/${s.file}`, `the base has ${s.id} and the change lacks it`)
    numbers.filter((n) => n > top).forEach((n, i) => {
      if (n !== top + 1 + i && !params.gaps.includes(idOf(n))) bad("R1", "spec/", `the new number ${idOf(n)} is not the previous highest (${top < 0 ? "none" : idOf(top)}) plus one`)
    })
  }

  // R2
  for (const s of specs) {
    for (const p of s.problems) bad("R2", `spec/${s.file}`, p)
    if (s.problems.length > 0) continue
    const errors: string[] = []
    validate(headerSchema, s.header, headerSchema, "", errors)
    for (const e of errors) bad("R2", `spec/${s.file}`, `the header does not validate against ATIP-0000.header.schema.json: ${e}`)
    const title = s.body.split("\n").find((l) => l.trim() !== "") ?? ""
    if (title !== `# ${s.id}: ${asString(s.header["title"])}`) bad("R2", `spec/${s.file}`, `the title line is ${JSON.stringify(title)}, not "# ${s.id}: ${asString(s.header["title"])}"`)
  }

  // R3
  for (const s of specs) {
    const pins = revisionsOf(s).flatMap((r) => asList(r["pins"]).filter(isObject).filter((p) => asString(p["commit"]) !== "").map((p) => asString(p["spec"])))
    for (const dep of listOf(s.header["depends"])) {
      const [id = "", rev = ""] = dep.split("@")
      if (mine(id)) {
        const target = byId.get(id)
        if (target === undefined) {
          bad("R3", `spec/${s.file}`, `depends ${dep}, which is no file of this repository`)
          continue
        }
        if (statusOf(s) === "stable" && ["draft", "candidate"].includes(statusOf(target))) bad("R3", `spec/${s.file}`, `is stable and depends on ${id}, which is ${statusOf(target)}`)
        // ATIP-0000 3.10
        const current = lastRev(target)
        if (!revisionsOf(target).some((e) => asString(e["rev"]) === rev)) bad("R3", `spec/${s.file}`, `depends ${dep}, a revision ${id} has not reached: its revision is ${current}`)
        else if (FROM_CANDIDATE.includes(statusOf(s)) && rev.split(".")[0] !== current.split(".")[0]) bad("R3", `spec/${s.file}`, `is ${statusOf(s)} and depends ${dep}, of an old MAJOR: the revision of ${id} is ${current}`)
      } else if (!pins.includes(dep)) bad("R3", `spec/${s.file}`, `depends ${dep} of another repository, and no revision entry pins it with that repository's commit`)
    }
    for (const member of ["replaces", "replaced-by"]) {
      for (const id of listOf(s.header[member])) {
        if (mine(id)) {
          if (!byId.has(id)) bad("R3", `spec/${s.file}`, `${member} ${id}, which is no file of this repository`)
        } else if (!pins.some((p) => p.startsWith(`${id}@`))) bad("R3", `spec/${s.file}`, `${member} ${id} of another repository, and no revision entry pins it with that repository's commit`)
      }
    }
  }
  // ATIP-0000 3.9: the members of a group that are draft, candidate or stable have one status
  for (const group of groupsOf(byId)) {
    const ids = group.map((s) => s.id).join(", ")
    notes.push(`group ${ids}`)
    if (new Set(group.map(statusOf).filter((status) => STATUS_RANK[status] !== undefined)).size > 1) bad("R3", "spec/", `the group ${ids} has more than one status: ${group.map((s) => `${s.id} ${statusOf(s)}`).join(", ")}`)
  }

  // R5
  const owned = (id: string) => registries.flatMap((r) => r.rows.filter((row) => row.spec === id).map((row) => ({ registry: r.name, row })))
  for (const r of registries) {
    const errors: string[] = []
    validate(registrySchema, r.doc, registrySchema, "", errors)
    for (const e of errors) bad("X1", `spec/registries/${r.file}`, `does not validate against registries.schema.json: ${e}`)
    if (r.name !== r.file.replace(/\.json$/, "")) bad("X1", `spec/registries/${r.file}`, `names the registry ${JSON.stringify(r.name)}, not ${r.file.replace(/\.json$/, "")}`)
    const times = new Map<string, number>()
    for (const row of r.rows) {
      times.set(row.key, (times.get(row.key) ?? 0) + 1)
      if (!byId.has(row.spec)) {
        const numbered = specs.find((s) => s.file === `${s.id}-${row.spec}.md`)
        if (numbered !== undefined) bad("R5", `spec/registries/${r.file}`, `the row ${row.key} names the slug ${row.spec}, and spec/${numbered.file} now exists: name ${numbered.id}`)
        else if (!slugs.includes(row.spec)) bad("R5", `spec/registries/${r.file}`, `the row ${row.key} names the spec ${row.spec}, which does not exist`)
      }
    }
    for (const [key, n] of times) if (n > 1) bad("R5", `spec/registries/${r.file}`, `the key ${key} is in the registry ${n} times`)
    const declared = isObject(r.doc["declared-in"]) ? r.doc["declared-in"] : undefined
    if (declared !== undefined) {
      const text = head.read(asString(declared["file"]))
      const block = text === undefined ? undefined : new RegExp(String.raw`export const ${escapeRe(asString(declared["export"]))}\b[^=]*= \{([\s\S]*?)\n\}`).exec(text)?.[1]
      if (block === undefined) bad("X1", `spec/registries/${r.file}`, `declared-in names ${asString(declared["export"])} in ${asString(declared["file"])}, which is not there`)
      else for (const m of block.matchAll(/^\s+([A-Za-z][A-Za-z0-9_]*):/gm)) if (!r.rows.some((row) => row.key === m[1])) bad("R5", `spec/registries/${r.file}`, `the code declares ${m[1]} (${asString(declared["file"])}) and the registry has no row for it`)
    }
  }
  for (const r of baseRegistries) {
    const now = registries.find((x) => x.name === r.name)
    for (const row of r.rows.filter((x) => x.state === "retired")) {
      const later = now?.rows.find((x) => x.key === row.key)
      if (later === undefined || later.state !== "retired") bad("R5", `spec/registries/${r.file}`, `the key ${row.key} was retired in the base and is ${later === undefined ? "gone" : `${later.state} again`}: a key is never reused`)
    }
  }
  for (const s of specs) {
    const rows = owned(s.id)
    const live = rows.filter(({ row }) => row.state !== "retired" && STABILITY_RANK[row.stability] !== undefined)
    const rank = STATUS_RANK[statusOf(s)]
    if (rank !== undefined && live.length > 0) {
      const least = live.reduce((a, b) => ((STABILITY_RANK[b.row.stability] ?? 0) < (STABILITY_RANK[a.row.stability] ?? 0) ? b : a))
      if (rank > (STABILITY_RANK[least.row.stability] ?? 0)) bad("R5", `spec/${s.file}`, `its status ${statusOf(s)} is more stable than its least stable row, ${least.registry}/${least.row.key} (${least.row.stability})`)
    }
    if (statusOf(s) !== "stable") for (const { registry, row } of rows) if (row.stability === "stable" && row.state !== "retired") bad("R5", `spec/${s.file}`, `owns the stable row ${registry}/${row.key} and its status is ${statusOf(s)}, not stable`)
    for (const name of listOf(s.header["registers"])) if (!rows.some(({ registry }) => registry === name)) bad("R5", `spec/${s.file}`, `registers ${name} and owns no row in it`)
  }

  // R6
  for (const s of specs) {
    revisionsOf(s).forEach((e, i) => {
      const reviewers = Array.isArray(e["reviewer"]) ? listOf(e["reviewer"]) : [asString(e["reviewer"])]
      if (reviewers.every((r) => r === "")) bad("R6", `spec/${s.file}`, `entry ${i + 1} (${asString(e["rev"])}) has no reviewer`)
      else if (reviewers.includes(asString(e["author"]))) bad("R6", `spec/${s.file}`, `entry ${i + 1} (${asString(e["rev"])}) has its author, ${asString(e["author"])}, as its reviewer`)
    })
  }
  if (base !== undefined) {
    const everStable = (id: string) => [...registries, ...baseRegistries].some((r) => r.rows.some((row) => row.spec === id && isObject(row.levels) && "stable" in row.levels))
    for (const s of specs) {
      const was = baseSpecs.find((b) => b.id === s.id)
      if (was === undefined) continue
      const added = revisionsOf(s).slice(revisionsOf(was).length)
      if ((statusOf(s) !== statusOf(was) || lastRev(s) !== lastRev(was)) && added.length === 0) bad("R6", `spec/${s.file}`, `its status or revision changed (${statusOf(was)} ${lastRev(was)} to ${statusOf(s)} ${lastRev(s)}) and no revision entry was added`)
      if (!everStable(s.id)) continue
      // ATIP-0000 8.2: an incompatible change, a withdrawal, or a deprecation because a spec replaces it needs the decision, cited by the entry that makes it
      const changed = statusOf(s) !== statusOf(was)
      const covered = changed && (statusOf(s) === "withdrawn" || (statusOf(s) === "deprecated" && listOf(s.header["replaced-by"]).length > 0))
      if (covered && !added.some((e) => asString(e["status"]) === statusOf(s))) bad("R6", `spec/${s.file}`, `its status changed to ${statusOf(s)}, which ATIP-0000 8.2 covers, and no added entry records it in status, so no entry cites the decision`)
      for (const e of added) {
        if (!(asString(e["class"]) === "major" || (covered && asString(e["status"]) === statusOf(s)))) continue
        const decision = asString(e["decision"])
        if (decision === "") bad("R6", `spec/${s.file}`, `entry ${asString(e["rev"])} is a change of a contract that was ever stable (ATIP-0000 8.2) and cites no decision`)
        else if (!head.exists(decision)) bad("R6", `spec/${s.file}`, `entry ${asString(e["rev"])} cites the decision ${decision}, which is not a file`)
      }
    }
    for (const r of baseRegistries) {
      const now = registries.find((x) => x.name === r.name)
      for (const row of r.rows) {
        const later = now?.rows.find((x) => x.key === row.key)
        for (const [level, entry] of Object.entries(isObject(row.levels) ? row.levels : {})) {
          if (later === undefined) bad("R6", `spec/registries/${r.file}`, `the base has the level ${level} of ${row.key} and the change lacks the row`)
          else if (!same(later.levels?.[level], entry)) bad("R6", `spec/registries/${r.file}`, `the base has the level ${level} of ${row.key} and the change ${later.levels?.[level] === undefined ? "lacks" : "alters"} it`)
        }
      }
    }
  } else notes.push("no base (--base <ref>): the parts of R1 (an id the base has), R5 (a retired key reused) and R6 (a revision, a decision, a level the base has) that compare with it were not applied")

  // R7
  for (const s of specs) {
    if (!FROM_CANDIDATE.includes(statusOf(s))) continue
    const conformance = asString(s.header["conformance"])
    if (conformance === "") bad("R7", `spec/${s.file}`, `is ${statusOf(s)} and has no conformance`)
    else if (!exists(conformance)) bad("R7", `spec/${s.file}`, `conformance names ${conformance}, which does not exist`)
    const implemented = listOf(s.header["implemented-in"])
    if (implemented.length === 0) bad("R7", `spec/${s.file}`, `is ${statusOf(s)} and has no implemented-in`)
    for (const p of implemented) if (!PINNED_REFERENCE.test(p) && !exists(p)) bad("R7", `spec/${s.file}`, `implemented-in names ${p}, which does not exist`)
  }

  // R4
  for (const [file, text] of Object.entries(generate(specs))) {
    const have = head.read(`spec/${file}`)
    if (have === undefined) bad("R4", `spec/${file}`, "does not exist; run scripts/specs.ts --write")
    else if (have !== text) bad("R4", `spec/${file}`, "differs from the generated one; nobody edits it by hand (run scripts/specs.ts --write)")
  }

  // X5: the owner of a row names the row's registry in `registers`
  for (const s of specs) {
    const named = listOf(s.header["registers"])
    for (const name of new Set(owned(s.id).map(({ registry }) => registry))) if (!named.includes(name)) bad("X5", `spec/${s.file}`, `owns a row of ${name} and does not name it in registers`)
  }

  // X4: the minors of a wire contract: spec/MINORS.md is what the headers give, and a closed minor is a list that holds
  {
    const have = head.read("spec/MINORS.md")
    if (have === undefined) bad("X4", "spec/MINORS.md", "does not exist; run scripts/specs.ts --write")
    else if (have !== generateMinors(specs)) bad("X4", "spec/MINORS.md", "differs from the generated one; nobody edits it by hand (run scripts/specs.ts --write)")
    const { minors, problems: written } = closedMinors(specs)
    for (const [file, text] of written) bad("X4", `spec/${file}`, text)
    const seen = new Set<string>()
    for (const c of minors) {
      const where = `spec/${c.file}`
      if (seen.has(`${c.wire} ${c.minor}`)) bad("X4", where, `the closed minor ${c.minor} of ${c.wire} is written twice`)
      seen.add(`${c.wire} ${c.minor}`)
      const ids = new Set<string>()
      for (const row of c.rows) {
        const target = specs.find((x) => x.id === row.id)
        if (ids.has(row.id)) bad("X4", where, `the closed minor ${c.minor} lists ${row.id} twice`)
        ids.add(row.id)
        if (target === undefined) bad("X4", where, `the closed minor ${c.minor} lists ${row.id}, which is no file of this repository`)
        else if (asString(target.header["wire"]) !== c.wire) bad("X4", where, `the closed minor ${c.minor} of ${c.wire} lists ${row.id}, whose wire is ${asString(target.header["wire"])}`)
        else if (!revisionsOf(target).some((e) => asString(e["rev"]) === row.rev)) bad("X4", where, `the closed minor ${c.minor} lists ${row.id}@${row.rev}, a revision that ${row.id} has never had`)
      }
    }
  }

  // X1: each registry against the table, list or rules it was taken from. A table is compared as the registry renders it with its
  // `columns`, row by row on the first cell; a list or numbered rules are compared by key and data.
  for (const r of registries) {
    const sources = (Array.isArray(r.doc["source"]) ? r.doc["source"] : [r.doc["source"]]).filter(isObject)
    if (sources.length === 0) continue
    const where = `spec/registries/${r.file}`
    const shown = (c: string | undefined) => JSON.stringify((c ?? "").length > 60 ? `${(c ?? "").slice(0, 57)}...` : (c ?? ""))
    // a `document` names a specification by its id (the file is spec/<id>.md or spec/<id>-<slug>.md) or any other file by its stem
    const fileOf = (document: string) => (/^[A-Z]{2,4}-\d{4}$/.test(document) ? (specs.find((s) => s.id === document)?.file ?? `${document}.md`) : `${document}.md`)
    const kinds = new Set(sources.map((source) => asString(source["form"])))
    if (sources.length > 1 && kinds.size > 1) {
      bad("X1", where, `source mixes the forms ${[...kinds].join(" and ")}: the places of one registry are all tables, all lists or all numbered rules`)
      continue
    }
    const rendered = renderTable(r)
    const tables: Array<{ cells: string[]; place: string }> = []
    const keyed = new Map<string, { data: JO; place: string }>()
    let isTable = false
    for (const source of sources) {
      const file = fileOf(asString(source["document"]))
      const place = `spec/${file} ${asString(source["anchor"])}`
      const text = head.read(`spec/${file}`)
      if (text === undefined) {
        bad("X1", where, `source names ${asString(source["document"])}, and spec/${file} does not exist`)
        continue
      }
      const read = readSource(text, source)
      if (typeof read === "string") {
        bad("X1", where, `${read} in spec/${file}`)
        continue
      }
      if ("table" in read) {
        isTable = true
        if (!same(rendered.header, read.table.header)) bad("X1", where, `the columns render the header ${JSON.stringify(rendered.header)} and ${place} has ${JSON.stringify(read.table.header)}`)
        for (const cells of read.table.rows) tables.push({ cells, place })
      } else {
        for (const [key, data] of read.keyed) {
          const twin = keyed.get(key)
          if (twin !== undefined) bad("X1", where, `the row ${key} is in ${twin.place} and in ${place}`)
          else keyed.set(key, { data, place })
        }
      }
    }
    // a registry taken from tables is compared as the registry renders it with its `columns`, row by row on the first cell; one taken from a list or numbered rules is compared by key and data
    const place = `spec/${fileOf(asString(sources[0]?.["document"]))} ${asString(sources[0]?.["anchor"])}${sources.length > 1 ? " and the others named in source" : ""}`
    if (isTable) {
      const wanted = new Map<string, { cells: string[]; place: string }>()
      for (const t of tables) {
        const twin = wanted.get(t.cells[0] ?? "")
        if (twin !== undefined) bad("X1", where, `the row ${shown(t.cells[0])} is in ${twin.place} and in ${t.place}`)
        else wanted.set(t.cells[0] ?? "", t)
      }
      for (const row of rendered.rows) {
        const found = wanted.get(row.cells[0] ?? "")
        if (found === undefined) bad("X1", where, `the row ${row.key} renders as ${shown(row.cells[0])}, which is the first cell of no row of ${place}`)
        else {
          const differing = rendered.header.map((h, n) => ({ h, n })).filter(({ n }) => row.cells[n] !== found.cells[n])
          if (differing.length > 0) bad("X1", where, `the row ${row.key} disagrees with ${found.place} in ${differing.map(({ h }) => JSON.stringify(h)).join(", ")}: the registry renders ${shown(row.cells[differing[0]?.n ?? 0])} and the spec has ${shown(found.cells[differing[0]?.n ?? 0])}`)
        }
      }
      const rendering = new Set(rendered.rows.map((row) => row.cells[0]))
      for (const t of tables) if (!rendering.has(t.cells[0] ?? "")) bad("X1", where, `${t.place} has the row ${shown(t.cells[0])} and the registry has none`)
    } else {
      for (const [key, found] of keyed) {
        const have = r.rows.find((row) => row.key === key)
        if (have === undefined) bad("X1", where, `${found.place} has the row ${key} and the registry has none`)
        else if (!same(have.data, found.data)) bad("X1", where, `the row ${key} disagrees with ${found.place} in ${Object.keys(found.data).filter((c) => !same(have.data?.[c], found.data[c])).join(", ") || "its members"}`)
      }
      for (const row of r.rows) if (!keyed.has(row.key)) bad("X1", where, `the row ${row.key} is in no row of ${place}`)
    }
  }

  // X2: the parameters; one a specification needs must be set
  if (!params.present) bad("X2", "spec/PARAMETERS.md", "does not exist (ATIP-0000 9)")
  if (params.error !== undefined) bad("X2", "spec/PARAMETERS.md", params.error)
  for (const name of params.unset) if (!UNSETTABLE.includes(name)) bad("X2", "spec/PARAMETERS.md", `unset names ${name}, which is not a parameter this check knows (${UNSETTABLE.join(", ")})`)
  const needs = (name: string, why: string) => {
    if (params.unset.includes(name)) bad("X2", "spec/PARAMETERS.md", `${name} is not set, and ${why}`)
  }
  if (specs.some((s) => ["deprecated", "withdrawn"].includes(statusOf(s)))) needs("deprecation-window", "a specification is deprecated or withdrawn (ATIP-0000 4.1)")
  if (specs.some((s) => statusOf(s) === "stable")) {
    needs("admissions", "a specification is stable (ATIP-0000 8.2)")
    if (specs.some((s) => statusOf(s) === "stable" && listOf(s.header["binds"]).some((p) => p !== "tool"))) needs("implementations-other-parties", "a stable specification binds a party other than tool (ATIP-0000 7)")
    if (params.implementations === undefined) bad("X2", "spec/PARAMETERS.md", "implementations is not set, and a specification is stable (ATIP-0000 7)")
  }
  if (params.present) {
    const named = registries.map((r) => r.file.replace(/\.json$/, "")).sort().join(", ")
    if (params.registries.slice().sort().join(", ") !== named) bad("X2", "spec/PARAMETERS.md", `registries lists ${params.registries.join(", ") || "none"} and spec/registries/ holds ${named || "none"}`)
    for (const s of specs) for (const party of listOf(s.header["binds"])) if (!params.parties.includes(party) && s.id !== idOf(0)) bad("X2", `spec/${s.file}`, `binds ${party}, which the parameters do not name as a party`)
  }

  // X3: the level a header states
  for (const s of specs) {
    const level = s.header["x-level"]
    if (level !== undefined && !["L0", "L1", "L2"].includes(asString(level))) bad("X3", `spec/${s.file}`, `x-level is ${JSON.stringify(level)}, not L0, L1 or L2`)
    if (level === undefined && asString(s.header["wire"]) !== "none" && s.problems.length === 0) bad("X3", `spec/${s.file}`, "its wire is not none and its header states no x-level")
  }

  // X6: spec/LEVELS.md is what the headers and the phrases give, and a body names a level in a phrase and in no other words
  {
    const have = head.read("spec/LEVELS.md")
    if (have === undefined) bad("X6", "spec/LEVELS.md", "does not exist; run scripts/specs.ts --write")
    else if (have !== generateLevels(specs)) bad("X6", "spec/LEVELS.md", "differs from the generated one; nobody edits it by hand (run scripts/specs.ts --write)")
    for (const s of specs.filter(levelled)) {
      for (const { line, token, near } of levelMentions(s.body).stray) bad("X6", `spec/${s.file}`, `line ${s.offset + line + 1} names ${token} in words the levels table does not read (a level is named by "At L0", "At L1" or "At L2", several as "At L0, L1 and L2", and by nothing else): ${JSON.stringify(near)}`)
    }
  }

  // X7: every MUST has a row in spec/coverage.json, and every row holds
  const { counts } = checkCoverage(head, specs, (where, text) => bad("X7", where, text))

  problems.sort((a, b) => RULE_ORDER.indexOf(a.split(" ")[0] ?? "") - RULE_ORDER.indexOf(b.split(" ")[0] ?? ""))
  return { problems, notes, counts }
}

// ---- the self-test ----
/** What the check finds in a fixture: the files of `valid/` with the fixture's laid over them. */
const fixtureResult = (repo: string, name: string): Result => {
  const dir = join(repo, "scripts", "fixtures", "specs")
  const valid = walk(join(dir, "valid"))
  const own = walk(join(dir, name))
  const layer = (under: Map<string, string>, over: (rel: string) => string | undefined) => {
    const files = new Map(under)
    for (const [rel, text] of own) {
      const at = over(rel)
      if (at !== undefined) files.set(at, text)
    }
    return files
  }
  const marker = (rel: string) => ["expect", "counts", "against-base", "delete"].includes(rel)
  const head = layer(valid, (rel) => (marker(rel) || rel.startsWith("base/") ? undefined : rel))
  for (const rel of (own.get("delete") ?? "").split("\n").map((l) => l.trim()).filter((l) => l !== "")) head.delete(rel)
  if (!name.startsWith("r4-") && !name.startsWith("x4-stale-")) {
    const specs = loadSpecs(memRoot(head))
    for (const [file, text] of Object.entries({ ...generate(specs), "MINORS.md": generateMinors(specs) })) head.set(`spec/${file}`, text)
  }
  if (!name.startsWith("x6-table-")) head.set("spec/LEVELS.md", generateLevels(loadSpecs(memRoot(head))))
  const base = own.has("against-base") ? layer(valid, (rel) => (rel.startsWith("base/") ? rel.slice("base/".length) : undefined)) : undefined
  return check(memRoot(head), base === undefined ? undefined : memRoot(base), dirRoot(repo), slugsOf(memRoot(head)))
}
const fixtureProblems = (repo: string, name: string): string[] => fixtureResult(repo, name).problems

const selfTest = (repo: string): number => {
  const dir = join(repo, "scripts", "fixtures", "specs")
  const rulesBroken = new Set<string>()
  let failed = 0
  let ran = 0
  for (const name of readdirSync(dir).sort()) {
    const expected = (readFileSync(join(dir, name, "expect"), "utf8")).split("\n").filter((l) => l !== "").sort()
    const { problems, counts } = fixtureResult(repo, name)
    const got = problems.sort()
    const wanted = join(dir, name, "counts")
    const expectedCounts = existsSync(wanted) ? readFileSync(wanted, "utf8").trim() : undefined
    const miscounted = expectedCounts !== undefined && expectedCounts !== counts
    ran++
    for (const line of expected) rulesBroken.add(line.split(" ")[0] ?? "")
    if (!same(got, expected) || miscounted) {
      failed++
      console.log(`FAIL  fixture ${name}`)
      for (const line of expected.filter((l) => !got.includes(l))) console.log(`        expected: ${line}`)
      for (const line of got.filter((l) => !expected.includes(l))) console.log(`        got:      ${line}`)
      if (miscounted) console.log(`        counts: expected ${JSON.stringify(expectedCounts)}, got ${JSON.stringify(counts)}`)
    } else console.log(`ok    fixture ${name}: ${expected.length === 0 ? "valid" : expected[0]}`)
  }
  // The JSON Schema check itself. `minimum` is a keyword only the status schema uses (spec/status.schema.json, scripts/status.ts).
  const atLeastOne: JO = { type: "integer", minimum: 1 }
  for (const [value, expected] of [[1, []], [7, []], [0, ["/: is less than 1"]], [-3, ["/: is less than 1"]]] as [number, string[]][]) {
    const got: string[] = []
    validate(atLeastOne, value, atLeastOne, "", got)
    if (same(got, expected)) console.log(`ok    validator minimum: ${value} ${expected[0] ?? "is valid"}`)
    else {
      failed++
      console.log(`FAIL  validator minimum: ${value} gave ${JSON.stringify(got)}, expected ${JSON.stringify(expected)}`)
    }
  }
  // `anyOf`, which the status schema uses for the method of a row's use (an enum, an `x-` string or null).
  const oneWay: JO = { anyOf: [{ enum: ["a"] }, { type: "string", pattern: "^x-" }, { type: "null" }] }
  for (const [value, expected] of [["a", []], ["x-own", []], [null, []], ["b", ["/: matches none of the alternatives"]], [3, ["/: matches none of the alternatives"]]] as [Json, string[]][]) {
    const got: string[] = []
    validate(oneWay, value, oneWay, "", got)
    if (same(got, expected)) console.log(`ok    validator anyOf: ${JSON.stringify(value)} ${expected[0] ?? "is valid"}`)
    else {
      failed++
      console.log(`FAIL  validator anyOf: ${JSON.stringify(value)} gave ${JSON.stringify(got)}, expected ${JSON.stringify(expected)}`)
    }
  }
  for (const rule of ["R1", "R2", "R3", "R4", "R5", "R6", "R7"]) {
    if (!rulesBroken.has(rule)) {
      failed++
      console.log(`FAIL  no fixture breaks ${rule}`)
    }
  }
  console.log(`${ran} fixtures, ${failed} failed`)
  return failed
}

// ---- main ----
const main = () => {
  const args = process.argv.slice(2)
  const repo = args.find((a, i) => !a.startsWith("--") && args[i - 1] !== "--base") ?? join(import.meta.dir, "..")
  if (args.includes("--self-test")) process.exit(selfTest(repo) === 0 ? 0 : 1)
  const head = dirRoot(repo)
  if (args.includes("--write")) {
    const specs = loadSpecs(head)
    for (const [file, text] of Object.entries({ ...generate(specs), "MINORS.md": generateMinors(specs), "LEVELS.md": generateLevels(specs) })) writeFileSync(join(repo, "spec", file), text)
    console.log("wrote spec/INDEX.md, spec/CHANGES.md, spec/MINORS.md and spec/LEVELS.md")
    return
  }
  const ref = args.includes("--base") ? args[args.indexOf("--base") + 1] : undefined
  const sha = ref === undefined ? undefined : Bun.spawnSync(["git", "-C", repo, "rev-parse", "--verify", "--quiet", `${ref}^{commit}`], { stdout: "pipe" }).stdout.toString().trim()
  if (ref !== undefined && sha === "") {
    console.error(`scripts/specs.ts: the base ${ref} is not a commit of this repository`)
    process.exit(2)
  }
  if (ref !== undefined) console.log(`base  ${ref} (${sha})`)
  const { problems, notes, counts } = check(head, ref === undefined ? undefined : gitRoot(repo, ref), head, slugsOf(head))
  for (const p of problems) console.log(`FAIL  ${p}`)
  for (const n of notes) console.log(`note  ${n}`)
  if (problems.length === 0) console.log(counts)
  const rows = loadRegistries(head, [], "").reduce((n, r) => n + r.rows.length, 0)
  console.log(`${loadSpecs(head).length} specifications, ${rows} registry rows, ${problems.length} problems`)
  if (problems.length > 0) process.exit(1)
}

export { readSource, fixtureProblems, dirRoot, loadSpecs, validate, withoutCode, levelOf, LEVEL_PHRASE, LEVEL_TOKEN }
export type { Json, JO }
if (import.meta.main) main()
