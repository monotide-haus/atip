# Proposal: `atip/2`, one core and three bindings

Status: proposal, 2026-12-01, written against spec 1.6.2. Not normative. It follows the two confirmed directions
[decisions/D46](../decisions/D46-beyond-the-cli.md) (a core and bindings for CLI, HTTP and MCP, a clean cutover) and
[decisions/D47](../decisions/D47-zod.md) (zod for every schema on the TypeScript side), and records no decision of its
own. One question it raised has since been settled by [decisions/D49](../decisions/D49-atip-2-design.md) (8.1).

After reading it the owner can accept or change the design, and the spec writer can write `spec/atip-2.md` and the
three binding documents from sections 5 and 6 without choosing anything. Section 8 lists what is left to choose.

Evidence marks: **(V)** means the source was read in this session at the URL given in section 9; **(R)** means recalled
and to be confirmed before it is cited in the spec. Section references such as "1.x 6.8" are to `spec/atip-1.md` 1.6.2.

## 1. Summary

`atip/2` is one transport-free **core** and three **bindings**. The core says what an operation is, what goes in (one
JSON input document), what comes out (the `atip/1` envelope with small changes), how failures are classified, and the
exchanges built on them (preview and commit, paging, field selection, accepted work, streams, self-description). A
binding only says how those documents travel: it adds no meaning.

| | Core | CLI binding | HTTP binding | MCP binding |
|---|---|---|---|---|
| Operation | id `finding_close` | words `finding close` | `POST {base}/finding/close` | tool `finding_close` |
| Input | one JSON object | flags and operands, or `--input` | the JSON body | `arguments` |
| Answer | envelope `{ok, data\|error, meta}` | stdout, one line | the body, `application/json` | `structuredContent`, mirrored in `content` |
| Outcome | `ok`, `error.refused`, the code's condition | exit 0, 1, 2 | one status per condition | `isError` |
| Next step | `{operation, arguments}` | rendered to argv | rendered to a request | rendered to `tools/call` |
| Discovery | the `schema` operation | `<tool> schema` | `schema`, and a derived OpenAPI 3.1 | `schema`, and a derived `tools/list` |

Five choices carry the design:

1. **Structured mode only.** The whole envelope is the payload on every transport, as a CloudEvents structured-mode
   message is. HTTP headers and MCP `_meta` carry nothing the protocol defines. RFC 9457 problem details are not used.
2. **One input document.** Every argument has a name; position is a CLI rendering. The paging, selection and commit
   controls are reserved arguments with fixed names.
3. **The operation id is the tool name.** Words joined by `_`, so that one string is a valid MCP tool name in every
   tool-calling API, a route and a `next` target.
4. **Every HTTP operation is `POST` with a JSON body.** No argument travels in a URL (settled, 8.1).
5. **Derived surfaces.** OpenAPI and `tools/list` are generated from the catalog and checked for equality; nobody
   writes them.

To decide: the one open question of section 8 (which tool proves the MCP binding).

One finding changes the brief: MCP `2025-11-25` is no longer current. `2026-07-28` is released **(V)**; it removes the
`initialize` handshake and sessions, moves tasks into an extension with other methods, and replaces server-initiated
elicitation. The MCP binding below therefore uses only what both revisions define the same way (5.3).

## 2. Problem and requirements

A caller that knows `atip/1` can use any conforming command-line tool without reading its source. The same
tool exposed over MCP or HTTP gives that caller nothing to rely on: the team's CLI tool's MCP server returns failures as
text and puts a shell command line in `next` (4.2), and the team's HTTP product must offer one contract as an HTTP API,
MCP tools and a CLI (4.3).
`atip/1` cannot be extended to cover them, because its core members are command-line facts: `next[].argv`,
`error.field` `--option`, `exit` in the registry, operands by position.

The structural shape is one abstract service model (operations with typed input, output, errors and behaviour marks) and
several wire protocols derived from it by fixed rules. Smithy, CloudEvents and gRPC transcoding solved this shape.

| Kind | Requirement |
|---|---|
| Functional | The same operation, input, envelope, error code and next step on all three transports. |
| Functional | Everything `atip/1` L2 can express stays expressible on the CLI. |
| Functional | OpenAPI and `tools/list` are produced from the self-description, never written. |
| Quality | A caller needs the binding rules and the catalog, and nothing tool-specific, to follow a `next` step. |
| Quality | One checker verifies each binding from outside, and that two bindings of one tool agree. |
| Constraint | Clean cutover: no member, flag or code of `atip/1` is kept as an alias; a build declares one contract. |
| Constraint | External standards at the edges; a format of our own only where none carries the meaning. |
| Non-goal | A resource-oriented REST style, a general API description language, authentication, transport security. |
| Non-goal | A fourth binding now (gRPC, A2A). The core must only leave room for one. |

Scale and lifetime are assumed: tens of tools, up to about 300 operations each (the team's CLI tool lists 288 tree entries
today), callers that are agents and generated clients, and a lifetime of years in which `2.x` minors only add.

## 3. Precedents: the method we borrow, the content we leave

| Precedent | What it solved | We take | We reject, and why |
|---|---|---|---|
| **CloudEvents 1.0.2**, core and HTTP binding **(V)** | One event model over HTTP, Kafka, AMQP. | A core that defines attributes and meaning with no transport, and one binding document per transport that only maps. Structured content mode: metadata and data together in the body, so the same document crosses hops and protocols. `specversion` on every message (`meta.contract`). | Binary mode (data in the body, attributes in headers): it splits the envelope across two channels and `next`, `warnings` and `page` do not fit header fields. Batched mode over HTTP. The CloudEvents envelope as our stream event: an operation's events are not broker events. |
| **Smithy 2.0**: `restJson1`, `awsJson1_1`, `error`, `httpError`, `retryable`, `readonly`, `idempotent`, `idempotencyToken`, `paginated` **(V)** | One model, several protocols selected by a protocol trait. | Behaviour stated on the model, not on a protocol: fault class and retryability on the error, read-only and idempotent on the operation, the idempotency token as a marked input member, pagination tokens as named members. `awsJson1_1` as the shape of the HTTP binding: every request is `POST`, the body is the input structure, the error is identified by a name in the body. OpenAPI produced from the model. | `restJson1`'s per-operation `http` trait (method, URI labels, query and header bindings): it makes every operation a design decision and gives four places an argument can travel. A per-error `httpError` number: our status follows the code's condition, never a call site. The Smithy IDL itself: it has no envelope, next step or preview. |
| **AIP-193** errors **(V)** | Uniform machine-readable errors across Google APIs. | A small canonical code plus a stable `(reason, domain)` pair that code branches on, a message that may change, typed details (`BadRequest.FieldViolation.field`). Ours: condition, `code`, `reason`, with `meta.tool` as the domain. | A separate `domain` member (the envelope always carries `meta.tool`). `google.rpc.Status` and `Any` details. |
| **AIP-158** pagination **(V)** | Paging that can be added to any list. | An opaque token; absence of the next token is the only end signal; other arguments stay the same between pages or the request is refused. | Silently coercing an oversized page size (1.x refuses a value outside its domain), `skip`, an estimated total. |
| **AIP-161, AIP-157** field masks **(V)** | Partial responses. | Dot paths relative to the record; a field or one of its subfields. Annex F already is this, plus `[]` and map keys. | View enums as the main pattern; the mask in a side-channel header; `*`. |
| **AIP-163** `validate_only` **(V)** | Seeing the result before making a change. | A preview runs every check the real request would and fails where it would fail. | Preview as an opt-in flag for destructive work: 1.x previews by default and binds the commit to a digest, which is stronger. |
| **AIP-151, AIP-152** long-running operations and jobs **(V)** | Work that outlives the request. | Start returns at once with a handle; a status read reports the work; a failure to start is an ordinary error and a failure during the work is reported by the status read; a uniform state on every status answer. | A mandatory generic Operations service (`GetOperation`, `ListOperations`), and a job resource with five standard methods: the tool's own status operation is named in the catalog instead. `google.longrunning.Operation` and `Any`. |
| **AIP-155** request ids **(V)** | Safe retries. | A caller-chosen key guarantees idempotency; a duplicate returns the first answer. | UUID as the only format. |
| **AIP-127** HTTP transcoding **(V)** | An RPC presented over HTTP by rule. | The idea that method, route and body come from the definition by rule, so nothing is hand-written. | Resource paths with variables, `GET` with fields spread over path and query, `additional_bindings`: several request forms for one operation. |
| **gRPC status codes** and `google/rpc/code.proto` **(V)** | A fixed vocabulary every service shares, with retry guidance and a documented HTTP mapping. | The vocabulary idea (already the conditions of 1.x 7.2) and the HTTP mapping in `code.proto` as the starting point of table T3. | Integer codes; the seventeen codes as they are (`STALE`, `EXPIRED`, `CORRUPT` and `INCOMPLETE` name a caller action that no single gRPC code names). |
| **RFC 9457** problem details **(V)** | A common error body for HTTP APIs that have none. | Its rules of use: the status code and the body agree; a machine identifier apart from the human text; consumers ignore unknown members. | The format. Section 4 says problem details exist "not to replace existing domain-specific formats". Ours exists on stdout and in MCP before HTTP; a second error document would give HTTP callers two primary identifiers (`type` URI and `code`) and no place for partial `data` or `meta.next`. |
| **RFC 9110** semantics **(V)** | Statuses and method properties a client acts on without knowing the server. | The status meanings behind T3 (202, 400, 401, 403, 404, 409, 413, 500, 501, 503, 504), `WWW-Authenticate` with 401, `Allow` with 405, safe and idempotent as properties (our `effect` and `idempotency`). | Method as the verb of a resource (`PUT`, `DELETE`): operations are verbs under noun groups, not representations at a URL. Conditional request headers for the plan digest: the plan is not the representation at the route. |
| **JSON:API 1.1** **(V)** | A uniform document shape for HTTP APIs. | `source.pointer`, a JSON Pointer naming the member at fault (our `error.field`); sparse fieldsets as comma lists of names; `data` and `errors` kept apart. | The resource object model, `links`, its media type. |
| **OpenAPI 3.1.1** **(V)** | Describing an HTTP API to tools. | A derived artifact: generated from the catalog, served, compared. JSON Schema 2020-12 is its schema dialect, so our schemas go in unchanged. | OpenAPI as the source of truth: it cannot state effect classes, conditions, preview or next steps. 3.2.0 **(V)** adds `query` and `itemSchema`; we stay on 3.1 until tools read 3.2 (8.1). |
| **MCP `2025-11-25`** tools, progress, pagination, tasks **(V)** | Tools a model can discover and call. | `tools/list` with `inputSchema` and `outputSchema`; annotations as hints; `structuredContent` with the same JSON in a text block; `isError` for failures a model can correct, protocol errors for an unknown tool; `notifications/progress` tied to the caller's token; opaque cursors. | Tasks as specified there (experimental, since redesigned). Elicitation and sampling for missing arguments: a tool never asks mid-request (1.x 5.4). |
| **MCP `2026-07-28`** **(V)** | The same, stateless. | Its direction confirms ours: no session, a list that does not vary per connection, explicit handles as ordinary arguments, a deterministic `tools/list` order. | The Tasks, Skills and Events extensions in 2.0 (5.2.9, 5.3). |
| **JSON-RPC 2.0** **(V)** | A minimal request and response frame. | Parameters by name in one object; an error object whose `data` may carry ours; notifications for progress. | Integer error codes as a registry, positional parameters, batches. It reaches us only through MCP. |
| **IETF Idempotency-Key** draft-09 **(V)**, an active Internet-Draft | The same as AIP-155, as a header. | The key bound to a payload fingerprint; distinct answers for a reused key with another payload and for a request still in flight. | The header: an unfinished draft, and a second place for an argument. |

