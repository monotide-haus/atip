---
id: ATIP-0051
title: HTTP accepted work
status: candidate
requirement: optional
binds: [tool]
wire: atip/2
depends: [ATIP-0044@1.1, ATIP-0037@4.1]
registers: [http-status]
conformance: spec/coverage.json
implemented-in: [packages/atip, crates/atip]
x-level: L2
revisions:
  - {rev: "1.0", date: "2026-12-03", class: major, author: atip-COL, reviewer: Spec2Review, summary: "first numbered draft: how accepted work answers `202` with `Location`, and how a monitor's wait maps to a status, moved from the HTTP binding without a change of rule"}
  - {rev: "1.1", date: "2026-12-23", class: minor, author: atip-COL, reviewer: CloseReview, status: candidate, summary: "candidate: every MUST names its check in `spec/coverage.json`, or the reason why no program can judge it"}
  - {rev: "1.2", date: "2026-12-28", class: minor, author: atip-COL, reviewer: Read022, status: candidate, decision: decisions/D73-timeout-503.md, summary: "1.2: a wait that runs out is `503` of a tool that declares `2.1`, `504` of one that declares `2.0` (ATIP-0014 3); candidate"}
---

# ATIP-0051: HTTP accepted work

This specification defines, in the `atip/2` contract, how accepted work answers `202 Accepted` with `Location` over HTTP, and how the wait of a monitor maps to an HTTP status.

The key words MUST, MUST NOT, REQUIRED, SHOULD, SHOULD NOT, RECOMMENDED, MAY and OPTIONAL are to be read as in BCP 14 (RFC 2119, RFC 8174) when, and only when, they appear in all capitals.

## 1. Accepted work and monitors

1.1. **Starting accepted work (Table T7).** When an operation that declares `async: {monitor: "<operation_id>"}`
(ATIP-0044 1.1) accepts work, it responds with HTTP `202 Accepted`, `Content-Type: application/json`,
`Cache-Control: no-store`, and the accepted response envelope (`ok: true`, `meta.work: {id, state: "working", createdAt,
updatedAt}`, and `meta.next[0]` pointing to the monitor operation with `"wait": true`). When the monitor step in
`meta.next[0]`, taken without `wait` and `timeout`, renders to a `GET` request (ATIP-0037 4, such as `deploys.get` rendering to
`GET {base}/{surface}/deploys/{id}`), the `202 Accepted` response MUST also carry `Location` set to that `GET` URL. HTTP
`Prefer` headers (`respond-async`, `wait=N`, RFC 7240) are not read.

1.2. **Calling the monitor (Table T7).** The caller checks or waits on the work by invoking the monitor operation
(typically `GET {base}/{surface}/deploys/{id}` without `wait`, or `QUERY {base}/{surface}/deploys/{id}` with
`{"wait": true, "timeout": "30s"}`):

| Monitor call and work state | HTTP method | HTTP status | `ok` | Envelope summary |
|---|---|---|---|---|
| Without `"wait": true`, in any state (`working`, `done`, `failed`, `cancelled`) | `GET` (or `QUERY` if body args exist) | `200 OK` | `true` | `meta.work.state` reports the state; `data` holds the status or final report |
| With `"wait": true` (and optional `"timeout": "<DURATION>"`), work reaches `"done"` | `QUERY` | `200 OK` | `true` | `meta.work.state: "done"`, `data` is the work's report |
| With `"wait": true`, work reaches `"failed"` | `QUERY` | `422 Unprocessable Content` when the tool's `<SUBJECT>_FAILED` code has `verdict: true`, else `500 Internal Server Error` | `false` | Problem body carrying the tool's `<SUBJECT>_FAILED` code (`refused: false`), `meta.work.state: "failed"` |
| With `"wait": true`, work reaches `"cancelled"` | `QUERY` | `500 Internal Server Error` | `false` | Problem body carrying the tool's `<SUBJECT>_INCOMPLETE` (or non-verdict `<SUBJECT>_FAILED`) code (`refused: false`), `meta.work.state: "cancelled"` |
| With `"wait": true`, wait times out while still `"working"` | `QUERY` | `503 Service Unavailable`, or `504 Gateway Timeout` from a tool that declares `2.0` (ATIP-0014 3) | `false` | Problem body carrying the tool's `<SUBJECT>_TIMEOUT` code (`refused: false`, `retryable: true`), `meta.work.state: "working"`, `meta.next[0]` repeats the wait step |
| Unknown work identifier (with or without `"wait"`) | `GET` or `QUERY` | `404 Not Found` | `false` | Problem body carrying the tool's `<SUBJECT>_NOT_FOUND` code (`refused: true`) |
