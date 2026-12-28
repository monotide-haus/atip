//! One run of `atip`: read the request, run its operation, print, exit (ATIP-0010 2, ATIP-0011 1).

use std::ffi::OsString;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use serde_json::{Map, Value};

use atip::{Envelope, Error};

use crate::cli::{self, Parsed};
use crate::exec::RunError;
use crate::output::{self, Answer, TOOL};
use crate::platform;
use crate::progress::{self, Pace};
use crate::report::{Mode, Only, Report};
use crate::shard::Shard;

/// Runs `atip` with `args` (the words after the program name) and returns its exit status: 0, 1 or 2.
pub fn main(args: &[OsString]) -> ExitCode {
    let json = atip::wants_json(args);
    // A panic prints nothing of its own: in JSON mode stderr stays empty, and the failure below says what happened.
    std::panic::set_hook(Box::new(|_| {}));
    let outcome = std::panic::catch_unwind(|| execute(args))
        .unwrap_or_else(|payload| Outcome::Answer(Box::new(internal(&payload))));
    // Every request of the run is over: only now does a closed stdout end the process by signal (ATIP-0011 1.2).
    platform::restore_sigpipe();
    match outcome {
        Outcome::Text(text) => {
            println!("{text}");
            ExitCode::SUCCESS
        }
        Outcome::Answer(answer) => {
            print(&answer, json);
            ExitCode::from(answer.envelope.exit())
        }
    }
}

/// What a run prints.
enum Outcome {
    /// `--help` or `--version`: text, exit 0.
    Text(String),
    Answer(Box<Answer>),
}

/// Prints `answer`: the envelope in JSON mode; in text mode the text or `data` of a success on stdout, a failure's report
/// on stdout and its error on stderr (a refusal prints nothing on stdout, ATIP-0010 2.3).
fn print(answer: &Answer, json: bool) {
    if json {
        atip::print_line(&atip::line(&answer.envelope));
        return;
    }
    match &answer.envelope {
        Envelope::Success { data, .. } => match &answer.text {
            Some(text) => println!("{text}"),
            None => println!("{}", atip::line(data)),
        },
        Envelope::Failure { error, .. } => {
            if let Some(text) = &answer.text {
                println!("{text}");
            }
            eprintln!("{}", error.human(TOOL));
            if let Some(detail) = &answer.detail {
                eprintln!("{detail}");
            }
        }
    }
}

fn internal(payload: &Box<dyn std::any::Any + Send>) -> Answer {
    let text = payload
        .downcast_ref::<&str>()
        .map(|text| (*text).to_string())
        .or_else(|| payload.downcast_ref::<String>().cloned())
        .unwrap_or_else(|| "a panic with no message".to_string());
    output::failure(
        None,
        Error::core("INTERNAL", format!("atip hit a bug: {text}")).hint(atip::Hint::text(
            "Report it at https://github.com/journeyWorker/atip/issues with the command line.",
        )),
    )
}

fn execute(args: &[OsString]) -> Outcome {
    let (operation, arguments) = match cli::parse(args) {
        Ok(Parsed::Text(text)) => return Outcome::Text(text),
        Ok(Parsed::Operation {
            operation,
            arguments,
        }) => (operation, arguments),
        Err(refusal) => {
            return Outcome::Answer(Box::new(output::failure(
                refusal.operation.as_deref(),
                refusal.error,
            )));
        }
    };
    Outcome::Answer(Box::new(match operation.as_str() {
        "schema" => match crate::spec::answer(&arguments) {
            Ok(data) => output::success("schema", data, None),
            Err(error) => output::failure(Some("schema"), error),
        },
        "skills.get" => {
            let full = arguments.get("full") == Some(&Value::Bool(true));
            match crate::guides::get(
                arguments
                    .get("id")
                    .and_then(Value::as_str)
                    .unwrap_or_default(),
                full,
            ) {
                Ok((data, text)) => {
                    output::success("skills.get", data, Some(text.trim_end().to_string()))
                }
                Err(error) => output::failure(Some("skills.get"), error),
            }
        }
        "skills.list" => match crate::guides::list(&arguments) {
            Ok(listed) => output::listed("skills.list", &arguments, listed),
            Err(error) => output::failure(Some("skills.list"), error),
        },
        _ => check(&arguments),
    }))
}

/// The arguments of `check`, read from its validated input document.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CheckArgs {
    pub bin: String,
    pub fixture: PathBuf,
    /// Optional checked-in `<tool>.cli.json` spec file for `--static` (skips spawning the binary).
    pub spec: Option<PathBuf>,
    /// The claimed level; `None` takes the level the tool's own `schema` tree declares, and L0 when it answers none.
    pub level: Option<String>,
    /// The bindings to drive the tool through: one, or two for the parity checks of the pair.
    pub bindings: Vec<atip::Binding>,
    pub mode: Mode,
    pub jobs: usize,
    /// The checks and the operations to run alone, when any is named.
    pub only: Only,
}

