---
id: ATIP-0055
title: MCP Tasks extension
status: candidate
requirement: optional
binds: [tool, host]
wire: atip/2
depends: [ATIP-0040@4.0, ATIP-0044@1.1]
conformance: spec/coverage.json
implemented-in: [packages/atip, crates/atip]
x-level: L2
revisions:
  - {rev: "1.0", date: "2026-12-03", class: major, author: atip-COL, reviewer: Spec2Review, summary: "first numbered draft: how accepted work is served as an MCP task when the client declares the Tasks extension, and through the monitor when it does not, moved from the MCP binding without a change of rule"}
  - {rev: "1.1", date: "2026-12-23", class: minor, author: atip-COL, reviewer: CloseReview, status: candidate, summary: "candidate: every MUST names its check in `spec/coverage.json`, or the reason why no program can judge it"}
---

# ATIP-0055: MCP Tasks extension

This specification defines, in the `atip/2` contract, how accepted work is served over MCP: as a task of the Tasks extension (`io.modelcontextprotocol/tasks`) when the client declares it, through the monitor operation otherwise, what `server/discover` declares for the extension, and how the task methods are refused.

The key words MUST, MUST NOT, REQUIRED, SHOULD, SHOULD NOT, RECOMMENDED, MAY and OPTIONAL are to be read as in BCP 14 (RFC 2119, RFC 8174) when, and only when, they appear in all capitals.

## 1. Starting and monitoring accepted work without the Tasks extension (Table T7)

1.1. When a client invokes an operation that declares `async: {monitor: "<operation_id>"}` (ATIP-0044 1.1) and the
request's `params._meta["io.modelcontextprotocol/clientCapabilities"].extensions` does **not** declare
`"io.modelcontextprotocol/tasks"`:

- The start call returns a normal tool result (`resultType: "complete"`, `isError: false`) whose envelope in
  `structuredContent` and `content[0].text` carries `ok: true`,
  `meta.work: {id, state: "working", createdAt, updatedAt}`, and `meta.next[0]` pointing to the monitor operation with
  `"wait": true`.
- Calling the monitor operation through `read` without `"wait": true` returns `isError: false` in every work state
  (`working`, `done`, `failed`, `cancelled`), reporting the state in `meta.work.state`.
- Calling the monitor operation through `read` with `"wait": true` (and optional `"timeout": "<DURATION>"`) holds the
  call until the work reaches a terminal state or `timeout` elapses. The progress notifications of this wait are in `ATIP-0054` 2.1. When the wait finishes:
  - if `state` is `"done"`, it returns `isError: false` with the work's report in `data`;
  - if `state` is `"failed"` or `"cancelled"`, it returns `isError: true` with the tool's `<SUBJECT>_FAILED` or
    `<SUBJECT>_INCOMPLETE` code (`refused: false`);
  - if time ran out while still `"working"`, it returns `isError: true` with the tool's `<SUBJECT>_TIMEOUT` code
    (`refused: false`, `retryable: true`, `meta.work.state: "working"`, and `meta.next[0]` repeating the wait step).
- An unknown work id on the monitor operation returns `isError: true` with the tool's `<SUBJECT>_NOT_FOUND` code
  (`refused: true`).

## 2. The MCP Tasks extension (`io.modelcontextprotocol/tasks`)

2.1. **Negotiation and when a task is returned.** At L2, a server whose catalog includes at least one operation with
`async` MUST advertise `"io.modelcontextprotocol/tasks": {}` under `capabilities.extensions` in `server/discover`
(3.1), and MUST issue unguessable `meta.work.id` identifiers with high entropy. Because the Tasks extension forbids
returning a task to a client that did not declare the extension on that request, the response to a `tools/call` on an
`async` operation depends on `params._meta["io.modelcontextprotocol/clientCapabilities"].extensions`:

