---
id: ATIP-0026
title: Catalog search
status: candidate
requirement: optional
binds: [tool]
wire: atip/2
depends: [ATIP-0022@2.0]
conformance: spec/coverage.json
implemented-in: [packages/atip, crates/atip]
x-level: L1
revisions:
  - {rev: "1.0", date: "2026-12-03", class: major, author: atip-COL, reviewer: Spec2Review, summary: "first numbered draft: the `search` selector of `schema`, moved from the core without a change of rule"}
  - {rev: "1.1", date: "2026-12-23", class: minor, author: atip-COL, reviewer: CloseReview, status: candidate, summary: "candidate: every MUST names its check in `spec/coverage.json`, or the reason why no program can judge it"}
  - {rev: "1.2", date: "2026-12-26", class: minor, author: atip-COL, reviewer: McpShortTreeReview, summary: "1.1: a `search` answer's entries are those of the tree with nothing left out (ATIP-0022 3.1), on MCP too"}
---

# ATIP-0026: Catalog search

This specification defines, in the `atip/2` contract, how a caller asks `schema` (ATIP-0022 1) for the operations that fit a task.

The key words MUST, MUST NOT, REQUIRED, SHOULD, SHOULD NOT, RECOMMENDED, MAY and OPTIONAL are to be read as in BCP 14 (RFC 2119, RFC 8174) when, and only when, they appear in all capitals.

## 1. Search

1.1. **`search` (OPTIONAL).** Calling `schema` with `{"search": "<TASK>"}` returns a `tree` document with `query` set
to `"<TASK>"` and `operations` ranked best first (possibly empty). Each entry is an entry of the tool's tree with nothing
left out (ATIP-0022 3.1), unchanged. Which operations match and how they are ranked is the tool's choice; the answer
SHOULD be much shorter than that tree.
Tools with more than about fifty operations SHOULD support `search`.
