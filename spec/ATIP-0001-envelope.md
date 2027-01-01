---
id: ATIP-0001
title: Response envelope
status: candidate
requirement: mandatory
binds: [tool, caller]
wire: atip/2
depends: []
registers: [meta-members]
conformance: spec/coverage.json
implemented-in: [packages/atip, crates/atip]
x-level: L0
revisions:
  - {rev: "1.0", date: "2026-12-03", class: major, author: atip-COL, reviewer: Spec2Review, summary: "first numbered draft: response envelope, moved from the core without a change of rule"}
  - {rev: "2.0", date: "2026-12-05", class: major, author: atip-COL, reviewer: Spec2Review, decision: decisions/D63-level-is-per-sentence.md, summary: "the rule that `meta.operation` on `OPERATION_REQUIRED` is the collection name the request named says \"At L1\": a collection is part of the operation ids"}
  - {rev: "3.0", date: "2026-12-23", class: major, author: atip-COL, reviewer: BriefReview, summary: "1.7: a failure without `data` carries the version of the first output declared unless another specification selects one; the sentence on a batch moved to `ATIP-0047` 2.4"}
  - {rev: "3.1", date: "2026-12-23", class: minor, author: atip-COL, reviewer: CloseReview, status: candidate, summary: "candidate: every MUST names its check in `spec/coverage.json`, or the reason why no program can judge it"}
  - {rev: "3.2", date: "2027-01-01", class: minor, author: atip-COL, reviewer: IncludedRelationsReview, status: candidate, decision: decisions/D79-included-many-relations.md, summary: "1.5: register `meta.included` for cut `many: true` included relations on `2.1` (ATIP-0032 2.2)"}
---

# ATIP-0001: Response envelope

This specification defines the response envelope of the `atip/2` contract: the one JSON document a tool answers with, `{ok, data | error, meta}`, its encoding, and the members every `meta` carries.

The key words MUST, MUST NOT, REQUIRED, SHOULD, SHOULD NOT, RECOMMENDED, MAY and OPTIONAL are to be read as in BCP 14 (RFC 2119, RFC 8174) when, and only when, they appear in all capitals.

## 1. The envelope

Shape: `schema/envelope.schema.json`. Every JSON document emitted by a tool MUST be compact (no space, tab, CR or LF
outside JSON strings) and encoded in UTF-8.

1.1. A successful response is `{ok: true, data, meta}`. A failed response is `{ok: false, error, meta}` (on HTTP,
wrapped in an RFC 9457 problem details object whose extension members are the failure envelope's members,
ATIP-0015 1.1).

1.2. `ok` is `true` on success and `false` on failure. Each binding maps `ok`, `error.refused`, the error code's
condition and `verdict` to its transport outcome signal (ATIP-0011 1, ATIP-0014 3,
ATIP-0013 3).

1.3. Object keys in protocol documents are camelCase, except inside a stored user record embedded verbatim in `data`,
as its output schema declares.

1.4. Absent optional members of the envelope, `meta`, `error`, steps and catalog documents are omitted, never `null`.

1.5. **`meta`** carries only these members and tool extension members matching `^x-[a-z][a-z0-9-]*$` (ATIP-0004 3.1):

| Member | Present | Meaning |
|---|---|---|
| `contract`, `contractVersion` | Always | `"atip/2"` and the declared minor (`"2.0"`, ATIP-0004 2.4) |
| `schemaVersion` | Always | Version `<major>.<minor>` of the output schema `data` follows (1.7); on a `schema` answer, the declared minor |
| `tool`, `toolVersion` | Always | The tool name (`^[a-z][a-z0-9]*(-[a-z0-9]+)*$`) and its release string |
| `operation` | On every answer, success or failure, once the operation resolved: on a failure after the operation is known (`INPUT_TOO_LARGE`, a body that is not JSON or not an object, every input error, `INTERNAL`) as on a success. At L1, on `OPERATION_REQUIRED` always the collection name the request named, because the request resolved to that collection; omitted only when it named none (the bare root). Omitted on a failure before the operation resolved: a framing failure of the binding, `OPERATION_NOT_FOUND`, and every `AUTHENTICATION_REQUIRED`, which tells a caller without a credential nothing about the route | The operation id (`members.get`), or the collection name of an `OPERATION_REQUIRED`. `OPERATION_NOT_FOUND` carries `schema` only on the `schema` operation's own refusal of an unknown `operation` or `collection` argument |
| `output` | With `data`, when the operation declares more than one output | Which output schema in `schemas` `data` follows |
| `work` | On an accepted async answer and every non-refusal answer of a monitor operation (`refused: true` never carries `work`) | `{id, state, createdAt, updatedAt}` of the asynchronous work (ATIP-0044 1.1) |
| `context` | OPTIONAL | Resolved context arguments the operation used (1.6) |
| `next` | OPTIONAL | Runnable follow-up steps (`schema/step.schema.json`), best first (ATIP-0021 1.1) |
| `warnings` | OPTIONAL | Non-fatal warning objects `{code, message, field?}` (ATIP-0003 1) |
| `coverage` | OPTIONAL | What a check or listing examined (ATIP-0002 3.3) |
| `page` | On a paged answer | `{returned, nextCursor?, total?}` (ATIP-0028 1) |
| `truncated` | On an answer cut by size | `{path, kept, total?, bytes?, maxBytes?}` (ATIP-0028 1.3) |
| `fields` | On a field-projected answer | The kept field paths, including `keep` and `include` paths (ATIP-0030 1.1) |
| `included` | On a `2.1` answer with a cut `many: true` included relation | Non-empty array of `{path, total?, next}` for cut included relation arrays (ATIP-0032 2.2) |

1.6. **Context.** `meta.context` holds, under each context argument's camelCase name, the value the operation used
(explicitly given or resolved from the environment or workspace), so a caller can repeat the request in the same
context.

1.7. **Version of `data`.** `meta.schemaVersion` is the version of the output schema `data` follows; on a failure
without `data`, the version of the output the request would have produced (the first output declared, unless another
specification selects one); `"1.0"` before an operation resolves.
