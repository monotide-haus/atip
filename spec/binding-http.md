# ATIP 2: HTTP Binding (`atip/2`)

Status: divided into the numbered specifications (`spec/INDEX.md`), each of which states its own status. Binding for the HTTP transport of `spec/core.md`.

Contents: 1 Scope and mapping summary · 2 Routes, methods and request framing · 3 Response framing, step rendering,
caching and exchanges · 4 Outcome, HTTP status mapping and request processing order · 5 Discovery and derived OpenAPI
3.2.1 · 6 Streams over Server-Sent Events · 7 Accepted work and monitors · 8 Conformance and checker verification.

---

## 1. Scope and mapping summary

1.1. **Purpose.** This document specifies how an `atip/2` tool exposes operations over HTTP (RFC 9110, RFC 9111,
RFC 10008): how `{collection}.{verb}` declarations fold mechanically into resource routes and HTTP methods (`GET`,
`QUERY`, `POST`, `PATCH`, `DELETE`) under `{base}/{surface}`, how arguments travel across the path, URL query
parameters, the `Idempotency-Key` header and the JSON request body and are reassembled into the core input document, how
success responses carry the envelope as `application/json` and failure responses carry it inside an RFC 9457
`application/problem+json` object, how outcomes map to HTTP status codes and headers, how streams travel as Server-Sent
Events (SSE), and how an OpenAPI 3.2.1 document is derived mechanically from the `schema` catalog.

1.2. **Summary of HTTP mappings.**

| Aspect | Core (`spec/core.md`) | HTTP binding | Section |
|---|---|---|---|
| Surface prefix | `tree.surface` (`"v1"`) | `{base}/{surface}` (`/v1`); `meta.contract` and `meta.contractVersion` never appear in the URL | ATIP-0037 1 |
| Standard verbs on collection `c` | `c.list`, `c.get`, `c.create`, `c.update`, `c.delete` | `GET` or `QUERY /{surface}/c`; `GET` or `QUERY /{surface}/c/{id}`; `POST /{surface}/c`; `PATCH /{surface}/c/{id}`; `DELETE /{surface}/c/{id}` | ATIP-0037 1, 2 |
| Action `c.verb`; root `verb` | `on: "collection"` or `"item"`, `effect`; root `verb` | `GET`/`QUERY` (`read`) or `POST` (`write`/`destructive`) on `/{surface}/c/{verb}`, `/{surface}/c/{id}/{verb}`, or `/{surface}/{verb}` | ATIP-0037 1, 2 |
| Target `id` (`on: "item"`) and `parent` | Reserved arguments `id`, `parent` | URL path segments (`/{surface}/{parent_collection}/{parent}/c/{id}`) | ATIP-0037 1, 3 |
| Control arguments | `limit`, `cursor`, `all`, `fields`, `commit`, `planDigest` | URL query parameters (`?limit=50&fields=name,profile.name`) | ATIP-0037 3 |
| `idempotencyKey` | Reserved argument `idempotencyKey` | Request header `Idempotency-Key` as an RFC 9651 Structured Field String (`"k-7"`) | ATIP-0037 3; ATIP-0049 1 |
| All other arguments (`where`, `sort`, `include`, operation arguments, `create` `id`) | Members of the input document | UTF-8 JSON object request body (`Content-Type: application/json`) on `QUERY`, `POST`, `PATCH` | ATIP-0037 3 |
| Success response | `{ok: true, data, meta}` | `200 OK` (`201 Created` with `Location` on `create`; `202 Accepted` with `Location` on `async` start), `Content-Type: application/json`, compact envelope body | ATIP-0014 1.1, 3 |
| Failure response | `{ok: false, error, data?, meta}` | Deterministic 4xx/5xx status (ATIP-0014 Table T3), `Content-Type: application/problem+json`, RFC 9457 object (`type`, `title`, `status`, `detail`) carrying `ok`, `error`, `data?`, `meta` | ATIP-0015 1.1, ATIP-0014 3 |
| Stream | `start`, `event`, `end` items | HTTP `200 OK`, `Content-Type: text/event-stream` (`event: start\|event\|end`, `data: <JSON>`) | ATIP-0050 1 |
| Step `{operation, arguments}` | Transport-free step in `meta.next` | Folded from the catalog tree into method, path, URL query parameters, `Idempotency-Key` and JSON body | ATIP-0037 4 |
| Discovery | `schema`, `skills.list`, `skills.get` | `GET`/`QUERY /{surface}/schema`, `GET /{surface}/schema/errors/{CODE}`, `GET /{surface}/skills`, `GET`/`QUERY /{surface}/skills/{id}`, derived `GET /{surface}/openapi.json`, and `/.well-known/api-catalog` (SHOULD) | ATIP-0037 1.2 and 2.1, ATIP-0022 1.1, ATIP-0015 2.1, ATIP-0046 1, ATIP-0052 1 |

## 2. Routes, methods and request framing

### 2.1. Surface prefix, routes and path resolution

Moved to `ATIP-0037` 1.

### 2.2. `GET` or `QUERY` for `read` operations

Moved to `ATIP-0037` 2.

### 2.3. Where each argument travels

Moved to `ATIP-0037` 3.

2.3.4. Moved to `ATIP-0017` 1.1.

## 3. Response framing, step rendering, caching and exchanges

### 3.1. Success and failure response bodies

3.1.1. Moved to `ATIP-0014` 1.1.

3.1.2. Moved to `ATIP-0015` 1.1.

