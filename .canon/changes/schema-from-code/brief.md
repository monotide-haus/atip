---
touches: [deletion]
waive:
  - rule: prose.code-citation
    section: detail
    reason: "the published schema paths, the keyword names and the Rust type names are what these steps change"
  - rule: prose.length
    section: detail
    reason: "holds the 15 published files, the measurement the approval rests on and the list of covered Rust types"
  - rule: prose.length
    section: brief
    reason: "the excess is the two tables and the measurement in Step detail"
---
# The contract's JSON Schemas are generated from code

Source: the owner approved replacing the 15 hand-written schemas in two steps; issue monotide-haus/atip#197; decisions/D47-zod.md, decisions/D51-schema-libraries.md. Work units and verify commands: tasks.md beside this file.

## Intent

atip keeps 15 hand-written JSON Schema files, 100,033 bytes. Ten describe the wire shapes, and people write the same shapes again in zod, in Rust types, in a TypeScript module and in a copy inside the Rust crate. Three checks hold some of these pairs equal. No check compares the Rust types with the schemas.

## Desired outcome

- ==**The published JSON Schemas stay normative, and code declarations are the only place to edit them.**==
- One command writes every schema file and the package's schema module. The repository check fails when a committed file differs. The crate reads the published files through a link, and the package's module is not committed.
- Every document gets the same verdict from a generated schema as from the hand-written one, before any hand-written file is deleted.
- The `$id`, the path and the `$defs` names of every published schema stay, and the derived OpenAPI documents do not change.
- No hand-written schema, hand-written zod wire shape or copy comparison remains.
- A Rust wire type that differs from its schema in a member name, a required member or a listed value fails the crate's tests.

## User flow

1. F1 A schema consumer reads a published schema → sees the same `$id`, the same definition names and the same verdict on every document → changes nothing.
2. F2 A maintainer changes a wire shape in its declaration and runs the generator → sees the schema file and the package module rewritten → commits the schema file with the declaration.
3. F3 A maintainer edits a generated file by hand and pushes → sees ==**the repository check fail with the name of the file**== → edits the declaration instead.
4. F4 The owner runs the parity check before step 2 → sees, per schema, the documents compared and every difference → lets step 2 start.
5. F5 A tool author takes the release after step 2 → raises the library, the checker and the package together and records the OpenAPI document again → sees the same documents rejected.
6. F6 A maintainer changes a Rust wire type or a schema → sees the crate's tests fail with the type and member → brings the two together.

## Step detail

### F1 The source of each schema

All 15 are declared in Effect Schema. Titles and descriptions are kept.

| Published file | Declared in | Read by |
| --- | --- | --- |
| `schema/` `batch-report`, `catalog`, `cli-input`, `envelope`, `error`, `guide`, `registry-entry`, `step`, `stream-line`, `warning-entry` (10 files, 55,122 bytes) | `packages/atip/src/wire/`, one module per file | crate, package, checker, consumers by `$id` |
| `decisions/decisions.schema.json` | `scripts/schemas/` | named by the decision index; no script validates with it |
| `docs/atip.cli.schema.json` | `scripts/schemas/` | named by the CLI snapshot |
| `spec/ATIP-0000.header.schema.json` | `scripts/schemas/` | specification check |
| `spec/registries.schema.json` | `scripts/schemas/` | specification check |
| `spec/status.schema.json` | `scripts/schemas/` | status check |

Each published definition is one declaration, and the generator names it; a name Effect chooses itself fails the run. A reference to another file is written by `$id`. A definition that only renames or extends another stays a reference plus the added keywords.

Measured with `effect` 4.2.1, the version the lock file resolves (peer range `^4.2.0`), on all ten wire files. Their 89 definitions were declared in memory from the files, then emitted.

| Compared | Result |
| --- | --- |
| Definition names per file | 89 of 89 kept, no other name |
| References | same targets in every file, 42 across files by `$id`, none dangling |
| Verdicts over 34,881 documents | emitted files 0 differ, Effect decoder 0 differ |
| Components of the package's OpenAPI bundling | 99 and 99, none lost, contents equal; its 20 tests pass |
| Reference checker on the emitted files | 1,076 passed, 0 failed, as today |

The judge was python-jsonschema 4.19.2. With `additionalProperties: false`, `not`, `propertyNames` or `patternProperties` removed, the verdicts differ, so the comparison sees each. The registry schema, with 9 `if`, kept its verdicts on 19,197 documents.

The emitted files differ from the hand-written ones in spelling only:

- an empty schema stands for `true`;
- seven `oneOf` branches gain `type: object`, and three of them hold `not` under `allOf`;
- two required members are also listed as empty properties.

The declarations follow these rules:

- One statement gives both the decoder and the emitted keyword for `if` and `not`.
- Unknown members are rejected when emitting and decoding.
- An integer is any whole number, so 1e300 passes; a number is finite.
- String length counts code points. Effect's own maximum counts code units and turns a `oneOf` into `anyOf`.
- Generated files carry no `$comment`: at a file's root it would enter the ten whole-file components.

