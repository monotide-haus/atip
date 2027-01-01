---
id: ATIP-0028
title: Paging
status: candidate
requirement: mandatory
binds: [tool, caller]
wire: atip/2
depends: [ATIP-0021@1.2, ATIP-0007@1.2]
registers: [core-codes, meta-members, reasons, reserved-arguments]
conformance: spec/coverage.json
implemented-in: [packages/atip, crates/atip]
x-level: L1
revisions:
  - {rev: "1.0", date: "2026-12-03", class: major, author: atip-COL, reviewer: Spec2Review, summary: "first numbered draft: how a tool returns part of a result and tells the caller how to get the rest, moved from the core without a change of rule"}
  - {rev: "2.0", date: "2026-12-05", class: major, author: atip-COL, reviewer: Spec2Review, decision: decisions/D65-four-level-rows.md, summary: "every `list` operation declares the reserved control arguments `limit` and `cursor`"}
  - {rev: "2.1", date: "2026-12-05", class: minor, author: atip-COL, reviewer: Pr86Review, summary: "the arguments a cursor does not bind are the six control arguments, `commit` and `planDigest` included, as ATIP-0019 4.2 already says (issue #90)"}
  - {rev: "2.2", date: "2026-12-23", class: minor, author: atip-COL, reviewer: CloseReview, status: candidate, summary: "candidate: every MUST names its check in `spec/coverage.json`, or the reason why no program can judge it"}
  - {rev: "3.0", date: "2027-01-01", class: major, author: atip-COL, reviewer: PageCursorReview, status: candidate, decision: decisions/D78-paging-no-next-step.md, migration: "A tool that declares `2.1` carries the continuation cursor in `meta.page.nextCursor` alone and need not repeat a next-page step in `meta.next`; a tool that declares `2.0` keeps the next-page step in `meta.next`; a caller pages from `meta.page.nextCursor` with the request's arguments (or follows a next-page step in `meta.next` when present).", summary: "1.1 and 1.2: on `2.1`, `meta.page.nextCursor` carries the continuation cursor alone and `meta.next` need not repeat a next-page step"}
  - {rev: "3.1", date: "2027-01-01", class: minor, author: atip-COL, reviewer: IncludedRelationsReview, status: candidate, decision: decisions/D79-included-many-relations.md, summary: "1.3: clarify that cut `many: true` included relation arrays use `meta.included` (ATIP-0032 2.2), not `meta.truncated`"}
---

# ATIP-0028: Paging

This specification defines, in the `atip/2` contract, how a tool returns part of a result and tells the caller how to get the rest: `limit`, `cursor`, `all`, `meta.page` and `meta.truncated`.

The key words MUST, MUST NOT, REQUIRED, SHOULD, SHOULD NOT, RECOMMENDED, MAY and OPTIONAL are to be read as in BCP 14 (RFC 2119, RFC 8174) when, and only when, they appear in all capitals.

## 1. Paging and list responses

1.1. **List response shape and `meta.page`.** On every binding, a `list` operation (ATIP-0018 1.5) returns its items in
`data.items` (`data: {"items": [...]}`) and its pagination metadata in `meta.page`. Every `list` operation declares the reserved control
arguments `limit` and `cursor`, and optionally `all` (ATIP-0019 4.1). Any other operation that pages its output declares them too and carries `meta.page`:

- `returned` (REQUIRED): non-negative integer count of items in this page.
- `nextCursor` (OPTIONAL): opaque non-empty string token, present if and only if more items follow.
- `total` (OPTIONAL): non-negative integer total count of items across all pages, when known exactly.

The continuation cursor travels in `meta.page.nextCursor` and nowhere else (never duplicated inside `data`). On a tool
that declares `2.0`, when `nextCursor` is present, `meta.next` MUST contain a next-page step calling the same operation
with the same arguments and `"cursor": "<meta.page.nextCursor>"`. On a tool that declares `2.1`, `meta.page.nextCursor`
carries the continuation cursor alone and the tool SHOULD NOT repeat it as a next-page step in `meta.next`; when a tool
still includes a next-page step in `meta.next`, that step MUST call the same operation with the same arguments and
`"cursor": "<meta.page.nextCursor>"`. A tool MUST NOT include a step with `cursor` (other than a preview's commit step,
ATIP-0041 1.5) in `meta.next` when `nextCursor` is absent. Absence of `nextCursor` is the sole signal that the listing
has reached the end. `meta.page` is authoritative over any pagination fields inside `data`.

1.2. **Cursor binding.** A cursor is bound to the operation id, to every argument that decides the result set (every
argument except the control arguments `limit`, `all`, `cursor`, `fields`, `commit` and `planDigest`; this includes `where`, `sort`, `include` and
values resolved from environment variables or context), and, where there is one, to the authenticated caller (ATIP-0007 2.1). If
a request supplies a cursor issued by another operation, for different non-control arguments, for another caller, or
after the cursor has lapsed, the operation refuses with `CURSOR_INVALID`, `field` `"/cursor"` (with reason `FOREIGN`,
`ARGUMENTS_CHANGED` or `EXPIRED` when distinguished). Because tool implementations may or may not rebind defaults, a
caller repeats the request's arguments with `"cursor": "<meta.page.nextCursor>"` (or follows the next-page step in
`meta.next` when present), changing at most `limit` (or `all`) and `fields`.

1.3. **Truncation.** An answer whose list or value in `data` was cut by a size bound carries `meta.truncated`:
`{path, kept, total?, bytes?, maxBytes?}`, where `path` is an RFC 6901 JSON Pointer into `data` and `kept` is the
number of items or bytes retained, together with a step in `meta.next` that reaches the remainder. On `2.1`, a cut
`many: true` included relation array is reported in `meta.included` (ATIP-0032 2.2), not in `meta.truncated`.
