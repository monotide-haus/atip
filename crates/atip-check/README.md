# atip-check

`atip check`: the conformance checker of [ATIP](https://github.com/journeyWorker/atip) (`atip/2`). It drives a built
tool from outside through the driver of a binding and checks the contract. This version has the CLI driver (argv in;
stdout, stderr, exit status and file-system changes out), the HTTP driver (the tool started as a server; each request on
the route the catalog folds it into under `{base}/{surface}`; status, headers, body and file-system changes out) and the
MCP driver (the tool started as an MCP server over stdio; `tools/call` in; the tool result, notifications and
file-system changes out), and compares two bindings of one tool
(parity). It knows nothing about the tool's source or framework. What it reports is evidence for or against a
conformance claim such as "ATIP 2.0 CLI L2" or "ATIP 2.0 MCP L2", never the definition of one. `atip` itself is
ATIP 2.0 CLI L2, and CI checks that claim with `atip check`.

Tools that still speak `atip/1` stay on `atip-check` 0.4.

## Install

The binary is `atip`. It runs on macOS and Linux (it needs a pseudo-terminal and process groups).

```sh
bunx @monotide/atip-check check --help   # npm: prebuilt for macOS arm64, Linux x64 and arm64 (static, any libc)
bun add -g @monotide/atip-check          # npm, installed: the command atip
cargo install atip-check                   # from source, any unix
```

## Use

```sh
atip check --bin target/release/<tool> --fixture atip.fixture.json --level L2
atip check --bin target/release/<tool> --fixture atip.fixture.json --level L2 --deep --json
atip check --bin target/release/<server> --fixture atip.fixture.json --level L2 --binding http --deep
atip check --bin target/release/<server> --fixture atip.fixture.json --level L2 --binding mcp --deep
atip check --bin target/release/<tool> --fixture atip.fixture.json --level L2 --binding cli,mcp --deep
```

`--level` is the claimed level (L0, L1, L2; default the level of the tool's `schema` tree), `--fixture` the tool's
fixture file (the state to build and the requests, as `{operation, arguments}` invocations, that the stateful checks
need), `--binding` the binding to drive (`cli`, the default; `http` or `mcp`, which start `--bin` as the fixture's
`serve.http` or `serve.mcp` entry says; or two of them, comma-separated, for the parity checks of the pair), and
`--deep` runs every check of the level
instead of the interface checks only. `--jobs N` lets a deep run have up to N independent requests running at once,
each in a copy of the state no other running request uses (default: half the processors, at most 4; `--jobs 1` runs one
at a time); the requests that continue another one's state, the timed and terminal runs and the `notRun` operations
still run alone, and the report is the same whatever N is, but for the servers it counts. Over HTTP and MCP a request
that may write has a server of its own and the requests that change nothing share servers; the report says how many
servers were started and how long they took to be ready. A run that waits longer than 10 seconds for an answer says on
stderr which check waits for which operation, and every 60 seconds how far the current check is; `--quiet` writes none
of it. A run that does not meet the level exits 1 with
`LEVEL_FAILED`. The checks,
their strengths and the fixture format are in
[`approaches/checker.md`](https://github.com/journeyWorker/atip/blob/main/approaches/checker.md).

## Describe

```sh
atip schema --json                    # the tree: check, schema and the collection skills; level L2
atip schema check --json              # the operation check: arguments, errors, output, examples
atip schema check --schemas --json    # the JSON Schema of the check report
atip schema --errors --json           # the error registry; --error <CODE>, --warnings, --warning <CODE>
atip skills list                      # the guides for agents, built into the binary (--json for the document)
atip skills get checker               # one guide
```

0.5.0 is the cutover to `atip/2`: operations are `[collection "."] verb` (`skills.list`, `skills.get`), the fixture
names requests as invocations under `operations`, `--contract` is gone (atip/2 has one minor, 2.0), and `--binding`
names the driver: `cli`, `http` or `mcp`, or two of them for parity.

MIT.
