# Examples for atip/2

Documents and recorded exchanges that `scripts/check.ts` checks, run by `scripts/validate.sh`. Everything outside an
`invalid/` directory must pass; everything inside one must be rejected for the rule its `EXPECTED.tsv` line names (see
"The manifest"). A
document is read with zod (`z.fromJSONSchema` over the schemas in `schema/`, their cross-file `$ref`s bundled), then
through the rules a schema cannot state. The checker is a non-normative tool that tests documents; the specification
(`spec/`) defines conformance.

```
examples/
  core/          the documents of the core: `schema` answers, envelopes, streams, input documents
  cli/           recorded exchanges of the CLI binding, and `--input` framing documents
  http/          recorded exchanges of the HTTP binding
  mcp/           recorded exchanges of the MCP binding
  advisories/    what a SHOULD check names in the reference tool, one record per advisory
  <each>/invalid/  one broken rule per file
```

## Plan digest vectors

`plan-digest/` holds the test vectors of the plan digest that `ATIP-0041` 1.2 recommends: each file has a `plan`, its RFC 8785
(JCS) text in `canonical`, and its `digest`, `sha256:` and the lower-case hexadecimal SHA-256 of that text. They bind no tool
that computes its digest another way (the form is a SHOULD). `scripts/plan-digest.ts` recomputes them in `scripts/validate.sh`,
and the Rust crate `atip` and its test `plan_digest_vectors` run them against `atip::jcs` and `atip::plan`. The expected values were
computed with two implementations other than `scripts/plan-digest.ts`.

## The reference tool: `acme`

`acme` 1.0.0 is a synthetic tool that claims ATIP 2.1 CLI L2, HTTP L2 and MCP L2: it registers `DEPLOYMENT_TIMEOUT`, which
it answers `503` (ATIP-0014 3). Its **CLI catalog** is the reference, in `core/schema-*`: the full one, with every `cli`
member and the batch of `members.tag`. The checker derives the catalog of
the other bindings from it by the rule of ATIP-0025 2.1: no `cli` member, no batch, and no operation with a `path`
argument unless the binding shares a file system with its caller. The HTTP catalog therefore lacks `lint`; the MCP examples
run over stdio, so theirs keeps it. HTTP serves surface `v1` under the base `/api`.

| Collection / operation | What it witnesses |
|---|---|
| `members` (`list`, `get`, `create`, `update`, `delete`, `tag`, `select`, `prune`, `export`, `roster`, `find`) | the query profile (`where`, `sort`, `include`, the relation `owners`, `limits`), field selection with relations and with two keys of one declared map (`attributes.region`, `attributes["http.status-code"]`, listed in `meta.fields` at the place of `attributes`), an item action (`tag`), collection actions (`select`, `prune`), a destructive preview and commit, a batch, a validator and its `rejects` |
| `users` | the target of the relation `owners`; a collection with a query registry and `GET` routes |
| `deploys` (`create`, `get`, `history`) | accepted work and its monitor (`wait`, `timeout`), an idempotency key, every ending, `410` for an expired item; its `item` is the `DeployStatus` that `get` answers |
| `pages` (`label`, `recent`) and `comments` (child of `pages`) | `dryRun`, a nested route (`POST /v1/pages/{parent}/comments`, `201` with `Location`), `STORE_UNAVAILABLE`; `pages.recent` is an action on the collection, so `recent` is no `id` of a page and no `parent` of a comment (R2); `/v1/pages` has no route of its own and answers `404`, and so does every path that stops matching: `/v1/pages/{id}/comments/{id}/nope` lists `comments.*` (the deepest collection the path resolved), `/v1/pages//comments/nope` and `/v1/pages/recent/comments/nope` list `pages.*` (an empty segment matches nothing; `recent` ends the route), `/v1/members/` and `/v1/members/%FF` list `members.*` |
| `quota` | a singleton (`GET /v1/quota`); its `item` is the `Quota` that `get` answers |
| the groups `delivery`, `directory` and `wiki` | `tree.groups`: every collection but `skills` in one group; `deploys` names the guide `deploy` in its collection document (`guides`) |
| `filters` (`test`) | a `json` argument whose domain admits `true`, `false` and objects |
| `skills` (`list`, `get`) | the guides, open without a credential, the Skills extension on MCP |
| `build`, `lint`, `schema` | a stream, a `path` argument, the self-description |

