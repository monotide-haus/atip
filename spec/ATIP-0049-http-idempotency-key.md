---
id: ATIP-0049
title: HTTP Idempotency-Key header
status: candidate
requirement: optional
binds: [tool]
wire: atip/2
depends: [ATIP-0038@3.4, ATIP-0043@5.1]
conformance: spec/coverage.json
implemented-in: [packages/atip, crates/atip]
x-level: L2
revisions:
  - {rev: "1.0", date: "2026-12-03", class: major, author: atip-COL, reviewer: Spec2Review, summary: "first numbered draft: how `idempotencyKey` travels in the `Idempotency-Key` header and what a server answers when it is malformed, moved from the HTTP binding without a change of rule"}
  - {rev: "1.1", date: "2026-12-23", class: minor, author: atip-COL, reviewer: CloseReview, status: candidate, summary: "candidate: every MUST names its check in `spec/coverage.json`, or the reason why no program can judge it"}
---

# ATIP-0049: HTTP Idempotency-Key header

This specification defines, in the `atip/2` contract, how the reserved argument `idempotencyKey` travels in the `Idempotency-Key` header of an HTTP request and what a server answers when it is malformed or refused.

The key words MUST, MUST NOT, REQUIRED, SHOULD, SHOULD NOT, RECOMMENDED, MAY and OPTIONAL are to be read as in BCP 14 (RFC 2119, RFC 8174) when, and only when, they appear in all capitals.

## 1. The `Idempotency-Key` header

1.1. On HTTP, the reserved argument `idempotencyKey` (ATIP-0043 1) travels exclusively in the request header
`Idempotency-Key` on `POST`, `PATCH` and `DELETE` requests, formatted as an RFC 9651 Structured Field String
(`Idempotency-Key: "8e03978e-40d5-43e8-bc93-6894a57f9324"`).

1.2. If `Idempotency-Key` is present on a `POST`, `PATCH` or `DELETE` request:

- If the header field value is not a valid RFC 9651 Structured Field String (for example, unquoted text, a list, or
  invalid escaping), the server refuses at framing (ATIP-0038 Table T10 step 8) with HTTP `400 Bad Request`, `INPUT_INVALID`,
  reason `SYNTAX`, `field` `"/idempotencyKey"`.
- Once parsed to its string value, the value is placed into the input document as `"idempotencyKey"`. If the operation
  does not declare `idempotencyKey`, it is refused at `Input` validation with HTTP `422 Unprocessable Content`,
  `INPUT_INVALID`, reason `UNKNOWN_ARGUMENT`, `field` `"/idempotencyKey"`. If the string value fails the domain
  `^[!-~]{1,255}$` (such as an empty string `""` or a string containing a space), it is refused with HTTP `422
  Unprocessable Content`, `INPUT_INVALID`, reason `INVALID_VALUE`, `field` `"/idempotencyKey"`.
- A key reused with a different argument payload is refused with HTTP `409 Conflict`, `IDEMPOTENCY_KEY_CONFLICT`,
  `field` `"/idempotencyKey"`.

1.3. Passing `Idempotency-Key` on a `GET` or `QUERY` request (which never declares `idempotencyKey`) is refused at
`Input` validation with HTTP `422 Unprocessable Content`, `INPUT_INVALID`, reason `UNKNOWN_ARGUMENT`, `field`
`"/idempotencyKey"` (unless the header value itself is not a valid Structured Field String, which fails earlier at
framing with `400`, reason `SYNTAX`).

## 2. Step 8 of Table T10

This is step 8 of the table of `ATIP-0038` 1; its other steps are there.

| Step | Fails when | HTTP status | `error.code` and `reason` | Additional headers / `error.field` |
|---|---|---|---|---|
| 8. `Idempotency-Key` syntax | An `Idempotency-Key` header is present and is not a valid RFC 9651 Structured Field String (1.2) | `400 Bad Request` | `INPUT_INVALID`, reason `SYNTAX` | `field` `"/idempotencyKey"` |
