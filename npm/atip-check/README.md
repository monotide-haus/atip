# @monotide/atip-check

`atip check`: the conformance checker of [ATIP](https://github.com/journeyWorker/atip) (`atip/2`), the Agent Transport-Independent
Protocol. It runs a built binary and checks the contract from outside, through the driver of a binding: the command line, HTTP or MCP. What it reports is evidence for or against a conformance claim, never the definition of
one. `atip` itself is an ATIP 2.0 CLI L2 tool: `atip schema --json` describes its operations, arguments and error codes, and
`atip skills list` and `atip skills get <ID>` print its guides.

```sh
bunx @monotide/atip-check check --bin target/release/<tool> --fixture atip.fixture.json --level L2
bun add -g @monotide/atip-check     # or npm install -g; then: atip check ...
```

The package's command is `atip`. It installs a prebuilt binary for macOS arm64, Linux x64 or Linux arm64 as an
optional dependency, and `atip` runs it with your arguments and exit status. The Linux binaries are static (musl):
no glibc requirement, any distribution. On another unix, build it from source with `cargo install atip-check`. Its
version is the version of the Rust crate
[`atip-check`](https://crates.io/crates/atip-check).

The checks, their strengths and the fixture format are in
[`approaches/checker.md`](https://github.com/journeyWorker/atip/blob/main/approaches/checker.md).

MIT.
