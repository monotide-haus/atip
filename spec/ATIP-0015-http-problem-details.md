---
id: ATIP-0015
title: HTTP problem details
status: candidate
requirement: mandatory
binds: [tool, caller]
wire: atip/2
depends: [ATIP-0014@2.2, ATIP-0016@1.1, ATIP-0022@2.0]
conformance: spec/coverage.json
implemented-in: [packages/atip, crates/atip]
x-level: L0
revisions:
  - {rev: "1.0", date: "2026-12-03", class: major, author: atip-COL, reviewer: Spec2Review, summary: "first numbered draft: how a failure travels as an RFC 9457 problem object that carries the envelope, moved from the HTTP binding without a change of rule"}
  - {rev: "2.0", date: "2026-12-05", class: major, author: atip-COL, reviewer: Spec2Review, decision: decisions/D65-four-level-rows.md, summary: "the server MUST serve the registry entry of a code at its `type` URL from L1; at L0 it SHOULD"}
  - {rev: "2.1", date: "2026-12-11", class: minor, author: atip-COL, reviewer: Issue167Review, summary: "2.1 says why an unknown CODE is 422 and not 404 (the route is the schema call); the title row asks for a meaning of one short sentence"}
  - {rev: "2.2", date: "2026-12-23", class: minor, author: atip-COL, reviewer: CloseReview, status: candidate, summary: "candidate: every MUST names its check in `spec/coverage.json`, or the reason why no program can judge it"}
---

# ATIP-0015: HTTP problem details

This specification defines, in the `atip/2` contract, how a failure travels over HTTP as an RFC 9457 problem object that carries the failure envelope, and the URI its `type` names.

The key words MUST, MUST NOT, REQUIRED, SHOULD, SHOULD NOT, RECOMMENDED, MAY and OPTIONAL are to be read as in BCP 14 (RFC 2119, RFC 8174) when, and only when, they appear in all capitals.

## 1. Failure body (`application/problem+json`, RFC 9457) (Table T4)

1.1. **Failure body (`application/problem+json`, RFC 9457).** Every 4xx or 5xx response handled by the tool has
`Content-Type: application/problem+json` and a body consisting of one compact UTF-8 JSON object that combines the four
standard RFC 9457 problem details members with the entire `atip/2` failure envelope (`ok`, `error`, optional partial
`data`, `meta`) at the top level:

```json
{
  "type": "/v1/schema/errors/MEMBER_NOT_FOUND",
  "title": "No member has this identifier",
  "status": 404,
  "detail": "no member has id 41",
  "ok": false,
  "error": {
    "code": "MEMBER_NOT_FOUND",
    "reason": "NEVER_EXISTED",
    "message": "no member has id 41",
    "retryable": false,
    "refused": true,
    "field": "/id",
    "hint": {
      "text": "list the members",
      "operation": "members.list",
      "arguments": {}
    }
  },
  "meta": {
    "operation": "members.get",
    "contract": "atip/2",
    "contractVersion": "2.0",
    "schemaVersion": "1.0",
    "tool": "acme",
    "toolVersion": "1.0.0"
  }
}
```

| Member | Value | Rule |
|---|---|---|
| `type` | `"{base}/{surface}/schema/errors/<error.code>"` | Relative URI path to the code's registry entry on this deployment (`GET /{surface}/schema/errors/<CODE>`, 2.1). |
| `title` | The code's registered `meaning` from the error registry | Constant across occurrences of `<error.code>` (RFC 9457 §3.1.3). Because it is the title, a `meaning` SHOULD be one short sentence (at most 120 characters); the longer account goes in `fix`. |
| `status` | The HTTP status code integer (`400`, `404`, `422`, …) | MUST equal the HTTP response status code (RFC 9457 §3.1.2). |
| `detail` | `error.message` | Equal to `error.message` (RFC 9457 §3.1.4). |
| `instance` | OPTIONAL URI reference identifying this occurrence | Omitted unless the deployment assigns one (RFC 9457 §3.1.5). |
| `ok`, `error`, `data` (optional), `meta` | The exact `atip/2` failure envelope members (ATIP-0001, ATIP-0002) | RFC 9457 §3.2 extension members. Stripping `type`, `title`, `status`, `detail` and `instance` yields the exact `schema/envelope.schema.json` failure envelope for parity checks (ATIP-0025 1.1). |

## 2. Error registry entry URIs (`GET {base}/{surface}/schema/errors/{CODE}`)

2.1. **Error registry entry URIs (`GET {base}/{surface}/schema/errors/{CODE}`).** Because every RFC 9457 problem body
sets `type` to `"{base}/{surface}/schema/errors/<CODE>"` (1.1), at L1 the server MUST serve
`GET {base}/{surface}/schema/errors/{CODE}` (and `HEAD`), returning the exact same response envelope as `QUERY
{base}/{surface}/schema` with `{"error": "<CODE>"}` (`200 OK` with `data.kind: "error"`, or `422 Unprocessable Content`
with `INPUT_INVALID` and `field: "/error"` when `<CODE>` is not in the error registry), with the caching headers of ATIP-0016 1; at L0 it SHOULD.
The route is another spelling of that `schema` call, so an unknown `<CODE>` gets the call's answer: a value of the
argument `error` outside the registry is refused with `INPUT_INVALID` (ATIP-0022 1.3, reason `INVALID_VALUE`,
ATIP-0002 4.3), which is `422` (ATIP-0014 3). A `404` here would give the two spellings of one request two answers, and
`404` with `NOT_FOUND` keeps meaning a missing route or a missing item named by `id`.
