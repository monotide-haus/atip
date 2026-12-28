//! `atip`'s command line (ATIP-0033 1 to 4, ATIP-0034): the clap tree of `check`, `schema` and the `skills` collection, and the
//! processing of one request into `{operation, arguments}`.
//!
//! clap is the one description of the syntax: `atip schema` projects the tree with the `atip` crate ([`crate::spec`]),
//! and a request is read in the order ATIP-0034 3.2 gives: `--help` and `--version` with `--json` refused once the
//! path resolved, a malformed argv refused by `atip::argv_refusal` (ATIP-0033 2.4 and 2.5), the command words resolved
//! (`OPERATION_NOT_FOUND`, `OPERATION_REQUIRED`), argv parsed by clap, then `--input` framed, merged and validated by
//! `atip::input::read` against the operation's full argument set. Clap's value, requirement and conflict failures are
//! mapped once, here, onto `INPUT_INVALID` with its reason and the argument's pointer.

use std::ffi::OsString;
use std::path::PathBuf;

use clap::builder::{NonEmptyStringValueParser, PossibleValuesParser};
use clap::error::{ContextKind, ContextValue, ErrorKind};
use clap::{Arg, ArgAction, Command, value_parser};
use serde_json::{Map, Value};

use atip::Error;
use atip::help::{self, Resolved};
use atip::input::{Process, Received};

use crate::output::TOOL;
use crate::spec::{LEVEL, MAX_JOBS, described};

/// The clap tree of `atip`, with the first line of every `--help` pointing at `atip schema --json` and the guides
/// (ATIP-0035 1.3).
pub fn command() -> Command {
    let check = Command::new("check")
        .about("Run the checks of a level against a built tool")
        .after_help(CHECK_AFTER_HELP)
        .arg(
            Arg::new("bin")
                .long("bin")
                .value_name("BINARY")
                .help("The binary to check: a path, or a name found on PATH"),
        )
        .arg(
            Arg::new("fixture")
                .long("fixture")
                .value_name("FILE")
                .value_parser(value_parser!(PathBuf))
                .help("The tool's fixture file: its state and the requests the checks need"),
        )
        .arg(
            Arg::new("level")
                .long("level")
                .value_parser(["L0", "L1", "L2"])
                .hide_possible_values(true)
                .help("The level the tool claims: L0, L1 or L2 (cumulative)"),
        )
        .arg(
            Arg::new("binding")
                .long("binding")
                .value_parser(["cli", "http", "mcp"])
                .action(ArgAction::Append)
                .value_delimiter(',')
                .hide_possible_values(true)
                .help("The binding the checks drive the tool through: cli (the default), http or mcp (the fixture's serve entry starts the tool as a server); two of them, comma-separated, run the parity checks of the pair"),
        )
        .arg(
            Arg::new("deep")
                .long("deep")
                .action(ArgAction::SetTrue)
                .conflicts_with("static")
                .help("Run every check of the level, not only the interface checks"),
        )
        .arg(
            Arg::new("static")
                .long("static")
                .action(ArgAction::SetTrue)
                .conflicts_with("deep")
                .help("Check fixture coverage against the tool's schema without running requests"),
        )
        .arg(
            Arg::new("spec")
                .long("spec")
                .value_name("FILE")
                .value_parser(value_parser!(PathBuf))
                .requires("static")
                .help("Read the tool's checked-in schema spec (<tool>.cli.json) instead of spawning the binary (requires --static)"),
        )
        .arg(
            Arg::new("check")
                .long("check")
                .value_name("CHECK")
                .value_parser(PossibleValuesParser::new(
                    crate::checks::CHECKS.iter().map(|def| def.id),
                ))
                .action(ArgAction::Append)
                .value_delimiter(',')
                .hide_possible_values(true)
                .requires("deep")
                .help("Run only this check, whatever its level (L2.destructive-stale); several, comma-separated or given again (requires --deep)"),
        )
        .arg(
            Arg::new("tool-operation")
                .long("tool-operation")
                .value_name("OPERATION")
                .value_parser(NonEmptyStringValueParser::new())
                .action(ArgAction::Append)
                .value_delimiter(',')
                .requires("deep")
                .help("Probe only this operation of the tool (items.delete); several, comma-separated or given again (requires --deep)"),
        )
        .arg(
            Arg::new("shard")
                .long("shard")
                .value_name("PART")
                .value_parser(NonEmptyStringValueParser::new())
                .requires("deep")
                .conflicts_with("tool-operation")
                .help("Probe only part I of N of the tool's operations (3/10), each judged as a run of all of them judges it (requires --deep)"),
        )
        .arg(
            Arg::new("jobs")
                .long("jobs")
                .value_parser(value_parser!(u64).range(1..=MAX_JOBS))
                .help("How many requests of a deep run may run at once, each in its own copy of the state"),
        )
        .arg(
            Arg::new("quiet")
                .long("quiet")
                .action(ArgAction::SetTrue)
                .help("Write no progress lines on stderr"),
        );
    let root = Command::new(TOOL)
        .about("Drive a built tool from outside and check the atip/2 contract")
        .version(env!("CARGO_PKG_VERSION"))
        .disable_help_subcommand(true)
        .color(clap::ColorChoice::Never)
        // a switch given again means what it means once; a valued option given again is refused before clap reads argv
        .args_override_self(true)
        .arg(
            Arg::new("json")
                .long("json")
                .global(true)
                .action(ArgAction::SetTrue)
                .help("Print one JSON envelope on stdout instead of text"),
        )
        .arg(
            Arg::new("input")
                .long("input")
                .global(true)
                .action(ArgAction::Append)
                .value_name("JSON|FILE|-")
                .help("The arguments as one JSON object: inline, a file, or - for stdin"),
        )
        .subcommand(check)
        .subcommand(atip::project::schema_command())
        .subcommand(atip::project::skills_command());
    atip::project::point_help_at_schema(root, TOOL, LEVEL)
}

