//! The checks of `atip/2` (approaches/checker.md 6), each written once against the [`Driver`] of the binding, and those
//! of one binding alone against its driver: [`CliDriver`] for the CLI, [`HttpDriver`] for HTTP, [`McpDriver`] for MCP.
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
mod documents;
mod exchange;
mod http;
mod input;
mod mcp;
mod parity;

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;
use std::rc::Rc;

use serde_json::{Map, Value, json};

use atip::{Catalog, Error};

use crate::app::{Stage, run_failure};
use crate::driver::{Answer, CliDriver, Driver, HttpDriver, McpDriver, Request, State};
use crate::exec::RunError;
use crate::fixture::Fixture;
use crate::progress;
use crate::report::{Check, CheckResult, Detail, Mode, Only, Report, Servers, Strength};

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
/// the contract it enforces, and the bindings it runs on.
#[derive(Debug, Clone, Copy)]
pub struct Def {
    pub id: &'static str,
    pub level: u8,
    pub strength: Strength,
    pub interface: bool,
    pub rules: &'static [&'static str],
    pub scope: Scope,
}

impl Def {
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

/// The checks that judge the answers other checks ask for: a run that names one makes every request of the level.
const JUDGES_EVERY_ANSWER: [&str; 23] = [
    "L0.envelope",
    "L0.no-null",
    "L0.compact",
    "L0.contract",
    "L0.outcome",
    "L0.error-class",
    "L0.registry",
    "L0.refusal-effects",
    "L0.no-echo",
    "L0.step-secrets",
    "L0.text-refusal",
    "L0.json-mode",
    "L0.one-document",
    "L0.stderr",
    "L0.stderr-quiet",
    "L0.answers",
    "L1.answers",
    "L0.error-field",
    "L1.error-field",
    "L1.output-data",
    "L0.http-status",
    "L0.http-content-type",
    "L0.mcp-result",
];

/// The checks whose requests the check `id` rests on: where one of them fails, `id` has nothing to judge, so a run that
/// names `id` runs and reports them too.
fn rests_on(id: &str) -> &'static [&'static str] {
    match id {
        "L0.http-order" => &[
            "L0.http-method",
            "L0.http-media-type",
            "L0.http-query",
            "L0.http-body",
            "L0.http-authentication",
            "L0.http-too-large",
        ],
        "L2.destructive-stale" | "L2.destructive-half" | "L2.destructive-commit" => {
            &["L2.destructive-preview"]
        }
        "L2.guide-commands" => &["L2.skills"],
        "L2.http-accepted" => &["L2.work"],
        "L2.http-sse" => &["L2.stream"],
        _ => &[],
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
    }
}

const M: Strength = Strength::Must;
const S: Strength = Strength::Should;

