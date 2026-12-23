---
id: ATIP-0029
title: Field paths
status: candidate
requirement: optional
binds: [tool, caller]
wire: atip/2
depends: []
registers: [catalog-rules]
conformance: spec/coverage.json
implemented-in: [packages/atip, crates/atip]
x-level: L1
revisions:
  - {rev: "1.0", date: "2026-12-03", class: major, author: atip-COL, reviewer: Spec2Review, summary: "first numbered draft: the grammar of a field path, moved from Annexes F and S without a change of rule"}
  - {rev: "1.1", date: "2026-12-23", class: minor, author: atip-COL, reviewer: CloseReview, status: candidate, summary: "candidate: every MUST names its check in `spec/coverage.json`, or the reason why no program can judge it"}
---

# ATIP-0029: Field paths

This specification defines, in the `atip/2` contract, the grammar of a field path: how a member of `data` is named in an output's `fields` and in a selection.

The key words MUST, MUST NOT, REQUIRED, SHOULD, SHOULD NOT, RECOMMENDED, MAY and OPTIONAL are to be read as in BCP 14 (RFC 2119, RFC 8174) when, and only when, they appear in all capitals.

## 1. Paths

A field path is a dot path into a record (`profile.name`); `name[]` descends into each element of the array `name`
(`tags[]`, `owners[].email`). A path goes through an array only with `[]` (`owners.email` is not a path when `owners`
is an array); a last segment without `[]` may name a whole array.

A member whose name is not an identifier (`[A-Za-z_][A-Za-z0-9_]*`) is written as a bracketed string instead of
`.name`: `attributes["http.status-code"]`, `["x.y"].value`. Inside the quotes only `\"` and `\\` are escapes; every
other character except U+0000 stands for itself, and the quotes may enclose nothing (`attributes[""]`). A member
whose name is an identifier is always written with a dot, so each member has exactly one spelling and `meta.fields`
compares as text. On the CLI (ATIP-0033 4), commas inside a bracketed key in a `--fields` value do
not separate paths.

## 2. Field path spelling in the catalog

14. **Field path spelling.** A field path writes a member in brackets exactly when its name is not an identifier; a
    map-key path extends a declared map path by one key (section 1, ATIP-0030 3).
