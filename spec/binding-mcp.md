# ATIP 2: MCP Binding (`atip/2`)

Status: divided into the numbered specifications (`spec/INDEX.md`), each of which states its own status. Binding for the Model Context Protocol (MCP) transport of
`spec/core.md`.

Contents: 1 Scope, MCP revision and mapping summary · 2 Umbrella tools and request framing · 3 Response framing, step
rendering and exchanges · 4 Outcome, `isError` and framing failures · 5 Discovery, `tools/list`, annotations
and the Skills extension · 6 Streams and progress notifications · 7 Accepted work, the Tasks extension and monitors ·
8 Conformance and checker verification.

---

## 1. Scope, MCP revision and mapping summary

1.1. **Purpose.** This document specifies how an `atip/2` tool exposes operations as a Model Context Protocol (MCP)
server (`mcp` binding): how the catalog's operations are served through three umbrella MCP tools by effect (`read`,
`write`, `destructive`), how `tools/call` carries the `{collection}.{verb}` operation id and the input document and
returns the response envelope in `structuredContent` and `content`, how outcomes map to `isError` and JSON-RPC errors,
what `tools/list` and its annotations are, how guides are served both through `skills.list` / `skills.get` and
through the MCP Skills extension (`io.modelcontextprotocol/skills`), how streams and monitor waits emit
`notifications/progress`, and how accepted work uses the MCP Tasks extension (`io.modelcontextprotocol/tasks`) when the
client declares it and the monitor operation otherwise. In this document, **MCP tool** always denotes the MCP protocol
entry in `tools/list` and `tools/call`, whereas **ATIP tool** (or **the server**) denotes the service claiming `atip/2`
conformance.

1.2. Moved to `ATIP-0012` 1.1.

1.3. **Summary of MCP mappings.**

| Aspect | Core (`spec/core.md`) | MCP binding | Section |
|---|---|---|---|
| Operation `members.tag` (or root `schema`) | Operation id `[collection "."] verb` | The `operation` member of a call of the MCP tool `write` (the tool of its effect) | ATIP-0040 1 |
| Collection without verb, unknown operation or wrong effect | `OPERATION_REQUIRED`, `OPERATION_NOT_FOUND`; `INPUT_INVALID` | An ordinary failure result with `isError: true`; the wrong effect is `INPUT_INVALID`, reason `WRONG_TOOL` | ATIP-0039 1.1, ATIP-0040 1.4, ATIP-0013 3 |
| Unknown MCP tool name | `OPERATION_NOT_FOUND` | JSON-RPC error `-32602`, `error.data` set to the ATIP failure envelope | ATIP-0039 1.1, ATIP-0013 3 |
| Input document (including `id`, `parent`, query and control arguments) | One JSON object | `params.arguments.arguments` of `tools/call`, beside `params.arguments.operation` | ATIP-0039 2 |
| Envelope | `{ok, data\|error, meta}` | `result.structuredContent` (the envelope object) and `result.content[0]` (`{type: "text", text: "<compact JSON of the envelope>"}`) | ATIP-0013 1 |
| Outcome | `ok: true`; `ok: false` | `tools/call` result with `isError: false` (or omitted); `tools/call` result with `isError: true` | ATIP-0013 3 |
| Stream | `start`, `event`, `end` items | `tools/call` result is the `end` item's `result` envelope; when `progressToken` was given, one `notifications/progress` per `event` item | ATIP-0054 1 |
| Accepted work | `async: {monitor}`, `meta.work: {id, state, createdAt, updatedAt}` | When client declares `io.modelcontextprotocol/tasks`: `CreateTaskResult` (`resultType: "task"`) followed by `tasks/get`; otherwise: accepted envelope followed by monitor through `read` | ATIP-0055 1 and 2 |
| Step `{operation, arguments}` | Transport-free step in `meta.next` | `tools/call` with `name` the effect of the target operation and `arguments: {operation, arguments}` | ATIP-0040 2 |
| Discovery and guides | `schema`, `skills.list`, `skills.get` | `read` with `{operation: "schema"}` (and `skills.list` / `skills.get` at L2), `tools/list`, the first line of `instructions` in `server/discover`, and at L2 the derived Skills extension (`skills/list`, `skills/get`, `resources/list`, `resources/read`) | ATIP-0040 1.1, 3.1 and 4, ATIP-0022 1.1, ATIP-0025 2.1, ATIP-0046 1, ATIP-0053 1 |
| Protocol version | — | `io.modelcontextprotocol/protocolVersion` `2026-07-28` in the `_meta` of every request; another version is JSON-RPC error `-32022` | ATIP-0012 2 |

