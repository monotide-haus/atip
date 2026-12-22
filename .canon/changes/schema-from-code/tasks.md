# Work units of schema-from-code

Scope and rules are in `brief.md`. Paths are disjoint between units. The change starts from `main` after issue #205 is
released: that issue edits `core.ts`, `http.ts`, `index.ts` and the README of the package, the changelog and the status
files, which U2 and U4 edit after it.

Order of step 1: U1, U3, then U4's step 1 part. U4's Rust drift test is independent. Step 2 is one commit, made in the
order U3, U2, U4.

Commands run from the repository root unless they say `cd`, after `bun install --frozen-lockfile`. Commands that build
Rust (`cargo`, `scripts/validate.sh` where `cargo` is installed, `scripts/status.ts --run`) run in CI or a build sandbox.

## U1 Wire declarations (12 files; F1, F5, step 1)

`packages/atip/src/wire/`: `index.ts`, `checks.ts`, `batch-report.ts`, `catalog.ts`, `cli-input.ts`, `envelope.ts`,
`error.ts`, `guide.ts`, `registry-entry.ts`, `step.ts`, `stream-line.ts`, `warning-entry.ts`.

- Each module exports its file's root and its definitions keyed by the published `$defs` name. A definition that only
  renames or extends another (`catalog`: `argumentName`, `operationId`, `word`, `inputDocument`, `schemaVersion`,
  `domain`) is a new node over that declaration.
- `index.ts` exports the public names of the table below and nothing else. The generator imports the other modules.
- Every declaration is kept as its `SchemaAST.toType` projection: a check projects the schemas it holds, and the two
  forms would otherwise be two definitions.
- A description or default at a use site goes on the property (`annotateKey`), never on a copy of the declaration.
- `checks.ts`: `if`, `not` and `allOf` checks take Effect schemas and derive predicate and keyword from them
  (`representation.schemas`, `toJsonSchema`), decode with excess members as errors and hand up the inner issue, so a
  problem line names the member at fault; `integer` is `Number.isInteger`; a maximum length counts code points.

Verify: `cd packages/atip && bun run typecheck && bun run fmt && bun run lint`

### Where the 37 exports of `packages/atip/src/wire.ts` go

U1 declares every name but `Json`. U2 points `packages/atip/src/index.ts` at `./wire/index.ts` and, for `Json`, at
`./json.ts`, then deletes `wire.ts`. No name goes.

| Export | Name | Type | Lives in |
| --- | --- | --- | --- |
| `isValidStreamEventId`, `STREAM_EVENT_ID_PATTERN` | same | same | `wire/stream-line.ts`, exported again by `wire/index.ts` |
| `Wire` | same, with its 34 members | each member an Effect Schema, not a zod type | `wire/index.ts` |
| `wireProblems` | same | first parameter `Schema.ConstraintDecoder<unknown>`, not `z.ZodType` | `wire/index.ts` |
| `Envelope`, `SuccessEnvelope`, `FailureEnvelope`, `Meta`, `Work`, `Page`, `Truncated`, `Warning` | same | readonly, from `Wire` | `wire/index.ts` |
| `ErrorObject`, `ErrorDetail`, `Hint`, `Step`, `RegistryEntry`, `ReasonEntry`, `WarningEntry` | same | readonly, from `Wire` | `wire/index.ts` |
| `CatalogData`, `Tree`, `TreeEntry`, `CollectionDocument`, `CollectionSummary`, `OperationDocument`, `ArgumentObject`, `Output`, `SchemasDocument` | same | readonly, from `Wire` | `wire/index.ts` |
| `BatchReport`, `BatchItem`, `StreamLine`, `StartLine`, `EventLine`, `EndLine`, `Guide`, `CliInput` | same | readonly, from `Wire` | `wire/index.ts` |
| `Json` | same | the readonly `Json` that `json.ts` has today | `json.ts`, not edited |

## U2 Package cutover (10 files; F5, step 2)

1. Edit `packages/atip/test/exports.test.ts`: add the 33 types of the table to the public type check while `wire.ts` still
   exists, and run the type check once.
2. Edit `packages/atip/src/{core,http,index,validate}.ts` to import from `wire/index.ts`, and the comments that say the
   wire shapes are in zod.
3. Delete `packages/atip/src/wire.ts` and `packages/atip/test/wire-parity.test.ts`.
4. Edit `packages/atip/test/bundle.test.ts`: only the command named in its regeneration message; the module and its tests
   stay.
5. Edit `packages/atip/README.md`: the section on `Wire` and `wireProblems` (Effect Schemas, no `safeParse`), the sentence
   that zod is a dependency because the package writes its own wire shapes in it, and the current release.

`packages/atip/test/export-surface.json` does not change: no runtime name is added or removed.