### F2 Generation

`scripts/schemas.ts` writes every file in one run: the schema files and the package's schema module. `--check` compares without writing. The package reads that module and never emits a schema at run time.

A generated file is committed only where someone reads it from the repository:

- **The published schema files stay committed.** They are the normative text, and consumers read them by path.
- **The package's schema module is no longer committed.** `bun install` writes it for a checkout, and the build writes it before a publish. The published package holds it as before.
- **The crate's copies are gone.** `crates/atip/schema` is a link to `../../schema`. `cargo package` follows it: the packed crate held the ten files and compiled. The checker runs on Unix only, and every known user takes the crate from crates.io, so a checkout without links is not a case today.

The generator emits everything before it writes anything. A declaration it cannot name or emit ends the run with that declaration's name, and no file changes.

### F3 Drift

`scripts/validate.sh`, run by CI, calls `--check` from step 1 on. It names each generated file that differs, is missing or has no declaration.

- In step 1, `--check` covers `schema-generated/`. The comparison of `schema/` with the crate's copy stays, because nothing else compares those two. The parity check runs too, so a hand edit merged from another branch is reported.
- In the step 2 commit, `--check` covers the published files. The comparison goes with the crate's copy. A test of the package fails when its module is older than the published files.

The generator has a self-test that stays after step 2. It runs in the same script and edits one byte of each kind of generated file in a copy.

### F4 Parity and step 2

Step 1 adds the declarations, the generator and the parity check, and writes candidates to `schema-generated/`. A new decision record states that the published schemas stay normative and are edited only through the declarations. It replaces the zod wire shapes of D47; D51's single implementation inside the package holds. No specification changes.

The parity check compares, for each of the 15:

- `$id` and `$schema`, which must be equal;
- the verdicts of the hand-written and candidate files in the checker's zod reading, the crate's validator and the specification check's reader;
- the verdict of the Effect decoder with that of the candidate file;
- the set of `$defs` names, where a missing or added name fails;
- that every `$ref` resolves, within its file or across files;
- every component the package's bundling derives from the two, where any difference fails.

Its documents are the 1,074 JSON and NDJSON files of `examples/`, 848 of them invalid. It adds the repository files that follow the five other schemas, and one-step mutations of both. It adds the pattern cases of `scripts/regex-cases.json`, 1e300, negative zero and an integer above 2^53. It passes when no `$id`, verdict, name, reference or component differs. Other differences between the files are listed in `schema-generated/DIFFERENCES.md`, which the owner has read.

The parity script writes those documents, mutations included, to one file, and the crate's test reads that file. The test fails when the file is absent or holds fewer documents than it says.

Step 2 is one commit, and it raises the three versions. Generated files replace the hand-written ones at their paths. The zod wire module, its parity test, the old module writer, the directory comparison, the parity check and `schema-generated/` are deleted. A permanent test then holds the decoder equal to the published files.

Rollback is a revert of that commit until the first of the three release tags is pushed. A published version is never published again, so after that the rollback is a new release: the sources reverted, higher versions for all three, and a changelog entry.

==**From step 1 nobody edits a hand-written schema, and no wire shape changes until step 2 is merged.**==

### F5 The validate entry, the wire exports and the release

The seven problem functions keep their names and return `/pointer message` lines. Wording may change. They accept what the published schema accepts.

The package root exports 37 names from the zod wire module. All 37 stay, and all but the first two change type:

| Export | After step 2 |
| --- | --- |
| `isValidStreamEventId`, `STREAM_EVENT_ID_PATTERN` | unchanged |
| `Wire` | the same 34 members, each an Effect Schema; zod's methods, such as `safeParse`, are gone |
| `wireProblems` | its first parameter is an Effect Schema, and a zod schema no longer compiles |
| the 32 document types, such as `Envelope`, `Meta` and `CliInput` | derived from the new `Wire`; members and arrays are readonly |
| `Json` | the package's own readonly `Json`; the second, mutable definition is gone |

tasks.md names every export with its file and unit. The type check of the public surface lists all 33 types before the zod module is deleted, so a lost type fails it.

A document typed today still fits its new type. Only code that changes one in place, or needs a mutable array, must change. This was type-checked with `effect` 4.2.1 on `Page`, on `Work`, on a list and on `Json`.

By its brief, issue #205 edits the package's `core.ts`, `http.ts`, index and README, and step 2 edits them after it. Issue #199, merged as 0.6.0, changed neither the zod wire module nor a published schema.

`atip`, `atip-check` and `@monotide/atip` are released together, after issue #205. The two crates move to their next patch, 0.11.1 and 0.15.1. `@monotide/atip` moves to its next minor, 0.11.0, because the changed types break its interface. The changelog has a row for each break, with its fix, and the package's README describes `Wire` as Effect Schemas.

A tool author raises all three, records `openapi.json` again and regenerates clients if it changed. The package measurement predicts no change.

### F6 Rust types

A test compares each type with its schema. `schemars` derivation is not used:

- 12 implementations write JSON by hand, and a derive reads fields, so it would describe another shape.
- A derived schema would be a second source that still needs comparing.
- The published crate would gain a dependency. The test adds none, and default features still link no validator.

The test serializes two values of each type. One sets every member; its names must equal the schema's `properties`, and it must validate. The other holds every required member at its empty, false, default or null value; its names must equal `required`. Types that read JSON read that second document back. Variants must equal the listed values.

Member types and nullability are compared only as far as those two values validate. Types are built field by field, so a new field or variant stops compilation until listed. Members never written at their default are named in the test.

| Source | Types | Compared with |
| --- | --- | --- |
| `doc.rs` | `Binding`, `Level`, `Effect`, `Idempotency`, `ValueType`, `On`, `Rule`, `Cli`, `Argument`, `ArgumentItem`, `TreeEntry`, `QueryField`, `Relation`, `Limits`, `Query`, `CollectionDoc`, `CollectionSummary`, `TreeDoc`, `When`, `Constraint`, `Validator`, `Fields`, `Output`, `InputDoc`, `OperationDoc`, `SchemasDoc` | catalog |
| `envelope.rs` | `WorkState`, `Work`, `Page`, `Truncated`, `Warning`, `Meta`, `Envelope`, `StreamLine` | envelope, stream line |
| `error.rs` | `Error`, `Hint`, `CodeInfo`, `ReasonInfo`, `WarningInfo` | error, registry entry, warning entry |
| `step.rs` | `Step` | step |
| `plan.rs` | `Effect`, `Preview` | the preview schema written in that file |

Not covered: types of those files that are never a JSON document, and `Plan`, the digest input.

## Acceptance

- ==**F1: each of the 15 published files is generated from a declaration and keeps its `$id` and `$defs` names.**== A missing name, another `$id` or another `$schema` fails the parity check.
- F2: a second run of the generator changes nothing. After a declaration change, the schema file and the package module are rewritten together.
- F2: a declaration the generator cannot name or emit makes the run exit non-zero with its name, and no file changes.
- F3: after a one-byte edit of a generated file, the check exits non-zero and names the file. The generator's self-test makes that edit: in step 1 in a candidate, after step 2 in a schema file.
- F3: in step 1, an edit of the crate's copy alone fails the validation script. After step 2, git tracks no copy of a schema and no package module. A fresh checkout passes the package's tests after `bun install` alone. The packed crate and the packed package hold all ten schemas.
- F4: the parity check reports no differing verdict, name or component for any of the 15 before step 2 starts. Removing one required member from a declaration makes it report the documents now accepted. Without the document file, the crate's part fails.
- F4: after step 2, the validation script, the Rust workspace tests and the package tests pass, and no recorded OpenAPI document has changed.
- F5: on every example and its one-step mutations, the validate entry accepts exactly what the published file accepts. An unknown member is rejected.
- F5: the package root exports the same 37 names as before. Removing one of the 33 types fails the package's type check.
- F6: an optional property added to a schema alone fails the test with its name. A required member that serialization drops when empty fails it. The default features still link no validator.

## Questions and assumptions

- Assumed: declarations written by hand reach the measured result. The measurement built them from the files.
- Assumed: the crate's validator and OpenAPI bundling accept the emitted files. Neither was run; step 1 runs the bundling right after the first generation and stops on a dangling reference.
- Assumed: the five repository schemas emit the same way. Only the registry schema was measured, and by hand-declared shape.
- Assumed: later `effect` 4 releases decide as 4.2.1 does.
- Assumed: the changed types break the package interface. Importers outside this repository were not measured.
- Assumed: the document types not measured fit in the same way.
- Assumed: issue #205 is released first and, as its brief says, changes no wire shape or published schema.
- Assumed: zod stays a dependency, because operations may be declared with it.
- Assumed: the generator's check also validates the decision index, which no script validates today.
- Open: another repository keeps a copy of the status schema. This change generates atip's file only.
- Open: this brief is English like the repository, and the project configuration sets no language.

## Out of scope

- The types of the checker's fixture file, which the issue also names; that file format has no schema.
- Generating Rust types from schemas, or schemas from Rust types.
- Making zod an optional dependency.
- Changing what any document may contain, any code name or any specification.
- The registry data files and the code constants generated from them.
- Moving any consumer to another path or URL.
- A deprecation window, or both sets of files published side by side.

Approved: journey 2026-12-23T02:16:07Z (approval) — "clean plan review: round 4 approve, no open blocker (review 01MAG6VWYVWRRHB0HW4G6FBK6D)" (delegated to orchestrator secretariat under policy sha256:f5e41e597a82a6805ebf44bc6f1bc90128f81a11771fc8bc2cd6567b86443263 after review 01MAG6VWYVWRRHB0HW4G6FBK6D) (code tree a8e567c842f42203d53667801cd8f8cf65395e87) (brief sha256:82354a3cf631ee2cc608db0e7592d2479ea17a1f6d52c9b2877b67da93f4b12f)
