---
id: ATIP-0002
title: Errors
status: candidate
requirement: mandatory
binds: [tool, caller]
wire: atip/2
depends: [ATIP-0001@3.1]
registers: [catalog-rules, conditions, core-codes, meta-members]
conformance: spec/coverage.json
implemented-in: [packages/atip, crates/atip]
x-level: L0
revisions:
  - {rev: "1.0", date: "2026-12-03", class: major, author: atip-COL, reviewer: Spec2Review, summary: "first numbered draft: errors, moved from the core without a change of rule"}
  - {rev: "2.0", date: "2026-12-05", class: major, author: atip-COL, reviewer: Pr86Review, decision: decisions/D66-batch-element-field.md, summary: "a CLI batch with an element that is not an object is refused with `NOT_OBJECT` and `field` `\"/<index>\"` of the first such element, no longer `\"\"`; a document that is neither an object nor an array keeps `\"\"`"}
  - {rev: "2.1", date: "2026-12-05", class: minor, author: atip-COL, reviewer: Pr86Review, summary: "4.3: the reserved reason BODY_TIMEOUT of INPUT_INVALID, for a request body not complete within the time a server bounds it (ATIP-0038 2.1)"}
  - {rev: "3.0", date: "2026-12-05", class: major, author: atip-COL, reviewer: Pr86Review, summary: "`received` is only for a tool's own refusal of a value it knows holds no secret; the refusals of input validation, framing and the binding carry none (ATIP-0006 1.1)"}
  - {rev: "3.1", date: "2026-12-10", class: minor, author: atip-COL, reviewer: Issue164Review, summary: "4.3: the reserved reason REPLAYED of AUTHENTICATION_REQUIRED, for a credential that was valid once and is presented again; it is answered as INVALID and EXPIRED are (issue #164)"}
  - {rev: "4.0", date: "2026-12-22", class: major, author: atip-COL, reviewer: BriefReview, summary: "`INPUT_CONFLICT` is between argv and `--input`; an option given twice on argv is malformed (ATIP-0033 2.4)"}
  - {rev: "4.1", date: "2026-12-23", class: minor, author: atip-COL, reviewer: CloseReview, status: candidate, summary: "candidate: every MUST names its check in `spec/coverage.json`, or the reason why no program can judge it"}
  - {rev: "4.2", date: "2026-12-29", class: minor, author: atip-COL, reviewer: ExpectedOnceReview, status: candidate, summary: "1.1: an item of `details` for a missing or an unknown argument MAY leave out the `expected` that the error itself carries"}
---

# ATIP-0002: Errors

This specification defines how a tool classifies and describes a failure in the `atip/2` contract: the error object, the sixteen conditions, the code grammar, `refused` and `retryable`, the core codes and their reasons, and the error registry a tool keeps. A registry in this specification is the list of error codes that a tool itself serves; it is not a registry of `ATIP-0000` 5, a repository's list of contracts.

The key words MUST, MUST NOT, REQUIRED, SHOULD, SHOULD NOT, RECOMMENDED, MAY and OPTIONAL are to be read as in BCP 14 (RFC 2119, RFC 8174) when, and only when, they appear in all capitals.

Shapes: `schema/error.schema.json`, `schema/registry-entry.schema.json`.

## 1. The error object

1.1. When `ok` is `false`, `error` carries:

- `code` (REQUIRED): an `UPPER_SNAKE_CASE` identifier of at most 63 characters, registered in the tool's error registry
  (section 5). Callers branch on `code` (together with `meta.tool`, which scopes non-core codes across tools).
- `refused` (REQUIRED): a boolean stating whether the operation refused before starting (1.2).
- `retryable` (REQUIRED): `true` only when repeating the exact same request unchanged can succeed; MUST equal the code's
  registered `retryable` in the error registry.
- `retryAfter` (OPTIONAL): a non-negative integer number of seconds after which the caller may retry; allowed only when
  `retryable` is `true`. On HTTP, `error.retryAfter` is mirrored in the `Retry-After` response header
  (ATIP-0014 4).
