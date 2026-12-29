---
id: ATIP-0018
title: Operations
status: candidate
requirement: mandatory
binds: [tool, caller]
wire: atip/2
depends: [ATIP-0008@2.1, ATIP-0022@2.0]
registers: [catalog-rules, core-codes, reserved-arguments]
conformance: spec/coverage.json
implemented-in: [packages/atip, crates/atip]
x-level: L1
revisions:
  - {rev: "1.0", date: "2026-12-03", class: major, author: atip-COL, reviewer: Spec2Review, summary: "first numbered draft: how an operation is named, what collections, parents, singletons and root operations are, the five standard verbs and the rules on `id` and `parent`, moved from the core and Annex S without a change of rule"}
  - {rev: "2.0", date: "2026-12-03", class: major, author: atip-COL, reviewer: Spec2Review, decision: decisions/D64-id-admits-colon-and-at.md, summary: "the value of `id` and `parent` also admits `:` and `@`, which RFC 3986 §3.3 allows in a path segment: the pattern is `^[A-Za-z0-9._~:@-]+$`"}
  - {rev: "3.0", date: "2026-12-05", class: major, author: atip-COL, reviewer: Spec2Review, decision: decisions/D63-level-is-per-sentence.md, summary: "the `fields` argument of `list` and `get` is taken when the output declares field selection, which is optional"}
  - {rev: "3.1", date: "2026-12-23", class: minor, author: atip-COL, reviewer: CloseReview, status: candidate, summary: "candidate: every MUST names its check in `spec/coverage.json`, or the reason why no program can judge it"}
  - {rev: "3.2", date: "2026-12-29", class: minor, author: atip-COL, reviewer: VerbsReview, status: candidate, decision: decisions/D77-closed-verbs.md, summary: "from contract `2.1`: `search` is the sixth standard verb (1.5), a closed table of common verbs (1.6), the verb of a collection's operation is listed, `<common verb>-<noun>` or declared (1.7), and a collection's name is plural or declares its singular (1.2); `2.0` SHOULD"}
---

# ATIP-0018: Operations

This specification defines, in the `atip/2` contract, how an operation is named, what collections, parents, singletons and root operations are, what the standard and the common verbs mean, which words the verb of a collection's operation and the name of a collection may be, and the rules on `id` and `parent`.

The key words MUST, MUST NOT, REQUIRED, SHOULD, SHOULD NOT, RECOMMENDED, MAY and OPTIONAL are to be read as in BCP 14 (RFC 2119, RFC 8174) when, and only when, they appear in all capitals.

## 1. Operation identity, collections and verbs

1.1. **Grammar.** An operation is identified by its **operation id**, either `{collection}.{verb}` or a bare `verb`
for a root operation, of at most 64 characters:

```abnf
operation  = [ collection "." ] verb       ; at most 64 characters
collection = word                          ; plural noun, or singular for a singleton
verb       = word
word       = lower *( lower / DIGIT ) *( "-" 1*( lower / DIGIT ) )
lower      = %x61-7A
DIGIT      = %x30-39
```

Neither `.` nor `_` occurs inside a `word`, so `{collection}.{verb}` splits unambiguously into its `collection` and
`verb`.

1.2. **Collections, parents and singletons.**

- A **collection** is a plural kebab-case noun that names items the tool stores and can list (`members`, `deploys`,
  `plan-items`). The catalog declares each collection once in `tree.collections` (ATIP-0022 3.1) and in its own collection
  document (ATIP-0022 4.1). Every item of a non-singleton collection has a string member `id`.
- **Plural names.** At L1, the name of a collection that is not a singleton, of a tool that declares contract `2.1` or
  later, MUST end in `s` unless the collection declares `singular` (ATIP-0022 3.1), the singular of a plural that does
  not (`people` declares `person`); a tool that declares `2.0` SHOULD name it so. `singular` MUST NOT be declared on a
  singleton, on a name that ends in `s`, or with the name itself: a noun with no plural takes the name of the item that is
  counted (`feedback-reports`, never `feedback`).