impl CheckArgs {
    /// The arguments of the document `arguments`, validated against `check`'s `Input`.
    ///
    /// # Errors
    /// A `shard` that names no part: what its pattern cannot say (`4/3`).
    pub fn of(arguments: &Map<String, Value>) -> Result<Self, Error> {
        let text = |name: &str| {
            arguments
                .get(name)
                .and_then(Value::as_str)
                .map(str::to_string)
        };
        let listed = |name: &str| -> Vec<String> {
            atip::catalog::list(arguments.get(name).unwrap_or(&Value::Null))
                .iter()
                .filter_map(|item| item.as_str().map(str::to_string))
                .collect()
        };
        let shard = text("shard")
            .map(|given| {
                Shard::parse(&given).ok_or_else(|| {
                    output::error(
                        "INPUT_INVALID",
                        format!("shard is part I of N, 1 <= I <= N, not {given}"),
                    )
                    .reason("INVALID_VALUE")
                    .field("/shard")
                })
            })
            .transpose()?;
        Ok(Self {
            bin: text("bin").unwrap_or_default(),
            fixture: PathBuf::from(text("fixture").unwrap_or_default()),
            spec: text("spec").map(PathBuf::from),
            level: text("level"),
            bindings: match arguments.get("binding").and_then(Value::as_array) {
                Some(names) => names
                    .iter()
                    .filter_map(|name| name.as_str().and_then(atip::Binding::parse))
                    .collect(),
                None => vec![atip::Binding::Cli],
            },
            mode: if arguments.get("deep") == Some(&Value::Bool(true)) {
                Mode::Deep
            } else if arguments.get("static") == Some(&Value::Bool(true)) {
                Mode::Static
            } else {
                Mode::Interface
            },
            jobs: arguments
                .get("jobs")
                .and_then(Value::as_u64)
                .map_or_else(default_jobs, |jobs| {
                    usize::try_from(jobs).unwrap_or(usize::MAX)
                }),
            only: Only {
                checks: listed("check"),
                operations: listed("toolOperation"),
                shard,
            },
        })
    }
}

/// The `jobs` of a run that gives none: half the processors the checker may use, at most 4, at least 1. The requests run
/// alongside each other go to separate processes (a command each on the CLI; over HTTP and MCP at most one server per job
/// for the requests that change nothing, and one each for the writes) while the checker's threads mostly wait; half leaves
/// the rest to the tool's own threads, and past 4 what is left is the requests that must run alone. More jobs would start
/// more servers, not fewer.
pub fn default_jobs() -> usize {
    std::thread::available_parallelism().map_or(1, |count| (count.get() / 2).clamp(1, 4))
}

/// Runs the checks the input document `arguments` of `check` asks for, writing the progress lines to `out` at `pace`,
/// none with `quiet`; the last line is out when this returns.
///
/// # Errors
/// As [`check_binary`].
pub fn check_reporting(
    arguments: &Map<String, Value>,
    pace: Pace,
    out: impl Write + Send + 'static,
) -> Result<Report, Error> {
    let quiet = arguments.get("quiet") == Some(&Value::Bool(true));
    let _reporter = (!quiet).then(|| progress::start(pace, out));
    check_binary(&CheckArgs::of(arguments)?)
}

fn check(arguments: &Map<String, Value>) -> Answer {
    match check_reporting(arguments, Pace::default(), std::io::stderr()) {
        Ok(report) => {
            let text = report.text();
            let data = serde_json::to_value(&report).expect("a report serializes");
            if report.passed {
                let mut answer = output::success("check", data, Some(text));
                if report.advisories() > 0 {
                    answer.envelope.meta_mut().warnings.push(atip::Warning {
                        code: "SHOULD_FAILED".to_string(),
                        message: format!(
                            "{} SHOULD checks failed; the level is still met",
                            report.advisories()
                        ),
                        field: None,
                    });
                }
                answer
            } else {
                let failing: Vec<&str> = report
                    .checks
                    .iter()
                    .filter(|check| check.blocks_level())
                    .map(|check| check.id)
                    .collect();
                let error = output::error(
                    "LEVEL_FAILED",
                    format!("{}: {}", report.summary(), failing.join(", ")),
                );
                Answer {
                    envelope: Envelope::failure_with_data(
                        error,
                        data,
                        output::meta(Some("check"), output::REPORT_VERSION),
                    ),
                    text: Some(text),
                    detail: None,
                }
            }
        }
        Err(error) => output::failure(Some("check"), error),
    }
}