- `message` (REQUIRED): a non-empty human-readable description. Callers MUST NOT parse `message`.
- `reason` (OPTIONAL): an `UPPER_SNAKE_CASE` refinement registered under `code` (section 6). Callers MAY ignore `reason`.
- `field` (OPTIONAL): an RFC 6901 JSON Pointer into the input document naming the argument or element at fault
  (`"/id"`, `"/round"`, `"/where/$or/1/tags"`, `""` for the input document as a whole, `"/<index>"` for an element of a CLI
  batch, or `"/<index>/…"` for a member of one). An error about an operation id that did not resolve omits `field`. An `INPUT_INVALID` error about an argument
  SHOULD carry `field`.
- `hint` (OPTIONAL): an object `{text?, operation?, arguments?, missing?}` telling the caller or user how to recover
  (ATIP-0021 2.1). When `INPUT_INVALID` has no `field`, `hint` SHOULD point to `schema` for the resolved operation (or root
  `schema` when no operation resolved).
- `expected` (OPTIONAL): non-empty array of valid strings when a closed set or bound applies. On a refusal for an
  unknown argument (`UNKNOWN_ARGUMENT`) or a missing required argument (`MISSING_ARGUMENT`), `expected` MUST list every
  declared argument name of the operation so that the caller can form a valid request without an extra discovery round
  trip. An item of `details` with one of these two reasons MAY leave `expected` out when the error's own `expected` is
  that list; the caller reads it there.
- `received` (OPTIONAL): the rejected value (any JSON type except `null`) of a tool's own refusal of a value it knows holds
  no secret, redacted to `"<redacted>"` when it may hold one. A refusal produced by input validation, framing or the
  binding carries none (ATIP-0006 1.1).
- `suggestions` (OPTIONAL): non-empty array of close matches from `expected`, best first.
- `details` (OPTIONAL): array of at least two detail objects `{code, message, reason?, field?, hint?, expected?,
  received?, suggestions?}` when one input yields several errors.

1.2. **`refused`.** `error.refused` is `true` when the operation did not start its work and nothing changed; it is
`false` when the operation started its work and the outcome is negative, incomplete or timed out. `refused` is fixed by
the code's entry in the error registry (5.2) and travels inside the error object on every binding so that callers on
every transport know whether state may have changed.

1.3. A failure of an operation that ran (`error.refused: false`) MAY carry its partial report in `data`; a refusal
(`error.refused: true`) MUST NOT carry `data`.

## 2. Code grammar and conditions

2.1. **Grammar.** Every error code is at most 63 characters. Every error code a tool defines (other than the core codes
of section 4) names a subject and one of sixteen conditions. The condition fixes `refused` and the default `retryable`, and
tells a caller that has never seen the tool what kind of recovery action applies. Conditions apply only to `error.code`;
a warning code (ATIP-0003 1) has no `refused` or `retryable`.

```abnf
code      = subject "_" condition          ; at most 63 characters
subject   = UPPER *( UPPER / DIGIT ) *( "_" 1*( UPPER / DIGIT ) )
condition = "INVALID" / "REQUIRED" / "NOT_FOUND" / "EXISTS" / "CONFLICT" / "STALE" / "EXPIRED" / "DENIED"
          / "UNSUPPORTED" / "TOO_LARGE" / "LIMITED" / "CORRUPT" / "UNAVAILABLE" / "FAILED" / "INCOMPLETE" / "TIMEOUT"
UPPER     = %x41-5A
```

The subject is a non-empty noun phrase naming the object, argument, resource or unit of work (`PROMOTION`, not
`PROMOTE`; a bare `NOT_FOUND` is not a valid code), spelled the same across every code of a tool. For a request rate
limit, the recommended code name is `RATE_LIMITED` (subject `RATE`, condition `LIMITED`).

