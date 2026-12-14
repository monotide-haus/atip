# The contract's JSON Schemas are generated from code

Source: journey's decision on guillotine #814 (retire the 15 hand-written JSON Schemas in two steps; team memory MEM-VIV-2612-1555-7); GOAL.md 12.1 item 3 ("hand-written JSON Schema is dropped; the source is Effect Schema code"); GOAL.md 15.2 item 28; no deprecation window (guillotine #781, GOAL.md line 436). Design: pelago chapter 17d, sections "Schema source moves" (p1-schema-canon, p5-schema-canon).

## Intent

atip keeps 15 hand-written JSON Schema files, 99,789 bytes. Ten of them are the wire shapes, and the same shapes are written again in zod, in Rust types, in a TypeScript bundle module and in a byte copy for the crate. People keep the places equal by hand, with three checks. journey decided to make code the source and to delete the hand-written files once generated files give the same verdicts.

## Desired outcome

- ==**Each of the 15 schemas has one source in code, and the JSON Schema file at its path is generated from that source.**==
- One command writes every generated file, including the copy under `crates/atip/schema/`, and the CI check fails when a committed file differs from the command's output.
- Every example of `examples/` gets the same verdict from the generated schemas as from the hand-written ones, before any hand-written file is deleted.
- The `$id` and the path of every published schema stay as they are, so a consumer that reads `https://atip.chorok.dev/2/<name>.schema.json` sees no change.
- After step 2 no hand-written JSON Schema, no zod copy of the wire shapes, no bundle module and no `diff -r` check remain.

## User flow

1. F1 A schema consumer (canon, a TypeScript tool, the checker) reads a published schema → sees the same `$id` and the same verdict on every example → changes nothing.
2. F2 An atip maintainer changes a wire shape in its declaration and runs the generator → sees the schema file and its crate copy rewritten together → commits both with the declaration.
3. F3 A maintainer edits a generated schema file by hand and pushes → sees ==**the CI check fail with the file name and the first differing line**== → edits the declaration instead.
4. F4 The owner runs the parity check before step 2 → sees, for each of the 15 files, how many documents got the same verdict and the keyword differences left for review → deletes the hand-written files only when every file agrees.
5. F5 A tool author runs `@journeykit/atip/validate` after step 2 → gets the same problem lines for the same bad document → keeps the test suite unchanged.

## Step detail

### F1 The source of each schema

The source in code is Effect Schema for all 15, because GOAL.md 12.1 and chapter 19a make Effect Schema the source and the JSON Schema a product. Rust keeps its hand-written serde types for the envelope; the `validate` feature already holds them to the schema. Generating Rust types from the schema stays open (chapter 17d, step 6).