/// Every check, in the order the report lists them.
pub const CHECKS: [Def; 105] = [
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
    def(
        "L1.domains",
        1,
        M,
        false,
        &["ATIP-0024 1.1", "ATIP-0020", "ATIP-0019 2"],
    ),
    def("L1.constraints", 1, M, false, &["ATIP-0023 1.1"]),
    def("L1.validators", 1, M, false, &["ATIP-0023 1.1"]),
    def("L1.check-order", 1, M, false, &["ATIP-0024 1.1"]),
    def("L1.steps", 1, M, false, &["ATIP-0021 1.1"]),
    def("L1.paging", 1, M, false, &["ATIP-0028 1"]),
    def("L1.fields", 1, M, false, &["ATIP-0030", "ATIP-0029 1"]),
    def("L0.help-schema", 0, M, true, &["ATIP-0035 1.3"]).on(CLI),
    def("L1.help-line", 1, M, true, &["ATIP-0035 1.3"]).on(CLI),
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

impl<'a> Ctx<'a> {
    /// Whether the run runs the check `id` on its binding: one it was asked for, whatever its level; else one at the claimed
    /// level or below, and in interface mode only an interface check.
    pub fn runs(&self, id: &str) -> bool {
        if self.only.checks.is_empty() {
            return self.in_level(id);
        }
        let def = find(id);
        // a named check that judges every answer has those of its own level to judge, on a run of a lower one too
        let every = self
            .only
            .checks
            .iter()
            .filter(|named| JUDGES_EVERY_ANSWER.contains(&named.as_str()))
            .map(|named| find(named).level.max(self.level))
            .max();
        def.runs_in(self.on) && (self.names(id) || every.is_some_and(|level| def.level <= level))
    }

    /// Whether a run asked for everything runs the check `id`.
    pub fn in_level(&self, id: &str) -> bool {
        let def = find(id);
        def.runs_in(self.on) && def.level <= self.level && (self.deep || def.interface)
    }

    /// Whether the run was asked for the check `id`, or for one that rests on it.
    fn names(&self, id: &str) -> bool {
        self.only
            .checks
            .iter()
            .any(|named| named == id || rests_on(named).contains(&id))
    }

    /// Whether the run was asked for something that the documents of the tool's operations say, whatever the level.
    pub fn asks_the_catalog(&self) -> bool {
        !self.only.operations.is_empty() || self.only.checks.iter().any(|id| find(id).level > 0)
    }

    /// The operations the run was asked for alone; none when it probes them all.
    pub fn asked_operations(&self) -> &[String] {
        &self.only.operations
    }

    /// The contract minor the tool declares (ATIP-0004 2.4): the `meta.contractVersion` of its tree where that is a minor
    /// of `atip/2`, else `2.0`.
    pub fn minor(&self) -> &'static str {
        self.schema_answers
            .first()
            .and_then(|(_, answer)| answer.meta()["contractVersion"].as_str())
            .and_then(|declared| {
                atip::schema::MINORS
                    .into_iter()
                    .find(|minor| *minor == declared)
            })
            .unwrap_or(atip::CONTRACT_VERSION)
    }

    /// [`Ctx::runs`], and when it holds, the progress lines name `id` from here on.
    pub(crate) fn begins(&self, id: &'static str) -> bool {
        let runs = self.runs(id);
        if runs {
            progress::check(id);
        }
        runs
    }

    /// [`Ctx::begins`] for checks that share their requests: whether the run runs any of `ids`.
    pub(crate) fn begins_any(&self, ids: &[&'static str]) -> bool {
        ids.iter().copied().any(|id| self.begins(id))
    }

    fn verdict(&mut self, id: &'static str) -> &mut Verdict {
        self.verdicts.entry(find(id).id).or_default()
    }

    /// Records that `id` judged something (and found it right).
    pub fn judged(&mut self, id: &'static str) {
        self.verdict(id).judged = true;
    }

    /// Whether `id` judged anything: a check whose subject the run never met has passed nothing.
    pub fn was_judged(&self, id: &str) -> bool {
        self.verdicts.get(id).is_some_and(|verdict| verdict.judged)
    }

    /// A failure of `id`.
    pub fn fail(&mut self, id: &'static str, detail: Detail) {
        let verdict = self.verdict(id);
        verdict.failed = true;
        verdict.judged = true;
        verdict.findings.push(detail);
    }

    /// A failure of `id` seen in `answer`.
    pub fn fail_at(&mut self, id: &'static str, answer: &Answer, message: impl Into<String>) {
        let detail = answer.detail(kind_of(id), message);
        self.fail(id, detail);
    }

    /// Whether the tool has a value for `argument` when a request leaves it out: the fixture's environment holds its
    /// `cli.env`, which only a command line reads (ATIP-0034 3.2 step 4).
    pub fn fills(&self, argument: &Value) -> bool {
        let variable = &argument["cli"]["env"];
        self.binding == CLI
            && self
                .fixture
                .env
                .iter()
                .any(|(name, _)| *variable == name.as_str())
    }

    /// A missing fixture entry, or a listed request refused for want of state, for `id`.
    pub fn unprovided(&mut self, id: &'static str, detail: Detail) {
        let verdict = self.verdict(id);
        verdict.unprovided = true;
        verdict.findings.push(detail);
    }

    /// `id` is `unsupported` or `entailed` unless something fails or is missing.
    pub fn set(&mut self, id: &'static str, state: CheckResult) {
        self.verdict(id).state = Some(state);
    }

    /// A fact `id` found that changes no result.
    pub fn note(&mut self, id: &'static str, note: impl Into<String>) {
        let note = note.into();
        let verdict = self.verdict(id);
        if !verdict.notes.contains(&note) {
            verdict.notes.push(note);
        }
    }

    /// A run that `id` did not make: of a `notRun` operation, of a write the fixture lists no request of, or of a probe no
    /// request takes.
    pub fn skip(&mut self, id: &'static str, what: impl Into<String>) {
        let what = what.into();
        let verdict = self.verdict(id);
        if !verdict.skipped.contains(&what) {
            verdict.skipped.push(what);
        }
    }

    fn record(&mut self, answer: &Rc<Answer>) {
        if self.tool.is_empty()
            && let Some(tool) = answer.meta()["tool"].as_str()
        {
            self.tool = tool.to_string();
        }
        self.answers.push(Rc::clone(answer));
        if let Some(later) = &answer.later {
            self.answers.push(Rc::new(later.as_ref().clone()));
        }
    }

    /// Sends `request` through the driver.
    pub fn send(&mut self, request: &Request) -> Res<Rc<Answer>> {
        progress::queued(std::slice::from_ref(request));
        let answer = self.driver.send(request)?;
        self.record(&answer);
        Ok(answer)
    }

    /// Sends each of `requests` as [`Ctx::send`] does, as many at once as the run allows.
    pub fn send_many(&mut self, requests: &[Request]) -> Res<Vec<Rc<Answer>>> {
        progress::queued(requests);
        let answers = self.driver.send_many(requests)?;
        for answer in &answers {
            self.record(answer);
        }
        Ok(answers)
    }

    /// Sends `request` in the copy `earlier` ran in (kept).
    pub fn send_after(&mut self, earlier: &Answer, request: &Request) -> Res<Rc<Answer>> {
        progress::queued(std::slice::from_ref(request));
        let answer = self.driver.send_after(earlier, request)?;
        self.record(&answer);
        Ok(answer)
    }

    /// Sends `requests` at once in one copy: the one `after` ran in (kept), or else a fresh one.
    pub fn send_together(
        &mut self,
        after: Option<&Answer>,
        requests: &[Request],
    ) -> Res<Vec<Rc<Answer>>> {
        progress::queued(requests);
        let answers = self.driver.send_together(after, requests)?;
        for answer in &answers {
            self.record(answer);
        }
        Ok(answers)
    }

    /// Keeps the copy `answer` ran in for a request that continues it.
    pub fn keep(&mut self, answer: &Answer) {
        self.driver.keep(answer);
    }

    /// Whether the run's binding can carry `request` to its operation ([`crate::driver::Driver::carries`]).
    ///
    /// # Errors
    /// Why it cannot.
    pub fn carries(&self, request: &Request) -> Result<(), String> {
        self.driver.carries(request)
    }

    /// What breaks the binding's outcome rule in `answer` (ATIP-0011 Table T3, ATIP-0014 Table T3, ATIP-0013 Table T3).
    pub fn outcome_problems(&self, answer: &Answer) -> Vec<String> {
        self.driver.outcome_problems(answer)
    }

    /// The CLI driver, for the checks of the CLI binding.
    ///
    /// # Panics
    /// When the run's driver is not the CLI one: the CLI checks run only on the CLI binding.
    pub fn cli(&mut self) -> &mut CliDriver {
        self.driver
            .cli()
            .expect("the CLI checks run on the CLI binding")
    }

    /// The HTTP driver, for the checks of the HTTP binding.
    ///
    /// # Panics
    /// When the run's driver is not the HTTP one: the HTTP checks run only on the HTTP binding.
    pub fn http(&mut self) -> &mut HttpDriver {
        self.driver
            .http()
            .expect("the HTTP checks run on the HTTP binding")
    }

    /// The MCP driver, for the checks of the MCP binding.
    ///
    /// # Panics
    /// When the run's driver is not the MCP one: the MCP checks run only on the MCP binding.
    pub fn mcp(&mut self) -> &mut McpDriver {
        self.driver
            .mcp()
            .expect("the MCP checks run on the MCP binding")
    }

    /// Gives the driver the catalog discovery read.
    pub fn set_catalog(&mut self, catalog: &Catalog) {
        progress::catalog(|| {
            catalog
                .operation_ids()
                .into_iter()
                .map(str::to_string)
                .collect()
        });
        self.driver.set_catalog(catalog);
    }

    /// Records an answer a driver of one binding gave outside [`Ctx::send`].
    pub fn seen(&mut self, answer: &Rc<Answer>) {
        self.record(answer);
    }

    /// The operation document of `id`, from the catalog.
    pub fn op(&self, id: &str) -> Option<&Value> {
        self.catalog
            .as_ref()
            .and_then(|catalog| catalog.operation(id))
    }

    /// The full argument set of the operation `id`.
    pub fn arguments(&self, id: &str) -> Vec<Value> {
        match (self.catalog.as_ref(), self.op(id)) {
            (Some(catalog), Some(op)) => catalog.full_arguments(op),
            _ => Vec::new(),
        }
    }

    /// The operation ids the run probes, in tree order: those it was asked for, else every one of the catalog.
    pub fn operation_ids(&self) -> Vec<String> {
        let mut ids = self.catalog_ids();
        if !self.only.operations.is_empty() {
            ids.retain(|id| self.only.operations.contains(id));
        }
        ids
    }

    /// The operation ids of the catalog, in tree order.
    pub fn catalog_ids(&self) -> Vec<String> {
        self.catalog.as_ref().map_or_default(|catalog| {
            catalog
                .operation_ids()
                .into_iter()
                .map(str::to_string)
                .collect()
        })
    }

    /// The effect of the operation `id` (`read` when the catalog does not say).
    pub fn effect(&self, id: &str) -> String {
        self.op(id)
            .and_then(|op| op["effect"].as_str())
            .unwrap_or("read")
            .to_string()
    }

    /// The arguments of the first request the fixture lists of the operation `id`: its first `ok`, else its first `preview`,
    /// else the start of its accepted work. A write is sent only as the fixture lists it.
    pub fn listed(&self, id: &str) -> Option<Map<String, Value>> {
        let entries = self.fixture.entries(id);
        entries
            .ok
            .first()
            .or_else(|| entries.preview.first())
            .or_else(|| entries.asynchronous.as_ref().map(|a| &a.start))
            .map(|invocation| invocation.arguments.clone())
    }

    /// The first declared example of the operation `id` when it is a `read`: what a check may send without the fixture
    /// listing it. A write has none: the copied state does not hold all that its example may reach.
    pub fn read_example(&self, id: &str) -> Option<&Map<String, Value>> {
        if self.effect(id) != "read" {
            return None;
        }
        self.op(id)?["examples"].get(0)?.as_object()
    }

    /// The operations the generated requests may run, each with a complete input document to change: every `read`
    /// operation (with the arguments of its first fixture request, else its first example) and every other operation the
    /// fixture lists a request of. A `notRun` operation, which does not end, is left out.
    pub fn covered(&self) -> Vec<(String, Map<String, Value>)> {
        let mut out = Vec::new();
        for id in self.operation_ids() {
            if self.fixture.is_not_run(&id) {
                continue;
            }
            let base = self.listed(&id).or_else(|| self.read_example(&id).cloned());
            if let Some(base) = base {
                out.push((id, base));
            }
        }
        out
    }

    /// The `write` and `destructive` operations no fixture request covers: generated requests never run them.
    pub fn unlisted_writes(&self) -> Vec<String> {
        let covered: BTreeSet<String> = self.covered().into_iter().map(|(id, _)| id).collect();
        self.operation_ids()
            .into_iter()
            .filter(|id| self.effect(id) != "read" && !covered.contains(id))
            .collect()
    }

    /// The probe request: the fixture's, else (from L1) `schema` with no arguments.
    pub fn probe(&self) -> Option<Request> {
        match &self.fixture.probe {
            Some(probe) => Some(Request::step(&probe.step())),
            None => self
                .catalog
                .as_ref()
                .map(|_| Request::new("schema", Map::new())),
        }
    }

    /// The tool's name: `meta.tool` of its envelopes, else the executable's file name.
    pub fn tool_name(&self) -> &str {
        if self.tool.is_empty() {
            &self.executable
        } else {
            &self.tool
        }
    }

    /// Judges a request the fixture lists to succeed: `true` when it did. A refusal with a code of the stateless steps
    /// (ATIP-0024 1.1 steps 1 to 3) fails `id`; another refusal is the state or environment the fixture did not give, so `id` is
    /// `unprovided`, naming the code.
    pub fn listed_ok(&mut self, id: &'static str, answer: &Answer) -> bool {
        if answer.succeeded() {
            return true;
        }
        let code = answer.code().unwrap_or_default().to_string();
        if answer.refused() && !self.is_stateless_code(answer) {
            let detail = answer
                .detail(
                    "refused-precondition",
                    format!(
                        "{} was refused with {code}: the fixture's state or environment does not give it what it needs",
                        answer.describe()
                    ),
                )
                .with_code(code);
            self.unprovided(id, detail);
        } else {
            self.fail_at(
                id,
                answer,
                format!(
                    "{} is listed to succeed and answered {}",
                    answer.describe(),
                    answer.outcome_words()
                ),
            );
        }
        false
    }

    /// Whether `answer`'s refusal comes from a stateless step: an input code, or a code the operation declares on a
    /// constraint or a validator.
    pub fn is_stateless_code(&self, answer: &Answer) -> bool {
        let Some(code) = answer.code() else {
            return false;
        };
        if code.starts_with("INPUT_") || code.starts_with("OPERATION_") {
            return true;
        }
        let Some(op) = answer.operation.as_deref().and_then(|id| self.op(id)) else {
            return false;
        };
        ["constraints", "validators"].iter().any(|member| {
            op[member]
                .as_array()
                .is_some_and(|items| items.iter().any(|item| item["code"] == code))
        })
    }
}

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

/// A value of the argument `argument` that its type and domain accept and that is not its default (ATIP-0023 1.1: a
/// default is not given), from the documents `seen` give it, else made up: what a generated request gives an argument
/// it has to add.
pub fn valid_value(argument: &Value, seen: &[&Map<String, Value>]) -> Option<Value> {
    let name = atip::catalog::name_of(argument);
    let wrap = |value: Value| {
        if atip::catalog::is_repeatable(argument) && value != json!(true) {
            json!([value])
        } else {
            value
        }
    };
    let differs = |value: &Value| !atip::catalog::is_default(argument, value);
    if let Some(value) = seen
        .iter()
        .filter_map(|document| document.get(name))
        .find(|value| differs(value))
    {
        return Some(value.clone());
    }
    let domain = &argument["domain"];
    let value = match atip::catalog::value_type_of(argument) {
        "boolean" => json!(true),
        "enum" => argument["possibleValues"]
            .as_array()?
            .iter()
            .find(|value| differs(&wrap((*value).clone())))?
            .clone(),
        "integer" | "number" => {
            let low = domain["minimum"]
                .as_i64()
                .or_else(|| domain["exclusiveMinimum"].as_i64().map(|low| low + 1))
                .unwrap_or(1);
            let high = domain["maximum"]
                .as_i64()
                .or_else(|| domain["exclusiveMaximum"].as_i64().map(|high| high - 1))
                .unwrap_or(i64::MAX);
            [low, low + 1]
                .into_iter()
                .find(|value| *value <= high && differs(&wrap(json!(value))))
                .map(Value::from)?
        }
        "string" | "path" => {
            if domain["pattern"].is_string() {
                return None;
            }
            ["x", "y"]
                .into_iter()
                .find(|value| differs(&wrap(json!(value))))
                .map(Value::from)?
        }
        _ => return None,
    };
    Some(wrap(value))
}

/// The driver of `binding` over `bin` with `fixture`.
fn driver<'a>(
    bin: &Path,
    fixture: &Fixture,
    binding: atip::Binding,
    mode: Mode,
    jobs: usize,
) -> Result<Box<dyn Driver + 'a>, Error> {
    let preparing = |error| run_failure(error, Stage::Preparing);
    Ok(match binding {
        atip::Binding::Cli if mode == Mode::Static => {
            Box::new(CliDriver::new_static(bin, fixture, jobs).map_err(preparing)?)
        }
        atip::Binding::Cli => Box::new(CliDriver::new(bin, fixture, jobs).map_err(preparing)?),
        atip::Binding::Http => Box::new(HttpDriver::new(bin, fixture, jobs).map_err(preparing)?),
        atip::Binding::Mcp => Box::new(McpDriver::new(bin, fixture, jobs).map_err(preparing)?),
    })
}