2.2. **The sixteen conditions.** Thirteen conditions are refusals (`refused: true`); three (`FAILED`, `INCOMPLETE`,
`TIMEOUT`) are non-refusal failures (`refused: false`):

| Condition | `refused` | Default `retryable` | The operation | The caller |
|---|---|---|---|---|
| `INVALID` | `true` | `false` | Refused a value the caller or its user supplied (an argument, a document, a query condition, a file it named, a configuration the user edits) | Changes the value `field` names (with no `field`, as `hint` says) |
| `REQUIRED` | `true` | `false` | Needs something not given or not set up (an argument, a configuration, a credential, an outcome to reconcile, ATIP-0043 1) | Supplies it, as `hint` or `next` says |
| `NOT_FOUND` | `true` | `false` | Was named an object, collection or operation that does not exist | Checks the identifier, or runs a list step |
| `EXISTS` | `true` | `false` | Would create an object that already exists | Uses the existing object or another identifier |
| `CONFLICT` | `true` | `false` | Met a request that contradicts itself or its target's current state | Reads the state and changes the request |
| `STALE` | `true` | `false` | Was given a value or digest from an earlier answer that no longer matches current state | Rereads and repeats with the fresh value |
| `EXPIRED` | `true` | `false` | Was given something time-limited that lapsed (a token, a lease, a cursor, a target item) | Obtains a new one |
| `DENIED` | `true` | `false` | Does not permit this caller (a role, a policy, a person-only operation) | Hands it over as `hint` says |
| `UNSUPPORTED` | `true` | `false` | Cannot perform a well-formed request in this environment (build, platform, remote version) | Uses another approach |
| `TOO_LARGE` | `true` | `false` | Met a request whose size, count, depth or cost exceeds a declared limit (a value outside its domain is `INVALID`) | Splits or narrows the request |
| `LIMITED` | `true` | `true` | Has used up an allowance that refills with time (a request rate, a quota, a concurrency slot) | Repeats after `error.retryAfter` seconds (or later) |
| `CORRUPT` | `true` | `false` | Found state the tool itself keeps or wrote damaged or inconsistent (a manifest, a pack, a stored row) | Repairs or rebuilds it, as `hint` says |
| `UNAVAILABLE` | `true` | `true` | Lacks a dependency right now due to temporary overload, maintenance, a held lock or an unreachable backend | Repeats after `error.retryAfter` seconds (or later) |
| `FAILED` | `false` | `false` | Ran, and the outcome is negative (a check found problems, an execution step failed) | Reads `data` and `next` |
| `INCOMPLETE` | `false` | `false` | Ran and stopped with work left undone (a batch item or a later step stopped it, 3.2; a scope it could not reach whole); what was done stays done | Reads what was done first |
| `TIMEOUT` | `false` | `true` | Waited on accepted work (ATIP-0044 1.2) and ran out of time; the work may still finish | Repeats the wait (`next`) |

When two conditions seem to fit, the one whose caller action resolves the situation is right. A rate, quota or
concurrency allowance that clears with time is `LIMITED`, whereas a backend that is down, overloaded or in maintenance
is `UNAVAILABLE`. A file that exists but cannot be read is `DENIED` when the system refuses access, `UNAVAILABLE` only
when a repeat can succeed, and for content that cannot be parsed `INVALID` (a file the user supplies or edits) or
`CORRUPT` (state the tool keeps). A verdict the operation must pass before its work (a gate, an approval, a check of
input or state) is a precondition (section 3) and refuses with `refused: true` and a refusal condition
(`BRIEF_APPROVAL_REQUIRED`, `EVIDENCE_INVALID`), whatever the operation calls it. A check whose negative verdict is its
ordinary result MAY report that verdict in `data` with `ok: true` or fail with a `FAILED` code registered with
`verdict: true` (5.1, which maps to HTTP 422 rather than 500, ATIP-0014 3).