const CHECK_AFTER_HELP: &str = "Modes:
  default  The interface checks of the level: the envelope, the exit status, the error codes and the registry, the schema tree, one document in JSON mode, no prompt. A few requests on one shared copy of the fixture state; the verdict reads `interface checks passed`, never that the level is met
  --deep   Every check of the level, in fresh copies of the state
  --static Fixture coverage checks against the tool's schema without running operation requests
  --deep with --check or --tool-operation  Those checks, or the checks of the level on those operations, alone; the verdict reads `selected checks passed`, never that the level is met. A named check brings the checks whose requests it rests on
  --deep with --shard I/N  The checks of the level on one of N parts of the operations, for a run too long for one job; the N parts together are the deep run. The verdict reads `selected checks passed`
Every MUST check passing exits 0, a failed level exits 1 (LEVEL_FAILED), a refusal exits 2.";

/// What the command line asks for.
#[derive(Debug, Clone, PartialEq)]
pub enum Parsed {
    /// `--help` or `--version` without `--json`: text for people.
    Text(String),
    /// An operation with its validated input document.
    Operation {
        operation: String,
        arguments: Map<String, Value>,
    },
}

/// A refusal of the command line: the operation it resolved to, when it did, and the error.
#[derive(Debug, Clone, PartialEq)]
pub struct Refusal {
    pub operation: Option<String>,
    pub error: Error,
}

impl Refusal {
    fn new(operation: Option<String>, error: Error) -> Self {
        Self { operation, error }
    }
}

/// The `meta.operation` of a refusal after the words resolved this far: the operation, or the collection.
fn resolved_id(resolved: &Resolved) -> Option<String> {
    match resolved {
        Resolved::Root => None,
        Resolved::Collection(name) | Resolved::Operation(name) => Some(name.clone()),
    }
}

/// The command words of `args` before an option or `--`: what the path resolves from.
fn path_words(args: &[String]) -> Vec<String> {
    args.iter()
        .take_while(|arg| !arg.starts_with('-'))
        .cloned()
        .collect()
}

/// The name of the argument a clap error context names (`--level <LEVEL>`, `[OPERATION]`).
fn argument_of(error: &clap::Error) -> Option<String> {
    let Some(ContextValue::String(rendered)) = error.get(ContextKind::InvalidArg) else {
        return None;
    };
    let first = rendered.split_whitespace().next().unwrap_or_default();
    let flag = first.split('=').next().unwrap_or_default();
    match flag.strip_prefix("--") {
        Some(long) => atip::id::argument_of_flag(long).or_else(|| Some(atip::id::camel_case(long))),
        None if flag.starts_with('-') => Some(flag.trim_start_matches('-').to_string()),
        None => Some(atip::id::camel_case(
            &flag
                .trim_matches(|c: char| matches!(c, '[' | ']' | '<' | '>' | '.'))
                .to_lowercase(),
        )),
    }
}

/// The refusal of clap's parse failure `error` for `args`, an argv `atip::argv_refusal` accepted, in the operation the
/// path resolved to: a source of `--input` that cannot be read (ATIP-0033 2.5), else a value, a requirement or a conflict.
pub fn refusal_of(error: &clap::Error, args: &[String]) -> Refusal {
    let id = help::resolve(described().catalog(), &path_words(args))
        .ok()
        .and_then(|resolved| resolved_id(&resolved));
    let framing = id
        .as_deref()
        .and_then(|operation| described().spec(operation))
        .and_then(|spec| atip::input::framing_refusal(&spec, args, &Process));
    if let Some(framing) = framing {
        return Refusal::new(id, framing);
    }
    let invalid = |reason: &'static str| {
        Error::core("INPUT_INVALID", error.kind().to_string()).reason(reason)
    };
    let reason = match error.kind() {
        ErrorKind::InvalidValue | ErrorKind::ValueValidation => "INVALID_VALUE",
        ErrorKind::ArgumentConflict => "CONSTRAINT",
        ErrorKind::MissingRequiredArgument => "MISSING_ARGUMENT",
        _ => return Refusal::new(id, invalid("SYNTAX").field("")),
    };
    let mut refused = invalid(reason);
    if let Some(name) = argument_of(error) {
        refused = refused.field(atip::pointer([name.as_str()]));
    }
    Refusal::new(id, refused)
}