| # | File | Read today by | Source today | Source after | Generated to |
| --- | --- | --- | --- | --- | --- |
| 1 | `schema/batch-report.schema.json` | crate `schema.rs`, `wire.ts`, `fake-tool` | hand-written JSON, zod copy, byte copy | Effect Schema `batchReport`, `batchItem` in `packages/atip/src/wire/` | `schema/`, `crates/atip/schema/` |
| 2 | `schema/catalog.schema.json` | crate `bundle.rs`, `doc.rs`, `project/builtin.rs`; `bundle.ts`; canon by URL | same | `catalogData`, `tree`, `collection`, `operation`, `argument`, `output`, `schemas`, `errors` | same |
| 3 | `schema/cli-input.schema.json` | crate `check/examples.rs`, `wire.ts` | same | `cliInput` | same |
| 4 | `schema/envelope.schema.json` | crate `fields.rs`, `wire.ts`; `$ref`ed by catalog and stream-line | same | `envelope`, `success`, `failure`, `meta`, `work`, `page`, `truncated`, `warning` | same |
| 5 | `schema/error.schema.json` | crate `error.rs`, `wire.ts`; canon by URL | same | `error`, `detail`, `hint` | same |
| 6 | `schema/guide.schema.json` | `atip-check` `guides.rs`, `catalog.ts`; canon by URL | same | `guide` | same |
| 7 | `schema/registry-entry.schema.json` | crate `bundle.rs`, `error.rs`, `codes.ts` | same | `registryEntry`, `reasonEntry` | same |
| 8 | `schema/step.schema.json` | `atip-check` `exchange.rs`, `bundle.rs` | same | `step` | same |
| 9 | `schema/stream-line.schema.json` | crate `schema.rs`, `wire.ts` | same | `streamLine`, `start`, `event`, `end` | same |
| 10 | `schema/warning-entry.schema.json` | crate `schema.rs`, `codes.ts` | same | `warningEntry` | same |
| 11 | `decisions/decisions.schema.json` | no script reads it; `decisions.json` names it in `$schema` | hand-written JSON | Effect Schema in `scripts/schemas/decisions.ts` | `decisions/` |
| 12 | `docs/atip.cli.schema.json` | `docs/atip.cli.json` names it in `$schema`; `cli_spec.rs` writes that file | hand-written JSON | `scripts/schemas/cli-snapshot.ts`, reusing the catalog declaration | `docs/` |
| 13 | `spec/ATIP-0000.header.schema.json` | `scripts/specs.ts` (rule R2) | hand-written JSON | `scripts/schemas/spec-header.ts` | `spec/` |
| 14 | `spec/registries.schema.json` | `scripts/specs.ts` (rule X1) | hand-written JSON | `scripts/schemas/registries.ts` | `spec/` |
| 15 | `spec/status.schema.json` | `scripts/status.ts`, `scripts/validate.sh` | hand-written JSON | `scripts/schemas/status.ts` | `spec/` |

- The wire declarations replace `packages/atip/src/wire.ts` (zod, 670 lines). The runtime validators of `@journeykit/atip/validate` read them.
- The generator is one script, `scripts/schemas.ts`, run as `bun run scripts/schemas.ts` (write) and `bun run scripts/schemas.ts --check` (compare, no write). It writes rows 1 to 10 twice, to `schema/` and to `crates/atip/schema/`, in one run.
- Each generated file carries a `$comment` that names the generator and says not to edit; this is the only byte-level addition the hand-written files lack.
- The 10 files of `crates/atip/schema/` stay in the crate so `cargo package` can embed them, but they become generated outputs and not copies.

### F2 Generation

- `scripts/validate.sh` calls `scripts/schemas.ts --check` in place of `diff -r schema crates/atip/schema`. `--check` regenerates in memory and names the first file that differs.
- The bundle module `packages/atip/src/contract-schemas.ts` and its writer `scripts/contract-schemas.ts` go away: the OpenAPI bundle reads the declarations.

### F3 Drift

- A generated file that differs from the generator's output fails `scripts/validate.sh` and CI. The failure names the file.

### F4 The parity check and step 2

- Step 1 adds the declarations, the generator and the parity check. It writes candidate files to `schema-generated/`. `ATIP-0004` 1.1 is revised: the declarations are normative and the schema files are their products.
- From step 1 on, nobody edits the hand-written `schema/` files. They stay published only until step 2, and the parity check fails if their verdicts and the candidates' verdicts part.
- The parity check runs both sets over the same documents: the 1,042 JSON files of `examples/` (valid and `invalid/`), the pattern cases of `scripts/regex-cases.json`, and edge values (1e300, a negative zero, an integer above 2^53).
- It runs in both validators the repo already has: the zod reading in `scripts/check.ts` and the crate's `jsonschema` validator (`examples_verdict`). It prints one line per file: documents compared, verdicts that differ, keywords that differ.
- It passes only when every verdict is equal and the owner has read the keyword-difference list, committed as `schema-generated/DIFFERENCES.md`.
- The hand-written schemas use `if` (4 places), `not` (5), `propertyNames` (4) and `patternProperties` (32). Effect Schema 4.1.2 writes the last two for records. Whether it writes `if` and `not`, or a check-level `toJsonSchema` annotation can, is not measured; step 1 starts with that measurement.
- Step 2 is one commit. It moves the generated files to `schema/` and `crates/atip/schema/` and deletes the 15 hand-written files, `wire.ts`, `contract-schemas.ts`, its writer script, `wire-parity.test.ts`, `bundle.test.ts`, the `diff -r` block of `scripts/validate.sh` and `schema-generated/`.
- ==**No commit has two sources: until step 2 only the declarations are edited, and from step 2 on the hand-written files do not exist.**== Rollback is to revert the step 2 commit.

