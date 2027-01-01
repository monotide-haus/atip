//! The checks of `atip/2` (approaches/checker.md 6), each written once against the [`Driver`] of the binding, and those
//! of one binding alone against its driver: [`CliDriver`](crate::driver::CliDriver) for the CLI, [`HttpDriver`](crate::driver::HttpDriver) for HTTP, [`McpDriver`](crate::driver::McpDriver) for MCP.
//! A run over two bindings of one tool runs the parity checks alone ([`run_parity`]).
//!
//! A run discovers what the tool says of itself (the level its tree declares, its registries, and from L1 its catalog),
//! then runs the checks of the claimed level in the order of [`CHECKS`], then the checks that judge every document the
//! run saw. Each check owns its pass conditions (approaches/checker.md 2): a finding is reported once, by its owner. The
//! document rules of `atip::check` (ATIP-0001 to ATIP-0003, ATIP-0008, ATIP-0021, ATIP-0028 to ATIP-0032, ATIP-0041 to ATIP-0045) are reused, not restated: [`documents::route`] gives each of their
//! findings to the check that owns its rule.

mod catalog;
mod cli;
mod compare;
mod ctx;
mod documents;
mod entry;
mod exchange;
mod http;
mod input;
mod mcp;
mod parity;

use std::collections::BTreeMap;
use std::rc::Rc;

use atip::Catalog;
use serde_json::{Map, Value};

use crate::driver::{Answer, Driver, Request, State};
use crate::exec::RunError;
use crate::fixture::Fixture;
use crate::report::{CheckResult, Detail, Only, Strength};

pub use ctx::valid_value;
pub use entry::{run, run_parity, run_static_spec};

/// The bindings a check runs on: every one (the core checks, through the driver), one alone, every one but one (a core
/// rule whose form on that binding another check owns), or two at once (parity).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Scope {
    All,
    Only(atip::Binding),
    Except(atip::Binding),
    Parity,
}

/// One check: its id, the lowest level it belongs to, its strength, whether the interface mode runs it, the sections of
/// the contract it enforces, the bindings it runs on, and whether it only advises a tool of `2.0`.
#[derive(Debug, Clone, Copy)]
pub struct Def {
    pub id: &'static str,
    pub level: u8,
    pub strength: Strength,
    pub interface: bool,
    pub rules: &'static [&'static str],
    pub scope: Scope,
    /// Whether `strength` holds from the minor `2.1` alone: for a tool that declares `2.0` the check is a SHOULD.
    pub advises_2_0: bool,
}

impl Def {
    /// The same check, a SHOULD for a tool that declares `2.0`.
    const fn advising_2_0(self) -> Def {
        Def {
            advises_2_0: true,
            ..self
        }
    }

    /// The strength for a tool that declares the contract `minor`.
    pub fn strength_of(&self, minor: &str) -> Strength {
        if self.advises_2_0 && minor == atip::CONTRACT_VERSION {
            Strength::Should
        } else {
            self.strength
        }
    }

    /// The same check, run on `binding` alone.
    const fn on(self, binding: atip::Binding) -> Def {
        Def {
            scope: Scope::Only(binding),
            ..self
        }
    }

    /// The same check, run on every binding but `binding`.
    const fn except(self, binding: atip::Binding) -> Def {
        Def {
            scope: Scope::Except(binding),
            ..self
        }
    }

    /// The same check, run over two bindings at once.
    const fn parity(self) -> Def {
        Def {
            scope: Scope::Parity,
            ..self
        }
    }

    /// Whether the check runs on `binding` alone.
    pub fn runs_on(&self, binding: atip::Binding) -> bool {
        match self.scope {
            Scope::All => true,
            Scope::Only(only) => only == binding,
            Scope::Except(other) => other != binding,
            Scope::Parity => false,
        }
    }

    /// Whether the check runs in a run of `on`: one binding, or two (parity).
    fn runs_in(&self, on: On) -> bool {
        match on {
            On::One(binding) => self.runs_on(binding),
            On::Two => self.scope == Scope::Parity,
        }
    }
}

/// What a run drives: one binding, or two bindings of one tool for parity.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum On {
    One(atip::Binding),
    Two,
}