Tool-name limits decide the id (5.2.2): the Anthropic Messages API accepts `^[a-zA-Z0-9_-]{1,128}$` **(V)** and OpenAI
function names are letters, digits, `_` and `-`, at most 64 **(V)**, while MCP itself also allows `.` **(V)**.

**Standards at each boundary.**

| Boundary | Standard | Support |
|---|---|---|
| Every document | JSON (RFC 8259), I-JSON numbers (RFC 7493), JSON Schema 2020-12, JSON Pointer (RFC 6901), JCS (RFC 8785) for digests | Native, as in 1.x |
| HTTP semantics | RFC 9110 | Native |
| HTTP description | OpenAPI 3.1 | Derived artifact, MUST at L1 |
| HTTP discovery | `/.well-known/api-catalog`, RFC 9727 **(V)** | SHOULD; no well-known name of our own |
| HTTP streams | Server-sent events, WHATWG HTML **(V)** | Native |
| HTTP errors | RFC 9457 | Declined; an edge can derive it from the envelope |
| HTTP idempotency, async preference | Idempotency-Key draft, `Prefer: respond-async` (RFC 7240) **(V)** | Declined; both are reserved arguments |
| MCP | Tools, progress and protocol errors as `2025-11-25` and `2026-07-28` both define them | Native |
| MCP extensions | Tasks, Skills, Events; elicitation | Declined in 2.0 |
| CLI | The argv grammar of 1.x 4.2 (RFC 5234), NDJSON | Native |
| Authentication, tracing | OAuth bearer tokens, W3C trace context | Outside the protocol; T3 and T10 map only the failure |

## 4. Internal precedents

### 4.1. `atip/1`, classified

The Class column has three values. Core moves to the core, at most renamed. CLI stays in the CLI binding. Replace is a
command-line fact in the core today; the last column names its transport-free replacement.

| `atip/1` 1.6.2 | Class | In `atip/2` |
|---|---|---|
| 1 Introduction, 2 Terms | Replace | A tool and a caller over any binding; command becomes operation, operand and option become argument, JSON mode is a CLI term |
| 3 Conformance, levels, claims | Replace | A claim names minor, binding and level (6.1) |
| 4.1.1 path words, `pathShape` | Core | The operation id and its words (5.2.2) |
| 4.1.2 a node is a group or a command | Core | `OPERATION_REQUIRED` |
| 4.2 argv grammar; 4.3 `--json`; 4.4 `--help`, `--version` | CLI | Unchanged |
| 4.5 reserved options, flag-only | Replace | Reserved and control arguments (5.2.3) |
| 4.6, Annex S1 items 1, 3, 4, 6, 7, and 8 without paths | Core | Naming and design rules for operations and arguments |
| Annex S1 items 2, 5, 9, and the path rule of 8 | CLI | Operand, long and short options, tool-wide options after a group word, relative paths |
| 5.1 compact, one document | Core / CLI | Every document is compact; "exactly one on stdout" is CLI |
| 5.2, 5.3 stderr, text mode | CLI | Unchanged |
| 5.4 a tool never prompts | Core | No transport's prompt mechanism is used (5.3 MCP) |
| 5.5 failures before the tool's code | Replace | Each binding's framing failures (T10) |
| 6.1 to 6.5 envelope, `ok`, camelCase, partial `data`, no `null` | Core | Unchanged; "`ok` exactly when exit 0" becomes T3 |
| `meta.schemaVersion`, `tool`, `toolVersion`, `contract`, `contractVersion`, `output`, `context`, `warnings`, `coverage`, `page`, `truncated`, `fields`, `x-<tool>` | Core | Unchanged; `contract` is `atip/2` |
| `meta.command` | Replace | `meta.operation` |
| 6.7 context precedence over `env` | CLI | Unchanged |
| 6.8 `meta.next` `{command, argv}` | Replace | Step `{operation, arguments}` (5.2.11) |
| 6.9 paging, 6.10 and Annex F field selection, 6.11 | Core | Flags become reserved arguments; the comma syntax of `--fields` is CLI |
| `error.code`, `reason`, `message`, `retryable`, `expected`, `received`, `suggestions`, `details` | Core | Unchanged |
| `error.field` (`--option`, a value name, `command`, `--input`, a pointer) | Replace | Always a JSON Pointer into the input document |
| `error.hint` (command line, template or prose) | Replace | Object `{text, operation, arguments, missing}` (5.2.11) |
| 7.2 code grammar and the fifteen conditions | Core | The Exit column moves to the CLI binding; `error.refused` states the class |
| 7.3 core codes | Replace | Four renamed, one added (5.2.5) |
| 7.4 registry `{code, exit, retryable, meaning, fix, reasons}` | Replace | `exit` becomes `refused` |
| 7.5 warnings and their registry, 7.6 reasons | Core | Unchanged |
| 8.1, 8.2 exit rule | Replace | Core: refused or failed; exits 0, 1, 2 are CLI |
| 8.3 when a command has run, 8.3.1, 8.3.2, 8.5 | Core | Unchanged |
| 8.4 signals, 8.6 passthrough exit | CLI | Unchanged |
| 9.1 `schema` invocation forms | Replace | The `schema` operation and its arguments (5.2.12) |
| 9.2 works without state | Core | A deployment may still require credentials |
| 9.3 to 9.5 tree, group, command documents; defaults omitted; implied options and codes | Core | `commands` becomes `operations`, `options` becomes `arguments` |
| 9.6 operands; an argument's `valueName`, `short`, `env`, `commaList`, `variadic`; value types `switch`, `count` | CLI | The `cli` member of an argument; core types are `boolean` and `integer` |
| An argument's `name`, `help`, `valueType`, `required`, `repeatable`, `default`, `defaultNote`, `possibleValues`, `domain`; Annex V | Core | `name` is the camelCase document key |
| 9.8 constraints, validators, `rejects` | Core | `rejects` are input documents |
| 9.9 outputs `report`, `stream`, `when`, `fields`, `schemaRef`, `schemaVersion`, `eventRef` | Core | Unchanged |
| Output kind `artifact`, `mediaType`; `batch` | CLI | A text-mode fact; batches are CLI only in 2.0 |
| 9.9.2 derived fragment schema, `argumentsRef`, `input.example` | Replace | One derived `Input` schema with `required` and domains; `examples` are input documents |
| `examples` as command lines | Replace | Input documents, rendered by the caller |
| 9.10 search, `x-` members | Core | Unchanged |
| 10 `--input`: sources, framing, the merge with argv, `INPUT_CONFLICT`, NDJSON, batches | CLI | `--input` carries the core input document; every operation accepts it |
| 10.5 document keys, `operands` array, numeric strings | Replace | Arguments by name; numbers are JSON numbers |
| 10.7 steps 2, 6, 7 (validate, check, then read state) | Core | The stateless checks precede any state on every binding |
| 11.1 to 11.3 effect, no effect on refusal, idempotency classes | Core | Unchanged |
| 11.4 to 11.10 preview, digest, commit, `PLAN_STALE`, dry run | Core | `commit`, `planDigest`, `dryRun` are reserved arguments |
| 12.1 to 12.3 `async`, accepted, waits | Core, extended | `meta.work` and `async.monitor` (5.2.9) |
| 12.4 operation keys, `--operation`, `OPERATION_REUSED` | Replace | `idempotencyKey`, `IDEMPOTENCY_KEY_CONFLICT` |
| 13 stream lines; NDJSON | Core; CLI | The three line types are core; the framing is per binding (T8) |
| 14 guide | Core | The operation `skills_show`; fenced invocations follow the binding |
| 15.1 to 15.6 versioning, caller tolerance | Core | Unchanged in method |
| 15.7 to 15.10 earlier minors | Dropped | `atip/2` begins at 2.0 with one text |
| 16.1, 16.2 redaction, text from others is data | Core | Unchanged |
| 16.3 to 16.5 `env`, relative paths, `--input` bounds | CLI | Unchanged |
| Annex S2 rules | Core | Rules 8 (flag shapes), 9 (short letters), 12 (examples parse as argv) and 18 (comma lists) are CLI |
| `schema/envelope`, `error`, `registry-entry`, `warning-entry`, `stream-line`, `schema-doc`, `guide` | Core | Rewritten under `https://atip.dev/2/` |
| `schema/input-document`, `batch-report` | CLI | `input-document` is replaced by each operation's derived `Input` |
| `approaches/`, `examples/` | Rewritten | Per binding; envelope examples are shared |
| `decisions/` | Unchanged | The spec still cites none |