## 2. Umbrella tools and request framing

### 2.1. Three tools by effect

2.1.1. Moved to `ATIP-0040` 1.1.

2.1.2. Moved to `ATIP-0039` 1.1, but for steps 1 and 4, which are in `ATIP-0040` 1.2 and 1.3.

2.1.3. Moved to `ATIP-0040` 1.4.

2.1.4. Moved to `ATIP-0040` 1.6.

### 2.2. `tools/call` request parts

2.2.1. Moved to `ATIP-0039` 2.1.

2.2.2. Moved to `ATIP-0039` 2.2.

2.2.3. Moved to `ATIP-0039` 2.3.

2.2.4. Moved to `ATIP-0039` 2.4.

### 2.3. Protocol fields of every request

Moved to `ATIP-0012` 2.

## 3. Response framing, step rendering and exchanges

### 3.1. Structured mode tool result

Moved to `ATIP-0013` 1.

### 3.2. Preview, commit, paging, field selection and queries

Moved to `ATIP-0013` 2.

### 3.3. Rendering a step `{operation, arguments}` to an MCP call

Moved to `ATIP-0040` 2.

## 4. Outcome, `isError` and framing failures

### 4.1. Outcome mapping

Moved to `ATIP-0013` 3.

### 4.2. Framing failures

The rows for the JSON-RPC errors of a malformed request (`-32700`, `-32600`, `-32602` for missing protocol fields, `-32022`, `-32601`, `-32603`) moved to `ATIP-0012` 2.4, the five rows that answer a `tools/call` (`params.name`, `params.arguments.operation`, `input.maxBytes`, `params.arguments.arguments` that is not an object, the input document that fails) to `ATIP-0039` 3, the row for `-32021` and the part for the task methods of the last row to `ATIP-0055` 4, and the part for the skill URIs of the last row, which was one row for the task methods and for the skill URIs, to `ATIP-0053` 3.

## 5. Discovery, `tools/list`, annotations and the Skills extension

### 5.1. Authoritative discovery (`read` with `schema`, `skills.list` and `skills.get`)

5.1.1. Moved to `ATIP-0040` 1.1, `ATIP-0022` 1.1 and `ATIP-0025` 2.1.

5.1.3. Moved to `ATIP-0040` 3.1.

5.1.4. **`server/discover`.** Moved to `ATIP-0012` 3.1, but for the capabilities at L2, which are in `ATIP-0053` 2.1 for the Skills extension and in `ATIP-0055` 3.1 for the Tasks extension.

### 5.2. `tools/list` and tool annotations

5.2.1. Moved to `ATIP-0040` 4.1.

5.2.2. Moved to `ATIP-0040` 4.2.

### 5.3. Guides through the MCP Skills extension (`io.modelcontextprotocol/skills`)

Moved to `ATIP-0053` 1.

## 6. Streams and progress notifications

6.1. Moved to `ATIP-0054` 1.1.

6.2. Moved to `ATIP-0054` 1.2.

## 7. Accepted work, the Tasks extension and monitors

### 7.1. Starting and monitoring accepted work without the Tasks extension (ATIP-0055 Table T7)

Moved to `ATIP-0055` 1.1, but for the progress sentence, which is in `ATIP-0054` 2.1.

### 7.2. The MCP Tasks extension (`io.modelcontextprotocol/tasks`)

7.2.1. Moved to `ATIP-0055` 2.1.

7.2.2. Moved to `ATIP-0055` 2.2.

7.2.3. Moved to `ATIP-0055` 2.3.