/// Reads the arguments after the program name into the request they make (ATIP-0034 3.2 steps 1 to 5).
///
/// # Errors
/// The refusal of the first failing step, with the operation it resolved to.
pub fn parse(args: &[OsString]) -> Result<Parsed, Refusal> {
    let Some(args) = args
        .iter()
        .map(|arg| arg.to_str().map(str::to_string))
        .collect::<Option<Vec<String>>>()
    else {
        return Err(Refusal::new(
            None,
            Error::core("INPUT_INVALID", "an argument is not valid UTF-8")
                .reason("SYNTAX")
                .field(""),
        ));
    };
    let catalog = described().catalog();
    let mut root = command();
    root.build();
    if let Some(request) = help::json_request(&args) {
        let id = help::resolve(catalog, &request.words)
            .ok()
            .and_then(|resolved| resolved_id(&resolved));
        return Err(Refusal::new(id, request.refusal(catalog, TOOL)));
    }
    if let Some((resolved, error)) = atip::argv_refusal(catalog, &args) {
        return Err(Refusal::new(resolved_id(&resolved), error));
    }
    let matches = match root
        .clone()
        .try_get_matches_from(std::iter::once(TOOL.to_string()).chain(args.iter().cloned()))
    {
        Ok(matches) => matches,
        Err(error)
            if matches!(
                error.kind(),
                ErrorKind::DisplayHelp | ErrorKind::DisplayVersion
            ) =>
        {
            return Ok(Parsed::Text(
                error.render().to_string().trim_end().to_string(),
            ));
        }
        Err(error) => return Err(refusal_of(&error, &args)),
    };
    let leaf = help::leaf(&root, &matches);
    let operation = help::require_operation(catalog, &leaf.words)
        .map_err(|(resolved, error)| Refusal::new(resolved_id(&resolved), error))?;
    let spec = described().spec(&operation).ok_or_else(|| {
        Refusal::new(
            Some(operation.clone()),
            Error::core(
                "INTERNAL",
                format!("atip hit a bug: {operation} has no catalog entry"),
            ),
        )
    })?;
    match atip::input::read(&spec, leaf.command, leaf.matches, &Process) {
        Ok(Received::One(request)) => Ok(Parsed::Operation {
            operation,
            arguments: request.arguments,
        }),
        Ok(Received::Batch(_)) => Err(Refusal::new(
            Some(operation),
            Error::core("INPUT_INVALID", "atip takes no batch")
                .reason("BATCH_UNSUPPORTED")
                .field(""),
        )),
        Err(error) => Err(Refusal::new(Some(operation), error)),
    }
}

#[cfg(test)]
mod tests {
    use std::ffi::OsString;

    use serde_json::json;

    use super::{Parsed, parse};

    fn args(words: &[&str]) -> Vec<OsString> {
        words.iter().map(OsString::from).collect()
    }

    #[test]
    fn the_flag_form_and_the_input_form_give_one_document() {
        let flags = parse(&args(&[
            "check",
            "--bin",
            "a",
            "--fixture",
            "f.json",
            "--json",
        ]))
        .expect("a request");
        let input = parse(&args(&[
            "check",
            r#"--input={"bin":"a","fixture":"f.json"}"#,
            "--json",
        ]))
        .expect("a request");
        assert_eq!(flags, input);
        let Parsed::Operation {
            operation,
            arguments,
        } = flags
        else {
            panic!("an operation");
        };
        assert_eq!(operation, "check");
        assert!(arguments.get("binding").is_none());
        let Ok(Parsed::Operation { arguments, .. }) = parse(&args(&[
            "check",
            "--bin",
            "a",
            "--fixture",
            "f.json",
            "--binding",
            "cli,mcp",
            "--json",
        ])) else {
            panic!("a request");
        };
        assert_eq!(arguments["binding"], json!(["cli", "mcp"]));
    }

    #[test]
    fn a_parse_failure_is_input_invalid_with_its_reason_and_pointer() {
        for (words, code, reason, field) in [
            (
                vec!["check", "--bogus-xyz", "--json"],
                "INPUT_INVALID",
                Some("UNKNOWN_ARGUMENT"),
                Some("/bogusXyz"),
            ),
            (
                vec!["check", "--level", "L9", "--json"],
                "INPUT_INVALID",
                Some("INVALID_VALUE"),
                Some("/level"),
            ),
            (
                vec!["check", "--json"],
                "INPUT_INVALID",
                Some("MISSING_ARGUMENT"),
                Some("/fixture"),
            ),
            (vec!["nosuch", "--json"], "OPERATION_NOT_FOUND", None, None),
            (vec!["skills", "--json"], "OPERATION_REQUIRED", None, None),
            (vec!["--json"], "OPERATION_REQUIRED", None, None),
            (
                vec!["check", "--help", "--json"],
                "INPUT_INVALID",
                None,
                Some(""),
            ),
        ] {
            let refusal = parse(&args(&words)).expect_err("a refusal");
            assert_eq!(
                (
                    refusal.error.code(),
                    refusal.error.reason_name(),
                    refusal.error.field_pointer()
                ),
                (code, reason, field),
                "{words:?}"
            );
        }
    }
}
