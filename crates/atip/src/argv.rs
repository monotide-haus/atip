//! The command line as it stands before clap reads it: whether a run is in JSON mode (ATIP-0010 1.4) and the refusal of
//! a malformed argv (ATIP-0033 2.4 and 2.5).
//!
//! An invocation is in JSON mode whenever the argv element `--json` appears anywhere before the first `--` element, even
//! when argv parsing subsequently fails, so that every parse or framing failure with `--json` prints a JSON failure
//! envelope on stdout and stderr stays empty (ATIP-0010 2.1, 2.2). The mode comes from two places: argv, read with
//! [`wants_json`] before the parse has produced a command (a usage error must already answer in JSON), and the parsed
//! command's own `--json` flag, which the tool records with [`set_json_mode`] once it has one.
//!
//! Which argv is malformed is the contract's rule, not the parser's, so [`argv_refusal`] reads argv against the catalog
//! and a tool calls it before clap.

use std::ffi::OsStr;
use std::sync::atomic::{AtomicBool, Ordering};

use serde_json::Value;

use crate::catalog::{Catalog, is_repeatable, list, name_of, value_type_of};
use crate::error::Error;
use crate::help::{self, Resolved};
use crate::id;
use crate::input::unknown_argument;

static JSON_MODE: AtomicBool = AtomicBool::new(false);

/// Marks the process as running in JSON mode: stderr stays empty.
pub fn set_json_mode(json: bool) {
    JSON_MODE.store(json, Ordering::Relaxed);
}

/// Whether the command runs with `--json`, as recorded by [`set_json_mode`].
pub fn json_mode() -> bool {
    JSON_MODE.load(Ordering::Relaxed)
}

/// Whether `args` (the words after the program name) ask for `--json`: the element `--json` anywhere before the first
/// `--` element (ATIP-0010 1.4), before or after the command words.
pub fn wants_json<I, S>(args: I) -> bool
where
    I: IntoIterator<Item = S>,
    S: AsRef<OsStr>,
{
    args.into_iter()
        .take_while(|arg| arg.as_ref() != "--")
        .any(|arg| arg.as_ref() == "--json")
}

/// [`wants_json`] over this process's own argv, read because the parse may not have produced a command yet.
pub fn argv_wants_json() -> bool {
    wants_json(std::env::args_os().skip(1))
}

/// An option as one element of argv spells it.
enum Spelled<'a> {
    Long(&'a str),
    Short(char),
}

/// What an option of the command line takes.
#[derive(Clone, Copy)]
enum Takes {
    /// `--help`, `-h`, `--version`, `-V`: no value, and text for a person instead of a run.
    Text,
    /// No value (a boolean, a count, `--json`); given again it means what it means once, a count one more.
    Nothing,
    /// One value, given once.
    One,
    /// One value each time it is given.
    Several,
}

/// Whether an element before `--` is a word: a command word, a value or an operand (ATIP-0033 2.1). An empty element is
/// one, and so is `-` alone.
fn is_word(element: &str) -> bool {
    element == "-" || !element.starts_with('-')
}

/// `--name`, `--name=value` or `-x` (ATIP-0033 2.1): the option and the value joined to it; `None` for an element of no
/// such form.
fn spelled(element: &str) -> Option<(Spelled<'_>, Option<&str>)> {
    if let Some(rest) = element.strip_prefix("--") {
        let (name, value) = match rest.split_once('=') {
            Some((name, value)) => (name, Some(value)),
            None => (rest, None),
        };
        return id::is_word(name).then_some((Spelled::Long(name), value));
    }
    let mut letters = element.strip_prefix('-')?.chars();
    let letter = letters.next().filter(char::is_ascii_alphabetic)?;
    letters
        .next()
        .is_none()
        .then_some((Spelled::Short(letter), None))
}

/// The option `option` among the transport flags (ATIP-0033 4) and the options of `arguments`: its name and what it
/// takes. The name of an operand is no option.
fn declared<'a>(arguments: &'a [Value], option: &Spelled<'_>) -> Option<(&'a str, Takes)> {
    let named = match option {
        Spelled::Long("help" | "version") | Spelled::Short('h' | 'V') => {
            return Some(("help", Takes::Text));
        }
        Spelled::Long("json") => return Some(("json", Takes::Nothing)),
        Spelled::Long("input") => return Some(("input", Takes::One)),
        Spelled::Long(flag) => id::argument_of_flag(flag),
        Spelled::Short(_) => None,
    };
    let argument = arguments
        .iter()
        .filter(|argument| !argument["cli"]["position"].is_number())
        .find(|argument| match option {
            Spelled::Long(_) => named.as_deref() == Some(name_of(argument)),
            Spelled::Short(letter) => argument["cli"]["short"]
                .as_str()
                .is_some_and(|short| short.chars().eq([*letter])),
        })?;
    let takes = if value_type_of(argument) == "boolean" || argument["cli"]["count"] == true {
        Takes::Nothing
    } else if is_repeatable(argument) {
        Takes::Several
    } else {
        Takes::One
    };
    Some((name_of(argument), takes))
}