- **One level of nesting.** A collection MAY declare one `parent` collection (`plan-items` with `parent: "plans"`). A
  collection that has a `parent` MUST NOT itself be a `parent` of any collection. Every operation of a collection that
  has a `parent` takes the reserved argument `parent` (the `id` of the parent collection's item, ATIP-0019 4.1), with
  `required: true`. Entities nested deeper than one level are exposed as top-level collections filtered by an argument
  or queryable field.
- A **singleton** is a collection declared with `singleton: true`: the single instance of its kind in the tool, or
  within each item of its `parent` (`quota`, or `profile` with `parent: "members"`). Its `collection` name is a
  singular kebab-case noun, or a noun that has only a plural (`settings`). Its operations take no `id`. A singleton offers `get`, `update` when it can change, and
  actions declared with `on: "collection"`; it MUST NOT offer `list`, `create`, `delete` or any action with
  `on: "item"`, and it MUST NOT be a `parent` of another collection.
- A **root operation** has no collection (`schema`, `lint`, `build`). An operation that does not act on a stored
  collection is a root operation and never invents a collection to hang from.
- A request that names a collection without a verb (such as `<tool> members` on the CLI or `{"operation": "members"}`
  on MCP) or names no operation is refused with `OPERATION_REQUIRED`, with `expected` listing the operation ids of that
  collection (or the root operation ids and collection names of that binding's catalog when nothing was named; on HTTP
  the method is the verb, so `OPERATION_REQUIRED` applies only to bare `{base}` and `{base}/{surface}`, and a path that
  names a collection with no collection-scoped route answers `404` `OPERATION_NOT_FOUND`, ATIP-0037 1.3).
  A request that names an unknown operation or collection is refused with `OPERATION_NOT_FOUND`, with `expected` listing
  the operation ids of that collection when the collection prefix is known, or the root operation ids and collection
  names of that binding's catalog otherwise (`members.lst` lists the `members.*` operation ids; `nope` lists the root
  operations and collections). On both `OPERATION_REQUIRED` and `OPERATION_NOT_FOUND`, `expected` at the root lists the
  root operation ids in `tree.operations` order followed by the collection names in `tree.collections` order, and for a
  known collection prefix lists that collection's operation ids in `tree.operations` order.

1.3. **Catalog collision and reservation rules (R1–R5).** To ensure that every operation folds unambiguously into
HTTP routes (ATIP-0037 1) and CLI words (ATIP-0033 1), every catalog MUST satisfy these
five rules (section 2):

- **R1.** No root operation id equals the name of any collection in the catalog.
- **R2.** On any collection, the verb of an action with `on: "collection"` wins over an item `id` in the same path
  position (`/{surface}/{collection}/{verb}`). A tool MUST NOT issue an item `id` equal to the verb of an action on
  that collection, and MUST refuse any request on any binding where `id` equals such a verb on its collection, or where
  `parent` equals the verb of an `on: "collection"` action on the parent collection, with `INPUT_INVALID`, reason
  `INVALID_VALUE`, `field` `"/id"` or `"/parent"`. A tool SHOULD format its item identifiers so that no `id` can match a
  lowercase verb word (for example, starting with a digit or containing `_`, `.`, `~` or uppercase letters, such as
  `"41"` or `"dep_7f3a9c"`).
- **R3.** For any collection, the verb of an action with `on: "item"` never equals the name of a child collection whose
  `parent` is that collection.
- **R4.** Every collection's name is unique across the tool, regardless of whether it has a `parent`.
- **R5.** The names `schema` and `skills` are reserved: `schema` is the root self-description operation (ATIP-0022 1) and
  `skills` is the collection of agent guides (`skills.list` and `skills.get`, ATIP-0046 1). A tool MUST NOT define any other
  operation or collection named `schema` or `skills`, MUST NOT define any operation in the collection `skills` other
  than `skills.list` and `skills.get`, and MUST NOT define a child collection of `skills`.

1.4. **Argument names and values of `id` and `parent`.**

1. An argument name is its JSON key in the input document, written in lower camelCase matching
   `^[a-z][a-z0-9]*([A-Z][a-z0-9]*)*$`. No argument name ends in `Id` (ATIP-0027 1.2).
