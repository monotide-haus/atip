---
id: ATIP-0054
title: MCP progress notifications
status: candidate
requirement: optional
binds: [tool]
wire: atip/2
depends: [ATIP-0045@1.3, ATIP-0055@1.1]
conformance: spec/coverage.json
implemented-in: [packages/atip, crates/atip]
x-level: L2
revisions:
  - {rev: "1.0", date: "2026-12-03", class: major, author: atip-COL, reviewer: Spec2Review, summary: "first numbered draft: how a stream is returned over MCP and how its events, and the wait of a monitor, are reported through `notifications/progress`, moved from the MCP binding without a change of rule"}
  - {rev: "1.1", date: "2026-12-23", class: minor, author: atip-COL, reviewer: CloseReview, status: candidate, summary: "candidate: every MUST names its check in `spec/coverage.json`, or the reason why no program can judge it"}
---

# ATIP-0054: MCP progress notifications

This specification defines, in the `atip/2` contract, how a stream operation is answered over MCP and how the events of a stream, and the wait of a monitor, are reported through `notifications/progress`.

The key words MUST, MUST NOT, REQUIRED, SHOULD, SHOULD NOT, RECOMMENDED, MAY and OPTIONAL are to be read as in BCP 14 (RFC 2119, RFC 8174) when, and only when, they appear in all capitals.

## 1. Streams and progress notifications

1.1. **Result envelope (Table T8).** MCP `tools/call` has no streaming result frame of its own. When a caller invokes an
operation with a `stream` output (ATIP-0045 1) over MCP, the `tools/call` response is returned when the stream
finishes and carries the `end` item's `result` envelope in `structuredContent` and `content[0].text`, with `isError`
set from `result.ok` (`false` when `result.ok` is `true`, `true` when `result.ok` is `false`). If the operation refuses
before the stream starts (`error.refused: true`), `tools/call` returns that failure envelope immediately with
`isError: true`.

1.2. **Progress notifications (`notifications/progress`, Table T8).** When the caller supplies
`params._meta.progressToken` on a `tools/call` to a stream operation, the server MUST emit one JSON-RPC
`notifications/progress` notification for each stream `event` item in order before sending the final `tools/call`
response:

- `params.progressToken`: the caller's `progressToken`;
- `params.progress`: the 1-based event count (`1`, `2`, …), strictly increasing;
- `params.message`: the `event` item's `data` serialised as compact UTF-8 JSON.

When `params._meta.progressToken` is absent, the server emits no `notifications/progress` notifications and returns the
`end` item's `result` envelope when the stream completes.

## 2. Progress while a monitor waits

2.1. The wait of a monitor operation is defined in `ATIP-0055` 1.1. While waiting, if the caller passed `params._meta.progressToken`, the server MAY emit `notifications/progress` notifications with that token and non-decreasing `progress`.
