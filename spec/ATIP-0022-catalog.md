---
id: ATIP-0022
title: Catalog
status: candidate
requirement: mandatory
binds: [tool]
wire: atip/2
depends: [ATIP-0003@1.1, ATIP-0004@3.2, ATIP-0019@4.1]
registers: [catalog-rules, unknown-values]
conformance: spec/coverage.json
implemented-in: [packages/atip, crates/atip]
x-level: L1
revisions:
  - {rev: "1.0", date: "2026-12-03", class: major, author: atip-COL, reviewer: Spec2Review, summary: "first numbered draft: the documents a tool describes itself with and the `schema` operation that serves them, moved from the core and Annex S without a change of rule"}
  - {rev: "1.1", date: "2026-12-23", class: minor, author: atip-COL, reviewer: CoverageReview, summary: "5.2: a finer code registered in place of `INPUT_INVALID` MAY be listed, as both implementations accept"}
  - {rev: "1.2", date: "2026-12-23", class: minor, author: atip-COL, reviewer: CloseReview, status: candidate, summary: "candidate: every MUST names its check in `spec/coverage.json`, or the reason why no program can judge it"}
  - {rev: "1.3", date: "2026-12-24", class: minor, author: atip-COL, reviewer: SpecTextReview, summary: "2.1: the OPTIONAL operation member `planMemory` (5.1, ATIP-0041 1.6, issue #262)"}
  - {rev: "2.0", date: "2026-12-26", class: major, author: atip-COL, reviewer: McpShortTreeReview, summary: "3.1: on MCP the answer to `schema` without arguments MAY leave out of `operations` the entries of the operations of collections, all of them, and SHOULD then name the step to a collection", migration: "A reader of an MCP tree takes a collection with no entry in `operations` as listed by its collection document (4.1), and takes the effect of a step from the `enum` of `tools/list` (ATIP-0040 2). A tool that answers the whole tree changes nothing."}
  - {rev: "2.1", date: "2026-12-29", class: minor, author: atip-COL, reviewer: GroupsReview, status: candidate, summary: "2.1: the OPTIONAL `tree.groups` (3.1) and `guides` of a collection document (4.1); 2.1: a deployment MAY omit the operations of a feature that is off for the caller"}
  - {rev: "2.2", date: "2026-12-29", class: minor, author: atip-COL, reviewer: ShortFirstReview, status: candidate, summary: "3.1: an answer to `schema` without arguments whose tree carries `groups` MAY leave out the entries of the operations of collections on every binding, as MCP already may"}
  - {rev: "2.3", date: "2026-12-29", class: minor, author: atip-COL, reviewer: VerbsReview, status: candidate, decision: decisions/D77-closed-verbs.md, summary: "3.1 and 4.1: the OPTIONAL `tree.verbs`, the words of a tool that no listed verb names, and `singular` on a collection whose plural does not end in `s`; `search` declares `on`; contract 2.1"}
  - {rev: "2.4", date: "2027-01-01", class: minor, author: atip-COL, reviewer: IncludedRelationsReview, status: candidate, decision: decisions/D79-included-many-relations.md, summary: "4.1: optional `defaultLimit` on `many: true` relations in `query.relations`; contract 2.1"}
---

# ATIP-0022: Catalog

This specification defines, in the `atip/2` contract, the documents a tool describes itself with (tree, collection, operation, schemas, the two registries) and the `schema` operation that serves them.

The key words MUST, MUST NOT, REQUIRED, SHOULD, SHOULD NOT, RECOMMENDED, MAY and OPTIONAL are to be read as in BCP 14 (RFC 2119, RFC 8174) when, and only when, they appear in all capitals.

Shape: `schema/catalog.schema.json`; rules beyond the schema: section 7 and the other rules of the registry `catalog-rules` (normative).

## 1. The `schema` operation

1.1. At L1 every tool serves the root `read` operation `schema` on every binding it claims. Its answer envelope has
`meta.operation: "schema"` and `meta.schemaVersion` set to the declared minor (`"2.0"`). Its arguments select one of
eight `data.kind` documents:

