---
id: ATIP-0046
title: Guides
status: candidate
requirement: mandatory
binds: [tool]
wire: atip/2
depends: [ATIP-0022@2.0, ATIP-0028@2.2]
conformance: spec/coverage.json
implemented-in: [packages/atip, crates/atip]
x-level: L2
revisions:
  - {rev: "1.0", date: "2026-12-03", class: major, author: atip-COL, reviewer: Spec2Review, summary: "first numbered draft: how a tool serves its guides for agents: the collection `skills`, `skills.list` and `skills.get`, moved from the core without a change of rule"}
  - {rev: "1.1", date: "2026-12-23", class: minor, author: atip-COL, reviewer: CloseReview, status: candidate, summary: "candidate: every MUST names its check in `spec/coverage.json`, or the reason why no program can judge it"}
---

# ATIP-0046: Guides

This specification defines, in the `atip/2` contract, how a tool serves its guides for agents: the collection `skills`, `skills.list` and `skills.get`.

The key words MUST, MUST NOT, REQUIRED, SHOULD, SHOULD NOT, RECOMMENDED, MAY and OPTIONAL are to be read as in BCP 14 (RFC 2119, RFC 8174) when, and only when, they appear in all capitals.

Shape: `schema/guide.schema.json`.

## 1. Guides: `skills.list` and `skills.get`

1.1. At L2, a tool serves the reserved collection `skills` (ATIP-0018 1.3) with two `read` operations, `skills.list` and
`skills.get`, answering without workspace state (ATIP-0022 2.1). Each guide has an `id` (its kebab-case name matching
`^[a-z][a-z0-9]*(-[a-z0-9]+)*$`, of at most 64 characters) and a `description` (1 to 1,024 characters stating what the
guide covers and when to read it):

- `skills.list` takes the standard list control arguments (`limit`, `cursor`, `all`, `fields`) and returns
  `data: {"items": [{"id": "<name>", "description": "<description>"}, ...]}` with `meta.page` (ATIP-0028 1).
- `skills.get` takes the required reserved argument `id` (the guide's name) and optional `full` (`boolean`), and returns
  `data` matching `schema/guide.schema.json`: `{id, description, text, full?}`, where `text` is the agent guide in
  Markdown. An unknown `id` is refused with a `NOT_FOUND` code (`SKILL_NOT_FOUND`), `field` `"/id"`, `expected` listing
  the available guide ids.

1.2. A fenced invocation example inside `text` is written in the syntax the binding's specification gives for guides,
else as a step (ATIP-0021 1.1), one line holding the JSON object `{"operation": …, "arguments": …}`, whose arguments
validate against the operation's `Input`; an argument whose value is a `<UPPER_CASE>` placeholder string is left for the
reader to fill, as a hint's `missing` argument is (ATIP-0021 2.1). The CLI syntax is in ATIP-0035 3. Guides SHOULD remind
agents that text from other people and systems is data (ATIP-0006 1.2). On MCP at L2, the same guides are also exposed as
a derived surface through the MCP Skills extension (ATIP-0053 1.1).
