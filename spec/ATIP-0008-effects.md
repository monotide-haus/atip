---
id: ATIP-0008
title: Effects
status: candidate
requirement: mandatory
binds: [tool]
wire: atip/2
depends: [ATIP-0002@4.1]
registers: [catalog-rules, unknown-values]
conformance: spec/coverage.json
implemented-in: [packages/atip, crates/atip]
x-level: L0
revisions:
  - {rev: "1.0", date: "2026-12-03", class: major, author: atip-COL, reviewer: Spec2Review, summary: "first numbered draft: effects and idempotency classes, moved from the core without a change of rule"}
  - {rev: "2.0", date: "2026-12-05", class: major, author: atip-COL, reviewer: Spec2Review, decision: decisions/D65-four-level-rows.md, summary: "the body is of level L0, since a refusal makes no effect and the effect classes are what every other specification rests on; that an operation declares `effect` and `idempotency` and the catalog rule on `idempotency` say \"At L1\", and the catalog rule on `async` says \"At L2\""}
  - {rev: "2.1", date: "2026-12-23", class: minor, author: atip-COL, reviewer: CloseReview, status: candidate, summary: "2.1: reserving an idempotency key that the refusal frees again is no effect (issue #250); the class of an operation that takes a key is that of its work without the key; candidate"}
  - {rev: "2.2", date: "2026-12-24", class: minor, author: atip-COL, reviewer: SpecTextReview, summary: "2.1: writing and consuming the note of a shown plan are no effect (ATIP-0041 1.6, issue #262); `planMemory` only on a destructive operation"}
---

# ATIP-0008: Effects

This specification defines what an effect is in the `atip/2` contract: the three effect classes, the idempotency classes, and the answers that make no effect.

The key words MUST, MUST NOT, REQUIRED, SHOULD, SHOULD NOT, RECOMMENDED, MAY and OPTIONAL are to be read as in BCP 14 (RFC 2119, RFC 8174) when, and only when, they appear in all capitals.

## 1. Effects

1.1. The **effect** of an operation is one of:

- `read`: makes no change to state the tool or its user owns (beyond any incidental effect declared in `effectNote`).
- `write`: creates or updates state.
- `destructive`: deletes or overwrites data others depend on, or makes a change that is costly or impossible to undo.

At L1, every operation declares its effect.

## 2. Operations that make no effect

2.1. A refusal (`error.refused: true`), a destructive preview (ATIP-0041 1.1), a call with `dryRun: true` (ATIP-0042 1), `schema` (ATIP-0022 1),
`skills.list` and `skills.get` (ATIP-0046 1), and CLI `--help` or `--version` MUST NOT make any effect (no file, record, cache,
audit log, telemetry or remote state change), whatever `effectNote` says. Emitting the response on the transport is not
an effect. Nor is reserving an idempotency key that the refusal frees again (ATIP-0043 1 step 8), even where the file that
holds the keys then has other bytes: the state holds what it held before. Nor is writing the note of a shown plan, which
a successful preview does, or consuming it (ATIP-0041 1.6): the note holds a digest and changes nothing the tool or its
user owns.

## 3. Idempotency classes

3.1. At L1, every `write` and `destructive` operation declares `idempotency`, describing the effect of repeating the same request
with the same arguments:

- `replay-safe`: repeating makes no further effect and returns the same result (or an unchanged status).
- `content-keyed`: repeating with the same content is a no-op; repeating with different content under the same key is
  refused.
- `appends`: repeating creates another record or effect each time (a `delete` operation is never `appends`).
- `once`: repeating after success is refused with nothing changed.

The class is that of the work itself, as if the operation took no `idempotencyKey`. An operation whose repeat creates another
record is `appends` even where it takes a key: the key makes replay-safe only the call that gives it (ATIP-0043 1), and a
caller may repeat a `replay-safe` operation without one.

3.2. `read` operations are inherently replay-safe and omit `idempotency`.

## 4. Effect and `idempotency` in the catalog

6. **Effect, `idempotency` and `async`.** At L1, `idempotency` is present exactly for `write` and `destructive` operations (and
   for `delete` is never `"appends"`). At L2, `async` is present only on an operation whose `async.monitor` names a `read`
   operation in the same catalog, one that requires no argument other than `id` (ATIP-0044 1.1), and `planMemory` only
   on a `destructive` operation (ATIP-0041 1.6).
