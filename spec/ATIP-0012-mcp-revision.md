---
id: ATIP-0012
title: MCP revision
status: candidate
requirement: mandatory
binds: [tool]
wire: atip/2
depends: []
conformance: spec/coverage.json
implemented-in: [packages/atip, crates/atip]
x-level: L0
revisions:
  - {rev: "1.0", date: "2026-12-03", class: major, author: atip-COL, reviewer: Spec2Review, summary: "first numbered draft: the MCP revision, the protocol fields of every request and `server/discover`, moved from the MCP binding without a change of rule"}
  - {rev: "2.0", date: "2026-12-05", class: major, author: atip-COL, reviewer: Spec2Review, decision: decisions/D65-four-level-rows.md, summary: "an MCP server at L0 maps results and framing failures, answers `tools/call` with the envelope and answers `server/discover`; the `instructions` and `capabilities.tools` of its result, `tools/list` and the umbrella tools are L1"}
  - {rev: "2.1", date: "2026-12-23", class: minor, author: atip-COL, reviewer: CloseReview, status: candidate, summary: "candidate: every MUST names its check in `spec/coverage.json`, or the reason why no program can judge it"}
  - {rev: "2.2", date: "2026-12-24", class: minor, author: atip-COL, reviewer: SpecTextReview, summary: "2.1: what a tool stores, such as the note of a shown plan or an idempotency key, is its state and no session of the protocol (1.1, issue #262)"}
  - {rev: "2.3", date: "2026-12-30", class: minor, author: atip-COL, reviewer: ToolLinesReview, status: candidate, summary: "3.1: `cacheScope` is `\"private\"` when the result of `server/discover` depends on the caller; 1.1: a deployment MAY translate an older revision in front of the server"}
  - {rev: "2.4", date: "2026-12-30", class: minor, author: atip-COL, reviewer: McpLegacyReview, status: candidate, summary: "2.1: a deployment that translates an older revision in front of the server (1.1) MAY answer an `initialize` of that older revision; an `initialize` naming `2026-07-28` is still refused with `-32602`"}
---

# ATIP-0012: MCP revision

This specification defines, in the `atip/2` contract, which MCP revision the server speaks, the protocol fields of every request, and `server/discover`.

The key words MUST, MUST NOT, REQUIRED, SHOULD, SHOULD NOT, RECOMMENDED, MAY and OPTIONAL are to be read as in BCP 14 (RFC 2119, RFC 8174) when, and only when, they appear in all capitals.

## 1. MCP revision

1.1. **MCP revision.** The MCP binding is written against MCP `2026-07-28` and no other revision. There is no handshake:
every request carries its protocol version and the client's capabilities in `params._meta` (section 2), `server/discover`
describes the server (3.1), and a request of another revision is refused as `2026-07-28` defines (2.2). The binding
uses `server/discover`, `tools/list`, `tools/call`, `notifications/progress` (with `progressToken`), `resultType`, the
caching hints `ttlMs` and `cacheScope`, JSON-RPC 2.0 errors, and at L2 the MCP Tasks extension
(`io.modelcontextprotocol/tasks`, ATIP-0055 2) and the MCP Skills extension (`io.modelcontextprotocol/skills` with `resources`,
ATIP-0053 1). Transport framing (stdio or Streamable HTTP) and HTTP transport headers belong to the MCP library the server uses.
A deployment whose clients speak an older revision MAY translate their requests in front of the server; what the server
itself receives and answers is `2026-07-28`.
An ATIP MCP server keeps no protocol session state across requests: every context or resource handle is passed
explicitly as a named argument in the input document. What a tool stores, such as the note of a shown plan
(ATIP-0041 1.6) or an idempotency key (ATIP-0043 1), is the tool's state and no session of the protocol.
Results of `resultType: "input_required"` (multi round-trip
requests), the MCP Events extension, prompts, and requests from the server to the client are not used (ATIP-0039 2.4, ATIP-0053 1.2).