## `core/`

| Name | Checked as |
|---|---|
| `schema-<kind>-acme[.<scope>]….json` | a `schema` answer (`tree`, `collection`, `operation`, `schemas`, `errors`, `error`, `warnings`, `warning`): `catalog.schema.json`, then the catalog rules (collections, R1 to R5, the query registry, ATIP-0022 7), the registries |
| `report-*.json` | an envelope against the reference catalog |
| `stream-*.ndjson` | a stream |
| `input-acme.<operation>.<case>.json` | an input document: the derived `Input`, id and parent rules, the query limits and semantics, constraints |
| `schema-<kind>-<other tool>.json` | a `schema` answer of another tool, judged by shape alone |

Every document that is not an input document is stored compact. The scenario names (`report-acme-members.list-page-1`) are
what the exchanges of the bindings refer to. In an invalid `schema-*` file the document under test replaces its counterpart
in the catalog; its tree entry, its collection document and its derived `Input` follow it, so that the case breaks one
rule (agreement between the tree and the documents is what the `schema-tree-*` cases break). A tree of `binding: "http"` or
`"mcp"` is judged in the catalog that binding serves (the full catalog less what it omits, ATIP-0025 2.1), so the
`schema-tree-acme.http-*` cases break the rules of ATIP-0025 4 rule 16 and nothing else.

`core/accepted/` holds `schema-operation-acme.*` documents that take the place of their counterpart as an invalid one does, and
that the catalog must then accept with no problem: an operation that defines the shared argument `team` in full (ATIP-0019 5.1).
The refused ways to change it are in `core/invalid/` (`…members.export.shared-argument-*`).

The invalid `input-acme.*-before-*.json` documents break two classes of ATIP-0024 1.1 step 2 at once, one pair per adjacent
boundary (limits, `id`/`parent`, the query profile, `maxLimit`, `Input`: required, then unknown keys, then values); the
manifest line names the class that is reported. A `search` answer lists entries of the tree unchanged, in the tool's own
order (`schema-tree-acme.search-ranked.json`).

## Recorded exchanges

A file in `cli/`, `http/` or `mcp/` is one session: `{binding, tool, title, base?, transport?, authentication?, catalog?, exchanges}`.
`base` is the HTTP URL prefix, `"transport": "stdio"` marks an MCP server that shares a file system with its caller.
`catalog` is `{operations?, collections?, schemas?}`, each a list of documents: the session talks to the reference catalog of `acme`
with those documents replaced (`http/openapi-async-preview.json`: an async `deploys.create` that can dry-run, an async destructive
`members.prune`; `mcp/tasks-lookup.json`: a `deploys.get` that can answer `STORE_UNAVAILABLE`, `DEPLOYMENT_DENIED` and
`INPUT_INVALID` on `/id`; `http/relations-limits.json`: `users` with two `many` relations; `http/create-with-id.json`: a `create` that declares a client-chosen `id`, a member of the body; `http/required-key.json` and `cli/required-key.json`: a `deploys.create` that requires `idempotencyKey` and lists `IDEMPOTENCY_KEY_REQUIRED`). The replaced catalog is
judged like any other. Each exchange has a `request` and a `response`, and optionally `scenario` (a document of `core/` the recorded envelope
must equal), `from` (`{exchange, next}`: the request is the rendering, ATIP-0034 Table T9, ATIP-0037 Table T9, ATIP-0040 Table T9, of that `meta.next` step) and, on MCP,
`notifications`.

The answer of a few operations is fixed by their arguments alone (`build` decides from `quiet` and `verbose`, and reads no
store): within one session, equal arguments get equal answers anywhere, whatever happens between. Left out of the comparison
are the requests refused before the operation runs, for a reason that is no argument of it: no credential or an invalid one,
a framing failure, `WRONG_TOOL` (ATIP-0024 1.1 step 1). No such rule holds for the other operations (a monitor answers `working`,
then `completed`). `mcp/invalid/stream-equal-arguments-other-answer.json` and
`http/invalid/build-answer-changes-after-unrelated-write.json` are the two witnesses.

Every file of `cli/`, `http/` and `mcp/` (the `invalid/` ones too) is `JSON.stringify(value, null, 2)` and a newline, so a
person can read it and a diff shows what changed; the checker fails on any other layout. An invalid session holds the
exchange under test and the exchanges it depends on (the `from` predecessor of a step, an earlier exchange whose state the
check reads), no more.