const CLI: atip::Binding = atip::Binding::Cli;
const HTTP: atip::Binding = atip::Binding::Http;
const MCP: atip::Binding = atip::Binding::Mcp;

const fn def(
    id: &'static str,
    level: u8,
    strength: Strength,
    interface: bool,
    rules: &'static [&'static str],
) -> Def {
    Def {
        id,
        level,
        strength,
        interface,
        rules,
        scope: Scope::All,
        advises_2_0: false,
    }
}

const M: Strength = Strength::Must;
const S: Strength = Strength::Should;

/// Every check, in the order the report lists them.
pub const CHECKS: [Def; 112] = [
    def("L0.envelope", 0, M, true, &["ATIP-0001 1"]),
    def("L0.no-null", 0, M, true, &["ATIP-0001 1.4"]),
    def("L0.compact", 0, M, true, &["ATIP-0001 1"]),
    def(
        "L0.contract",
        0,
        M,
        true,
        &["ATIP-0001 1.5", "ATIP-0004 2.4"],
    ),
    def(
        "L0.outcome",
        0,
        M,
        true,
        &[
            "ATIP-0001 1.2",
            "ATIP-0002 1.3",
            "ATIP-0011 1.1",
            "ATIP-0014 3",
            "ATIP-0013 3.1",
            "ATIP-0013 3.2",
        ],
    ),
    def(
        "L0.error-class",
        0,
        M,
        true,
        &["ATIP-0002 1.2", "ATIP-0002 2.2", "ATIP-0002 5.2"],
    ),
    def(
        "L0.registry",
        0,
        M,
        true,
        &["ATIP-0002 5", "ATIP-0003 1", "ATIP-0002 6"],
    ),
    def("L0.refusal-effects", 0, M, false, &["ATIP-0002 3.1"]),
    def("L0.no-echo", 0, M, false, &["ATIP-0006 1.1"]),
    def(
        "L0.unknown-operation",
        0,
        M,
        true,
        &[
            "ATIP-0002 4.1",
            "ATIP-0001 1.5",
            "ATIP-0001 1.7",
            "ATIP-0002 1.1",
        ],
    ),
    def("L0.unverifiable", 0, M, false, &["ATIP-0002 3.3"]),
    def("L0.step-secrets", 0, M, true, &["ATIP-0006 1.1"]),
    def(
        "L1.unknown-operation",
        1,
        M,
        true,
        &["ATIP-0018 1.2", "ATIP-0033 1.1"],
    ),
    def("L0.bare", 0, M, true, &["ATIP-0002 4.1"]).except(MCP),
    def("L1.bare", 1, M, true, &["ATIP-0018 1.2", "ATIP-0033 1.1"]).except(MCP),
    def(
        "L1.unknown-argument",
        1,
        M,
        true,
        &["ATIP-0024 1.1", "ATIP-0033 2.4"],
    )
    .on(CLI),
    def("L1.version", 1, M, true, &["ATIP-0035 1.1"]).on(CLI),
    def("L1.version-format", 1, S, true, &["ATIP-0035 1.1"]).on(CLI),
    def("L0.text-refusal", 0, M, true, &["ATIP-0010 2.3"]).on(CLI),
    def("L0.json-mode", 0, M, true, &["ATIP-0010 1.4"]).on(CLI),
    def("L0.one-document", 0, M, true, &["ATIP-0010 2.1"]).on(CLI),
    def("L0.stderr", 0, M, true, &["ATIP-0010 2.2"]).on(CLI),
    def("L0.stderr-quiet", 0, S, true, &["ATIP-0010 2.2"]).on(CLI),
    def("L0.no-prompt", 0, M, true, &["ATIP-0010 2.4"]).on(CLI),
    def("L0.no-env-switch", 0, M, false, &["ATIP-0010 1.3"]).on(CLI),
    def(
        "L1.tree",
        1,
        M,
        true,
        &["ATIP-0022 1", "ATIP-0022 3.1", "ATIP-0009 1.2"],
    ),
    def(
        "L1.catalog",
        1,
        M,
        false,
        &[
            "ATIP-0022 1.4",
            "ATIP-0022 7",
            "ATIP-0033 5.2",
            "ATIP-0036 2",
            "ATIP-0047 3",
        ],
    ),
    def(
        "L1.schema-answers",
        1,
        M,
        false,
        &[
            "ATIP-0022 1",
            "ATIP-0022 1.3",
            "ATIP-0022 1.4",
            "ATIP-0022 3.1",
        ],
    ),
    def(
        "L1.names",
        1,
        M,
        true,
        &["ATIP-0018 1.2", "ATIP-0018 1.7", "ATIP-0022 3.1"],
    )
    .advising_2_0(),
    def(
        "L1.verb-shapes",
        1,
        S,
        true,
        &["ATIP-0018 1.5", "ATIP-0018 1.6"],
    ),
    def("L1.no-state", 1, M, false, &["ATIP-0022 2.1"]),
    def("L1.deterministic", 1, S, false, &["ATIP-0022 2.1"]),
    def(
        "L1.collections",
        1,
        M,
        false,
        &["ATIP-0018 1.2", "ATIP-0001 1.5"],
    )
    .except(HTTP),
    def(
        "L0.answers",
        0,
        M,
        false,
        &["ATIP-0001 1.5", "ATIP-0002 1.1"],
    ),
    def(
        "L1.answers",
        1,
        M,
        false,
        &["ATIP-0001 1.5", "ATIP-0021 1.1, 2.1"],
    ),
    def("L0.error-field", 0, M, false, &["ATIP-0002 1.1, 4.3"]),
    def(
        "L1.error-field",
        1,
        M,
        false,
        &["ATIP-0023 1.1", "ATIP-0024 1.1"],
    ),
    def("L1.output-data", 1, M, false, &["ATIP-0022 5.3"]),
    def("L1.examples", 1, M, false, &["ATIP-0022 5.1"]),
    def(
        "L1.not-run",
        1,
        M,
        false,
        &["ATIP-0009 1.4", "ATIP-0022 5.1"],
    ),
    def("L1.input-unknown", 1, M, false, &["ATIP-0024 1.1"]),
    def(
        "L1.input-type",
        1,
        M,
        false,
        &["ATIP-0019 1.1", "ATIP-0024 1.1"],
    ),
    def("L1.input-missing", 1, M, false, &["ATIP-0024 1.1"]),
    def("L1.domains", 1, M, false, &["ATIP-0024 1.1", "ATIP-0020"]),
    def("L1.numbers", 1, M, false, &["ATIP-0019 2"]),
    def("L1.constraints", 1, M, false, &["ATIP-0023 1.1"]),
    def("L1.validators", 1, M, false, &["ATIP-0023 1.1"]),
    def("L1.check-order", 1, M, false, &["ATIP-0024 1.1"]),
    def("L1.steps", 1, M, false, &["ATIP-0021 1.1"]),
    def("L1.paging", 1, M, false, &["ATIP-0028 1"]),
    def("L1.fields", 1, M, false, &["ATIP-0030", "ATIP-0029 1"]),
    def(
        "L1.included",
        1,
        M,
        false,
        &[
            "ATIP-0032 2",
            "ATIP-0032 2.1",
            "ATIP-0032 2.2",
            "ATIP-0032 2.3",
        ],
    )
    .advising_2_0(),
    def("L0.help-schema", 0, M, true, &["ATIP-0035 1.3"]).on(CLI),
    def("L1.help-line", 1, M, true, &["ATIP-0035 1.3"]).on(CLI),
    def("L1.help-length", 1, M, true, &["ATIP-0035 1.5"])
        .on(CLI)
        .advising_2_0(),
    def("L1.help-json", 1, M, true, &["ATIP-0035 1.2"]).on(CLI),
    def(
        "L1.flag-form",
        1,
        M,
        false,
        &["ATIP-0034 1.1", "ATIP-0034 4"],
    )
    .on(CLI),
    def("L1.input-conflict", 1, M, false, &["ATIP-0034 3.2"]).on(CLI),
    def(
        "L1.control-in-document",
        1,
        M,
        false,
        &["ATIP-0019 4.2", "ATIP-0034 3.1"],
    )
    .on(CLI),
    def(
        "L1.input-framing",
        1,
        M,
        false,
        &["ATIP-0033 2.4", "ATIP-0034 1", "ATIP-0034 2"],
    )
    .on(CLI),
    def("L1.input-env", 1, M, false, &["ATIP-0034 3.2"]).on(CLI),
    def(
        "L1.input-dash-values",
        1,
        M,
        false,
        &["ATIP-0034 1.2", "ATIP-0034 2.1"],
    )
    .on(CLI),
    def(
        "L1.argv-grammar",
        1,
        M,
        false,
        &["ATIP-0033 2", "ATIP-0033 3.2"],
    )
    .on(CLI),
    def("L1.malformed-argv", 1, M, false, &["ATIP-0033 2.4"]).on(CLI),
    def("L1.argv-order", 1, M, false, &["ATIP-0033 2.5"]).on(CLI),
    def("L2.help-guide", 2, M, true, &["ATIP-0035 1.3"]).on(CLI),
    def("L2.destructive-preview", 2, M, false, &["ATIP-0041 1.1"]),
    def("L2.destructive-stale", 2, M, false, &["ATIP-0041 1.3"]),
    def("L2.destructive-half", 2, M, false, &["ATIP-0041 1.3"]),
    def("L2.destructive-commit", 2, M, false, &["ATIP-0041 1.3"]),
    def(
        "L2.destructive-key",
        2,
        M,
        false,
        &["ATIP-0043 1", "ATIP-0041 1.2"],
    ),
    def("L2.dry-run", 2, M, false, &["ATIP-0042 1"]),
    def("L2.dry-run-key", 2, M, false, &["ATIP-0043 1"]),
    def("L1.idempotency", 1, M, false, &["ATIP-0008 3.1"]),
    def(
        "L2.idempotency-key",
        2,
        M,
        false,
        &["ATIP-0043 1", "ATIP-0047 2.5"],
    ),
    def("L2.work", 2, M, false, &["ATIP-0044 1"]),
    def(
        "L2.stream",
        2,
        M,
        false,
        &[
            "ATIP-0045 1",
            "ATIP-0045 1.1",
            "ATIP-0048 1",
            "ATIP-0054 1.1",
        ],
    ),
    def("L2.stream-resume", 2, M, false, &["ATIP-0045 1.4"]),
    def("L2.batch", 2, M, false, &["ATIP-0047 1.2, 2"]).on(CLI),
    def("L2.skills", 2, M, false, &["ATIP-0046 1", "ATIP-0035 3"]),
    def(
        "L2.guide-commands",
        2,
        M,
        false,
        &["ATIP-0046 1.2", "ATIP-0035 3"],
    ),
    def("L1.search", 1, S, false, &["ATIP-0026 1.1"]),
    def("L0.effects", 0, M, false, &["ATIP-0008 1.1", "ATIP-0008 2"]),
    def(
        "L0.http-status",
        0,
        M,
        true,
        &["ATIP-0014 3", "ATIP-0014 4"],
    )
    .on(HTTP),
    def(
        "L0.http-content-type",
        0,
        M,
        true,
        &["ATIP-0014 1.1", "ATIP-0015 1.1", "ATIP-0016 1"],
    )
    .on(HTTP),
    def("L0.http-method", 0, M, true, &["ATIP-0038 1 step 4"]).on(HTTP),
    def(
        "L1.http-method",
        1,
        M,
        true,
        &["ATIP-0037 2.2", "ATIP-0037 2.3", "ATIP-0052 1.2"],
    )
    .on(HTTP),
    def("L0.http-media-type", 0, M, true, &["ATIP-0038 1 step 6"]).on(HTTP),
    def("L0.http-query", 0, M, true, &["ATIP-0038 1 step 7"]).on(HTTP),
    def(
        "L0.http-authentication",
        0,
        M,
        true,
        &[
            "ATIP-0017 1.1",
            "ATIP-0017 2.1",
            "ATIP-0017 2.2",
            "ATIP-0038 1 steps 1, 3 and 5",
            "ATIP-0038 1.3",
        ],
    )
    .on(HTTP),
    def("L1.http-authentication", 1, M, true, &["ATIP-0052 1.2"]).on(HTTP),
    def(
        "L0.http-too-large",
        0,
        M,
        false,
        &["ATIP-0019 6.1", "ATIP-0038 1 step 9", "ATIP-0038 2"],
    )
    .on(HTTP),
    def("L0.http-body", 0, M, true, &["ATIP-0038 1 step 10"]).on(HTTP),
    def(
        "L0.http-order",
        0,
        M,
        false,
        &["ATIP-0038 1 steps 1, 3, 4, 6, 7, 9 and 10"],
    )
    .on(HTTP),
    def(
        "L1.http-request",
        1,
        M,
        true,
        &["ATIP-0037 2.1", "ATIP-0037 3.3"],
    )
    .on(HTTP),
    def(
        "L1.http-openapi",
        1,
        M,
        false,
        &["ATIP-0052 1.1", "ATIP-0052 1.2"],
    )
    .on(HTTP),
    def(
        "L1.generator-schemas",
        1,
        S,
        false,
        &["ATIP-0052 1.1 step 5"],
    )
    .on(HTTP),
    def("L2.http-accepted", 2, M, false, &["ATIP-0051 1.1"]).on(HTTP),
    def(
        "L2.http-sse",
        2,
        M,
        false,
        &["ATIP-0050 1.1", "ATIP-0050 1.2"],
    )
    .on(HTTP),
    def(
        "L1.mcp-tools-list",
        1,
        M,
        true,
        &["ATIP-0040 4.1", "ATIP-0040 4.2"],
    )
    .on(MCP),
    def(
        "L0.mcp-result",
        0,
        M,
        true,
        &["ATIP-0013 1", "ATIP-0013 2", "ATIP-0013 3.1"],
    )
    .on(MCP),
    def(
        "L1.mcp-unknown-tool",
        1,
        M,
        true,
        &["ATIP-0040 1.2", "ATIP-0013 3.1"],
    )
    .on(MCP),
    def("L0.mcp-no-prompt", 0, M, true, &["ATIP-0012 1.1"]).on(MCP),
    def(
        "L0.mcp-revision",
        0,
        M,
        true,
        &[
            "ATIP-0012 1.1",
            "ATIP-0012 2.1",
            "ATIP-0012 2.2",
            "ATIP-0012 2.4",
        ],
    )
    .on(MCP),
    def("L0.mcp-discover", 0, M, true, &["ATIP-0012 3.1"]).on(MCP),
    def(
        "L1.mcp-discover",
        1,
        M,
        true,
        &["ATIP-0040 3.1", "ATIP-0012 3.1"],
    )
    .on(MCP),
    def(
        "L1.mcp-resolution",
        1,
        M,
        false,
        &[
            "ATIP-0039 1.1",
            "ATIP-0040 1.4",
            "ATIP-0039 2.1",
            "ATIP-0024 1.1",
            "ATIP-0019 6.1",
        ],
    )
    .on(MCP),
    def("L2.mcp-progress", 2, M, false, &["ATIP-0054 1.2"]).on(MCP),
    def(
        "L2.mcp-tasks",
        2,
        M,
        false,
        &["ATIP-0055 1.1", "ATIP-0055 2", "ATIP-0055 3.1"],
    )
    .on(MCP),
    def(
        "L2.mcp-skills",
        2,
        M,
        false,
        &["ATIP-0053 1", "ATIP-0053 2.1", "ATIP-0040 3.1"],
    )
    .on(MCP),
    def(
        "L1.parity-catalog",
        1,
        M,
        true,
        &["ATIP-0025 1.1", "ATIP-0025 2.1"],
    )
    .parity(),
    def("L1.parity-answers", 1, M, false, &["ATIP-0025 1.1"]).parity(),
];