### 4.2. The team's CLI tool: one executor, two surfaces

Observed on the installed tool at 0.107.0 through its command line and its MCP tools; the module text was read at
0.86.1 (its MCP module and its argument-parsing module).

| Aspect | Command line | MCP server | What `atip/2` fixes |
|---|---|---|---|
| Identity | `tool memory note create` | Tool `memory`, `op: "note.create"`; five tools for the domains it serves | One id, one MCP tool per operation |
| Arguments | Flags; the operand by position | `args`: options in camelCase, the operand by name | That document is the core input document |
| Controls | `--limit`, `--cursor`, `--commit --plan-digest` | `args.limit`, `args.cursor`, `args.planDigest` | Reserved arguments |
| Input schema | `tool schema memory list --json` | `args` is an untyped object; the description says to run `tool schema` | `inputSchema` derived per operation |
| Success | Envelope on stdout | The same envelope as one text block | `structuredContent` and the text |
| Failure | Envelope, exit 2 | `isError`, text lines `CODE: message`, `field:`, `expected:`, `hint:`, `next:` | The envelope |
| `error.field` | `ID` (a value name) | `ID` for the operand, `/bogus` for an unknown key | Always a pointer |
| Next step | `{command, argv}` | `next: tool memory list --since 30d --json`, a shell line inside an MCP result | A step the MCP caller can call |
| Effects | `effect` in `schema` | No annotations | Derived annotations |
| State | The harness session | A session kept per connection; `args.session` names another | An explicit handle argument, as MCP `2026-07-28` requires |

What to keep is its construction: the MCP arguments are parsed by the command line's own tree and run by the same
executor, so a document and the equivalent flags get the same answer. The core makes that the rule.

### 4.3. The team's HTTP product

The team's HTTP product holds three products on one back end: one for records, access, retrieval and delivery, and two more; its apps are `api`, `cli` and `web`, and its rules ask for external standards over formats of its own. It has no
operations yet. It needs one definition of each operation that yields an HTTP API, MCP tools and a CLI, and one checker
that shows the three agree. It is the first user of the HTTP binding and the reason retrieval queries never travel in
a URL (5.3).

## 5. Architecture

### 5.1. Shape

```
                     tool code: handler(arguments) -> envelope
                                      |
        core   operation ids . input document . envelope . conditions . catalog
                                      |
          +---------------------------+---------------------------+
   CLI binding                  HTTP binding                 MCP binding
   argv, --input                POST route, JSON body        tools/call arguments
   stdout, exit                 status, JSON body, SSE       structuredContent, isError
   schema command               schema + openapi.json        schema tool + tools/list
```

Ports and adapters. The core is the domain contract; a binding is an adapter that maps requests in and envelopes out
and may not add, drop or rename a core member. The force behind it: the contract must outlive each transport, and MCP
`2026-07-28` already removed the handshake that `2025-11-25` required. The cost is one mapping table per transport
and the discipline of keeping transport types out of the core (6.3 checks it). Considered and not used: resource
orientation, a plugin model for bindings (three known bindings do not need a registry), events between tool and
caller.

### 5.2. Core model

### 5.2.1. Terms

A **tool** claims conformance and serves **operations** through one or more **bindings**; a **caller** uses it. An
operation takes one **input document** and answers one **envelope**, or a **stream** that ends in one. A **refusal** is
a failure after which nothing changed. In the MCP binding "MCP tool" always means the MCP object; an atip tool is an
MCP server.

### 5.2.2. Operation identity and naming

```abnf
operation = word *( "_" word )          ; at most 64 characters
word      = lower *( lower / DIGIT ) *( "-" 1*( lower / DIGIT ) )
```

- The words are the path of 1.x 4.1.1: group words, then a verb; `pathShape` and the depth rule are unchanged. An id
  SHOULD be at most 48 characters, so that a host prefix still fits the 64-character limit of the strictest
  tool-calling API.
- `_` never occurs in a word, so id and words convert both ways. `.` was set aside because tool-calling APIs refuse it.
- A group is an id prefix. A request that names a group or nothing is refused with `OPERATION_REQUIRED`; an id outside
  the catalog with `OPERATION_NOT_FOUND`; both carry `expected`.
- The first words `schema` and `skills` are reserved: `schema` is the self-description operation and `skills` the
  group of the guide operation `skills_show` (5.2.12). A tool defines no other operation or group under either word.
- An argument name is the document key: `^[a-z][a-z0-9]*([A-Z][a-z0-9]*)*$`. The CLI option is derived (`forAgent`
  gives `--for-agent`), and the pattern makes the derivation reversible. No argument name ends in `Id`.

### 5.2.3. Input document

The input document is one JSON object, the **arguments**. It has no positional part and no `null` except inside a
`json` value.

| Core `valueType` | JSON value | Note |
|---|---|---|
| `boolean` | `true`, `false` | Default `false`; never required or repeatable |
| `integer`, `number` | A number | Annex V3 ranges; no numeric strings |
| `string`, `enum` | A string | `enum` has `possibleValues` |
| `path` | A string | Only where tool and caller share a file system: never in an HTTP catalog, in MCP over stdio only |
| `json` | Any value but a top-level `null` | Its domain is the Annex V profile |

A repeatable argument is an array. Each operation has one derived schema, **`Input`**: an object with
`additionalProperties: false`, one property per argument from its `valueType`, `possibleValues` and `domain`, and
`required`. It is the `inputSchema` of MCP and the request body schema of OpenAPI. Constraints and validators are not
in it; the tool enforces them and the operation document states them.

**Reserved arguments** have one meaning in every tool. An operation that offers the behaviour declares them by name;
their shapes are fixed.

| Name | Shape | Meaning | Control |
|---|---|---|---|
| `commit`, `planDigest` | boolean, string | Carry out the previewed plan (5.2.7) | Yes |
| `limit`, `cursor`, `all` | integer of at least 1, string, boolean | Paging (5.2.8) | Yes |
| `fields` | Array of field paths | Field selection (Annex F) | Yes |
| `dryRun` | boolean | Run every check and change nothing | No |
| `idempotencyKey` | string | Retry identity (5.2.6) | No |
| `wait`, `timeout` | boolean, duration string | Wait for accepted work (5.2.9) | No |

The six **control arguments** select a view or authorise an act. They are never bound by a cursor, never members of a
batch item, and on the CLI never keys of `--input` (the flag-only rule of 1.x 10.6). No operation defines an argument
named `json`, `input`, `help` or `version`.

**Processing**, on every binding: decode the request into `{operation, arguments}` (T10 lists the failures); validate
against `Input`; check `required`, domains, constraints and validators; only then read state. The first failure
answers and nothing has changed.

### 5.2.4. Envelope

