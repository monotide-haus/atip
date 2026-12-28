//! What a run reports: one entry per check, and whether the level is met (approaches/checker.md 2).

use schemars::JsonSchema;
use serde::Serialize;
use serde_json::Value;

use crate::shard::Shard;

/// Whether a failure of the check fails the level.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, JsonSchema)]
#[serde(rename_all = "UPPERCASE")]
pub enum Strength {
    /// A failure, or a missing fixture entry, fails the level.
    Must,
    /// A failure is an advisory, reported and never failing.
    Should,
}

/// How much of the contract a run checks (approaches/checker.md 3.1). `Interface` is the default: the checks that judge
/// what the tool answers to ordinary requests, a few requests on one shared copy of the fixture state. `Deep` (`--deep`)
/// runs every check of the level, in fresh copies of the state.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
pub enum Mode {
    Interface,
    Deep,
    Static,
}

/// The five results of a check (approaches/checker.md 2).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
pub enum CheckResult {
    /// Exercised and held.
    Pass,
    /// Exercised and violated; for a SHOULD check, an advisory.
    Fail,
    /// The check needs a fixture entry the tool did not provide, or a listed request was refused for want of state.
    Unprovided,
    /// The tool does not offer the feature the check judges, as its catalog says.
    Unsupported,
    /// The rule cannot be violated alone: every request that breaks it also breaks another declared rule.
    Entailed,
}

impl CheckResult {
    /// The word the text report and the JSON report use.
    pub const fn word(self) -> &'static str {
        match self {
            CheckResult::Pass => "pass",
            CheckResult::Fail => "fail",
            CheckResult::Unprovided => "unprovided",
            CheckResult::Unsupported => "unsupported",
            CheckResult::Entailed => "entailed",
        }
    }
}

/// One thing a check found, as `data.checks[].findings[]` lists it. `kind` names the condition the check judges, or one
/// of `missing-fixture-entry`, `refused-precondition`, `ran-over-time-limit`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, JsonSchema)]
pub struct Detail {
    pub kind: &'static str,
    /// What `reason` is made of, whole.
    pub message: String,
    /// The request the finding comes from, `{operation, arguments}`, when one request decided it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub request: Option<Value>,
    /// The transport's own rendering of that request on the CLI: the argv words after the tool name.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub argv: Option<Vec<String>>,
    /// The transport's own rendering of that request on HTTP: the method, the request target and the status answered
    /// (`POST /api/item/list -> 400`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub http: Option<String>,
    /// The transport's own rendering of that request on MCP: the method, the tool, its arguments and how it was answered
    /// (`tools/call read {"operation":"items.list"} -> isError`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mcp: Option<String>,
    /// The registered error code the finding rests on (`refused-precondition`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub code: Option<String>,
}

impl Detail {
    pub fn new(kind: &'static str, message: impl Into<String>) -> Self {
        Self {
            kind,
            message: message.into(),
            request: None,
            argv: None,
            http: None,
            mcp: None,
            code: None,
        }
    }

    #[must_use]
    pub fn with_argv(mut self, argv: &[String]) -> Self {
        self.argv = Some(argv.to_vec());
        self
    }

    #[must_use]
    pub fn with_http(mut self, rendering: String) -> Self {
        self.http = Some(rendering);
        self
    }

    #[must_use]
    pub fn with_mcp(mut self, rendering: String) -> Self {
        self.mcp = Some(rendering);
        self
    }

    #[must_use]
    pub fn with_request(mut self, request: Value) -> Self {
        self.request = Some(request);
        self
    }

    #[must_use]
    pub fn with_code(mut self, code: impl Into<String>) -> Self {
        self.code = Some(code.into());
        self
    }
}

