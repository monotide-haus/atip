---
id: ATIP-0014
title: HTTP status
status: candidate
requirement: mandatory
binds: [tool, caller]
wire: atip/2
depends: [ATIP-0002@4.1]
registers: [http-status]
conformance: spec/coverage.json
implemented-in: [packages/atip, crates/atip]
x-level: L0
revisions:
  - {rev: "1.0", date: "2026-12-03", class: major, author: atip-COL, reviewer: Spec2Review, summary: "first numbered draft: which status code and headers an HTTP answer has, by outcome and condition, moved from the HTTP binding without a change of rule"}
  - {rev: "1.1", date: "2026-12-05", class: minor, author: atip-COL, reviewer: Pr86Review, summary: "a framing failure row for a request body not complete in time, 408 Request Timeout with Connection: close (ATIP-0038 2.1); note 1 names the reason BODY_TIMEOUT as the 408 of INPUT_INVALID"}
  - {rev: "2.0", date: "2026-12-23", class: major, author: atip-COL, reviewer: BriefReview, summary: "3.2: every `401 Unauthorized` is exempt from `Accept-Query`, whatever its reason, as `ATIP-0037` 2.2 says"}
  - {rev: "2.1", date: "2026-12-23", class: minor, author: atip-COL, reviewer: CoverageReview, summary: "2: how the `Location` of a `201` is read when `get` requires an argument besides `id` and `parent` (issue #243)"}
  - {rev: "2.2", date: "2026-12-23", class: minor, author: atip-COL, reviewer: CloseReview, status: candidate, summary: "2: the `Location` of a `201` identifies the item whether or not the collection declares a `get` (issue #248); candidate"}
  - {rev: "2.3", date: "2026-12-28", class: minor, author: atip-COL, reviewer: Read022, status: candidate, decision: decisions/D73-timeout-503.md, summary: "3: a `TIMEOUT` of a tool that declares `2.1` is answered `503`, which keeps its body through a gateway; a tool that declares `2.0` keeps `504`; candidate"}
---

# ATIP-0014: HTTP status

This specification defines, in the `atip/2` contract, which HTTP status code and required headers an answer has, by outcome and condition.

The key words MUST, MUST NOT, REQUIRED, SHOULD, SHOULD NOT, RECOMMENDED, MAY and OPTIONAL are to be read as in BCP 14 (RFC 2119, RFC 8174) when, and only when, they appear in all capitals.

## 1. Success body (Table T4)

1.1. **Success body (`application/json`).** Every non-stream 2xx response (`200 OK`, `201 Created`, `202 Accepted`)
has `Content-Type: application/json` and a body consisting of one compact UTF-8 JSON success envelope
(`schema/envelope.schema.json`, ATIP-0001 1): `{ok: true, data, meta}`.

## 2. Standard verbs, preview and commit, paging and field selection (Tables T5, T6)

- **Creating an item (`create`, `POST /{surface}/c`)**: When a `create` operation creates its item (`ok: true`, and not a
  `dryRun`), it responds with HTTP `201 Created` and sets `Location: {base}/{surface}[/{parent_collection}/{parent}]/c/{data.id}`.
  When invoked with `"dryRun": true` in the body, it creates nothing and responds with HTTP `200 OK` and no `Location`
  header. The `Location` identifies the item, whether or not the collection declares a `get`: without the header, the
  `201` would name the collection as what was created (RFC 9110 §15.3.2). A collection need not declare a `get` (ATIP-0018
  1.5), and then a `GET` of that URL is refused: with `405` where another operation takes the path (ATIP-0038 1), else with
  `404` and `OPERATION_NOT_FOUND` (ATIP-0037 1.3). When the `get` of the collection requires an argument besides `id` and
  `parent`, the item is read at that URL with `QUERY` and the values `meta.context` gave (ATIP-0037 2.2, 3).
- **Preview and commit (Table T5, ATIP-0041 1)**: Invoking a `destructive` operation (`DELETE /{surface}/c/{id}`,
  `PATCH /{surface}/c/{id}`, or `POST /{surface}/c/.../{verb}`) without `commit=true` in the URL query string computes
  the preview plan, changes nothing, and responds with HTTP `200 OK` (`data.planDigest`, `data.effects`,
  `data.committed: false`, and the commit step in `meta.next[0]`). Invoking the same route with
  `?commit=true&planDigest=<percent-encoded digest>` commits the plan (`200 OK`, `data.committed: true`) or, if the
  recomputed digest differs, refuses with HTTP `409 Conflict` and `PLAN_STALE`. HTTP `If-Match` is neither required nor
  read for plan digests.