`{ok: true, data, meta}` or `{ok: false, error, meta}`, with an optional partial `data` on a failure that ran, as in
1.x 6. `meta` differs in these members:

| Member | Present | Meaning |
|---|---|---|
| `contract`, `contractVersion` | Always | `"atip/2"`, `"2.0"` |
| `operation` | Once an operation resolved | Its id (was `command`) |
| `next` | Optional | Runnable steps, best first (5.2.11) |
| `work` | On an accepted answer and every answer of a monitor | `{id, state}` (5.2.9) |

### 5.2.5. Errors, conditions and registries

```json
{"code":"MEMBER_NOT_FOUND","message":"no member m-41","retryable":false,"refused":true,"field":"/member",
 "hint":{"text":"list the members of the team","operation":"member_list","arguments":{"team":"dev"}}}
```

- `refused` is required. `true` means the operation did not start and nothing changed; `false` means it ran and the
  answer is negative or incomplete. It replaces the exit status as the place this fact travels, so that an MCP caller
  has it too.
- `field` is a JSON Pointer into the input document (`/round`, `/tags/0`), `""` for the document as a whole; in a CLI
  batch `/<index>/…`.
- The code grammar, the fifteen conditions, reasons, `details` and both registries are as 1.x 7. A condition fixes
  `refused` and the default `retryable`: `FAILED`, `INCOMPLETE` and `TIMEOUT` are not refusals, the other twelve are.
- A registry entry is `{code, refused, retryable, meaning, fix, reasons}`.
- `error.code` with `meta.tool` identifies an error across tools.

A core code's name changes only where the 1.x name is false or ambiguous away from a command line.

| Code | Condition | When | 1.x name |
|---|---|---|---|
| `INPUT_INVALID` | `INVALID` | The request cannot be decoded, or the document breaks a type, requirement, constraint, domain or validator | `USAGE`, `INPUT_INVALID` |
| `INPUT_CONFLICT` | `CONFLICT` | One request gives an argument twice with different values | Same |
| `INPUT_TOO_LARGE` | `TOO_LARGE` | Over `input.maxBytes` or `input.maxItems` | Same |
| `OPERATION_NOT_FOUND` | `NOT_FOUND` | The id is not in the catalog | `UNKNOWN_COMMAND` |
| `OPERATION_REQUIRED` | `REQUIRED` | A group or nothing was named | `COMMAND_REQUIRED` |
| `AUTHENTICATION_REQUIRED` | `REQUIRED` | No valid credential; reasons `MISSING`, `INVALID`, `EXPIRED` | New |
| `PLAN_STALE` | `STALE` | The recomputed plan has another digest | Same |
| `CURSOR_INVALID` | `INVALID` | A cursor of another operation, other arguments or another caller | Same |
| `IDEMPOTENCY_KEY_CONFLICT` | `CONFLICT` | The key was used with another payload | `OPERATION_REUSED` |
| `BATCH_INCOMPLETE` | `INCOMPLETE` | A CLI batch stopped during execution | Same |
| `INTERNAL` | None; not a refusal | A bug in the tool | Same |
| `UNVERIFIABLE` | None; not a refusal | A check examined nothing | Same |

A tool may still use finer codes of its own in place of `INPUT_INVALID` (1.x 7.3.2). Reserved reasons of
`INPUT_INVALID`: `SYNTAX` (the request frame: argv, method, media type), `NOT_JSON`, `NOT_OBJECT`, `EMPTY`,
`UNKNOWN_ARGUMENT`, `MISSING_ARGUMENT`, `INVALID_VALUE`, `CONSTRAINT`, `CONTROL_IN_DOCUMENT`, and on the CLI
`UNREADABLE`, `STDIN_TTY`, `BATCH_UNSUPPORTED`.

Warnings are unchanged: `meta.warnings` items with codes from the warning registry.

### 5.2.6. Effects and idempotency

`effect` (`read`, `write`, `destructive`), `effectNote` and the idempotency classes (`replay-safe`, `content-keyed`,
`appends`, `once`) are as 1.x 11.1 to 11.3. A refusal, a preview, a dry run and `schema` make no effect.

`idempotencyKey` is 1.x 12.4 under a name that no longer collides with "operation": scoped to tool, operation,
resolved context and, where there is one, the authenticated caller; bound to the payload (the normalised arguments
without the key); reserved before the work. The same payload returns the first answer; another payload is refused with
`IDEMPOTENCY_KEY_CONFLICT`; an outcome that cannot be reconciled is refused with the tool's own `…_REQUIRED` code.

### 5.2.7. Preview and commit

Unchanged in meaning from 1.x 11.4 to 11.9. A destructive operation without `commit` computes the plan, changes
nothing and answers `data.planDigest`, `data.effects` and `data.committed: false`; `meta.next[0]` is the same operation
with the same arguments plus `commit: true` and `planDigest`. With both, the tool recomputes: another digest is refused
with `PLAN_STALE` and `next` leads with the preview. `commit` and `planDigest` require each other. Nothing else
authorises a destructive act, on any binding.

### 5.2.8. Paging and field selection

As 1.x 6.9, 6.10 and Annex F. `meta.page` is `{returned, nextCursor, total}`; `nextCursor` is present exactly when more
follows, and then `meta.next` holds the same step with `cursor`. A cursor is opaque and bound to every argument that is
not a control argument and, where there is one, to the authenticated caller. `fields` is an array of Annex F paths; the
answer lists the kept paths in `meta.fields` and validates against the projected schema.

### 5.2.9. Accepted work

An operation that does not finish its work declares `async: {monitor: "<operation id>"}`. The monitor is the tool's own
`read` operation that reports or waits for that work.

- The accepted answer is a success with `meta.work: {id, state: "working"}`, and `meta.next[0]` is the monitor step with
  `wait: true`. It never presents the work as done.
- Every monitor answer carries `meta.work`. `state` is `working`, `done`, `failed` or `cancelled`; a caller treats an
  unknown value as `working`.
- Without `wait` the monitor is a read of the state: it succeeds in every state, and the caller learns how the work
  ended from `state`, never from `ok`. With `wait: true` its own outcome is the work's.

| `meta.work.state` | Monitor without `wait` | Monitor with `wait: true` |
|---|---|---|
| `working` | Success | Held until the work ends or `timeout` runs out; then a failure with the tool's `…_TIMEOUT` code, retryable, `refused: false`, `state` still `working`, the same step in `next` |
| `done` | Success; `data` is the work's report | The same success |
| `failed`, `cancelled` | Success: the read succeeded, and `state` reports the ending | A failure with the tool's registered code for that ending, of condition `FAILED` or `INCOMPLETE`, `refused: false` |

A work id the tool does not know is refused with the tool's `…_NOT_FOUND` code, with or without `wait`. Table T7 gives
the exit, status and `isError` of each row. No generic operations service is added, and work is not mapped to MCP
tasks (5.3).

### 5.2.10. Streams

A `stream` output is a `start` line, `event` lines whose `data` follows `eventRef`, and an `end` line whose `result` is
an envelope, as 1.x 13 with `operation` in place of `command`. A stream without `end` was cut off: the caller assumes
neither rollback nor resumption. A refusal before the stream begins is an ordinary failure answer.

### 5.2.11. Next steps and hints

One shape, the **step**:

```json
{"operation":"purge","arguments":{"before":"2020-01-01","commit":true,"planDigest":"sha256:9f2c…"},
 "reason":"commit the plan"}
```

- `meta.next` lists steps a caller can run as they stand, best first, on success and failure.
- `error.hint` is `{text, operation, arguments, missing}` with at least `text` or `operation`. `text` is one sentence
  for the reader. `missing` names the arguments the tool could not fill; a caller never runs a step that has it.
- A step validates against the target's `Input` once `missing` is supplied. It holds no secret and no text from other
  people or systems.
- No answer contains an invocation in a transport's syntax. Table T9 says how a caller renders a step.

### 5.2.12. Self-description

`schema` is a core `read` operation, offered on every binding and answering without state.

| Arguments | Answer `data.kind` |
|---|---|
| None | `tree`: `binding`, `level`, `pathShape`, shared `arguments`, and `operations` entries `{operation, summary, kind, effect}` |
| `operation` (an id or a group) | `operation` or `group` |
| `operation`, `schemas: true` | `schemas`: the JSON Schemas the document's refs reach, `Input`, and `rejects` |
| `errors: true`, `error`, `warnings: true`, `warning` | The registries or one entry |
| `search` | A ranked `tree` (optional) |

An operation document holds `summary`, `effect`, `idempotency`, `effectNote`, `async`, `arguments`, `constraints`,
`validators`, `errors`, `outputs`, `input: {maxBytes}` and `examples`. The 1.4 rules stay: members at their default are
absent, shared arguments are defined once in the tree, and implied codes are not listed (`INPUT_*`, `OPERATION_*`,
`AUTHENTICATION_REQUIRED`, `INTERNAL`, and the core code of each reserved argument the operation offers). `examples`
are complete input documents. An argument's command-line facts sit in one member that the other bindings ignore and
that the catalogs they serve leave out:

