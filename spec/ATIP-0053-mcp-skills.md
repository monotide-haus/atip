---
id: ATIP-0053
title: MCP Skills extension
status: candidate
requirement: mandatory
binds: [tool]
wire: atip/2
depends: [ATIP-0040@3.1, ATIP-0046@1.1]
conformance: spec/coverage.json
implemented-in: [packages/atip, crates/atip]
x-level: L2
revisions:
  - {rev: "1.0", date: "2026-12-03", class: major, author: atip-COL, reviewer: Spec2Review, summary: "first numbered draft: how the guides are also served through the MCP Skills extension, with the capabilities and the refusal that go with it, moved from the MCP binding without a change of rule"}
  - {rev: "1.1", date: "2026-12-23", class: minor, author: atip-COL, reviewer: CloseReview, status: candidate, summary: "candidate: every MUST names its check in `spec/coverage.json`, or the reason why no program can judge it"}
---

# ATIP-0053: MCP Skills extension

This specification defines, in the `atip/2` contract, how an MCP server also serves the guides of `ATIP-0046` through the MCP Skills extension (`io.modelcontextprotocol/skills`) and MCP `resources`, what `server/discover` declares for it, and how an unknown URI is refused.

The key words MUST, MUST NOT, REQUIRED, SHOULD, SHOULD NOT, RECOMMENDED, MAY and OPTIONAL are to be read as in BCP 14 (RFC 2119, RFC 8174) when, and only when, they appear in all capitals.

## 1. Guides through the MCP Skills extension (`io.modelcontextprotocol/skills`)

1.1. At L2, in addition to serving `skills.list` and `skills.get` through `read` (ATIP-0046 1), the server MUST
expose the same guides as a derived surface through the MCP Skills extension (`io.modelcontextprotocol/skills`) and MCP
`resources`:

1. **Capabilities.** `server/discover` declares `resources: {}` and
   `extensions: {"io.modelcontextprotocol/skills": {}}` (with no `directoryRead`).
2. **Skill URIs and `SKILL.md` content.** Each guide with `id: "<name>"` (`^[a-z][a-z0-9]*(-[a-z0-9]+)*$`, at most 64
   characters) and `description` (1 to 1,024 characters) corresponds to a skill directory `skill://<name>` whose primary
   file is `skill://<name>/SKILL.md`. The content of `skill://<name>/SKILL.md` is:
   ```markdown
   ---
   name: <name>
   description: <description>
   ---

   <data.text of skills.get for this guide>
   ```
   The YAML frontmatter contains only `name` and `description` (no `allowed-tools`, `license`, `compatibility` or
   `metadata`). If the guide has extended material when `skills.get` is called with `full: true`, that full text is
   served as a second file at `skill://<name>/references/full.md`.
3. **Static resource manifest.** For each guide, its `resources` manifest in `skills/list` and `skills/get` is a static
   array (never `"dynamic"`): one entry `{uri, digest, size}` per file (`skill://<name>/SKILL.md`, and
   `skill://<name>/references/full.md` when present), where `size` is the UTF-8 byte length of the file and `digest` is
   `"sha256:"` followed by 64 lowercase hexadecimal characters of the SHA-256 over the file's raw UTF-8 bytes.
4. **`skills/list` and `skills/get`.**
   - `skills/list` returns `resultType: "complete"`, `ttlMs`, `cacheScope` (`"public"` when guides are identical for all
     callers), and `skills`: one entry `{uri: "skill://<name>", frontmatter: {name, description}, resources}` per guide
     in catalog order, in a single page (no `nextCursor`).
   - `skills/get` returns `resultType: "complete"` and the matching skill entry for `params.uri` (`"skill://<name>"`); an
     unknown URI is refused with the JSON-RPC error `-32602` (`Invalid params`).
5. **`resources/list`, `resources/templates/list` and `resources/read`.**
   - `resources/list` returns `resultType: "complete"`, `ttlMs`, `cacheScope`, and `resources`: one entry
     `{uri, name, description, mimeType: "text/markdown"}` for every file of every guide (for `SKILL.md`, `name` and
     `description` equal the frontmatter's), and nothing else.
   - `resources/templates/list` returns `resultType: "complete"` and `resourceTemplates: []`.
   - `resources/read` returns `resultType: "complete"` and `contents: [{uri, mimeType: "text/markdown", text}]` for a
     known guide file URI, or the JSON-RPC error `-32602` (`Invalid params`) for an unknown URI.

1.2. The catalog is not exposed as MCP resources, and MCP prompts (`prompts/list`, `prompts/get`) are not served.

## 2. Capabilities declared by `server/discover`

This is the part for the Skills extension of the last bullet of the list of `ATIP-0012` 3.1; the part for the Tasks extension is in `ATIP-0055` 3.1.

2.1. At L2, `capabilities` also declares `resources: {}` and `extensions: {"io.modelcontextprotocol/skills": {}}` (section 1).

## 3. Framing failures (Table T10)

This is the part for the skill URIs of a row of the table of framing failures of the MCP binding. The row was one row for the task methods and for the skill URIs, cut at its semicolon: the part for the task methods is in `ATIP-0055` 4. The other rows of that table are in `ATIP-0012` 2.4, `ATIP-0039` 3 and `ATIP-0055` 4.

| Situation | MCP response |
|---|---|
| `skills/get` or `resources/read` with an unknown URI | JSON-RPC `error` `-32602` (`Invalid params`) |
