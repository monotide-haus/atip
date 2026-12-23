---
id: ATIP-0007
title: Caller identity
status: candidate
requirement: mandatory
binds: [tool]
wire: atip/2
depends: [ATIP-0002@4.1]
registers: [core-codes, reasons]
conformance: spec/coverage.json
implemented-in: [packages/atip, crates/atip]
x-level: L0
revisions:
  - {rev: "1.0", date: "2026-12-03", class: major, author: atip-COL, reviewer: Spec2Review, summary: "first numbered draft: how a credential becomes a caller, moved from the core without a change of rule"}
  - {rev: "1.1", date: "2026-12-10", class: minor, author: atip-COL, reviewer: Issue164Review, summary: "1.1: a credential that was valid once and is presented again is refused with AUTHENTICATION_REQUIRED, reason REPLAYED, as an invalid or expired one is (ATIP-0002 4.3; issue #164)"}
  - {rev: "1.2", date: "2026-12-23", class: minor, author: atip-COL, reviewer: CloseReview, status: candidate, summary: "candidate: every MUST names its check in `spec/coverage.json`, or the reason why no program can judge it"}
---

# ATIP-0007: Caller identity

This specification defines how a credential becomes a caller in the `atip/2` contract, when a request without one is refused, and what a tool scopes to the caller.

The key words MUST, MUST NOT, REQUIRED, SHOULD, SHOULD NOT, RECOMMENDED, MAY and OPTIONAL are to be read as in BCP 14 (RFC 2119, RFC 8174) when, and only when, they appear in all capitals.

## 1. Credentials

1.1. **Credentials.** Credentials never travel as operation arguments on HTTP or MCP; they arrive through the
transport's authentication mechanism, and a missing, invalid, expired or replayed credential is refused with
`AUTHENTICATION_REQUIRED` (ATIP-0002 4). A credential that was valid once and is presented again (a replayed signature,
nonce or one-request proof) is refused with the reason `REPLAYED`, and the answer is that of an invalid or expired
credential: `401`, a challenge with `error="invalid_token"` (ATIP-0017 2.2), `refused` `true`, `retryable` `false`.

## 2. Caller scoping

2.1. **Caller scoping.** On any multi-caller deployment, paging cursors (ATIP-0028 1.2), query results and included relations
(ATIP-0031 3, ATIP-0032 2), idempotency keys (ATIP-0043 1) and work identifiers (ATIP-0044 1.3) MUST be scoped to the authenticated
caller so that one caller cannot read, widen, replay or monitor another caller's data or work.
