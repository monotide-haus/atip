//! What `atip` answers: the envelope of `atip/2` (ATIP-0001, ATIP-0002) or the text of a person, and the error and warning
//! registries every refusal and failure is built from.
//!
//! The checker follows the contract it checks: it is an ATIP 2.0 CLI L2 tool. Its codes and their rows live here, and
//! nothing else decides `refused`, `retryable` or an exit (ATIP-0002 5.2): an error is built from its row with
//! [`atip::Error::new`] or [`atip::Error::core`], and the exit follows from it ([`atip::Envelope::exit`]).

use serde_json::Value;

use atip::{CodeInfo, Condition, Envelope, Error, Meta, ReasonInfo, WarningInfo};

/// The tool name every envelope and every text error carries.
pub const TOOL: &str = "atip";
/// The version of the checker, `meta.toolVersion`.
pub const VERSION: &str = env!("CARGO_PKG_VERSION");
/// The version of the report `atip check` answers, and of what a failure before an operation resolved would have answered
/// (ATIP-0001 1.7).
pub const REPORT_VERSION: &str = "1.0";

/// The reserved reasons of `INPUT_INVALID` (ATIP-0002 4.3) that the CLI processing of a request emits.
const INPUT_INVALID_REASONS: [ReasonInfo; 12] = [
    ReasonInfo {
        reason: "BATCH_UNSUPPORTED",
        meaning: "--input holds an array or NDJSON, and the operation takes no batch",
        fix: "Give --input one JSON object.",
    },
    ReasonInfo {
        reason: "CONSTRAINT",
        meaning: "the arguments break a relation of the operation's constraints",
        fix: "Give or leave out the argument `field` points at, as the constraint says.",
    },
    ReasonInfo {
        reason: "CONTROL_IN_DOCUMENT",
        meaning: "a control argument is a key of --input",
        fix: "Give the control argument as its flag on the command line.",
    },
    ReasonInfo {
        reason: "EMPTY",
        meaning: "the --input source is empty",
        fix: "Give --input one JSON object.",
    },
    ReasonInfo {
        reason: "INVALID_VALUE",
        meaning: "an argument's value breaks its type, possible values or domain",
        fix: "Give the argument `field` points at a value of its type and domain.",
    },
    ReasonInfo {
        reason: "MISSING_ARGUMENT",
        meaning: "a required argument is missing",
        fix: "Give the argument `field` points at.",
    },
    ReasonInfo {
        reason: "NOT_JSON",
        meaning: "the --input source is not JSON",
        fix: "Give --input one JSON object.",
    },
    ReasonInfo {
        reason: "NOT_OBJECT",
        meaning: "the --input source is JSON but not an object",
        fix: "Give --input one JSON object.",
    },
    ReasonInfo {
        reason: "STDIN_TTY",
        meaning: "--input - was given while stdin is a terminal",
        fix: "Pipe the document into stdin, or give it inline.",
    },
    ReasonInfo {
        reason: "SYNTAX",
        meaning: "the command line does not parse: an option without its value, an operand too many, --input twice",
        fix: "Write the command line as atip schema --json describes it.",
    },
    ReasonInfo {
        reason: "UNKNOWN_ARGUMENT",
        meaning: "an option or a key of --input is no argument of the operation",
        fix: "Use the arguments atip schema --json lists for the operation.",
    },
    ReasonInfo {
        reason: "UNREADABLE",
        meaning: "the --input file cannot be read",
        fix: "Give the path of a readable file.",
    },
];

/// The reasons under `FIXTURE_INVALID` (ATIP-0002 6), sorted by name.
pub const FIXTURE_INVALID_REASONS: [ReasonInfo; 5] = [
    ReasonInfo {
        reason: "NOT_JSON",
        meaning: "the fixture file is not JSON",
        fix: "Write the fixture as one JSON object.",
    },
    ReasonInfo {
        reason: "PREPARE_FAILED",
        meaning: "a prepare program of the fixture did not exit 0, or runs the binary under test",
        fix: "Run the prepare program named in the message by hand and fix what it reports.",
    },
    ReasonInfo {
        reason: "SETUP_FAILED",
        meaning: "a setup request of the fixture did not succeed",
        fix: "Send the setup request named in the message by hand and fix what it reports.",
    },
    ReasonInfo {
        reason: "UNREADABLE",
        meaning: "the fixture file cannot be read",
        fix: "Pass the path of a readable file as fixture.",
    },
    ReasonInfo {
        reason: "WRONG_SHAPE",
        meaning: "a member of the fixture has the wrong shape, an unknown value, or names what the tool's catalog does not have",
        fix: "Fix the member the message names.",
    },
];