/// One check and what it found.
#[derive(Debug, Clone, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct Check {
    /// `L<level>.<name>`.
    pub id: &'static str,
    pub strength: Strength,
    pub result: CheckResult,
    /// The sections of the contract the check enforces (`ATIP-0001 1.4`, `ATIP-0010 2.1`).
    pub rules: Vec<&'static str>,
    /// Why the check failed, or which fixture entry it lacks: the first three findings.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
    /// Everything a `fail` or `unprovided` check found, whole and in order.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub findings: Vec<Detail>,
    /// Whether `reason` leaves something of `findings` out (text only).
    #[serde(skip)]
    pub cut: bool,
    /// Facts the check found that do not change its result: the rules an `entailed` check rests on, the operations it
    /// left out and why.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub notes: Vec<String>,
    /// The runs this check did not make, each naming its operation and why: the operation is under `notRun`, it is a write the fixture lists no request of, or no request takes the probe.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub skipped: Vec<String>,
}

impl Check {
    fn line(&self) -> String {
        let strength = match self.strength {
            Strength::Must => "MUST",
            Strength::Should => "SHOULD",
        };
        let mut base = format!(
            "{:<10} {strength:<6} {} ({})",
            self.result.word(),
            self.id,
            self.rules.join(", ")
        );
        if !self.notes.is_empty() {
            base = format!("{base} [{}]", self.notes.join("; "));
        }
        if !self.skipped.is_empty() {
            base = format!("{base} (not run: {})", self.skipped.join(", "));
        }
        match &self.reason {
            Some(reason) if self.cut => format!("{base}: {reason} (all in --json findings)"),
            Some(reason) => format!("{base}: {reason}"),
            None => base,
        }
    }

    /// Whether the check fails the level: a MUST check that failed or is unprovided.
    pub fn blocks_level(&self) -> bool {
        self.strength == Strength::Must
            && matches!(self.result, CheckResult::Fail | CheckResult::Unprovided)
    }
}

/// The servers a run over HTTP or MCP started (approaches/checker.md 3.4).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct Servers {
    /// How many servers were started.
    pub started: u64,
    /// The time from starting a server until it was ready, summed over the servers, in milliseconds.
    pub ready_ms: u64,
}

/// What a run was asked for, alone (`--check`, `--tool-operation`).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct Only {
    /// The checks to run, whatever their level.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub checks: Vec<String>,
    /// The operations of the tool to probe.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub operations: Vec<String>,
    /// The part of the operations the run probes, `i/n`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(with = "String")]
    pub shard: Option<Shard>,
}

impl Only {
    /// Whether nothing is named, so that everything runs.
    pub fn is_empty(&self) -> bool {
        self.checks.is_empty() && self.operations.is_empty() && self.shard.is_none()
    }
}

/// The run: the claimed level, the binding, the mode, whether it is passed, and every check.
#[derive(Debug, Clone, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct Report {
    /// `L0`, `L1` or `L2`.
    pub level: &'static str,
    /// The binding the checks drove the tool through: `cli`, `http` or `mcp`; two joined by `+` (`cli+http`) for a run of
    /// the parity checks.
    pub binding: &'static str,
    /// The minor of `atip/2` the checks judge by.
    pub contract_version: &'static str,
    /// `interface` (the default), `deep` (`--deep`) or `static` (`--static`).
    pub mode: Mode,
    /// Whether no MUST check of the checks run failed or is unprovided. In interface or static mode, and with `only`, that
    /// is a verdict on those checks only, not on the level.
    pub passed: bool,
    /// What the run was asked for alone; absent when it ran everything of its mode.
    #[serde(default, skip_serializing_if = "Only::is_empty")]
    pub only: Only,
    /// The programs the fixture's `prepare` ran before `setup`, each as its argv: what was made outside the tool.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub prepare: Vec<Vec<String>>,
    /// The checks of the level that this run did not run, because only `--deep` does (interface and static modes).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub deep_checks: Vec<&'static str>,
    /// The servers the run started, over HTTP and MCP.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(with = "Servers")]
    pub servers: Option<Servers>,
    pub checks: Vec<Check>,
}

