// Checks that every citation of a section of the spec resolves: the document exists and has the section, the step, the
// rule or the table the citation names. Run through scripts/validate.sh; needs no packages.
//
//   bun run scripts/citations.ts [repo]            exits 1 on a citation that does not resolve or cannot be classified
//   bun run scripts/citations.ts [repo] --forms    also lists each form of citation with its count
//
// The documents are the files of spec/*.md, by stem (`core`, `binding-http`, `ATIP-0000`), except that a numbered
// specification's file may carry a slug (ATIP-0000 2.5): `ATIP-0001-envelope.md` is the document `ATIP-0001`, cited by its id
// (`ATIP-0001 3.1`) or by its file (`spec/ATIP-0001-envelope.md 3.1`, `spec/ATIP-0001.md 3.1`). The letter of an annex is
// read from its title (`# Annex S: …`). Anchors are read from them: numbered headings and annex headings (`7.4`, `S2`), numbered
// paragraphs (`2.1.3`), numbered list items and table rows under an anchor (`7.4 step 5`, `S2 rule 13`, outside fenced code),
// named items (`R2` of 4.1.3: a list item opening with its bold name, or a table row whose first cell is the name, as the
// rules of ATIP-0000 11 are), and tables (`Table T10`), each defined where a heading, or the bold title of a paragraph or of
// a list item, names it, and not where some other text mentions it. A step, a rule and an item of one section are one set,
// because the documents number them alike and give no way to tell them apart: `step 3` and `rule 3` are the same anchor.
// Citations are read from the files in SCANNED, in the forms of DOC_HEADS and the table, annex and section forms after
// them. A table with no binding named, in a file that names none, fails as unclassified. A step, a rule, a section or a bare
// section number that names no document leans on its context: it is counted and, with --forms, listed, and not checked.
import { existsSync, readdirSync, readFileSync, statSync } from "node:fs"
import { join } from "node:path"

const repo = process.argv[2] && !process.argv[2].startsWith("--") ? process.argv[2] : join(import.meta.dir, "..")
const showForms = process.argv.includes("--forms")

const FILES = readdirSync(join(repo, "spec")).filter((f) => f.endsWith(".md")).map((f) => f.slice(0, -3)).sort()
/** The document a file is: `ATIP-0001-envelope` is `ATIP-0001` (ATIP-0000 2.5); any other file is its stem. */
const docOfFile = (file: string): string => /^([A-Z]{2,4}-\d{4})-[a-z0-9][a-z0-9-]*$/.exec(file)?.[1] ?? file
const FILE_OF = new Map(FILES.map((f) => [docOfFile(f), f]))
const STEMS = [...FILE_OF.keys()].sort()
const pathOf = (doc: string) => `spec/${FILE_OF.get(doc) ?? doc}.md`
const NUMBERED = STEMS.filter((s) => /^ATIP-\d+$/.test(s))
const NAMED = STEMS.filter((s) => !NUMBERED.includes(s))
const BINDINGS = STEMS.filter((s) => s.startsWith("binding-")).map((s) => s.slice("binding-".length))
/** The annex a letter names, from the title of each annex: `# Annex S: …`. */
const ANNEX: Record<string, string> = {}
for (const stem of STEMS) {
  const letter = /^# Annex ([A-Z]):/.exec(readFileSync(join(repo, pathOf(stem)), "utf8"))?.[1]
  if (letter !== undefined) ANNEX[letter] = stem
}
const LETTERS = Object.keys(ANNEX).join("")
const alt = (words: string[]) => words.map((w) => w.replace(/[.*+?^${}()|[\]\\]/g, "\\$&")).join("|")

// ---- the anchors of the spec ----
type Anchors = { sections: Set<string>; items: Map<string, Set<number>>; named: Map<string, Set<string>>; tables: Map<string, string> }
const anchors = new Map<string, Anchors>()