/// Zero-process driver used when `--static --spec <FILE>` reads a checked-in spec file directly.
struct NullDriver(atip::Binding);

impl Driver for NullDriver {
    fn binding(&self) -> atip::Binding {
        self.0
    }
    fn send(&mut self, _request: &Request) -> Result<std::rc::Rc<Answer>, RunError> {
        Err(RunError::Fixture(
            "static --spec mode never sends requests to a binary".to_string(),
        ))
    }
    fn send_many(&mut self, _requests: &[Request]) -> Result<Vec<std::rc::Rc<Answer>>, RunError> {
        Err(RunError::Fixture(
            "static --spec mode never sends requests to a binary".to_string(),
        ))
    }
    fn send_after(
        &mut self,
        _earlier: &Answer,
        _request: &Request,
    ) -> Result<std::rc::Rc<Answer>, RunError> {
        Err(RunError::Fixture(
            "static --spec mode never sends requests to a binary".to_string(),
        ))
    }
    fn send_together(
        &mut self,
        _after: Option<&Answer>,
        _requests: &[Request],
    ) -> Result<Vec<std::rc::Rc<Answer>>, RunError> {
        Err(RunError::Fixture(
            "static --spec mode never sends requests to a binary".to_string(),
        ))
    }
    fn keep(&mut self, _answer: &Answer) {}
    fn state_of(&self, _answer: &Answer) -> Result<String, RunError> {
        Ok(String::new())
    }
    fn outcome_problems(&self, _answer: &Answer) -> Vec<String> {
        Vec::new()
    }
}

