# ATIP: Agent Transport-Independent Protocol

ATIP is a transport-independent protocol for tools an agent calls. A tool declares each operation once, and that one
declaration is served on the command line, over HTTP and over MCP.

The transport-free core (`atip/2`) fixes what a tool offers and how it answers:

- collections and operations, named `[collection "."] verb`, with the six standard verbs `list`, `get`, `create`,
  `update`, `delete` and `search`, a closed list of common verbs, and words a tool declares;
- the JSON input document and the JSON response envelope;
- errors and their registry, and the `schema` self-description;
- paging, field selection and the query profile (`where`, `sort`, `include`);
- preview and commit for destructive operations, and idempotency keys;
- accepted work and monitors, and streams;
- the guides a tool ships (`skills.list`, `skills.get`).

Three bindings fold each declaration onto a transport:

- the command line: [ATIP-0010](spec/ATIP-0010-cli-json-mode.md), [ATIP-0011](spec/ATIP-0011-cli-exit-status.md),
  [ATIP-0033](spec/ATIP-0033-cli-command-line.md) to [ATIP-0036](spec/ATIP-0036-cli-artifacts.md),
  [ATIP-0047](spec/ATIP-0047-cli-batches.md) and [ATIP-0048](spec/ATIP-0048-cli-streams.md);
- HTTP: [ATIP-0014](spec/ATIP-0014-http-status.md) to [ATIP-0017](spec/ATIP-0017-http-authentication.md),
  [ATIP-0037](spec/ATIP-0037-http-request.md), [ATIP-0038](spec/ATIP-0038-http-request-order.md) and
  [ATIP-0049](spec/ATIP-0049-http-idempotency-key.md) to [ATIP-0052](spec/ATIP-0052-http-openapi.md): resource routes
  with `GET`, `QUERY`, `POST`, `PATCH` and `DELETE` under `/{surface}`, RFC 9457 `application/problem+json` failures, and
  a derived OpenAPI 3.2.1 document;
- MCP: [ATIP-0012](spec/ATIP-0012-mcp-revision.md), [ATIP-0013](spec/ATIP-0013-mcp-result.md),
  [ATIP-0039](spec/ATIP-0039-mcp-call.md), [ATIP-0040](spec/ATIP-0040-mcp-tools.md) and
  [ATIP-0053](spec/ATIP-0053-mcp-skills.md) to [ATIP-0055](spec/ATIP-0055-mcp-tasks.md): MCP `2026-07-28` with three
  umbrella tools by effect, plus the Tasks and Skills extensions.

The core says what an answer is; a binding says how it travels.

`atip/1` lives at the tag `v1.6.2` and in the published crate `atip` 0.3, checker `atip-check` 0.4 and TypeScript package
`@monotide/atip` 0.1.

## Status

