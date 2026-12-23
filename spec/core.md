# ATIP 2: Agent Transport-Independent Protocol (`atip/2`), Core

Status: divided into the numbered specifications (`spec/INDEX.md`), each of which states its own status. The table of levels is `spec/LEVELS.md`, generated from the numbered specifications (3.2).

Annexes, which hold pointers only: `spec/annex-fields.md` (F, field selection: moved to `ATIP-0029`, `ATIP-0030` and `ATIP-0032`), `spec/annex-domains.md` (V, argument domains and numbers: moved to `ATIP-0020` and `ATIP-0019`),
`spec/annex-design.md` (S, operation design and self-description rules: moved to `ATIP-0027` and the specifications its stubs name), `spec/annex-query.md` (Q, query profile: moved to `ATIP-0031` and `ATIP-0032`).

Bindings: `spec/binding-cli.md` (CLI), `spec/binding-http.md` (HTTP), `spec/binding-mcp.md` (MCP).

Contents: 1 Introduction · 2 Terms · 3 Conformance · 4 Operations and input · 5 Response envelope · 6 Errors,
conditions and registries · 7 Effects, idempotency, preview and commit · 8 Paging, field selection and the query
profile · 9 Accepted work and monitors · 10 Streams · 11 Steps and hints · 12 Self-description · 13 Versioning and
caller tolerance · 14 Security · Appendix A Prior art.

---

## 1. Introduction

1.1. **Purpose.** ATIP (`atip/2`) is a transport-independent protocol between a tool and its caller, usually a coding
agent, a generated client or a script, so that a caller that knows the protocol can discover and run any conforming
tool over any supported binding without reading its source.

1.2. **Scope.** This document defines the transport-free core: how collections and operations are declared once as
`[collection "."] verb`, what goes in (one JSON input document), what comes out (one response envelope, or a stream of
lines ending in one), how failures are classified, and the exchanges built on them (preview and commit, paging, field
selection, the query profile, accepted work, streams, self-description and guides). A binding document
(`spec/binding-cli.md`, `spec/binding-http.md`, `spec/binding-mcp.md`) defines how each declaration folds mechanically
into that transport's surface, how requests, envelopes and streams travel on that transport, and how derived discovery
surfaces are built from the catalog; a binding adds, drops or renames no core member. How a tool is built is out of
scope (`approaches/` is not normative).

1.3. **The exchanges.**

| Exchange | The caller sends | The tool answers | Sections |
|---|---|---|---|
| Run | `{operation, arguments}` on a binding | one envelope `{ok, data\|error, meta}` | ATIP-0018, ATIP-0019, ATIP-0024, ATIP-0001 to ATIP-0003 |
| Discover | `schema` | the catalog tree, collection and operation documents, schemas, the registries | ATIP-0022 |
| Destructive act | the operation without `commit`, then the commit step from `meta.next[0]` | a plan and its `planDigest`; then the effects or `PLAN_STALE` | ATIP-0041 1 |
| Page, project and query | `limit`, `cursor`, `all`, `fields`, `where`, `sort`, `include`, or the next-page step from `meta.next` | `data.items` and `meta.page`, or projected `data` and `meta.fields` | ATIP-0028, ATIP-0030, ATIP-0031, ATIP-0032 |
| Accepted work | the start operation, then the monitor step in `meta.next[0]` (or an MCP task poll) | `meta.work` with `state: "working"`, `createdAt`, `updatedAt`; then the monitor's report | ATIP-0044 1 |
| Stream | a stream operation | `start`, `event` items, `end` carrying the final envelope | ATIP-0045 1 |
| Guide | `skills.list`, `skills.get` | the list of guides or one guide for agents | ATIP-0046 1 |

Every answer tells the caller what happened and what to do next: `ok` whether the operation succeeded (ATIP-0001 1.1); on failure
`error.refused` whether the operation refused before starting (nothing changed) or failed after starting (ATIP-0002 1.2); the
code's condition what went wrong (ATIP-0002 2); `error.retryable` whether repeating the request unchanged can succeed (ATIP-0002 1.1)
and `error.retryAfter` when to repeat; and `meta.next` the runnable follow-up steps (ATIP-0021 1.1).