2.3. **Registration rules.** Every error code is either a core code (section 4) or follows 2.1 and never takes a core
code's name. Its registered `refused` MUST equal its condition's `refused`, and its registered `retryable` MUST equal
its condition's default `retryable`, except that a `FAILED`, `INCOMPLETE` or `TIMEOUT` code MAY be registered with
`retryable: true` or `false` (`true` when repeating the same request is safe because it resumes or an idempotency key
reconciles it, ATIP-0043 1; `false` otherwise). An operation that does not wait on accepted work and runs out of time during
its own work uses a `FAILED` or `INCOMPLETE` code, not `TIMEOUT`; when a remote outcome is unknown after the work began,
`meta.next` leads with an operation that reads the state. Situations under one subject and condition whose next steps
differ are reasons of one code (section 6); because a reason changes neither `refused` nor `retryable` (5.2), situations
that differ in `retryable` are distinct codes.

## 3. When an operation has run

3.1. An operation has run once its preconditions passed and its work started. Preconditions include decoding and
framing the request, validating the input document against `Input`, domains, the query profile, constraints and
validators (ATIP-0024 1.1 steps 1–3), authenticating the caller, resolving context and configuration, verifying prerequisites
(such as a reachable backend), resolving the objects the arguments name, passing any gate verdict required before work
begins, and reserving an `idempotencyKey`. A precondition failure is a refusal (`refused: true`) and makes no effect
(ATIP-0008 2); a failure after work started has `refused: false`, so a category that can fail at both stages has a code for each
(`STORE_UNAVAILABLE` with `refused: true`, `STORE_FAILED` with `refused: false`). A `write` or `destructive` operation
that cannot prove a failure preceded its work MAY report it with its `refused: false` code; it sets `refused: true` only
for a failure known to precede any effect.

3.2. **Stopped part-way.** An operation that works in steps and, after an earlier step made effects, meets a situation
it would refuse before its work (a lease held elsewhere, a plan changed between effects) SHOULD report it with a code
of its own, one `<SUBJECT>_INCOMPLETE` per subject (the unit of work that stopped, or the operation's noun such as
`RUN_INCOMPLETE` or `SYNC_INCOMPLETE`), with `refused: false`, whose `reason` is the refused code's name, and lead
`meta.next` with a step that reads what was done.

3.3. **Unverifiable checks.** A check operation that ran but could examine nothing in its scope MUST NOT succeed with
`ok: true`: it fails with the core code `UNVERIFIABLE` (`refused: false`) and SHOULD report what it looked for in
`meta.coverage`. A scope that does not exist, or a required configuration that is absent, is a refusal with its own code;
a scope that was read and contains zero findings is a success (`ok: true`).

## 4. Core codes

4.1. Every tool uses these twelve core codes for these situations and registers those it can emit:

| Code | Condition | `refused` | `retryable` | When |
|---|---|---|---|---|
| `INPUT_INVALID` | `INVALID` | `true` | `false` | The request frame cannot be decoded, or the input document breaks a type, requirement, constraint, domain, query rule or validator |
| `INPUT_CONFLICT` | `CONFLICT` | `true` | `false` | Argv and `--input` give one argument different values |
| `INPUT_TOO_LARGE` | `TOO_LARGE` | `true` | `false` | The request or input document exceeds `input.maxBytes`, `input.maxItems`, or `query.limits` |
| `OPERATION_NOT_FOUND` | `NOT_FOUND` | `true` | `false` | The requested operation id or collection is not in the catalog; `expected` lists valid ids |
| `OPERATION_REQUIRED` | `REQUIRED` | `true` | `false` | A collection without a verb or nothing was named instead of an operation; `expected` lists the operations |
| `AUTHENTICATION_REQUIRED` | `REQUIRED` | `true` | `false` | No valid credential was supplied |
| `PLAN_STALE` | `STALE` | `true` | `false` | The recomputed destructive plan has a digest different from `planDigest` (ATIP-0041 1) |
| `CURSOR_INVALID` | `INVALID` | `true` | `false` | A `cursor` was issued by another operation, for other arguments, or for another caller (ATIP-0028 1) |
| `IDEMPOTENCY_KEY_CONFLICT` | `CONFLICT` | `true` | `false` | An `idempotencyKey` was reused with a different argument payload (ATIP-0043 1) |
| `BATCH_INCOMPLETE` | `INCOMPLETE` | `false` | `false` | A CLI batch stopped during execution (ATIP-0047 2) |
| `INTERNAL` | — | `false` | `false` | An unexpected defect in the tool |
| `UNVERIFIABLE` | — | `false` | `false` | A check ran but could examine nothing in its scope (3.3; a verdict by definition, 5.1) |

