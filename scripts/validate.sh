#!/usr/bin/env bash
# Validate every example against the atip/2 wire shapes (schema/) and the rules JSON Schema cannot express (ATIP-0022 7
# of the spec and the other semantic rules listed in scripts/check.ts), the plan digest test vectors in
# examples/plan-digest/ (ATIP-0041 1.2) with scripts/plan-digest.ts, and the cross-engine pattern record
# scripts/regex-cases.json (ATIP-0020 3), and the rules of ATIP-0000 11 over spec/ with scripts/specs.ts: its own fixtures
# (scripts/fixtures/specs/), then the headers, INDEX.md, CHANGES.md, MINORS.md, LEVELS.md, the registries and the parameters of spec/, compared
# with SPECS_BASE (default origin/main) for the rules that need a base; where CI is set a base that cannot be resolved fails.
# It also checks that every schema file is what its declaration writes (scripts/schemas.ts --check).
#
#   examples/{core,cli,http,mcp}/*            must pass
#   examples/{core,cli,http,mcp}/invalid/*    must be rejected, for the rule invalid/EXPECTED.tsv names
#
# Needs bun. scripts/check.ts runs in place with the zod installed in the root Bun workspace. When node_modules/zod,
# node_modules/effect or node_modules/.bin/effect-tsgo is missing, it is installed from the root lockfile (bun install --frozen-lockfile), with
# Bun's cache in a scratch directory under $TMPDIR; point TMPDIR at a scratch volume if the default temporary directory is
# not where it belongs. With cargo on PATH it also builds crates/regex-parity through the Cargo workspace (build output
# where CARGO_TARGET_DIR points, default ./target; crates from the lock file) and checks the Rust column of
# scripts/regex-cases.json; without cargo it is reported as skipped.
set -euo pipefail

repo="$(cd "$(dirname "$0")/.." && pwd)"
work="$(mktemp -d)"
trap 'rm -rf "$work"' EXIT
export BUN_INSTALL_CACHE_DIR="${BUN_INSTALL_CACHE_DIR:-$work/bun-cache}"

if [ ! -d "$repo/node_modules/zod" ] || [ ! -d "$repo/node_modules/effect" ] || [ ! -x "$repo/node_modules/.bin/effect-tsgo" ]; then
  (cd "$repo" && bun install --frozen-lockfile >/dev/null)
fi
# bun runs the scripts without checking their types; scripts/tsconfig.json does, with the compiler installed in the workspace
"$repo/node_modules/.bin/effect-tsgo" tsc -p "$repo/scripts/tsconfig.json"
bun run "$repo/scripts/check.ts" "$repo"

echo
# every schema file is what its declaration writes (scripts/schemas.ts); its self-test comes first
bun run "$repo/scripts/schemas.ts" --self-test
bun run "$repo/scripts/schemas.ts" --check

echo
# every citation of a spec section resolves (scripts/citations.ts)
bun run "$repo/scripts/citations.ts" "$repo"

echo
# every rule of the checker sits at a level its cited sentences hold (scripts/levels.ts, D63)
bun run "$repo/scripts/levels.ts" "$repo"

echo
# the seven rules of ATIP-0000 11: the fixtures that prove them, then the specifications of spec/
bun run "$repo/scripts/specs.ts" "$repo" --self-test | grep -v '^ok  '
# The rules that compare with a base need one: SPECS_BASE (a commit or ref), else origin/main. In CI (CI is set) a base that cannot
# be resolved is an error; elsewhere the run says plainly that those rules were skipped.
specs_base="${SPECS_BASE:-origin/main}"
if git -C "$repo" rev-parse --verify --quiet "$specs_base^{commit}" >/dev/null 2>&1; then
  bun run "$repo/scripts/specs.ts" "$repo" --base "$specs_base"
elif [ -n "${CI:-}" ] || [ -n "${SPECS_BASE:-}" ]; then
  echo "scripts/validate.sh: the base '$specs_base' for scripts/specs.ts is not a commit here (CI: check out the whole history and set SPECS_BASE)" >&2
  exit 1
else
  echo "note  no base ('$specs_base' is not a commit here): the rules of ATIP-0000 11 that compare with a base were skipped"
  bun run "$repo/scripts/specs.ts" "$repo"
fi

bun run "$repo/scripts/plan-digest.ts" "$repo"

echo
if command -v cargo >/dev/null 2>&1; then
  cargo run --quiet --locked --manifest-path "$repo/Cargo.toml" -p regex-parity -- "$repo/scripts/regex-cases.json" | grep -v '^ok  '
else
  echo "skipped: no cargo, so the rust column of scripts/regex-cases.json was not checked"
fi
