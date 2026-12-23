---
id: ATIP-0042
title: Dry run
status: candidate
requirement: optional
binds: [tool]
wire: atip/2
depends: [ATIP-0019@4.1]
registers: [reserved-arguments]
conformance: spec/coverage.json
implemented-in: [packages/atip]
x-level: L2
revisions:
  - {rev: "1.0", date: "2026-12-03", class: major, author: atip-COL, reviewer: Spec2Review, summary: "first numbered draft: how a write operation runs every check and changes nothing: `dryRun`, moved from the core without a change of rule"}
  - {rev: "1.1", date: "2026-12-23", class: minor, author: atip-COL, reviewer: CloseReview, status: candidate, summary: "candidate: every MUST names its check in `spec/coverage.json`, or the reason why no program can judge it"}
---

# ATIP-0042: Dry run

This specification defines, in the `atip/2` contract, how a write operation runs every check and changes nothing.

The key words MUST, MUST NOT, REQUIRED, SHOULD, SHOULD NOT, RECOMMENDED, MAY and OPTIONAL are to be read as in BCP 14 (RFC 2119, RFC 8174) when, and only when, they appear in all capitals.

## 1. Dry run (`dryRun`)

`dryRun` is declared only on a `write` operation other than `delete`: such an operation MAY declare the reserved argument
`dryRun` (ATIP-0019 4.1). A `destructive` operation needs none, since it previews without `commit` (ATIP-0041 1.1). When
`dryRun: true` is given, the operation runs every stateless check and stateful precondition the real execution would,
refuses with the same error codes where it would refuse, changes nothing (ATIP-0008 2), and returns a report of what
would change.