1.4. Moved to `ATIP-0004` 1.

## 2. Terms and notation

2.1. MUST, MUST NOT, REQUIRED, SHALL, SHALL NOT, SHOULD, SHOULD NOT, RECOMMENDED, NOT RECOMMENDED, MAY and OPTIONAL
are to be interpreted as described in BCP 14 (RFC 2119, RFC 8174) when, and only when, they appear in all capitals.

2.2. A **tool** claims conformance and serves **operations** through one or more **bindings** (`cli`, `http`, `mcp`); a
**caller** invokes it. A **collection** is a plural noun naming stored items (`members`, `deploys`), or a singular noun
when declared `singleton: true` (`quota`). An **operation** is a runnable unit named by its **operation id**:
`{collection}.{verb}` (`members.list`, `members.get`, `members.tag`), or a bare `verb` for a **root operation**
(`schema`, `lint`, `build`). A **standard verb** is one of `list`, `get`, `create`, `update` or `delete` (ATIP-0018 1.5); an
**action** is any other verb on a collection or item. An **input document** is the one JSON object of named
**arguments** an operation takes (ATIP-0019 1.1). The **envelope** is the response document `{ok, data|error, meta}` (ATIP-0001); a
**report** is its `data`; a **stream** is a sequence of `start`, `event` and `end` items over time (ATIP-0045 1). A **step** is a
transport-free invocation `{operation, arguments}` in `meta.next` or `error.hint` (ATIP-0021). An **effect** is a change to
state the tool or its user owns (ATIP-0008 1). A **refusal** is a failure with `error.refused: true`, after which nothing has
changed (ATIP-0002 1.2). A code's **condition** fixes its `refused` value and default `retryable` (ATIP-0002 2); a **core code** is one
every tool shares (ATIP-0002 4). In `spec/binding-mcp.md`, **MCP tool** always means the MCP protocol object, while an ATIP tool
is an MCP server.

2.3. JSON members are written `like.this`, placeholders `<LIKE_THIS>`; JSON Pointers are RFC 6901.

## 3. Conformance

3.1. Moved to `ATIP-0009` 1.1.

3.2. Moved to `ATIP-0009` 1.2; the table of levels is `spec/LEVELS.md`.

3.3. Moved to `ATIP-0009` 1.3.

3.4. Moved to `ATIP-0009` 1.4.

3.5. Moved to `ATIP-0025` 1.1.

3.6. **Testing** (informative). Conformance is defined by the specification alone. `approaches/checker.md` describes
`atip check`, a conformance checker that drives a built binary or server from outside through a per-binding driver and
reports evidence for or against a claim, including the parity of two bindings of the same tool (ATIP-0025 1.1).

## 4. Operations and input

### 4.1. Operation identity, collections and standard verbs

Moved to `ATIP-0018` 1, but for one sentence:

4.1.4. The first item moved to `ATIP-0018` 1.4, but for its sentence on the CLI, which moved to `ATIP-0033` 1.3.

### 4.2. Input document

Moved to `ATIP-0019` 1 and 3.

### 4.3. Reserved and control arguments

Moved to `ATIP-0019` 4.

### 4.4. Processing order

Moved to `ATIP-0024` 1.1.

### 4.5. Operation and argument design

Moved to `ATIP-0027` 1; the rules that Annex S1 held as its items 4 to 6 are in `ATIP-0024` 2.1, `ATIP-0004` 4.1 and `ATIP-0019` 7.1.

## 5. Response envelope

Moved to `ATIP-0001` and `ATIP-0002` 1.3.

## 6. Errors, conditions and registries

Moved to `ATIP-0002` and `ATIP-0003`, and to `ATIP-0022` 1.3 and 1.4 for the `schema` selectors of the two registries.

### 6.5. The error registry

6.5.3. Moved to `ATIP-0022` 1.3.

### 6.6. Warnings

6.6.2. Moved to `ATIP-0022` 1.4.

## 7. Effects, idempotency, preview and commit