7.2.4. Moved to `ATIP-0055` 2.4.

## 8. Conformance and checker verification

8.1. Moved to `ATIP-0009` 2.3.

8.2. **What the checker verifies on MCP** (informative; see `approaches/checker.md`). When invoked with
`atip check --bin <BINARY> --binding mcp`, the checker starts the MCP server using the fixture's `serve` entry, runs the
core checks (`spec/core.md` 3.6) through the MCP driver (rendering steps by ATIP-0040 2), and additionally verifies:

- equality of `tools/list` with the list of ATIP-0040 4: the entries of the effects that have an operation, in the order `read`,
  `write`, `destructive`, with their `description`, `inputSchema` (including `"x-mcp-header": "Operation"`), the minimal
  `outputSchema`, and ATIP-0040 Table T3b `annotations`, with no `openWorldHint`, `title` or `execution`, and each `operation`
  an `enum` of exactly the operation ids of that effect in the order of the catalog's `tree.operations`, nothing left out (ATIP-0022 3.1);
- the `server/discover` result of ATIP-0012 3.1, ATIP-0053 2.1 and ATIP-0055 3.1 (including `resources` and `io.modelcontextprotocol/skills` at L2, and
  `io.modelcontextprotocol/tasks` when an `async` operation exists), and the first-line pointer to `read` with
  `{"operation":"schema"}` (and `skills.list` / `skills.get` at L2) in its `instructions` (ATIP-0040 3.1);
- `-32022` with `{supported, requested}` for a request of another revision, and `-32602` (never a result) for an
  `initialize` request or a request missing required `_meta` fields (ATIP-0012 2);
- `resultType: "complete"` on every non-task result, and the caching hints of `tools/list`, `server/discover`,
  `skills/list` and `resources/list` (ATIP-0013 1, ATIP-0040 4.1, ATIP-0053 1);
- that each operation of the catalog runs through the tool of its effect and is refused with `WRONG_TOOL` through the
  other two (ATIP-0040 1.4);
- `structuredContent` equal to the ATIP envelope and `content` holding a single text block with the exact same JSON on
  every `tools/call` `CallToolResult` (ATIP-0013 1);
- `isError` false (or omitted) when `ok` is `true`, and `isError: true` when `ok` is `false` (ATIP-0013 3);
- JSON-RPC error `-32602` with the ATIP failure envelope (`OPERATION_NOT_FOUND`) in `error.data` when `tools/call`
  names an unknown MCP tool, and an ordinary failure result for an unknown operation or a collection without a verb
  (ATIP-0039 1.1, 3);
- at L2 for an `async` operation: when the driver declares `io.modelcontextprotocol/tasks`, `CreateTaskResult`
  (`resultType: "task"`) on accepted start, plain `CallToolResult` on pre-start refusal or preview/dry-run, `tasks/get`
  driving to `"completed"` (with `isError: false` on `"done"` and `isError: true` on `"failed"`) and `"cancelled"`,
  `-32602` on unknown `taskId`, and `-32021` when task methods are called without declaring the extension; and when the
  driver does not declare the extension, the accepted envelope and monitor operation through `read` (ATIP-0055 1.1, 2);
- at L2 for guides: equality of the derived Skills extension (`skills/list`, `skills/get`, `resources/list`,
  `resources/templates/list`, `resources/read`, static SHA-256 `digest` and `size`, and `SKILL.md` frontmatter and body)
  with `skills.list` and `skills.get` through `read` (ATIP-0053 1);
- `notifications/progress` emitted only when `progressToken` was sent, with strictly increasing `progress` on stream
  operations and compact JSON event data in `message` (ATIP-0054 1.2);
- absence of `resultType: "input_required"` and server-initiated requests during any call (ATIP-0039 2.4);
- when checked together with the CLI or HTTP binding of the same tool (`--binding cli,mcp`), the parity of
  ATIP-0025 1.1: equal operation documents for every operation reachable on both once the removals of
  ATIP-0025 2.1 are made, and the same envelope to the same request apart from the values that differ between
  two runs.