| `schema` arguments | `data.kind` | Contents |
|---|---|---|
| `{}` (no arguments) | `"tree"` | The catalog tree (3.1), on MCP possibly without the entries of collections |
| `{"operation": "<id>"}` (an operation id) | `"operation"` | One operation document (5.1) |
| `{"collection": "<name>"}` (or `{"operation": "<collection>"}`) | `"collection"` | One collection document, its `query` registry, and its operations (4.1) |
| `{"operation": "<id>", "schemas": true}` | `"schemas"` | JSON Schemas for the operation's outputs, `Input` (and `Where`/`Include`), and `rejects` (6.1) |
| `{"errors": true}` | `"errors"` | The error registry (ATIP-0002 5) |
| `{"error": "<CODE>"}` | `"error"` | One error registry entry (ATIP-0002 5) |
| `{"warnings": true}` | `"warnings"` | The warning registry (ATIP-0003 1) |
| `{"warning": "<CODE>"}` | `"warning"` | One warning registry entry (ATIP-0003 1) |
| `{"search": "<TASK>"}` (OPTIONAL) | `"tree"` | The tree with `query` and matching operations ranked best first (ATIP-0026 1.1) |

1.2. The selectors `operation`, `collection`, `errors`, `error`, `warnings`, `warning` and `search` exclude one
another (`exactlyOne` when any is given; a selector at its default, such as `errors: false`, is not given, ATIP-0023 1.1;
except that `schemas: true` requires `operation` naming an operation and forbids the rest). Calling `schema` with
`operation` naming a collection (or with `collection`) and `schemas: true` is refused with `INPUT_INVALID`, `field`
`"/schemas"`. Calling `schema` with an unknown `operation` or `collection` is refused with `OPERATION_NOT_FOUND`,
`field` `"/operation"` or `"/collection"`, `expected` the valid ids.

1.3. At L1, calling `schema` with `errors: true` returns the full error registry, and with `error: "<CODE>"` returns
that code's entry (section 1). An unknown code, or a code present only in the warning registry (with `hint` pointing to
`schema` with `warning: "<CODE>"`), is refused with `INPUT_INVALID`, `field` `"/error"`. At L0, a tool SHOULD offer both.

1.4. Calling `schema` with `warnings: true` returns the warning registry, and with `warning: "<CODE>"` returns one
entry. A tool that registers no warning code answers `warnings: true` with an empty `warnings` array; a `warning` code
the registry does not hold, as when it is empty, is refused with `INPUT_INVALID`, `field` `"/warning"`, and carries
`expected` only when the registry is not empty (an `expected` is never empty). A tool MUST register every warning code
in the warning registry, and in the error registry only a code that can also be emitted as an error, with the same
meaning.

## 2. Statelessness

2.1. `schema` MUST answer without a local repository, workspace state, database, or environment variable, MUST NOT
refuse for missing context, and writes nothing (ATIP-0008 2). On a deployed HTTP or MCP server, a deployment MAY require
transport authentication before answering `schema` (refusing unauthenticated requests with `AUTHENTICATION_REQUIRED`)
and MAY omit operations the caller cannot use there: those the authenticated caller is not authorised to use, and those
of a feature that is off for that caller. For one build, one caller authorisation scope and one set of features, the
`data` of `schema` answers SHOULD be byte-identical across runs; `meta` MAY differ by its `x-` members (ATIP-0004 3.1),
such as a request identifier.

## 3. `tree`

3.1. A `tree` document (`data.kind: "tree"`) carries:

- `binding` (REQUIRED): `"cli"`, `"http"` or `"mcp"`.
- `level` (REQUIRED): `"L1"` or `"L2"`.
- `surface` (REQUIRED): the tool's surface version segment (`"v1"`, matching `^v[1-9][0-9]*$`), used as the first path
  segment on HTTP (ATIP-0037 1).
- `arguments` (OPTIONAL): non-empty array of argument objects (ATIP-0019 5.1) shared across operations, defined once here and
  referenced by name in operation documents.
- `collections` (OPTIONAL; required when any operation belongs to a collection): non-empty array of collection summaries
  `{collection, summary, parent?, singleton?, singular?, item?, query?}` in the order the tool declares them, the same in every
  answer, each parent collection before its child collections. The tool places the reserved collection `skills` in that
  order like any other.
- `groups` (OPTIONAL, contract 2.1): non-empty array of `{group, summary, collections}` in the order the tool declares
  them, the same in every answer. `group` is a word of an operation id (ATIP-0018 1.1), `summary` a non-empty string and
  `collections` a non-empty array of collection names. Each name in the `collections` of a group MUST be a collection of
  the same tree. A group name MUST NOT appear twice. A collection MUST NOT be in more than one group, and it MAY be in
  none. Every `tree` answer of a tool that declares groups carries `groups` as it carries `collections`. A catalog
  that lacks a collection, for its binding or for its caller (2.1), leaves it out of its group, leaves out a group left
  without a collection, and leaves out `groups` when no group is left.