/// Runs `--static` against a checked-in spec file (`{"answers": [...]}`) without starting any binary or server.
///
/// # Errors
/// A refusal of the spec file or the fixture.
pub fn run_static_spec(
    spec_path: &Path,
    fixture: &Fixture,
    binding: atip::Binding,
    level: Option<&str>,
) -> Result<Report, Error> {
    let driver: Box<dyn Driver> = Box::new(NullDriver(binding));
    let mut ctx = context(
        driver,
        binding,
        On::One(binding),
        spec_path,
        fixture,
        level,
        Mode::Deep,
    );
    let checked = (|| -> Res<()> {
        catalog::load_spec(&mut ctx, spec_path, level.is_none()).map_err(RunError::Fixture)?;
        validate_fixture(&ctx).map_err(RunError::Fixture)?;
        exchange::check_static(&mut ctx);
        if ctx.binding == atip::Binding::Cli {
            cli::check_static(&mut ctx);
        }
        Ok(())
    })();
    checked.map_err(|error| run_failure(error, Stage::Checking))?;
    Ok(report(ctx, Mode::Static, binding.as_str()))
}

/// A run in `mode` over `driver`, at `level` (the tool's own when `None`, read by discovery).
fn context<'a>(
    driver: Box<dyn Driver + 'a>,
    binding: atip::Binding,
    on: On,
    bin: &Path,
    fixture: &'a Fixture,
    level: Option<&str>,
    mode: Mode,
) -> Ctx<'a> {
    Ctx {
        driver,
        binding,
        on,
        fixture,
        level: level.map_or(0, rank),
        deep: mode == Mode::Deep,
        only: Only::default(),
        catalog: None,
        known: Known::default(),
        answers: Vec::new(),
        schema_answers: Vec::new(),
        completed_tree: false,
        verdicts: BTreeMap::new(),
        tool: String::new(),
        executable: bin
            .file_name()
            .map_or_default(|name| name.to_string_lossy().into_owned()),
    }
}