fn syntax(message: impl Into<String>) -> Error {
    Error::core("INPUT_INVALID", message)
        .reason("SYNTAX")
        .field("")
}

/// The first element of `args` at fault, else an operand too many (ATIP-0033 2.5). `path` holds the places of the command
/// words.
fn fault(operation: &str, arguments: &[Value], args: &[String], path: &[usize]) -> Option<Error> {
    let mut given: Vec<&str> = Vec::new();
    let mut operands = 0;
    let mut at = 0;
    while let Some(element) = args.get(at) {
        if element == "--" {
            operands += args.len() - at - 1;
            break;
        }
        if is_word(element) {
            if !path.contains(&at) {
                operands += 1;
            }
            at += 1;
            continue;
        }
        let Some((option, joined)) = spelled(element) else {
            return Some(syntax(
                "an element before `--` that starts with `-` is no option: give `--name`, `--name=value` or `-x`",
            ));
        };
        let Some((name, takes)) = declared(arguments, &option) else {
            let undeclared = match option {
                Spelled::Long(flag) => {
                    id::argument_of_flag(flag).unwrap_or_else(|| id::camel_case(flag))
                }
                Spelled::Short(letter) => letter.to_string(),
            };
            let expected = arguments
                .iter()
                .map(|argument| name_of(argument).to_string())
                .collect();
            return Some(unknown_argument(operation, expected, &undeclared));
        };
        // the option as written, without a value: a declared one, which a message may name
        let flag = element.split('=').next().unwrap_or_default();
        match takes {
            Takes::Text | Takes::Nothing if joined.is_some() => {
                return Some(syntax(format!("`{flag}` takes no value")));
            }
            // the text is printed instead of a run
            Takes::Text => return None,
            Takes::Nothing => {}
            Takes::One | Takes::Several => {
                if matches!(takes, Takes::One) {
                    if given.contains(&name) {
                        return Some(syntax(format!("`{flag}` is given twice")));
                    }
                    given.push(name);
                }
                if joined.is_none() {
                    if args.get(at + 1).is_none_or(|next| !is_word(next)) {
                        return Some(syntax(format!(
                            "`{flag}` takes a value; join one that starts with `-`: `--name=value`"
                        )));
                    }
                    at += 1;
                }
            }
        }
        at += 1;
    }
    let positions = arguments
        .iter()
        .filter(|argument| argument["cli"]["position"].is_number());
    let unbounded = positions
        .clone()
        .any(|argument| argument["cli"]["variadic"] == true);
    (!unbounded && operands > positions.count())
        .then(|| syntax("an operand the operation has no position for"))
}