4.2. **Finer input codes.** A tool MAY use registered finer codes of its own following section 2 in place of
`INPUT_INVALID` for situations it never reports as `INPUT_INVALID` (such as `ARGUMENT_INVALID` or `ARGUMENT_REQUIRED`,
or a code declared on a constraint or validator). A caller treats any refusal code whose `field` is a JSON Pointer into
the input document as an input problem. Under any other core code, situations are distinguished by `reason`, never by
replacing the core code.

4.3. **Reserved reasons.** A tool that emits a reason under these core codes SHOULD use these names for these
situations:

- `INPUT_INVALID`:
  - `SYNTAX`: the transport request frame is malformed (CLI argv syntax, HTTP method or media type, unexpected URL query
    parameter, malformed URL control argument or `Idempotency-Key` header).
  - `NOT_JSON`: the payload or `--input` source is not valid JSON.
  - `NOT_OBJECT`: the input document is JSON but not an object (or, on the CLI, not an array/NDJSON where a batch is
    allowed); on the CLI a batch (an array or NDJSON, ATIP-0047 1.2) one of whose elements is not an object is refused
    with `field` `"/<index>"` of the first such element (`"/1"` for `[{…}, 3]`), and a document that is neither an object
    nor an array has `field` `""`. On MCP the `arguments` member of a tool call is not an object and `field` is `"/arguments"`
    (ATIP-0039 2.1); a framing failure elsewhere has `field` `""`.
  - `BODY_TIMEOUT` (HTTP): the request body was not complete within the time the server bounds it (ATIP-0038 2.1); `field` is
    `""` and nothing of the body is reflected.
  - `EMPTY`: the input source is empty.
  - `UNKNOWN_ARGUMENT`: an argument key in the input document (or CLI option, or an argument placed in the wrong HTTP
    carrier) is not declared by the operation; `expected` lists every declared argument name of the operation.
  - `MISSING_ARGUMENT`: a `required` argument is absent; `expected` lists every declared argument name of the operation.
  - `INVALID_VALUE`: an argument's value fails its `valueType`, `possibleValues`, `domain`, the dot-segment or R2 rule
    on `id` or `parent`, or a query operand rule (ATIP-0031 2 rule 3).
  - `UNKNOWN_FIELD`: a key in `where` is not a declared queryable field of the collection (ATIP-0031 3);
    `expected` lists the collection's queryable field names.
  - `OPERATOR_NOT_ALLOWED`: a `$` operator in `where` is not allowed on that field or position (ATIP-0031 2, 3); `expected` lists the allowed operators.
  - `SORT_NOT_ALLOWED`: an entry in `sort` names a field not declared `sortable: true` (ATIP-0031 5);
    `expected` lists the sortable field names (`id` included).
  - `RELATION_NOT_ALLOWED`: a key in `include` is not a declared relation in `query.relations` (ATIP-0032 2); `expected` lists the declared relation names.
  - `CONSTRAINT`: a multi-argument constraint in `constraints` failed and declared no custom `code`.
  - `CONTROL_IN_DOCUMENT`: a control argument (ATIP-0019 4.2) appeared inside a CLI `--input` document or batch item.
  - `UNREADABLE` (CLI): the `--input` file could not be read.
  - `STDIN_TTY` (CLI): `--input -` was given when stdin is a terminal.
  - `BATCH_UNSUPPORTED` (CLI): an array or NDJSON batch was given to an operation without `input.batch: true`.
  - `WRONG_TOOL` (MCP only): the operation was called through the umbrella tool of another effect
    (ATIP-0040 1.4); `field` is `"/operation"`.