const HEADING = new RegExp(String.raw`^#{1,6}\s+([${LETTERS}]?\d+(?:\.\d+)*)\.?\s`)
const PARAGRAPH = /^\s*(?:[-*]\s+)?(\d+(?:\.\d+)+)\.\s/
const ITEM = /^\s{0,4}(?:\|\s*)?(\d+)\.\s/
const NAMED_ITEM = /^\s*(?:[-*]\s+\*\*([A-Z]\d+)\.\*\*|\|\s*([A-Z]\d+)\s*\|)/
const TABLE_NAMES = /\bTables?\s+(T\d+[a-z]?(?:(?:,|\s+and|,\s+and|\s+to)\s+T\d+[a-z]?)*)/
/** What a line defines a table by: a heading, or the bold title that opens a numbered paragraph or a list item. */
const TITLE = /^\s*(?:[-*]\s+)?\d+(?:\.\d+)*\.\s+\*\*(.*?)\*\*/

for (const stem of STEMS) {
  const found: Anchors = { sections: new Set(), items: new Map(), named: new Map(), tables: new Map() }
  let current = ""
  let fenced = false
  for (const line of readFileSync(join(repo, pathOf(stem)), "utf8").split("\n")) {
    if (/^\s*```/.test(line)) fenced = !fenced
    if (fenced) continue
    const heading = HEADING.exec(line)?.[1]
    const own = heading ?? PARAGRAPH.exec(line)?.[1]
    if (own !== undefined) {
      current = own
      found.sections.add(own)
      if (!found.items.has(own)) found.items.set(own, new Set())
    } else if (current !== "") {
      const item = ITEM.exec(line)?.[1]
      if (item !== undefined) found.items.get(current)?.add(Number(item))
      const named = NAMED_ITEM.exec(line)?.slice(1).find((g) => g !== undefined)
      if (named !== undefined) found.named.set(current, (found.named.get(current) ?? new Set()).add(named))
    }
    const title = heading !== undefined ? line : TITLE.exec(line)?.[1]
    const names = title === undefined ? undefined : TABLE_NAMES.exec(title)?.[1]
    if (names !== undefined && current !== "") for (const name of names.match(/T\d+[a-z]?/g) ?? []) if (!found.tables.has(name)) found.tables.set(name, current)
  }
  anchors.set(stem, found)
}

// ---- the files with citations ----
type Source = { path: string; lines: string[]; spec: boolean; doc?: string }
const SKIP = new Set(["node_modules", "target", "dist", ".git"])
const walk = (dir: string, keep: (path: string) => boolean): string[] => {
  const out: string[] = []
  for (const entry of readdirSync(join(repo, dir), { withFileTypes: true })) {
    const path = join(dir, entry.name)
    if (SKIP.has(entry.name)) continue
    if (entry.isDirectory()) out.push(...walk(path, keep))
    else if (keep(path)) out.push(path)
  }
  return out
}
const SCANNED: string[] = [
  ...walk("crates", (p) => p.endsWith(".rs")),
  ...walk("packages/atip/src", () => true),
  ...walk("packages/atip/test", () => true),
  ...walk("scripts", (p) => /^scripts\/[^/]+\.ts$/.test(p) && p !== "scripts/citations.ts"),
  ...walk("approaches", (p) => p.endsWith(".md")),
  // STATUS.md is generated on demand from the headers and not tracked: a local copy must not change the result
  ...walk("spec", (p) => p.endsWith(".md") && p !== "spec/STATUS.md"),
  "examples/README.md",
  "README.md",
  "CHANGELOG.md",
].filter((p) => existsSync(join(repo, p)) && statSync(join(repo, p)).isFile())
/** The generated files that list revisions: a cell `1.1` is a revision, and the summaries they copy from headers say `1.2` of the specification the line names, not of the list. (A pin `ATIP-0009@1.1` is a revision anywhere: the bare rule leaves a number after `@` alone.) */
const REVISION_LISTS = ["spec/CHANGES.md", "spec/MINORS.md"]
/** What stands before the revision in a row of a closed minor's list, which ATIP-0004 5 holds: the number after it is a revision too. */
const CLOSED_ROW_LEAD = /(?:^|\n)\| `[A-Z]+-\d{4}` \| $/

/** The lines of a file that carry citations: all of them, but of CHANGELOG.md only the `## Unreleased` section (the rest is history). */
const sourceOf = (path: string): Source => {
  let lines = readFileSync(join(repo, path), "utf8").split("\n")
  if (path === "CHANGELOG.md") {
    let unreleased = false
    lines = lines.map((line) => {
      if (line.startsWith("## ")) unreleased = line.trim() === "## Unreleased"
      return unreleased ? line : ""
    })
  }
  const code = /\.(rs|ts|mjs)$/.test(path)
  if (code) lines = lines.map((line) => line.replace(/^\s*(?:\/\/[/!]?|\*)\s?/, ""))
  const doc = STEMS.find((d) => path === pathOf(d))
  return { path, lines, spec: doc !== undefined, ...(doc === undefined ? {} : { doc }) }
}

// ---- the citations ----
type Citation = { path: string; line: number; text: string; form: string; doc?: string; anchor?: string; steps?: number[]; named?: string; kind?: string; end?: number }
const found: Citation[] = []
const unclassified: string[] = []
const relative: string[] = []

const NUMBER = String.raw`\d+(?:\.\d+)*(?![\w]|-\d|\.\d)`
const ANCHOR = String.raw`(?:[${LETTERS}]\d+(?![\w.]\d)|${NUMBER})`
const NUMBERS = String.raw`\d+(?:\s*(?:-|–|to|and|,)\s*\d+)*`
const WORD = String.raw`(?:step|rule|item)`
/** What may follow an anchor: a named item (`R2`) and steps (`step 5`, `steps 4-6`, `step 2 and step 3`), in code quotes or not. */
const QUALIFIER = String.raw`\`?(?:\s+(R\d+))?(?:\`?,?\s+((?:steps|rules|items)\s+${NUMBERS}|${WORD}\s+\d+(?:\s*(?:,|and)\s*${WORD}\s+\d+)*)(?!\s+of\b))?`
const SEPARATOR = String.raw`(?:\s*,\s*|\s+and\s+|\s+or\s+|\s*[–-]\s*|\s+to\s+)`
const LIST = new RegExp(String.raw`\`?\s*(${ANCHOR})${QUALIFIER}`, "y")
const BINDING_WORDS = alt(BINDINGS)
const DOC_HEADS: Array<{ form: string; re: RegExp; doc: (m: RegExpExecArray) => string | undefined }> = [
  { form: "spec/<doc>.md N", re: new RegExp(String.raw`(?<![\w/.-])spec\/(${alt([...FILES, ...STEMS])})\.md\`?\s+(?=[${LETTERS}]?\d)`, "g"), doc: (m) => docOfFile(m[1] ?? "") },
  { form: "ATIP-NNNN N", re: /(?<![\w/.-])(ATIP-\d+)(?:\.md)?`?\s+(?=\d)/g, doc: (m) => m[1] },
  { form: "<doc> N", re: new RegExp(String.raw`(?<![\w/.-])(${alt(NAMED)})(?:\.md)?\`?\s+(?=[${LETTERS}]?\d)`, "g"), doc: (m) => m[1] },
  { form: "<X> binding N", re: new RegExp(String.raw`(?<![\w/.-])(${alt(BINDINGS.map((b) => b.toUpperCase()))})\s+binding\`?\s+(?=\d)`, "g"), doc: (m) => `binding-${(m[1] ?? "").toLowerCase()}` },
  { form: "<x> N", re: new RegExp(String.raw`(?<![\w/.-])(${BINDING_WORDS})\`?\s+(?=\d)`, "g"), doc: (m) => `binding-${m[1]}` },
  { form: "Annex <L>N", re: new RegExp(String.raw`(?<![\w/.-])Annex\s+(?=[${LETTERS}]\d)`, "g"), doc: () => undefined },
]

/** The numbers of a list of steps: `2, 7 and 8` is 2, 7, 8; `4-6` and `1 to 3` are ranges; a range that runs backwards is NaN. */
const expand = (list: string | undefined): number[] => {
  const out: number[] = []
  const parts = (list ?? "").split(/\s*(?:and|,)\s*/).filter((part) => part !== "")
  for (const part of parts) {
    const [from, to] = part.split(/\s*(?:-|–|to)\s*/).map(Number)
    if (from === undefined) continue
    if (to !== undefined && to < from) out.push(Number.NaN)
    for (let n = from; n <= (to ?? from); n++) out.push(n)
  }
  return out
}
/** The steps a qualifier names: `steps 4-6` or `step 2 and step 3`. */
const stepsOf = (qualifier: string | undefined): number[] =>
  qualifier === undefined ? [] : /^(?:steps|rules|items)/.test(qualifier) ? expand(qualifier.replace(/^\w+\s+/, "")) : (qualifier.match(/\d+/g) ?? []).map(Number)

type Entry = { anchor: string; doc: string | undefined; steps: number[]; named?: string; end: number }
/** Parses the list of anchors that follows a document head: `4.1.2 and 4.1.3`, `7.4 step 5`, `S1 and S2`, `4.3 steps 4-6`, `4.1.3 R2`. */
const readList = (text: string, from: number, doc: string | undefined): Entry[] => {
  const out: Entry[] = []
  let at = from
  for (;;) {
    LIST.lastIndex = at
    const m = LIST.exec(text)
    if (m === null) break
    const anchor = m[1] ?? ""
    const entry: Entry = { anchor, doc: doc ?? ANNEX[anchor[0] ?? ""] ?? out[out.length - 1]?.doc, steps: stepsOf(m[3]), end: at + m[0].length }
    if (m[2] !== undefined) entry.named = m[2]
    out.push(entry)
    at = entry.end
    const next = new RegExp(`(?:\\s*\\([a-z]\\))?${SEPARATOR}(?=${ANCHOR})`, "y")
    next.lastIndex = at
    const sep = next.exec(text)
    if (sep === null) break
    at += sep[0].length
  }
  return out
}

/** The binding a file is about, from its path: `crates/atip/src/check/http_exchange.rs` is `http`; none when its path names none or several. */
const bindingOfPath = (path: string): string | undefined => {
  const named = BINDINGS.filter((b) => path.split(/[/_.-]/).includes(b))
  return named.length === 1 ? named[0] : undefined
}

const scan = (source: Source) => {
  const text = source.lines.join("\n")
  const starts: number[] = []
  let offset = 0
  for (const line of source.lines) {
    starts.push(offset)
    offset += line.length + 1
  }
  const lineAt = (at: number) => {
    let lo = 0
    let hi = starts.length - 1
    while (lo < hi) {
      const mid = (lo + hi + 1) >> 1
      if ((starts[mid] ?? 0) <= at) lo = mid
      else hi = mid - 1
    }
    return lo + 1
  }
  const consumed: Array<[number, number]> = []
  const isConsumed = (at: number) => consumed.some(([a, b]) => at >= a && at < b)
  const add = (at: number, end: number, c: Omit<Citation, "path" | "line" | "text">) => {
    consumed.push([at, end])
    found.push({ path: source.path, line: lineAt(at), text: text.slice(at, end).replace(/\s+/g, " "), end, ...c })
  }
  /** The binding a table is of when a citation of one binding comes right before it: `HTTP binding 4.1, Table T3`, `http 4.3 step 7, Table T10`. */
  const nearestDocBefore = (at: number): string | undefined => {
    let last: Citation | undefined
    for (const c of found) if (c.path === source.path && c.kind === "section" && c.end !== undefined && c.end <= at && (last?.end ?? -1) < c.end) last = c
    if (last?.doc !== undefined && (last.doc.startsWith("binding-") || NUMBERED.includes(last.doc)) && last.end !== undefined && /^[\s,;(`]*(?:and |or |of )?\s*$/.test(text.slice(last.end, at))) return last.doc
    // the numbered specification named right before the table: `ATIP-0011 Table T3`
    const numbered = /(?<![\w-])([A-Z]{2,4}-\d{4})`?\s+$/.exec(text.slice(Math.max(0, at - 24), at))?.[1]
    if (numbered !== undefined) return numbered
    // the binding named right before the table: `HTTP binding Table T2`, `binding-http Table T2`
    const named = new RegExp(String.raw`(?:(${alt(BINDINGS.map((b) => b.toUpperCase()))})\s+binding|binding-(${BINDING_WORDS})(?:\.md)?)\`?\s+$`).exec(text.slice(Math.max(0, at - 24), at))
    const b = (named?.[1] ?? named?.[2])?.toLowerCase()
    return b === undefined ? undefined : `binding-${b}`
  }

  // a document head and its list of anchors
  for (const head of DOC_HEADS) {
    head.re.lastIndex = 0
    for (let m = head.re.exec(text); m !== null; m = head.re.exec(text)) {
      if (isConsumed(m.index)) continue
      const doc = head.doc(m)
      const list = readList(text, m.index + m[0].length, doc)
      if (list.length === 0) continue
      const end = list[list.length - 1]?.end ?? m.index
      const prefixed = /(?:step|rule|item)s?\s+(\d+(?:\s*(?:-|–|to|and|,)\s*\d+)*)\s+of\s+$/.exec(text.slice(Math.max(0, m.index - 40), m.index))
      if (prefixed !== null && list[0] !== undefined) list[0].steps = expand(prefixed[1])
      for (const entry of list) add(m.index, entry.end, { form: head.form, ...(entry.doc === undefined ? {} : { doc: entry.doc }), anchor: entry.anchor, steps: entry.steps, ...(entry.named === undefined ? {} : { named: entry.named }), kind: "section" })
      consumed.push([m.index, end])
      head.re.lastIndex = end
    }
  }

  // tables: `Table T10`, `Tables T5, T6`, with a step
  const tables = new RegExp(String.raw`(?<![\w/.-])Tables?\s+T\d+[a-z]?(?:(?:,|\s+and|,\s+and|\s+to)\s+T\d+[a-z]?)*(?:,?\s+((?:steps)\s+${NUMBERS}|${WORD}\s+\d+(?:\s*(?:,|and)\s*${WORD}\s+\d+)*)(?!\s+of\b))?( of (?:each|the three|every) binding)?`, "g")
  for (let m = tables.exec(text); m !== null; m = tables.exec(text)) {
    const names = m[0].match(/T\d+[a-z]?/g) ?? []
    const steps = stepsOf(m[1])
    const every = m[2] !== undefined
    const near = nearestDocBefore(m.index)
    const doc = near ?? (source.doc?.startsWith("binding-") ? source.doc : undefined) ?? (bindingOfPath(source.path) === undefined ? undefined : `binding-${bindingOfPath(source.path)}`)
    for (const name of names) {
      // a table named inside the specification that holds it is that specification's own
      if (near === undefined && !every && source.doc !== undefined && NUMBERED.includes(source.doc) && anchors.get(source.doc)?.tables.has(name) === true) {
        add(m.index, m.index + m[0].length, { form: "Table T<n> (own specification)", doc: source.doc, anchor: name, steps, kind: "table" })
        continue
      }
      // a table that only one document has needs no more to say which; one that several hold (the bindings, the numbered specifications
      // a table moved to) is named by its document
      const only = STEMS.filter((d) => anchors.get(d)?.tables.has(name))
      if (doc === undefined && !every && only.length === 1) add(m.index, m.index + m[0].length, { form: "Table T<n> (one document has it)", doc: only[0], anchor: name, steps, kind: "table" })
      else if (every) for (const b of BINDINGS) add(m.index, m.index + m[0].length, { form: "Table T<n> of each binding", doc: `binding-${b}`, anchor: name, steps, kind: "table" })
      else add(m.index, m.index + m[0].length, { form: "Table T<n>", ...(doc === undefined ? {} : { doc }), anchor: name, steps, kind: "table" })
    }
    // the numbers that go on after a table of a document named right before it, `ATIP-0014 Table T3, 3.2 and 3.5`, are sections of that document
    if (near !== undefined && !every) {
      const sep = new RegExp(`(?:\\s*\\([a-z]\\))?${SEPARATOR}(?=${ANCHOR})`, "y")
      sep.lastIndex = m.index + m[0].length
      const more = sep.exec(text)
      if (more !== null) {
        const from = m.index + m[0].length
        for (const entry of readList(text, from + more[0].length, near)) add(m.index, entry.end, { form: "number after a table", doc: near, anchor: entry.anchor, steps: entry.steps, ...(entry.named === undefined ? {} : { named: entry.named }), kind: "section" })
      }
    }
  }

  // a section named in the spec's own words: `section 9`, `sections 5 and 8`
  if (source.spec) {
    const own = /(?<![\w/.-])sections?\s+(?=\d)/g
    for (let m = own.exec(text); m !== null; m = own.exec(text)) {
      if (isConsumed(m.index)) continue
      const list = readList(text, m.index + m[0].length, source.doc)
      for (const entry of list) add(m.index, entry.end, { form: "section N (spec)", ...(source.doc === undefined ? {} : { doc: source.doc }), anchor: entry.anchor, steps: entry.steps, ...(entry.named === undefined ? {} : { named: entry.named }), kind: "section" })
    }
    // a bare number in the spec's own words, `(7.4)`, `12.4 step 5`: in the document the file is; not in the generated lists of revisions, whose `1.1` is a revision
    const bare = /(?<![\w./`"'§$#:=@-])(\d+(?:\.\d+)+)(?![\w]|-\d|\.\d)/g
    const qualifier = new RegExp(QUALIFIER, "y")
    for (let m = bare.exec(text); m !== null; m = bare.exec(text)) {
      if (isConsumed(m.index) || isAnchorDefinition(text, m.index) || REVISION_LISTS.includes(source.path) || (source.doc === "ATIP-0004" && CLOSED_ROW_LEAD.test(text.slice(Math.max(0, m.index - 24), m.index)))) continue
      const before = text.slice(Math.max(0, m.index - 14), m.index)
      if (/(?:OpenAPI|ATIP|RFC|YAML|version|minor|draft|ES|v)\s*$/.test(before)) continue
      if (m[1]?.split(".").includes("0")) continue
      qualifier.lastIndex = m.index + m[0].length
      const q = qualifier.exec(text)
      const end = q !== null && (q[1] !== undefined || q[2] !== undefined) ? m.index + m[0].length + q[0].length : m.index + m[0].length
      add(m.index, end, { form: "bare N.N (spec)", ...(source.doc === undefined ? {} : { doc: source.doc }), anchor: m[1] ?? "", steps: stepsOf(q?.[2]), ...(q?.[1] === undefined ? {} : { named: q[1] }), kind: "section" })
    }
  }
  // a section number with no document outside the spec: it leans on its context and is listed, not checked
  if (!source.spec) {
    const loneNumber = /(?<![\w./`"'§$#:=@-])(\d+(?:\.\d+)+)(?![\w]|-\d|\.\d)/g
    for (let m = loneNumber.exec(text); m !== null; m = loneNumber.exec(text)) {
      const before = text.slice(Math.max(0, m.index - 14), m.index)
      if (isConsumed(m.index) || /RFC\s*\d+[^)]{0,40}$/.test(text.slice(Math.max(0, m.index - 60), m.index)) || /(?:OpenAPI|ATIP|RFC|YAML|version|minor|draft|ES|v|Bun|MSRV|crate|atip|atip-check|ECMA-262|JSON-RPC|Spec|Unicode|\.md`?)\s*$/.test(before) || m[1]?.split(".").includes("0")) continue
      relative.push(`${source.path}:${lineAt(m.index)}: ${text.slice(Math.max(0, m.index - 20), m.index + 12).replace(/\s+/g, " ")}`)
    }
  }

  // a whole annex: `Annex V`
  const annex = new RegExp(String.raw`(?<![\w/.-])Annex\s+([${LETTERS}])(?![\w.])`, "g")
  for (let m = annex.exec(text); m !== null; m = annex.exec(text)) {
    if (!isConsumed(m.index)) add(m.index, m.index + m[0].length, { form: "Annex <L> (whole)", doc: ANNEX[m[1] ?? ""], anchor: "", kind: "annex" })
  }

  // a step, a rule or a section named without its document leans on its context (the module, the paragraph, the section the
  // line is in): it is counted and listed, not checked. A section of an RFC is none of these.
  const loose = /(?<![\w/.-])(?:steps?|rules?|sections?)\s+(?=\d)/g
  for (let m = loose.exec(text); m !== null; m = loose.exec(text)) {
    if (isConsumed(m.index) || /RFC\s*\d*[^.]{0,30}$/.test(text.slice(Math.max(0, m.index - 40), m.index))) continue
    relative.push(`${source.path}:${lineAt(m.index)}: ${text.slice(m.index, m.index + 28).replace(/\s+/g, " ")}`)
  }
}

/** Whether the number at `at` is the number an anchor is defined by: at the start of a heading or of a numbered paragraph. */
const isAnchorDefinition = (text: string, at: number): boolean => {
  const start = text.lastIndexOf("\n", at - 1) + 1
  return /^\s*(?:#{1,6}\s+|[-*]\s+)?$/.test(text.slice(start, at)) && /^\d+(?:\.\d+)+\.\s/.test(text.slice(at, at + 24))
}

for (const path of SCANNED) scan(sourceOf(path))

// ---- resolution ----
const failures: string[] = []
for (const c of found) {
  const where = `${c.path}:${c.line}`
  if (c.doc === undefined) {
    unclassified.push(`${where}: ${c.text}: no document (${c.kind === "table" ? "a table that several documents hold; name the document" : "none named"})`)
    continue
  }
  const doc = anchors.get(c.doc)
  if (doc === undefined) {
    failures.push(`${where}: ${c.text}: there is no ${pathOf(c.doc)}`)
    continue
  }
  let anchor = c.anchor ?? ""
  if (c.kind === "annex") continue
  if (c.kind === "table") {
    const target = doc.tables.get(anchor)
    if (target === undefined) {
      failures.push(`${where}: ${c.text}: ${pathOf(c.doc)} has no ${c.form.startsWith("Table") ? `Table ${anchor}` : anchor}`)
      continue
    }
    anchor = target
  } else if (!doc.sections.has(anchor)) {
    failures.push(`${where}: ${c.text}: ${pathOf(c.doc)} has no section ${anchor}`)
    continue
  }
  if (c.named !== undefined && !doc.named.get(anchor)?.has(c.named)) failures.push(`${where}: ${c.text}: ${anchor} of ${pathOf(c.doc)} has no ${c.named}`)
  const items = doc.items.get(anchor) ?? new Set<number>()
  for (const n of c.steps ?? []) {
    if (Number.isNaN(n)) failures.push(`${where}: ${c.text}: a range of steps that runs backwards`)
    else if (!items.has(n)) failures.push(`${where}: ${c.text}: ${anchor} of ${pathOf(c.doc)} has no item ${n}`)
  }
}

if (showForms) {
  const counts = new Map<string, number>()
  for (const c of found) counts.set(c.form, (counts.get(c.form) ?? 0) + 1)
  for (const [form, n] of [...counts].sort((a, b) => b[1] - a[1])) console.log(`${String(n).padStart(6)}  ${form}`)
  for (const line of relative) console.log(`relative  ${line}`)
}
for (const line of [...failures, ...unclassified]) console.log(`FAIL  ${line}`)
console.log(
  `${found.length} citations in ${SCANNED.length} files, ${failures.length} unresolved, ${unclassified.length} unclassified; ` +
    `${relative.length} steps, rules, sections and section numbers named without a document are not checked (--forms lists them); ` +
    `a step, a rule and an item of a section are one set`,
)
if (failures.length + unclassified.length > 0) process.exit(1)
