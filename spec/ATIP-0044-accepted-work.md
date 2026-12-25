---
id: ATIP-0044
title: Accepted work
status: candidate
requirement: optional
binds: [tool, caller]
wire: atip/2
depends: [ATIP-0005@1.2, ATIP-0007@1.2, ATIP-0021@1.2, ATIP-0022@2.0]
registers: [meta-members, reserved-arguments, unknown-values]
conformance: spec/coverage.json
implemented-in: [packages/atip, crates/atip]
x-level: L2
revisions:
  - {rev: "1.0", date: "2026-12-03", class: major, author: atip-COL, reviewer: Spec2Review, summary: "first numbered draft: how an operation answers before its work is done, and how a monitor reports or waits for that work, moved from the core without a change of rule"}
  - {rev: "1.1", date: "2026-12-23", class: minor, author: atip-COL, reviewer: CloseReview, status: candidate, summary: "candidate: every MUST names its check in `spec/coverage.json`, or the reason why no program can judge it"}
---

# ATIP-0044: Accepted work

This specification defines, in the `atip/2` contract, how an operation answers before its work is done, and how a monitor reports or waits for that work.

The key words MUST, MUST NOT, REQUIRED, SHOULD, SHOULD NOT, RECOMMENDED, MAY and OPTIONAL are to be read as in BCP 14 (RFC 2119, RFC 8174) when, and only when, they appear in all capitals.

## 1. Accepted work and monitors

1.1. **Starting accepted work.** An operation finishes its work before answering unless its operation document declares
`async: {monitor: "<operation_id>"}` (ATIP-0022 5.1). The named monitor MUST be a `read` operation in the same catalog that
reports or waits for the started work (typically the item's `get` operation, such as `deploys.get` for
`deploys.create`). Because the work is found by its `id` alone (the monitor step below, and any handle a binding gives the work), the monitor
MUST require no argument other than `id`: it is no operation of a collection with `parent`, and none of its other
arguments is required. When an operation with `async` accepts work:

- It returns a success envelope (`ok: true`) with
  `meta.work: {id: "<work_id>", state: "working", createdAt: "<RFC 3339>", updatedAt: "<RFC 3339>"}`.
- Its `data` reports the acceptance and MUST NOT present the work as already done.
- Its `meta.next[0]` MUST be a step calling the `async.monitor` operation with the work identifier argument (`id`) and
  `"wait": true`.

A failure to start the work (or a preview or `dryRun` of an `async` operation) is an ordinary answer with no
`meta.work`.

1.2. **Monitor operation.** Every non-refusal answer of the monitor operation carries
`meta.work: {id, state, createdAt, updatedAt}`, where `state` is one of `"working"`, `"done"`, `"failed"` or
`"cancelled"` (a caller treats any unknown string in `state` as `"working"`, ATIP-0005 1.1; a refusal such as an unknown work id
or invalid argument carries no `meta.work`), and `createdAt` and `updatedAt` are RFC 3339 timestamps. A monitor
operation MUST accept the reserved arguments `wait` (`boolean`) and `timeout` (duration string, ATIP-0019 4.1):

- **Without `wait` (or `wait: false`)**: the monitor is a point-in-time read of the work's state. It succeeds
  (`ok: true`) in every state (`working`, `done`, `failed`, `cancelled`); the caller learns how the work ended from
  `meta.work.state`, never from `ok`. When `state` is `"working"`, `meta.next[0]` is the monitor step.
- **With `wait: true`**: the monitor holds the request until the work reaches a terminal state (`done`, `failed`,
  `cancelled`) or `timeout` (or the tool's default wait bound) elapses, and its own outcome reflects the work's outcome:

| `meta.work.state` | Monitor without `wait` | Monitor with `wait: true` |
|---|---|---|
| `"working"` | `ok: true`, `meta.work.state: "working"` | Held until terminal or timeout; on timeout: `ok: false`, the tool's `<SUBJECT>_TIMEOUT` code (`condition: TIMEOUT`, `refused: false`, `retryable: true`), `meta.work.state: "working"`, `meta.next[0]` the same wait step |
| `"done"` | `ok: true`, `meta.work.state: "done"`, `data` is the work's report | The same success (`ok: true`, `meta.work.state: "done"`, `data` is the work's report) |
| `"failed"` | `ok: true`, `meta.work.state: "failed"`, `data` describes the failure | `ok: false`, the tool's registered `<SUBJECT>_FAILED` code (`condition: FAILED`, `refused: false`), `meta.work.state: "failed"` |
| `"cancelled"` | `ok: true`, `meta.work.state: "cancelled"`, `data` describes the cancellation | `ok: false`, the tool's registered `<SUBJECT>_INCOMPLETE` or `<SUBJECT>_FAILED` code (`refused: false`), `meta.work.state: "cancelled"` |

1.3. **Unknown work identifier.** Whether `wait` is `true` or `false`, a work identifier the tool does not know (or one
belonging to another authenticated caller, ATIP-0007 2.1) is refused with the tool's `<SUBJECT>_NOT_FOUND` code (`refused:
true`), with no `meta.work`.