### F5 The validate entry

- `envelopeProblems`, `schemaAnswerProblems`, `streamLineProblems`, `guideProblems`, `batchReportProblems`, `registryEntryProblems` and `warningEntryProblems` keep their names and return `/pointer message` lines. Their wording may change where Effect words an issue differently; the set of documents they accept does not.

## Acceptance

- ==**F1: every row of the table has a declaration and a generated file at its path with the same `$id` as today.**==
- F2: running the generator twice leaves `git status` clean; running it after a declaration change rewrites both the `schema/` file and its crate copy.
- F3: editing one byte of a generated file makes `scripts/schemas.ts --check` exit non-zero and name the file; this has a failing test (a mutation).
- F4: the parity check reports zero differing verdicts over the 1,042 examples and the edge values, for all 15 files, in both validators, before step 2 starts.
- F4: a mutation that removes one `required` member from a declaration makes the parity check report the examples it now accepts.
- F4: after step 2, `git ls-files '*.schema.json'` lists only generated files, each with the `$comment`; `scripts/validate.sh`, `cargo test --workspace` and `bun test` pass.
- F5: the existing tests of `@journeykit/atip/validate` pass unchanged in what they accept and reject.

## Questions and assumptions

- Assumed: the generator can express every keyword the 10 wire schemas use. If Effect cannot write `if` or `not` exactly, the owner rewrites that part of the declaration into keywords it can write and the parity check proves the rewrite. If no rewrite keeps the verdict, step 2 stops and the owner reports.
- Assumed: `effect` becomes a root dev dependency at 4.1.2, the version `agent-governance` runs; the `@journeykit/atip` peer range `^4.1.1` is unchanged.
- Assumed: `Wire`, which `@journeykit/atip` exports from its root as zod shapes, becomes Effect Schema declarations. Inside the team only `/validate` is used (pelago, nabom-log, oshiz-qa); this is a breaking change of the package export and goes in `breaking-changes/atip-owner.md`.
- Open: `zod` stays in `dependencies` for the `./zod` adapter in this change. Moving it to an optional peer is chapter 17d wait item 2 and waits for journey's answer.
- Open: row 15 `spec/status.schema.json` is the shape effectrum also keeps a copy of, and pelago pins effectrum's copy. This change generates atip's file only; whether effectrum follows is for effectrum's owner.
- Open: no script validates `decisions/decisions.json` today. Assumed: the generator's check also validates it, since the schema becomes cheap to read.
- Open: the language of this brief. `canon.yaml` leaves `language` unset and the atip repo is English, so the brief is English; say if Korean is wanted.

## Out of scope

- Generating the Rust envelope types from the schema or the schema from Rust types.
- Moving `zod` to an optional peer dependency, and renaming the `@journeykit` scope.
- Changing any wire shape, any code name or any rule of the specifications; the verdicts stay the same.
- The registry data files (`spec/registries/*.json`, the TypeScript code constants, the fixture rows), which chapter 17d step 7 generates later.
- Switching canon, effectrum or pelago to another path or URL. Canon reads the hosted URLs, which do not change; effectrum keeps copies pinned at a commit, and a later pin bump gets the generated file at the same path. A consumer found to read a file by another path becomes a separate issue.
- A deprecation window or a period in which both sets of files are published (guillotine #781).
