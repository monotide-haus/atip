---
id: ATIP-0038
title: HTTP request order
status: candidate
requirement: mandatory
binds: [tool]
wire: atip/2
depends: [ATIP-0037@4.1, ATIP-0009@2.1]
registers: [reasons]
conformance: spec/coverage.json
implemented-in: [packages/atip, crates/atip]
x-level: L0
revisions:
  - {rev: "1.0", date: "2026-12-03", class: major, author: atip-COL, reviewer: Spec2Review, summary: "first numbered draft: the order in which a server judges an HTTP request and the answer of each framing failure, moved from the HTTP binding without a change of rule"}
  - {rev: "2.0", date: "2026-12-05", class: major, author: atip-COL, reviewer: Spec2Review, decision: decisions/D63-level-is-per-sentence.md, summary: "the body of the table is of level L0, the level of the framing failures of a binding; the route step, the Link of an OPTIONS answer and the reassembly and input validation step say \"At L1\", since the routes, openapi.json and the input document are L1; the 401 that a closed deployment gives an unknown route is stated apart from the route step, at L0"}
  - {rev: "3.0", date: "2026-12-05", class: major, author: atip-COL, reviewer: Spec2Review, decision: decisions/D63-level-is-per-sentence.md, summary: "a step that names an operation, a route or a member of the catalog is judged for a tool that has it; the route step points at the 401 of a closed deployment; the Idempotency-Key step says \"At L2\""}
  - {rev: "3.1", date: "2026-12-05", class: minor, author: atip-COL, reviewer: Pr86Review, summary: "2.1: a server MAY bound the total time from the start of a request to the end of its body; a body not complete in time is refused with 408 Request Timeout, INPUT_INVALID with the reserved reason BODY_TIMEOUT, and the connection is closed (a slow-body defence)"}
  - {rev: "3.2", date: "2026-12-05", class: minor, author: atip-COL, reviewer: Pr86Review, summary: "1.4: a credential the server cannot judge because something the judgement needs is unavailable is answered at step 1 with a registered failure whose code's condition is UNAVAILABLE, with that code's status and without meta.operation, and the request does not proceed as one without a caller"}
  - {rev: "3.3", date: "2026-12-10", class: minor, author: atip-COL, reviewer: Issue164Review, summary: "ATIP-0038 Table T10 step 1, 1.4: a credential presented again after it was valid once is refused at step 1 with reason REPLAYED, as an invalid or expired one is (ATIP-0002 4.3; issue #164)"}
  - {rev: "3.4", date: "2026-12-23", class: minor, author: atip-COL, reviewer: CloseReview, status: candidate, summary: "candidate: every MUST names its check in `spec/coverage.json`, or the reason why no program can judge it"}
---

# ATIP-0038: HTTP request order

This specification defines, in the `atip/2` contract, the order in which a server judges an HTTP request and the answer of each framing failure.

The key words MUST, MUST NOT, REQUIRED, SHOULD, SHOULD NOT, RECOMMENDED, MAY and OPTIONAL are to be read as in BCP 14 (RFC 2119, RFC 8174) when, and only when, they appear in all capitals.

## 1. Request processing order (Table T10)

A server evaluates an incoming HTTP request in the order of Table T10. A step that names an operation, a route or a member of the catalog
(steps 3 to 5, 7 and 11) is judged for a tool that has it (ATIP-0009 1.3). The first step that fails answers immediately with
`Content-Type: application/problem+json` (ATIP-0015 1.1), and no later step is evaluated:

| Step | Fails when | HTTP status | `error.code` and `reason` | Additional headers / `error.field` |
|---|---|---|---|---|
| 1. Credential | A credential is presented and is invalid, expired or replayed, on any route, the discovery routes (ATIP-0052 1.2) included. A request that presents none proceeds with no caller. A credential the server cannot judge because something the judgement needs is unavailable is answered as 1.4 says: the `503 Service Unavailable` of a code whose condition is `UNAVAILABLE`, with no `WWW-Authenticate` | `401 Unauthorized` | `AUTHENTICATION_REQUIRED`, reason `INVALID`, `EXPIRED` or `REPLAYED` | `WWW-Authenticate`, `field` omitted |
| 2. Route | At L1: the URL path matches no operation or discovery route: bare `{base}` or `{base}/{surface}` (`OPERATION_REQUIRED`), or an unknown path or empty segment (`OPERATION_NOT_FOUND`, ATIP-0037 1.3); with no caller on a closed deployment, see 1.3 | `400 Bad Request` or `404 Not Found` | `OPERATION_REQUIRED` or `OPERATION_NOT_FOUND` (with `expected`) | `field` omitted |
| 3. Caller | The matched route (or every operation on that path) requires a caller and the request has none (ATIP-0017 1.1). The answer is identical to the `401` that 1.3 gives an unknown route (ATIP-0017 2.1) | `401 Unauthorized` | `AUTHENTICATION_REQUIRED`, reason `MISSING` | `WWW-Authenticate`, `field` omitted |
| 4. Method | The HTTP method is not accepted by any operation on the matched route (or `OPTIONS`, ATIP-0037 2.3). If the method is `OPTIONS`, the server answers `204 No Content` with `Allow`, `Accept-Query` (if `QUERY` is accepted) and, at L1, `Link` (ATIP-0037 2.3) and stops | `405 Method Not Allowed` | `INPUT_INVALID`, reason `SYNTAX` | `Allow: <methods>`, `field` `""` |
| 5. Operation caller | When a path serves both a public operation (e.g. `GET`) and a restricted operation (e.g. `POST`) and the selected method's operation requires a caller while the request has none (ATIP-0017 2.1) | `401 Unauthorized` | `AUTHENTICATION_REQUIRED`, reason `MISSING` | `WWW-Authenticate`, `field` omitted |
| 6. Body presence and media type | On `GET`, `HEAD`, `DELETE`: the request has a body (ATIP-0037 3.3). On `QUERY`: `Content-Type` is missing (`400`) or not `application/json` (`415`). On `POST`, `PATCH`: the request has a body and `Content-Type` is missing (`400`) or not `application/json` (`415`) | `400 Bad Request` or `415 Unsupported Media Type` | `INPUT_INVALID`, reason `SYNTAX` | On `415`: `Accept-Query: application/json` (if route accepts `QUERY`) or `Accept: application/json`; `field` `""` |
| 7. URL query parameters | A query parameter is not a control argument of the operation, is given twice, or its text value is not in the syntax of ATIP-0037 3.1 | `400 Bad Request` | `INPUT_INVALID`, reason `SYNTAX` | `field` `"/<control>"` when the key is one of the six control arguments, else `""` |
| 8. `Idempotency-Key` syntax | At L2: the step is stated in ATIP-0049 2 | — | — | — |
| 9. Body size | On `QUERY`, `POST`, `PATCH`: the body exceeds the bound of ATIP-0019 6.1 (the operation's `input.maxBytes` once the tool serves operation documents), judged on `Content-Length` before reading when declared, else by reading at most one byte more than the bound (section 2) | `413 Content Too Large` | `INPUT_TOO_LARGE`, reason `TOO_MANY_BYTES` | `Connection: close` (section 2), `field` `""` |
| 10. Body JSON | On `QUERY`, `POST`, `PATCH` with a non-empty body: the body is not valid UTF-8 JSON (`NOT_JSON`), or is valid JSON but not a JSON object (`NOT_OBJECT`) | `400 Bad Request` | `INPUT_INVALID`, reason `NOT_JSON` or `NOT_OBJECT` | `field` `""` |
| 11. Reassembly and input validation | At L1: path arguments (`id`, `parent`), URL control arguments, `Idempotency-Key` and body members are reassembled into one input document (refusing any path/query/header argument key found inside the body with `UNKNOWN_ARGUMENT`, ATIP-0037 3.2) and checked against `query.limits` (`INPUT_TOO_LARGE` `TOO_COMPLEX`), `Input`, the dot-segment and R2 rules on `id`/`parent`, the query profile (ATIP-0031, ATIP-0032), `constraints` and `validators` (ATIP-0024 1.1 steps 2–3) | `422 Unprocessable Content` (or `413` for `INPUT_TOO_LARGE` `TOO_COMPLEX`, or the status of a validator/constraint's declared code) | `INPUT_INVALID` (or declared code / `INPUT_TOO_LARGE`) with its reason | `error.field` set to the RFC 6901 JSON Pointer; `expected` listing all declared arguments on `UNKNOWN_ARGUMENT` / `MISSING_ARGUMENT` |

1.1. **`meta.operation` on failures.** `meta.operation` is omitted on steps 1–5 (no `AUTHENTICATION_REQUIRED`,
`OPERATION_NOT_FOUND`, `OPERATION_REQUIRED` at the root, or `405` carries `meta.operation`). Once the method, route and
caller check select a specific operation (from step 6 onward), every failure envelope carries `meta.operation` set to
that operation's id and `meta.schemaVersion` set to the version of the output the request would have produced
(ATIP-0001 1.7).

1.2. An unhandled crash before a problem envelope can be constructed answers `500 Internal Server Error`.

1.3. At L0, when the request has no caller and the deployment requires authentication for any operation, a request whose path matches no
route is answered at the place of step 2 with `401 Unauthorized`, `AUTHENTICATION_REQUIRED`, reason `MISSING`, `WWW-Authenticate` and
`field` omitted, and not with the `400` or `404` of step 2 (ATIP-0017 2.1).

1.4. **A credential that cannot be judged.** When a request presents a credential and the server cannot judge it because
something the judgement needs is unavailable (the keys of its issuer, a directory), the request is answered at the place of
step 1 with a failure of a code registered by the tool whose condition is `UNAVAILABLE` (ATIP-0002 2.2), with the status of
that code (ATIP-0014 Table T3: `503 Service Unavailable`, and `Retry-After` when `error.retryAfter` is present),
`Content-Type: application/problem+json`, no `meta.operation` and no `WWW-Authenticate`. The credential is not refused
(`AUTHENTICATION_REQUIRED` stays for one that is missing, invalid, expired or replayed), and the request does not proceed as one
without a caller, whatever route it names.

## 2. Bodies without a declared length

A body that declares no `Content-Length` (a chunked body) is read until it ends or until one byte more than the bound has
arrived. In the second case the server stops reading, refuses with step 9 (`413`) and SHOULD close the connection
(`Connection: close`), as it should after a `413` given on a declared `Content-Length` without reading the body.

2.1. **A bound on the time of a body.** A server MAY bound the total time from the start of a request to the end of its body.
A body not complete in time is refused at the place of step 9 with `408 Request Timeout` (RFC 9110 §15.5.9),
`INPUT_INVALID`, reason `BODY_TIMEOUT`, `field` `""`, `Content-Type: application/problem+json` and `Connection: close`, and the connection is closed:
the server stops reading and reflects nothing of the bytes it did read. The checks of steps 6 to 8 need no body and come first: a request
they refuse is refused with their status, however slow its body.
