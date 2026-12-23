---
id: ATIP-0017
title: HTTP authentication
status: candidate
requirement: optional
binds: [tool, caller]
wire: atip/2
depends: [ATIP-0007@1.2, ATIP-0015@2.2, ATIP-0038@3.4]
conformance: spec/coverage.json
implemented-in: [packages/atip, crates/atip]
x-level: L0
revisions:
  - {rev: "1.0", date: "2026-12-03", class: major, author: atip-COL, reviewer: Spec2Review, summary: "first numbered draft: how a credential arrives over HTTP, the `WWW-Authenticate` challenge and the single `401` answer, moved from the HTTP binding without a change of rule"}
  - {rev: "1.1", date: "2026-12-05", class: minor, author: atip-COL, reviewer: Pr86Review, summary: "1.1: a request whose credential the server cannot judge because something the judgement needs is unavailable is answered as ATIP-0038 1.4 says, neither as a request without a caller nor as a refused credential"}
  - {rev: "1.2", date: "2026-12-10", class: minor, author: atip-COL, reviewer: Issue164Review, summary: "1.1, 2.2: a credential that was valid once and is presented again is refused at step 1 with reason REPLAYED, and its challenge carries error=\"invalid_token\" as that of an invalid or expired one does (ATIP-0002 4.3; issue #164)"}
  - {rev: "1.3", date: "2026-12-23", class: minor, author: atip-COL, reviewer: CloseReview, status: candidate, summary: "candidate: every MUST names its check in `spec/coverage.json`, or the reason why no program can judge it"}
---

# ATIP-0017: HTTP authentication

This specification defines, in the `atip/2` contract, how a credential arrives over HTTP, the `WWW-Authenticate` challenge, and the single `401` answer that hides routes.

The key words MUST, MUST NOT, REQUIRED, SHOULD, SHOULD NOT, RECOMMENDED, MAY and OPTIONAL are to be read as in BCP 14 (RFC 2119, RFC 8174) when, and only when, they appear in all capitals.

## 1. Credentials

1.1. **Credentials.** Credentials arrive through HTTP authentication headers (such as `Authorization: Bearer <token>`,
RFC 9110) and never as members of the JSON request body (ATIP-0007 1.1). A request that presents a valid
credential has a **caller**; a request that presents none has no caller and proceeds to route, method and caller checks
(steps 2 to 5 of ATIP-0038 Table T10); a request that presents an invalid, expired or replayed credential is refused at step 1 (`401`).
Which operations answer a request without a caller (typically `schema`, `skills.list` and `skills.get`) is the
deployment's choice; the catalog does not record it.
A request that presents a credential the server cannot judge because something the judgement needs is unavailable is neither
a request without a caller nor one with a refused credential: it is answered at step 1 as ATIP-0038 1.4 says.

## 2. The `401` answers

2.1. **The `401 MISSING` answers are one answer.** A request without a credential that names an unknown route (ATIP-0038 1.3)
and a request without a credential that names a known route or operation the deployment keeps closed (steps 3 and 5)
MUST be answered with the exact same status (`401`), the same headers (`Content-Type: application/problem+json`,
`Cache-Control: no-store`, and the same `WWW-Authenticate` challenge; never `Accept-Query`, which would reveal that the
route exists and accepts `QUERY`, ATIP-0037 2.2) and the same problem envelope (`AUTHENTICATION_REQUIRED`, reason `MISSING`, the
same `message`/`detail`, no `hint`, no `field`, no `expected`, and no `meta.operation`; only `meta` members matching
`^x-` may differ). Any difference would let an unauthenticated caller enumerate routes.

2.2. **The `WWW-Authenticate` challenge.** When the deployment's authentication scheme is `Bearer`, the challenge on
every `401` follows RFC 6750 §3: it is never a bare `Bearer` and carries at least `realm` or another auth-param
(`Bearer realm="acme"`); it carries no `error` attribute when no bearer credential was presented (`reason: "MISSING"`);
and it carries `error="invalid_token"` when the credential was invalid, expired or replayed (`reason: "INVALID"`, `"EXPIRED"` or `"REPLAYED"`).
