---
title: Splitting `spec/` into numbered specifications
status: proposal
---

# Proposal: splitting `spec/` into numbered specifications

This is the analysis and plan by which the eight files of `spec/` (3,492 lines at `origin/main` `8efa7e8`, 2026-12-02) are
divided into 55 numbered specifications by the replacement test of `spec/ATIP-0000.md` 1.1: each specification's working
slug, the sections it takes, its level, `requirement` and `binds`, the dependency graph, the judgement calls, the order
in which they merge and the contradictions met. The owner approved the list of 55 (decision queue, 2026-12-02,
option "55개로 확정"; [decisions/D58](../decisions/D58-spec-split.md)). The list is therefore settled; the rest is the plan
the pull requests follow, and is not normative. Nothing in `spec/` moves with this file.

Sections 3, 4, 5, 6, 8 and 9 of the plan follow, with their own numbers and nothing trimmed. The plan's sections 1, 2, 7
and 10 and its appendix (a summary, the method, what stays unnumbered, what could not be determined, the citations per
file) are not carried; a reference to them below is to the plan, not to this file. The owner's questions of section 9 are
answered by that queue item: question 3 (a feature of six lines is a number of its own) by the list of 55, and questions 1, 2,
4 and 5 by the four choices of D58, which follow the recommendations given there.

## 3. The list

Rows are in merge order, and the PR column is the pull request of section 6. `depends` gives the direct dependencies; what those depend on is implied. Level and
`requirement` are read as section 9, question 2 proposes: `mandatory` means a party cannot omit the specification at
that level, `optional` that it may at every level. Line counts are of the present text. In "Takes", `core`, `cli`,
`http` and `mcp` are the four large files; F, V, S and Q are the annexes; "intro" is a heading and the text before its
first subsection.