- `AUTHENTICATION_REQUIRED`: `MISSING`, `INVALID`, `EXPIRED`, `REPLAYED`.
- `INPUT_TOO_LARGE`:
  - `TOO_MANY_BYTES`: the request body or `--input` exceeds `input.maxBytes`.
  - `TOO_MANY_ITEMS`: a CLI batch exceeds `input.maxItems`.
  - `TOO_COMPLEX`: a query exceeds `query.limits.conditions`, `query.limits.depth` or `query.limits.listItems`
    (ATIP-0031 4).
- `CURSOR_INVALID`: `FOREIGN`, `ARGUMENTS_CHANGED`, `EXPIRED`.

## 5. The error registry

5.1. A tool has one error registry (`schema/registry-entry.schema.json`), holding every code it can emit as an
error: always the six universal core codes (`INPUT_INVALID`, `INPUT_TOO_LARGE`, `OPERATION_NOT_FOUND`,
`OPERATION_REQUIRED`, `AUTHENTICATION_REQUIRED`, `INTERNAL`; a tool registers all six even when a deployment cannot emit
one, such as `AUTHENTICATION_REQUIRED` where no credential is read, and a code it cannot emit lists no reasons), the
core code of every reserved feature any operation in the catalog offers (`PLAN_STALE`, `CURSOR_INVALID`,
`IDEMPOTENCY_KEY_CONFLICT`, and on the CLI `INPUT_CONFLICT` and `BATCH_INCOMPLETE`), and every operation's declared
`errors` and validator/constraint codes. Each entry is `{code, refused, retryable, verdict?, meaning, fix, reasons?}`:

- `verdict` (OPTIONAL, boolean, default `false` omitted): allowed only on a code of condition `FAILED`. When `verdict`
  is `true`, the operation ran to completion and this code reports a negative domain verdict (such as a lint check that
  found problems, `LINT_FAILED`, or a monitor wait whose work ended in `"failed"`), as opposed to an execution or
  infrastructure failure (`BUILD_FAILED`, `STORE_FAILED`). The core code `UNVERIFIABLE` is a verdict by definition
  (and omits `verdict` at default). On HTTP, a `FAILED` code with `verdict: true` and `UNVERIFIABLE` map to status
  `422 Unprocessable Content`, while other `FAILED` codes map to `500 Internal Server Error`
  (ATIP-0014 3).

A code is never reused with another meaning.

5.2. A failure's `error.refused` and `error.retryable` MUST equal its code's registered `refused` and `retryable` in
the error registry and are never overridden at a call site. A `reason` changes neither `refused`, `retryable` nor
`verdict`.

## 6. Reasons

A registry entry MAY list `reasons`: an array of `{reason, meaning, fix}` for situations under its code that call for
different recovery actions, with `reason` unique within that code. Reason names form a per-code namespace: a reason MAY
equal a condition word (`CURSOR_INVALID` with reason `EXPIRED`, `AUTHENTICATION_REQUIRED` with reason `EXPIRED`) and
never alters `refused`, `retryable` or `verdict`. An error or `details` item carries only a `reason` registered under
its `code`.

## 7. Registries in an answer of `schema`

13. **Registries.** In an `errors` answer a code appears once and is at most 63 characters (2.1), a
    core code has its fixed `refused`, `retryable` and `verdict` (4.1), a reason appears once within
    its code, every non-core code follows the code grammar and matches its condition's `refused` and default `retryable`
    (section 2), and `verdict: true` appears only on a `FAILED` code (`UNVERIFIABLE` is a verdict by
    definition, 5.1); in a `warnings` answer a code appears once.
