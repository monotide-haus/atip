---
id: ATIP-0003
title: Warnings
status: candidate
requirement: optional
binds: [tool, caller]
wire: atip/2
depends: [ATIP-0002@4.1]
registers: [meta-members]
conformance: spec/coverage.json
implemented-in: [packages/atip, crates/atip]
x-level: L0
revisions:
  - {rev: "1.0", date: "2026-12-03", class: major, author: atip-COL, reviewer: Spec2Review, summary: "first numbered draft: warnings, moved from the core without a change of rule"}
  - {rev: "1.1", date: "2026-12-23", class: minor, author: atip-COL, reviewer: CloseReview, status: candidate, summary: "candidate: every MUST names its check in `spec/coverage.json`, or the reason why no program can judge it"}
---

# ATIP-0003: Warnings

This specification defines how a tool reports a non-fatal finding in `meta.warnings` in the `atip/2` contract.

The key words MUST, MUST NOT, REQUIRED, SHOULD, SHOULD NOT, RECOMMENDED, MAY and OPTIONAL are to be read as in BCP 14 (RFC 2119, RFC 8174) when, and only when, they appear in all capitals.

## 1. Warnings

1.1. Items in `meta.warnings` are `{code, message, field?}` where `code` is registered in the tool's warning registry
(`schema/warning-entry.schema.json`: `{code, meaning, fix}`). `field`, when present, is an RFC 6901 JSON Pointer into
the input document. Warning codes SHOULD follow the `SUBJECT_STATE` shape of ATIP-0002 2.1 (`MEMBER_ARCHIVED`), are at most 63
characters, and have no `refused` or `retryable`.