/// `atip`'s error registry (ATIP-0002 5), sorted by code: the core codes it registers and its own codes, each
/// `<SUBJECT>_<CONDITION>` with the condition's `refused` and `retryable` ([`CodeInfo::of`] builds no other row).
pub static ERRORS: [CodeInfo; 14] = [
    CodeInfo::core(
        "AUTHENTICATION_REQUIRED",
        "atip takes no credential; a universal core code every tool registers",
        "Nothing to do: atip never asks for a credential.",
        &[],
    ),
    CodeInfo::of(
        "BINARY_INVALID",
        Condition::Invalid,
        "the binary named by bin does not exist, is not a file, is not executable, or cannot be started",
        "Pass bin the path of a built, executable binary, or the name of one on PATH.",
        &[],
    ),
    CodeInfo::core(
        "CURSOR_INVALID",
        "the cursor of skills list is not one it issued for these arguments, or its position is gone",
        "Pass the nextCursor skills list returned with the same arguments, or list again without a cursor.",
        &atip::cursor::CURSOR_INVALID_REASONS,
    ),
    CodeInfo::of(
        "FIXTURE_INVALID",
        Condition::Invalid,
        "the fixture file cannot be read, is not valid JSON, has a bad shape, or its prepare or setup failed",
        "Fix the member the message names, or the prepare program or setup request, then run atip check again.",
        &FIXTURE_INVALID_REASONS,
    ),
    CodeInfo::core(
        "INPUT_CONFLICT",
        "the command line and --input give one argument different values",
        "Give the argument once, on the command line or in --input.",
        &[],
    ),
    CodeInfo::core(
        "INPUT_INVALID",
        "the request cannot be decoded, or the input document breaks a type, requirement, constraint or domain",
        "Fix the member field points at; atip schema --json describes every argument.",
        &INPUT_INVALID_REASONS,
    ),
    CodeInfo::core(
        "INPUT_TOO_LARGE",
        "the --input source is longer than the operation's input.maxBytes",
        "Give a shorter document.",
        &[ReasonInfo {
            reason: "TOO_MANY_BYTES",
            meaning: "the --input source is longer than input.maxBytes",
            fix: "Give a shorter document.",
        }],
    ),
    CodeInfo::core(
        "INTERNAL",
        "a bug in atip",
        "Report it at https://github.com/journeyWorker/atip/issues with the command line.",
        &[],
    ),
    CodeInfo::of(
        "LEVEL_FAILED",
        Condition::Failed,
        "a MUST check of the level failed or is unprovided",
        "Read data.checks, fix every check whose result is fail or unprovided, then run atip check again.",
        &[],
    ),
    CodeInfo::core(
        "OPERATION_NOT_FOUND",
        "a command word is no operation or collection of atip",
        "Use one of expected; atip schema --json lists the operations.",
        &[],
    ),
    CodeInfo::core(
        "OPERATION_REQUIRED",
        "atip was run without an operation, or with a collection",
        "Run one of the operations in expected.",
        &[],
    ),
    CodeInfo::of_retryable(
        "SCRATCH_FAILED",
        Condition::Failed,
        true,
        "the checks had started when a copy of the fixture state under TMPDIR could not be made, measured or removed",
        "Free space under TMPDIR, or point TMPDIR at a writable directory, then run atip check again: it writes nothing outside its scratch copies, so a repeat is safe.",
        &[],
    ),
    CodeInfo::of(
        "SCRATCH_UNAVAILABLE",
        Condition::Unavailable,
        "the scratch space under TMPDIR cannot be used now: it is missing, not writable or full",
        "Free space under TMPDIR, or point TMPDIR at a writable directory where atip check can build the fixture state, then run atip check again.",
        &[],
    ),
    atip::project::SKILL_NOT_FOUND,
];

/// `atip`'s warning registry (ATIP-0003 1), sorted by code.
pub static WARNINGS: [WarningInfo; 1] = [WarningInfo {
    code: "SHOULD_FAILED",
    meaning: "a SHOULD check failed: an advisory, which never fails the level",
    fix: "Read data.checks for the checks whose strength is SHOULD and whose result is fail.",
}];