/// Runs every check of `level` (the tool's own when `None`) in `mode` against `bin` with `fixture`, through the driver of
/// `binding`.
///
/// With `only`, runs the checks and probes the operations it names alone, and says nothing of the level.
///
/// # Errors
/// A refusal of the fixture, the scratch space or `only`, or a binary that cannot be started.
pub fn run(
    bin: &Path,
    fixture: &Fixture,
    binding: atip::Binding,
    level: Option<&str>,
    mode: Mode,
    jobs: usize,
    only: &Only,
) -> Result<Report, Error> {
    refuse_unrun(only, On::One(binding))?;
    progress::check("setup");
    let driver = driver(bin, fixture, binding, mode, jobs)?;
    let mut ctx = context(
        driver,
        binding,
        On::One(binding),
        bin,
        fixture,
        level,
        if mode == Mode::Static {
            Mode::Deep
        } else {
            mode
        },
    );
    ctx.only = only.clone();
    progress::check("discovery");
    let checked = (|| -> Res<()> {
        if mode == Mode::Static {
            catalog::discover_static(&mut ctx, level.is_none())?;
            validate_fixture(&ctx).map_err(RunError::Fixture)?;
            exchange::check_static(&mut ctx);
            if ctx.binding == atip::Binding::Cli {
                cli::check_static(&mut ctx);
            }
            return Ok(());
        }
        catalog::discover(&mut ctx, level.is_none())?;
        validate_fixture(&ctx).map_err(RunError::Fixture)?;
        validate_only(&[&ctx])?;
        catalog::run(&mut ctx)?;
        match ctx.binding {
            atip::Binding::Cli => cli::run(&mut ctx)?,
            atip::Binding::Http => http::run(&mut ctx)?,
            atip::Binding::Mcp => mcp::run(&mut ctx)?,
        }
        input::run(&mut ctx)?;
        exchange::run(&mut ctx)?;
        match ctx.binding {
            atip::Binding::Cli => cli::run_after(&mut ctx)?,
            atip::Binding::Http => http::run_after(&mut ctx)?,
            atip::Binding::Mcp => mcp::run_after(&mut ctx)?,
        }
        documents::run(&mut ctx);
        Ok(())
    })();
    checked.map_err(|error| run_failure(error, Stage::Checking))?;
    let label = binding.as_str();
    Ok(report(ctx, mode, label))
}