| Slug | PR | Responsibility | Level, `requirement` | `binds` | Takes (lines) | Lines | `depends` | Registry rows it owns |
|---|---|---|---|---|---|---|---|---|
| `envelope` | 1 | The one JSON document a tool answers with, `{ok, data \| error, meta}`: its encoding and the members every `meta` carries. | L0, mandatory | tool, caller | core 5 intro (5); core 5.1–3 (11); core 5.5–8 (28). The rows of 5.6 for `work`, `next`, `warnings`, `coverage`, `page`, `truncated` and `fields` go to the specifications that define them. | 44 | none | `meta` members `contract`, `contractVersion`, `schemaVersion`, `tool`, `toolVersion`, `operation`, `output`, `context` |
| `errors` | 1 | How a failure is classified and described: the error object, the sixteen conditions, the code grammar, `refused` and `retryable`, reasons, and the entry a tool registers for each code. | L0, mandatory | tool, caller | core 5.4 (3); core 6 intro (4); core 6.1–4 (184); core 6.5 intro (2); core 6.5.1–2 (22); core 6.7 (8); S2 rule 13 (5). 6.4.1 and 6.4.3 keep only their own rows; `hint` is named and left to `steps`. | 228 | `envelope` | The 16 conditions; codes `INTERNAL`, `UNVERIFIABLE`; `meta.coverage`; registry-entry member `verdict` |
| `warnings` | 1 | How a tool reports a non-fatal finding in `meta.warnings` and registers its warning codes. | L0, optional | tool, caller | core 6.6 intro (2); core 6.6.1 (5) | 7 | `errors` | `meta.warnings` |
| `versions` | 1 | What the contract id, the declared minor, `toolVersion`, `surface` and `schemaVersion` mean, what a tool may emit beyond its minor (`x-` members), and how the published schemas are identified. | L0, mandatory | tool | core 1.4 (5); core 12.7.2 (5); core 13 intro (2); core 13.1–3 (19); core 13.5–6 (14); S1 item 5 (3) | 48 | `envelope` | Contract id `atip/2`; the `x-` member prefix; the `$id` base `https://atip.chorok.dev/2/` |
| `caller-tolerance` | 1 | How a caller reads a document that holds members or values it does not know. | L0, mandatory | caller | core 13.4 (19). The rows of the 13.4 table go to the specifications that own each member; the general rule stays. | 19 | `errors`, `versions` | none |
| `redaction` | 2 | What a tool keeps out of every answer: secrets, and the text of other people or systems in steps and hints. | L0, mandatory | tool | core 14 intro (2); core 14.1–2 (9) | 11 | `errors` | The value `"<redacted>"` |
| `caller-identity` | 2 | How a credential becomes a caller, when a request without one is refused, and what is scoped to the caller. | L0, mandatory | tool | core 14.3–4 (12). Also the credential and caller clauses of core 4.4 step 1 and of 12.2.1; the HTTP carrier sentences of 14.3 go to `http-request`. | 12 | `errors` | Code `AUTHENTICATION_REQUIRED`; reasons `MISSING`, `INVALID`, `EXPIRED` |
| `effects` | 2 | What an effect is, the three effect classes, the four idempotency classes, and which answers make no effect. | L0, mandatory | tool, caller | core 7 intro (2); core 7.1–3 (28); S2 rule 6 (3). Level: see contradiction C3. | 33 | `errors` | Values `read`, `write`, `destructive`; `replay-safe`, `content-keyed`, `appends`, `once` |
| `conformance` | 2 | What a conformance claim names, the three cumulative levels, and the one way to declare an exception. | L0, mandatory | tool | core 3 intro (2); core 3.1–4 (22); cli 10 intro (2); cli 10.1 (3); http 8 intro (2); http 8.1 (3); mcp 8 intro (2); mcp 8.1 (3). The cells of the 3.2 table go to the header of each specification (judgement call 19). | 39 | `versions` | Level names `L0`, `L1`, `L2`; binding names `cli`, `http`, `mcp` |
| `cli-json-mode` | 3 | When a command line is in JSON mode and what the process then writes to stdout and stderr, without prompting. | L0, mandatory | tool, caller | cli 3 intro (2); cli 3.1 (18); cli 4 (22) | 42 | `errors` | Flag `--json`; reserved argument name `json` |
| `cli-exit-status` | 3 | How `ok` and `error.refused` map to the exit status 0, 1 or 2. | L0, mandatory | tool, caller | cli 6 (35). 6.2 (accepted work) and 6.4 (framing failures) restate other rules and stay as examples (but row 1 of 6.4 does not: C20). | 35 | `errors` | Exit statuses `0`, `1`, `2` |
| `mcp-revision` | 3 | Which MCP revision the server speaks, the protocol fields and methods of every request, `server/discover`, and the JSON-RPC errors of a malformed request. | L0, mandatory | tool, host | mcp 1.2 (11); mcp 2.3 (21); mcp 4.2 (17); mcp 5.1.4 (12). The task and skill rows of 4.2 and of 5.1.4 go to `mcp-tasks` and `mcp-skills`. | 61 | none | none (`-32022`, `-32601`, `-32602`, `-32603` are MCP's) |
| `mcp-result` | 3 | How a `tools/call` result carries the envelope and signals the outcome in `isError`. | L0, mandatory | tool, caller, host | mcp 3 intro (2); mcp 3.1–2 (35); mcp 4 intro (2); mcp 4.1 (19). 3.2 restates the core except for `result.nextCursor`. | 58 | `mcp-revision`, `errors` | none |
| `http-status` | 4 | Which status code and required headers an answer has, by outcome and condition. | L0, mandatory | tool, caller | http 3 intro (2); http 3.1.1 (4); http 3.2 (21); http 4 intro (2); http 4.1–2 (53). The `202` and `304` rows go to `http-accepted-work` and `http-caching`. The `201` with `Location` row and the `Link` sentences of 3.2 stay here: the assignment to `http-request` changed in pull request 4, because they are the status and the response headers of an outcome, which this specification owns. | 82 | `errors` | The status of each condition (Table T3) |
| `http-problem-details` | 4 | How a failure travels as an RFC 9457 problem object that carries the envelope, and the URI its `type` names. | L0, mandatory | tool, caller | http 3.1 intro (2); http 3.1.2 (45); http 5.1.3 (6). Level: see contradiction C4. | 53 | `http-status` | Route `/{surface}/schema/errors/{CODE}` |
| `http-caching` | 4 | Which `Cache-Control`, `ETag` and `304` behaviour each response has. | L0, mandatory | tool | http 3.5 (11) | 11 | `http-status` | none |
| `http-authentication` | 4 | How a credential arrives over HTTP, the `WWW-Authenticate` challenge, and the single `401` answer that hides routes. | L0, optional | tool, caller | http 2.3.4 (7); http 4.3.3–4 (13) | 20 | `caller-identity`, `http-problem-details` | none |
| `operations` | 5 | How an operation is named (`[collection "."] verb`), what collections, parents, singletons and root operations are, what the five standard verbs mean, and the rules on `id` and `parent`. | L1, mandatory | tool, caller | core 4 intro (2); core 4.1 (108); S2 rule 1 (29). The HTTP and CLI sentences of 4.1.2 to 4.1.5 go to the binding specifications. | 139 | `effects` | Codes `OPERATION_NOT_FOUND`, `OPERATION_REQUIRED`; arguments `id`, `parent`; verbs `list`, `get`, `create`, `update`, `delete`; rules R1 to R5 |
| `input-document` | 5 | What an operation takes: one JSON object of arguments, how an argument is declared, its value types, the derived `Input` schema, and the size bound. | L1, mandatory | tool, caller | core 4.2–3 (81); core 12.5.1 (23); core 14.5 (4); V3 (12); S1 item 6 (4); S2 rule 3 (7); S2 rule 8–9 (7). The rows of the 4.3.1 table go to the specifications that define each reserved argument; the idea of a control argument stays. | 138 | `operations` | Codes `INPUT_INVALID`, `INPUT_TOO_LARGE`; reasons `SYNTAX`, `NOT_JSON`, `NOT_OBJECT`, `EMPTY`, `UNKNOWN_ARGUMENT`, `MISSING_ARGUMENT`, `INVALID_VALUE`, `TOO_MANY_BYTES`; schema name `Input`; the seven value types |
| `argument-domains` | 5 | Which restrictions of an argument's value a tool may declare so that both sides check them the same way: keywords and patterns. | L1, optional | tool, caller | V1 (17); V2 (29); S2 rule 4 (10). The `query` half of S2 rule 4 goes to `query-profile`. | 56 | `input-document` | Format `cel` |
| `steps` | 5 | How an answer names a runnable follow-up, free of any transport: steps in `meta.next` and hints in `error.hint`. | L1, mandatory | tool, caller | core 11 (49). The `WRONG_TOOL` exception of 11.2 goes to `mcp-tools`. | 49 | `input-document`, `redaction` | `meta.next`; `error.hint` |
| `catalog` | 6 | The documents a tool describes itself with (tree, collection, operation, schemas, the two registries) and the `schema` operation that serves them. | L1, mandatory | tool, caller | core 6.5.3 (4); core 6.6.2 (7); core 12 intro (5); core 12.1 (25); core 12.2 intro (2); core 12.2.1 (7); core 12.3–4 (37); core 12.5 intro (25); core 12.5.2 (16); core 12.5.4 (19); core 12.6 (12); S2 intro (6); S2 rule 2 (5); S2 rule 7 (2); S2 rule 11 (4); S2 rule 15 (5); S2 rule 17 (4). The members `async`, `query`, `fields`, `cli`, `input.batch`, the stream and artifact outputs, `constraints` and `validators` are named by the specifications that define them. | 185 | `warnings`, `versions`, `input-document` | Operation name `schema`; the eight `data.kind` values; the selectors `operation`, `collection`, `schemas`, `errors`, `error`, `warnings`, `warning` |
| `argument-constraints` | 6 | How a tool declares and enforces stateless rules across arguments: constraints, validators and `rejects`. | L1, mandatory | tool, caller | core 12.5.3 (25); S2 rule 5 (3); S2 rule 12 (4) | 32 | `catalog` | Reason `CONSTRAINT`; rules `atLeastOne`, `exactlyOne`, `atMostOne`, `requires`, `forbids` |
| `request-processing` | 6 | The order in which a request is judged, so that every implementation reports the same first failure and every early failure is a refusal. | L1, mandatory | tool | core 4.4 (44); S1 item 4 (5). Step 2 names classes of checks; `query-profile` and the binding specifications say which class each of theirs is (cycle 6). | 49 | `caller-identity`, `argument-constraints` | none |
| `binding-projection` | 7 | What may differ between two bindings of one tool: the catalog each binding serves, and nothing in the envelope. | L1, mandatory | tool | core 3.5 (8); core 12.2.2 (16); http 5.1 intro (2); http 5.1.1 (11); mcp 5.1.1 (12); S2 rule 16 (3) | 52 | `catalog` | `tree.binding` |
| `catalog-search` | 7 | How a caller asks `schema` for the operations that fit a task. | L1, optional | tool | core 12.7 intro (2); core 12.7.1 (5). Level: see contradiction C3. | 7 | `catalog` | Selector `search`; `tree.query` |
| `operation-design` | 7 | How a tool author names and shapes operations and arguments: the choice of verb, no modes, identifier and argument names. | L1, mandatory | tool | core 4.5 (8); S1 intro (2); S1 item 1–3 (24). S1 items 4, 5 and 6 go to `request-processing`, `versions` and `input-document`. | 34 | `input-document` | none |
| `paging` | 8 | How a tool returns part of a result and tells the caller how to get the rest: `limit`, `cursor`, `all`, `meta.page`, `meta.truncated`. | L1, mandatory | tool, caller | core 8 intro (2); core 8.1 (27). Applies to a tool with a `list` or another paged output. | 29 | `steps`, `caller-identity` | Code `CURSOR_INVALID`; reasons `FOREIGN`, `ARGUMENTS_CHANGED`, `EXPIRED`; arguments `limit`, `cursor`, `all`; `meta.page`, `meta.truncated` |
| `field-paths` | 8 | The grammar of a field path. | L1, optional | tool, caller | F1 (13); S2 rule 14 (2) | 15 | none | none |
| `field-selection` | 8 | How a caller selects the members of `data` it wants, how the tool projects them, and the schema the projection validates against. | L1, optional | tool, caller | core 8.2 (12); F2 (5); F3 (8); F4 (48); F5 (27); F6 (7); S2 rule 10 (4). The relation clauses of F4 rules 1 and 5 and of F5 go to `included-relations`. | 111 | `field-paths`, `catalog` | Argument `fields`; `meta.fields` |
| `query-profile` | 8 | How a caller filters and sorts a collection: `where`, `sort`, the `query` registry a collection declares, its limits and the derived `Where` schemas. | L1, optional | tool, caller | core 8.3 (18); Q1 (36); Q2 (32); Q3 (16); Q4 (19); Q6 intro (2); Q6 rule 1–2 (31); Q6 rule 4 (3). Also the `query` member of core 12.4 and the `query` half of S2 rule 4. | 157 | `field-paths`, `argument-domains`, `paging`, `request-processing` | Reasons `UNKNOWN_FIELD`, `OPERATOR_NOT_ALLOWED`, `SORT_NOT_ALLOWED`, `TOO_COMPLEX`; arguments `where`, `sort`; the 14 operators; schema names `Where`, `Where<d>`, `WhereField<k>` |
| `included-relations` | 8 | How a caller asks for related items inside each item: `include`, the relations a collection declares, and their projection. | L1, optional | tool, caller | Q5 (66); Q6 rule 3 (16). Also the `include` bullet of core 8.3 and `query.relations` of core 12.4. | 82 | `query-profile`, `field-selection` | Reason `RELATION_NOT_ALLOWED`; argument `include`; schema names `Include`, `WhereRelation<m>Level<d>`, `WhereRelation<m>Field<k>` |
| `cli-command-line` | 9 | How argv names an operation and its arguments: command words, the argv grammar, option derivation, the `cli` metadata and the CLI rules on a catalog. | L1, mandatory | tool, caller | cli 2 (94); cli 3.3 (28); cli 9 (56). 9.2 rule 5 goes to `cli-batches` and `cli-artifacts`; each row of the 3.3 table to the specification of its argument. | 178 | `catalog`, `field-paths` | Argument member `cli`; the flag of each reserved argument |
| `cli-input` | 9 | How one JSON document gives an operation's arguments on the command line (`--input`), how it merges with argv, and how a caller renders a step into argv. | L1, mandatory | tool, caller | cli 7 intro (4); cli 7.1–4 (94). 7.2.2 goes to `cli-batches`. | 98 | `cli-command-line`, `cli-json-mode`, `cli-exit-status`, `request-processing`, `steps` | Code `INPUT_CONFLICT`; reasons `CONTROL_IN_DOCUMENT`, `UNREADABLE`, `STDIN_TTY`; flag `--input`; reserved argument name `input` |
| `cli-help` | 9 | What `--help` and `--version` do, and how the command line points an agent at `schema` and at the guides. | L1, mandatory | tool | cli 5 (56). Level of 5.1.1: see contradiction C3. | 56 | `cli-command-line`, `cli-json-mode`, `steps` | Flags `--help`, `-h`, `--version`, `-V`; reserved argument names `help`, `version` |
| `cli-artifacts` | 9 | How an operation prints raw bytes in text mode and an envelope in JSON mode. | L1, optional | tool | cli 3.2 (6). Core 3.2 states no level for it. | 6 | `cli-json-mode`, `catalog` | Output kind `artifact`; member `mediaType` |
| `http-request` | 10 | The HTTP request of an operation: its method and path, where each argument travels, and how a caller renders a step into a request. | L1, mandatory | tool, caller | http 2 intro (2); http 2.1–2 (82); http 2.3 intro (14); http 2.3.1–3 (40); http 3.3 (33). | 171 | `http-status`, `catalog`, `steps`, `field-paths` | none (`Accept-Query` and `QUERY` are RFC 10008's) |
| `http-request-order` | 10 | The order in which a server judges an HTTP request and the answer of each framing failure. | L1, mandatory | tool | http 4.3 intro (19); http 4.3.1–2 (8); http 4.4 (6). Step 8 goes to `http-idempotency-key`. Level of steps 6 to 10: see contradiction C3. | 33 | `http-request`, `http-problem-details`, `request-processing` | none |
| `mcp-call` | 11 | How a `tools/call` request carries `{operation, arguments}` and the order in which the server resolves it. | L1, mandatory | tool, caller | mcp 2.1.2 (22); mcp 2.2 (23). Steps 1 and 4 of 2.1.2 are slots that `mcp-tools` fills (cycle 12). | 45 | `mcp-result`, `request-processing` | none |
| `mcp-tools` | 11 | How operations are represented as MCP tools: the tools, `tools/list`, annotations, the wrong-tool refusal, the `instructions` pointer, and how a caller renders a step into a call. | L1, mandatory | tool, caller, host | mcp 2 intro (2); mcp 2.1 intro (2); mcp 2.1.1 (8); mcp 2.1.3–4 (12); mcp 3.3 (11); mcp 5 intro (2); mcp 5.1 intro (2); mcp 5.1.3 (5); mcp 5.2 (51). Level: see contradiction C3. | 95 | `mcp-call`, `steps`, `binding-projection` | Tool names `read`, `write`, `destructive`; reason `WRONG_TOOL`; header name `Operation` (`x-mcp-header`) |
| `preview-commit` | 12 | How a destructive operation previews its plan and commits only that plan: `commit`, `planDigest`, `PLAN_STALE`. | L2, mandatory | tool, caller | core 7.5 (39). Applies to a tool with a `destructive` operation. | 39 | `steps`, `argument-constraints` | Code `PLAN_STALE`; arguments `commit`, `planDigest` |
| `dry-run` | 12 | How a write operation runs every check and changes nothing: `dryRun`. | L2, optional | tool, caller | core 7.6 (9). See contradiction C5. | 9 | `input-document` | Argument `dryRun` |
| `idempotency-keys` | 12 | How a caller makes a write safe to repeat with a key of its own: `idempotencyKey`. | L2, optional | tool, caller | core 7.4 (28) | 28 | `input-document`, `caller-identity` | Code `IDEMPOTENCY_KEY_CONFLICT`; argument `idempotencyKey` |
| `accepted-work` | 12 | How an operation answers before its work is done, and how a monitor reports or waits for that work. | L2, optional | tool, caller | core 9 (41) | 41 | `catalog`, `steps`, `caller-identity` | Arguments `wait`, `timeout`; `meta.work`; states `working`, `done`, `failed`, `cancelled`; operation member `async` |
| `streams` | 12 | How an operation answers with a sequence of items that ends in one envelope. | L2, optional | tool, caller | core 10 (24) | 24 | `catalog` | Item types `start`, `event`, `end`; output kind `stream` |
| `guides` | 12 | How a tool serves its guides for agents: the collection `skills`, `skills.list` and `skills.get`. | L2, mandatory | tool, caller | core 12.8 (22); http 5.1.2 (4); mcp 5.1.2 (3). http 5.1.2 and mcp 5.1.2 restate the fold and drop. | 29 | `catalog`, `paging` | Collection name `skills`; operations `skills.list`, `skills.get`; code `SKILL_NOT_FOUND` |
| `cli-batches` | 13 | How one invocation runs an operation over several input documents and reports each. | L2, optional | tool, caller | cli 7.5 (19). Also cli 7.2.2, 9.2 rule 5 and the batch sentences of core 5.8 and F6. | 19 | `cli-input` | Code `BATCH_INCOMPLETE`; reasons `BATCH_UNSUPPORTED`, `TOO_MANY_ITEMS`; members `input.batch`, `input.maxItems`, output `batch`; item statuses |
| `cli-streams` | 13 | How stream items travel on stdout as NDJSON and set the exit status. | L2, optional | tool | cli 8 (11) | 11 | `streams`, `cli-json-mode`, `cli-exit-status` | none |
| `http-idempotency-key` | 14 | How `idempotencyKey` travels in the `Idempotency-Key` header. | L2, optional | tool | http 3.4 (24). Also step 8 of Table T10. | 24 | `idempotency-keys`, `http-request-order` | none (the header is the IETF draft's) |
| `http-streams` | 14 | How stream items travel as Server-Sent Events. | L2, optional | tool | http 6 (20) | 20 | `streams`, `http-problem-details` | none |
| `http-accepted-work` | 14 | How accepted work answers `202` with `Location`, and how a monitor's wait maps to a status. | L2, optional | tool | http 7 (23). Also the `202` row of T3. | 23 | `accepted-work`, `http-request` | none |
| `http-openapi` | 14 | The OpenAPI 3.2.1 document derived from the catalog, and how a client finds it. | L1, mandatory | tool | http 5 intro (2); http 5.2 (113). Also the `service-desc` link of 2.2.3. Merged late: see cycle 14. | 115 | `http-request`, `http-problem-details`, `http-caching` | Route `/{surface}/openapi.json`; `x-atip`, `x-atip-effect`, `x-atip-idempotency`; the `.get` suffix of an `operationId`; component `FailureProblem` |
| `mcp-skills` | 15 | How the guides are also served through the MCP Skills extension. | L2, mandatory | tool | mcp 5.3 (42). Also the skill rows of 5.1.4 and 4.2. | 42 | `guides`, `mcp-revision` | URIs `skill://<name>/SKILL.md`, `skill://<name>/references/full.md` |
| `mcp-progress` | 15 | How a stream or a wait reports progress through `notifications/progress`. | L2, optional | tool | mcp 6 (21). Also the progress sentence of 7.1. | 21 | `streams`, `mcp-result` | none |
| `mcp-tasks` | 15 | How accepted work is served as an MCP task when the client declares the Tasks extension, and through the monitor otherwise. | L2, optional | tool, host | mcp 7 (112). Also the task rows of 5.1.4 and 4.2. | 112 | `accepted-work`, `mcp-result` | none (`-32021` is the extension's) |

The 55 rows take 3,177 lines. Section 7 lists the other 315.

Rows of Table T10 of `spec/binding-mcp.md` 4.2 (the JSON-RPC errors) that stayed there when `ATIP-0012` took five of them
belong to specifications of this list: the `-32021` row to `mcp-tasks`; the row for an unknown `taskId` or an unknown URI
to `mcp-tasks` and `mcp-skills`; and the five rows about `params.name`, `params.arguments.operation`, `input.maxBytes`, a
non-object `params.arguments.arguments` and the input failures to `mcp-call`. The plan had assigned these five to no
specification. PR 15 cut the last row at its semicolon: the part for the task methods is in `ATIP-0055` 4 and the part for the skill URIs in `ATIP-0053` 3, each naming the other.

`spec/binding-cli.md` 6.2 (Table T7, accepted work) and 6.4 (Table T10, framing failures) belong to `cli-exit-status`
as examples, by its row above. `ATIP-0011` revision 1.0 took 6.1 and 6.3 and left the two tables in the old file,
because row 1 of Table T10 named kinds of malformed argv that no numbered specification stated (C20), and an example
must not change what an implementation or a reader is obliged to (ATIP-0000 6.2). `ATIP-0033` 2.4 and 2.5 now state
which argv is malformed and in which order its faults are reported, and `ATIP-0011` 2 holds the two tables as
informative examples. `spec/binding-cli.md` keeps section 1, 10.2 and pointers.

### 3.1. Schema files

Each normative JSON Schema of `schema/` gets one owner. Three are closed schemas that hold members of several
specifications; rule P2 applies to them as to the prose tables.

| File (lines) | Owner | Also holds members of |
|---|---|---|
| `envelope.schema.json` (161) | `envelope` | `errors`, `warnings`, `steps`, `paging`, `field-selection`, `accepted-work` |
| `error.schema.json` (121) | `errors` | `steps` (`hint`) |
| `registry-entry.schema.json` (58) | `errors` | — |
| `warning-entry.schema.json` (21) | `warnings` | — |
| `step.schema.json` (45) | `steps` | — |
| `stream-line.schema.json` (51) | `streams` | — |
| `catalog.schema.json` (697) | `catalog` | `input-document`, `argument-constraints`, `argument-domains`, `query-profile`, `included-relations`, `field-selection`, `accepted-work`, `streams`, `catalog-search`, `binding-projection`, `cli-command-line`, `cli-batches`, `cli-artifacts` |
| `guide.schema.json` (16) | `guides` | — |
| `cli-input.schema.json` (28) | `cli-input` | — |
| `batch-report.schema.json` (58) | `cli-batches` | — |

A specification that adds a member to `envelope.schema.json` or `catalog.schema.json` changes a file it does not own.
Either the file is assembled from one fragment per specification, or the owner takes a `minor` revision each time. The
first keeps the owners independent and is recommended; it is the generator ATIP-0000 5.2 already asks for.

## 4. The dependency graph

The merge order of section 3 is an ordered list with no cycle: every `depends` of a row names a row above it. A script
checked this over the 175 direct dependencies of the full (unreduced) graph; the longest chain has ten specifications
(`envelope`, `errors`, `effects`, `operations`, `input-document`, `catalog`, `argument-constraints`,
`request-processing`, `query-profile`, `included-relations`). Three specifications depend on nothing: `envelope`,
`field-paths`, `mcp-revision`.

Between pull requests the graph is this (transitive edges removed):

```mermaid
flowchart TD
  PR1["PR 1: The answer"]
  PR2["PR 2: Rules every tool keeps"]
  PR3["PR 3: L0 on CLI and MCP"]
  PR4["PR 4: L0 on HTTP"]
  PR5["PR 5: Operations and input"]
  PR6["PR 6: The catalog"]
  PR7["PR 7: Around the catalog"]
  PR8["PR 8: Views of a result"]
  PR9["PR 9: L1 on CLI"]
  PR10["PR 10: L1 on HTTP"]
  PR11["PR 11: L1 on MCP"]
  PR12["PR 12: L2 exchanges"]
  PR13["PR 13: L2 on CLI"]
  PR14["PR 14: L2 on HTTP"]
  PR15["PR 15: L2 on MCP"]
  PR1 --> PR2
  PR1 --> PR3
  PR2 --> PR4
  PR2 --> PR5
  PR3 --> PR9
  PR3 --> PR11
  PR3 --> PR15
  PR4 --> PR10
  PR5 --> PR6
  PR6 --> PR7
  PR6 --> PR8
  PR7 --> PR11
  PR8 --> PR9
  PR8 --> PR10
  PR8 --> PR12
  PR9 --> PR13
  PR10 --> PR14
  PR12 --> PR13
  PR12 --> PR14
  PR12 --> PR15
```

### 4.1. Where a cycle would arise and how it is cut

| # | Cycle in the present text | Cut |
|---|---|---|
| 1 | `envelope` names `error`; `errors` needs `ok`, `meta` and `data` | `envelope` frames `error` as an object and defines none of its members. Core 5.4 (a refusal carries no `data`) moves to `errors` |
| 2 | `errors` lists `hint`; `steps` defines it with steps | `steps` owns the row `error.hint`; `errors` does not depend on `steps` |
| 3 | `envelope` lists `work`, `next`, `page`, `fields`, `warnings`, `truncated`, `coverage` in 5.6 | `envelope` owns the rule "only registered members and `x-` members" and its eight base members; each feature owns its row (P2) |
| 4 | `Input` (core 4.2.2) is derived from the argument objects of the operation document (12.5.1); the operation document's `examples` validate against `Input` | The argument object moves to `input-document`; `catalog` embeds it and depends on `input-document` |
| 5 | `Input` merges `domain`; Annex V is written over value types | `input-document` merges `domain` as an opaque schema fragment; `argument-domains` restricts it |
| 6 | Core 4.4 step 2 names the query limits, the query rules and `maxLimit` in its fixed order (a) to (e); Annex Q is written over `Input` | `request-processing` names the five classes of checks in order and what a class is; `query-profile` and `included-relations` say which class each of their checks is. The order itself does not change |
| 7 | The operation and collection documents (core 12.4, 12.5) list `async`, `query`, `fields`, `cli`, `input.batch`, `constraints`, the stream and artifact outputs | `catalog` owns the documents and their base members; each feature owns its member (P2). Annex S2 goes rule by rule (judgement call 21) |
| 8 | Core 4.1.3 R5 reserves `schema` and `skills`, which `catalog` and `guides` define | `operations` owns the rule that reserved names exist; `catalog` and `guides` own the two rows |
| 9 | Core specifications name a binding (P3). Core 7.6 goes further and defines by HTTP method which operations may declare `dryRun` | The binding sentence moves to the binding specification. For 7.6 see contradiction C5 |
| 10 | Core 3.2 lists, per level, sections of every other part | `conformance` keeps the claim and the level names; each specification states its level (judgement call 19) |
| 11 | Core 13.4 lists unknown values of `meta.work.state`, a batch item's `status`, a constraint's `rule` and others | `caller-tolerance` keeps the general rule; each row moves to the specification of its member |
| 12 | mcp 2.1.2 orders checks of the call (`operation`, size, `arguments`) and of the tool representation (tool name, wrong tool) | `mcp-call` owns the order with two named slots; `mcp-tools` fills them and depends on `mcp-call`, never the reverse. This is what makes the representation replaceable. PR 11: items 1 and 4 of `ATIP-0039` 1.1 are pointers ("Moved to `ATIP-0040` 1.2", "1.3") and their text is `ATIP-0040` 1.2 and 1.3 |
| 13 | http Table T3 has rows for `201`, `202`, `304` and `Link` | `http-status` keeps the rows by outcome and condition, the `201` with `Location` and the `Link` sentences (changed in pull request 4); the `202` and `304` rows move to `http-accepted-work` and `http-caching` |
| 14 | The OpenAPI derivation (http 5.2) names `async`, stream outputs, the `Idempotency-Key` parameter and cut nodes | One algorithm stays in one specification, `http-openapi`, which merges after those it names and cites them conditionally (P4). It is an L1 specification merged in PR 14 |
| 15 | Core 12.8.2 writes guide examples in CLI syntax; cli 5.1.3 and mcp 5.1.3 name the guide operations at L2 | `guides` says "in the syntax of the binding"; the pointer lines are phrased by what the catalog holds (`skills.list` present), which needs no dependency |
| 16 | Core 3.5 and 12.2.2 list the CLI-only members (`cli`, `input.batch`, artifact outputs) | `binding-projection` states the rule for any binding-only member; each CLI specification marks its own members |
| 17 | Core 7.4 says a replayed start returns the same `meta.work.id` | A conditional reference in `accepted-work`, which merges in the same pull request after `idempotency-keys` |
| 18 | Annex F4 rules 1 and 5 and F5 describe relations; Annex Q5 rules 3 to 6 say the same | The relation clauses live once, in `included-relations`, which depends on `field-selection` |
| 19 | `limit` takes its maximum from `query.limits.maxLimit`; a cursor is bound to `where`, `sort` and `include` | `paging` says "every argument that decides the result set" and a declared maximum; `query-profile` depends on `paging` and names the three arguments |

## 5. Judgement calls

Each row is a place where one specification or two was a real choice.

| # | Question | Option A | Option B | Pick |
|---|---|---|---|---|
| 1 | Errors and their registry | One: object, conditions, code grammar, reasons, registry entry | Three: the error object; conditions and codes; the tool registry | A. A caller cannot act on `error` without the condition table, and a tool cannot register a code without the grammar. The rows of 6.4.1 and 6.4.3 still spread by P2 |
| 2 | Warnings | Inside `errors` | Own | B. D22 gave warnings a registry of their own, and a tool that emits none fails the same way |
| 3 | The envelope against operations and input | One "exchange" specification | `envelope`, `operations`, `input-document` | B. The envelope is all of L0 and binds a tool that has no catalog; operations and input begin at L1 and D54 changed them without touching the envelope (L) |
| 4 | Operations against input | One | Two | B. Naming fixes routes and command words; the input document fixes validation and `Input` |
| 5 | Effects | In `operations` | Own | B. A caller and a host decide on `effect` alone, and the MCP representation depends on it and not on collections |
| 6 | The argument object (core 12.5.1) | In `catalog` | In `input-document` | B. `Input` is derived from it and neither reads without the other; in `catalog` the two specifications would depend on each other (cycle 4) |
| 7 | Annex V | Whole | V1 and V2 as `argument-domains`; V3 with the value types | B. D17, D18 and D41 each decided the keyword and pattern profile apart; the integer range is what `integer` means |
| 8 | Constraints and validators | In `catalog` | Own | B. The rule vocabulary grows by itself, and a caller skips a rule it does not know (core 13.4) |
| 9 | Processing order (core 4.4) | In `input-document` | Own | B. It orders the checks of five specifications; inside `input-document` it would tie that one to the query profile (cycle 6) |
| 10 | Idempotency keys against preview and commit | One for core 7 | `effects`, `idempotency-keys`, `preview-commit`, `dry-run` | B. Each is offered by a different set of operations (a write whose reply can be lost; every destructive one; a write with a body), with its own arguments and code |
| 11 | Dry run | With `preview-commit` | Own, 9 lines | B. A tool offers it per write operation whatever its destructive operations do, and `delete` never has it |
| 12 | Paging against field selection against the query profile | One "views" specification | Three | B. Each is declared in a different place (control arguments; an output's `fields`; a collection's `query`), and a tool offers any subset |
| 13 | Field paths (Annex F1) | In `field-selection` | Own, 15 lines | B. `sort`, `query.fields` and relations use the grammar without projecting; otherwise `query-profile` would depend on projection |
| 14 | `where` and `sort` against `include` | One | `query-profile`, `included-relations` | B. The owner has open choices on relations that are cut (proposal of 2026-12-02, (L)), and a collection declares `query.fields` without `relations` |
| 15 | Truncation (core 8.1.3) | Own | In `paging` | B. Both say the answer is partial and give a step to the rest |
| 16 | `schema` self-description against guides | One | `catalog`, `guides` | B. Guides are L2 prose for an agent and follow the Skills format on MCP; the catalog is L1 and read by a program |
| 17 | The `schema` operation against the catalog documents | Two | One | B. The operation returns only those documents, and they are reached only through it |
| 18 | Search (core 12.7.1) | In `catalog` | Own, 7 lines | B. It is OPTIONAL and its ranking is the tool's choice (owner question 3) |
| 19 | Conformance levels | A document that lists every specification per level | `conformance` holds the claim and the level names; each specification states its level | B. A list of all would depend on all and change with each new one. The table of core 3.2 becomes generated from the headers, as `INDEX.md` is |
| 20 | Parity (core 3.5) | In `conformance` | With 12.2.2, as `binding-projection` | B. The parity rule and the catalog filter list the same removals and change together |
| 21 | The design rules of `annex-design.md` | S1 and S2 kept as documents | S2 rule by rule; S1 items 1 to 3 as `operation-design` | B. Each S2 rule is a MUST on one document and goes with it; S2 whole would depend on every feature. S1 stays apart because a check judges naming only in part, and inside a wire specification it would hold back the `candidate` gate (a check for every MUST) |
| 22 | CLI design rules (cli 9) | Own | In `cli-command-line` | B. Every rule of 9.1 and 9.2 is a property of argv or of `cli` metadata that the checker verifies |
| 23 | Versioning against caller tolerance (core 13) | One | `versions`, `caller-tolerance` | B. One binds the tool and the other the caller (D28, D29) |
| 24 | Security (core 14) | One | `redaction`, `caller-identity`, and 14.5 to `input-document` | B. The section holds three responsibilities, and its scoping and bound rules are restated where they apply |
| 25 | Introduction and terms (core 1, 2) | A `terms` specification | Unnumbered overview; each term defined with its thing | B. A terms specification would be a dependency of all and bind no party |
| 26 | CLI argument placement | One | `cli-command-line`, `cli-input` | B. D6 decided `--input` apart, and step rendering rests on it and not on the argv grammar |
| 27 | HTTP argument placement | `http-routes`, `http-read-method`, `http-arguments` | One, `http-request` | B. A path holds `id` and `parent`, and the read method is "what is left for the body", so D54 revised routes, method and carriers together (L). `QUERY` reaches every part of the fold and is no isolated piece |
| 28 | MCP argument placement | In `mcp-tools` | `mcp-call` | B. The grouping of tools can then be replaced while `{operation, arguments}` stays (D50 is not reopened) |
| 29 | Outcome mapping, CLI | One | `cli-json-mode`, `cli-exit-status` | B. The exit rule (D3, D15) and the `--json` rule (D24) were decided apart, and each is implemented without the other |
| 30 | Outcome mapping, HTTP | One | `http-status`, `http-problem-details` | B. RFC 9457 moves on its own clock (it replaced RFC 7807, (R)), and D53 changed the status of conditions without it (L) |
| 31 | Outcome mapping, MCP | Two | One, `mcp-result` | B. `isError` is a member of the same result object and both follow the MCP revision |
| 32 | Request order per binding | One specification each | HTTP own; CLI in `cli-input`; MCP in `mcp-call` | B. Only HTTP's order (Table T10) spans routes, carriers, credentials and status |
| 33 | Discovery, CLI | A discovery specification | `cli-help` | B. `schema` on the CLI is the ordinary fold plus one positional argument; the binding's own part is `--help`, `--version` and the pointer line |
| 34 | Discovery, HTTP | With `http-request` | `http-openapi` | B. OpenAPI 3.2 moves on its own clock; the `schema` routes are the fold. The `service-desc` link and `/.well-known/api-catalog` go with it |
| 35 | Discovery, MCP | An `mcp-discovery` specification | `tools/list` and the `instructions` pointer in `mcp-tools`; `server/discover` in `mcp-revision` | B. The pointer names the tool `read` and changes with the representation; `server/discover` changes with the revision |
| 36 | Streams per binding | In `streams` | `cli-streams`, `http-streams`, `mcp-progress` | B. NDJSON, Server-Sent Events and `notifications/progress` are three framings on three clocks |
| 37 | Accepted work per binding | Three | `http-accepted-work`, `mcp-tasks`; none for the CLI | B. cli 6.2 adds no rule to the exit rule. HTTP has `202`, `Location` and `504`; MCP has the Tasks extension |
| 38 | MCP tool representation | In one MCP specification | `mcp-tools` | B. Grouping by effect or by domain is open, so the tools, `tools/list`, annotations, `WRONG_TOOL`, the pointer and step rendering sit together and no other specification names `read`, `write` or `destructive` |
| 39 | MCP Tasks | In `mcp-tools` | `mcp-tasks` | B. The extension has its own identifier and clock, and a client may not declare it; mcp 7.1 (the monitor without it) is the other branch of the same rule |
| 40 | MCP Skills | In `guides` | `mcp-skills` | B. It is a derived surface of an extension with its own clock; `guides` stays transport-free |
| 41 | The `Idempotency-Key` header | In `http-request` | Own | B. It follows an IETF draft (-09 when read, (L)) whose syntax can still change |
| 42 | HTTP caching and authentication | In `http-status` | Own each | B. RFC 9111 and RFC 6750 are standards of their own, and a deployment that reads no credential omits the second |
| 43 | `Link: rel="next"` on a list (http 3.2) | Own, 6 lines | Conditional sentences in `http-request` | B. Its reason is the `GET` or `QUERY` choice defined there, and it has no mechanism of its own |
| 44 | Guides on the CLI (cli 5.3) | `cli-guides` | In `cli-help` | B. It restates the fold except for the help line |
| 45 | CLI batches and artifacts | In `cli-input` and `cli-json-mode` | Own each | B. Both are optional, CLI-only, and bring their own catalog members |

## 6. The merge order

### 6.1. Before the first specification

No file of the split can merge before these exist; none exists at `8efa7e8` (no `INDEX.md`, no `CHANGES.md`, no check of
rules R1 to R7 was found by `git grep`).

1. atip's parameters document (section 7.2).
2. The ATIP registries as data, each row naming its owner by slug until the owner has a number.
3. The generators of `INDEX.md` and `CHANGES.md` and the check of ATIP-0000 11.
4. A map from each old anchor (`core 7.4`, `binding-http 2.1.3`, `Annex S2 rule 13`, `Table T3` of a binding) to a slug.
   Section 3 is that map at section level; each pull request adds the new section numbers for its own rows.

### 6.2. How a pull request proceeds

- A specification is written as `proposals/<slug>.md` with `status: proposal` and `depends` naming specifications by id
  or proposals as `{proposal: <slug>}` (ATIP-0000 3.7). At merge the editor gives the next numbers in the order of
  section 3 and rewrites the slugs in `depends`.
- The same pull request deletes the moved sections from the eight files. No text exists twice. What remains in an old
  file cites the new specification by id. While the split is in progress, a `draft` numbered specification cites the
  old file for a section that has not moved yet, and the pull request that moves that section rewrites the citation.
  No specification leaves `draft` while it cites an unnumbered file.
- A numbered specification that cannot be read or applied without text still in an old file rests on it in a way
  `depends` cannot express yet. Each such case is listed here and leaves the list when its text takes a number:

  | Specification | Rests on | Until |
  |---|---|---|
  | `ATIP-0009` 1.2, 1.3, 2.1 to 2.3 | `spec/core.md` 3.2, what each level contains and that levels are cumulative | the table generated from `x-level` |
  | `ATIP-0010` 2.5 | nothing: it cited `spec/binding-cli.md` 6.4, Table T10, for what the process does when the runtime cannot start, which its own sentence states; the citation is removed and the table is in `ATIP-0011` 2.2 | settled with C20 |
  | `ATIP-0004` 1.1 | the list of annex files it names as normative by reference (`spec/annex-fields.md`, `spec/annex-domains.md`, `spec/annex-design.md` and `spec/annex-query.md` hold only pointers since pull request 8) | the revision of `ATIP-0004` 1.1 |
- The eight files were never numbered, so no `replaces` is written for them.
- The same pull request moves the citations of its sections in the code, the checker and the examples. Recommended
  form: `ATIP-NNNN <section>` in place of `core <section>`, in comments and in the citation lists of checker rules alike.
- The three CLI, HTTP and MCP sequences do not depend on one another; only the serial numbers force an order among
  them.

### 6.3. The pull requests

| PR | Title | Specifications | Lines moved | Out of | `crates/` | `packages/atip/src` | `scripts/check.ts` | `examples/README.md` | Citations |
|---|---|---|---|---|---|---|---|---|---|
| PR 1 | The answer | `envelope`, `errors`, `warnings`, `versions`, `caller-tolerance` | 346 | `core.md` 338, `annex-design.md` 8 | 134 | 47 | 19 | 0 | 200 |
| PR 2 | Rules every tool keeps | `redaction`, `caller-identity`, `effects`, `conformance` | 95 | `core.md` 77, `binding-cli.md` 5, `binding-http.md` 5, `binding-mcp.md` 5, `annex-design.md` 3 | 24 | 10 | 3 | 0 | 37 |
| PR 3 | L0 on CLI and MCP | `cli-json-mode`, `cli-exit-status`, `mcp-revision`, `mcp-result` | 196 | `binding-mcp.md` 119, `binding-cli.md` 77 | 81 | 7 | 8 | 0 | 96 |
| PR 4 | L0 on HTTP | `http-status`, `http-problem-details`, `http-caching`, `http-authentication` | 166 | `binding-http.md` 166 | 56 | 7 | 9 | 0 | 72 |
| PR 5 | Operations and input | `operations`, `input-document`, `argument-domains`, `steps` | 382 | `core.md` 267, `annex-domains.md` 58, `annex-design.md` 57 | 180 | 96 | 29 | 0 | 305 |
| PR 6 | The catalog | `catalog`, `argument-constraints`, `request-processing` | 266 | `core.md` 228, `annex-design.md` 38 | 161 | 44 | 47 | 3 | 255 |
| PR 7 | Around the catalog | `binding-projection`, `catalog-search`, `operation-design` | 93 | `core.md` 39, `annex-design.md` 29, `binding-http.md` 13, `binding-mcp.md` 12 | 25 | 5 | 8 | 3 | 41 |
| PR 8 | Views of a result | `paging`, `field-paths`, `field-selection`, `query-profile`, `included-relations` | 394 | `annex-query.md` 221, `annex-fields.md` 108, `core.md` 59, `annex-design.md` 6 | 159 | 87 | 56 | 0 | 302 |
| PR 9 | L1 on CLI | `cli-command-line`, `cli-input`, `cli-help`, `cli-artifacts` | 338 | `binding-cli.md` 338 | 98 | 12 | 1 | 0 | 111 |
| PR 10 | L1 on HTTP | `http-request`, `http-request-order` | 204 | `binding-http.md` 204 | 98 | 19 | 11 | 1 | 129 |
| PR 11 | L1 on MCP | `mcp-call`, `mcp-tools` | 140 | `binding-mcp.md` 140 | 46 | 5 | 6 | 1 | 58 |
| PR 12 | L2 exchanges | `preview-commit`, `dry-run`, `idempotency-keys`, `accepted-work`, `streams`, `guides` | 170 | `core.md` 163, `binding-http.md` 4, `binding-mcp.md` 3 | 62 | 45 | 6 | 1 | 114 |
| PR 13 | L2 on CLI | `cli-batches`, `cli-streams` | 30 | `binding-cli.md` 30 | 10 | 5 | 0 | 0 | 15 |
| PR 14 | L2 on HTTP | `http-idempotency-key`, `http-streams`, `http-accepted-work`, `http-openapi` | 182 | `binding-http.md` 182 | 24 | 7 | 3 | 0 | 34 |
| PR 15 | L2 on MCP | `mcp-skills`, `mcp-progress`, `mcp-tasks` | 175 | `binding-mcp.md` 175 | 52 | 12 | 15 | 0 | 79 |
| — | Not assigned | Table labels that state no binding (20); citations of unnumbered text (3) | | | 14 | 2 | 3 | 4 | 23 |
| | **Total** | 55 | 3,177 | | 1,224 | 410 | 224 | 13 | 1,871 |

"Citations" counts the four places Main named. Table labels are attributed to a binding by the file or the words
around them; 20 name no binding and need a hand check. The annexes are empty after PR 8 and `core.md` after PR 12;
PR 14 removed the last rules of `binding-http.md`, which keeps section 1, 8.2 and pointers, and PR 15 those of `binding-mcp.md`, which keeps 1.1, 1.3, 8.2 and pointers. PR 13 leaves in `binding-cli.md` 6.2 and 6.4 (C20), with section 1 and 10.2.

| PR | Files touched | Files with the most citations | Checker rules (`crates/atip-check/src/checks/mod.rs`) whose citations change |
|---|---|---|---|
| PR 1 | 27 | `packages/atip/src/codes.ts` 27, `crates/atip/src/condition.rs` 25, `crates/atip/src/error.rs` 22, `crates/atip-check/src/checks/mod.rs` 19 | 11: `L0.compact`, `L0.contract`, `L0.envelope`, `L0.error-class`, `L0.no-null`, `L0.outcome`, `L0.registry`, `L1.answers`, `L1.collections`, `L1.error-field`, `L1.output-data` |
| PR 2 | 17 | `crates/atip-check/src/checks/mod.rs` 8, `packages/atip/src/core.ts` 4, `crates/atip-check/src/checks/exchange.rs` 3, `crates/atip/src/doc.rs` 3 | 8: `L0.refusal-effects`, `L1.no-state`, `L1.not-run`, `L1.tree`, `L2.destructive-preview`, `L2.dry-run`, `L2.effects`, `L2.idempotency` |
| PR 3 | 23 | `crates/atip-check/src/checks/mod.rs` 19, `crates/atip-check/src/checks/mcp.rs` 8, `crates/atip/src/mcp.rs` 8, `scripts/check.ts` 8 | 15: `L0.json-mode`, `L0.mcp-result`, `L0.mcp-revision`, `L0.mcp-unknown-tool`, `L0.no-env-switch`, `L0.no-prompt`, `L0.one-document`, `L0.outcome`, `L0.stderr`, `L0.stderr-quiet`, `L0.text-refusal`, `L0.unknown-argument`, `L1.input-framing`, `L1.mcp-discover`, `L2.work` |
| PR 4 | 16 | `crates/atip/src/http.rs` 12, `crates/atip/src/check/http_exchange.rs` 11, `crates/atip-check/src/checks/http.rs` 10, `scripts/check.ts` 9 | 3: `L0.http-content-type`, `L0.http-status`, `L0.outcome` |
| PR 5 | 49 | `scripts/check.ts` 29, `crates/atip/src/project/build.rs` 20, `crates/atip/src/domain.rs` 20, `packages/atip/src/operation.ts` 18 | 10: `L0.bare`, `L0.http-too-large`, `L0.unknown-operation`, `L1.answers`, `L1.collections`, `L1.control-in-document`, `L1.domains`, `L1.input-type`, `L1.mcp-resolution`, `L1.steps` |
| PR 6 | 43 | `scripts/check.ts` 47, `crates/atip/src/check/catalog_rules.rs` 31, `crates/atip-check/src/checks/mod.rs` 26, `crates/atip/src/project/build.rs` 18 | 20: `L0.http-authentication`, `L0.http-order`, `L0.refusal-effects`, `L0.unknown-argument`, `L1.catalog`, `L1.check-order`, `L1.constraints`, `L1.deterministic`, `L1.domains`, `L1.examples`, `L1.input-missing`, `L1.input-type`, `L1.input-unknown`, `L1.mcp-resolution`, `L1.no-state`, `L1.not-run`, `L1.output-data`, `L1.schema-answers`, `L1.tree`, `L1.validators` |
| PR 7 | 16 | `scripts/check.ts` 8, `crates/atip-check/src/checks/parity.rs` 5, `crates/atip/src/catalog.rs` 5, `crates/atip-check/src/checks/mod.rs` 4 | 3: `L1.parity-answers`, `L1.parity-catalog`, `L2.search` |
| PR 8 | 33 | `scripts/check.ts` 56, `crates/atip/src/fields.rs` 30, `packages/atip/src/fields.ts` 27, `crates/atip/src/check/catalog_rules.rs` 25 | 2: `L1.fields`, `L1.paging` |
| PR 9 | 35 | `crates/atip/src/project/arg.rs` 20, `crates/atip-check/src/checks/mod.rs` 18, `crates/atip-check/src/checks/cli.rs` 8, `crates/atip/src/input.rs` 7 | 15: `L0.bare`, `L0.unknown-operation`, `L0.version`, `L0.version-format`, `L1.argv-grammar`, `L1.catalog`, `L1.control-in-document`, `L1.flag-form`, `L1.help-json`, `L1.help-line`, `L1.input-conflict`, `L1.input-framing`, `L2.guide-commands`, `L2.help-guide`, `L2.skills` |
| PR 10 | 19 | `crates/atip-check/src/checks/http.rs` 20, `crates/atip/src/http.rs` 20, `crates/atip-check/src/driver/http.rs` 14, `crates/atip-check/src/checks/mod.rs` 14 | 8: `L0.http-authentication`, `L0.http-body`, `L0.http-media-type`, `L0.http-method`, `L0.http-order`, `L0.http-query`, `L0.http-too-large`, `L1.http-request` |
| PR 11 | 13 | `crates/atip/src/mcp.rs` 13, `crates/atip-check/src/checks/mcp.rs` 11, `crates/atip-check/src/checks/mod.rs` 8, `crates/atip-check/src/driver/mcp.rs` 6 | 5: `L0.mcp-no-prompt`, `L0.mcp-tools-list`, `L0.mcp-unknown-tool`, `L1.mcp-discover`, `L1.mcp-resolution` |
| PR 12 | 26 | `packages/atip/src/operation.ts` 15, `packages/atip/src/core.ts` 14, `crates/atip/src/plan.rs` 13, `crates/atip-check/src/checks/mod.rs` 11 | 11: `L0.envelope`, `L2.destructive-commit`, `L2.destructive-half`, `L2.destructive-preview`, `L2.destructive-stale`, `L2.dry-run`, `L2.guide-commands`, `L2.idempotency-key`, `L2.skills`, `L2.stream`, `L2.work` |
| PR 13 | 10 | `crates/atip-check/src/checks/mod.rs` 2, `crates/atip/src/input.rs` 2, `crates/atip/src/project/mod.rs` 2, `packages/atip/src/operation.ts` 2 | 2: `L2.batch`, `L2.stream` |
| PR 14 | 12 | `crates/atip-check/src/checks/mod.rs` 5, `crates/atip/src/http.rs` 5, `packages/atip/src/openapi.ts` 5, `crates/atip/src/outcome.rs` 4 | 4: `L0.http-content-type`, `L1.http-openapi`, `L2.http-accepted`, `L2.http-sse` |
| PR 15 | 11 | `crates/atip/src/mcp.rs` 18, `crates/atip/src/check/mcp_exchange.rs` 16, `scripts/check.ts` 15, `packages/atip/src/mcp.ts` 11 | 4: `L2.mcp-progress`, `L2.mcp-skills`, `L2.mcp-tasks`, `L2.stream` |

A rule appears under each pull request that moves one of its citations. Examples: the 51 files under `examples/` other
than `README.md` hold 385 citations, of which 381 are three description strings of the acme catalog repeated 127 times
each (`(Annex F3)` twice, `(Annex F5)` once). They come from `packages/atip/test/acme-schemas.ts` and
`acme-effect.ts` and change in PR 8. The other four are in `examples/plan-digest/` (PR 5, PR 12) and
`examples/http/create-with-id.json` (PR 10).

### 6.4. The size of the citation update

| Place | Citations | Files | Of which in code or message strings |
|---|---|---|---|
| `crates/` | 1,224 | 77 | 383 |
| `packages/atip/src` | 410 | 25 | 76 |
| `scripts/check.ts` | 224 | 1 | 113 |
| `examples/README.md` | 13 | 1 | — |
| **Total** | **1,871** | **104** | **572** |

By form: 789 `core N`, 468 annex (`Annex S2 rule 13`, `F4 rule 5`), 184 MCP, 163 HTTP, 154 CLI, 113 table labels.
The 88 rule definitions of `crates/atip-check/src/checks/mod.rs` carry 153 of them in the short form `core 5`,
`cli 6.1`, as the sections each rule enforces.
The 572 stand on lines of code and not of comment: rule definitions, messages and help text a user reads. A test that
compares message text would change with them (U, no test was run). 89 citations carry a step, rule or item number after the section and need the
finer anchor. Three cite a section that does not exist (C7).

Outside the four places, the same pattern finds: `approaches/` 239 in 3 files; `examples/` data 385 in 51;
`proposals/` 167 in 2; `packages/atip/test` 73 in 12; `packages/atip/README.md` 51; `CHANGELOG.md` 43; `schema/` 9 in 2;
`docs/atip.cli.json` 2; `README.md` 1. `decisions/` and `CHANGELOG.md` are history and keep their numbers. Inside
`spec/` the eight files refer to one another by path 297 times and carry about 924 bare section numbers; rewriting
those is the split itself. Appendix A gives the count of every file.

## 8. Contradictions met

Flagged and not fixed. Each must be settled before or in the pull request named.

| # | Contradiction | Where | Blocks |
|---|---|---|---|
| C1 | The specification is versioned as one, `MAJOR.MINOR.PATCH` (`2.0.0-draft`), and a tool declares "the minor"; ATIP-0000 6 gives each specification its own `<MAJOR>.<MINOR>` and has no PATCH | core 13.1, 13.5; ATIP-0000 6 | PR 1 (`versions`); owner question 1 |
| C2 | "Registry" names a tool's run-time list of codes and the repository's list of contracts | core 6.5, 6.6; ATIP-0000 5 | PR 1 wording |
| C3 | The level of several rules differs between core 3.2 and the checker. Core 3.2 puts section 4 at L1 and section 7 at L2. The checker judges at L0 an unknown operation, a bare collection and an unknown argument (`L0.unknown-operation`, `L0.bare`, `L0.unknown-argument`), the HTTP route, method and order checks (`L0.mcp-unknown-tool` (`ATIP-0040` 1.2), `L0.mcp-no-prompt` and the `ATIP-0039` 2.4 half of `L0.mcp-result`, `L0.http-method`, `L0.http-media-type`, `L0.http-query`, `L0.http-too-large`, `L0.http-body`, `L0.http-order`, and steps 1, 2, 3 and 5 of `L0.http-authentication`; `ATIP-0037` and `ATIP-0038` carry `x-level: L1` as the list gives it, and these rules cite `ATIP-0037` 2.1, 2.2, 2.3, 3.1 and 3.3, `ATIP-0038` 1 and 2, and for the discovery routes `ATIP-0052` 1.2, which carries `x-level: L1` too), `tools/list` (`L0.mcp-tools-list`) and `--version` (`L0.version`); and at L2 search, the idempotency class and the no-effect rule (`L2.search`, `L2.idempotency`, `L2.effects`), although 12.7 is L1 in core 3.2 and `effect` and `idempotency` are REQUIRED in every L1 operation document (12.5); and at L0 the `start`, `event` and `end` items of a stream (the `ATIP-0045` 1.1 half of `L0.envelope`), although streams are L2 in core 3.2 and `ATIP-0045` carries `x-level: L2`; and at L0 the content type of a stream (the `ATIP-0050` 1.1 citation of `L0.http-content-type`, `x-level: L2`). `L1.http-openapi` is at the level of `ATIP-0052` (`x-level: L1`, as the plan's row and core 3.2 give it); the ten `oas.*` rules of `scripts/check.ts` and `atip::check::http_exchange` (`oas.version`, `oas.info`, `oas.paths`, `oas.methods`, `oas.operation-id`, `oas.operation-members`, `oas.parameters`, `oas.request-body`, `oas.responses`, `oas.components`) have no level of their own and judge the document of `ATIP-0052` 1.1; and `ATIP-0052`, an L1 specification, carries in 1.1 item 1 a clause for L2 (the `info.description` it gives "at L2"); and at L1 the `capabilities` of the Skills and Tasks extensions that a server at L2 declares (`L1.mcp-discover`, which now cites `ATIP-0053` 2.1 and `ATIP-0055` 3.1, both `x-level: L2`, beside `ATIP-0012` 3.1; the L2 bullet of `server/discover` that PR 11 left in `binding-mcp.md` because `ATIP-0012` is L0 is now in those two, and no sentence of the three specifications of PR 15 names a level but L2) | core 3.2; `crates/atip-check/src/checks/mod.rs` | The level in the header of `effects`, `catalog-search`, `cli-help`, `http-request`, `http-request-order`, `mcp-call`, `mcp-tools`, `streams`, `http-streams`, `http-openapi`, `mcp-skills`, `mcp-tasks`; owner question 2 |
| C4 | Every problem body carries `type`, a URI of the error's registry entry, at L0; the route that serves it answers as `schema` does, which is L1, and core 6.5.3 says only that an L0 tool SHOULD offer the selectors; with `ATIP-0037` numbered, the sentences of `ATIP-0015` that rest on it are known: 1.1, the `type` row and its `GET /{surface}/schema/errors/<CODE>`, on `ATIP-0037` 1.1 (`{base}` and `{surface}`); 2.1, the route `GET {base}/{surface}/schema/errors/{CODE}` and its `HEAD`, on `ATIP-0037` 1.2 (the route of the root operation `schema`) and 2.2 (`GET` and `HEAD` on a `read` route), and `QUERY {base}/{surface}/schema` with `{"error": "<CODE>"}`, on `ATIP-0037` 1.2 and 2.1 (a non-control argument travels in the body of a `QUERY`) | http 3.1.2, 5.1.3; core 6.5.3 | PR 4 |
| C5 | The core defines which operations may declare `dryRun` by their HTTP method, while core 1.2 says the core is transport-free | `ATIP-0042` 1 (core 7.6), `ATIP-0018` 1.5 (S2 rule 1) | Not resolved by PR 12: `ATIP-0042` 1 says what core 7.6 said, by HTTP method, and cites `ATIP-0037` 3.3; before either leaves `draft` |
| C6 | One rule is written in two places: F4 rules 1 and 5 with Q5 rules 3 and 6; S1 items 1 and 2 and S2 rule 1 with core 4.1; core 4.5 with S1; cli 9.1 rule 1 with cli 2.1.1; core 14.3 with http 2.3 | as named | PR 2, 5, 7, 8, 9, 10 (P5 keeps one text); PR 5 kept S2 rule 1 once, in `operations` (its twins of core 4.1.2 and 4.1.3 dropped: the singleton bullet and R1, R3, R4), and left S1 items 1 and 2 where they are for `operation-design`; PR 7 dropped from S1 item 1 the three sentences that `ATIP-0018` 1.2 and 1.5 state and that cite nothing (the collection, the action, the root operation), kept the rest of item 1 and all of item 2 (each of its sentences cites `ATIP-0018`, and it adds the bare-noun rule), and dropped core 4.5, whose every clause is stated in `ATIP-0027` 1, `ATIP-0024` 2.1, `ATIP-0004` 4.1 or `ATIP-0019` 7.1; PR 8 dropped from F4 rules 1 and 5 the clauses on relations that Q5 rules 1, 3 and 6 state in full, kept of F4 rule 1 its first two sentences (they cite `ATIP-0032` 2) and the top-level half of its first bullet (Q5 rule 3 does not state it), and of F4 rule 5 everything on the top-level scope, and kept the two clauses of F5 on relations whole in `ATIP-0032` 4.1 and 4.2, where they restate Q5 rules 4 and 5 (C6 does not name them): a restatement left for a later revision, with the open proposal on relations; PR 9 dropped the first sentence of cli 9.1 rule 1, which cli 2.1.1 states in the same words (`ATIP-0033` 1.1; rule 1 of 5.1 now points to it), kept whole the sentence of core 4.1.4 on the CLI in `ATIP-0033` 1.3 (it restates 1.2 and adds that the pattern makes the derivation reversible; C6 does not name it), and left for a later revision the sentences of `ATIP-0018` 1.2 and 2 and of `ATIP-0019` 1.1, 4.2, 4.3, 5.1 and 6.1 that state again what `ATIP-0033` and `ATIP-0034` hold, and the sentence of `ATIP-0019` 2 on argv that a numeric word denotes the nearest binary64 value, which `ATIP-0033` 2.3 states in the same words; PR 10 dropped from core 14.3 the clauses on the carriers of `idempotencyKey` and of every other argument, which Table T2 of `ATIP-0037` 3 states in full (`ATIP-0037` 5.1 keeps the clause on access logs and the rule on secrets), and left for a later revision the sentences of `ATIP-0014` 2 on where `dryRun`, `commit`, `planDigest`, `limit`, `cursor`, `all`, `fields`, `where`, `sort` and `include` travel and of `ATIP-0014` 3.2 on `Accept-Query`, of `ATIP-0018` 1.2 on the `404` of a path with no collection route, of `ATIP-0018` 1.4 and 2 on the dot-segments a client refuses to render and on the `id` of `create` in the body, and of `ATIP-0022` 3.1 on the first path segment that state again what `ATIP-0037` holds; PR 11 kept whole the exception of core 11.2 (`ATIP-0040` 1.5) beside the sentence of `ATIP-0040` 1.4 that says the same of the hint of `WRONG_TOOL` in other words (C6 does not name them), and the five rows of Table T10 that answer a `tools/call` (`ATIP-0039` 3) beside the steps of `ATIP-0039` 1.1 and the rule of `ATIP-0040` 1.2 and 1.4 that they restate; PR 12 kept, beside what they restate and without a change, the bullets of `ATIP-0013` 2 and `ATIP-0014` 2 (preview and commit as MCP and HTTP answer it; that of `ATIP-0014` 2 also says where `If-Match` is not required, beside `ATIP-0041` 1.4), the pairing of `commit` and `planDigest` in `ATIP-0023` 1.1 beside `ATIP-0041` 1.3, the sentence of `ATIP-0039` 2.4 on an uncommitted destructive call beside `ATIP-0041` 1.1, the one-line meaning of each reserved argument in `ATIP-0019` 4.1 and of each flag in `ATIP-0033` 4 beside `ATIP-0041` to `ATIP-0044`, and the sentences of `ATIP-0035` 3 and `ATIP-0040` 3.1 and 4.1 that name `skills.list` and `skills.get` beside `ATIP-0046` 1; PR 14 kept, beside what they restate and without a change, Table T2 row, 3.2 and step 4 of the rendering of `ATIP-0037` on the header `Idempotency-Key` beside `ATIP-0049` 1.1, the rows of `ATIP-0014` 3 for `202`, `504`, `409` (`IDEMPOTENCY_KEY_CONFLICT`), `400` (a malformed `Idempotency-Key`) and the `text/event-stream` of `200` beside `ATIP-0051` 1, `ATIP-0049` 1.2 and `ATIP-0050` 1.1, step 11 of `ATIP-0038` Table T10 beside `ATIP-0049` 1.2, and `ATIP-0025` 2.1 on the derived document beside `ATIP-0052` 1. PR 15 kept, beside what they restate and without a change, the capabilities of the Skills extension in `ATIP-0053` 2.1 beside item 1 of `ATIP-0053` 1.1 and those of the Tasks extension in `ATIP-0055` 3.1 beside the first sentence of `ATIP-0055` 2.1, the row of Table T10 for an unknown URI in `ATIP-0053` 3 beside items 4 and 5 of `ATIP-0053` 1.1, and the rows of `ATIP-0055` 4 beside the first and the third bullet of `ATIP-0055` 2.4. PR 12 dropped `binding-http.md` 5.1.2 and `binding-mcp.md` 5.1.2, which state again the fold of the two guide operations that `ATIP-0037` 1.2 and `ATIP-0040` 1.1 hold, and left a pointer line in each |
| C7 | Checker citations have drifted. The HTTP citations were read in PR 10 and name the right step of `ATIP-0038` Table T10 in every place (`L0.http-method` step 4, `L0.http-media-type` step 6, `L0.http-query` step 7, `L0.http-authentication` steps 1, 2, 3 and 5, `L0.http-too-large` step 9, `L0.http-body` step 10). `mcp 5.3.4` no longer appears anywhere: the places that cited it read `5.3 steps 4 and 5` and `5.3 item 2` (an item of a list is a step or an item, ATIP-0000 and `scripts/citations.ts`), in `crates/atip/src/mcp.rs`, `crates/atip-check/src/checks/mcp.rs` and `packages/atip/src/mcp.ts`; section 5.3 went to `ATIP-0053` 1 in PR 15, which rewrote them: the three files read `ATIP-0053` 1.1 steps 4 and 5 and `ATIP-0053` 1.1 item 2, `mcp 5.3.4` appears in no file but this one, and the rules that cite those sections (`L2.stream`, `L2.mcp-progress`, `L2.mcp-tasks`, `L2.mcp-skills`, `L1.mcp-discover`) name them alike in the three places | `checks/mod.rs`, `crates/atip/src/mcp.rs`, `packages/atip/src/mcp.ts` | PR 15 |
| C8 | `decisions/README.md` sends the reader to `approaches/migration.md`, which is absent | `decisions/README.md` line 7 | none |
| C9 | Artifact outputs have no level in core 3.2 | core 3.2; cli 3.2 | PR 9 |
| C10 | ATIP-0000 says where every other repository keeps its parameters and not where atip does | ATIP-0000 2.2, 9; D57 | section 6.1 |
| C11 | Table labels T1 to T12 are shared by the three binding documents, the same label for the same aspect, so "Table T3" alone names three tables | the binding documents; 113 citations; PR 9 moved Table T9 of `binding-cli.md` to `ATIP-0034`, PR 13 moved its Table T8 to `ATIP-0048` (T7 and T10 of it stayed until C20 was settled and are now in `ATIP-0011` 2, so no table of `binding-cli.md` remains), PR 10 moved T1, T2 and T9 of `binding-http.md` to `ATIP-0037` and T10 to `ATIP-0038`; PR 14 moved T7 of it to `ATIP-0051`, T8 to `ATIP-0050` and T11 and T12 to `ATIP-0052` (the label T11 stood on the headings of 5.1 and 5.2 and on no table: it names `ATIP-0052` 1), and step 8 of its T10 to `ATIP-0049` 2; no table of `binding-http.md` remains; PR 15 moved T7 of `binding-mcp.md` to `ATIP-0055` 1, its T8 to `ATIP-0054` 1, and cut its T10 (the heading of 4.2 no longer names it): the rows of a malformed request are in `ATIP-0012` 2.4, the five rows of a `tools/call` in `ATIP-0039` 3, and the rows of the task methods and of the skill URIs in `ATIP-0055` 4 and `ATIP-0053` 3, so "Table T10" alone names the table of the document that cites it; the label T11 stood on the heading of 5.1 and is the table of `ATIP-0040` 4, so the stub's heading no longer carries it; no table of `binding-mcp.md` remains | every binding pull request |
| C12 | Core 3.2 offers paging "where offered", and core 4.1.5 gives every `list` `meta.page` and `limit`, `cursor`, `all` | core 3.2, 4.1.5, 8.1.1 | `requirement` of `paging`; owner question 2 |
| C13 | Two real dependencies run against the order of the list, so `depends` cannot state them without a cycle. `ATIP-0018` (operations) 1.2, 1.3 R5, 1.5 and section 2 rest on the tree, the collection and operation documents and `schema`, which `ATIP-0022` (catalog) defines, and `ATIP-0022` depends on `ATIP-0018` through `ATIP-0019`. `ATIP-0019` (input-document) 3.1 rests on "the operation's full argument set", defined only in `ATIP-0022` 7; 5.1 on `tree.arguments` (`ATIP-0022` 3.1); section 8 rule 3 on the `schemas` answer (`ATIP-0022` 6.1); and `ATIP-0022` depends on `ATIP-0019`. Section 4.1 foresaw both (cycles 4 and 8) and cut them by moving definitions, which a pull request that moves text word for word could not do | `ATIP-0018`, `ATIP-0019`, `ATIP-0022`; section 4.1 rows 4 and 8 | Before any of the three leaves `draft`: the definitions move (a revision of each, class by ATIP-0000 6.2), or the owner is asked if the boundary between the three has to change |
| C14 | One more real dependency runs against the order of the list. `ATIP-0019` (input-document) 3.1 makes the `where` and `include` properties of `Input` references to `Where` and `Include`, and section 8 rule 3 makes the layered `Where*` and `Include` schemas of a `schemas` answer equal the derivation from the `query` registry; the derivation is in `ATIP-0031` 6 and `ATIP-0032` 3, and `ATIP-0031` depends on `ATIP-0020`, which depends on `ATIP-0019`. The other citations of the new specifications from lower ones (`ATIP-0001`, `ATIP-0002`, `ATIP-0007`, `ATIP-0013`, `ATIP-0014`, `ATIP-0018`, `ATIP-0021`, `ATIP-0022`, `ATIP-0024`, and `ATIP-0029` and `ATIP-0030` to `ATIP-0032`) name where an optional feature is defined, and are mentions the lower text can be read and applied without | `ATIP-0019`, `ATIP-0031`, `ATIP-0032` | Before any of the three leaves `draft`, as for C13 |
| C15 | Two more real dependencies run against the order of the list. `ATIP-0019` 5.1 names the members of `cli` and leaves what each means to `ATIP-0033` 3, and `ATIP-0033` depends on `ATIP-0022`, which depends on `ATIP-0019`; `ATIP-0021` 3.1 leaves the rule that renders a step into a transport request to `ATIP-0034` 4, `ATIP-0037` 4 and `ATIP-0040` 2. The other citations of the four new specifications from lower ones (`ATIP-0010`, `ATIP-0018`, `ATIP-0019` 1.1, 4.2, 4.3 and 6.1, `ATIP-0022`, `ATIP-0027`, `ATIP-0029`, `ATIP-0030`, `ATIP-0031`) state their rule themselves or name where a CLI-only fact is defined, and are mentions the lower text can be read and applied without | `ATIP-0019`, `ATIP-0021`, `ATIP-0033`, `ATIP-0034` | Before any of them leaves `draft`, as for C13 |
| C16 | Three more real dependencies run against the order of the list. `ATIP-0017` 1.1 and 2.1 name the steps of `ATIP-0038` Table T10 at which a request without a credential is judged, and `ATIP-0017` is earlier in the list; `ATIP-0037` 1.3 and 2.3 name the order of `ATIP-0038` Table T10 (the `404` of an unknown path yields to the authentication steps, `OPTIONS` is answered in that order), and `ATIP-0038` depends on `ATIP-0037`; `ATIP-0025` 3 takes the path `{base}/{surface}/schema` from `ATIP-0037` 1 and does not depend on it, because `ATIP-0037` is later in the list. The other citations of the two new specifications from lower ones (`ATIP-0014` 3 and 3.2, `ATIP-0017` 2.1 on `Accept-Query`, `ATIP-0018` 1.2, 1.3, 1.4 and 2, `ATIP-0019` 4.2, `ATIP-0022` 3.1, `ATIP-0030` 1.1) state their rule themselves or name where an HTTP-only fact is defined, and are mentions the lower text can be read and applied without; `ATIP-0021` 3.1 is the real dependency of C15, now on `ATIP-0037` 4 | `ATIP-0017`, `ATIP-0025`, `ATIP-0037`, `ATIP-0038` | Before any of them leaves `draft`, as for C13 |
| C17 | Two more real dependencies run against the order of the list, and one reaches the other way. `ATIP-0012` 3.1 says that the result of `server/discover` carries the `instructions` of `ATIP-0040` 3.1, which defines their first line, and `ATIP-0040` depends on `ATIP-0039`, which depends on `ATIP-0013`, which depends on `ATIP-0012`; `ATIP-0025` 3 takes the tool `read` and the path of `schema` from `ATIP-0040` 1.1 as it takes the path from `ATIP-0037` 1 (C16). The other citations of the two new specifications from lower ones (`ATIP-0002` 4.3 for `NOT_OBJECT` and `WRONG_TOOL`, `ATIP-0012` 1 and 2.3, `ATIP-0013` 1.2 and the row of Table T3 for an unknown tool name, `ATIP-0025` 2.1, core 11.2) say what they say themselves or name where it is defined, and are mentions the lower text can be read and applied without. `ATIP-0039` cites `ATIP-0040` only at the two slots of cycle 12 (pointer items) and in the row of Table T10 for `WRONG_TOOL`, and does not depend on it; before `candidate` the two items are worded as named slots, so that `ATIP-0039` 1.1 reads as an order by itself. One rule is now apart from its exception: `ATIP-0021` 2.1 states in its last paragraph the rule that `ATIP-0040` 1.5 excepts and names no exception (core 11.2 stated both together); `ATIP-0021` is to say, without naming a binding, that a binding may except it | `ATIP-0012`, `ATIP-0021`, `ATIP-0025`, `ATIP-0039`, `ATIP-0040` | Before any of them leaves `draft`, as for C13 |
| C18 | The grouping of MCP tools by effect is open (open question O2 of the owner: by effect or by domain; judgement calls 28 and 38). `ATIP-0040` holds the grouping, and the specifications that name it too, which would change with it, are these: `ATIP-0039` 2.1 (`params.name` is the tool of the operation's effect), 2.3 (progress notifications "through `read`") and the first two rows of its Table T10 (`params.name` none of `read`, `write`, `destructive`; the tool of another effect; `WRONG_TOOL`), although judgement call 38 says that no other specification names the tools and the section 3 paragraph on Table T10 gives these rows to `mcp-call`; `ATIP-0013` 1.1, 2 ("Calling the `destructive` MCP tool without `commit`"), 3.1 and the failure row of Table T3 ("a call of an umbrella tool", "a wrong tool"); `ATIP-0002` 4.3 (`WRONG_TOOL`, "the umbrella tool of another effect") and the `reasons` row `INPUT_INVALID/WRONG_TOOL`; `ATIP-0021` 2.1 (the last paragraph has the exception that is `ATIP-0040` 1.5); `ATIP-0025` 2.1 (`tools/list` names the operations of each tool in an `enum`) and 3.2 (the schema through `read`); `ATIP-0012` 2.3 and 3.1 (`tools/list`, `instructions`); `ATIP-0053` 1.1 (the guides "through `read`") and `ATIP-0055` 1.1 and 2.1 (the monitor "through `read`"); core 15 (the sources table: "Three umbrella tools by effect"); and in `spec/binding-mcp.md` itself, that remain in the stub file: 1.1 and 1.3 (rows 1, 2, 3, 9), the heading and the contents line of section 2, 5.1.2, and 8.2 (the checker's list); `spec/core.md` 3.2, the MCP cell of the L1 row of the levels table ("Umbrella `tools/list` …"); and `ATIP-0013` Table T3, the row for a `params.name` that is none of the three tool names. `ATIP-0040` 1 to 4 would be replaced alone. No specification is changed by this note | `ATIP-0002`, `ATIP-0012`, `ATIP-0013`, `ATIP-0021`, `ATIP-0025`, `ATIP-0039`, `ATIP-0040`, `ATIP-0053`, `ATIP-0055`, `spec/core.md`, `spec/binding-mcp.md` | When O2 is decided |
| C19 | Rules of PR 12 that are apart from what they rest on, and items replaced by a pointer. (a) `ATIP-0042` 1 allows `dryRun` by HTTP method and says that `delete` has none because `ATIP-0041` 1.1 previews it, while `ATIP-0018` 1.5 says the same in its own words (C5); `ATIP-0044` 1.1 says that a preview or a `dryRun` of an `async` operation carries no `meta.work`, and `ATIP-0044` does not depend on `ATIP-0041` or `ATIP-0042` (both `optional`, one a mention); `ATIP-0043` 1 step 3 says that a repeat returns an accepted answer with the same `meta.work.id` and `ATIP-0043` does not depend on `ATIP-0044`, a conditional reference as cycle 17 says; `ATIP-0046` 1.2 writes the examples in the syntax of the CLI binding when the tool serves it, cites `ATIP-0033` 2 and does not depend on it (cycle 15). (b) `binding-http.md` 5.1.2 and `binding-mcp.md` 5.1.2 are each a pointer line in place of the paragraph that restated the fold. (c) Four mixed sentences stay whole in the new specification and the three that cite an old file are listed in 6.2: `ATIP-0041` 1.4 (the `If-Match` header), `ATIP-0044` 1.1 (an MCP task), `ATIP-0045` 1.3 (the three framings) and `ATIP-0046` 1.2 (the Skills extension). Before `candidate`: the two pointer lines are deleted when `http-request` and `mcp-tools` say, for the collection `skills`, that the fold of `ATIP-0018` 1.3 applies to it; `ATIP-0041` 1.4 loses the clause on `If-Match` to `ATIP-0014` 2, which says it; and each sentence of (c) is replaced by one that names no binding when the binding specification that takes its rest is numbered | `ATIP-0013`, `ATIP-0014`, `ATIP-0018`, `ATIP-0041` to `ATIP-0046`, `spec/binding-http.md`, `spec/binding-mcp.md` | Before any of them leaves `draft`, as for C13 |
| C20 | Settled. Table T10 of `spec/binding-cli.md` 6.4 was not an example only: its row 1 named, as malformed argv, an unclosed option and an unexpected operand, which no numbered specification refused (`ATIP-0033` 2.1 gave only the grammar that is accepted, and `ATIP-0034` 3.2 step 2 refused "malformed argv" without saying what is malformed). `ATIP-0033` 2.4 now states each case of malformed argv with its reason and `field`, and 2.5 the order of faults; `ATIP-0034` 3.2 step 1 refuses them before `--input` is read; rule 5 of `ATIP-0033` 5.1 is dropped; `ATIP-0011` 2 holds Tables T7 and T10 as informative examples, Table T7 pairing each state with its code as `ATIP-0044` 1.2 does; `spec/binding-cli.md` holds no rule | `spec/binding-cli.md` 6.2, 6.4; section 3 row `cli-exit-status`; `ATIP-0010`, `ATIP-0011`, `ATIP-0033`, `ATIP-0034` | none |
| C21 | Real dependencies of PR 13 against the order of the list, and mentions. `ATIP-0034` 2.2 and 3.2 step 1 name `ATIP-0047` 1.1 for the batch forms of `--input`, and `ATIP-0047` depends on `ATIP-0034`; `ATIP-0010` 1.2 and 2.1 name `ATIP-0048` 1 and 1.1 for the framing of the lines of a stream, and `ATIP-0048` depends on `ATIP-0010`. The other citations of the two new specifications from lower ones (`ATIP-0002` for the code `BATCH_INCOMPLETE`, `ATIP-0022` 5.3 and 7, `ATIP-0030` 6, `ATIP-0033` 5.2 item 5, `ATIP-0036` 2, `ATIP-0045` 1.3) name where a CLI-only fact is defined or point to the other half of a rule, and are mentions the lower text can be read and applied without. Rule 5 of `ATIP-0033` 5.2 is in two documents, the half on `mediaType` in `ATIP-0036` 2 and the half on batches in `ATIP-0047` 3, each pointing at the other; before `candidate` the two halves are worded as one list item of `ATIP-0033` 5.2 or as two rules with numbers of their own. The batch sentences of core 5.8 and annex F6 are in numbered specifications (`ATIP-0001` 1.7 on the `schemaVersion` of a batch output, `ATIP-0022` 5.3 on `batch: true`, `ATIP-0030` 6 on the batch input that selects the batch output) and were not moved: `ATIP-0047` ends section 2 with a sentence that points to them; they are not restatements of any sentence of `ATIP-0047`. They are rules about batches outside the specification of batches, and one of them stands in a mandatory L0 specification of the core (`ATIP-0001` 1.7 says which output's version an answer carries "on the CLI" for a batch) though batches are optional, L2 and of the CLI alone; whether they move to `ATIP-0047` or are worded without naming a binding is open, to be settled with C19 before `candidate` | `ATIP-0001`, `ATIP-0010`, `ATIP-0022`, `ATIP-0030`, `ATIP-0033`, `ATIP-0034`, `ATIP-0036`, `ATIP-0045`, `ATIP-0047`, `ATIP-0048` | Before any of them leaves `draft`, as for C13 |
| C22 | Real dependencies of PR 14 against the order of the list, and mentions. `ATIP-0037` 2.3 says that every discovery route of `ATIP-0052` 1 accepts `OPTIONS` in the order of Table T10, and `ATIP-0052` depends on `ATIP-0038`, which depends on `ATIP-0037`; `ATIP-0038` 1 names in step 1 the discovery routes of `ATIP-0052` 1.2 and in its row 8 `ATIP-0049` 2, which depends on `ATIP-0038`. The other citations of the four new specifications from lower ones (`ATIP-0014` 3 and the registry row `accepted` of `http-status`, which `ATIP-0051` owns and `ATIP-0014` 3 states; `ATIP-0025` 2.1; `ATIP-0037` Table T2 and step 4 of its rendering; `ATIP-0045` 1.3; the `409` and `400` rows of `ATIP-0014` 3) name where an HTTP-only fact is defined, and are mentions the lower text can be read and applied without. `ATIP-0052` is `mandatory` and L1 and cites three `optional` specifications where an operation declares `idempotencyKey`, a stream output or `async` (`ATIP-0049`, `ATIP-0050`, `ATIP-0051`), and two for cut nodes (`ATIP-0030`, `ATIP-0032`); these are conditional mentions (cycle 14), and `ATIP-0052` depends on none of them. The `binds` of the four is `tool` only (no sentence of them obliges a caller), where the plan's rows said `tool, caller` | `ATIP-0014`, `ATIP-0025`, `ATIP-0037`, `ATIP-0038`, `ATIP-0045`, `ATIP-0049`, `ATIP-0050`, `ATIP-0051`, `ATIP-0052` | Before any of them leaves `draft`, as for C13 |
| C23 | Real dependencies of PR 15 against the order of the list, and mentions. `ATIP-0054` 2.1 reports the progress of the wait of a monitor that `ATIP-0055` 1.1 defines, so `ATIP-0054` depends on `ATIP-0055`, which comes after it; `ATIP-0055` 1.1 and 2.3 name `ATIP-0054` 2.1 to say where the progress of a wait is and that tasks send none, and read without it, so `ATIP-0055` does not depend on `ATIP-0054` and there is no cycle. `ATIP-0053` 3 and `ATIP-0055` 4 are the two parts of one row of the table of framing failures and name each other; `ATIP-0053` is `mandatory` and `ATIP-0055` `optional`, so `ATIP-0053` depends on neither `ATIP-0054` nor `ATIP-0055`. `ATIP-0053` and `ATIP-0055` depend on `ATIP-0040` for the MCP tool `read` through which they say the guides and the monitor are served, which the plan's rows did not list (`guides`, `mcp-revision`; `accepted-work`, `mcp-result`). The other citations of the three new specifications from lower ones (`ATIP-0012` 1.1, 2.3 and 3.1, `ATIP-0013` 1.2 and the row of Table T3 for an accepted start, `ATIP-0039` 2.3 and 3, `ATIP-0045` 1.3, `ATIP-0046` 1.2) name where an MCP-only fact is defined and are mentions the lower text can be read and applied without. The `binds` of `ATIP-0053` and `ATIP-0054` is `tool` only, and that of `ATIP-0055` is `tool, host`: one sentence of `ATIP-0055` 2.3 obliges the MCP client ("A client ignores a `resultType` it finds inside the nested `result`"), and no sentence of the three obliges a caller; the plan's rows said `tool, host`, `tool, caller` and `tool, caller, host` | `ATIP-0012`, `ATIP-0013`, `ATIP-0039`, `ATIP-0040`, `ATIP-0045`, `ATIP-0046`, `ATIP-0053`, `ATIP-0054`, `ATIP-0055` | Before any of them leaves `draft`, as for C13 |

## 9. Open questions for the owner

1. **What does `meta.contractVersion` (`"2.0"`) name once each specification has its own revision?** Today it is the
   minor of one document (C1). Recommended: `atip/2` and its minors stay the wire contract; a minor is a fixed list of
   `<ID>@<revision>` kept by `versions`, so a tool still declares one string and a claim still reads
   `ATIP 2.0 CLI L2`. The alternative, a tool listing the specifications it implements as a NIP client does, changes the
   wire.
2. **How are a level and `requirement` stated per specification?** Recommended: the three cumulative levels stay a
   contract of `conformance`; each specification carries its level in its header (`x-level`), and the table of core
   3.2 is generated. `mandatory` means the party cannot omit it at that level; `optional` that it may at every level
   ("where offered"). On that reading 35 are mandatory and 20 optional. C3 and C12 need a ruling on the level of five
   specifications and on the `requirement` of `paging`.
3. **Is a feature of six lines a number of its own?** The test says yes for `cli-artifacts` (6), `catalog-search` (7),
   `warnings` (7), `dry-run` (9), `http-caching` (11), `cli-streams` (11) and `field-paths` (15). Recommended: yes,
   because each passes the test and a header costs little; if he prefers fewer, these seven fold into their
   neighbours and the count is 48.
4. **May a mandatory specification name an optional one in a conditional sentence without `depends`?** (rule P4)
   Recommended: yes. Otherwise the OpenAPI derivation is cut into four and every base table loses a row to a
   specification of two sentences.
5. **Which parties does `binds` name?** Main's list is tool, caller, host, checker. No MUST of the eight files binds a
   host or a checker today. Recommended: name all four in the parameters; bind `host` only on the MCP specifications
   where it acts on what the server declares; bind `checker` on none until the fixture and report of
   `approaches/checker.md` are proposed as a specification, which this split does not do.
