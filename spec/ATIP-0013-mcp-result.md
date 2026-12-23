---
id: ATIP-0013
title: MCP result
status: candidate
requirement: mandatory
binds: [tool, caller]
wire: atip/2
depends: [ATIP-0012@2.1, ATIP-0002@4.1]
conformance: spec/coverage.json
implemented-in: [packages/atip, crates/atip]
x-level: L0
revisions:
  - {rev: "1.0", date: "2026-12-03", class: major, author: atip-COL, reviewer: Spec2Review, summary: "first numbered draft: how a `tools/call` result carries the envelope and signals the outcome in `isError`, moved from the MCP binding without a change of rule"}
  - {rev: "2.0", date: "2026-12-05", class: major, author: atip-COL, reviewer: Spec2Review, decision: decisions/D65-four-level-rows.md, summary: "the result of `tools/call` is mapped for any tool, not only an umbrella tool; the error for a tool name that is none of the three umbrella tools says \"At L1\""}
  - {rev: "2.1", date: "2026-12-23", class: minor, author: atip-COL, reviewer: CloseReview, status: candidate, summary: "candidate: every MUST names its check in `spec/coverage.json`, or the reason why no program can judge it"}
---

# ATIP-0013: MCP result

This specification defines, in the `atip/2` contract, how a `tools/call` result carries the response envelope and signals the outcome in `isError`.

The key words MUST, MUST NOT, REQUIRED, SHOULD, SHOULD NOT, RECOMMENDED, MAY and OPTIONAL are to be read as in BCP 14 (RFC 2119, RFC 8174) when, and only when, they appear in all capitals.

## 1. Structured mode tool result (Table T4)

1.1. Every `tools/call` response of a tool (other than a `CreateTaskResult` when an `async` operation accepts work
for a task-capable client, ATIP-0055 2) returns a JSON-RPC `result` object carrying the entire ATIP response envelope
(`schema/envelope.schema.json`, ATIP-0001 1) in two places simultaneously:

1. `result.structuredContent`: the ATIP response envelope as a parsed JSON object (`{ok, data|error, meta}`).
2. `result.content`: an array containing a single text content block
   `[{"type": "text", "text": "<compact UTF-8 JSON of the exact same envelope>"}]`, so that MCP hosts that forward only
   `content` text blocks to the model deliver the full envelope unchanged.

1.2. Every result of `tools/call` (except a `CreateTaskResult`, which has `resultType: "task"`, ATIP-0055 2), `tools/list`,
`server/discover`, `skills/list`, `skills/get`, `resources/list`, `resources/templates/list`, `resources/read`,
`tasks/get`, `tasks/update` and `tasks/cancel` carries `resultType: "complete"`, which MCP `2026-07-28` requires; no result of the MCP binding ever has `resultType: "input_required"` (ATIP-0039 2.4). `atip/2` defines no member of `result._meta`.
MCP recommends `_meta["io.modelcontextprotocol/serverInfo"]` (the server's name and version) on every result; it is
allowed and carries no `atip/2` meaning.

## 2. Preview, commit, paging, field selection and queries (Tables T5, T6)

- **Preview and commit (Table T5, ATIP-0041 1)**: Calling the `destructive` MCP tool without `"commit": true`
  in the input document computes the preview plan, changes nothing, and returns a tool result (`isError: false`,
  `resultType: "complete"`) whose envelope carries `data.planDigest`, `data.effects`, `data.committed: false`, and the
  commit step in `meta.next[0]`. Calling the tool with `"commit": true` and `"planDigest": "…"` in the input document
  commits the plan (`isError: false`, `data.committed: true`) or, if the digest no longer matches, returns a tool result
  with `isError: true` and a failure envelope carrying `PLAN_STALE`. (An MCP host may still ask its human user for
  approval before invoking a tool marked with `annotations.destructiveHint: true`, which is every call of `destructive`,
  the preview included.)
- **Paging, field selection and queries (Table T6; ATIP-0028 1, ATIP-0030 1.1, ATIP-0031 1.1 and ATIP-0032 1.1)**: `"limit"`, `"cursor"`, `"all"`, `"fields"`
  (`["a", "b.c"]`), `"where"`, `"sort"` and `"include"` are members of the input document `params.arguments.arguments`.
  On a `list` operation, `data` is `{"items": [...]}` and the envelope in `structuredContent` carries `meta.page`,
  `meta.fields` and the next-page step in `meta.next`. MCP's own top-level `result.nextCursor` belongs exclusively to
  MCP list methods (`tools/list`, `resources/list`, `skills/list`) and is never set on a `tools/call` result. A bad
  cursor (`CURSOR_INVALID`, `field` `"/cursor"`) returns a tool result with `isError: true`.

## 3. Outcome mapping (Table T3)

3.1. For every call of a tool, the outcome is returned as a JSON-RPC `result` (never a JSON-RPC protocol `error`)
so that the model receives the structured ATIP failure envelope and can self-correct using `error.code`, `error.field`,
`error.expected`, `error.hint` and `meta.next`:

| Outcome, condition or core code | `ok` | `error.refused` | MCP response |
|---|---|---|---|
| Success (`ok: true`, including preview, dry run, and monitor without `wait`) | `true` | — | JSON-RPC `result` (`resultType: "complete"`) with `isError: false` (or `isError` omitted), `structuredContent` and `content[0].text` holding the success envelope |
| Accepted async start (`ok: true`, `async` operation, ATIP-0055 1 and 2) | `true` | — | When client declared `io.modelcontextprotocol/tasks`: `CreateTaskResult` (`resultType: "task"`, ATIP-0055 2); otherwise: JSON-RPC `result` (`resultType: "complete"`) with `isError: false` and the accepted envelope |
| Any failure of a call of a tool (`INVALID`, `REQUIRED`, `NOT_FOUND`, `EXISTS`, `CONFLICT`, `STALE`, `EXPIRED`, `DENIED`, `UNSUPPORTED`, `TOO_LARGE`, `LIMITED`, `CORRUPT`, `UNAVAILABLE`, `FAILED`, `INCOMPLETE`, `TIMEOUT`, `INTERNAL`, `UNVERIFIABLE`, `INPUT_TOO_LARGE`, `PLAN_STALE`, `CURSOR_INVALID`, `IDEMPOTENCY_KEY_CONFLICT`) | `false` | `true` or `false` (per condition) | JSON-RPC `result` (`resultType: "complete"`) with `isError: true`, `structuredContent` and `content[0].text` holding the failure envelope |
| `AUTHENTICATION_REQUIRED` | `false` | `true` | Over stdio (or when handled inside `tools/call`): JSON-RPC `result` with `isError: true` and the failure envelope; over HTTP transport: as MCP HTTP authorization specifies (HTTP 401 with `WWW-Authenticate` and the failure envelope) |
| At L1: a wrong tool (`WRONG_TOOL`) or an unknown or missing operation, which refuse as any failure of a call | `false` | `true` or `false` (per condition) | JSON-RPC `result` (`resultType: "complete"`) with `isError: true`, `structuredContent` and `content[0].text` holding the failure envelope |
| At L1: `params.name` is none of the three tool names (ATIP-0040 1.2) | `false` | `true` | JSON-RPC `error` with `code: -32602` (`Invalid params`) and `error.data` set to the ATIP failure envelope (`OPERATION_NOT_FOUND`) |

3.2. `isError` is `true` if and only if `ok` is `false` (the `verdict` registry member does not change `isError`). Because
`isError: true` is set for both refusals (`error.refused: true`) and failures after work started
(`error.refused: false`), an MCP caller inspects `structuredContent.error.refused` to know whether state may have
changed.
