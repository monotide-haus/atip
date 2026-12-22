---
id: ATIP-0025
title: Binding projection
status: draft
requirement: mandatory
binds: [tool]
wire: atip/2
depends: [ATIP-0022@1.0]
registers: [catalog-rules, unknown-values]
x-level: L1
revisions:
  - {rev: "1.0", date: "2026-12-03", class: major, author: atip-COL, reviewer: Spec2Review, summary: "first numbered draft: what may differ between two bindings of one tool, moved from the core, the HTTP and MCP bindings and Annex S without a change of rule"}
  - {rev: "1.1", date: "2026-12-22", class: minor, author: atip-COL, reviewer: PendingReview, summary: "exempt built-in `schema` operation `examples` from cross-binding catalog parity because each binding's examples name operations and collections reachable on that binding (issue #200)"}
---

# ATIP-0025: Binding projection

This specification defines, in the `atip/2` contract, what may differ between two bindings of one tool: the catalog each binding serves, and nothing in the envelope.

The key words MUST, MUST NOT, REQUIRED, SHOULD, SHOULD NOT, RECOMMENDED, MAY and OPTIONAL are to be read as in BCP 14 (RFC 2119, RFC 8174) when, and only when, they appear in all capitals.

## 1. Parity across bindings

1.1. **Parity across bindings.** A tool that serves two bindings MUST serve, for every operation reachable on both, the
same operation document on both once the removals of 2.1 are made (an argument's `cli` member, `input.batch`,
`input.maxItems`, batch and artifact outputs), apart from the `examples` of the built-in `schema` operation (which name
operations and collections reachable on that binding). The same request (`{operation, arguments}`) in the same state MUST
answer the same envelope on both bindings, apart from the values that differ between two runs of that request on one
binding (an id or a time the tool makes). A binding's own framing of the answer (an exit status, an HTTP status and the
four top-level RFC 9457 problem members of ATIP-0015 1.1, an MCP task wrapper, a stream frame) is not
part of the envelope.

## 2. The catalog of a binding

2.1. **Binding catalog accuracy.** The catalog a binding serves describes the operations reachable through that
binding:

- `schema` itself (and `skills.list` and `skills.get` at L2) MUST appear as ordinary operation entries in
  `tree.operations` (and `skills` in `tree.collections` at L2) with their own operation documents and `schemas` answers,
  so that the derived OpenAPI document (ATIP-0052 1) is a pure function of the catalog. The MCP
  `tools/list` is derived from the catalog, which names the operations of each tool in an `enum` (ATIP-0040 4).
- An operation that has an argument with `valueType: "path"` MUST be omitted from the catalog of any binding where tool
  and caller do not share a file system: always on HTTP, and on MCP unless the MCP server runs over local stdio. It
  remains in the CLI catalog. A collection all of whose operations are omitted on a binding is omitted from that
  binding's catalog as well.
- Argument `cli` metadata (ATIP-0019 5.1) and CLI-only output or input attributes (`kind: "artifact"`, `mediaType`,
  `output.batch`, `input.batch`, `input.maxItems`) are present in the CLI catalog and omitted on HTTP and MCP.

Nothing else filters a catalog.

## 3. Discovery on HTTP and MCP

The path `{base}/{surface}/schema` and the tool `read` named below are those of the binding documents (ATIP-0037 1, ATIP-0040 1.1).

3.1. At L1, `{base}/{surface}/schema` serves the root `schema` operation (ATIP-0022 1) with
`data.binding: "http"` in its `tree` answer: `GET {base}/{surface}/schema` returns the `tree` document (`{}`), and
`QUERY {base}/{surface}/schema` with a JSON body (`{"operation": "members.get"}`, `{"collection": "members"}`,
`{"errors": true}`, etc.) returns the selected catalog or registry document. In the HTTP catalog:

- Every operation with a `valueType: "path"` argument is omitted (2.1).
- No argument carries a `cli` member, and no operation or output carries `input.batch`, `input.maxItems`,
  `output.batch`, `kind: "artifact"` or `mediaType` (section 4 rule 16).
- `schema` (and `skills.list` and `skills.get` at L2) are included in `tree.operations` (and `skills` in
  `tree.collections` at L2) with their own documents and `schemas` answers.

3.2. At L1, the server serves the `schema` operation (ATIP-0022 1) through `read`: `tools/call` with
`name: "read"` and `arguments: {"operation": "schema", "arguments": {…}}`. Its `tree` answer has `data.binding: "mcp"`.
In the MCP catalog:

- When the MCP server runs over a remote transport (such as Streamable HTTP) where server and caller do not share a file
  system, every operation with a `valueType: "path"` argument is omitted; when the MCP server runs locally over stdio,
  operations with `valueType: "path"` arguments are served as in the CLI catalog (2.1).
- No argument carries a `cli` member, and no operation or output carries `input.batch`, `input.maxItems`,
  `output.batch`, `kind: "artifact"` or `mediaType` (section 4 rule 16).
- `schema` (and `skills.list` and `skills.get` at L2) are included in `tree.operations` (and `skills` in
  `tree.collections` at L2) with their own documents and `schemas` answers.

## 4. The rule of the catalog

16. **Binding projection.** On a binding without a shared file system (always on HTTP, and on MCP unless served over
    stdio), no operation in the catalog has an argument with `valueType: "path"` (2.1). On every
    binding other than the CLI, no argument in the catalog carries `cli` (ATIP-0019 5.1).