/// The definition of the check `id`.
///
/// # Panics
/// When `id` is no check: a bug of this build, which names checks by literals.
pub fn find(id: &str) -> &'static Def {
    CHECKS
        .iter()
        .find(|check| check.id == id)
        .unwrap_or_else(|| panic!("{id} is no check"))
}

/// What one check found so far.
#[derive(Debug, Default)]
struct Verdict {
    failed: bool,
    unprovided: bool,
    /// `unsupported` or `entailed`, when nothing failed or is missing.
    state: Option<CheckResult>,
    findings: Vec<Detail>,
    notes: Vec<String>,
    skipped: Vec<String>,
    /// Whether the check judged anything at all.
    judged: bool,
}

/// The registry the run knows: from the tool's `schema` answers, else from the fixture.
#[derive(Debug, Clone, Default)]
pub struct Known {
    /// The rows of the error registry, as JSON (`{code, refused, retryable, reasons?}`).
    pub errors: Option<Vec<Value>>,
    /// The codes of the warning registry.
    pub warnings: Option<Vec<String>>,
}

impl Known {
    /// The row of `code`.
    pub fn row(&self, code: &str) -> Option<&Value> {
        self.errors
            .as_ref()
            .and_then(|rows| rows.iter().find(|row| row["code"] == code))
    }
}