| The `tools/call` request | Client declared `io.modelcontextprotocol/tasks` | Client did not declare `io.modelcontextprotocol/tasks` |
|---|---|---|
| `async` operation that accepted the work | `CreateTaskResult` (`resultType: "task"`, 2.2), sent only after the task is durably created so `tasks/get` resolves immediately | Ordinary `CallToolResult` (`resultType: "complete"`, `isError: false`) with the accepted envelope (1.1) |
| `async` operation that refused or failed before accepting work (input error, auth, conflict, `LIMITED`, etc.) | Ordinary `CallToolResult` (`resultType: "complete"`, `isError: true`) with the failure envelope (no task exists) | Ordinary `CallToolResult` (`resultType: "complete"`, `isError: true`) with the failure envelope |
| Preview (`commit` absent) or `dryRun: true` of an `async` operation | Ordinary `CallToolResult` (`resultType: "complete"`, `isError: false`) with the preview or dry-run envelope | Ordinary `CallToolResult` (`resultType: "complete"`, `isError: false`) with the preview or dry-run envelope |
| Any non-`async` operation, including calling the monitor operation directly through `read` | Ordinary `CallToolResult` (`resultType: "complete"`) | Ordinary `CallToolResult` (`resultType: "complete"`) |

Because every `async` operation can also be followed through its monitor operation (1.1), a server never refuses a
`tools/call` with `-32021`.

2.2. **Task object representation.** A `CreateTaskResult` (on `tools/call`) and a `GetTaskResult` (on `tasks/get`)
carry these members derived from `meta.work` (ATIP-0044 1.1, 1.2):

| Task member | Value | Source |
|---|---|---|
| `resultType` | `"task"` on `CreateTaskResult`; `"complete"` on `tasks/get`, `tasks/update` and `tasks/cancel` | Tasks extension |
| `taskId` | `meta.work.id` | `meta.work.id` (scoped to the authenticated caller, ATIP-0007 2.1). A `taskId` names no operation, so a tool whose catalog names more than one monitor MUST issue work ids that are unique across them; the server finds the work by its id among the monitors |
| `status` | `"working"`, `"completed"` or `"cancelled"` (`"failed"` only if an unhandled crash prevents building an envelope) | Mapped from `meta.work.state` by 2.3 |
| `createdAt` | `meta.work.createdAt` (RFC 3339 / ISO 8601) | `meta.work.createdAt` |
| `lastUpdatedAt` | `meta.work.updatedAt` (RFC 3339 / ISO 8601) | `meta.work.updatedAt` |
| `ttlMs` | Integer retention duration in milliseconds from creation, or `null` | Deployment setting |
| `pollIntervalMs` | OPTIONAL positive integer polling interval in milliseconds | Deployment setting (omitted if unset) |
| `statusMessage` | Omitted | — |
| `result` | Present if and only if `status` is `"completed"` | The `CallToolResult` of the monitor operation (2.3) |
| `error` | Present if and only if `status` is `"failed"` | JSON-RPC error `-32603` |

2.3. **Mapping `meta.work.state` to task `status` and `result`.**

| `meta.work.state` | Task `status` | `result` / `error` on the task object |
|---|---|---|
| `"working"` | `"working"` | Neither `result` nor `error` |
| `"done"` | `"completed"` | `result`: the monitor operation's `CallToolResult` (`content: [{type: "text", text: "<compact JSON>"}]`, `structuredContent`: the monitor's success envelope with `ok: true`, `meta.operation: "<monitor>"`, `meta.work.state: "done"`, `isError: false`) |
| `"failed"` | `"completed"` | `result`: the monitor operation's `CallToolResult` with `wait: true` (`content: [{type: "text", text: "<compact JSON>"}]`, `structuredContent`: the monitor's failure envelope with `ok: false`, the tool's `<SUBJECT>_FAILED` code, `meta.operation: "<monitor>"`, `meta.work.state: "failed"`, `isError: true`). The Tasks extension reserves `status: "failed"` for JSON-RPC protocol errors, never for tool results with `isError: true`. |
| `"cancelled"` | `"cancelled"` | Neither `result` nor `error` |
| Unhandled crash where no envelope can be built | `"failed"` | `error`: JSON-RPC error `-32603` |

A task's `status` is never `"input_required"` (ATIP-0039 2.4). Progress notifications (`notifications/progress`) are not sent
on tasks.

The nested `result` has the members of the monitor operation's `CallToolResult` (`content`, `structuredContent`,
`isError`) and no `resultType`: `resultType` is a member of the `tasks/get` result itself, as in every example of the
Tasks extension, whose text does not say whether the nested object repeats it. A client ignores a `resultType` it finds
inside the nested `result`.

2.4. **Task methods (`tasks/get`, `tasks/update`, `tasks/cancel`, `subscriptions/listen`).**