```json
{"name":"finding","help":"The finding to close","required":true,"cli":{"position":0}}
```

`cli` holds `position` (which makes the argument an operand), `variadic`, `short`, `valueName`, `env`, `commaList` and
`count`.

The catalog a binding serves describes exactly the operations reachable through that binding:

- `schema`, and `skills_show` at L2, are ordinary entries of `tree.operations` with operation documents of their own,
  so OpenAPI and `tools/list` stay pure functions of the catalog.
- An operation with a `path` argument is left out of the catalog of a binding without a shared file system: always
  on HTTP, and on MCP unless the server runs over stdio. It stays reachable on the CLI.
- A deployment may require credentials for `schema` and may leave out operations the caller is not authorised for.
  Nothing else filters a catalog.

Both derived surfaces are pure functions of the catalog, in catalog order, and the checker regenerates them.

| OpenAPI 3.1 document | MCP `tools/list` entry |
|---|---|
| One path per operation with one `post`; `operationId` is the id; `summary`; `x-atip-effect`, `x-atip-idempotency` | `name` is the id; `description` is `summary`, then `effectNote` on a new line |
| Request body: `Input` | `inputSchema`: `Input` |
| Response 200, or 202 for an `async` operation: the success envelope with the output's schema as `data`; one response per status the operation's codes map to: the failure envelope | `outputSchema`: one object schema with `ok`, `data`, `error` and `meta`, the output schemas under `$defs`; for an output with `fields`, no `required` in its cut nodes |
| A stream output: 200 with `text/event-stream` and `x-atip-stream` naming `eventRef` | `annotations` from `effect` and `idempotency` (T3b) |
| `info.version` is the tool version; `x-atip` holds contract, minor and level | No `title`, no `execution` |

### 5.2.13. Versioning and caller tolerance

`meta.contract` is `atip/2` and `contractVersion` the declared minor; the classes of change are those of 1.x 15.1, and
the published schemas live under `https://atip.dev/2/`. A caller ignores unknown members, never infers that what it did
not understand is done or safe, refuses a document of another `contract`, and reads an unknown code by `refused`,
`retryable` and its condition; the unknown-value table of 1.x 15.4 stays, with `meta.work.state` added (5.2.9). One
build declares one contract on every binding it serves.

### 5.2.14. Security

- Credentials never travel as arguments on HTTP or MCP; they arrive through the transport's authentication. A missing,
  invalid or lapsed one is `AUTHENTICATION_REQUIRED`.
- No argument travels in a URL, so none reaches an access log or a browser history.
- 1.x 16.1 and 16.2 hold on every binding: no secret in `error`, `meta` or a step, and text from other people and
  systems is data. Over MCP a model reads the answer, so this rule is the tool's defence against injected instructions.
- Cursors, idempotency keys and work ids are scoped to the authenticated caller.
- `input.maxBytes` bounds every request body and every `--input`.

### 5.3. Bindings

> Superseded for MCP by [decisions/D50](../decisions/D50-mcp-umbrella-tools.md): the MCP binding serves three umbrella tools by effect (`read`, `write`, `destructive`), not one tool per operation. The MCP rows below are history.

`{base}` is the URL prefix a deployment serves the tool under. The contract version is in the envelope, never in the
URL.

**T1. Operation.**

| Core | CLI | HTTP | MCP |
|---|---|---|---|
| `finding_close` | `<tool> finding close` | `POST {base}/finding/close` | `tools/call` with `name: "finding_close"` |
| A group, `finding` | Refused, `OPERATION_REQUIRED` | The same, status 400 | Not a tool: as the next row, with `OPERATION_REQUIRED` |
| Not in the catalog | Refused, `OPERATION_NOT_FOUND` | The same, status 404 | JSON-RPC error `-32602`, `data` the failure envelope |

**T2. Request parts.**

| Part | CLI | HTTP | MCP |
|---|---|---|---|
| Arguments | Flags and operands by the grammar of 1.x 4.2, or `--input <JSON\|FILE\|->` holding them by name; every operation accepts `--input` | Members of the JSON body; an empty body is `{}` | Members of `params.arguments` |
| Control arguments | Flags only: `--commit`, `--plan-digest`, `--limit`, `--cursor`, `--all`, `--fields a,b` | Members of the body | Members of `arguments` |
| `idempotencyKey`, `dryRun`, `wait`, `timeout` | `--idempotency-key`, `--dry-run`, `--wait`, `--timeout`, or keys of `--input` | Members of the body | Members of `arguments` |
| Output selection | `--json`; without it text for a person | None: always JSON, or SSE for a stream | None |
| Credentials | The tool's own login | `Authorization` | MCP authorization |
| Headers, `_meta` | Not applicable | `Content-Type: application/json` on the request; no header the protocol defines | `progressToken` only |

T3 fixes the outcome. `ok` is `true` exactly when the exit is 0, the status is 200 or 202, and `isError` is absent or
`false`. A status follows T3, and T10 for HTTP framing, and is never chosen at a call site.

| Condition or code | `refused` | CLI exit | HTTP status | MCP |
|---|---|---|---|---|
| Success | — | 0 | 200; 202 for an accepted answer | A result; `isError` false |
| `INVALID` | Yes | 2 | 400 | `isError: true` |
| `REQUIRED` | Yes | 2 | 400 | `isError: true` |
| `AUTHENTICATION_REQUIRED` | Yes | 2 | 401 with `WWW-Authenticate` | As MCP authorization says over HTTP; `isError: true` over stdio |
| `NOT_FOUND` | Yes | 2 | 404 | `isError: true` |
| `EXISTS`, `CONFLICT`, `STALE`, `EXPIRED` | Yes | 2 | 409 | `isError: true` |
| `DENIED` | Yes | 2 | 403 | `isError: true` |
| `UNSUPPORTED` | Yes | 2 | 501 | `isError: true` |
| `TOO_LARGE` | Yes | 2 | 413 | `isError: true` |
| `CORRUPT` | Yes | 2 | 500 | `isError: true` |
| `UNAVAILABLE` | Yes | 2 | 503; `Retry-After` when the tool knows it | `isError: true` |
| `FAILED`, `INCOMPLETE`, `INTERNAL`, `UNVERIFIABLE` | No | 1 | 500 | `isError: true` |
| `TIMEOUT` | No | 1 | 504 | `isError: true` |

- A 4xx or 5xx does not say whether anything changed; `error.refused` does.
- The statuses follow `google/rpc/code.proto` where it has an equivalent (`STALE` as `ABORTED`, `CORRUPT` as
  `DATA_LOSS`). A rate limit is `UNAVAILABLE` and answers 503, not 429: one status per condition, and a reason never
  changes it.
- A check whose negative verdict is its ordinary result may report it in `data` with a success, as 1.x 7.2.2 already
  allows. A tool served over HTTP should, because a `…_FAILED` answer is a 500 on every dashboard.
- Every failure a model can correct is a tool result, as MCP asks; a JSON-RPC error is used only where T1 and T10 say.

**T3b. MCP annotations.**

| `effect` | `readOnlyHint` | `destructiveHint` | `idempotentHint` |
|---|---|---|---|
| `read` | `true` | Absent | Absent |
| `write` | `false` | `false` | `true` unless `idempotency` is `appends` |
| `destructive` | `false` | `true` | `true` unless `idempotency` is `appends` |

`openWorldHint` is never emitted: the core holds no such fact, and MCP's default (`true`) is the careful reading.

**T4. Envelope.**

| | CLI | HTTP | MCP |
|---|---|---|---|
| Where | stdout: one compact document and a newline, with `--json` | The response body, compact, `Content-Type: application/json`, on success and failure | `structuredContent`: the envelope. `content`: one text block holding the same JSON |
| Other channels | stderr: progress at most | No protocol header | `_meta`: nothing |
| A person's view | Text mode, outside the protocol | None | The host's rendering |

The HTTP failure body is the atip envelope, not RFC 9457: the same failure document is validated by one schema on
three transports; a failure that ran carries partial `data` and every failure carries `meta`, for which problem details
have no members; and RFC 9457 names a problem by a `type` URI where callers branch on `code`. A deployment that must
emit `application/problem+json` at its edge can derive it (status, the registry `meaning` as `title`, `message` as
`detail`, the envelope as extension members); that is outside the binding.

**T5. Preview and commit.**

| Step | CLI | HTTP | MCP |
|---|---|---|---|
| Preview | The operation without `--commit`; exit 0 | The body without `commit`; 200 | The call without `commit`; a result |
| Commit | `--commit --plan-digest <DIGEST>` | `"commit": true, "planDigest": "…"` in the body | The same two in `arguments` |
| Stale plan | Exit 2, `PLAN_STALE` | 409, `PLAN_STALE` | `isError`, `PLAN_STALE` |

No `If-Match`, no confirmation prompt, no elicitation. A host may still ask its user before a call whose tool has
`destructiveHint`, and that includes the preview.

**T6. Paging and field selection.**