See the generated [ATIP status table](https://atip.chorok.dev/spec/STATUS.md) for specifications by part and conformance level, package versions, and progress toward closing the open minor.
[CHANGELOG.md](CHANGELOG.md) lists every version; [decisions/](decisions/README.md) holds the owner's decisions and
their reasons, and [proposals/](proposals/) holds the design proposals (`proposals/standards-alignment.md` is the
rationale for the `atip/2` standards-first redesign).

## One operation across three surfaces

In the reference tool `acme` ([examples/README.md](examples/README.md)), the operation `members.get` (`effect: "read"`,
input `{"id": "7"}`) is declared once ([`examples/core/schema-operation-acme.members.get.json`](examples/core/schema-operation-acme.members.get.json))
and answers the same envelope ([`examples/core/report-acme-members.get.json`](examples/core/report-acme-members.get.json))
on every binding:

On the CLI ([`examples/cli/reads.json`](examples/cli/reads.json), exchange 0; exit `0`):

```sh
acme members get 7 --json
```

Over HTTP ([`examples/http/reads.json`](examples/http/reads.json), exchange 0; `200 OK`, `Content-Type: application/json`):

```http
GET /api/v1/members/7 HTTP/1.1
Authorization: Bearer example-token
```

Over MCP ([`examples/mcp/reads.json`](examples/mcp/reads.json), exchange 0; `tools/call` on the `read` umbrella tool):

```json
{
  "jsonrpc": "2.0",
  "id": 1,
  "method": "tools/call",
  "params": {
    "name": "read",
    "arguments": {
      "operation": "members.get",
      "arguments": { "id": "7" }
    },
    "_meta": {
      "io.modelcontextprotocol/protocolVersion": "2026-07-28",
      "io.modelcontextprotocol/clientCapabilities": {},
      "io.modelcontextprotocol/clientInfo": { "name": "example", "version": "1.0.0" }
    }
  }
}
```

The response envelope ([`examples/core/report-acme-members.get.json`](examples/core/report-acme-members.get.json)) is printed
on stdout on the CLI, sent as the HTTP response body, and returned in `result.structuredContent` and `result.content[0].text`
on MCP:

```json
{"ok":true,"data":{"id":"7","name":"Ada Lovelace","profile":{"name":"Ada Lovelace","email":"ada@example.org","timezone":"Europe/Berlin"},"tags":["core"]},"meta":{"operation":"members.get","contract":"atip/2","contractVersion":"2.0","schemaVersion":"1.0","tool":"acme","toolVersion":"1.0.0"}}
```

## Quick start

### Check a tool

A tool's CI installs a released checker and runs it on the tool's built binary
([approaches/checker.md](approaches/checker.md)). The checker is the binary `atip` for macOS and Linux; it needs a
pseudo-terminal and process groups.

```sh
bunx @monotide/atip-check check --bin target/release/<tool> --fixture atip.fixture.json --level L2
bun add -g @monotide/atip-check   # installs the command `atip`: atip check ...
cargo install atip-check           # the same binary from source: atip check ...
```

An HTTP server is checked the same way with `--binding http`: the fixture's `serve.http` entry says how `--bin` starts
as a server, and the checker starts one per copy of the fixture state, sends each request to the route and method its
declaration folds into under `{base}/{surface}` (`GET`, `QUERY`, `POST`, `PATCH` or `DELETE`), and stops the server with
its process group. An MCP server is checked with `--binding mcp`: the `serve.mcp` entry starts it over stdio, and the
driver speaks MCP `2026-07-28` alone (every request is a `tools/call` of the umbrella tool of its operation's effect,
and accepted work and guides are also checked through the Tasks and Skills extensions). Two bindings at once
(`--binding cli,mcp`) run the parity checks: the same operation documents and the same answers on both.

```sh
atip check --bin target/release/<server> --binding http --fixture atip.fixture.json --level L2 --deep
atip check --bin target/release/<server> --binding mcp --fixture atip.fixture.json --level L2 --deep
```

The npm package carries static binaries for macOS arm64 and Linux x64 and arm64. A passing check is evidence for a
conformance claim such as "ATIP 2.0 CLI L2"; the spec defines the claim, not the checker.

### Write a tool in Rust

Link the shared crate from crates.io:

```toml
[dependencies]
atip = "0.14"
```

The crate `atip` speaks `atip/2` on the CLI, HTTP and MCP bindings: it projects a clap tree and a table of
collections and operations onto the catalog documents, derives `Input`, the layered query schemas, HTTP routes and
OpenAPI 3.2.1, and provides MCP `tools/list`, the Tasks and Skills extensions, the error object with `refused` and
`retryAfter`, the condition and outcome tables (exit, HTTP status, `isError`), steps `{operation, arguments}` and their
three renderings, the envelope, the CLI `--input` handling, the query profile (`where`, `sort`, `include`), idempotency
keys, cursors, plan digests and field projection; its feature `validate` checks documents against `schema/` and the
rules of the core and bindings. See [crates/atip/README.md](crates/atip/README.md) and
[approaches/rust.md](approaches/rust.md).

### Write a tool in TypeScript

For tools on Effect 4, with schemas in zod 4 or Effect Schema:

```sh
bun add @monotide/atip effect      # with Effect Schema
bun add @monotide/atip effect zod  # with zod
```

`@monotide/atip` speaks `atip/2` (`spec/`). `defineCollection` declares a collection (with an optional query
registry) and `defineOperation` declares an operation (`[collection "."] verb`) with a zod object or Effect Schema
struct as its input; `defineTool` derives the catalog, the registries, each `Input` schema and the OpenAPI 3.2.1
document from the declarations and answers every request through one transport-free core, which `runCli`, `fetchHandler`
and `mcpHandler` serve on the CLI, HTTP and MCP bindings (MCP `2026-07-28` as three tools named by effect: `read`,
`write`, `destructive`, plus the Tasks and Skills extensions). The `atip/2` wire shapes are in Effect Schema, and
`@monotide/atip/validate` checks documents against them in a tool's tests. See
[packages/atip/README.md](packages/atip/README.md) and [approaches/typescript.md](approaches/typescript.md).

## Documents

| Path | What |
|---|---|
| [spec/INDEX.md](spec/INDEX.md) | The 55 numbered specifications of `atip/2`, `ATIP-0001` to `ATIP-0055`, one protocol to a number, each with its status, whether it is mandatory, and whom it binds: the envelope, errors, versions, operations, the input document, the `schema` self-description, effects, idempotency, preview and commit, paging, field selection, the query profile, accepted work, streams, guides (`skills.list`, `skills.get`), conformance, and the rules of the command line, HTTP (`GET`, `QUERY`, `POST`, `PATCH`, `DELETE`, RFC 9457 `application/problem+json`, OpenAPI 3.2.1) and MCP (`2026-07-28`, umbrella tools, Tasks and Skills extensions). [spec/CHANGES.md](spec/CHANGES.md) lists their revisions, [spec/MINORS.md](spec/MINORS.md) the revisions that make the minor `2.0`, and [spec/PARAMETERS.md](spec/PARAMETERS.md) the registries. |
| [spec/ATIP-0000.md](spec/ATIP-0000.md) | The grammar of numbered specifications, shared with two other products of the team: ids, the header ([schema](spec/ATIP-0000.header.schema.json)), status words, registries, revisions, and the seven rules of a check. It holds nothing of the protocol. |
| [spec/core.md](spec/core.md), [binding-cli.md](spec/binding-cli.md), [binding-http.md](spec/binding-http.md), [binding-mcp.md](spec/binding-mcp.md) | The four documents the numbered specifications were divided from. Each section names the specification it moved to. The table of conformance levels is [spec/LEVELS.md](spec/LEVELS.md), generated from the headers and from the sentences that say "At L0", "At L1" or "At L2". |
| [spec/annex-fields.md](spec/annex-fields.md), [annex-design.md](spec/annex-design.md), [annex-query.md](spec/annex-query.md), [annex-domains.md](spec/annex-domains.md) | Pointers to where the annexes went: field paths (F) are [ATIP-0029](spec/ATIP-0029-field-paths.md) and field selection and projection [ATIP-0030](spec/ATIP-0030-field-selection.md); operation design (S1) is [ATIP-0027](spec/ATIP-0027-operation-design.md) and the self-description rules (S2) are the registry `catalog-rules`; the query profile (`where`, `sort`) is [ATIP-0031](spec/ATIP-0031-query-profile.md) and `include` is [ATIP-0032](spec/ATIP-0032-included-relations.md). Argument domains and the pattern dialect (V) are [ATIP-0020](spec/ATIP-0020-argument-domains.md) and [ATIP-0019](spec/ATIP-0019-input-document.md) 2. |
| [schema/](schema/) | JSON Schemas, draft 2020-12, normative for wire shapes. They are generated: [edit the declaration](#edit-a-schema), not the file. The `$id`s under `https://atip.chorok.dev/2/` are identifiers, not locations (and are also served at `https://atip.chorok.dev/2/`; see [site/README.md](site/README.md)). |
| [examples/](examples/README.md) | Documents and recorded exchanges that must pass, in `examples/{core,cli,http,mcp}/`, and ones that must be rejected, in their `invalid/` directories; plan digest test vectors in `examples/plan-digest/`. |
| [approaches/](approaches/) | Not normative: [Rust](approaches/rust.md), [TypeScript](approaches/typescript.md) and [the checker](approaches/checker.md). |
| [decisions/](decisions/README.md) | The owner's decisions and their reasons, kept out of the spec. |
| [proposals/](proposals/) | Design proposals and rationale (`proposals/standards-alignment.md`, `proposals/atip-2.md`), kept as history. |
| [CHANGELOG.md](CHANGELOG.md) | What each version of the contract and of the crates and packages is. |

## Repository layout

| Path | What |
|---|---|
| `spec/`, `schema/`, `examples/`, `approaches/`, `decisions/`, `proposals/` | The documents above. |
| `crates/atip/` | The Rust crate `atip` (`atip/2`). It embeds the ten files of `schema/` through `crates/atip/schema`, a symbolic link to `../../schema`. |
| `crates/atip-check/` | The checker `atip check` (`atip/2`; it builds on the workspace crate `atip` with its feature `validate`), with its drivers (CLI, HTTP and MCP) and the parity checks, and its test subject, a fake tool whose violations are seeds planted one per check and which serves its HTTP binding with `fake serve` and its MCP binding over stdio with `FAKE_MCP` set (`fake-tool/`). |
| `crates/atip-probe/` | Unpublished. The smallest tool that depends on `atip` with default features; `scripts/check_no_jsonschema.sh` proves with `cargo tree` that such a tool does not link `jsonschema`, which only the feature `validate` brings in. |
| `packages/atip/` | The TypeScript package `@monotide/atip` (`atip/2`), a member of the root Bun workspace. |
| `npm/` | The checker's npm packages: `atip-check` (`@monotide/atip-check`, the launcher of the command `atip`) and `atip-check-<platform>` (the binaries, staged by the release workflow). |
| `site/` | The static site served at `https://atip.chorok.dev` (`/2/<name>.schema.json` and `/spec/<file>.md`), built by `scripts/site.sh` ([site/README.md](site/README.md)). |
| `scripts/` | `validate.sh` and `check.ts` (validation of the examples), `schemas.ts` (writes every JSON Schema file from its declaration) and `schemas/` (the declarations of the five schemas the repository keeps for itself), `plan-digest.ts`, `regex-cases.json` (the cross-engine regex record, whose Rust column `crates/regex-parity` checks), `check_visibility.sh`, `check_no_jsonschema.sh`, `site.sh`. |
| `docs/` | `000-map.md` (the product map in Korean: architecture and service flow, with a link to the generated status), `atip.cli.json` (the checker's generated spec), `atip-vocabulary.tsv` (its value names), `010-rust-coding-rules.md` (the Rust rules of this workspace). |
| `Cargo.toml`, `rust-toolchain.toml`, `clippy.toml`, `deny.toml`, `justfile`, `.github/workflows/` | The Cargo workspace (one `Cargo.lock`), the pinned toolchain, lint and dependency policy, contributor recipes, CI and release workflows. |

## Development

### Validate the spec and examples

Needs `bun`. `scripts/check.ts` validates `examples/` against `schema/` with zod: the schemas are read with
`z.fromJSONSchema`, their cross-file `$ref`s bundled, and each document then goes through the rules a schema cannot state
(ATIP-0022 7 and the others the script lists). `scripts/validate.sh` installs the root
workspace from its lock file when a package it needs is missing, with Bun's cache under `TMPDIR`. With `cargo`, the
Rust regex check is built through the Cargo workspace (build output where `CARGO_TARGET_DIR` points); without it, that
half is reported as skipped.

```sh
export TMPDIR=<a scratch directory>
scripts/validate.sh
```

It prints one line per document, with the reason an invalid one was rejected. It exits non-zero if a valid document
fails, an invalid one is accepted, the spec cites a section that does not exist, or a recorded regex answer differs from
what an engine does. The ECMAScript half of `scripts/regex-cases.json` is recorded with Bun 1.4.4 (Unicode 17.0); a
runtime with another Unicode version fails with "record the cases again". Re-run the cases through both engines and
update the record.

### Edit a schema

The published JSON Schemas are normative, and they are generated from declarations in Effect Schema. Edit the
declaration, never the generated file ([D68](decisions/D68-schemas-from-declarations.md)).

| Generated file | Declared in |
|---|---|
| `schema/<name>.schema.json`, the ten wire shapes | `packages/atip/src/wire/<name>.ts` |
| `decisions/decisions.schema.json` | `scripts/schemas/decisions.ts` |
| `docs/atip.cli.schema.json` | `scripts/schemas/cli-snapshot.ts` |
| `spec/ATIP-0000.header.schema.json` | `scripts/schemas/spec-header.ts` |
| `spec/registries.schema.json` | `scripts/schemas/registries.ts` |
| `spec/status.schema.json` | `scripts/schemas/status.ts` |

1. Edit the declaration.
2. From the repository root, write the files:

   ```sh
   bun run scripts/schemas.ts
   ```

3. Commit the changed schema files together with the declaration.

`scripts/validate.sh` fails and names the file when a committed schema differs from its declaration.

### Rust crates

Needs the toolchain `rust-toolchain.toml` pins (rustup installs it on the first `cargo` call), [just](https://just.systems)
and, for `validate`, `bun`. Builds honour `CARGO_TARGET_DIR`; point it and `TMPDIR` at a scratch volume if the
checkout's disk is not where build output belongs.

```sh
just            # list the recipes
just build      # cargo build --workspace
just test       # cargo test --workspace
just lint       # cargo clippy --workspace --all-targets -D warnings, and scripts/check_visibility.sh
just fmt        # cargo fmt (just fmt-check fails instead of rewriting)
just validate   # scripts/validate.sh: examples, schemas, plan digest vectors, regex parity
just check      # the checker, `atip check` at L2, on its own fake tool: the default mode, `--deep`, over HTTP and MCP, and parity
just check-acme # the CLI, HTTP and MCP drivers against the TypeScript adapters serving acme (`check-cli-acme`, `check-http-acme`, `check-mcp-acme`; needs bun)
just self-check # `atip check` at L2 --deep against the release `atip` binary itself
just package    # cargo package of the published crates `atip` and `atip-check` (`just package --list` lists their files)
just ci         # everything .github/workflows/ci.yml runs but `package`
```

Lint levels are set in `[workspace.lints]` in the root `Cargo.toml` and in CI, never in code; a suppression is
`#[expect(lint, reason = "...")]`. Crate sources do not use `pub(super)` or `pub(in ..)`
(`scripts/check_visibility.sh`). `crates/atip/schema` is a symbolic link to `../../schema`. `cargo package` follows it,
so the published crate holds the ten schema files. The crate's test `examples_verdict` gives every document under
`examples/` the verdict `scripts/check.ts` gives it.

### TypeScript package

Needs Bun 1.5.0; the smoke step needs Node too.

```sh
cd packages/atip
bun install --frozen-lockfile
bun run typecheck   # tsc over src/ and test/ (test/define-types.test.ts holds the negative type tests)
bun run test        # bun test: every exchange of examples replayed, the catalog, the wire decoders against schema/
bun run build       # dist/: ESM JavaScript and .d.ts
bun run smoke       # the built package loaded by Node and by Bun
```

`packages/atip/src/contract-schemas.gen.ts` holds the ten files of `schema/` as a TypeScript module, and
`packages/atip/src/client/contract-types.ts` the types of them that a generated client names. Both are generated, and git
ignores them. `bun install` writes them, and `typecheck`, `test` and `build` write them again. The published package holds
both.

The wire shapes are declared in `packages/atip/src/wire/`; [Edit a schema](#edit-a-schema) says how to change one. The
package's `test/decoder-parity.test.ts` holds the decoder of each shape to the verdict of its file in `schema/`.

### Releases

A release is a version bump on main and a tag. Each tag must name its package's version.

| Tag | Publishes | Version in |
|---|---|---|
| `atip-crate-vX.Y.Z` | crate `atip` | `crates/atip/Cargo.toml` |
| `atip-check-vX.Y.Z` | binaries for each platform, the npm packages, crate `atip-check` | `crates/atip-check/Cargo.toml` |
| `atip-ts-vX.Y.Z` | `@monotide/atip` | `packages/atip/package.json` |
| `vX.Y` | nothing: it marks the text of the closed minor `X.Y` (ATIP-0004 5.2) | |

A checker release that needs a new `atip` waits for it on crates.io, so push the crate tag first or together. The
TypeScript workflow checks, tests and builds, packs with `bun pm pack` (which writes the root catalog's ranges into the
manifest) and runs `npm publish <tarball> --provenance --access public`; a version with a hyphen goes to the dist-tag
`next`. The workflows are in `.github/workflows/`.

## The checker's own claim

`atip` is **ATIP 2.0 CLI L2**. Its operations only read, and none streams or runs long, so the checks of writes,
destructive previews, long-running work and streams do not apply to it. CI builds the release binary and checks the
claim with it, every MUST of L2 included:

```sh
PATH="$PWD/target/release:$PATH" atip check --bin atip --fixture crates/atip-check/tests/self/atip.fixture.json --level L2 --deep
```

What changed for callers of `atip` between versions is in [CHANGELOG.md](CHANGELOG.md).

## Related

ATIP was written for [canon](https://github.com/monotide-haus/canon) (npm `@monotide/canon`) and
[lute](https://github.com/journeyWorker/lute), both Rust and clap; [approaches/rust.md](approaches/rust.md) shows how a
clap tool speaks it.

## License

MIT; see [LICENSE](LICENSE).