- `verbs` (OPTIONAL, contract 2.1): non-empty array of `{verb, like, meaning, why}` in the order the tool declares them:
  the verbs of this tool that no listed verb names (ATIP-0018 1.5 to 1.7). `verb` is a word of an operation id
  (ATIP-0018 1.1), `like` the listed verb whose handling is nearest, `meaning` what the word does and `why` what a
  listed verb would lose. `like` MUST be a standard or a common verb. A declared `verb` MUST NOT be a listed verb, a word
  that a listed verb replaces, or a standard verb followed by a noun. A `verb` MUST NOT be declared twice. Each declared
  `verb` MUST be the verb of at least one operation of a collection. Every `tree` answer of a tool that declares verbs
  carries `verbs`. A catalog that lacks an operation, for its binding or for its caller (2.1), leaves out a word none of
  its operations has, and leaves out `verbs` when no word is left.
- `query` (OPTIONAL): the search query string, present only on a `search` answer (ATIP-0026 1.1).
- `operations` (REQUIRED): array of operation entries `{operation, summary, effect, on?}` in the order the tool declares
  them, the same in every answer that is not a `search` answer; a `search` answer ranks them best first (ATIP-0026 1.1).
  `effect` (`"read"`, `"write"`, `"destructive"`) is required on every entry. `on` (`"collection"` or `"item"`) is
  required on every action of a collection (ATIP-0018 1.5), `search` among them, and omitted on `list`, `get`, `create`,
  `update`, `delete` and on root operations.

The answer to `schema` without arguments MAY leave out of `operations` the entries of the operations that belong to a
collection in two cases: on MCP, because `tools/list` names every operation already (ATIP-0040 4.1), and on every binding
in an answer whose tree carries `groups`, because its caller finds an operation by its group and its collection, or by
`search`. An answer that leaves one of them out MUST leave out all of them and MUST keep every root operation (`schema`
among them, so the array is never empty) and every collection summary in `collections`. No member says that entries are
left out: on every binding a collection of `collections` that has no entry in `operations` has its operations in its
collection document (4.1), which is never empty. When entries are left out, the success envelope's `meta.next` SHOULD
hold one step, `{"operation":"schema","arguments":{"collection":"<name>"},"reason":"…"}`, where `<name>` is the first
collection of `collections` and `reason` says in a few words that a collection's operations are listed by its name
(ATIP-0021 1.1). No other answer leaves them out: CLI and HTTP answers whose tree carries no `groups`, `search` answers
and collection documents are as this section and section 4 give them. Where this contract speaks of the tree's
`operations` (`tree.operations`) elsewhere, it means them with nothing left out.

## 4. `collection`

4.1. A `collection` document (`data.kind: "collection"`) describes one stored collection:

- `collection` (REQUIRED): the collection name (ATIP-0018 1.1).
- `summary` (REQUIRED): non-empty description of the collection.
- `parent` (OPTIONAL): name of the parent collection (ATIP-0018 1.2).
- `singleton` (OPTIONAL, boolean, default `false` omitted): `true` when the collection is a singleton (ATIP-0018 1.2).
- `singular` (OPTIONAL, contract 2.1): the singular of a plural name that does not end in `s` (ATIP-0018 1.2), the same
  as in `tree.collections`.
- `item` (OPTIONAL): `"#/schemas/<Name>"`, naming the collection's item JSON Schema in the `schemas` answers of the
  collection's operations (6.1 and ATIP-0018 1.5; omitted on `skills`, ATIP-0046 1).
- `query` (OPTIONAL): `{defaultSort?, fields, relations?, limits}` declaring the collection's queryable fields, allowed
  comparison operators, sortability, includable relations (where each relation in `relations` is `{name, collection,
  many?, maxLimit?, defaultLimit?, fields?}`, with `maxLimit` REQUIRED when `many: true` and forbidden when `many` is
  `false` or omitted, and `defaultLimit` OPTIONAL on contract `2.1` when `many: true` and at most `maxLimit`) and query
  complexity limits (ATIP-0031 2 to 5, ATIP-0032 2).
- `guides` (OPTIONAL, contract 2.1): non-empty array of unique guide ids that apply to the collection. Each id MUST be
  one that `skills.list` lists (ATIP-0046 1). The collection document alone carries it: a summary in `tree.collections`
  does not.
