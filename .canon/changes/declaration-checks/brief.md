---
touches: []
waive:
  - rule: prose.code-citation
    section: intent
    reason: "The error code and argument name are contract terms a tool author writes."
  - rule: prose.code-citation
    section: flow
    reason: "The error code and argument names are contract terms a tool author writes."
  - rule: prose.code-citation
    section: detail
    reason: "This is a package API check: the request asks for the function, schema keyword, file and line of each rule."
  - rule: prose.code-citation
    section: acceptance
    reason: "The test shapes and schema keywords are the inputs a reader needs to run the check."
  - rule: prose.code-citation
    section: questions
    reason: "Argument and member names are contract terms."
  - rule: prose.length
    section: detail
    reason: "The request asks for every judged schema form, error text and affected file to be settled here."
  - rule: prose.length
    section: brief
    reason: "The request asks for every judged schema form, error text and affected file to be settled here."
---

# Refuse a create without a top-level id and an orphan idempotency conflict at declaration

## Intent

`@monotide/atip` accepts two declarations that break the contract (issue #199):

1. A `create` whose `201` can lack `Location`, because its answer need not carry a top-level string `id`. ATIP-0018 1.5 says the answer is the created item and carries `id`; ATIP-0014 Table T3 puts it in `Location`. Field selection can also cut a declared `id` out of the answer. Only a probe of a running server shows either.
2. An operation without `idempotencyKey` that declares `IDEMPOTENCY_KEY_CONFLICT`. That argument alone implies the code (ATIP-0022 5.2, ATIP-0043 1.4), so the catalog lists a failure the operation cannot have.

## Desired outcome

==**Defining a tool that breaks either rule throws, naming the operation and the rule.**== A tool that keeps both serves the same catalog and answers as before. The package is released as `@monotide/atip` 0.6.0, because a tool that breaks a rule must change before it upgrades.

## User flow

==**Every refusal happens when the tool is declared, before it serves a request.**==

- **F1:** A tool author declares a `create` that answers the created item → defines the tool → it is defined; it throws when the answer can lack a string `id`, by its schema or by field selection.
- **F2:** An author composes that answer from references, intersections or unions → defines the tool → a shape that may lack `id`, or may be no object, throws.
- **F3:** An author gives a `create` several outputs, or a `dryRun` → defines the tool → it throws unless the item-creating answer can carry `id`.
- **F4:** An author declares a `create` that accepts work, streams, or has no collection → defines the tool → of these, the streaming one is held to the rule.
- **F5:** An author declares `IDEMPOTENCY_KEY_CONFLICT` → defines the operation → it is accepted with `idempotencyKey` and throws without it.
- **F6:** An author upgrades to 0.6.0 → reads the changelog → knows which declarations to change.

## Step detail

### F1 The created item carries id

The check runs where `defineTool` builds the catalog. It needs the output's published JSON Schema and the named `schemas` it refers to, which are derived there. Deriving them in `defineOperation` too would convert every output twice.

It judges a `create` of a collection that declares no `async`: the data schema of each report and artifact output, and the end result of a stream output. Stream events and the CLI batch report are not judged.

==**The data must be an object, with `id` required and a string, at the top level.**== An object is `type: "object"`. A string is `type: "string"` or a string `const` or `enum`. F2 reads compositions. A missing, optional, nullable, non-string or nested `id` (`{channel: {id}}`) fails.

Message:

```
<operation>: output <Name> is not an object with a required string id: a create answers the created item with its id (ATIP-0018 1.5, ATIP-0014 Table T3)
```

**Field selection.** A response keeps the selected paths (or `default`) and `keep`, and the `201` reads `id` after that cut (ATIP-0030 1.1). So a judged report output that declares `fields` with `records: ""` must list `id` in `fields.keep`. `keep` and `paths` are disjoint (ATIP-0030 7), so `id` leaves `paths` and `default`; `?fields=id` still works. With `records` below the top, `id` is never cut.

Message:

```
<operation>: output <Name> declares fields without id in keep, so a field selection can drop the id a create answers (ATIP-0014 Table T3, ATIP-0030 1.1)
```

Source: packages/atip/src/catalog.ts:426-446, packages/atip/src/tool.ts:85, packages/atip/src/core.ts:912-913, packages/atip/src/http.ts:454-459, packages/atip/src/fields.ts:175-194

### F2 Composed schemas

Three facts are each answered for the whole schema: the data is an object, `id` is required, and `id` is a string. The `id` property's own schema is read the same way.

| Schema | A fact holds when |
|---|---|
| direct `type` or `required` | the schema says so itself |
| `$ref` to a named schema | the target says so |
| `allOf` | any member says so; different facts may come from different members |
| `oneOf`, `anyOf` | every branch says so |

A reference that resolves to no named schema, or only circles back, says nothing. These therefore fail:

- an `item | null` union;
- `type: ["object", "null"]`;
- a schema with no `type`.

Source: packages/atip/src/schemas.ts:95-128

### F3 Several outputs and dryRun

- Without `dryRun`, every success answer is a `201`: every output must pass, whatever its `when`.
- With `dryRun`, a dry run answers `200` with a report of what would change (ATIP-0042 1), which may have no `id`. The package does not read the prose of `when`, so at least one output must pass.
- One output that is a union of the item and a dry-run report is refused on purpose, although its real answer carries `id` today. F2 asks every branch.

The author of such a union migrates in three steps:

1. Declare two outputs, one for the item and one for the report.
2. Give each a `when` (ATIP-0022 7 rule 7).
3. Name the output in the handler's answer, or the operation answers `INTERNAL`.

The field selection rule of F1 covers every report output that declares `fields` with `records: ""`. The package applies the first such declaration to every answer, the created item included. A dry-run report without `id` cannot keep it (ATIP-0030 7), so that report declares no `fields`.

When every output fails in a `dryRun` create with several outputs, the message is:

```
<operation>: no output of <Name>, <Name> is an object with a required string id: a create answers the created item with its id (ATIP-0018 1.5, ATIP-0014 Table T3)
```

Every other schema failure uses the F1 message, naming the first failing output.

Source: packages/atip/src/catalog.ts:282-308, packages/atip/src/core.ts:699-732, 899-902 and 920-926

### F4 Accepted work, streams and a root create

| `create` | Judged | Why |
|---|---|---|
| declares `async` | no | it answers `202`, or `200` on a dry run, never `201`; its data reports the acceptance (ATIP-0044 1.1) |
| stream output, no `async` | yes | the end result is the created item (ATIP-0018 1.5), although HTTP answers `200` with no `Location` (ATIP-0050 1.1) |
| root operation named `create` | no | the standard verbs belong to a collection (ATIP-0018 1.5); a root operation has no item |

Source: packages/atip/src/operation.ts:541, packages/atip/src/core.ts:902-906, packages/atip/src/http.ts:438-460

### F5 The conflict code

`defineOperation` refuses this, since the operation's spec is all it needs. Without `idempotencyKey` in the input, the code may not appear in `errors`, in a validator's `error` or in a constraint's `code`. A reconciliation already requires the key.

Message:

```
<operation>: IDEMPOTENCY_KEY_CONFLICT is declared only by an operation that takes idempotencyKey (ATIP-0022 5.2, ATIP-0043 1.4)
```

With the key, declaring the code stays accepted, unchanged:

- The package leaves implied codes out of the published `errors`, so the catalog already obeys ATIP-0022 5.2.
- The declaration is how a tool gives the code its own wording in the error registry.
- Refusing it would break conforming tools and change nothing a caller sees.

A tool-level `errors` entry that no operation lists is not refused.

Source: packages/atip/src/operation.ts:594-610, packages/atip/src/catalog.ts:261-280, 474-484 and 718

### F6 Release 0.6.0

| File | Change |
|---|---|
| `packages/atip/package.json` | version 0.6.0 |
| `CHANGELOG.md` | `## TypeScript 0.6.0 (<date>)` above the newest released entry: the refusals and the fixes below |
| `packages/atip/README.md` | the rules beside the standard verbs |
| `approaches/typescript.md` | version 0.6.0 (lines 3 and 17) and the refusals under "What is checked at declaration time" |
| `spec/status.json`, `spec/STATUS.md` | regenerated by `bun scripts/status.ts --write`, which also records this change; no `--run`, which verifies the Rust checker |
| `packages/atip/test/export-surface.json` | unchanged: no export is added or removed |

The changelog names a fix for each refusal:

| Refused | Fix |
|---|---|
| no required string `id`, or no object | answer the created item as an object, `id` at the top level |
| `fields` without `id` in `keep` | list `id` in `keep` and remove it from `paths` and `default` |
| item-or-report union on a `dryRun` create | the three steps of F3 |
| conflict code without the key | drop the code, or take `reserved.idempotencyKey` |

One existing fixture breaks: `packages/atip/test/edges.test.ts:615`, a `notes.create` that answers `{}` (handler at line 618). It gains an `id`.

The other creates in `packages/atip/test` pass or are exempt, and none declares `fields`:

- pass: `acme.ts:89` and `:210`, `acme-effect.ts:266` and `:382`, `edges.test.ts:132`
- `async`: `acme.ts:120`, `acme-effect.ts:293`, `edges.test.ts:306` and `:379`, `tasks.test.ts:49`

No fixture declares the conflict code without the key.

`exchanges.test.ts` also builds declarations from `examples/`, replacing operation documents and output schemas of `acme`. No session replaces a create's output schema or adds the conflict code without the key, so `examples/` breaks nothing.

Source: packages/atip/test/exchanges.test.ts:153-233, examples/http/create-with-id.json, examples/http/openapi-async-preview.json, approaches/typescript.md:423-460, README.md:254-274, scripts/validate.sh:69, scripts/status.ts:198-207

## Acceptance

==**Each step has a declaration that is accepted and one that is refused or fails.**==

| Step | Passes | Failure case |
|---|---|---|
| F1 | a `create` answering `{id, name}` defines, and `POST` answers `201` with `Location …/c/<id>`; with `keep: ["id"]`, `POST ?fields=name` and a `default` without `id` answer the same `Location` | `{ruleId}`, `{holdId}`, `{upload}`, `{channel: {id, name}}`, an optional `id` and an integer `id` each throw the F1 schema message; `paths: ["name", "id"]` without `keep` (open to `?fields=name`), and the same with `default: ["name"]`, throw the field selection message |
| F2 | a `$ref` to an item, an `allOf` that splits the facts and a union of two items with `id` define | a union with one branch lacking `id`, `item \| null`, `type: ["object", "null"]` and a schema with no `type` throw |
| F3 | a `dryRun` create with an item output and a report output, each with `when`, defines | these throw: a `dryRun` create with no passing output; one item-or-report union; a report output with `fields` and no `id`; without `dryRun`, one of two outputs lacking `id` |
| F4 | an `async` create and a root `create` whose answers lack `id` define | a stream create whose end result lacks `id` throws |
| F5 | a keyed operation listing the code defines, and its catalog `errors` does not hold it | without the key, listing it in `errors`, a validator or a constraint throws from `defineOperation` |
| F6 | the package's tests, typecheck, lint and format check pass, and `bun scripts/status.ts --check` passes showing 0.6.0 | with the version bumped and the status files not regenerated, `--check` fails |

## Questions and assumptions

- **Assumption:** a streaming `create` is held to the rule, because ATIP-0018 1.5 binds every binding, although HTTP sends it no `Location`.
- **Assumption:** with `dryRun` and several outputs, "at least one has `id`" is enough. It misses a declaration whose only `id` is on the dry-run report.
- **Assumption:** an `async` create is exempt: the id of accepted work is `meta.work.id`, and issue #199 asks only for creates that are not `async`.
- **Assumption:** a root `create` is out of scope.
- **Assumption:** this change adds no canon scenario, because the status collector fails on the first one (`scripts/status.ts:241-244`). The package tests carry the acceptance. The canon subject `declaration-checks` therefore stays `proposed`, with no scenario evidence or review, until the collector can read scenarios. That work is tracked separately.

## Out of scope

- The Rust crate and `atip-check`. The Rust catalog check has the same gap: it judges a create's effect and refuses a listed code only when the operation has the feature (`crates/atip/src/check/catalog_rules.rs:1186` and `:1882-1889`), so it reports neither breach; only the HTTP probe catches the missing `id`, at run time.
- Checking a handler's answer at run time: the rule reads the declared schema.
- Other implied codes declared without their feature. `CURSOR_INVALID` without `cursor` is valid for stream resumption (ATIP-0050 1.1).
- The HTTP adapter answering `201` to a root `create`, and the derived OpenAPI document listing `201` for a streaming `create` that HTTP answers with `200`.
- The entries already under Unreleased in the changelog's TypeScript section.
- The package reads `fields` against the first output that declares it, for every answer; ATIP-0030 6 reads it against the selected output.

Approved: journey 2026-12-22T10:27:23Z (approval) — "clean plan review: round 2 approve, no open blocker (review 01MAEME6DQX8FG540T8C61SQ4J)" (delegated to orchestrator secretariat under policy sha256:f5e41e597a82a6805ebf44bc6f1bc90128f81a11771fc8bc2cd6567b86443263 after review 01MAEME6DQX8FG540T8C61SQ4J) (code tree be1df79fb5d81020f46ecd3f5dd7cb7f5f5c7a55) (brief sha256:b0100ef61ea2e7911e6fcd60809bdcb32bb85135df766e9e86c340db993ce87b)