- If the client did not declare `"io.modelcontextprotocol/tasks"` in `params._meta["io.modelcontextprotocol/clientCapabilities"].extensions`
  on the request, any call to `tasks/get`, `tasks/update`, `tasks/cancel` or `subscriptions/listen` (with `taskIds`) MUST
  be refused with the JSON-RPC error `-32021` and
  `error.data: {"requiredCapabilities": {"extensions": {"io.modelcontextprotocol/tasks": {}}}}`.
- **Finding the work.** A `taskId` is the work of the monitor whose answer carries `meta.work` with `meta.work.id`
  equal to it (ATIP-0044 1.2); no other answer of a monitor identifies a task. In particular, a refusal does not,
  whatever its code.
- If `params.taskId` on `tasks/get`, `tasks/update` or `tasks/cancel` is unknown, has lapsed, or belongs to another
  authenticated caller (ATIP-0007 2.1), the server MUST respond with the JSON-RPC error `-32602`
  (`Invalid params`). (On Streamable HTTP, clients mirror `taskId` in the `Mcp-Name` header for routing.) A monitor
  says that an id is not a work the caller may see with a refusal whose condition is `NOT_FOUND`, `EXPIRED` or
  `DENIED`, or `INVALID` with `field` `"/id"`; when every monitor answers so, the task is unknown. When a monitor
  answers without `meta.work` in any other way (`UNAVAILABLE`, `LIMITED`, `INTERNAL`), the server could not look: it
  MUST respond with the JSON-RPC error `-32603` (`Internal error`) and never report the task as unknown.
- For a valid `taskId` visible to the caller:
  - `tasks/get` returns the task object in its current status (2.2) with `resultType: "complete"`.
  - `tasks/update` ignores any `inputResponses` (since `input_required` is never entered) and returns the empty
    acknowledgement `{"resultType": "complete"}` without changing state.
  - `tasks/cancel` initiates cooperative cancellation when the tool supports cancelling that work and returns the empty
    acknowledgement `{"resultType": "complete"}`.
  - `subscriptions/listen` with `notifications.taskIds` (the filter field the Tasks extension adds to the
    subscription filter of MCP `2026-07-28`) is answered as MCP defines the subscription stream, with no task id
    subscribed, because the server emits no `notifications/tasks` push notifications in `2.0` (clients poll
    `tasks/get`). The first and only message before the response is the notification
    `notifications/subscriptions/acknowledged`, whose `params.notifications` is `{"taskIds": []}` and whose
    `params._meta` carries `io.modelcontextprotocol/subscriptionId`, the `id` of the request. The server then ends the
    subscription with the graceful closure: the JSON-RPC response to the request, whose result is
    `{"resultType": "complete", "_meta": {"io.modelcontextprotocol/subscriptionId": <id>}}`. The shapes are those of
    the MCP `2026-07-28` pages "Subscriptions" and the Tasks extension schema (`subscriptions/listen`,
    `notifications/subscriptions/acknowledged`, `TaskSubscriptionNotifications`). A task id the request names, known or
    not, is not an error: the acknowledgement lists none.

## 3. Capabilities declared by `server/discover`

This is the part for the Tasks extension of the last bullet of the list of `ATIP-0012` 3.1; the part for the Skills extension is in `ATIP-0053` 2.1.

3.1. At L2, `capabilities` also declares, when the catalog contains at least one `async` operation, `"io.modelcontextprotocol/tasks": {}` in `capabilities.extensions` (section 2).

## 4. Framing failures (Table T10)

These are the rows of the table of framing failures of the MCP binding that are for the task methods; the second of them is the part for the task methods of a row that was one row for the task methods and for the skill URIs, cut at its semicolon: the part for the skill URIs is in `ATIP-0053` 3. The other rows of that table are in `ATIP-0012` 2.4 and `ATIP-0039` 3.

| Situation | MCP response |
|---|---|
| A task method called by a client whose request capabilities do not declare `io.modelcontextprotocol/tasks` (2.4) | JSON-RPC `error` `-32021`, `error.data` `{"requiredCapabilities": {"extensions": {"io.modelcontextprotocol/tasks": {}}}}` |
| `tasks/get`, `tasks/update` or `tasks/cancel` with an unknown, expired or foreign `taskId` | JSON-RPC `error` `-32602` (`Invalid params`) |