| | CLI | HTTP | MCP |
|---|---|---|---|
| Ask | `--limit 20 --cursor <C> --fields a,b.c` | `"limit": 20, "cursor": "…", "fields": ["a","b.c"]` | The same in `arguments` |
| Answer | `meta.page`, `meta.fields`, and the next-page step | The same; no `Link` header | The same; MCP's own `nextCursor` belongs to `tools/list` only |
| Bad cursor | Exit 2, `CURSOR_INVALID`, `field` `/cursor` | 400 | `isError` |

**T7. Accepted work.**

| | CLI | HTTP | MCP |
|---|---|---|---|
| Start | Exit 0, the accepted envelope | 202, the accepted envelope | A result, the accepted envelope |
| How to ask | The monitor operation; `--wait --timeout 30s` to wait | `POST` to the monitor's route; `wait` and `timeout` in the body hold the request up to `timeout` | A call of the monitor tool; with `wait`, `notifications/progress` while it waits, if the caller sent a token |
| Without `wait`, any state | Exit 0, a success | 200, a success | A result, `isError` false |
| With `wait`, state `done` | Exit 0 | 200 | A result, `isError` false |
| With `wait`, state `failed` or `cancelled` | Exit 1, the tool's `…_FAILED` or `…_INCOMPLETE` code | 500 | `isError: true` |
| With `wait`, time ran out | Exit 1, the tool's `…_TIMEOUT` code, retryable | 504 | `isError: true`, retryable |
| An unknown work id | Exit 2, the tool's `…_NOT_FOUND` code | 404 | `isError: true` |

- HTTP: the monitor's route is the status monitor that RFC 9110 expects a 202 to point to; the pointer is
  `meta.next[0]`. There is no `Location` header, because a step is a `POST` with a body.
- MCP: tasks are not used in 2.0. They were experimental in `2025-11-25` and became an extension with other methods in
  `2026-07-28`; host support varies; and a task's result must have the shape of the original call's result, which a
  monitor's report is not. The monitor tool works on every host. A later minor can add a tasks mapping without changing
  the core.

**T8. Streams.**

| | CLI | HTTP | MCP |
|---|---|---|---|
| Frame | NDJSON on stdout: `start`, `event`, `end` | 200, `Content-Type: text/event-stream`; one SSE event per line, `event:` the line's `type`, `data:` the line as compact JSON | No frame: the call's result is the `end` line's envelope |
| Events | One line each | One SSE event each; no `id:`, no resumption | `notifications/progress` when the caller sent `progressToken`: `progress` the event count, `message` the event's `data` as compact JSON |
| Outcome | The exit is the end result's | The status is already 200; the `end` event's envelope decides | `isError` from the end result |
| Refused before the start | One failure envelope, exit 2 | A JSON failure response with its status | `isError` |

**T9. Rendering a step** `{operation, arguments}`.

| Binding | The caller sends |
|---|---|
| CLI | `<tool>`, the words of the id, each control argument as a flag (`--commit`, `--plan-digest=<v>`, `--limit=<n>`, `--cursor=<v>`, `--all`, `--fields=<a,b>`), then `--input=<the other arguments as compact JSON>` when any remain, then `--json` |
| HTTP | `POST {base}/<words joined by "/">` with the arguments as the body |
| MCP | `tools/call` with `name` the id and `arguments` the arguments |

The CLI rendering needs no catalog, which is why every operation accepts `--input`. In text mode a tool prints its
next steps as command lines by the same rule; that text is outside the protocol.

T10 lists the framing failures. Each still answers a failure envelope where the binding can carry one.

| Situation | CLI | HTTP | MCP |
|---|---|---|---|
| The frame does not parse | Exit 2, `INPUT_INVALID`, reason `SYNTAX` | 400, `INPUT_INVALID`, reason `NOT_JSON` or `NOT_OBJECT` | JSON-RPC `-32700` or `-32600`, from the MCP library |
| Wrong method; wrong media type; a query string on an operation route | — | 405 with `Allow: POST`; 415; 400; each `INPUT_INVALID`, reason `SYNTAX` | — |
| A document over `maxBytes` | Exit 2, `INPUT_TOO_LARGE` | 413 | `isError`, `INPUT_TOO_LARGE` |
| An unknown argument, a wrong type, a missing required argument | Exit 2, `INPUT_INVALID` with its reason | 400 | `isError`: a model can correct it |
| No envelope can be built | A non-zero exit, stdout empty | 500 with any body | JSON-RPC `-32603` |

**T11. Discovery.**

| | CLI | HTTP | MCP |
|---|---|---|---|
| Authoritative | `<tool> schema [OPERATION] [--schemas \| --errors \| --error <CODE> \| --warnings \| --warning <CODE> \| --search <TASK>] --json` | `POST {base}/schema` | The tool `schema` |
| Derived | — | `GET {base}/openapi.json`; a `service-desc` link in `/.well-known/api-catalog` (SHOULD) | `tools/list` |
| Pointer for agents | The first line of the root `--help` names `schema` (and `skills show` at L2) | `info.description` of the OpenAPI document names `schema` | The server `instructions` name the tools `schema` (and `skills_show` at L2) in their first line |
| Guide | `<tool> skills show [NAME]` | `POST {base}/skills/show` | The tool `skills_show` |

The binding uses `tools/list`, `tools/call`, `inputSchema`, `outputSchema`, `annotations`,
`structuredContent`, `content`, `isError`, `notifications/progress` and JSON-RPC errors, which `2025-11-25` and
`2026-07-28` define alike. Handshake or per-request metadata, `resultType`, list caching and transport headers belong
to the MCP library a tool uses. A server keeps no session for the protocol. One MCP tool stands for one operation: the
`{op, args}` form of 4.2 cannot carry per-operation annotations or schemas. A tool with hundreds of operations chooses
which ones its MCP catalog lists.

### 5.4. One exchange on three transports

The step `{"operation":"purge","arguments":{"before":"2020-01-01"}}`, then its commit:

```
CLI    canon purge --input='{"before":"2020-01-01"}' --json                               exit 0
       canon purge --commit --plan-digest=sha256:9f2c… --input='{"before":"2020-01-01"}' --json
HTTP   POST {base}/purge   {"before":"2020-01-01"}                                        200
       POST {base}/purge   {"before":"2020-01-01","commit":true,"planDigest":"sha256:9f2c…"}
MCP    tools/call {"name":"purge","arguments":{"before":"2020-01-01"}}                    isError false
       tools/call {"name":"purge","arguments":{"before":"2020-01-01","commit":true,"planDigest":"sha256:9f2c…"}}
```

All six answer the same envelope apart from values that differ between any two runs. A person may still type
`canon purge --before 2020-01-01`.

### 5.5. Quality

| Concern | Mechanism |
|---|---|
| Reliability | A reply lost after the effect: `idempotencyKey` returns the first answer. A cut stream or connection: no `end` means failed, with no rollback assumed. An unknown outcome: the tool's `…_REQUIRED` code and a durable read step. A wait that runs out: `…_TIMEOUT`, retryable, the same step in `next`. A stale plan: `PLAN_STALE`, nothing changed. A partial batch: `BATCH_INCOMPLETE` with per-item status. Detection is always the envelope, and recovery is always `meta.next`. |
| Extensibility | A new operation appears on three surfaces with no binding work. A new binding is one document holding tables T1 to T11 and one checker driver; the core does not change. Tool extensions stay in `x-<tool>` members. |
| Evolvability | Hard to reverse, and therefore fixed here: the id grammar, structured mode, the reserved names, `refused`, T3, the HTTP method. Cheap to change later: an MCP tasks mapping, the OpenAPI version, rate-limit signalling. Automatic checks: derived surfaces equal the derivation; two bindings of one tool agree; zod and JSON Schema give one verdict on every example (decisions/D47). |
| Decoupling | Dependencies point inward: binding code imports the core, never the reverse. The handler signature is `arguments -> envelope` with no transport type. A binding can be released, replaced or dropped alone. What stays shared, deliberately: the catalog. |

### 5.6. Alternatives considered

> Superseded for MCP by [decisions/D50](../decisions/D50-mcp-umbrella-tools.md). The rows on one MCP tool per operation and on the `{op, args}` form are history.

| Alternative | Why not |
|---|---|
| Extend `atip/1` with MCP and HTTP profiles in a minor | `next[].argv`, `error.field`, registry `exit` and positional operands are core members there; changing a member's meaning is a major (1.x 15.1), and an MCP caller would still receive a command line. |
| HTTP in binary mode: bare `data` as the body, `meta` in headers, RFC 9457 for failures | Two document shapes per operation and two validators; `meta.next` in a header; the checker and every caller branch on transport. |
| A resource-oriented HTTP binding by AIP-127 transcoding | A route needs a plural noun and a resource id that the catalog cannot supply by rule; the standard verbs differ between tools; one operation gets several request forms. |
| Adopt Smithy, TypeSpec or OpenAPI as the model and generate the CLI and MCP | None of them states effect classes, conditions, preview and commit or next steps; we would extend them with as many traits as the core has rules, and still write the bindings. |
| One MCP tool per group taking `{op, args}`, or one generic `call` tool | No per-operation `inputSchema`, `outputSchema` or annotations, so a host cannot tell a read from a destructive act. |
| Map accepted work to MCP tasks | See T7. |
| `.` as the id separator | Refused by the tool-calling APIs that hosts hand MCP tools to. |

