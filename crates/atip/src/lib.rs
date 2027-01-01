//! `atip`: what a tool shares to speak the `atip/2` contract (Agent Transport-Independent Protocol), its core and its
//! CLI, HTTP and MCP bindings.
//!
//! The crate lives in the atip repository next to the spec (`spec/`) and its schemas (`schema/`), and depends on
//! no tool's crate.
//!
//! **Features.** `validate` (off by default) adds the JSON Schema validation of documents and links `jsonschema`. A tool
//! that only builds documents and refuses arguments leaves it off; a checker and every test turn it on.
//!
//! - [`id`]: operation ids `[collection.]verb`, their parts and words; the standard verbs; argument names and their CLI
//!   flags.
//! - [`condition`]: the sixteen conditions, the core codes, a code's condition and `refused`, the registration rule of a
//!   registry row, and [`CodeInfo::of`], which builds a tool's own row from its condition.
//! - [`outcome`]: each binding's outcome signal (ATIP-0011 Table T3, ATIP-0014 Table T3, ATIP-0013 Table T3): the CLI exit status, the HTTP status of a condition and of a
//!   failure (ATIP-0052 Table T12), MCP's `isError`.
//! - [`error`]: the error object [`Error`] with `refused`, a JSON Pointer `field`, a [`Hint`] and `retryAfter`; the
//!   registry rows [`CodeInfo`], [`ReasonInfo`] and [`WarningInfo`]; [`redact`] and [`holds_secret`].
//! - [`step`]: [`Step`] `{operation, arguments}` and its three renderings (ATIP-0034 Table T9, ATIP-0037 Table T9, ATIP-0040 Table T9): argv, an HTTP request folded from
//!   the catalog, a `tools/call` of the tool of its operation's effect.
//! - [`mcp`]: the MCP binding's three tools `read`, `write` and `destructive`, their fixed `tools/list`, the refusal of an
//!   operation called through another tool, `server/discover`, and the Tasks and Skills extensions.
//! - [`http`]: the HTTP binding's route resolution (ATIP-0037 1), the request frame in the order of ATIP-0038 Table T10, the
//!   body read against `input.maxBytes`, and the answer framing: status, headers and problem details; free of any server.
//! - [`envelope`]: [`Envelope`], [`Meta`] with `operation`, `work` and `next`, the stream lines, one compact line.
//! - [`project`]: the catalog of a clap tree: [`Table`] holds what clap does not say (the collections among it),
//!   [`Table::project`] builds the `schema` documents and the [`Catalog`], and the crate supplies the `schema`,
//!   `skills list` and `skills get` commands. [`Table::from_documents`] reads the table of a tool that serves what another
//!   program declared from that program's `schema` documents.
//! - [`constraint`]: the relations a clap command reports, as `constraints`.
//! - [`doc`]: the catalog documents a tool builds (tree, collection, operation with its arguments and `cli` members,
//!   `schemas`).
//! - [`catalog`]: the catalog as its `schema` answers hold it, and what derives from it: the full argument set and
//!   `Input`, the layered query schemas, the projection onto each binding, the `schema` answers, the HTTP routes and
//!   methods, and OpenAPI 3.2.1.
//! - [`query`]: the query profile of a request (ATIP-0031 and ATIP-0032) and the rules on `id` and `parent`, classes (a) to (d) of ATIP-0024 1.1 step 2.
//! - [`schema`]: the contract's JSON Schemas (`schema/`), embedded, and with `validate` their validators.
//! - [`jcs`]: RFC 8785 canonical JSON, the text a plan digest is the SHA-256 of.
//! - [`argv`]: JSON mode, `--json` anywhere before the first `--` (ATIP-0010 1.4), and the refusal of a malformed
//!   command line, read against the catalog before clap (ATIP-0033 2.4 and 2.5).
//! - [`help`]: the command words over the clap tree (`OPERATION_NOT_FOUND`, `OPERATION_REQUIRED`) and `--help --json`
//!   and `--version --json`, refused (ATIP-0035 1.2).
//! - [`input`]: the CLI processing of a request, framing `--input`, the argv document, the merge, the fill and the
//!   validation in the classes of ATIP-0024 1.1 step 2 (ATIP-0034 3.2), without a JSON Schema validator; and the same
//!   validation of an HTTP or MCP body.
//! - [`domain`]: argument domains and their judge (ATIP-0020).
//! - [`cursor`]: paging cursors bound to the operation, its arguments, the resolved context and the caller, and the
//!   next-page step (ATIP-0028 1).
//! - [`plan`]: the plan of a destructive operation, its digest, the preview and commit steps, the gate and the stop
//!   part-way (ATIP-0041 1, ATIP-0002 3.2).
//! - [`idempotency`]: idempotency keys (ATIP-0043 1): the scope, the payload fingerprint, the atomic claim of a [`Store`],
//!   replay, conflict and the release of a refused request's key.
//! - [`fields`]: field selection and the two scopes of projection, and the checks of a `fields` declaration (ATIP-0030,
//!   ATIP-0029 1, ATIP-0032 2).
//! - [`short`]: the short form of a long identifier and what digits given as an argument name (ATIP-0056).
//! - `check` (feature `validate`): the rules of the core and the three bindings that JSON Schema cannot state, over
//!   catalogs, envelopes, streams, input documents and recorded exchanges: what `scripts/check.ts` checks.

pub mod argv;
mod bundle;
pub mod catalog;
#[cfg(feature = "validate")]
pub mod check;
pub mod condition;
pub mod constraint;
pub mod cursor;
pub mod doc;
pub mod domain;
pub mod envelope;
pub mod error;
pub mod fields;
pub mod help;
pub mod http;
pub mod id;
pub mod idempotency;
pub mod input;
pub mod jcs;
mod judge;
pub mod mcp;
pub mod names;
pub mod outcome;
pub mod plan;
pub mod project;
pub mod query;
pub mod schema;
pub mod short;
pub mod step;

pub use argv::{argv_refusal, argv_wants_json, json_mode, set_json_mode, wants_json};
pub use catalog::{Catalog, derive_input};
pub use condition::{
    CORE_CODES, Condition, condition_of, is_finer_input_code, is_refusal, registration_problem,
};
pub use doc::Binding;
pub use envelope::{
    Envelope, Included, Meta, Page, StreamLine, Truncated, Warning, Work, WorkState, line,
    print_line,
};
pub use error::{
    CodeInfo, Error, Hint, ReasonInfo, WarningInfo, count_refusals, find_code, find_warning,
    holds_secret, pointer, redact, refusal_reasons, with_row,
};
pub use help::{json_request, refuse_help, refuse_version, require_operation};
pub use idempotency::{MemoryStore, Store};
pub use input::{Host, Process, Received, Spec};
pub use outcome::{EXIT_FAILED, EXIT_REFUSED, EXIT_SUCCESS, Outcome, failure_status};
pub use plan::{Effect, Plan, PlanDigest, Preview};
pub use project::{ArgRow, Collection, Documents, Op, Problem, Projection, Table};
pub use schema::{CONTRACT, CONTRACT_VERSION};
pub use short::{ShortMatch, match_short, short_form, short_forms};
pub use step::{HttpRequest, Step};