New: `packages/atip/test/decoder-parity.test.ts`. On every example and its one-step mutations, the decoder's verdict
equals the published file's, read as `wire-parity.test.ts` read it, with `integer` read as `number` with `multipleOf: 1`
(zod's `int()` stops at 2^53-1).

Verify, after U3 has written the step 2 files:
`cd packages/atip && bun run typecheck && bun run fmt && bun run lint && bun run test && bun run build && bun run smoke`

## U3 Generator and parity check (15 files; F1 to F4)

`scripts/schemas.ts`, `scripts/schemas/{emit,decisions,cli-snapshot,spec-header,registries,status}.ts`,
`scripts/schema-parity.ts`, `scripts/tsconfig.json`, `scripts/validate.sh`, `package.json` (root dev dependency `effect`
`^4.2.0`), `bun.lock`, `.github/workflows/ci.yml`, `crates/atip/tests/schema_parity.rs`, `scripts/contract-schemas.ts`
(deleted in step 2; `scripts/schemas.ts` writes its module).

- `emit.ts`: `SchemaRepresentation.toRepresentations` with a `referencePolicy` that returns each declaration's
  (file, name), then `toJsonSchemaMultiDocument` with excess members as errors. Fail on any definition it did not name.
  `catalog` `domainNode` is the first root, or its cycle closes on an unnamed node.
- Its rewrite: another file's definition by `$id`; a renaming or extending definition as `$ref` plus the added keywords;
  `allOf: [{$ref}, annotations]` folded; empty open `allOf` members dropped; a literal as `const`; no `type` beside
  `enum`; alternatives that are only types as one `type` array; `\/` in a pattern as `/`.
- `schemas.ts` holds all output in memory until every declaration is emitted, then writes. `--check` fails on a file that
  differs, is missing or has no declaration, and names it.
- `schemas.ts --self-test` works on a copy and stays after step 2: one byte edited in each kind of generated file, a file
  removed, a file added, and a declaration that cannot be named, after which no file has changed.
- `schema-parity.ts --self-test` covers the mutations of F4: a required member removed, and another `$id`.
- `schema-parity.ts` writes its documents to `target/schema-parity/documents.ndjson`, which git ignores: first the number
  of documents, then for each one its schema and its JSON text, so 1e300, -0 and integers above 2^53 arrive as written.
- `schema_parity.rs` gives each of these documents to the hand-written and the candidate file of its schema, all 15. It
  fails when the file is absent, the number differs or a schema has no document. The candidates go in a registry of the
  test's own, because the crate's registry resolves an `$id` to the embedded files. It is `#[ignore]`, because the jobs
  that run the crate's tests alone have no document file; `validate.sh` runs it with `--ignored`.

`validate.sh`:

- Step 1 keeps `diff -r schema crates/atip/schema`. It adds `schemas.ts --check`, both self-tests, `schema-parity.ts` and,
  where `cargo` is installed, `schema_parity.rs`.
- Step 2 removes that `diff`, `schema-parity.ts` and `schema_parity.rs`, and keeps `schemas.ts --check` and its self-test.

Generator outputs, never edited by hand: in step 1 `schema-generated/`, each candidate at its published path below it; in
step 2 `schema/`, `crates/atip/schema/`, the five repository schemas and `packages/atip/src/contract-schemas.ts`. Step 2
deletes `schema-parity.ts`, `schema_parity.rs` and `schema-generated/`.

Verify, step 1, in this order:

1. `bun install && bun run scripts/schemas.ts` (the root gains `effect`, which `bun.lock` records)
2. The crate's bundling on the candidates, in a scratch checkout. A dangling reference or a failing test: stop and report.

   ```sh
   scratch="$(mktemp -d)/atip"
   git worktree add --detach "$scratch"
   cp schema-generated/schema/*.json "$scratch/crates/atip/schema/"
   cargo test --manifest-path "$scratch/Cargo.toml" -p atip --locked bundle
   git worktree remove --force "$scratch"
   ```

3. `bun run scripts/schemas.ts --check && bun run scripts/schemas.ts --self-test`
4. `bun run scripts/schema-parity.ts --self-test && bun run scripts/schema-parity.ts`
5. `cargo test -p atip --features validate --locked --test schema_parity -- --ignored`

Verify, step 2, in this order:

1. Before any file is replaced, on current `main`: `bun run scripts/schema-parity.ts` and command 5 of step 1.
2. `bun run scripts/schemas.ts`, which now writes the published paths
3. `cargo test -p atip --locked bundle`, with the same stop rule
4. `bun run scripts/schemas.ts --check && bun run scripts/schemas.ts --self-test`

## U4 Rust drift test, decision, documents and release (20 files; F6, F4, F5)

Rust test, can land first: `crates/atip/src/{doc,envelope,error,plan,step,schema}.rs`. Each test sits in the module of
its types, so it can name private fields.

Verify: `cargo test -p atip -p atip-check --locked && scripts/check_no_jsonschema.sh`

Step 1: `decisions/D67-*.md`, `decisions/decisions.json`, `decisions/decisions.gen.md`, `decisions/README.md`, and
`spec/status.json` with `spec/STATUS.md`, because the canon records of this change are an input of the status.

Verify, last in step 1: `bun scripts/status.ts --write && scripts/validate.sh`

Step 2:

- `README.md` and `approaches/typescript.md`: how a schema is edited, the crate copy, the wire shapes in Effect Schema, the
  parity test, the package version.
- The comment in `schema.rs` about the copy.
- The versions: `crates/atip/Cargo.toml` 0.8.2, `crates/atip-check/Cargo.toml` 0.10.4, the `atip` entry of `Cargo.toml`,
  `Cargo.lock`, and `packages/atip/package.json`, the next minor after issue #205.
- `CHANGELOG.md`: the three versions, "raise all three and record `openapi.json` again", and a row for each break:

  | Break | Fix |
  | --- | --- |
  | a member of `Wire` is an Effect Schema | replace `Wire.x.safeParse(value)` with `wireProblems(Wire.x, value)`, or decode with Effect Schema |
  | `wireProblems` takes an Effect Schema | pass a member of `Wire` or an Effect Schema, not a zod schema |
  | the 32 document types and `Json` are readonly | copy a document before changing it; type a list as `ReadonlyArray` |

- `spec/status.json` and `spec/STATUS.md`, regenerated after the versions, `Cargo.lock` included. `--run` also refreshes the
  stored run of the checker (`x-checkRun`), as a release does.

Verify, last in step 2, after U3 and U2, in this order:

1. `bun scripts/status.ts --run`
2. `scripts/validate.sh && cargo test --workspace --locked && scripts/check_no_jsonschema.sh`

A canon record added after that changes an input of the status: run `bun scripts/status.ts --write` again.