- `operations` (REQUIRED): non-empty array of the collection's operation entries `{operation, summary, effect, on?}` as
  in `tree.operations` (3.1).

## 5. `operation`

5.1. An `operation` document (`data.kind: "operation"`) describes the call surface of one operation:

- `operation` (REQUIRED): the operation id (ATIP-0018 1.1).
- `summary` (REQUIRED): non-empty description of what the operation does.
- `effect` (REQUIRED): `"read"`, `"write"` or `"destructive"` (ATIP-0008 1).
- `on` (REQUIRED when `operation` is an action on a collection, `search` among them; omitted for `list`, `get`,
  `create`, `update`, `delete` and root operations): `"collection"` or `"item"` (ATIP-0018 1.5).
- `idempotency` (REQUIRED for `write` and `destructive`, omitted for `read`): `"replay-safe"`, `"content-keyed"`,
  `"appends"` or `"once"` (ATIP-0008 3).
- `effectNote` (OPTIONAL): effects of a successful run that `effect` does not state (such as writing an audit line,
  updating a local cache, or a CLI passthrough exit).
- `planMemory` (OPTIONAL, `destructive` operations only): an object; the operation keeps the digest of the plan it last
  showed a party (ATIP-0041 1.6). On the CLI it holds `directory` (REQUIRED): where the tool keeps what it remembers, an
  absolute path or one relative to the directory the tool runs in. On HTTP and MCP it is empty.
- `async` (OPTIONAL): `{monitor: "<operation_id>"}` when the operation starts accepted work (ATIP-0044 1.1).
- `arguments` (OPTIONAL): array of argument definitions or shared/reserved argument names (ATIP-0019 5.1).
- `constraints` (OPTIONAL): array of stateless multi-argument rules (ATIP-0023 1.1).
- `validators` (OPTIONAL): array of stateless checks outside the domain profile and constraint vocabulary (ATIP-0023 1.1).
- `errors` (OPTIONAL): array of non-implied error codes the operation can emit (5.2).
- `outputs` (REQUIRED): non-empty array of output declarations (5.3).
- `input` (REQUIRED): `{maxBytes, batch?, maxItems?}` bounding input size (and declaring CLI batch support where offered,
  ATIP-0047 2).
- `examples` (REQUIRED): non-empty array of complete valid input documents (`{...}`) that satisfy the operation's
  `Input` schema, the dot-segment and R2 rules on `id` and `parent`, the query profile rules, `constraints` and
  `validators`.

5.2. **Implied error codes and omitted defaults.** `operation.errors` lists every error code the operation can emit
except the implied core codes, which MUST NOT be listed:

- Always implied: `INPUT_INVALID` (a finer code registered in its place, ATIP-0002 4.2, is implied too and MAY be listed), `INPUT_CONFLICT` (on the CLI),
  `INPUT_TOO_LARGE` (since `input.maxBytes` is required), `OPERATION_NOT_FOUND`, `OPERATION_REQUIRED`,
  `AUTHENTICATION_REQUIRED`, `INTERNAL`.
- Implied when the feature is declared: `BATCH_INCOMPLETE` when `input.batch` is `true`; `PLAN_STALE` when `commit` is
  in `arguments`; `IDEMPOTENCY_KEY_CONFLICT` when `idempotencyKey` is in `arguments`; `CURSOR_INVALID` when `cursor` is
  in `arguments`.

In every `schema` document (`tree`, `collection`, `operation`, and registry entries), any member whose value equals its
default is omitted: `required: false`, `repeatable: false`, `singleton: false`, `many: false`, `sortable: false`,
`verdict: false`, `default: null` (or `false` for `boolean`, `0` for `cli.count`), `valueType: "string"`, output
`kind: "report"`, output `schemaVersion: "1.0"`, `input.batch: false`, and any empty array (`arguments: []`,
`errors: []`).

5.3. **Outputs.** `outputs` lists every output shape the operation produces, as one of three closed branches
(`schema/catalog.schema.json`):