/// Runs the checks `args` asks for against the binary.
pub fn check_binary(args: &CheckArgs) -> Result<Report, Error> {
    if let Some(spec_path) = args.spec.as_deref() {
        let fixture = crate::fixture::Fixture::read(&args.fixture)?;
        return match args.bindings.as_slice() {
            [binding] => {
                crate::checks::run_static_spec(spec_path, &fixture, *binding, args.level.as_deref())
            }
            [one, two] if one != two => Err(output::error(
                "INPUT_INVALID",
                "static mode checks one binding at a time, not a parity pair",
            )
            .reason("CONSTRAINT")
            .field("/static")),
            _ => Err(output::error(
                "INPUT_INVALID",
                "binding names one binding, or two different ones for the parity checks",
            )
            .reason("INVALID_VALUE")
            .field("/binding")),
        };
    }
    let bin = resolve_binary(&args.bin)
        .map_err(|message| output::error("BINARY_INVALID", message).field("/bin"))?;
    let fixture = crate::fixture::Fixture::read(&args.fixture)?;
    match args.bindings.as_slice() {
        [binding] => crate::checks::run(
            &bin,
            &fixture,
            *binding,
            args.level.as_deref(),
            args.mode,
            args.jobs,
            &args.only,
        ),
        [one, two] if one != two => {
            if args.mode == Mode::Static {
                return Err(output::error(
                    "INPUT_INVALID",
                    "static mode checks one binding at a time, not a parity pair",
                )
                .reason("CONSTRAINT")
                .field("/static"));
            }
            crate::checks::run_parity(
                &bin,
                &fixture,
                [*one, *two],
                args.level.as_deref(),
                args.mode,
                args.jobs,
                &args.only,
            )
        }
        _ => Err(output::error(
            "INPUT_INVALID",
            "binding names one binding, or two different ones for the parity checks",
        )
        .reason("INVALID_VALUE")
        .field("/binding")),
    }
}

/// Where a run was when it stopped: building the fixture state, before any check ran, or later, while the checks ran (a
/// failure after the work started is not a refusal, ATIP-0002 3.1).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Stage {
    Preparing,
    Checking,
}

/// The error of a run that stopped with `error` at `stage`.
pub fn run_failure(error: RunError, stage: Stage) -> Error {
    match error {
        RunError::Spawn(reason) => output::error(
            "BINARY_INVALID",
            format!("the binary cannot be started: {reason}"),
        )
        .field("/bin"),
        RunError::Setup(reason) => output::fixture_invalid("SETUP_FAILED", reason),
        RunError::Prepare(reason) => output::fixture_invalid("PREPARE_FAILED", reason),
        RunError::Fixture(reason) => output::fixture_invalid("WRONG_SHAPE", reason),
        RunError::Only(field, reason) => output::error("INPUT_INVALID", reason)
            .reason("INVALID_VALUE")
            .field(field),
        RunError::Scratch(reason) => {
            let code = match stage {
                Stage::Preparing => "SCRATCH_UNAVAILABLE",
                Stage::Checking => "SCRATCH_FAILED",
            };
            output::error(code, format!("the scratch space cannot be used: {reason}"))
        }
    }
}

/// The binary as an absolute path: a path as given, a bare name found on `PATH`; it must be an executable file.
fn resolve_binary(bin: &str) -> Result<PathBuf, String> {
    let given = Path::new(bin);
    let path = if bin.contains('/') {
        std::path::absolute(given).map_err(|error| format!("{}: {error}", given.display()))?
    } else {
        let search = std::env::var_os("PATH").unwrap_or_default();
        let found = std::env::split_paths(&search)
            .map(|dir| dir.join(given))
            .find(|candidate| candidate.is_file())
            .ok_or_else(|| format!("{} is not on PATH", given.display()))?;
        // A relative entry of PATH is relative to the working directory, which every request of the run changes.
        std::path::absolute(&found).map_err(|error| format!("{}: {error}", found.display()))?
    };
    let metadata =
        std::fs::metadata(&path).map_err(|error| format!("{}: {error}", path.display()))?;
    if !metadata.is_file() {
        return Err(format!("{} is not a file", path.display()));
    }
    if !platform::is_executable(&metadata) {
        return Err(format!("{} is not executable", path.display()));
    }
    Ok(path)
}

#[cfg(test)]
mod tests {
    use super::{Stage, run_failure};
    use crate::exec::RunError;

    #[test]
    fn a_scratch_failure_is_a_refusal_before_the_checks_and_a_failure_after() {
        let before = run_failure(RunError::Scratch("full".into()), Stage::Preparing);
        let after = run_failure(RunError::Scratch("full".into()), Stage::Checking);
        assert_eq!(
            (before.code(), before.refused()),
            ("SCRATCH_UNAVAILABLE", true)
        );
        assert_eq!(
            (after.code(), after.refused(), after.retryable()),
            ("SCRATCH_FAILED", false, true)
        );
        let setup = run_failure(RunError::Setup("x".into()), Stage::Preparing);
        assert_eq!(setup.reason_name(), Some("SETUP_FAILED"));
    }
}
