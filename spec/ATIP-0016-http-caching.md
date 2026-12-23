---
id: ATIP-0016
title: HTTP caching
status: candidate
requirement: mandatory
binds: [tool]
wire: atip/2
depends: [ATIP-0014@2.2]
registers: [http-status]
conformance: spec/coverage.json
implemented-in: [packages/atip, crates/atip]
x-level: L0
revisions:
  - {rev: "1.0", date: "2026-12-03", class: major, author: atip-COL, reviewer: Spec2Review, summary: "first numbered draft: which `Cache-Control`, `ETag` and `304` behaviour each HTTP response has, moved from the HTTP binding without a change of rule"}
  - {rev: "1.1", date: "2026-12-23", class: minor, author: atip-COL, reviewer: CloseReview, status: candidate, summary: "candidate: every MUST names its check in `spec/coverage.json`, or the reason why no program can judge it"}
---

# ATIP-0016: HTTP caching

This specification defines, in the `atip/2` contract, which `Cache-Control`, `ETag` and `304 Not Modified` behaviour each HTTP response has.

The key words MUST, MUST NOT, REQUIRED, SHOULD, SHOULD NOT, RECOMMENDED, MAY and OPTIONAL are to be read as in BCP 14 (RFC 2119, RFC 8174) when, and only when, they appear in all capitals.

## 1. Caching (`Cache-Control`, `ETag`, `304 Not Modified`)

1.1. Because `GET` and `QUERY` responses and `404`, `405`, `410` and `501` status codes are cacheable by default under RFC
9110 and RFC 10008, every HTTP response from an ATIP server MUST carry an explicit `Cache-Control` header (RFC 9111):

| Response | Required caching headers and behaviour |
|---|---|
| Every operation response (2xx, 4xx or 5xx), except `schema`, `skills.list` and `skills.get` on success | `Cache-Control: no-store` |
| Successful (`200 OK`) response of `schema`, `skills.list`, `skills.get`, `GET /{surface}/openapi.json`, `GET /{surface}/schema/errors/{CODE}`, and `GET /.well-known/api-catalog` | `Cache-Control: public, max-age=<n>` (when the catalog is identical for all callers) or `Cache-Control: private, max-age=<n>` (when filtered by caller authorisation), where `<n>` is a non-negative integer chosen by the deployment, together with `ETag` computed over the response `data` (weak `W/"..."` when `meta` varies per request) |
| Any of the cacheable discovery/guide routes above when the request carries a matching `If-None-Match` header (`GET`, `HEAD` or `QUERY`) | HTTP `304 Not Modified` with the same `Cache-Control` and `ETag` headers and an empty body (weak comparison per RFC 9110 §13.1.2) |
