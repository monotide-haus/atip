# Exempt built-in schema examples from L1.parity-catalog

## Intent

Fix issue #200 in `atip-check` (`0.10.3`) and clarify `ATIP-0025` (rev 1.1) so cross-binding catalog parity (`L1.parity-catalog`) does not fail solely because the built-in `schema` operation's `examples` differ across bindings of one tool that expose different operation subsets.

## Desired outcome

A tool serving two bindings where one binding omits operations (for example, `valueType: "path"` omission under `ATIP-0025` 2.1, caller authorization filtering under `ATIP-0022` 2.1, or a binding allowlist) can declare honest `schema.examples` referencing operations and collections reachable on each binding and pass `L1.parity-catalog`. Any mismatch on other fields of `schema` (`summary`, `arguments`, `constraints`, `outputs`, `input`, `errors`) or on `examples` of any non-`schema` shared operation continues to fail `L1.parity-catalog`.

## User flow

- **F1:** Run `atip check --binding <a,b> --level L1` against two bindings of one tool whose built-in `schema` operations carry different `examples` arrays naming operations reachable on each binding, and observe `L1.parity-catalog` pass.
- **F2:** Run `atip check --binding <a,b> --level L1` against two bindings of one tool where either a non-`examples` member of `schema` (such as `summary`) differs or `examples` of a shared non-`schema` operation (such as `items.get`) differs, and observe `L1.parity-catalog` fail.

## Step detail

### F1 Allow binding-specific built-in schema examples

In `crates/atip-check/src/checks/parity.rs`, normalize each shared operation document with `atip::catalog::project_operation`, and remove `"examples"` only when `id == "schema"` before diffing. Update `spec/ATIP-0025-binding-projection.md` section 1.1 (rev 1.1) and `approaches/checker.md` to state this rule explicitly.

### F2 Keep strict parity on non-example schema fields and non-schema operations

Keep `"examples"` intact for all non-`schema` shared operations and keep all non-`"examples"` fields intact on `schema`. Verify via `crates/atip-check/tests/seeds.rs` (`schema_examples_may_differ_across_bindings_in_parity_catalog`) and existing `PARITY_SEEDS` (`parityCatalogDiffers`).

## Acceptance

- `spec/ATIP-0025-binding-projection.md` (rev 1.1) clarifies section 1.1 and passes `scripts/validate.sh` (`scripts/specs.ts --base origin/main`, `citations.ts`, `levels.ts`, `status.ts --check`) with 0 problems.
- `crates/atip-check/tests/seeds.rs` proves:
  - `paritySchemaExamplesDiffer` passes `L1.parity-catalog` on `cli,mcp`.
  - `paritySchemaSummaryDiffers` fails `L1.parity-catalog` on `cli,mcp`.
  - `parityNonSchemaExamplesDiffer` fails `L1.parity-catalog` on `cli,mcp`.
- `crates/atip-check/Cargo.toml` is bumped to `0.10.3` with matching `Cargo.lock`, `CHANGELOG.md`, `spec/status.json`, and `spec/STATUS.md`.
- `cargo fmt --all --check`, `scripts/check_visibility.sh`, `cargo clippy -p atip-check --all-targets --locked -- -D warnings`, and parity tests pass.

## Questions and assumptions

- **Assumption:** Exempting `examples` on `schema` alone in `L1.parity-catalog` is strictly compatible with existing ATIP/2 tools (a relaxation of an over-constraint), so `atip-check` bumps patch (`0.10.2` -> `0.10.3`) and `ATIP-0025` bumps minor (`1.0` -> `1.1`) without changing `crates/atip` or `@monotide/atip`.
- **Assumption:** Subset-binding allowlist projection APIs in `crates/atip` / `@monotide/atip` are not required to unblock issue #200 and remain out of scope for this patch.

## Out of scope

- Modifying `atip::catalog::project_operation` (which must keep `schema.examples` intact for projected catalogs per `ATIP-0022` 5.1).
- Adding subset-binding projection helpers to `crates/atip` or `@monotide/atip`.
- Changing `L1.parity-answers` or any binding other than `L1.parity-catalog`.

Approved: journey 2026-12-21T22:29:29Z (approval) — "clean plan review: round 1 approve, no open blocker (review 01MADBFBPNKZE3H3QGW7KSE891)" (delegated to orchestrator secretariat under policy sha256:f5e41e597a82a6805ebf44bc6f1bc90128f81a11771fc8bc2cd6567b86443263 after review 01MADBFBPNKZE3H3QGW7KSE891) (code tree eb987aa5098e3a748e5e3e61fa14677e5fc1e5e2) (brief sha256:620df566c2aa73187112e19185b0048d51e7271efe16b85dd8bf1e7f09306aa0)
