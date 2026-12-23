---
id: ATIP-0048
title: CLI streams
status: candidate
requirement: optional
binds: [tool]
wire: atip/2
depends: [ATIP-0010@1.1, ATIP-0011@1.1, ATIP-0045@1.3]
conformance: spec/coverage.json
implemented-in: [packages/atip]
x-level: L2
revisions:
  - {rev: "1.0", date: "2026-12-03", class: major, author: atip-COL, reviewer: Spec2Review, summary: "first numbered draft: how stream items travel on stdout as NDJSON and set the exit status, moved from the CLI binding without a change of rule"}
  - {rev: "1.1", date: "2026-12-23", class: minor, author: atip-COL, reviewer: CloseReview, status: candidate, summary: "candidate: every MUST names its check in `spec/coverage.json`, or the reason why no program can judge it"}
---

# ATIP-0048: CLI streams

This specification defines, in the `atip/2` contract, how stream items travel on stdout as NDJSON and set the exit status of a command line.

The key words MUST, MUST NOT, REQUIRED, SHOULD, SHOULD NOT, RECOMMENDED, MAY and OPTIONAL are to be read as in BCP 14 (RFC 2119, RFC 8174) when, and only when, they appear in all capitals.

## 1. Streams on stdout

1.1. **NDJSON framing (Table T8).** When an operation with a `stream` output runs with `--json`, stdout carries Newline
Delimited JSON (NDJSON): one compact UTF-8 JSON line terminated by LF (`\n`) for the `start` item, one line for each
`event` item, and one line for the `end` item (`schema/stream-line.schema.json`, ATIP-0045 1.1).

1.2. **Exit status and pre-stream refusal.** The process exit status is the exit status of the `end` item's `result`
envelope (`0` when `result.ok` is `true`, `1` when `result.ok` is `false`). If the operation refuses before the stream
begins (`error.refused: true`), it prints a single failure envelope line on stdout (no `start` line) and exits `2`.
Text-mode stream output (without `--json`) is outside the protocol.
