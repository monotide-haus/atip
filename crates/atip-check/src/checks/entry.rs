//! The entry points of a run: its driver and context, the order of the checks and the report they end in.

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use atip::Error;

use super::{
    CHECKS, Ctx, Known, On, Res, catalog, cli, documents, exchange, find, http, input, mcp, parity,
    rank,
};
use crate::app::{Stage, run_failure};
use crate::driver::{Answer, CliDriver, Driver, HttpDriver, McpDriver, Request};
use crate::exec::RunError;
use crate::fixture::Fixture;
use crate::progress;
use crate::report::{Check, CheckResult, Mode, Only, Report, Servers};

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
        catalog::names(&mut ctx);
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
        told_timeout_504: false,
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
            catalog::names(&mut ctx);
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
            "L1.names",
            "L1.verb-shapes",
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
            strength: def.strength_of(ctx.minor()),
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