## 2. Protocol fields of every request

2.1. **Per-request fields.** Every request the server receives is read as MCP `2026-07-28` reads it, before anything the MCP binding defines: `params._meta` carries `io.modelcontextprotocol/protocolVersion` and
`io.modelcontextprotocol/clientCapabilities`, which MCP requires on every request, and
`io.modelcontextprotocol/clientInfo`, which it recommends. A request that lacks a required field is malformed and is
answered with the JSON-RPC error `-32602` (`Invalid params`). An `initialize` request, which carries none of them, is
such a request; its error names the supported revision in `error.data` (`{"supported": ["2026-07-28"]}`), as MCP asks
of a server that supports only per-request metadata. A deployment that translates an older revision in front of the
server (1.1) MAY answer an `initialize` request naming that older revision; an `initialize` naming `2026-07-28` still
has no handshake and is refused with `-32602`. The server keeps nothing from one request for the next as state of
the protocol (1.1).

2.2. **Another revision.** A request whose `io.modelcontextprotocol/protocolVersion` is not `2026-07-28` is answered
with the JSON-RPC error `-32022` (`UnsupportedProtocolVersion`), `error.data` `{"supported": ["2026-07-28"],
"requested": "<the version asked for>"}`, and is not processed further.

2.3. **Methods.** The server answers `server/discover` (3.1) at every level. At L1, it also answers `tools/list` (ATIP-0040 4) and `tools/call` through the umbrella tools
(ATIP-0039, ATIP-0040 1). At L0, the server answers `tools/call` with the response envelope and the outcome as ATIP-0013 maps them, and
answers the framing failures of 2.4 as that table gives them. At L2, the server also answers the methods of the Skills extension and resources (`skills/list`, `skills/get`,
`resources/list`, `resources/templates/list`, `resources/read`, ATIP-0053 1) and, when the server offers an `async` operation,
the methods of the Tasks extension (`tasks/get`, `tasks/update`, `tasks/cancel`, `subscriptions/listen`, ATIP-0055 2). A request
method the server does not offer is answered with the JSON-RPC error `-32601` (`Method not found`). A notification from the client gets no
answer.

2.4. **Framing failures (Table T10).**

| Situation | MCP response |
|---|---|
| Invalid JSON or malformed JSON-RPC frame | JSON-RPC `error` `-32700` (`Parse error`) or `-32600` (`Invalid Request`), from the MCP transport layer |
| `params._meta` lacks `io.modelcontextprotocol/protocolVersion` or `io.modelcontextprotocol/clientCapabilities` (an `initialize` request among them) | JSON-RPC `error` `-32602` (`Invalid params`), 2.1 |
| `io.modelcontextprotocol/protocolVersion` is not `2026-07-28` | JSON-RPC `error` `-32022`, `error.data` `{supported: ["2026-07-28"], requested}` (2.2) |
| An unsupported JSON-RPC method (2.3) | JSON-RPC `error` `-32601` (`Method not found`) |
| Unhandled crash before an envelope can be built | JSON-RPC `error` `-32603` (`Internal error`) |

## 3. `server/discover`

3.1. **`server/discover`.** The server answers `server/discover` (a request with only the protocol fields of section 2 in
its params) with a result that has `resultType: "complete"`, `supportedVersions: ["2026-07-28"]`, `capabilities`,
`_meta["io.modelcontextprotocol/serverInfo"]` (the tool's name and version), and the caching
hints MCP requires of it: `cacheScope`, which is `"public"` when every caller gets the same result and `"private"` when
the result, its `instructions` for one, depends on the caller, and `ttlMs`, an integer of at least `0` chosen by the
deployment. At L1, the result also has the `instructions` of ATIP-0040 3.1 and:

- At L1, `capabilities` holds `tools: {}` (the list is that of the catalog the server serves, which does not change while
  the server runs, so there is no `listChanged`).
