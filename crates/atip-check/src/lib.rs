//! `atip check`: drive a built tool from outside and check the `atip/2` contract.
//!
//! The checks talk to the tool through a driver of its binding (`driver`): a request `{operation, arguments}` in, the
//! answer and the facts of the transport out. The CLI driver feeds argv to the binary and reads its stdout, stderr, exit
//! status and the files it changes; the HTTP driver starts it as a server and reads the status, the headers
//! and the body of each request the catalog's routes fold a step into (`{base}/{surface}/…`, ATIP-0037 4); the MCP
//! driver starts it as an MCP server and reads its tool results. The checker knows nothing of the tool's source or of
//! the framework it is built with. Its own command line follows the contract at L2 (ATIP 2.0 CLI L2), so it is checked
//! by itself.
//!
//! - [`checks`]: the checks of levels L0 to L2 (approaches/checker.md 6).
//! - [`driver`]: the driver interface, the CLI driver, the HTTP driver and the MCP driver.
//! - [`exec`]: running the binary in a fresh copy of the fixture state.
//! - [`wire`]: HTTP/1.1 on the wire, one request per connection, for the HTTP driver.
//! - [`fixture`]: the fixture file, its requests `{operation, arguments}`.
//! - [`snapshot`], [`glob`]: the files under a directory, before and after, and the paths a read may change.
//! - [`report`]: one entry per check, and whether the level is met.
//! - [`shard`]: the part of the operations one run of a split deep run probes.
//! - [`progress`]: the lines on stderr that say what a run waits on.
//! - [`cli`], [`output`], [`app`]: the command line, what it answers, and the run.
//! - [`spec`]: `atip schema`, the self-description of `atip` itself, projected from the clap tree of [`cli`].
//! - [`guides`]: `atip skills list` and `atip skills get <ID>`, the guides built into the binary.

pub mod app;
pub mod checks;
pub mod cli;
pub mod driver;
pub mod exec;
pub mod fixture;
pub mod glob;
pub mod guides;
pub mod output;
mod platform;
pub mod progress;
pub mod report;
pub mod shard;
pub mod snapshot;
pub mod spec;
pub mod wire;
