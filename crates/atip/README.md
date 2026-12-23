# atip

The Rust pieces a tool shares to speak [ATIP](https://github.com/journeyWorker/atip) `atip/2`, the Agent
Transport-Independent Protocol: one transport-free core and its CLI, HTTP and MCP bindings. The crate gives operation
ids (`[collection "."] verb`) and their renderings, the error object with `refused` and its registry rows, the condition
table and each binding's outcome signal (exit status, HTTP status, `isError`), steps `{operation, arguments}` and their
three renderings, the envelope, the projection of a clap tree and a table of collections onto the catalog documents, the
derived `Input` and query schemas, the HTTP routes and OpenAPI 3.2.1, MCP `tools/list`, tasks and the Skills extension,
the refusal of a malformed argv and the CLI `--input` handling, the query profile, idempotency keys, cursors, plan digests,
field projection, domains, and the contract's own JSON Schemas.

```toml
[dependencies]
atip = "0.14"

[dev-dependencies]
# The JSON Schema validators and the document rules (`atip::schema`, `atip::check`), for the tool's tests.
atip = { version = "0.14", features = ["validate"] }
```

`atip::idempotency::run` puts the rules of idempotency keys (ATIP-0043 1) over a `Store`: the work answers with a
`Finish`, `Known`, `Refused` (nothing happened, so the key is free again) or `Unknown`, and the store is settled with
the matching `Settled`, `Released` removing the reservation.

`atip::CONTRACT_VERSION` is the minor of `atip/2` the crate implements (`2.0`). The feature `validate` (off by default)
links `jsonschema`; a tool that only builds documents and refuses arguments leaves it off. A tool that still speaks
`atip/1` stays on `atip = "0.3"`.

The spec (`spec/`), the approaches (`approaches/rust.md` for clap tools) and the changelog are in the
[repository](https://github.com/journeyWorker/atip).

MIT.
