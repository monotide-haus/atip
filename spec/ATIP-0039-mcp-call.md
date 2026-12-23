---
id: ATIP-0039
title: MCP call
status: candidate
requirement: mandatory
binds: [tool, caller]
wire: atip/2
depends: [ATIP-0013@2.1, ATIP-0024@2.1]
conformance: spec/coverage.json
implemented-in: [packages/atip, crates/atip]
x-level: L1
revisions:
  - {rev: "1.0", date: "2026-12-03", class: major, author: atip-COL, reviewer: Spec2Review, summary: "first numbered draft: how a `tools/call` carries `{operation, arguments}` and the order in which the server resolves it, moved from the MCP binding without a change of rule"}
  - {rev: "2.0", date: "2026-12-05", class: major, author: atip-COL, reviewer: Pr86Review, summary: "`NOT_OBJECT` for `arguments` that is no object carries no `received`: the value given is not repeated (ATIP-0006 1.1)"}
  - {rev: "2.1", date: "2026-12-23", class: minor, author: atip-COL, reviewer: CloseReview, status: candidate, summary: "candidate: every MUST names its check in `spec/coverage.json`, or the reason why no program can judge it"}
  - {rev: "2.2", date: "2026-12-24", class: minor, author: atip-COL, reviewer: SpecTextReview, summary: "2.1: a server that gives idempotency keys takes no `idempotencyKey` (2.2, issue #262)"}
---

# ATIP-0039: MCP call

This specification defines, in the `atip/2` contract, how a `tools/call` request carries `{operation, arguments}` and the order in which the server resolves it.

The key words MUST, MUST NOT, REQUIRED, SHOULD, SHOULD NOT, RECOMMENDED, MAY and OPTIONAL are to be read as in BCP 14 (RFC 2119, RFC 8174) when, and only when, they appear in all capitals.

## 1. Resolving a `tools/call`

1.1. A `tools/call` that carries the protocol fields of ATIP-0012 2 is resolved in this order, and the first failure answers:

1. A tool name the server does not have is refused (ATIP-0040 1.2).
2. `params.arguments.operation` is missing or is not a string: a tool result with `isError: true` and a failure
   envelope `INPUT_INVALID`, reason `MISSING_ARGUMENT` or `INVALID_VALUE`, `field` `"/operation"`.
3. `operation` is not in the MCP catalog, or names a collection without a verb: a tool result with `isError: true` and
   an ordinary failure envelope, `OPERATION_NOT_FOUND` or `OPERATION_REQUIRED`, `error.refused: true`, `error.expected`
   listing the ids valid at that position (ATIP-0018 1.2). `meta.operation` is omitted on `OPERATION_NOT_FOUND`;
   on `OPERATION_REQUIRED` it is the name of the collection (ATIP-0001 1.5).
4. An operation the called tool does not serve is refused (ATIP-0040 1.4).
5. `params.arguments.arguments`, serialised as compact UTF-8 JSON (`{}` when it is omitted), is longer than the
   operation's `input.maxBytes`: a tool result with `isError: true` and a failure envelope `INPUT_TOO_LARGE`, reason
   `TOO_MANY_BYTES`, `field` `""`, `meta.operation` the operation (ATIP-0019 6.1). As on HTTP (ATIP-0038 Table T10 step 9), the size is judged once the operation resolved and before the input document is read.
6. `arguments` that is present and not an object is refused with `NOT_OBJECT` (2.1).
7. The operation runs: the input document is validated against the operation's `Input` schema, the dot-segment and R2
   rules on `id` and `parent`, the query profile rules of ATIP-0031 and ATIP-0032, and the rules of ATIP-0024 1.1,
   with the pointers of the input document.

## 2. `tools/call` request parts (Table T2)

2.1. **Arguments.** A caller invokes an operation by sending a JSON-RPC `tools/call` request with `params.name` set to
the tool of the operation's effect and `params.arguments` set to `{operation, arguments}`, where `arguments` is the input
document (ATIP-0019 1.1). An omitted `arguments` member MUST be accepted as the empty input document `{}`. Any other
value that is not a JSON object (an array, a string, a number, `null`) is refused with `INPUT_INVALID`, reason
`NOT_OBJECT`, `field` `"/arguments"` (a pointer into the tool call's arguments, ATIP-0040 1.4), and no `received`
(ATIP-0006 1.1).

2.2. **Reserved and control arguments.** All arguments, including `id`, `parent`, `where`, `sort`, `include`, the six
control arguments (`commit`, `planDigest`, `limit`, `cursor`, `all`, `fields`), and the other reserved arguments
(`dryRun`, `idempotencyKey`, `wait`, `timeout`), are passed as members of the input document, `params.arguments.arguments`.
A server that gives idempotency keys itself (ATIP-0043 1 step 9) takes no `idempotencyKey` there.

2.3. **`_meta` and credentials.** Besides the protocol fields of ATIP-0012 2, the only field of `params._meta` this binding
uses is `progressToken` (when the caller requests progress notifications for a stream or a monitor wait through `read`,
ATIP-0054 1.2 and 2.1). Credentials arrive through the MCP transport's authorization mechanism (or the local process environment over
stdio), never as members of `params.arguments` or of the input document (ATIP-0007 1.1).

2.4. **No mid-call prompts or input-required results.** An ATIP MCP server MUST NOT answer any request with a result
of `resultType: "input_required"`, and MUST NOT send the client a request of its own (such as `elicitation/create`,
`sampling/createMessage` or `roots/list`); missing arguments or uncommitted destructive calls are returned at once in the
tool result envelope (ATIP-0024 1.1, ATIP-0041 1).

## 3. Framing failures (Table T10)

The rows of the table of framing failures of the MCP binding that answer a `tools/call` are these. The rows for the JSON-RPC errors of a malformed request are in `ATIP-0012` 2.4, and the rows for the task methods and the skill URIs are in `ATIP-0055` 4 and `ATIP-0053` 3.

| Situation | MCP response |
|---|---|
| `params.name` none of `read`, `write`, `destructive` in `tools/call` | JSON-RPC `error` `-32602` (`Invalid params`), `error.data` holding the ATIP failure envelope (`OPERATION_NOT_FOUND`) |
| `params.arguments.operation` missing or not a string; an unknown operation or a collection without a verb; the tool of another effect | `tools/call` result with `isError: true` and failure envelope (`INPUT_INVALID` with `MISSING_ARGUMENT` or `INVALID_VALUE`; `OPERATION_NOT_FOUND`; `OPERATION_REQUIRED`; `INPUT_INVALID` with `WRONG_TOOL`, 1.1 and ATIP-0040 1.4) |
| The serialised input document exceeds `input.maxBytes` | `tools/call` result with `isError: true` and failure envelope (`INPUT_TOO_LARGE`, reason `TOO_MANY_BYTES`, `field` `""`) |
| `params.arguments.arguments` is present and is not a JSON object | `tools/call` result with `isError: true` and failure envelope (`INPUT_INVALID`, reason `NOT_OBJECT`, `field` `"/arguments"`, no `received`) |
| The input document fails `Input` schema (`UNKNOWN_ARGUMENT`, `MISSING_ARGUMENT`, `INVALID_VALUE`), the dot-segment / R2 rules on `id`/`parent`, the query profile (ATIP-0031, ATIP-0032), `constraints` (`CONSTRAINT`) or `validators` | `tools/call` result with `isError: true` and failure envelope (`INPUT_INVALID`, `INPUT_TOO_LARGE` `TOO_COMPLEX`, or declared code, with JSON Pointer in `error.field`) |
