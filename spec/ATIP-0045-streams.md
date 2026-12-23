---
id: ATIP-0045
title: Streams
status: candidate
requirement: optional
binds: [tool, caller]
wire: atip/2
depends: [ATIP-0022@1.2]
conformance: spec/coverage.json
implemented-in: [packages/atip, crates/atip]
x-level: L2
revisions:
  - {rev: "1.0", date: "2026-12-03", class: major, author: atip-COL, reviewer: Spec2Review, summary: "first numbered draft: how an operation answers with a sequence of items that ends in one envelope, moved from the core without a change of rule"}
  - {rev: "1.1", date: "2026-12-17", class: minor, author: atip-COL, reviewer: PendingReview, summary: "add optional single-line `id` on `event` items for resumable streams"}
  - {rev: "1.2", date: "2026-12-23", class: minor, author: atip-COL, reviewer: CoverageReview, summary: "1.4: an operation resumes a stream with `cursor`, on every binding"}
  - {rev: "1.3", date: "2026-12-23", class: minor, author: atip-COL, reviewer: CloseReview, status: candidate, summary: "candidate: every MUST names its check in `spec/coverage.json`, or the reason why no program can judge it"}
---

# ATIP-0045: Streams

This specification defines, in the `atip/2` contract, how an operation answers with a sequence of items that ends in one envelope.

The key words MUST, MUST NOT, REQUIRED, SHOULD, SHOULD NOT, RECOMMENDED, MAY and OPTIONAL are to be read as in BCP 14 (RFC 2119, RFC 8174) when, and only when, they appear in all capitals.

Shape: `schema/stream-line.schema.json`.

## 1. Stream items

1.1. An operation with a `stream` output (ATIP-0022 5.3) emits a sequence of three item types:

1. One **`start`** item first:
   `{type: "start", contract: "atip/2", contractVersion: "2.0", tool, toolVersion, operation, schemaVersion, output?}`,
   where `output` names the stream output when the operation declares more than one output.
2. Zero or more **`event`** items: `{type: "event", id?, data}`, where `data` validates against the stream output's
   `eventRef` schema. When present, `id` MUST be a non-empty single-line string containing no CR (`\r`), LF (`\n`), or NUL (`\0`) characters, identifying the event's resume position within the stream.
3. One **`end`** item last: `{type: "end", result}`, where `result` is a complete response envelope (ATIP-0001) that agrees with
   the `start` item on `contract`, `contractVersion`, `tool`, `toolVersion`, `operation`, `output` and `schemaVersion`.
   When `result.ok` is `true`, `result.data` validates against the stream output's `schemaRef`.

1.2. **Cut streams.** The outcome of a stream is the outcome of its `end` item's `result` envelope. A stream that ends
without an `end` item was cut off mid-flight: a caller MUST treat it as a failure (`refused: false`) and assume neither
rollback nor automatic resumption.

1.3. **Pre-stream refusal.** A refusal (`error.refused: true`) detected before the stream begins is returned as a
single ordinary failure envelope with no `start` item; any failure after `start` is emitted inside the `end` item's
`result`. Each binding specifies how the items are framed.

1.4. **Resuming.** An operation with a `stream` output resumes when it declares `cursor`. The `id` of each of its events
is then a cursor (ATIP-0028 1.2). A caller that lost the stream sends the last `id` it received as `cursor`, and the
stream goes on with the event after it. A position that is unknown or has expired is refused as any cursor is, before the
stream begins. `limit` bounds the events of one stream, and the `end` envelope carries `meta.page` (ATIP-0028 1.1),
whose `returned` counts them; its `nextCursor` is the position to go on from. A binding whose framing of an event leaves the
`id` out (ATIP-0054 1.2) is resumed from `nextCursor` alone.