## 6. Conformance and levels

### 6.1. Claims and levels

A claim names the minor, the binding and the level: "ATIP 2.0 HTTP L1". A tool makes one claim per binding it serves,
and the tree declares `binding` and `level`. Levels are cumulative and mean the same on each binding.

| Level | Core | CLI adds | HTTP adds | MCP adds |
|---|---|---|---|---|
| **L0** | Envelope, error object, registries, the outcome rule, versioning, security | `--json`, stdout and stderr, exits, no prompt | T3 statuses, T4 body, T10 | T3 result mapping, T4, T10 |
| **L1** | Operation ids, the input document and its checks, `schema`, steps that resolve and run, paging and field selection where offered | The argv grammar, `--input` on every operation, the reserved flags, the design rules, the `--help` line | T1 routes, T2, `openapi.json` equal to the derivation | `tools/list` equal to the derivation, T3b, the `instructions` line |
| **L2** | Preview and commit, dry run, idempotency keys, accepted work, streams, the guide | Batches where offered, NDJSON, `skills show` | 202 and the monitor, SSE | Progress notifications, `skills_show` |

A rule never requires a feature of a higher level, and conformance is defined by the spec alone (1.x 3.3, 3.7).

### 6.2. The checker

`atip check` keeps its model: it drives a built tool from outside and reports evidence. It gains a **driver** per
binding with one interface, "send a step, receive an envelope or stream lines plus the transport facts", and each core
check is written once against it.

- Target: `atip check --bin <BINARY> --binding <cli|http|mcp>`. For `http` and `mcp` the fixture's `serve` entry gives
  the arguments that start the binary as a server and the sign that it is ready; the checker starts it once per
  sequence in a fresh copy of the fixture state, so the effects check still compares snapshots. A deployed URL can
  only be smoke-tested in the interface mode.
- The fixture's invocations become steps; the CLI driver renders them by T9, and separately exercises the flag form.

| Group | Checks | Bindings |
|---|---|---|
| Envelope | Schema-valid, no `null`, compact, contract and minor on every document | All |
| Outcome | `ok` against T3; `refused` and `retryable` equal the registry and the condition; no `data` on a refusal; a refusal changes nothing | All |
| Registry | Shapes, the code grammar, core codes present with their class, every emitted code, reason and warning registered | All |
| Catalog | The tree and every operation document valid; the Annex S2 rules; `Input` equals the derivation; examples valid; `schema` answers without state, the same bytes twice | All, L1 |
| Input | An unknown argument, a wrong type, a missing required argument, each domain bound, each constraint, each validator `rejects`, a control argument in a document; stateless checks before state | All, L1 |
| Steps | Every `next` entry resolves, validates against `Input` and runs through the driver; no step with `missing` in `next`; hint shape | All, L1 |
| Paging, fields | `limit: 1`, the next-page step, a cursor with changed arguments, projection against the projected schema | All, where offered |
| Destructive | Preview, the commit step, a digest changed by one character, half a commit, the effects happened | All, L2 |
| Idempotency, work, stream, guide | A repeated key, a concurrent pair, another payload; accepted then the monitor driven to done, failed and timeout; start, events, end; the guide and its invocations | All, L2 |
| CLI only | The argv grammar, JSON mode despite a parse failure, one document on stdout, stderr, exits, no prompt on a terminal, no switch by environment, the help line, `--help --json` refused, text-mode refusals, the flag form and `--input` give one answer, `INPUT_CONFLICT`, batches, comma lists | CLI |
| HTTP only | Each T3 status; `Content-Type`; 405 with `Allow`, 415, 413, 401 with `WWW-Authenticate`; a query string refused; 202 for accepted work; SSE framing and the refusal before a stream; `openapi.json` equals the derivation | HTTP |
| MCP only | `tools/list` equals the derivation (names, order, `inputSchema`, `outputSchema`, annotations); `structuredContent` is the envelope and the text block mirrors it; `isError` against `ok`; an unknown tool is `-32602` with the envelope as `data`; progress only with a token and increasing; the `instructions` line; no elicitation, sampling or input request during a call; the same answers with and without an `initialize` handshake where the server speaks both revisions | MCP |
| Parity | For a tool checked on two bindings, over the operations reachable on both (an operation one catalog leaves out, such as one with a `path` argument, is not compared): operation documents equal apart from `cli`; each fixture step answers the same envelope apart from values that vary between two runs | Any two |

Strength, results (`pass`, `fail`, `unsupported`, `unprovided`, `entailed`) and one owner per pass condition stay as
`approaches/checker.md` has them.

### 6.3. Checks inside this repository

- zod shapes and `schema/*.json` give the same verdict on every example (decisions/D47).
- The core modules of `crates/atip` and `packages/atip` import no HTTP or MCP type; a test reads the dependency lists.
- `examples/` gains one directory per binding, holding the same exchanges as recorded requests and answers.

## 7. Migration

### 7.1. What changes on the CLI wire

A clean cutover: a tool release speaks `atip/1` or `atip/2`, never both, and no old spelling is accepted.

| `atip/1` | `atip/2` |
|---|---|
| `meta.contract` `atip/1`, `contractVersion` `1.6` | `atip/2`, `2.0` |
| `meta.command: "finding close"` | `meta.operation: "finding_close"` |
| `meta.next[]: {command, argv, reason}` | `{operation, arguments, reason}` |
| `error.hint: "<tool> schema … --json"`, a template or prose | `{text, operation, arguments, missing}` |
| `error.field: "--round"`, `"ID"`, `"command"`, `"--input"` | `"/round"`, `"/finding"`, absent, `""` |
| No class on the error | `error.refused` |
| `USAGE`; `UNKNOWN_COMMAND`; `COMMAND_REQUIRED`; `OPERATION_REUSED` | `INPUT_INVALID`; `OPERATION_NOT_FOUND`; `OPERATION_REQUIRED`; `IDEMPOTENCY_KEY_CONFLICT` |
| Reasons `UNKNOWN_KEY`, `FLAG_ONLY_KEY` | `UNKNOWN_ARGUMENT`, `CONTROL_IN_DOCUMENT` |
| A login failure under the tool's own code | `AUTHENTICATION_REQUIRED` |
| `--operation <KEY>` | `--idempotency-key <KEY>` |
| `--input '{"operands":["F-12"],"round":"3"}'`, on writes at L2 | `--input '{"finding":"F-12","round":3}'`, on every operation at L1 |
| `schema finding close`; `schema --error X` | `schema finding_close`; unchanged |
| `data.kind: "command"`; `commands`; `operands` and `options` | `"operation"`; `operations`; `arguments` with `cli` |
| `valueType` `switch`, `count` | `boolean`; `integer` with `cli.count` |
| `examples`: command lines; `input.example` | `examples`: input documents |
| Registry `exit: 2` | `refused: true` |
| `async: true` | `async: {monitor}`, and `meta.work` on the answers |
| Stream `start` line `command` | `operation` |

Unchanged: `--json` and text mode, stdout and stderr, exits 0, 1 and 2, the argv grammar, the envelope's top level, the
conditions, `--commit --plan-digest`, `--limit`, `--cursor`, `--all`, `--fields`, `--dry-run`, Annexes F and V. Scripts
and hooks that read `next[].command` or `argv` must change in the same release; nothing warns them.

### 7.2. Order of work

Each step leaves the repository working. `atip/1` stays available at the tag `v1.6.2`, the crate `atip` 0.3 and the
checker 0.4 for tools that have not cut over.

| # | Work | Depends on | Result |
|---|---|---|---|
| 1 | `spec/atip-2.md` (core), `spec/binding-cli.md`, `binding-http.md`, `binding-mcp.md`; Annexes F and V carried over; Annex S split into core rules and CLI design rules; `schema/` rewritten; `examples/` per binding | This proposal | The contract can be read and its examples validated |
| 2 | `packages/atip`: the wire shapes in zod (decisions/D47), the parity test against `schema/*.json` | 1, and the zod migration of the `atip/1` shapes | TypeScript tools and the team's HTTP product can type and validate documents |
| 3 | `crates/atip`: ids, steps, the error with `refused`, `Input` derivation, catalog projection from clap, the three renderers of T9, the T3 table, the OpenAPI and `tools/list` derivations | 1 | Rust tools can build envelopes and catalogs |
| 4 | `crates/atip-check`: the driver interface, the CLI driver with the checks ported, the fake tool on `atip/2`, and `atip` itself as an ATIP 2.0 CLI L2 tool | 3 | CLI tools can be checked |
| 5 | `packages/atip`: `defineOperation` with a zod input (decisions/D47), the runner, and the CLI adapter | 2 | TypeScript CLI tools can cut over |
| 6 | canon to 2.0 CLI L2: the reference tool and the source of the examples | 4 | The first real tool on `atip/2` |
| 7 | The HTTP driver and a fake HTTP server in `atip-check`; the HTTP adapter in `packages/atip` (a fetch handler) and `crates/atip` | 4, 5 | The HTTP binding can be checked |
| 8 | The MCP driver and a fake MCP server; the MCP adapters; the parity check | 7 | The MCP binding can be checked |
| 9 | lute to 2.0 CLI. It does not speak `atip/1` today (`lute` 0.53.1 answers `lute schema --json` with a flat envelope and `E-CLI-USAGE`), so it adopts `atip/2` directly | 4 | No tool cuts over twice |