/// The refusal of the command line `args` (the words after the program name) over the CLI catalog `catalog`, or `None`
/// for one clap may read. A tool calls it before clap parses.
///
/// The order is ATIP-0033 2.5: the command words are resolved first, an unknown word `OPERATION_NOT_FOUND`; with
/// `--json`, `--help` and `--version` are answered next, by [`crate::help::json_request`], so argv that asks for them is
/// `None` here; then argv that names no operation is `OPERATION_REQUIRED`; then the first element before `--` that a case
/// of 2.4 names is the refusal (a missing value, a value on a switch, an option given twice, an element that is no option,
/// an undeclared option with `expected` the declared arguments); last, an operand beyond the positions. In text mode
/// `--help` and `--version` end the reading where they stand, as clap prints their text there. The values are not read.
///
/// With the refusal comes what the command words resolved to: the answer's `meta.operation`.
///
/// A switch given again is no fault, so the clap command sets `args_override_self(true)`. When clap then refuses a value,
/// [`crate::input::framing_refusal`] comes first.
pub fn argv_refusal(catalog: &Catalog, args: &[String]) -> Option<(Resolved, Error)> {
    if help::json_request(args).is_some() {
        return None;
    }
    // the command words, after and between the options every operation takes
    let shared = list(&catalog.tree["arguments"]);
    let (mut words, mut path) = (Vec::new(), Vec::new());
    let mut at = 0;
    while let Some(element) = args.get(at) {
        if is_word(element) {
            words.push(element.clone());
            path.push(at);
            if words.len() == 2 || !catalog.collections.contains_key(element.as_str()) {
                break;
            }
            at += 1;
            continue;
        }
        let Some((option, joined)) = spelled(element) else {
            break;
        };
        let Some((_, takes)) = declared(shared, &option) else {
            break;
        };
        match takes {
            Takes::Text if joined.is_none() => {
                return help::resolve(catalog, &words)
                    .err()
                    .map(|error| (Resolved::Root, error));
            }
            Takes::Text | Takes::Nothing => {
                if joined.is_some() {
                    break;
                }
            }
            Takes::One | Takes::Several => {
                if joined.is_none() {
                    if args.get(at + 1).is_none_or(|next| !is_word(next)) {
                        break;
                    }
                    at += 1;
                }
            }
        }
        at += 1;
    }
    let operation = match help::require_operation(catalog, &words) {
        Ok(operation) => operation,
        Err(refused) => return Some(refused),
    };
    let arguments = catalog
        .operation(&operation)
        .map_or_else(Vec::new, |document| catalog.full_arguments(document));
    fault(&operation, &arguments, args, &path).map(|error| (Resolved::Operation(operation), error))
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::{argv_refusal, wants_json};
    use crate::catalog::Catalog;
    use crate::help::Resolved;

    #[test]
    fn json_is_wanted_by_the_element_before_the_first_double_dash() {
        assert!(wants_json(["member", "list", "--json"]));
        assert!(wants_json(["--json", "member", "list"]));
        assert!(wants_json(["member", "--json", "--bogus"]));
        assert!(!wants_json(["member", "list"]));
        assert!(!wants_json(["member", "list", "--", "--json"]));
        assert!(!wants_json(["member", "list", "--json-lines", "--json=1"]));
        assert!(!wants_json(Vec::<&str>::new()));
    }

    fn catalog() -> Catalog {
        let mut catalog = Catalog::new("acme", "1.0.0");
        for data in [
            json!({"kind": "tree", "binding": "cli", "arguments": []}),
            json!({"kind": "collection", "collection": "members",
                "operations": [{"operation": "members.get"}, {"operation": "members.list"}]}),
            json!({"kind": "operation", "operation": "members.get", "arguments": ["id"]}),
            json!({"kind": "operation", "operation": "members.list", "arguments": [
                {"name": "team", "valueType": "string", "cli": {"short": "t"}},
                {"name": "all", "valueType": "boolean", "cli": {"short": "a"}},
                {"name": "verbose", "valueType": "integer", "cli": {"count": true, "short": "v"}},
                {"name": "joinedAfter", "valueType": "string"},
                {"name": "tag", "valueType": "string", "repeatable": true}
            ]}),
            json!({"kind": "operation", "operation": "tag", "arguments": [
                {"name": "names", "valueType": "string", "repeatable": true,
                    "cli": {"position": 0, "variadic": true}}
            ]}),
        ] {
            catalog.insert(data);
        }
        catalog
    }

    /// `(code, reason, field)` of the refusal of `args`.
    fn refused(args: &[&str]) -> Option<(String, Option<&'static str>, Option<String>)> {
        let args: Vec<String> = args.iter().map(ToString::to_string).collect();
        argv_refusal(&catalog(), &args).map(|(_, error)| {
            (
                error.code().to_string(),
                error.reason_name(),
                error.field_pointer().map(str::to_string),
            )
        })
    }

    fn syntax() -> Option<(String, Option<&'static str>, Option<String>)> {
        Some((
            "INPUT_INVALID".to_string(),
            Some("SYNTAX"),
            Some(String::new()),
        ))
    }

    fn undeclared(field: &str) -> Option<(String, Option<&'static str>, Option<String>)> {
        Some((
            "INPUT_INVALID".to_string(),
            Some("UNKNOWN_ARGUMENT"),
            Some(field.to_string()),
        ))
    }

    #[test]
    fn each_case_of_the_table_has_its_reason_and_field() {
        for args in [
            // value missing
            &["members", "list", "--team"][..],
            &["members", "list", "--team", "--all"],
            &["members", "list", "--team", "-x"],
            &["members", "list", "--team", "--"],
            &["members", "list", "-t"],
            &["members", "list", "--input"],
            &["members", "list", "--tag"],
            // value on a switch
            &["members", "list", "--all=true"],
            &["members", "list", "--all="],
            &["members", "list", "--verbose=2"],
            &["members", "list", "--json=true", "--json"],
            &["members", "list", "--help=1"],
            &["members", "list", "--version=1"],
            // option repeated
            &["members", "list", "--team", "core", "--team", "ops"],
            &["members", "list", "--team=core", "-t", "core"],
            &["members", "list", "--input={}", "--input={}"],
            &["--input={}", "members", "list", "--input={}"],
            // no option
            &["members", "list", "--=x"],
            &["members", "list", "--Team", "x"],
            &["members", "list", "-ab"],
            // bundled letters of declared options, which clap alone would accept
            &["members", "list", "-av"],
            &["members", "list", "-t=core"],
            &["members", "list", "-tcore"],
            &["members", "list", "-h=1"],
            &["members", "list", "-1"],
            // operand beyond the positions
            &["members", "get", "7", "8"],
            &["members", "get", "7", "--", "8"],
            &["members", "list", "--", "--team", "ops"],
            &["members", "list", ""],
        ] {
            assert_eq!(refused(args), syntax(), "{args:?}");
        }
        for (args, field) in [
            (&["members", "list", "--bogus-xyz"][..], "/bogusXyz"),
            (&["members", "list", "--bogus-xyz=1"], "/bogusXyz"),
            (&["members", "list", "--tea", "x"], "/tea"),
            (&["members", "list", "-x"], "/x"),
            (&["members", "get", "--id", "7"], "/id"),
        ] {
            assert_eq!(refused(args), undeclared(field), "{args:?}");
        }
    }

    #[test]
    fn argv_of_the_grammar_is_left_to_clap() {
        for args in [
            &["members", "list"][..],
            &["members", "list", "--team", "core", "--all", "--json"],
            &["members", "list", "--team=-core"],
            &["members", "list", "-t", "-"],
            &["members", "list", "--team", ""],
            &["members", "list", "--joined-after=2020"],
            // a switch given again means what it means once
            &[
                "members", "list", "--all", "--all", "-a", "--json", "--json",
            ],
            &["members", "list", "--verbose", "-v"],
            &["members", "list", "--tag", "a", "--tag=b"],
            &["--json", "members", "list"],
            &["members", "--json", "list"],
            &["--input", "-", "members", "list"],
            &["members", "get", "7"],
            &["members", "get", "--", "--full"],
            &["tag", "a", "b", "--", "--c"],
            // the text flags
            &["--help"],
            &["--version"],
            &["members", "-h"],
            &["members", "get", "--help"],
            &["--help", "--json"],
            &["members", "list", "--help", "--json", "--bogus"],
        ] {
            assert_eq!(refused(args), None, "{args:?}");
        }
    }

    #[test]
    fn of_several_faults_the_first_in_order_is_the_answer() {
        let code = |args: &[&str]| refused(args).map(|(code, _, _)| code);
        for args in [
            &["--bogus"][..],
            &["--bogus", "members", "list"],
            &["members", "--bogus"],
            &["--", "members"],
            &["--input"],
        ] {
            assert_eq!(
                code(args).as_deref(),
                Some("OPERATION_REQUIRED"),
                "{args:?}"
            );
        }
        assert_eq!(
            code(&["nosuch", "--bogus"]).as_deref(),
            Some("OPERATION_NOT_FOUND")
        );
        for args in [
            &["members", "get", "--bogus", "a b"][..],
            &["members", "list", "--bogus", "--team"],
            &["members", "list", "--input=./missing-xyz.json", "--bogus"],
            &["members", "get", "7", "8", "--bogus"],
        ] {
            assert_eq!(refused(args), undeclared("/bogus"), "{args:?}");
        }
        assert_eq!(
            refused(&["members", "list", "--input={nope", "--team"]),
            syntax()
        );
        assert_eq!(refused(&["members", "list", "--team", "--bogus"]), syntax());
    }

    #[test]
    fn an_undeclared_option_lists_every_declared_argument_under_its_operation() {
        let args = ["members", "list", "--bogus"].map(str::to_string);
        let (resolved, error) = argv_refusal(&catalog(), &args).expect("a refusal");
        assert_eq!(resolved, Resolved::Operation("members.list".to_string()));
        assert_eq!(
            error.expected_values(),
            ["team", "all", "verbose", "joinedAfter", "tag"]
        );
    }
}
