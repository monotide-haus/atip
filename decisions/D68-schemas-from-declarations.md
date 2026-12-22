# D68. The published JSON Schemas stay normative and are edited only through their declarations

Date: 2026-12-23 · Version: 2.0 (draft) · Where: `packages/atip/src/wire/`, `scripts/schemas.ts`, `scripts/schemas/`,
`scripts/schema-parity.ts`, `crates/atip/tests/schema_parity.rs`, `schema-generated/`; amends D47; answers issue #197

The owner approved replacing the 15 hand-written JSON Schema files with generated ones, in two steps.

What it settles:

- The published JSON Schemas stay the normative shapes. Code declarations in Effect Schema are the only place to edit
  them: the ten wire shapes in `packages/atip/src/wire/`, the five schemas the repository keeps for itself in
  `scripts/schemas/`. `bun run scripts/schemas.ts` writes the files.
- The declarations of the wire shapes replace the zod wire shapes of [D47](decisions.gen.md#decisions-D47). The single
  implementation of them inside the package ([D51](decisions.gen.md#decisions-D51)) holds.
- Step 1 adds the declarations, the generator and a parity check, and writes the generated files to `schema-generated/`.
  The parity check holds each of them to the hand-written file: the same `$id`, definition names, verdicts and derived
  OpenAPI components. `schema-generated/DIFFERENCES.md` lists how the two are spelled differently.
- Step 2 puts the generated files at the published paths, moves the package onto the new declarations and deletes the
  hand-written files, the zod wire shapes, the parity check and `schema-generated/`.
- From step 1 on nobody edits a hand-written schema, and no wire shape changes until step 2 is merged.

No specification changes. The `$id`, the path and the `$defs` names of every published schema stay.
