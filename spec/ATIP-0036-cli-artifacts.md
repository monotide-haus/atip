---
id: ATIP-0036
title: CLI artifacts
status: candidate
requirement: optional
binds: [tool]
wire: atip/2
depends: [ATIP-0033@3.1]
conformance: spec/coverage.json
implemented-in: [packages/atip]
x-level: L1
revisions:
  - {rev: "1.0", date: "2026-12-03", class: major, author: atip-COL, reviewer: Spec2Review, summary: "first numbered draft: how an operation prints raw bytes in text mode and an envelope in JSON mode, moved from the CLI binding without a change of rule"}
  - {rev: "1.1", date: "2026-12-23", class: minor, author: atip-COL, reviewer: CloseReview, status: candidate, summary: "candidate: every MUST names its check in `spec/coverage.json`, or the reason why no program can judge it"}
---

# ATIP-0036: CLI artifacts

This specification defines, in the `atip/2` contract, how an operation prints raw bytes in text mode and an envelope in JSON mode.

The key words MUST, MUST NOT, REQUIRED, SHOULD, SHOULD NOT, RECOMMENDED, MAY and OPTIONAL are to be read as in BCP 14 (RFC 2119, RFC 8174) when, and only when, they appear in all capitals.

## 1. Artifacts (`kind: "artifact"`)

In the CLI catalog, an output entry MAY declare `kind: "artifact"` with a required `mediaType` (`^[a-z]+/[a-zA-Z0-9.+-]+$`).
In text mode (without `--json`), the operation writes the raw artifact bytes of that `mediaType` to stdout; in JSON mode
(with `--json`), it prints a standard response envelope whose `data` validates against the output's `schemaRef`.

## 2. `mediaType` in the catalog

An output has `mediaType` if and only if its `kind` is `"artifact"`.
