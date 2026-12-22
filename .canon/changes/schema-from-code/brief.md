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
- One command writes every schema file, the crate's copies and the package's schema module. The repository check fails when a committed file differs.
- Every document gets the same verdict from a generated schema as from the hand-written one, before any hand-written file is deleted.
- The `$id`, the path and the `$defs` names of every published schema stay, and the derived OpenAPI documents do not change.
- No hand-written schema, hand-written zod wire shape or copy comparison remains.
- A Rust wire type that differs from its schema in a member name, a required member or a listed value fails the crate's tests.

## User flow

1. F1 A schema consumer reads a published schema → sees the same `$id`, the same definition names and the same verdict on every document → changes nothing.
2. F2 A maintainer changes a wire shape in its declaration and runs the generator → sees the schema file, its crate copy and the package module rewritten → commits them with the declaration.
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

`scripts/schemas.ts` writes every file in one run: the schema files, the crate copies and the package's committed schema module. `--check` compares without writing. The package reads that module and never emits a schema at run time.

### F3 Drift

`scripts/validate.sh`, run by CI, calls `--check` in place of comparing the two schema directories. It names each file that differs. In step 1 it also runs the parity check, so a hand edit merged from another branch is reported.

### F4 Parity and step 2

Step 1 adds the declarations, the generator and the parity check, and writes candidates to `schema-generated/`. A new decision record states that the published schemas stay normative and are edited only through the declarations. It replaces the zod wire shapes of D47; D51's single implementation inside the package holds. No specification changes.

The parity check compares, for each of the 15:

- the verdicts of the hand-written and candidate files in the checker's zod reading, the crate's validator and the specification check's reader;
- the verdict of the Effect decoder with that of the candidate file;
- the set of `$defs` names, where a missing or added name fails;
- that every `$ref` resolves, within its file or across files;
- every component the package's bundling derives from the two, where any difference fails.

Its documents are the 1,074 JSON and NDJSON files of `examples/`, 848 of them invalid. It adds the repository files that follow the five other schemas, and one-step mutations of both. It adds the pattern cases of `scripts/regex-cases.json`, 1e300, negative zero and an integer above 2^53. It passes when no verdict, name, reference or component differs. Other differences between the files are listed in `schema-generated/DIFFERENCES.md`, which the owner has read.

Step 2 is one commit. Generated files replace the hand-written ones at their paths. The zod wire module, its parity test, the old module writer, the directory comparison, the parity check and `schema-generated/` are deleted. A permanent test then holds the decoder equal to the published files. Rollback is a revert of that commit.

==**From step 1 nobody edits a hand-written schema, and no wire shape changes until step 2 is merged.**==

### F5 The validate entry and the release

The seven problem functions keep their names and return `/pointer message` lines. Wording may change. They accept what the published schema accepts. The package's `Wire` export becomes Effect Schema declarations.

`atip`, `atip-check` and `@monotide/atip` are released together. They move 0.8.1 to 0.8.2, 0.10.3 to 0.10.4 and 0.6.0 to 0.7.0. `@monotide/atip` 0.6.0 is the release of issue #199, which goes first. A tool author raises all three, records `openapi.json` again and regenerates clients if it changed. The package measurement predicts no change.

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

- ==**F1: each of the 15 published files is generated from a declaration and keeps its `$id` and `$defs` names.**== A missing name or another `$id` fails the parity check.
- F2: a second run of the generator changes nothing. After a declaration change, the schema file, its crate copy and the package module are rewritten together.
- F3: after a one-byte edit of a generated file, the check exits non-zero and names the file. A test makes that edit.
- F4: the parity check reports no differing verdict, name or component for any of the 15 before step 2 starts. Removing one required member from a declaration makes it report the documents now accepted.
- F4: after step 2, the validation script, the Rust workspace tests and the package tests pass, and no recorded OpenAPI document has changed.
- F5: on every example and its one-step mutations, the validate entry accepts exactly what the published file accepts. An unknown member is rejected.
- F6: an optional property added to a schema alone fails the test with its name. A required member that serialization drops when empty fails it. The default features still link no validator.

## Questions and assumptions

- Assumed: declarations written by hand reach the measured result. The measurement built them from the files.
- Assumed: the crate's validator and OpenAPI bundling accept the emitted files. Neither was run; step 1 runs the bundling first and stops on a dangling reference.
- Assumed: the five repository schemas emit the same way. Only the registry schema was measured, and by hand-declared shape.
- Assumed: later `effect` 4 releases decide as 4.2.1 does.
- Assumed: replacing the zod `Wire` export breaks the package interface; 0.7.0 and a changelog entry carry it. Importers outside this repository were not measured.
- Assumed: issue #199 changes the package's catalog and operation checks only, so no wire shape and no published schema moves before this change starts.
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
