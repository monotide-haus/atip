# Work units of schema-from-code

Scope and rules are in `brief.md`. Paths are disjoint between units. Order: step 1 is U1 then U3, with U4's Rust test and
decision record independent; step 2 is one commit made of U3, U2 and the rest of U4, in that order. Cargo commands run in
CI or a build sandbox.

## U1 Wire declarations (12 files; F1, step 1)

`packages/atip/src/wire/`: `index.ts`, `checks.ts`, `batch-report.ts`, `catalog.ts`, `cli-input.ts`, `envelope.ts`,
`error.ts`, `guide.ts`, `registry-entry.ts`, `step.ts`, `stream-line.ts`, `warning-entry.ts`.

- Each module exports its file's root and its definitions keyed by the published `$defs` name. A definition that only
  renames or extends another (`catalog`: `argumentName`, `operationId`, `word`, `inputDocument`, `schemaVersion`,
  `domain`) is a new node over that declaration.
- Every declaration is kept as its `SchemaAST.toType` projection: a check projects the schemas it holds, and the two
  forms would otherwise be two definitions.
- A description or default at a use site goes on the property (`annotateKey`), never on a copy of the declaration.
- `checks.ts`: `if`, `not` and `allOf` checks take Effect schemas and derive predicate and keyword from them
  (`representation.schemas`, `toJsonSchema`), decode with excess members as errors and hand up the inner issue, so a
  problem line names the member at fault; `integer` is `Number.isInteger`; a maximum length counts code points.

Verify: `bun run --cwd packages/atip typecheck`

## U2 Package cutover (10 files; F5, step 2)

Delete `packages/atip/src/wire.ts` and `packages/atip/test/wire-parity.test.ts`. Edit
`packages/atip/src/{core,http,index,validate}.ts`, `packages/atip/test/export-surface.json`,
`packages/atip/test/bundle.test.ts` (only the command named in its regeneration message; the module and its tests stay),
`packages/atip/README.md` (it documents `Wire` as zod).

New: `packages/atip/test/decoder-parity.test.ts`. On every example and its one-step mutations, the decoder's verdict
equals the published file's, read as `wire-parity.test.ts` read it, with `integer` read as `number` with `multipleOf: 1`
(zod's `int()` stops at 2^53-1).

Verify, after U3 has written the step 2 files: `cd packages/atip && bun run typecheck && bun test && bun run build`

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

Generator outputs, never edited by hand: `schema-generated/` in step 1; in step 2 `schema/`, `crates/atip/schema/`, the
five repository schemas and `packages/atip/src/contract-schemas.ts`. Step 2 deletes `schema-parity.ts`, `schema_parity.rs`
and `schema-generated/`. `schema-parity.ts --self-test` covers the mutations of F3 and F4.

Verify, step 1, in this order:

1. In a scratch checkout, copy `schema-generated/` wire files over `crates/atip/schema/` and run
   `cargo test -p atip --locked bundle`. A dangling reference or a failing bundling test: stop and report.
2. `bun run scripts/schemas.ts && bun run scripts/schema-parity.ts --self-test && bun run scripts/schema-parity.ts`
3. `cargo test -p atip --features validate --test schema_parity`

Verify, step 2: `cargo test -p atip --locked bundle` first, same stop rule, then
`bun run scripts/schemas.ts --check && scripts/validate.sh && cargo test --workspace --locked`

## U4 Rust drift test, decision, documents and release (18 files; F6, F4, F5)

Rust test, can land first: `crates/atip/src/{doc,envelope,error,plan,step,schema}.rs`. Each test sits in the module of
its types, so it can name private fields.

Step 1: `decisions/D67-*.md`, `decisions/decisions.json`, `decisions/decisions.gen.md`, `decisions/README.md`.

Step 2: `README.md`, `approaches/typescript.md`, `CHANGELOG.md` (the three versions, the `Wire` break, "raise all three
and record `openapi.json` again"), the comment in `schema.rs` about the copy, and the versions in
`crates/atip/Cargo.toml`, `crates/atip-check/Cargo.toml`, `Cargo.toml`, `Cargo.lock`, `packages/atip/package.json`.

Verify: `cargo test -p atip -p atip-check --locked && scripts/check_no_jsonschema.sh`