/// A run in progress.
pub struct Ctx<'a> {
    driver: Box<dyn Driver + 'a>,
    /// The binding the driver speaks.
    pub binding: atip::Binding,
    /// What the run drives: this binding, or it and another one (parity).
    on: On,
    pub fixture: &'a Fixture,
    pub level: u8,
    pub deep: bool,
    /// The checks and the operations the run was asked for; nothing when it is asked for all of the level.
    only: Only,
    /// The catalog of the tool's `schema` answers (from L1; a partial one in interface mode).
    pub catalog: Option<Catalog>,
    pub known: Known,
    /// Every answer of the run, in order.
    pub answers: Vec<Rc<Answer>>,
    /// The answers of the `schema` requests of discovery, with their arguments.
    pub schema_answers: Vec<SchemaAnswer>,
    /// Whether the catalog's tree was completed from the collection documents (ATIP-0022 3.1): the order of its
    /// operations across collections is then not the tool's.
    pub completed_tree: bool,
    /// Whether a `TIMEOUT` answered `504` by a tool that declares `2.1` has been reported.
    pub told_timeout_504: bool,
    verdicts: BTreeMap<&'static str, Verdict>,
    /// The tool's name, from its envelopes.
    pub tool: String,
    /// The executable's file name.
    pub executable: String,
}

