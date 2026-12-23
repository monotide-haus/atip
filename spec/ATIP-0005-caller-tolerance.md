---
id: ATIP-0005
title: Caller tolerance
status: candidate
requirement: mandatory
binds: [caller]
wire: atip/2
depends: [ATIP-0002@4.1, ATIP-0004@3.2]
conformance: spec/coverage.json
implemented-in: [packages/atip]
x-level: L0
revisions:
  - {rev: "1.0", date: "2026-12-03", class: major, author: atip-COL, reviewer: Spec2Review, summary: "first numbered draft: caller tolerance, moved from the core without a change of rule"}
  - {rev: "1.1", date: "2026-12-23", class: minor, author: atip-COL, reviewer: CoverageReview, summary: "1.1: the rule on unknown strings excepts `meta.contract`, whose unknown value the table of the same section refuses"}
  - {rev: "1.2", date: "2026-12-23", class: minor, author: atip-COL, reviewer: CloseReview, status: candidate, summary: "candidate: every MUST names its check in `spec/coverage.json`, or the reason why no program can judge it"}
---

# ATIP-0005: Caller tolerance

This specification defines how a caller of the `atip/2` contract reads a document that holds members or values it does not know.

The key words MUST, MUST NOT, REQUIRED, SHOULD, SHOULD NOT, RECOMMENDED, MAY and OPTIONAL are to be read as in BCP 14 (RFC 2119, RFC 8174) when, and only when, they appear in all capitals.

## 1. Unknown members and values

1.1. **Unknown members and values.** A caller MUST ignore unknown object members in every document this protocol
defines and MUST NOT fail a document because a member other than `meta.contract` with a closed list of string values
holds an unknown string; it never infers that what it did not understand is satisfied, done or safe. A non-string value where a string is required,
or a missing required member, is a schema violation. An unknown error code is handled by `error.refused`,
`error.retryable`, its registry entry and its condition suffix (ATIP-0002 2); an unknown condition suffix falls back to
`error.refused` and `error.retryable`. For unknown string values in specific members:

| Unknown string in | The caller |
|---|---|
| `meta.contract` | Refuses the document (another major contract) |
| `meta.work.state` | Treats the work as `"working"` (ATIP-0044 1.2) |
| `schema` `data.kind` | Reads only `ok` and `meta` |
| `tree` `binding` or `level` | Assumes the binding it called and `"L1"` |
| An output's `kind`, an operation's `on`, or a stream item's `type` | Leaves that output, action or item out |
| `effect`; `idempotency` (or absent with an unknown `effect`) | Treats the operation as `"destructive"`; as `"once"` |
| An argument's or queryable field's `valueType` | Leaves the argument or field out; if `required: true`, the operation is not callable |
| A constraint's `rule`, a query operator, a domain keyword or JSON type, or a `pattern` outside the caller's profile (ATIP-0020 3) | Skips that local check; the tool still enforces it |
| A CLI batch item's `status` | Treats the item's outcome as unknown and reads state before repeating |