/// Runs the parity checks of two bindings of one tool (proposal atip-2 6.2): each binding's catalog is read whole, then
/// the operation documents and the answers to the fixture's requests are compared, at `level` (the lower of the two
/// the tools declare when `None`).
///
/// # Errors
/// As [`run`].
pub fn run_parity(
    bin: &Path,
    fixture: &Fixture,
    bindings: [atip::Binding; 2],
    level: Option<&str>,
    mode: Mode,
    jobs: usize,
    only: &Only,
) -> Result<Report, Error> {
    refuse_unrun(only, On::Two)?;
    let [one, two] = bindings;
    progress::check("setup");
    let drivers = [
        driver(bin, fixture, one, mode, jobs)?,
        driver(bin, fixture, two, mode, jobs)?,
    ];
    let [first, second] = drivers;
    // The catalogs are read whole in either mode: the documents are what the catalog check compares, and `schema` reads.
    let mut first = context(first, one, On::Two, bin, fixture, level, Mode::Deep);
    let mut second = context(second, two, On::Two, bin, fixture, level, Mode::Deep);
    first.only = only.clone();
    second.only = only.clone();
    progress::check("discovery");
    let checked = (|| -> Res<()> {
        catalog::discover(&mut first, level.is_none())?;
        catalog::discover(&mut second, level.is_none())?;
        if level.is_none() {
            first.level = first.level.min(second.level);
        }
        first.deep = mode == Mode::Deep;
        validate_fixture(&first).map_err(RunError::Fixture)?;
        validate_fixture(&second).map_err(RunError::Fixture)?;
        validate_only(&[&first, &second])?;
        parity::run(&mut first, &mut second)
    })();
    checked.map_err(|error| run_failure(error, Stage::Checking))?;
    let label = match (one, two) {
        (atip::Binding::Cli, atip::Binding::Http) => "cli+http",
        (atip::Binding::Http, atip::Binding::Cli) => "http+cli",
        (atip::Binding::Cli, atip::Binding::Mcp) => "cli+mcp",
        (atip::Binding::Mcp, atip::Binding::Cli) => "mcp+cli",
        (atip::Binding::Http, atip::Binding::Mcp) => "http+mcp",
        (atip::Binding::Mcp, atip::Binding::Http) => "mcp+http",
        _ => one.as_str(),
    };
    let other = second.driver.servers();
    for said in second.driver.take_differences() {
        first.note("L1.parity-answers", said);
    }
    let mut report = report(first, mode, label);
    report.servers = [report.servers, other]
        .into_iter()
        .flatten()
        .reduce(|one, two| Servers {
            started: one.started + two.started,
            ready_ms: one.ready_ms + two.ready_ms,
        });
    Ok(report)
}

