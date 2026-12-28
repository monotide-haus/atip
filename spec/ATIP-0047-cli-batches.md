---
id: ATIP-0047
title: CLI batches
status: candidate
requirement: optional
binds: [tool, caller]
wire: atip/2
depends: [ATIP-0034@3.1]
registers: [core-codes, reasons, unknown-values]
conformance: spec/coverage.json
implemented-in: [packages/atip, crates/atip]
x-level: L2
revisions:
  - {rev: "1.0", date: "2026-12-03", class: major, author: atip-COL, reviewer: Spec2Review, summary: "first numbered draft: how one command line runs an operation over several input documents and reports each, moved from the CLI binding without a change of rule"}
  - {rev: "2.0", date: "2026-12-05", class: major, author: atip-COL, reviewer: Spec2Review, decision: decisions/D63-level-is-per-sentence.md, summary: "the refusal of a batch passed to an operation that declares no batch input, and the rule that an operation has a batch output and `input.maxItems` exactly when it declares `input.batch`, say \"At L1\": they bind the operation and its catalog entry, not only a tool that offers batches"}
  - {rev: "3.0", date: "2026-12-05", class: major, author: atip-COL, reviewer: Pr86Review, decision: decisions/D66-batch-element-field.md, summary: "a batch with an element that is not an object is refused with `NOT_OBJECT` and `field` `\"/<index>\"` of the first such element, no longer `\"\"`; an element of an NDJSON batch is any JSON value"}
  - {rev: "3.1", date: "2026-12-05", class: minor, author: atip-COL, reviewer: Pr86Review, summary: "the order of the two refusals of the framing of a batch is stated: the elements are read in order and the first fault, a NOT_OBJECT element or a control argument inside an object, is the one refused; both runtimes already did so"}
  - {rev: "4.0", date: "2026-12-23", class: major, author: atip-COL, reviewer: BriefReview, summary: "the refusal of a batch an operation does not take moved to `ATIP-0034` 2.2; 2.4 states which output a batch selects, from `ATIP-0001` 1.7 and `ATIP-0030` 6"}
  - {rev: "5.0", date: "2026-12-23", class: major, author: atip-COL, reviewer: CoverageReview, summary: "2.5: a keyed element of a batch is replayed as a single request with that key is (issue #212)"}
  - {rev: "5.1", date: "2026-12-23", class: minor, author: atip-COL, reviewer: CloseReview, status: candidate, summary: "candidate: every MUST names its check in `spec/coverage.json`, or the reason why no program can judge it"}
  - {rev: "5.2", date: "2026-12-29", class: minor, author: atip-COL, reviewer: BatchReview, summary: "2.2: a tool MAY also judge every item against the current state before any item executes, and answers an item refused then as a failed preflight, with nothing written; so an operation whose writes cannot be undone may refuse the whole batch before the first write instead of reporting items as written that it did not write"}
---

# ATIP-0047: CLI batches

This specification defines, in the `atip/2` contract, how one command line runs an operation over several input documents and reports each.

The key words MUST, MUST NOT, REQUIRED, SHOULD, SHOULD NOT, RECOMMENDED, MAY and OPTIONAL are to be read as in BCP 14 (RFC 2119, RFC 8174) when, and only when, they appear in all capitals.

Shape: `schema/batch-report.schema.json`.

## 1. Batch input

1.1. The document of one invocation is in `ATIP-0034` 2.1, and which payload is a batch (section 2) in `ATIP-0034` 2.2.
Each element of a batch is one input document.

1.2. A batch one of whose elements is not a JSON object is refused in the framing of the document (`ATIP-0034` 3.2 step 1), before any
element is preflighted, with `INPUT_INVALID`, reason `NOT_OBJECT`, `field` `"/<index>"` naming the first such element, as
`BATCH_INCOMPLETE` names `"/<index>"` (2.2). The elements are read in order and the first fault of the framing is the one refused: an
element that is not an object (`NOT_OBJECT`) or an object that holds a control argument (`CONTROL_IN_DOCUMENT` at `"/<index>/<key>"`,
`ATIP-0034` 3.1), so `[{"limit": 1}, 3]` is refused at `"/0/limit"`, not at `"/1"`.

## 2. Batches

2.1. An operation that is not `destructive` MAY accept batch input on the CLI by declaring `input: {maxBytes, batch:
true, maxItems}` and an output with `batch: true` in its CLI operation document (ATIP-0022 5.3). A batch is
submitted via `--input` as a JSON array of at least one input document or as NDJSON (1.1). A batch with more than
`input.maxItems` items is refused before execution with `INPUT_TOO_LARGE`, reason `TOO_MANY_ITEMS`, `field` `""`.

2.2. **Preflight and execution.** Preflight runs ATIP-0034 3.2 steps 1–5 on every item in the batch before any item executes.
A tool MAY also judge every item against the current state before any item executes; an item refused then is answered as
the first row of the table, with nothing written. That judgement takes the state as the earlier items of the batch would
leave it, and it passes over an element whose key replays (2.5). An item that fails once execution began is
`BATCH_INCOMPLETE` as before, also when the state changed between the judgement and the write.
Execution then runs items sequentially in index order (`0`, `1`, …) and stops at the first item that fails:

| Outcome | Exit | `ok` | `error.code` | `data` |
|---|---|---|---|---|
| Any item is refused before any item executes (preflight, steps 1–5, or a judgement against the current state) | `2` | `false` | The first failing item's code, `refused: true`, `field` `"/<index>/…"` (`"/<index>"` for an element that is not an object, 1.2) | Omitted |
| Every item succeeds | `0` | `true` | — | Batch report (`schema/batch-report.schema.json`), every item `status: "written"` or `"unchanged"` with `data` |
| Item `<index>` fails during step 6 | `1` | `false` | `BATCH_INCOMPLETE`, `refused: false`, `field` `"/<index>"` | Partial batch report: items `< <index>` `"written"` or `"unchanged"` with `data`; item `<index>` `"failed"` with `error`; items `> <index>` `"skipped"` |

2.3. A batch is not an atomic transaction: items before a failed item retain their effects, and the failed item's own
`error.refused` states whether that item refused before making effects (`true`) or failed during execution (`false`).

2.4. **The output of a batch.** A batch selects the output with `batch: true`, and no other request does. A failure
without `data` carries that output's version for a batch, and for any other request the version of the first output
without `batch: true` (ATIP-0001 1.7). A batch reads `fields` against its output's `fields`, as paths into the batch
report, and refuses it with `INPUT_INVALID` when that output declares none.

The marker `batch: true` of an output is in `ATIP-0022` 5.3, which owns the document that holds it.

2.5. **Keys.** An element that gives `idempotencyKey` MUST be handled as the single request with that key would be
(ATIP-0043 1): a replayed element reports the `status` and `data` of its first run and makes no new effect, and an
element whose key conflicts fails. The `data` of an element that ran or replayed under a key is what the single request
answers, the default field selection of the output that answers it included (ATIP-0030), and the schema of the batch output
admits that `data`.

## 3. Batches in the CLI catalog

At L1, an operation has an output with `batch: true` if and only if `input.batch` is `true`, and `input.maxItems` is present if and only if `input.batch` is `true`; a `destructive` operation never has `input.batch: true`.
