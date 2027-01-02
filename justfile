# Contributor recipes. `ci` runs what .github/workflows/ci.yml runs, in the same order; CI itself does not call just.
# Builds honour CARGO_TARGET_DIR (default ./target). `validate` needs bun, and TMPDIR should point at a scratch volume.

set shell := ["bash", "-euo", "pipefail", "-c"]

# Cargo's build output directory.
target := env("CARGO_TARGET_DIR", "target")

# List the recipes.
default:
    @just --list

# Build the shared crate, the checker (`atip`) and regex-parity.
build:
    cargo build --workspace --locked

# The tests of the whole workspace: the `atip` crate and the checker with its fake tool. The checker's seed test plants
# every seeded violation of the fake tool, one check each, and runs a deep L2 check per seed.
test:
    cargo test --workspace --locked

# Clippy over every target, warnings denied; the `atip` library alone, without its `validate` feature (the build a tool
# that only describes itself links); and the visibility rule (no pub(super) / pub(in ..)). docs/010-rust-coding-rules.md.
lint:
    cargo clippy --workspace --all-targets --locked -- -D warnings
    cargo clippy -p atip --lib --locked -- -D warnings
    git ls-files -z '*.sh' | xargs -0 shellcheck
    bun run lint
    scripts/check_visibility.sh

# Advisories, licenses, bans and sources of the dependency graph (deny.toml); needs cargo-deny.
deny:
    cargo deny --locked check

# The published library `atip` built (default features, then `validate`) and tested on its own floor, the `rust-version`
# of crates/atip/Cargo.toml (CI's `msrv` job); installs that toolchain with rustup when missing.
msrv:
    msrv=$(sed -n 's/^rust-version[[:space:]]*=[[:space:]]*"\([^"]*\)".*/\1/p' crates/atip/Cargo.toml) && \
    rustup toolchain install "$msrv" --profile minimal && \
    cargo "+$msrv" build -p atip --locked && \
    cargo "+$msrv" build -p atip --features validate --locked && \
    cargo "+$msrv" test -p atip --locked

# Format the sources.
fmt:
    cargo fmt --all

# Fail when a source is not formatted.
fmt-check:
    cargo fmt --all --check

# The examples against the schemas, the schema files against their declarations, the plan digest vectors and the Rust column of the pattern record.
validate:
    scripts/validate.sh

# Run the checker on its own fake tool at L2 in both modes, and on its HTTP binding: the fake tool with no seeds is a
# conforming one.
check: check-interface check-deep check-http check-mcp check-parity

# The default mode: the interface checks, a few requests on one shared copy of the fixture state.
check-interface:
    cargo build --locked -p atip-check --features test-support
    {{ target }}/debug/atip check --bin {{ target }}/debug/atip-fake-tool --level L2 --fixture crates/atip-check/fake-tool/fixture.json

# `--deep`: every check of L2, each request in a fresh copy of the state.
check-deep:
    cargo build --locked -p atip-check --features test-support
    {{ target }}/debug/atip check --bin {{ target }}/debug/atip-fake-tool --level L2 --fixture crates/atip-check/fake-tool/fixture.json --deep

# `--binding http --deep`: every check of L2 through the HTTP driver; the fixture's `serve.http` entry starts `fake serve`, the
# fake's HTTP binding, once per sequence.
check-http:
    cargo build --locked -p atip-check --features test-support
    {{ target }}/debug/atip check --bin {{ target }}/debug/atip-fake-tool --level L2 --fixture crates/atip-check/fake-tool/fixture.json --binding http --deep

# `--binding mcp --deep`: every check of L2 through the MCP driver; the fixture's `serve.mcp` entry starts `fake serve`
# with `FAKE_MCP` set, the fake's MCP server over stdio, once per sequence.
check-mcp:
    cargo build --locked -p atip-check --features test-support
    {{ target }}/debug/atip check --bin {{ target }}/debug/atip-fake-tool --level L2 --fixture crates/atip-check/fake-tool/fixture.json --binding mcp --deep

# `--binding cli,http` and `--binding cli,mcp`, `--deep`: the parity checks of the fake's CLI against each server
# binding, over the operations both serve.
check-parity:
    cargo build --locked -p atip-check --features test-support
    {{ target }}/debug/atip check --bin {{ target }}/debug/atip-fake-tool --level L2 --fixture crates/atip-check/fake-tool/fixture.json --binding cli,http --deep
    {{ target }}/debug/atip check --bin {{ target }}/debug/atip-fake-tool --level L2 --fixture crates/atip-check/fake-tool/fixture.json --binding cli,mcp --deep

# The TypeScript adapters (packages/atip) serving `acme`: `runCli` with its state in the working directory checked by
# the CLI driver, `fetchHandler` behind `Bun.serve` checked by the HTTP driver, and `mcpHandler` over stdio checked by
# the MCP driver, at L2: the cross-implementation runs. Needs bun and packages/atip/node_modules
# (`bun install --frozen-lockfile` there).
check-acme: check-cli-acme check-http-acme check-mcp-acme

check-cli-acme:
    cargo build --locked -p atip-check
    {{ target }}/debug/atip check --bin packages/atip/test/cli.ts --level L2 --fixture packages/atip/test/acme.fixture.json --deep

check-http-acme:
    cargo build --locked -p atip-check
    {{ target }}/debug/atip check --bin packages/atip/test/serve.ts --level L2 --fixture packages/atip/test/acme.fixture.json --binding http --deep

check-mcp-acme:
    cargo build --locked -p atip-check
    {{ target }}/debug/atip check --bin packages/atip/test/serve.ts --level L2 --fixture packages/atip/test/acme.fixture.json --binding mcp --deep

# The checker's own claim, ATIP 2.0 CLI L2, checked with the release binary as CI's self-check job does: every check of
# L2. The fixture's `ok` request of `check` checks `atip` itself, found on PATH.
self-check:
    cargo build --release --locked -p atip-check --bin atip
    PATH="$(cd {{ target }}/release && pwd):$PATH" atip check --bin atip --fixture crates/atip-check/tests/self/atip.fixture.json --level L2 --deep

# `atip` with its default features, and the probe built on it, pull no `jsonschema` (`cargo tree`).
deps-check:
    scripts/check_no_jsonschema.sh

# The two published crates, packaged and built from their own files alone, as crates.io receives them (`--list` shows
# the files); `atip-check` is verified against the `atip` just packaged. It builds in a new empty target directory each
# time: cargo takes a registry crate as unchanging, so an `atip` of the same version built before from other sources
# would be reused unbuilt (and the same directory twice would also reuse that `atip`'s unpacked sources). It resolves
# against crates.io, so it fails where crates.io is replaced by another source (`CARGO_HOME` with no replacement).
package *args:
    dir="$(mktemp -d)"; trap 'rm -rf "$dir"' EXIT; cargo package -p atip -p atip-check --locked --target-dir "$dir" {{ args }}

# Everything CI does, except `package`, which CI runs on ubuntu only, and `deny`, a job of its own there.
ci: validate fmt-check lint deps-check test