/// The refusal of a check `only` names that a run of `on` never runs: it would pass with nothing judged.
fn refuse_unrun(only: &Only, on: On) -> Result<(), Error> {
    let Some(id) = only.checks.iter().find(|id| !find(id).runs_in(on)) else {
        return Ok(());
    };
    let what = match on {
        On::One(binding) => format!("a run of {}", binding.as_str()),
        On::Two => "a run of two bindings".to_string(),
    };
    Err(crate::output::error(
        "INPUT_INVALID",
        format!("{what} does not run {id}: give the binding it belongs to"),
    )
    .reason("INVALID_VALUE")
    .field("/check"))
}

/// What the runs of one tool were asked for that no catalog of it allows, known only once the catalogs were read.
fn validate_only(runs: &[&Ctx<'_>]) -> Result<(), RunError> {
    let only = &runs[0].only;
    let ids: BTreeSet<String> = runs.iter().flat_map(|ctx| ctx.catalog_ids()).collect();
    if let Some(id) = only.operations.iter().find(|id| !ids.contains(*id)) {
        return Err(RunError::Only(
            "/toolOperation",
            format!("the tool's catalog does not have {id}"),
        ));
    }
    let beyond = only.checks.iter().find(|id| find(id).level > 0);
    match beyond {
        Some(id) if runs.iter().any(|ctx| ctx.catalog.is_none()) => Err(RunError::Only(
            "/check",
            format!("{id} reads the tool's catalog, and the tool answers no schema"),
        )),
        _ => Ok(()),
    }
}

/// What the fixture names that the tool's catalog does not have: a fixture error, known only once the tool was asked.
fn validate_fixture(ctx: &Ctx<'_>) -> Result<(), String> {
    let Some(catalog) = &ctx.catalog else {
        return Ok(());
    };
    let listed = |id: &str| {
        catalog
            .entries()
            .iter()
            .any(|entry| entry["operation"] == id && entry.get("kind").is_none())
    };
    for id in &ctx.fixture.not_run {
        if !listed(id) {
            return Err(format!(
                "notRun names {id}, which the tool's catalog does not have"
            ));
        }
        // The operation document is read in a deep run only.
        if catalog
            .operation(id)
            .is_some_and(|op| op["effectNote"].as_str().is_none_or(str::is_empty))
        {
            return Err(format!(
                "notRun names {id}, whose operation document has no effectNote saying that it does not end"
            ));
        }
        if ctx
            .fixture
            .probe
            .as_ref()
            .is_some_and(|probe| probe.operation == *id)
        {
            return Err(format!("notRun names {id}, the probe"));
        }
    }
    for id in ctx.fixture.serve.http.iter().flat_map(|serve| &serve.open) {
        if !listed(id) {
            return Err(format!(
                "serve.http.open names {id}, which the tool's catalog does not have"
            ));
        }
    }
    for id in ctx.fixture.operations.keys() {
        if !listed(id) {
            return Err(format!(
                "operations names {id}, which the tool's catalog does not have"
            ));
        }
    }
    Ok(())
}

fn report(mut ctx: Ctx<'_>, mode: Mode, binding: &'static str) -> Report {
    // Said whatever the check given the first of the two answers made of it.
    let at = if ctx.on == On::Two {
        "L1.parity-answers"
    } else {
        "L0.envelope"
    };
    for said in ctx.driver.take_differences() {
        ctx.note(at, said);
    }
    let mut verdicts = std::mem::take(&mut ctx.verdicts);
    let level = ctx.level;
    let mut checks = Vec::new();
    let mut deep_checks = Vec::new();
    for def in &CHECKS {
        let asked = if ctx.only.checks.is_empty() {
            def.level <= level
        } else {
            ctx.names(def.id)
        };
        if !asked || !def.runs_in(ctx.on) {
            continue;
        }
        const STATIC_IDS: &[&str] = &[
            "L2.destructive-preview",
            "L2.destructive-stale",
            "L2.destructive-half",
            "L2.destructive-commit",
            "L2.destructive-key",
            "L2.dry-run",
            "L2.dry-run-key",
            "L2.idempotency-key",
            "L2.work",
            "L2.stream",
            "L2.stream-resume",
            "L2.batch",
        ];
        if (mode == Mode::Interface && !def.interface)
            || (mode == Mode::Static && !STATIC_IDS.contains(&def.id))
        {
            deep_checks.push(def.id);
            continue;
        }
        let verdict = verdicts.remove(def.id).unwrap_or_default();
        let result = if verdict.failed {
            CheckResult::Fail
        } else if verdict.unprovided {
            CheckResult::Unprovided
        } else if let Some(state) = verdict.state {
            state
        } else {
            CheckResult::Pass
        };
        let shown = matches!(result, CheckResult::Fail | CheckResult::Unprovided);
        let messages: Vec<&str> = verdict
            .findings
            .iter()
            .map(|detail| detail.message.as_str())
            .collect();
        let (reason, cut) = if shown && !messages.is_empty() {
            let head = messages[..messages.len().min(3)].join("; ");
            if messages.len() > 3 {
                (
                    Some(format!("{head}; and {} more", messages.len() - 3)),
                    true,
                )
            } else {
                (Some(head), false)
            }
        } else {
            (None, false)
        };
        checks.push(Check {
            id: def.id,
            strength: def.strength,
            result,
            rules: def.rules.to_vec(),
            reason,
            findings: if shown { verdict.findings } else { Vec::new() },
            cut,
            notes: verdict.notes,
            skipped: verdict.skipped,
        });
    }
    let level_name = match level {
        0 => "L0",
        1 => "L1",
        _ => "L2",
    };
    Report::new(level_name, binding, mode, checks, deep_checks)
        .with_prepare(ctx.fixture.prepare.clone())
        .with_servers(ctx.driver.servers())
        .with_only(ctx.only)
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