A CLI exchange records `request.argv` and `response` `{exit, stdout}`. The exit follows ATIP-0011 Table T3; flags and `--input` must give one answer.
`input-acme.members.tag.*.json` hold values of `--input`.

An HTTP exchange records `request` `{method, path, headers, body}` and `response` `{status, headers, body}`; header names are lower case. A
failure body is a `application/problem+json` object (`type`, `title`, `status`, `detail`) around the envelope. Routes and
methods follow ATIP-0037 1 and 2 (`GET`/`HEAD` when no body argument is required, `QUERY` otherwise, `OPTIONS` with
`Allow`, `Accept-Query` and `Link: rel="service-desc"`); statuses, `Location`, `Retry-After`, `Link: rel="next"`,
`Cache-Control` and `ETag` follow ATIP-0014 Table T3, ATIP-0014 2 and ATIP-0016 1. `precedence.json` records ATIP-0038 Table T10; `openapi.json` the OpenAPI
document, the api-catalog and the discovery methods; `routes.json` the methods of one path.

An MCP exchange is JSON-RPC of MCP `2026-07-28`: `_meta` carries the protocol version and client capabilities, every result has
`resultType`, the three umbrella tools `read`, `write`, `destructive` take `{operation, arguments}`; a result holds
`content` (one compact text block mirroring `structuredContent`) and `isError`. `tasks.json` records the Tasks extension
(`CreateTaskResult`, `tasks/get`, `-32021`, `-32602`), `skills.json` the Skills extension, `tools-list.json` discovery.

## What the checker derives

| Surface | Derivation |
|---|---|
| `Input` and its layers | an object, `additionalProperties: false`, one property per argument (shared, reserved and full forms), `limit.maximum` from `query.limits.maxLimit`, `where` and `include` as the layered `Where*` and `Include` schemas of the query registry |
| OpenAPI 3.2.1 | per route one path item; `GET`, `QUERY`, `POST`, `PATCH`, `DELETE`; `operationId` `<operation>` (`<operation>.get` for the bodiless `GET` of a read with a `QUERY`), parameters (path, controls, `Idempotency-Key`), `requestBody`, one response per status, `itemSchema` for a stream; `components.schemas` as `<operation>.<Name>` |
| MCP `tools/list` | the tools of the effects the MCP catalog has, each with an `enum` of its operation ids (ATIP-0040 4.1) |

## `advisories/`

`generator-acme.tsv` lists what the advisory of ATIP-0052 1.1 item 5 names in the schemas of acme's operations (the HTTP
catalog): one line per keyword a generator cannot type, `operation`, a tab, the JSON Pointer in the `schemas` member of its schemas answer, a tab, what it is,
in the order `scripts/check.ts` and `atip::check::generator_advisories` both produce. They are acme's deliberate edge cases:
`Member.badge` (an `enum` of objects), `Member.note` (`not`) and `Member.attributes` (a `type` array of several types) in
each of the four operations that answer a `Member`, and the `filter` and `scope` arguments of `filters.test`. The checker and
the crate's test `generator_advisories` fail when their derivation differs from the file.

## The manifest

Each `invalid/` directory has an `EXPECTED.tsv`: one line per file, `file<TAB>rule-id[<TAB>extra ids<TAB>reason]`. Rule ids
are defined once in `scripts/check.ts` with `rule("…")`, next to the checks that emit them; they are not message wording.
The checker fails when

- a file has no line, or a line has no file;
- the first problem it finds has another rule id than the line;
- the file breaks more than one rule and the extra ids are not listed (comma-separated, third column) with a reason
  (fourth column). Extras are only for rules that cannot be told apart in one file, such as a report schema and a preview
  rule both requiring the field the case removes.

The checker also fails when a rule id is no invalid example's FIRST problem, unless `RULES_WITHOUT_EXAMPLE` in `scripts/check.ts`
lists it with the reason no document can express its input, and when an example does reach a rule that table lists. So a
check no file exercises cannot stay in the checker unseen: it gets an example, or is deleted when a shape check already
rejects every input it could see, or is listed.

Check every example with `TMPDIR=<scratch dir> scripts/validate.sh`.