### 7.1. Effects

Moved to `ATIP-0008` 1.

### 7.2. Operations that make no effect

Moved to `ATIP-0008` 2.

### 7.3. Idempotency classes

Moved to `ATIP-0008` 3.

### 7.4. Idempotency keys (`idempotencyKey`)

Moved to `ATIP-0043` 1.

### 7.5. Preview and commit

7.5.1. Moved to `ATIP-0041` 1.1.

7.5.2. Moved to `ATIP-0041` 1.2.

7.5.3. Moved to `ATIP-0041` 1.3.

7.5.4. Moved to `ATIP-0041` 1.4.

### 7.6. Dry run (`dryRun`)

Moved to `ATIP-0042` 1.

## 8. Paging, field selection and the query profile

### 8.1. Paging and list responses

8.1.1. Moved to `ATIP-0028` 1.1.

8.1.2. Moved to `ATIP-0028` 1.2.

8.1.3. Moved to `ATIP-0028` 1.3.

### 8.2. Field selection

Moved to `ATIP-0030` 1.

### 8.3. The query profile (`where`, `sort`, `include`)

Moved to `ATIP-0031` 1, but for the `include` argument, which moved to `ATIP-0032` 1.

## 9. Accepted work and monitors

9.1. Moved to `ATIP-0044` 1.1.

9.2. Moved to `ATIP-0044` 1.2.

9.3. Moved to `ATIP-0044` 1.3.

## 10. Streams

10.1. Moved to `ATIP-0045` 1.1.

10.2. Moved to `ATIP-0045` 1.2.

10.3. Moved to `ATIP-0045` 1.3.

## 11. Steps and hints

Moved to `ATIP-0021`, but for one sentence:

11.2. Moved to `ATIP-0021` 2.1, but for the exception to its last paragraph, which is in `ATIP-0040` 1.5.

## 12. Self-description: `schema`, `skills.list` and `skills.get`

The section moved to `ATIP-0022`, `ATIP-0023`, `ATIP-0025`, `ATIP-0026` and `ATIP-0046`, and its argument object to `ATIP-0019` 5.1.

### 12.1. The `schema` operation

Moved to `ATIP-0022` 1.

### 12.2. Statelessness and catalog filtering

12.2.1. Moved to `ATIP-0022` 2.1.

12.2.2. Moved to `ATIP-0025` 2.1.

### 12.3. `tree`

Moved to `ATIP-0022` 3.1.

### 12.4. `collection`

Moved to `ATIP-0022` 4.1.

### 12.5. `operation`

Moved to `ATIP-0022` 5.1.

12.5.1. Moved to `ATIP-0019` 5.1.

12.5.2. Moved to `ATIP-0022` 5.2.

12.5.3. Moved to `ATIP-0023` 1.1.

12.5.4. Moved to `ATIP-0022` 5.3.

### 12.6. `schemas`

Moved to `ATIP-0022` 6.1.

### 12.7. Search and extensions

12.7.1. Moved to `ATIP-0026` 1.1.

12.7.2. Moved to `ATIP-0004` 3.

### 12.8. Guides: `skills.list` and `skills.get`

12.8.1. Moved to `ATIP-0046` 1.1.

12.8.2. Moved to `ATIP-0046` 1.2.

## 13. Versioning and caller tolerance

Moved to `ATIP-0004` and `ATIP-0005`.

## 14. Security

14.1. Moved to `ATIP-0006` 1.1.

14.2. Moved to `ATIP-0006` 1.2.

14.3. **Credentials and URLs.** The sentence on credentials moved to `ATIP-0007` 1.1, and the rest to `ATIP-0037` 5.

14.4. Moved to `ATIP-0007` 2.1.

14.5. Moved to `ATIP-0019` 6.1.

---

## Appendix A. Prior art (informative)

Standards, systems and tools that `atip/2` draws its method and rules from. They are cited for the structural problems
they solved, not as conformant implementations.