The team's CLI tool and another tool of the team speak `atip/1` and are outside the set decisions/D46 names; each stays on the `atip/1` crate and checker
until its own cutover (8.2).

### 7.3. What the team's HTTP product can build on first

1. After step 1: write the records product's operations as catalog documents (ids, arguments, effects, codes, outputs) and review
   them with the Annex S rules. Nothing else is needed for this, and it is the part that is expensive to change later.
2. After step 2: handlers of the form `arguments -> envelope`, built with the zod shapes and free of any transport.
3. After step 7: `apps/api` serves them through the HTTP adapter, with `atip check --binding http` in CI.
4. After step 8: the MCP tools and the CLI come from the same definitions, and the parity check holds the three
   together.

### 7.4. Rollback

A tool rolls back by releasing its previous version, pinned to the `atip/1` crate and checker. This repository rolls
back by tag. No release contains both contracts, so there is no second path to remove afterwards.

## 8. Open questions and risks

### 8.1. Settled: every HTTP operation is `POST`

Settled by [decisions/D49](../decisions/D49-atip-2-design.md): `POST` for every operation in `atip/2`, and no `QUERY`
form, now or as a later second form. The question was which method a `read` operation uses. Precedent is split:
`awsJson1_1`, gRPC, JSON-RPC and MCP send every call as `POST`; AIP-127 and `restJson1` use `GET` for reads. `GET`
cannot be the rule: an input document does not always fit a URL, and a retrieval query must not be logged with one.
RFC 10008 **(V)**, published in June 2026, defines `QUERY`, a safe and idempotent method with a body, which is the
exact meaning of `read`; OpenAPI 3.2.0 can describe it and 3.1 cannot. Whether clients, proxies and gateways pass
`QUERY` six months after publication could not be verified here. A caller learns that a repeat is safe from `effect`,
so only intermediaries that do not know atip lose something, and changing the method of `read` operations later would
be a major change.

### 8.2. Open: which tool proves the MCP binding

decisions/D46 names canon, lute and `atip-check` for the cutover; none of them serves MCP, and the team's HTTP product has no
operations yet. Until a real tool does, the MCP binding is tested only against the checker's fake server.

The recommendation is the team's CLI tool, after step 8. It is the one tool that already serves the same operations over CLI and MCP,
and its MCP server shows every gap section 4.2 lists. Its 288 tree entries also test how a large catalog is listed.
This stays open until that tool's owner agrees to the cutover.

### 8.3. Risks

| Risk | Effect | Containment |
|---|---|---|
| MCP changes again | The MCP binding document is revised | It uses only the tool-call members both revisions share; the core and the other bindings do not move |
| A host prefix pushes an id past 64 characters | The tool cannot be called from that host | The 48-character SHOULD, and a checker advisory |
| `--input` on every operation is new work for an L1 tool | A slower CLI cutover | The crates convert a document to argv for the tool's own parser, as the team's CLI tool does for its MCP arguments today |
| A `…_FAILED` answer is a 500 | Dashboards count domain outcomes as server errors | Report an ordinary negative verdict in `data` (T3) |
| Installed hooks and scripts read `next[].command` | They break silently at the cutover | Each tool lists its shipped readers and changes them in the same release |
| The checker grows from one driver to three | Later checker releases | Core checks are written once against the driver; the binding rows are short |
| A generic HTTP client expects REST resources or problem details | It needs the OpenAPI document or an edge mapping | The derived OpenAPI describes every route; the edge derivation of T4 |

## 9. Sources

Read in this session unless marked **(R)**. The AIPs, the Smithy pages and the MCP pages were read as the source files
of their repositories, which the published pages are built from.

| Source | URL |
|---|---|
| CloudEvents 1.0.2, core and HTTP binding | https://github.com/cloudevents/spec/blob/v1.0.2/cloudevents/spec.md , https://github.com/cloudevents/spec/blob/v1.0.2/cloudevents/bindings/http-protocol-binding.md |
| Smithy 2.0: `restJson1`, `awsJson1_1`, error and behaviour traits, HTTP bindings, protocol traits, OpenAPI conversion | https://smithy.io/2.0/aws/protocols/aws-restjson1-protocol.html , https://smithy.io/2.0/aws/protocols/aws-json-1_1-protocol.html , https://smithy.io/2.0/spec/type-refinement-traits.html , https://smithy.io/2.0/spec/behavior-traits.html , https://smithy.io/2.0/spec/http-bindings.html , https://smithy.io/2.0/spec/protocol-traits.html , https://smithy.io/2.0/guides/model-translations/converting-to-openapi.html |
| AIP-127, 136, 151, 152, 154, 155, 157, 158, 161, 163, 193 | https://google.aip.dev/127 (and the same form for each number) |
| `google.rpc.Code` with its HTTP mapping; error details; `google.api.http` | https://github.com/googleapis/googleapis/blob/master/google/rpc/code.proto , https://github.com/googleapis/googleapis/blob/master/google/rpc/error_details.proto , https://github.com/googleapis/googleapis/blob/master/google/api/http.proto |
| gRPC status codes | https://github.com/grpc/grpc/blob/master/doc/statuscodes.md |
| RFC 9457, RFC 9110, RFC 6585, RFC 7240, RFC 8288, RFC 9727, RFC 10008 | https://www.rfc-editor.org/rfc/rfc9457 , https://www.rfc-editor.org/rfc/rfc9110 , https://www.rfc-editor.org/rfc/rfc6585 , https://www.rfc-editor.org/rfc/rfc7240 , https://www.rfc-editor.org/rfc/rfc8288 , https://www.rfc-editor.org/rfc/rfc9727 , https://www.rfc-editor.org/rfc/rfc10008 |
| The Idempotency-Key HTTP Header Field, draft-09 | https://datatracker.ietf.org/doc/draft-ietf-httpapi-idempotency-key-header/ |
| JSON:API 1.1 | https://jsonapi.org/format/ |
| OpenAPI 3.1.1 and 3.2.0 | https://spec.openapis.org/oas/v3.1.1.html , https://spec.openapis.org/oas/v3.2.0.html |
| MCP `2025-11-25`: tools, schema, progress, pagination, cancellation, tasks, elicitation, changelog | https://modelcontextprotocol.io/specification/2025-11-25/server/tools , https://modelcontextprotocol.io/specification/2025-11-25/basic/utilities/tasks , https://modelcontextprotocol.io/specification/2025-11-25/changelog |
| MCP `2026-07-28`: changelog, tools, versioning, discovery, Streamable HTTP, multi round-trip requests | https://modelcontextprotocol.io/specification/2026-07-28/changelog , https://modelcontextprotocol.io/specification/2026-07-28/server/tools , https://modelcontextprotocol.io/specification/2026-07-28/basic/versioning |
| MCP extensions: Tasks (schema `2026-07-28`, stable), Skills, Events; SEP-986 tool names | https://github.com/modelcontextprotocol/ext-tasks , https://modelcontextprotocol.io/extensions/skills/overview , https://modelcontextprotocol.io/extensions/events/overview , https://modelcontextprotocol.io/seps/986-specify-format-for-tool-names |
| Tool-name rules of tool-calling APIs | https://platform.claude.com/docs/en/agents-and-tools/tool-use/define-tools , https://github.com/openai/openai-openapi |
| JSON-RPC 2.0 | https://www.jsonrpc.org/specification |
| Server-sent events; NDJSON; RFC 7464 | https://html.spec.whatwg.org/multipage/server-sent-events.html , https://github.com/ndjson/ndjson-spec , https://www.rfc-editor.org/rfc/rfc7464 |
| Internal | `spec/`, `schema/`, `approaches/`, `decisions/` of this repository at 1.6.2; the team's CLI tool at 0.107.0 (command line and MCP tools) and its source at 0.86.1; canon 0.45.0; lute 0.53.1; the team's HTTP product at `fbb2f2b` |

Examined and set aside: the MCP Events extension (subscriptions to upstream events are not an operation's stream); the
MCP Skills extension (it serves `SKILL.md` through resources, and host support is still arriving, so the guide stays
an operation); MCP elicitation and multi round-trip requests (a tool never asks mid-request); RFC 7464 JSON text
sequences (NDJSON is what 1.x tools print); `Link` headers of RFC 8288 (a step is a `POST` with a body, not a link);
the Connect protocol's `GET` form for side-effect-free calls **(R)**, which its page could not be fetched to confirm.