### 3.2. Standard verbs, preview and commit, paging and field selection

Moved to `ATIP-0014` 2.

### 3.3. Rendering a step `{operation, arguments}` to an HTTP request

Moved to `ATIP-0037` 4.

### 3.4. Idempotency keys (`Idempotency-Key` header)

3.4.1. Moved to `ATIP-0049` 1.1.

3.4.2. Moved to `ATIP-0049` 1.2.

3.4.3. Moved to `ATIP-0049` 1.3.

### 3.5. Caching (`Cache-Control`, `ETag`, `304 Not Modified`)

Moved to `ATIP-0016` 1.

## 4. Outcome, HTTP status mapping and request processing order

### 4.1. Condition-to-status mapping

Moved to `ATIP-0014` 3.

### 4.2. Status and header semantics notes

Moved to `ATIP-0014` 4.

### 4.3. Request processing order

Moved to `ATIP-0038` 1, but for step 8 of its table, which is in `ATIP-0049` 2.

4.3.3. Moved to `ATIP-0017` 2.1.

4.3.4. Moved to `ATIP-0017` 2.2.

### 4.4. Bodies without a declared length

Moved to `ATIP-0038` 2.

## 5. Discovery and derived OpenAPI 3.2.1

### 5.1. Authoritative discovery (`schema`, `/schema/errors/{CODE}`, `skills.list`, `skills.get`)

5.1.1. Moved to `ATIP-0037` 1.2 and 2.1, `ATIP-0022` 1.1 and `ATIP-0025` 2.1.

5.1.3. Moved to `ATIP-0015` 2.1.

### 5.2. Derived OpenAPI 3.2.1 document (`GET {base}/{surface}/openapi.json`, ATIP-0052 Table T11)

5.2.1. Moved to `ATIP-0052` 1.1.

5.2.2. Moved to `ATIP-0052` 1.2.

5.2.3. Moved to `ATIP-0052` 1.3.

## 6. Streams over Server-Sent Events

6.1. Moved to `ATIP-0050` 1.1.

6.2. Moved to `ATIP-0050` 1.2.

## 7. Accepted work and monitors

7.1. Moved to `ATIP-0051` 1.1.

7.2. Moved to `ATIP-0051` 1.2.

## 8. Conformance and checker verification

8.1. Moved to `ATIP-0009` 2.2.

8.2. **What the checker verifies on HTTP** (informative; see `approaches/checker.md`). When invoked with
`atip check --bin <BINARY> --binding http`, the checker starts the server using the fixture's `serve` entry, runs the
core checks (`spec/core.md` 3.6) through the HTTP driver (rendering steps by ATIP-0037 4 using the catalog tree), and
additionally verifies:

- route and method folding (ATIP-0037 1, 2), `Accept-Query: application/json` on every response of a route that accepts
  `QUERY`, and `OPTIONS` returning `204` with `Allow`, `Accept-Query` and `Link` (ATIP-0037 2.3);
- every ATIP-0014 Table T3 status code mapping against `ok`, `error.refused`, the error code's condition and `verdict` (`200`,
  `201` with `Location` on `create`, `202` with `Location` on `async` start, `304` on `If-None-Match`, `400`, `401` with
  `WWW-Authenticate`, `403`, `404`, `405` with `Allow`, `409`, `410` on expired item `id`, `413`, `415`, `422` on value
  refusals and negative verdicts, `429` with `Retry-After` on `LIMITED`, `500`, `501`, `503` with `Retry-After`, and
  `503` or, from a tool that declares `2.0`, `504` on `TIMEOUT`),
  `Content-Type: application/json` on 2xx responses, and RFC 9457 `Content-Type: application/problem+json` carrying
  `type`, `title`, `status`, `detail` and the failure envelope on 4xx/5xx responses (ATIP-0014 1.1, ATIP-0015 1.1, ATIP-0014 3);
- `GET {base}/{surface}/schema/errors/{CODE}` matching the `schema` entry for every registered error code (ATIP-0015 2.1);
- `Cache-Control: no-store` on operation responses, `Cache-Control` with `max-age` and `ETag` on `schema`, `skills.list`,
  `skills.get` and discovery routes, and `304 Not Modified` on `If-None-Match` (ATIP-0016 1);
- `Link: <...>; rel="next"` on `GET` `list` responses with `meta.page.nextCursor`, and its absence on `QUERY` `list`
  responses (ATIP-0014 2);
- each step of ATIP-0038 Table T10 in order: invalid credentials (`401`), unknown routes and unauthenticated route-enumeration
  protection (ATIP-0017 2.1), disallowed methods (`405`), body on `GET`/`DELETE` (`400`), missing or wrong `Content-Type`
  (`400`/`415`), malformed or duplicate URL query parameters (`400`), malformed `Idempotency-Key` Structured Field String
  syntax (`400`), oversized body (`413`), malformed JSON (`400`), and argument / carrier validation (`422`);
- `200 OK` with `Content-Type: text/event-stream` and `start`/`event`/`end` SSE events on stream operations, plus
  `application/problem+json` failure responses when a stream refuses before starting (ATIP-0050 1);
- equality of `GET {base}/{surface}/openapi.json` with the OpenAPI 3.2.1 document derived from the `schema` catalog
  (ATIP-0052 1.1);
- when checked together with the CLI or MCP binding of the same tool, parity of catalog operation documents (apart from
  `cli`) and response envelopes across reachable operations (ATIP-0025 1.1).