impl std::fmt::Debug for Ctx<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Ctx")
            .field("level", &self.level)
            .field("deep", &self.deep)
            .finish_non_exhaustive()
    }
}

type Res<T> = Result<T, RunError>;

/// The arguments of a `schema` request and its answer.
type SchemaAnswer = (Map<String, Value>, Rc<Answer>);

/// The `kind` of a finding of `id`: its name without the level.
fn kind_of(id: &str) -> &'static str {
    let name = id.split_once('.').map_or(id, |(_, name)| name);
    CHECKS
        .iter()
        .find(|check| check.id == id)
        .map_or("finding", |check| &check.id[check.id.len() - name.len()..])
}

/// The level `L0`, `L1` or `L2` as its rank.
fn rank(level: &str) -> u8 {
    match level {
        "L1" => 1,
        "L2" => 2,
        _ => 0,
    }
}

/// A request in the state the run's mode gives the read-only requests: the shared copy in interface mode.
pub fn plain(ctx: &Ctx<'_>, request: Request) -> Request {
    if ctx.deep {
        request
    } else {
        request.in_state(State::Shared)
    }
}

#[cfg(test)]
mod tests {
    use super::{CHECKS, find, kind_of};

    #[test]
    fn every_check_has_one_id_a_kind_and_rules() {
        let mut ids: Vec<&str> = CHECKS.iter().map(|check| check.id).collect();
        ids.sort_unstable();
        ids.dedup();
        assert_eq!(ids.len(), CHECKS.len());
        for check in &CHECKS {
            assert!(!check.rules.is_empty(), "{}", check.id);
            assert!(
                check.id.starts_with(&format!("L{}.", check.level)),
                "{}",
                check.id
            );
        }
        assert_eq!(kind_of("L1.input-type"), "input-type");
        assert_eq!(find("L0.bare").level, 0);
    }
}
