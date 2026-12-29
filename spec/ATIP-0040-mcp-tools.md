---
id: ATIP-0040
title: MCP tools
status: candidate
requirement: mandatory
binds: [tool, caller]
wire: atip/2
depends: [ATIP-0021@1.2, ATIP-0025@1.2, ATIP-0039@2.1]
registers: [reasons]
conformance: spec/coverage.json
implemented-in: [packages/atip, crates/atip]
x-level: L1
revisions:
  - {rev: "1.0", date: "2026-12-03", class: major, author: atip-COL, reviewer: Spec2Review, summary: "first numbered draft: how operations are represented as MCP tools: the tools, `tools/list`, annotations, the wrong-tool refusal, the `instructions` pointer, and how a caller renders a step into a call, moved from the MCP binding and the core without a change of rule"}
  - {rev: "2.0", date: "2026-12-05", class: major, author: atip-COL, reviewer: Pr86Review, summary: "the hint of `WRONG_TOOL` is the step of the operation without `arguments`: the arguments were not read and are not repeated (ATIP-0006 1.1)"}
  - {rev: "3.0", date: "2026-12-23", class: major, author: atip-COL, reviewer: ToolTextReview, summary: "4.1 item 2: a tool's `description` points at the `schema` entry of one operation, and at the whole listing only when no name of the `enum` fits (issue #230)"}
  - {rev: "3.1", date: "2026-12-23", class: minor, author: atip-COL, reviewer: CloseReview, status: candidate, summary: "candidate: every MUST names its check in `spec/coverage.json`, or the reason why no program can judge it"}
  - {rev: "4.0", date: "2026-12-26", class: major, author: atip-COL, reviewer: McpShortTreeReview, summary: "4.1: `tools/list` is derived from the operations the caller may see, not from the short `schema` answer of ATIP-0022 3.1; a tool's `description` says how to reach a collection's operations; 2: the `effect` of a step is read from the `enum`", migration: "A tool takes the new `description` text of 4.1 item 2 and derives `tools/list` from every operation the caller may see. A caller names the tool whose `enum` holds the operation of a step."}
  - {rev: "4.1", date: "2026-12-30", class: minor, author: atip-COL, reviewer: ToolLinesReview, status: candidate, summary: "4.1 item 2: a tool whose operations fit in 4000 characters MAY say in its `description` what each one does"}
---

# ATIP-0040: MCP tools

This specification defines, in the `atip/2` contract, how operations are represented as MCP tools: the tools, `tools/list`, annotations, the wrong-tool refusal, the `instructions` pointer, and how a caller renders a step into a call.

The key words MUST, MUST NOT, REQUIRED, SHOULD, SHOULD NOT, RECOMMENDED, MAY and OPTIONAL are to be read as in BCP 14 (RFC 2119, RFC 8174) when, and only when, they appear in all capitals.

## 1. Three tools by effect (Table T1)

1.1. The server exposes at most three MCP tools, `read`, `write` and `destructive`, whatever the catalog holds. Each
takes `{operation, arguments}`: `operation` is the operation id of ATIP-0018 1.1 (`[collection "."] verb`, the
same string the CLI and HTTP bindings use), and `arguments` is the operation's input document. A tool serves the
operations whose `effect` equals its name; every operation of the MCP catalog, `schema`, `skills.list` and `skills.get`
included (all three are `read`), is reachable through exactly one tool. A catalog of any size costs a host at most the
three tool entries, each naming its operations once in an `enum` (4.1). One MCP tool per operation and per-domain
wrappers are prohibited.

1.2. Step 1 of `ATIP-0039` 1.1: `params.name` is none of `read`, `write`, `destructive`: a JSON-RPC error of code `-32602` (`Invalid params`) whose
`error.data` is the ATIP failure envelope with `error.code: "OPERATION_NOT_FOUND"`, `error.refused: true` and
`error.expected` listing the three tool names. A collection name or an operation id given as the tool name is such a
name.

1.3. Step 4 of `ATIP-0039` 1.1: The operation's `effect` is not the tool's name: the refusal of 1.4.

1.4. **Wrong tool.** An operation called through the tool of another effect is refused before any other check with
`INPUT_INVALID`, reason `WRONG_TOOL`, `error.refused: true`, `field` `"/operation"`, and `meta.operation` the
operation. This pointer, and the pointers of ATIP-0039 1.1 step 2, point into the arguments of the tool call and not into the
operation's input document. `error.hint` is the step `{operation}` of the same operation, so that its rendering (section 2) goes through the tool of the
right effect, and `hint.text` names that tool. The arguments are not read before this refusal: the hint repeats none of
them, has no `missing`, and the caller supplies the arguments when it follows the step (ATIP-0006 1.1; ATIP-0021 2.1; 1.5).
Nothing is read or changed. `WRONG_TOOL` is a reason of the MCP binding only (ATIP-0002 4.3).

1.5. **Exception to `ATIP-0021` 2.1, last paragraph.** The one exception is the hint of `INPUT_INVALID` with reason `WRONG_TOOL` (1.4): the call was refused before its arguments were read, so the hint has no `arguments` and no `missing`, and the right tool
validates the arguments when the caller follows it.

1.6. The split keeps what a host needs to decide a call before it is made: it may allow `read` without asking and ask
its user per call of `destructive`.

## 2. Rendering a step `{operation, arguments}` to an MCP call (Table T9)

