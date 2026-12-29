---
id: ATIP-0027
title: Operation design
status: candidate
requirement: mandatory
binds: [tool]
wire: atip/2
depends: [ATIP-0019@4.1, ATIP-0022@2.0]
conformance: spec/coverage.json
implemented-in: [packages/atip, crates/atip]
x-level: L1
revisions:
  - {rev: "1.0", date: "2026-12-03", class: major, author: atip-COL, reviewer: Spec2Review, summary: "first numbered draft: how a tool author names and shapes operations and arguments, moved from the core and Annex S without a change of rule; the sentences that `ATIP-0018` 1 states in the same words are dropped"}
  - {rev: "2.0", date: "2026-12-03", class: major, author: atip-COL, reviewer: Spec2Review, decision: decisions/D64-id-admits-colon-and-at.md, summary: "an `id` and a `parent` match `^[A-Za-z0-9._~:@-]+$`; a shared argument that an operation defines in full may change `required`, `default`, the `cli` member except `cli.valueName` and an enum to a subset, and keeps its `valueType`, `repeatable` and `domain`; the rule for any other argument is as it was"}
  - {rev: "2.1", date: "2026-12-23", class: minor, author: atip-COL, reviewer: CloseReview, status: candidate, summary: "candidate: every MUST names its check in `spec/coverage.json`, or the reason why no program can judge it"}
  - {rev: "2.2", date: "2026-12-29", class: minor, author: atip-COL, reviewer: VerbsReview, status: candidate, decision: decisions/D77-closed-verbs.md, summary: "1.1: which verb a tool uses, `get` and never `show` among it, is `ATIP-0018` 1.5 to 1.7; the sentence is not repeated here"}
---

# ATIP-0027: Operation design

This specification defines, in the `atip/2` contract, how a tool author names and shapes the collections, operations and arguments a tool exposes on any binding: the choice of verb, no modes, identifier and argument names.

The key words MUST, MUST NOT, REQUIRED, SHOULD, SHOULD NOT, RECOMMENDED, MAY and OPTIONAL are to be read as in BCP 14 (RFC 2119, RFC 8174) when, and only when, they appear in all capitals.

## 1. Operation and argument design

1.1. **Verbs and modes.** Operations are `[collection "."] verb` (ATIP-0018 1.1). What the standard and the common
   verbs mean, and which words the verb of a collection's operation may be, is in ATIP-0018 1.5 to 1.7. No argument changes an operation's
   effect class or makes it another action with its own arguments; such a mode is its own operation. Views of the same data
   (`fields`, `where`, `sort`, `include`, paging), waiting (`wait`, `timeout`), preview and commit (`commit`,
   `planDigest`), dry run (`dryRun`), and a declared output variant are not modes.

1.2. **Identifiers (`id`, `parent`, and bare-noun arguments).** An operation on one item (`get`, `update`, `delete`, or an
   action with `on: "item"`) of a non-singleton collection takes the reserved argument `id`; every operation of a
   collection with a `parent` takes the reserved argument `parent` (ATIP-0018 1.2, ATIP-0019 4.1). Both match
   `^[A-Za-z0-9._~:@-]+$`, neither is `.` or `..`, and an `id` never equals the verb of an action on its collection
   (ATIP-0018 1.3 rule R2). Other identifier arguments are bare camelCase nouns (`change`, `run`, `finding`); no
   argument name ends in `Id` (ATIP-0018 1.4).

1.3. **One meaning per argument name.** Within a tool an argument name has one value type and meaning across operations;
   only `required`, the default and a subset of a shared enum may differ. This holds tool-wide for a shared argument
   (ATIP-0022 3.1), whose name an argument of an operation's own keeps with its value type, and for a `boolean`
   argument (or one with `cli.count`); for any other argument it holds within a collection (or across root operations).
   An operation that defines a shared argument in full (ATIP-0019 5.1) may change, in its object, `required`, `default`, the
   `cli` member except `cli.valueName`, and an `enum` to a subset of the shared one; its `help` restates the same meaning
   in the wording of the operation, and its `valueType`, `repeatable` and `domain` are those of the shared argument.
   Across collections a name MAY mean different things, and on the CLI the two sides then use different `cli.valueName`
   placeholders (ATIP-0033 5.1); the same name with the same `cli.valueName` (or default value name) means
   one thing in every collection.