- **Paging, field selection and queries (Table T6; ATIP-0028 1, ATIP-0030 1.1, ATIP-0031 1.1 and ATIP-0032 1.1)**: `limit`, `cursor`, `all` and `fields` travel in
  the URL query string (`?limit=50&fields=name,profile.name`); `where`, `sort` and `include` travel in the `QUERY` JSON
  request body (ATIP-0031 1.1, ATIP-0032 1.1). A `list` response carries `data.items` and `meta.page`. When a `list` request was
  made with `GET` (or `HEAD`) and `meta.page.nextCursor` is present, the response MUST also carry
  `Link: <{same path and query with cursor replaced by nextCursor}>; rel="next"` (RFC 8288). When the `list` request was
  made with `QUERY`, the response MUST NOT carry a `rel="next"` `Link` header, because following a link with `GET` would
  drop the `QUERY` body. A bad cursor (`CURSOR_INVALID`, `field` `"/cursor"`) returns HTTP `422 Unprocessable Content`.

## 3. Condition-to-status mapping (Table T3)

3.1. `ok` is `true` if and only if the HTTP status code is `2xx` (`200`, `201`, `202`). On failure (`ok: false`), the HTTP
status code is determined strictly by the framing failure rule of ATIP-0038 1 (Table T10) or by `error.code`, its condition and
its registered `verdict` (ATIP-0002 2, 4, 5), and is never chosen ad hoc at a call site:

| Outcome, condition or core code | `error.refused` | HTTP status | Required response headers |
|---|---|---|---|
| Success (`ok: true`, general, including preview of a `destructive` operation and `dryRun: true`) | — | `200 OK` | `Content-Type: application/json` (or `text/event-stream` for a stream, ATIP-0050 1.1), `Cache-Control` (ATIP-0016 1); `Link: <...>; rel="next"` on a `GET` `list` with `meta.page.nextCursor` (section 2) |
| Success (`ok: true`) on `create` that created an item (not `dryRun`) | — | `201 Created` | `Content-Type: application/json`, `Location: {base}/{surface}[/{parent_collection}/{parent}]/c/{data.id}`, `Cache-Control: no-store` |
| Accepted async start (`ok: true`, `async` operation, ATIP-0051 1.1) | — | `202 Accepted` | `Content-Type: application/json`, `Cache-Control: no-store`; `Location` when the monitor step without `wait`/`timeout` renders to a `GET` (ATIP-0051 1.1) |
| Unchanged discovery or guide on `If-None-Match` (ATIP-0016 1) | — | `304 Not Modified` | `Cache-Control`, `ETag` (no body) |
| Framing failure: malformed URL query parameter, body on `GET`/`DELETE`, missing `Content-Type`, invalid JSON (`NOT_JSON`, `NOT_OBJECT`), malformed `Idempotency-Key` syntax (ATIP-0038 1) | `true` | `400 Bad Request` | `Content-Type: application/problem+json`, `Cache-Control: no-store` |
| `REQUIRED` (except `AUTHENTICATION_REQUIRED`), including `OPERATION_REQUIRED` | `true` | `400 Bad Request` | `Content-Type: application/problem+json`, `Cache-Control: no-store` |
| `AUTHENTICATION_REQUIRED` | `true` | `401 Unauthorized` | `Content-Type: application/problem+json`, `WWW-Authenticate` (ATIP-0017 2.2), `Cache-Control: no-store` |
| `DENIED` | `true` | `403 Forbidden` | `Content-Type: application/problem+json`, `Cache-Control: no-store` |
| `NOT_FOUND` (`OPERATION_NOT_FOUND`, `<SUBJECT>_NOT_FOUND`, etc.) | `true` | `404 Not Found` | `Content-Type: application/problem+json`, `Cache-Control: no-store` |
| Framing failure: method not allowed on route (ATIP-0038 1) | `true` | `405 Method Not Allowed` | `Content-Type: application/problem+json`, `Allow`, `Cache-Control: no-store` |
| Framing failure: request body not complete in time (ATIP-0038 2.1) | `true` | `408 Request Timeout` | `Content-Type: application/problem+json`, `Connection: close`, `Cache-Control: no-store` |
| `EXISTS`, `CONFLICT`, `STALE` (`INPUT_CONFLICT`, `PLAN_STALE`, `IDEMPOTENCY_KEY_CONFLICT`, etc.) | `true` | `409 Conflict` | `Content-Type: application/problem+json`, `Cache-Control: no-store` |
| `EXPIRED` when `error.field` is `"/id"` (the target item itself has expired) | `true` | `410 Gone` | `Content-Type: application/problem+json`, `Cache-Control: no-store` |
| `EXPIRED` when `error.field` is not `"/id"` (an expired lease, token or argument in the request) | `true` | `409 Conflict` | `Content-Type: application/problem+json`, `Cache-Control: no-store` |
| `TOO_LARGE` (`INPUT_TOO_LARGE` with `TOO_MANY_BYTES` or `TOO_COMPLEX`, etc.) | `true` | `413 Content Too Large` | `Content-Type: application/problem+json`, `Cache-Control: no-store` |
| Framing failure: unsupported media type (ATIP-0038 1) | `true` | `415 Unsupported Media Type` | `Content-Type: application/problem+json`, `Accept-Query: application/json` (if route accepts `QUERY`) or `Accept: application/json`, `Cache-Control: no-store` |
| `INVALID`: input document or argument validation failure (`INPUT_INVALID` with `UNKNOWN_ARGUMENT`, `MISSING_ARGUMENT`, `INVALID_VALUE`, `CONSTRAINT`, `UNKNOWN_FIELD`, `OPERATOR_NOT_ALLOWED`, `SORT_NOT_ALLOWED`, `RELATION_NOT_ALLOWED`; `CURSOR_INVALID`; tool `<SUBJECT>_INVALID`) | `true` | `422 Unprocessable Content` | `Content-Type: application/problem+json`, `Cache-Control: no-store` |
| `FAILED` whose code is registered with `verdict: true`, and `UNVERIFIABLE` (ATIP-0002 5.1) | `false` | `422 Unprocessable Content` | `Content-Type: application/problem+json`, `Cache-Control: no-store` |
| `LIMITED` (rate, quota or concurrency allowance exhausted) | `true` | `429 Too Many Requests` | `Content-Type: application/problem+json`, `Cache-Control: no-store`; `Retry-After: <error.retryAfter>` when `error.retryAfter` is present |
| `CORRUPT` | `true` | `500 Internal Server Error` | `Content-Type: application/problem+json`, `Cache-Control: no-store` |
| `FAILED` (without `verdict: true`), `INCOMPLETE`, `INTERNAL` | `false` | `500 Internal Server Error` | `Content-Type: application/problem+json`, `Cache-Control: no-store` |
| `UNSUPPORTED` | `true` | `501 Not Implemented` | `Content-Type: application/problem+json`, `Cache-Control: no-store` |
| `UNAVAILABLE` (temporary overload, maintenance, held lock, unreachable backend) | `true` | `503 Service Unavailable` | `Content-Type: application/problem+json`, `Cache-Control: no-store`; `Retry-After: <error.retryAfter>` when `error.retryAfter` is present |
| `TIMEOUT` (monitor with `wait: true` whose wait timed out, ATIP-0051 1.2), from a tool that declares `2.1` | `false` | `503 Service Unavailable` | `Content-Type: application/problem+json`, `Cache-Control: no-store`; `Retry-After: <error.retryAfter>` when `error.retryAfter` is present |
| `TIMEOUT`, from a tool that declares `2.0` | `false` | `504 Gateway Timeout` | `Content-Type: application/problem+json`, `Cache-Control: no-store`; `Retry-After: <error.retryAfter>` when `error.retryAfter` is present |