2. The reserved arguments `id` (the target item of an operation on an item, or a client-chosen `id` on `create` when the
   tool declares one) and `parent` (the parent item's identifier) MUST satisfy two conditions on every binding:
   - **Pattern:** the value matches `^[A-Za-z0-9._~:@-]+$` (non-empty; the characters are the RFC 3986 unreserved
     characters, which are letters, digits, `.`, `_`, `~` and `-`, and `:` and `@`. RFC 3986 §3.3 allows each of them in a
     path segment without percent-encoding: `pchar = unreserved / pct-encoded / sub-delims / ":" / "@"`. The pattern is
     carried in the derived `Input` schema as `domain.pattern`).
   - **No dot-segment:** the value is neither `"."` nor `".."`. Because the pattern admits `"."` and `".."`, the tool
     enforces this rule directly on every binding (and a client rendering an HTTP path refuses `"."` and `".."` before
     sending).
   A value of `id` or `parent` that violates the pattern, the dot-segment rule, or rule R2 (1.3) is refused on every
   binding with `INPUT_INVALID`, reason `INVALID_VALUE`, `field` `"/id"` or `"/parent"`. These rules judge string
   values: a value of another type, like a missing required `id` or `parent`, is a failure of the `Input` schema
   (ATIP-0024 1.1 step 2 (e)), refused as any argument of the wrong type or any missing argument is.

1.5. **The six standard verbs and actions.** A verb on a collection is either one of the six **standard verbs** or an
**action**. The standard verbs have fixed meanings, effects, target scopes and data shapes across every binding:

| Standard verb | Scope (`on`) | `effect` | Arguments | `data` on success |
|---|---|---|---|---|
| `list` | collection | `"read"` | `parent` (if nested); `limit`, `cursor`, `all`; `fields` when the output declares it (ATIP-0030 1.1); `where`, `sort`, `include` when the collection declares `query` (ATIP-0031 1.1) | `{"items": [<item>, …]}`, with `meta.page` (ATIP-0028 1) |
| `get` | item (or singleton) | `"read"` | `id` (unless singleton), `parent` (if nested); `fields` when the output declares it (ATIP-0030 1.1); `include` when the collection declares `query.relations` | The item object |
| `create` | collection | `"write"` | `parent` (if nested); the arguments for a new item (including an optional or required `id` only if the tool lets the caller choose the new item's id); `dryRun`, `idempotencyKey` where offered | The created item object (carrying `id`) |
| `update` | item (or singleton) | `"write"` or `"destructive"` | `id` (unless singleton), `parent` (if nested); the members to change; control/reserved arguments where offered | The updated item object (or preview/commit report when `destructive`) |
| `delete` | item | `"write"` or `"destructive"` (`idempotency` never `"appends"`) | `id`, `parent` (if nested), and no other arguments except control arguments (`commit`, `planDigest`) and `idempotencyKey` (never `dryRun`, ATIP-0042 1) | The tool's deletion report (for a `destructive` delete, the preview report and then the commit report, ATIP-0041 1) |
| `search` | collection (never a singleton) | `"read"` | `query` (a string); `parent` (if nested); `limit`, `cursor`; `fields` when the output declares it (ATIP-0030 1.1); `where` when the collection declares `query` | `{"items": [<item>, …]}`, with `meta.page` (ATIP-0028 1) |

`list` enumerates every item that its exact filters keep. `search` finds items by the words of `query` and answers a
ranked part of them, with no promise that the part is complete; without `query` it answers items in the order the tool
chooses, such as the recent ones. `search` alone of the standard verbs declares `on: "collection"` and is served on each
binding as an action on a collection is, so that declaring `2.1` changes nothing on the wire. At L1, a `search` of a tool
that declares contract `2.1` or later MUST have the scope, effect, arguments and `data` of its row; a tool that declares
`2.0` SHOULD. A tool reads one item with `get`, never `show`, and deletes one with `delete`, never `rm` or `remove`.

An **action** is used only when none of the six standard verbs fits (`members.export`, `members.prune`,
`deploys.cancel`). Every action on a collection declares `on: "collection"` or `on: "item"` in its tree entry (ATIP-0022 3.1) and
in its operation document (ATIP-0022 5.1), together with its `effect`. An action with `on: "item"` takes the reserved argument
`id` (`required: true`). On `create` and on an action with `on: "collection"`, `id` is not reserved by the verb (if the
operation declares an `id` argument for a caller-chosen identifier, it travels in the request body on HTTP and as `--id`
or in `--input` on the CLI, ATIP-0037 3). A collection need not offer all the standard verbs;
unimplemented verbs are omitted from the catalog.

The **item object** of a collection is the value that the collection's `item` schema (ATIP-0022 4.1) describes when `item` is
declared; otherwise it is the value that the collection's `get` operation's output schema describes. The reserved guide
collection `skills` declares no `item`, because ATIP-0046 1 fixes its documents.

1.6. **Common verbs.** A **common verb** is an action with one meaning in every tool. The two tables are closed: a minor
of the contract adds to them, and a tool does not. The last column holds the words the verb replaces; no tool declares
one of them (ATIP-0022 3.1).

A **transition** changes the state of one item. At L1, a transition of a tool that declares contract `2.1` or later MUST
declare `on: "item"` (`on: "collection"` on a singleton), have `effect` `"write"` or `"destructive"` and answer the item
object (a `destructive` one answers its preview and commit reports, ATIP-0041 1); a tool that declares `2.0` SHOULD. It
may take further arguments.

| Transition | Meaning | Replaces |
|---|---|---|
| `cancel` | withdraw a request, command or reservation that has not finished | `withdraw`, `drop`, `abandon`, `dismiss` |
| `revoke` | end a permission, credential or publication that is in force | `yank`, `unpublish`, `overturn`, `retract` |
| `restore` | bring back an item that was deleted, archived or retired, or an earlier version of it | `unarchive`, `undelete` |
| `undo` | reverse one recorded change | `revert` |
| `defer` | put a task off, with or without a time | `postpone`, `hold`, `snooze` |
| `complete` | finish with success by giving the last evidence or part it needs | `done`, `finish` |
| `approve` | accept a request, as the one who decides it | `ratify`, `confirm` |
| `reject` | turn a request or proposal down, as the one who decides or receives it | `deny`, `refuse`, `decline`, `dismiss` |
| `start` | begin to run an item that exists (a new item is `create`) | `wake`, `boot`, `launch` |
| `stop` | halt or end what is running | `end`, `halt`, `kill`, `terminate`, `sleep`, `disconnect` |
| `pause` | suspend for a while what runs by itself | `suspend` |
| `resume` | carry on what was paused, deferred or set aside | `unpause`, `unhold`, `continue` |
| `enable` | switch a feature or permission on | `activate` |
| `disable` | switch a feature or permission off, keeping its settings and data | `deactivate`, `withhold` |
| `retry` | run failed or stopped work again with the same input | `requeue`, `rerun` |
| `answer` | answer the question the item waits on | `reply` |
| `acknowledge` | record that it was seen or received, changing nothing else | `ack` |
| `close` | close an open record with its outcome, successful or not | `resolve`, `settle` |
| `release` | lift a constraint put on an item, such as a hold, a lock or a block | `lift`, `unlock` |
| `move` | change where the item sits, such as its parent or folder | `transfer` |

The meaning alone of the other common verbs is fixed: their effect, scope and `data` are the tool's.

| Common verb | Meaning | Replaces |
|---|---|---|
| `accept` | take on what is offered to the caller | |
| `apply` | put a previewed or drafted change into effect | `commit` |
| `archive` | set aside, out of the default reads, to be restored later | |
| `assign` | give work, control or a role to a named party | `hand`, `hand-over` |
| `build` | make an output from its sources | `compile` |
| `check` | test rules, integrity or feasibility and report what is wrong | `verify`, `validate`, `audit`, `doctor` |
| `claim` | take what has no owner, or a right that is used once | `take`, `take-over`, `fetch` |
| `clear` | remove all that a container holds and keep the container | `delete-all` |
| `connect` | link an outside account, repository or device with a credential | `reconnect` |
| `download` | receive the file or bytes an item holds | `listen`, `watch` |
| `erase` | destroy content so that nothing recovers it | `forget`, `expunge`, `cut` |
| `export` | put out in a form for use outside the tool | |
| `import` | bring in what an outside file or system holds | `ingest` |
| `install` | install on the machine or harness in use | |
| `keep` | exempt from expiry and automatic removal | `pin`, `extend` |
| `lock` | stop others from using it until it is released | |
| `preview` | read what an action would change, and change nothing | `plan`, `inspect`, `dry` |
| `promote` | raise to the next higher place or state | |
| `prune` | remove in bulk only what a rule finds needless | `purge`, `compact`, `gc` |
| `publish` | make available to others | |
| `reopen` | open again what was closed or completed | |
| `reset` | return settings or state to their default or to empty | `unpick`, `wipe` |
| `restart` | stop and start again | `reboot` |
| `retire` | take out of use for good and keep the record | `decommission`, `supersede` |
| `rotate` | replace a secret with a new value and end the old one | `reissue`, `renew` |
| `sync` | bring in line with the source now | `refresh`, `index` |

1.7. **The verb of a collection's operation.** At L1, the verb of an operation of a collection, of a tool that declares
contract `2.1` or later, MUST be one of these; a tool that declares `2.0` SHOULD keep to them:

1. a standard verb (1.5);
2. a common verb (1.6);
3. `<common verb>-<noun>`, where the noun is a part of the item (`start-challenge`, `export-roster`); the shape of a
   transition does not bind it;
4. a word the tool declares in `tree.verbs` (ATIP-0022 3.1).

So it is never a standard verb followed by a noun (`list-changes`): the noun is a collection of its own, or an argument
of the standard verb. The verb of a root operation is not judged.

## 2. Collections, collision rules, nesting and standard verbs in the catalog

1. **Collections, collision rules (R1–R5), nesting and standard verbs.** Every operation with a `<collection>.<verb>` id
   has its `<collection>` declared in `tree.collections` and a corresponding collection document (ATIP-0022 3.1,
   4.1). The catalog satisfies 1.2 and 1.3:
   - Nesting has at most one level: if a collection declares `parent`, that parent collection exists in
     `tree.collections`, has no `parent` of its own, and is not `singleton: true`. Every operation of a collection with a
     `parent` includes `"parent"` (required) in its full argument set.
   - Standard verbs match 1.5: `list` and `get` have `effect: "read"`; `create` has `effect: "write"`;
     `update` and `delete` have `effect: "write"` or `"destructive"`; `get`, `update`, `delete` and any action with
     `on: "item"` on a non-singleton collection include `"id"` (required) in their full argument set; `delete` takes no
     arguments other than `id` (and `parent` when the collection has a parent), control arguments (`commit`,
     `planDigest`) and `idempotencyKey` (never `dryRun`); `dryRun` is declared only on a `write` operation other than
     `delete` (ATIP-0042 1); a `list` output's schema is an object requiring `items` (an array of the collection's item
     schema, where a collection's item object is described by its declared `item` schema or otherwise by its `get`
     operation's output schema, and `skills` declares no `item`, 1.5, ATIP-0022 4.1, ATIP-0046 1); every action on a collection declares
     `on` (`"collection"` or `"item"`) in both its tree entry and its operation document, `search` among them, and `list`,
     `get`, `create`, `update`, `delete` and root operations omit `on`.
   - **R2:** No example or default `id` equals the verb of an action with `on: "collection"` on that collection, and no
     example or default `parent` equals the verb of an action with `on: "collection"` on the parent collection.
   - **R5:** `schema` is the sole root self-description operation (no collection is named `schema` and no other
     operation starts with `schema.`), and `skills` is the reserved guide collection: a tool defines no other operation
     or collection named `skills`, defines no operation in `skills` other than `skills.list` and `skills.get` at L2, and
     defines no child collection with `parent: "skills"` (1.3, ATIP-0046 1).