/// The row of `code`.
///
/// # Panics
/// When `code` is not in [`ERRORS`]: a bug of this build, which every call site names by a literal.
pub fn row(code: &str) -> &'static CodeInfo {
    atip::find_code(&ERRORS, code).expect("atip emits only the codes it registers")
}

/// The error of atip's own code `code` with `message`.
pub fn error(code: &str, message: impl Into<String>) -> Error {
    Error::new(row(code), message)
}

/// `FIXTURE_INVALID` with its `reason`, `field` `/fixture`.
pub fn fixture_invalid(reason: &'static str, message: impl Into<String>) -> Error {
    error("FIXTURE_INVALID", message)
        .reason(reason)
        .field("/fixture")
}

/// What one request of `atip` answers: the envelope, and in text mode what stdout carries on success.
#[derive(Debug, Clone)]
pub struct Answer {
    pub envelope: Envelope<Value>,
    /// The text a person reads on stdout without `--json` (the report, the guide); `None` prints the `data` as JSON.
    pub text: Option<String>,
    /// More lines for stderr in text mode after a failure (the check list of a failed level).
    pub detail: Option<String>,
}

/// The `meta` of an answer of `operation` (`None` before one resolved), whose `data` follows `schema_version`.
pub fn meta(operation: Option<&str>, schema_version: &str) -> Meta {
    let meta = Meta::new(TOOL, VERSION, schema_version);
    match operation {
        Some(operation) => meta.operation(operation),
        None => meta,
    }
}

/// The `meta.schemaVersion` of an answer of `operation` (ATIP-0001 1.7): the declared minor for `schema`, `1.0` for the
/// others and before an operation resolved.
pub fn schema_version(operation: Option<&str>) -> &'static str {
    if operation == Some("schema") {
        atip::CONTRACT_VERSION
    } else {
        REPORT_VERSION
    }
}

/// A success of `operation` with `data`.
pub fn success(operation: &str, data: Value, text: Option<String>) -> Answer {
    Answer {
        envelope: Envelope::success(data, meta(Some(operation), schema_version(Some(operation)))),
        text,
        detail: None,
    }
}

/// A page of `operation` with `meta.page`, `meta.next` (the step that continues it) and `meta.fields` (ATIP-0028 1, ATIP-0030 1.1).
pub fn listed(
    operation: &str,
    arguments: &serde_json::Map<String, Value>,
    listed: crate::guides::Listed,
) -> Answer {
    let mut meta = meta(Some(operation), schema_version(Some(operation)));
    if let Some(cursor) = &listed.page.next_cursor {
        meta = meta.next(atip::cursor::next_page(operation, arguments, cursor));
    }
    if let Some(fields) = listed.fields {
        meta = meta.fields(fields);
    }
    Answer {
        envelope: Envelope::success(listed.data, meta.page(listed.page)),
        text: None,
        detail: None,
    }
}

/// A failure in `operation` (`None` before one resolved).
pub fn failure(operation: Option<&str>, error: Error) -> Answer {
    Answer {
        envelope: Envelope::failure(error, meta(operation, schema_version(operation))),
        text: None,
        detail: None,
    }
}

#[cfg(test)]
mod tests {
    use super::{ERRORS, WARNINGS, failure, row};

    #[test]
    fn the_registries_are_sorted_and_every_row_follows_its_condition() {
        assert!(ERRORS.windows(2).all(|pair| pair[0].code < pair[1].code));
        assert!(WARNINGS.windows(2).all(|pair| pair[0].code < pair[1].code));
        for entry in &ERRORS {
            assert_eq!(
                atip::registration_problem(entry.code, entry.refused, entry.retryable),
                None,
                "{}",
                entry.code
            );
            assert!(
                entry
                    .reasons
                    .windows(2)
                    .all(|pair| pair[0].reason < pair[1].reason)
            );
        }
        assert!(row("SCRATCH_FAILED").retryable && !row("SCRATCH_FAILED").refused);
    }

    #[test]
    fn a_failure_before_an_operation_resolved_has_no_operation_and_version_1_0() {
        let answer = failure(None, atip::Error::core("OPERATION_REQUIRED", "m"));
        let line = atip::line(&answer.envelope);
        assert!(
            line.contains(r#""contract":"atip/2","contractVersion":"2.0","schemaVersion":"1.0""#),
            "{line}"
        );
        assert!(!line.contains("\"operation\""), "{line}");
        assert_eq!(answer.envelope.exit(), 2);
    }
}