impl Report {
    /// The report of a run of `checks` at `level` in `mode`; `deep_checks` are the checks of the level it left to `--deep`.
    pub fn new(
        level: &'static str,
        binding: &'static str,
        mode: Mode,
        checks: Vec<Check>,
        deep_checks: Vec<&'static str>,
    ) -> Self {
        let passed = !checks.iter().any(Check::blocks_level);
        Self {
            level,
            binding,
            contract_version: atip::CONTRACT_VERSION,
            mode,
            passed,
            only: Only::default(),
            prepare: Vec::new(),
            servers: None,
            deep_checks,
            checks,
        }
    }

    /// The same report naming the `prepare` steps that built the state it ran against.
    #[must_use]
    pub fn with_prepare(mut self, prepare: Vec<Vec<String>>) -> Self {
        self.prepare = prepare;
        self
    }

    /// The same report saying which servers the run started.
    #[must_use]
    pub fn with_servers(mut self, servers: Option<Servers>) -> Self {
        self.servers = servers;
        self
    }

    /// The same report saying which checks and operations the run was asked for alone.
    #[must_use]
    pub fn with_only(mut self, only: Only) -> Self {
        self.only = only;
        self
    }

    /// How many SHOULD checks failed.
    pub fn advisories(&self) -> usize {
        self.count(Strength::Should, CheckResult::Fail)
    }

    pub fn find(&self, id: &str) -> Option<&Check> {
        self.checks.iter().find(|check| check.id == id)
    }

    fn count(&self, strength: Strength, result: CheckResult) -> usize {
        self.checks
            .iter()
            .filter(|check| check.strength == strength && check.result == result)
            .count()
    }

    /// The text of the report: one line per check, a line naming the checks `--deep` would add when the run was not
    /// deep, a line for the servers a run over HTTP or MCP started, then one summary line. The text is not part of the
    /// contract.
    pub fn text(&self) -> String {
        let mut lines: Vec<String> = self
            .prepare
            .iter()
            .map(|step| format!("prepare: {}", step.join(" ")))
            .collect();
        lines.extend(self.checks.iter().map(Check::line));
        if !self.deep_checks.is_empty() {
            lines.push(format!(
                "not run without --deep: {}",
                self.deep_checks.join(", ")
            ));
        }
        if let Some(servers) = self.servers {
            lines.push(format!(
                "servers started: {}, {:.1} s in all until ready",
                servers.started,
                std::time::Duration::from_millis(servers.ready_ms).as_secs_f64()
            ));
        }
        lines.push(self.summary());
        lines.join("\n")
    }

    /// The summary line. An interface run, and one of some checks or operations, says what it judged and never that the
    /// level is met, which only a whole deep run shows.
    pub fn summary(&self) -> String {
        let must = |result| self.count(Strength::Must, result);
        let not_applicable = self
            .checks
            .iter()
            .filter(|check| check.result == CheckResult::Unsupported)
            .count();
        let verdict = match (self.mode, self.passed) {
            (_, true) if !self.only.is_empty() => {
                "selected checks passed (the level is not judged)"
            }
            (_, false) if !self.only.is_empty() => "selected checks failed",
            (Mode::Deep, true) => "met",
            (Mode::Deep, false) => "not met",
            (Mode::Interface, true) => "interface checks passed (--deep for the rest)",
            (Mode::Interface, false) => "interface checks failed",
            (Mode::Static, true) => "static fixture checks passed (--deep for runtime checks)",
            (Mode::Static, false) => "static fixture checks failed",
        };
        // a run of two bindings judges their parity, not a level of either
        let parity = if self.binding.contains('+') {
            " parity"
        } else {
            ""
        };
        format!(
            "ATIP {} {} {}{parity} {verdict}: {} MUST passed, {} MUST failed, {} MUST unprovided, {not_applicable} not applicable, {} SHOULD advisories",
            self.contract_version,
            self.binding.to_ascii_uppercase(),
            self.level,
            must(CheckResult::Pass),
            must(CheckResult::Fail),
            must(CheckResult::Unprovided),
            self.advisories()
        )
    }
}