- **Report output** (`kind: "report"`, the default, omitted): `{kind?, schemaRef, schemaVersion?, batch?, when?,
  fields?}`. `schemaRef` (`"#/schemas/<Name>"`, REQUIRED) resolves in the operation's `schemas` answer (6.1) to the
  JSON Schema of `data` (on a `list` operation, an object schema with `required: ["items"]` where `items` is an array of
  the collection's item schema; or `items[].data` of a CLI batch report when `batch: true`). `schemaVersion` defaults to
  `"1.0"` (omitted at default). `when` (OPTIONAL) states in words which request arguments select this output when an
  operation has more than one output. `fields` (OPTIONAL, `{records, paths, keep?, default?}`) declares field selection
  (ATIP-0030 1.1 and 2 to 6, ATIP-0029 1; when the collection declares `query.relations`, the output's selectable paths and cut
  nodes include each relation's target selectable paths, ATIP-0032 2). `batch: true` (OPTIONAL, CLI catalog
  only) marks a CLI batch report output (ATIP-0047 2).
- **Stream output** (`kind: "stream"`, REQUIRED; at most one stream output per operation): `{kind: "stream", schemaRef,
  eventRef, schemaVersion?, when?}`. `eventRef` (`"#/schemas/<Name>"`, REQUIRED) is the JSON Schema of stream `event`
  item `data`, and `schemaRef` is the JSON Schema of the `end` item's `result.data` (ATIP-0045 1.1).
- **Artifact output** (`kind: "artifact"`, REQUIRED, CLI catalog only): `{kind: "artifact", schemaRef, mediaType,
  schemaVersion?, when?}`. `mediaType` (`^[a-z]+/[a-zA-Z0-9.+-]+$`, REQUIRED) is the media type of the raw bytes printed
  in CLI text mode, while `schemaRef` is the JSON Schema of `data` in JSON mode (ATIP-0036 1).

## 6. `schemas`

6.1. Calling `schema` with `{"operation": "<id>", "schemas": true}` returns `data.kind: "schemas"`, `operation: "<id>"`,
`schemas: {"<Name>": <JSON Schema>, ..., "Input": <derived Input schema>}`, and `rejects` (when the operation has
`validators`). `schemas` holds:

1. Every JSON Schema named by `schemaRef` or `eventRef` in `operation.outputs`, every JSON Schema referenced from
   `Input` via `#/schemas/<Name>` (namely `Where`, `Where0`…`Where<limits.depth>`, `WhereField<k>`, `Include`,
   `WhereRelation<m>Level<d>`, and `WhereRelation<m>Field<k>`, ATIP-0031 6, ATIP-0032 3), and any schema reachable from
   them via `#/schemas/<Name>`, each compiling under JSON Schema draft 2020-12.
2. The operation's derived `Input` schema (ATIP-0019 3.1) under the reserved key `"Input"`.

## 7. Self-description rules

Every `schema` answer satisfies the rules below. An operation's full argument set is its own argument objects, the
shared tree arguments and reserved arguments it names by string, and the reserved arguments its document implies
(`fields` when an output declares `fields`, ATIP-0019 5.1).

2. **Schema references.** Every `schemaRef`, `eventRef` and `#/schemas/<Name>` reference in `Input` names a member of
   `schemas` in the `schemas` answer (6.1), by membership (`false` is a valid schema). The `schemas`
   answer holds exactly the schemas reachable from the operation's `outputs` and `Input` via `#/schemas/<Name>`, plus
   `Input` itself (which no `schemaRef` or `eventRef` takes) and `rejects` when the operation declares `validators`.
   Every member compiles under JSON Schema draft 2020-12; no two outputs share a `schemaRef`.
7. **Outputs.** Outputs are told apart pairwise by `when` (or `batch` on the CLI, `ATIP-0047` 3); at most
   one has neither.
11. **Examples.** Every entry of `examples` in an operation document is an input document that validates against the
    operation's derived `Input` schema (and any `Where`/`Include` schemas it references) and satisfies the dot-segment
    and R2 rules for `id` and `parent`, the query profile rules of ATIP-0031 and ATIP-0032, and every declared constraint
    and validator (5.1).
15. **Omitted defaults and shared arguments.** A document carries only what its declared minor defines (ATIP-0004 2.4), and no member has its default value (5.2). Every string entry in an operation's `arguments`
    names a shared argument in `tree.arguments` or a reserved argument the document does not imply; every shared
    argument in `tree.arguments` is named by at least one operation; and a string reference and an object never give
    the same argument twice.
17. **Schema dialect subset.** Every JSON Schema a catalog publishes, in outputs, events, domains and the `schemas`
    answer, stays within the subset of draft 2020-12 that tools such as zod read: no `if`, `then` or `else`, no
    `unevaluatedProperties` or `unevaluatedItems`, and no `dependentRequired`, `dependentSchemas` or `dependencies`. A
    conditional rule is a `oneOf` of closed branches.