3.2. Every response from a route that accepts `QUERY`, except a `401 Unauthorized` response, `AUTHENTICATION_REQUIRED`
with any reason (ATIP-0038 1 steps 1, 3 and 5), also includes `Accept-Query: application/json` (ATIP-0037 2.2).

3.3. A tool that registers a `TIMEOUT` code SHOULD declare `2.1` (ATIP-0004 2.4). A gateway or CDN in front of a
server can replace the body of a `504` with a page of its own, as Cloudflare documents for a `502` or `504` of an
origin, and the caller then reads neither `error.code` and `error.retryable` nor `meta.next`. A `503` passes with its
body. It is not `408`, which some clients send again by themselves.

## 4. Status and header semantics notes

1. **`400` vs. `408` vs. `422` on `INPUT_INVALID`.** `400 Bad Request` is returned only when the HTTP request frame itself is
   malformed (`reason: "SYNTAX"`, `"NOT_JSON"`, or `"NOT_OBJECT"`); `408 Request Timeout` when the body was not complete in
   time (`reason: "BODY_TIMEOUT"`, ATIP-0038 2.1). Once the request frame is decoded into an input
   document, any validation, domain, query, constraint or validator refusal (`INVALID`, including `CURSOR_INVALID`)
   returns `422 Unprocessable Content` (RFC 9110 §15.5.21, RFC 10008 §2.1).
2. **`error.refused` is authoritative over 4xx vs. 5xx.** Because `FAILED` with `verdict: true` and `UNVERIFIABLE` map
   to `422` (`error.refused: false`), while `UNSUPPORTED` (`501`), `CORRUPT` (`500`) and `UNAVAILABLE` (`503`) map to
   5xx (`error.refused: true`), and `TIMEOUT` to `503` (`error.refused: false`), a caller MUST inspect `error.refused`
   in the envelope, never the 4xx/5xx class alone, to know whether the operation refused before starting.
3. **`Retry-After` and rate-limit headers.** On a `429`, `503` or `504` response, the server MUST emit
   `Retry-After: <error.retryAfter>` in the integer `delay-seconds` form (RFC 9110 §10.2.3) exactly when
   `error.retryAfter` (ATIP-0002 1.1) is present, with the same value. A deployment MAY also emit `RateLimit` and
   `RateLimit-Policy` headers; `atip/2` defines no core
   fields for them, and `Retry-After` takes precedence when both are present.
4. **Unused HTTP status codes.** `412 Precondition Failed` and `428 Precondition Required` are never used: plan digests
   travel as the `planDigest` control argument, not in `If-Match` (section 2).