#[cfg(test)]
mod tests {
    use super::{Check, CheckResult, Mode, Only, Report, Strength};

    fn check(id: &'static str, strength: Strength, result: CheckResult) -> Check {
        Check {
            id,
            strength,
            result,
            rules: vec!["ATIP-0001 1"],
            reason: None,
            findings: Vec::new(),
            cut: false,
            notes: Vec::new(),
            skipped: Vec::new(),
        }
    }

    #[test]
    fn a_level_is_met_unless_a_must_check_fails_or_is_unprovided() {
        let all = |result| {
            Report::new(
                "L0",
                "cli",
                Mode::Deep,
                vec![
                    check("L0.a", Strength::Must, CheckResult::Pass),
                    check("L0.b", Strength::Must, result),
                ],
                Vec::new(),
            )
        };
        assert!(all(CheckResult::Pass).passed);
        assert!(all(CheckResult::Unsupported).passed);
        assert!(all(CheckResult::Entailed).passed);
        assert!(!all(CheckResult::Fail).passed);
        assert!(
            !all(CheckResult::Unprovided).passed,
            "a tool cannot pass by withholding fixtures"
        );
        let advisory = Report::new(
            "L0",
            "cli",
            Mode::Deep,
            vec![check("L0.a", Strength::Should, CheckResult::Fail)],
            Vec::new(),
        );
        assert!(advisory.passed, "a SHOULD failure never fails the level");
    }

    #[test]
    fn the_text_has_a_line_per_check_and_one_summary_that_names_the_claim() {
        let mut failing = check("L0.b", Strength::Must, CheckResult::Fail);
        failing.reason = Some("it broke".to_string());
        let report = Report::new(
            "L0",
            "cli",
            Mode::Deep,
            vec![check("L0.a", Strength::Should, CheckResult::Pass), failing],
            Vec::new(),
        );
        let text = report.text();
        assert_eq!(text.lines().count(), 3);
        assert!(
            text.contains("fail       MUST   L0.b (ATIP-0001 1): it broke"),
            "{text}"
        );
        assert!(
            text.ends_with("ATIP 2.0 CLI L0 not met: 0 MUST passed, 1 MUST failed, 0 MUST unprovided, 0 not applicable, 0 SHOULD advisories"),
            "{text}"
        );
    }

    #[test]
    fn an_interface_report_names_the_deep_checks_and_never_says_the_level_is_met() {
        let passing = Report::new(
            "L1",
            "cli",
            Mode::Interface,
            vec![check("L0.a", Strength::Must, CheckResult::Pass)],
            vec!["L1.catalog", "L1.paging"],
        );
        let text = passing.text();
        assert!(
            text.contains("not run without --deep: L1.catalog, L1.paging"),
            "{text}"
        );
        assert!(
            text.contains("L1 interface checks passed (--deep for the rest)"),
            "{text}"
        );
        let document = serde_json::to_value(&passing).expect("json");
        assert_eq!(document["mode"], "interface");
        assert_eq!(document["binding"], "cli");
        assert_eq!(
            document["deepChecks"],
            serde_json::json!(["L1.catalog", "L1.paging"])
        );
    }

    #[test]
    fn a_report_of_selected_checks_never_says_the_level_is_met() {
        let report = Report::new(
            "L1",
            "mcp",
            Mode::Deep,
            vec![check("L2.work", Strength::Must, CheckResult::Pass)],
            Vec::new(),
        );
        assert!(report.summary().contains("L1 met"));
        let document = serde_json::to_value(&report).expect("json");
        assert!(document.get("only").is_none());
        let selected = report.with_only(Only {
            checks: vec!["L2.work".to_string()],
            operations: Vec::new(),
            shard: None,
        });
        let summary = selected.summary();
        assert!(
            summary.contains("L1 selected checks passed (the level is not judged)"),
            "{summary}"
        );
        let document = serde_json::to_value(&selected).expect("json");
        assert_eq!(document["only"], serde_json::json!({"checks": ["L2.work"]}));
    }
}