| Source | What `atip/2` takes from it |
|---|---|
| CloudEvents 1.0.2, core and HTTP protocol binding | Splitting one transport-free core specification from per-transport binding documents that only map; structured content mode, where metadata and data travel together as one JSON payload across hops and transports; contract version on every message (`meta.contract`, `meta.contractVersion`). |
| Smithy 2.0 (behaviour and error traits, OpenAPI conversion) | Stating fault class (`verdict`), retryability, read-only, idempotency, idempotency tokens and pagination on the operation model rather than per transport; generating OpenAPI from the model as a derived artifact. |
| Google AIP-151, 152, 155, 157, 158, 161, 163, 193 | Canonical error conditions paired with `(code, reason)` and tool domain; opaque pagination cursors bound to request arguments; dot-path field masks; preview before mutation; long-running work handles polled through a status operation; request idempotency keys bound to payload fingerprints. |
| gRPC status codes, `google/rpc/code.proto`, `error_details.proto` and `google/api/http.proto` | A fixed vocabulary of canonical error conditions with retry guidance, a 63-character code length bound, `retryAfter`, and mechanical HTTP route folding from `{collection}.{verb}` definitions. |
| HTTP Semantics (RFC 9110), HTTP Caching (RFC 9111), The HTTP QUERY Method (RFC 10008), RFC 6585, RFC 8288, RFC 9457, RFC 9651, RFC 9727, `Idempotency-Key` draft-09 | Resource methods (`GET`, `QUERY`, `POST`, `PATCH`, `DELETE`), status semantics (200, 201 with `Location`, 202 with `Location`, 304, 400, 401 with `WWW-Authenticate`, 403, 404, 405 with `Allow`, 409, 410, 413, 415 with `Accept-Query`/`Accept`, 422, 429 with `Retry-After`, 500, 501, 503 with `Retry-After`, 504), RFC 9457 `application/problem+json` carrying the failure envelope as extension members, `Cache-Control` and `ETag`, `Idempotency-Key` as a Structured Field String, and `/.well-known/api-catalog` discovery. |
| JSON:API 1.1 and oRPC | Identifying the input member at fault with an RFC 6901 JSON Pointer (`error.field`); compact input reassembly from path parameters, query parameters and request body into one input object. |
| OpenAPI 3.2.1 | Describing `QUERY` operations and SSE `itemSchema` with JSON Schema draft 2020-12 inside a derived HTTP description document. |
| Model Context Protocol (`2026-07-28`), Tasks extension (`io.modelcontextprotocol/tasks`), Skills extension (`io.modelcontextprotocol/skills`), Agent Skills (`SKILL.md`), and JSON-RPC 2.0 | Three umbrella tools by effect (`read`, `write`, `destructive`) in `tools/list` with `inputSchema`, `outputSchema`, `x-mcp-header` and tool annotations; `tools/call` returning the envelope in `structuredContent` and a matching text block, with `isError` for tool failures; `CreateTaskResult` and `tasks/get` when the client declares the Tasks extension; guides served through the Skills extension and `resources/read`; `notifications/progress` keyed by `progressToken`; stateless requests carrying their protocol version in `_meta` and `server/discover`. |
| Server-Sent Events (WHATWG HTML) and NDJSON | Framing stream `start`, `event` and `end` items over HTTP (`text/event-stream`) and CLI stdout. |
| `atip/1` (canon, lute, the team's CLI tool, two other tools of the team, nabom-log, cf, Orca CLI, Google Workspace CLI) | One `{collection}.{verb}` declaration folded into three surfaces, the envelope, the sixteen conditions, preview and `planDigest`, the Mongo-style `where` query profile and CEL `format: "cel"`, Annexes F, V, S and Q, and the external conformance checker model. |
| RFC 2119, RFC 8174, RFC 3986, RFC 5234, RFC 6901, RFC 7493, RFC 8259, RFC 8785, RFC 9485, JSON Schema 2020-12 | Requirement keywords, URI unreserved characters, the path-segment characters `:` and `@`, and percent-encoding, ABNF grammars, JSON Pointers, I-JSON numbers, UTF-8 JSON, JCS canonical JSON for plan digests, I-Regexp patterns, and wire schemas. |