A caller renders a core step `{operation, arguments}` into an MCP `tools/call` request by setting:

- `params.name`: the `effect` of the target operation (`read`, `write` or `destructive`), which is the name of the tool
  whose `enum` names the operation (4.1);
- `params.arguments`: `{"operation": <operation>, "arguments": <arguments>}`, with `arguments` `{}` when the step has
  none.

The rendering of a `WRONG_TOOL` hint therefore goes through the right tool without a second lookup, with `arguments` `{}`.

## 3. The `instructions` pointer

3.1. **Server `instructions` pointer.** At L1, the first line of the `instructions` the server answers to
`server/discover` (ATIP-0012 3.1) MUST point at `read` with `{"operation":"schema"}` (and at L2 MUST also name `skills.list` and
`skills.get`) so that an agent connected to the server knows to read the documents of operations through `schema`: `tools/list`
gives their ids, and at most a line about each (4.1).

## 4. `tools/list` and tool annotations (Table T11)

4.1. `tools/list` is derived from the operations the caller of `tools/list` may see (ATIP-0022 2.1, ATIP-0025 2.1): the
tree of `schema` with nothing left out, not the short answer of ATIP-0022 3.1. It holds one entry for each of `read`,
`write` and `destructive` that has at least one operation in that tree's `operations` whose `effect` is its name, in the
order `read`, `write`, `destructive`; a tool with no operation of its effect is not listed, because an `enum` is never
empty. A deployment that omits operations from `schema` for a caller (ATIP-0022 2.1) omits them from the `enum` of that
caller too, so that the list never names an id `schema` hides. Every entry
has:

1. `name`: `read`, `write` or `destructive`.
2. `description`: a few lines that name the tool, say which operations it runs and tell the caller where the arguments of
   one operation are: `read: run an operation that only reads. For the arguments of an operation, call read with
   {"operation":"schema","arguments":{"operation":"<id>"}}. Only when no name fits, call read with
   {"operation":"schema"} for the collections, then {"operation":"schema","arguments":{"collection":"<name>"}} for the
   operations of one.` (`write`: `run an operation that writes`; `destructive`: `run an operation that deletes or
   rewrites data; without commit it only previews`). `<id>` and `<name>` stand as written. The `enum` of
   `inputSchema` lists the operations, so the description sends the caller to the listings only when no name of the
   `enum` fits. A server whose list is short MAY also say what each operation of a tool does: the text
   above, a line break, `Operations:`, and for every id of the `enum`, in its order, a line break and `<id>: <summary>`.
   `<summary>` is the operation's `summary` up to its first line break or its first full stop that a space follows,
   without that full stop. The lines from the first `<id>` on hold at most 4000 characters, line breaks between them
   included; a tool whose lines would hold more has the text above alone, so a description names all operations of its
   tool or none.
3. `inputSchema`, the same for all listed tools but for the `enum`:
   `{"type": "object", "required": ["operation"], "additionalProperties": false, "properties": {"operation": {"type":
   "string", "enum": [<ids>], "x-mcp-header": "Operation"}, "arguments": {"type": "object"}}}`. `<ids>` are the
   operation ids, in the order of `tree.operations`, of the entries whose `effect` is the tool's name (`schema`,
   `skills.list` and `skills.get` among the `read` ones); the `enum` is the only statement of the valid values, so
   `operation` has neither `maxLength` nor `pattern`. The `"x-mcp-header": "Operation"` annotation causes Streamable
   HTTP clients to mirror `operation` into the HTTP request header `Mcp-Param-Operation` so that HTTP intermediaries and
   gateways can inspect or route by operation name without parsing the JSON-RPC body. The `enum` does not change what a
   tool answers: an `operation` outside it, or one of another effect, is refused as ATIP-0039 1.1 says (`OPERATION_NOT_FOUND`,
   `OPERATION_REQUIRED`, `WRONG_TOOL`), and `params.name` is resolved among the three names whether the tool is listed
   or not.
4. `outputSchema`, the same for all listed tools, the minimal envelope shape:
   `{"type": "object", "required": ["ok", "meta"], "properties": {"ok": {"type": "boolean"}}}`. Every success and
   failure envelope conforms to it, while the detailed output schemas are discovered via `schema` (`schemas: true`).
5. `annotations`, by Table T3b.
6. Neither `title` nor `execution`.

The result of `tools/list` has `resultType: "complete"`, no `nextCursor` (the tools are one page), and the caching
hints MCP requires of it: `cacheScope`, which is `"public"` when the server answers the same list to every caller and
`"private"` when the list depends on the caller (the two values MCP `2026-07-28` allows), and `ttlMs`, an integer of at
least `0` chosen by the deployment as for `server/discover` (ATIP-0012 3.1). A cached list must not outlive the catalog it was
derived from, so a deployment that can change its catalog without restarting its clients picks a `ttlMs` no longer than
it is willing to serve a stale `enum`.

4.2. **Annotations (Table T3b).**

| Tool | `readOnlyHint` | `destructiveHint` | `idempotentHint` |
|---|---|---|---|
| `read` | `true` | Omitted | Omitted |
| `write` | `false` | `false` | `false` |
| `destructive` | `false` | `true` | `false` |

`idempotentHint` is `false` because one tool carries operations of every idempotency class (ATIP-0008 3); the
class of an operation is in its operation document. `openWorldHint` is never emitted: MCP's default (`true`) is the
conservative assumption.
