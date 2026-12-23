---
id: ATIP-0050
title: HTTP streams
status: candidate
requirement: optional
binds: [tool]
wire: atip/2
depends: [ATIP-0045@1.3, ATIP-0015@2.2]
conformance: spec/coverage.json
implemented-in: [packages/atip, crates/atip]
x-level: L2
revisions:
  - {rev: "1.0", date: "2026-12-03", class: major, author: atip-COL, reviewer: Spec2Review, summary: "first numbered draft: how stream items travel as Server-Sent Events, moved from the HTTP binding without a change of rule"}
  - {rev: "1.1", date: "2026-12-17", class: minor, author: atip-COL, reviewer: PendingReview, summary: "emit SSE `id:` when `event.id` is set and define `Last-Event-ID` resumption with `CURSOR_INVALID` pre-stream refusal"}
  - {rev: "2.0", date: "2026-12-23", class: major, author: atip-COL, reviewer: CoverageReview, summary: "1.1: resumption by the `Last-Event-ID` header is withdrawn; an operation resumes with `cursor` (ATIP-0045 1.4)"}
  - {rev: "2.1", date: "2026-12-23", class: minor, author: atip-COL, reviewer: CloseReview, status: candidate, summary: "candidate: every MUST names its check in `spec/coverage.json`, or the reason why no program can judge it"}
---

# ATIP-0050: HTTP streams

This specification defines, in the `atip/2` contract, how the items of a stream travel as Server-Sent Events and how an HTTP request for a stream is refused before it starts.

The key words MUST, MUST NOT, REQUIRED, SHOULD, SHOULD NOT, RECOMMENDED, MAY and OPTIONAL are to be read as in BCP 14 (RFC 2119, RFC 8174) when, and only when, they appear in all capitals.

## 1. Streams over Server-Sent Events

1.1. **SSE framing (Table T8).** When a request invokes an operation with a `stream` output and preconditions pass, the
server responds with HTTP `200 OK`, `Content-Type: text/event-stream` (WHATWG HTML Server-Sent Events), and
`Cache-Control: no-store`. Each stream item (`schema/stream-line.schema.json`, ATIP-0045 1.1) is sent as one SSE
event:

- `id: <item.id>` when `<type>` is `event` and `item.id` is present (WHATWG HTML Server-Sent Events);
- `event: <type>` where `<type>` is `start`, `event` or `end`;
- `data: <compact UTF-8 JSON of the stream item>` (the full `{type, ...}` object on a single `data:` line);
- terminated by a blank line (`\n\n`).

No SSE `retry:` field is used. A stream that disconnects before the `end` event is a cut stream (ATIP-0045 1.2), and a
caller resumes it, where the operation can, with `cursor` (ATIP-0045 1.4).

1.2. **Outcome and pre-stream refusal.** Once the HTTP `200 OK` header and `start` event are sent, the HTTP status code
is already fixed at `200`; the operation's final outcome (`ok: true` or `ok: false`) is carried by the `result` envelope
inside the `end` event. If the operation refuses before the stream begins (`error.refused: true`), the server MUST NOT
open an SSE stream: it returns a normal `Content-Type: application/problem+json` failure response with the HTTP status
code from ATIP-0014 Table T3 (ATIP-0014 3).
