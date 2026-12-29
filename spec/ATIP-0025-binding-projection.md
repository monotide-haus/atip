---
id: ATIP-0025
title: Binding projection
status: candidate
requirement: mandatory
binds: [tool]
wire: atip/2
depends: [ATIP-0022@2.0]
registers: [catalog-rules, unknown-values]
conformance: spec/coverage.json
implemented-in: [packages/atip, crates/atip]
x-level: L1
revisions:
  - {rev: "1.0", date: "2026-12-03", class: major, author: atip-COL, reviewer: Spec2Review, summary: "first numbered draft: what may differ between two bindings of one tool, moved from the core, the HTTP and MCP bindings and Annex S without a change of rule"}
  - {rev: "1.1", date: "2026-12-22", class: minor, author: atip-COL, reviewer: PendingReview, summary: "exempt built-in `schema` operation `examples` from cross-binding catalog parity because each binding's examples name operations and collections reachable on that binding (issue #200)"}
  - {rev: "1.2", date: "2026-12-23", class: minor, author: atip-COL, reviewer: CloseReview, status: candidate, summary: "candidate: every MUST names its check in `spec/coverage.json`, or the reason why no program can judge it"}
  - {rev: "1.3", date: "2026-12-24", class: minor, author: atip-COL, reviewer: SpecTextReview, summary: "2.1: `planMemory.directory` is CLI-only, an MCP server that gives idempotency keys omits the `idempotencyKey` argument, and two bindings may differ in a commit step and in the answer to a commit without `planDigest` (1.1, issue #262)"}
  - {rev: "1.4", date: "2026-12-24", class: minor, author: atip-COL, reviewer: SpecTextReview, summary: "2.1: an MCP server may leave `planDigest` out of what it shows a party whose plan it remembers, in its catalog and in a preview's data (1.1, 2.1, ATIP-0041 1.7, issue #267)"}
  - {rev: "1.5", date: "2026-12-26", class: minor, author: atip-COL, reviewer: McpShortTreeReview, summary: "2.1: the built-in operations are entries of the tree with nothing left out, so the short MCP answer of ATIP-0022 3.1 may leave out those of `skills`"}
  - {rev: "1.6", date: "2026-12-30", class: minor, author: atip-COL, reviewer: NeonReview, summary: "2.1: an MCP server that gives idempotency keys omits, with the argument, what `constraints` and `errors` say of the key (1.1, 2.1, ATIP-0043 1 step 9)"}
---

# ATIP-0025: Binding projection

This specification defines, in the `atip/2` contract, what may differ between two bindings of one tool: the catalog each binding serves, and nothing in the envelope.

The key words MUST, MUST NOT, REQUIRED, SHOULD, SHOULD NOT, RECOMMENDED, MAY and OPTIONAL are to be read as in BCP 14 (RFC 2119, RFC 8174) when, and only when, they appear in all capitals.

## 1. Parity across bindings

1.1. **Parity across bindings.** A tool that serves two bindings MUST serve, for every operation reachable on both, the
same operation document on both once the removals of 2.1 are made (an argument's `cli` member, `input.batch`,
`input.maxItems`, batch and artifact outputs, `planMemory.directory`, and, where an MCP server gives keys, the
`idempotencyKey` argument with what ATIP-0043 1 step 9 leaves out with it), apart from the `examples` of the built-in
`schema` operation (which name operations and collections reachable on that binding). The same request
(`{operation, arguments}`) in the same state MUST
answer the same envelope on both bindings, apart from the values that differ between two runs of that request on one
binding (an id or a time the tool makes), the `planDigest` of a commit step, which is left out where the plan was
remembered for the party, `data.planDigest` where an MCP server does not show it to that party (ATIP-0041 1.7), and the
answer to a commit without `planDigest` where one binding knows the party and the other does not (ATIP-0041 1.6), or
where an MCP server does not show the party a digest (ATIP-0041 1.7). A binding's own framing of the answer (an exit status, an HTTP status and the
four top-level RFC 9457 problem members of ATIP-0015 1.1, an MCP task wrapper, a stream frame) is not
part of the envelope.

## 2. The catalog of a binding

2.1. **Binding catalog accuracy.** The catalog a binding serves describes the operations reachable through that
binding, and the `binding` of its `tree` (ATIP-0022 3.1) is the binding that serves it:

- `schema` itself (and `skills.list` and `skills.get` at L2) MUST appear as ordinary operation entries in
  `tree.operations`, nothing left out (ATIP-0022 3.1), (and `skills` in `tree.collections` at L2) with their own
  operation documents and `schemas` answers, so that the derived OpenAPI document (ATIP-0052 1) is a pure function of
  the catalog. The MCP `tools/list` is derived from the catalog, which names the operations of each tool in an `enum`
  (ATIP-0040 4).
- An operation that has an argument with `valueType: "path"` MUST be omitted from the catalog of any binding where tool
  and caller do not share a file system: always on HTTP, and on MCP unless the MCP server runs over local stdio. It
  remains in the CLI catalog. A collection all of whose operations are omitted on a binding is omitted from that
  binding's catalog as well.
- Argument `cli` metadata (ATIP-0019 5.1) and CLI-only output, input or operation attributes (`kind: "artifact"`,
  `mediaType`, `output.batch`, `input.batch`, `input.maxItems`, `planMemory.directory`) are present in the CLI catalog
  and omitted on HTTP and MCP.
- An MCP server that gives idempotency keys itself (ATIP-0043 1 step 9) omits the `idempotencyKey` argument from every
  operation of its catalog, from its `Input` schema, from its examples and from its `rejects` documents, and with it
  what that step leaves out of `constraints` and `errors`.
- An MCP server that knows the party of a connection MAY leave `planDigest` out of the catalog that connection is shown,
  for the operations that declare `planMemory` (ATIP-0041 1.7). A catalog shown to no one party keeps it.

Nothing else filters a catalog.

## 4. The rule of the catalog

16. **Binding projection.** On a binding without a shared file system (always on HTTP, and on MCP unless served over
    stdio), no operation in the catalog has an argument with `valueType: "path"` (2.1). On every
    binding other than the CLI, no argument in the catalog carries `cli` (ATIP-0019 5.1) and no `planMemory` holds
    `directory`; in the CLI catalog every `planMemory` holds it.
