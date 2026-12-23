---
id: ATIP-0011
title: CLI exit status
status: candidate
requirement: mandatory
binds: [tool]
wire: atip/2
depends: [ATIP-0002@4.1]
conformance: spec/coverage.json
implemented-in: [packages/atip, crates/atip]
x-level: L0
revisions:
  - {rev: "1.0", date: "2026-12-03", class: major, author: atip-COL, reviewer: Spec2Review, summary: "first numbered draft: how `ok` and `error.refused` map to the exit status, moved from the CLI binding without a change of rule"}
  - {rev: "1.1", date: "2026-12-23", class: minor, author: atip-COL, reviewer: CloseReview, status: candidate, summary: "candidate: every MUST names its check in `spec/coverage.json`, or the reason why no program can judge it"}
---

# ATIP-0011: CLI exit status

This specification defines, in the `atip/2` contract, how `ok` and `error.refused` map to the exit status 0, 1 or 2 of a command line.

The key words MUST, MUST NOT, REQUIRED, SHOULD, SHOULD NOT, RECOMMENDED, MAY and OPTIONAL are to be read as in BCP 14 (RFC 2119, RFC 8174) when, and only when, they appear in all capitals.

## 1. Outcome and exit status

1.1. **The exit status rule (Table T3).** `ok` is `true` if and only if the process exit status is `0`:

| Outcome / condition | `ok` | `error.refused` | CLI exit status | Meaning |
|---|---|---|---|---|
| Success (including preview, dry run, accepted work, and monitor without `--wait` in any state) | `true` | — | `0` | The operation did what was asked |
| Non-refusal failure: `FAILED`, `INCOMPLETE`, `TIMEOUT`, `INTERNAL`, `UNVERIFIABLE`, `BATCH_INCOMPLETE` | `false` | `false` | `1` | The operation ran, and its answer is negative, incomplete or timed out |
| Refusal: `INVALID`, `REQUIRED`, `NOT_FOUND`, `EXISTS`, `CONFLICT`, `STALE`, `EXPIRED`, `DENIED`, `UNSUPPORTED`, `TOO_LARGE`, `LIMITED`, `CORRUPT`, `UNAVAILABLE` (including all other core codes) | `false` | `true` | `2` | The operation refused to run before starting work; nothing changed |

No other exit status is emitted by the tool's own code (except for a passthrough command that declares its exit behaviour
in `effectNote`, ATIP-0009 1.4).

1.2. **Signals.** A process terminated by an unhandled signal ends without printing an envelope, reported by the
operating system as a signal wait status or as exit `128 + n` by a shell launcher. A tool SHOULD release locks or
temporary resources it claimed and retain default `SIGPIPE` behaviour.

## 2. Examples (informative)

2.1. **Accepted work (Table T7).** At L2, an operation that starts accepted work and its monitor exit as follows.

| Situation | Exit and answer | Stated in |
|---|---|---|
| Starting an `async` operation | `0`, `meta.work: {id, state: "working", createdAt, updatedAt}` | ATIP-0044 1.1 |
| The monitor without `--wait`, in any state (`working`, `done`, `failed`, `cancelled`) | `0` | ATIP-0044 1.2 |
| The monitor with `--wait` (and optional `--timeout <DURATION>`), `state` reaches `done` | `0` | ATIP-0044 1.2 |
| With `--wait`, `state` is `failed` | `1`, the tool's `<SUBJECT>_FAILED` code (`refused: false`) | ATIP-0044 1.2 |
| With `--wait`, `state` is `cancelled` | `1`, the tool's `<SUBJECT>_INCOMPLETE` or `<SUBJECT>_FAILED` code (`refused: false`) | ATIP-0044 1.2 |
| With `--wait`, the wait times out while `state` is still `working` | `1`, the tool's `<SUBJECT>_TIMEOUT` code (`refused: false`, `retryable: true`) | ATIP-0044 1.2 |
| The work id is unknown | `2`, `<SUBJECT>_NOT_FOUND` (`refused: true`) | ATIP-0044 1.3 |

2.2. **Framing failures (Table T10).** What a command line answers in JSON mode when a request fails before its operation runs.

| Situation | Exit and answer | Stated in |
|---|---|---|
| At L1: malformed argv | `2`, `INPUT_INVALID`, `SYNTAX` or `UNKNOWN_ARGUMENT` by case | ATIP-0033 2.4 |
| At L1: `--input` over `input.maxBytes`, or a query over `query.limits`; at L2: a batch over `input.maxItems` | `2`, `INPUT_TOO_LARGE`, `TOO_MANY_BYTES`, `TOO_COMPLEX` or `TOO_MANY_ITEMS` | ATIP-0034 1.4, ATIP-0031 4, ATIP-0047 2.1 |
| At L1: `--input` unreadable, a terminal, empty, no JSON, no object, a batch not taken, or holding a control argument | `2`, `INPUT_INVALID` with the reason of the case | ATIP-0034 1.2, 1.3, 2.2 and 3.1, ATIP-0002 4.3 |
| At L1: a value, a constraint or a validator fails | `2`, `INPUT_INVALID` or the declared code, with a pointer | ATIP-0034 3.2 step 5 |
| The runtime cannot start | not `0`, stdout empty | ATIP-0010 2.5 |
