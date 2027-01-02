//! The CLI processing of one request, steps 1–3 of ATIP-0024 1.1 as ATIP-0034 3.2 orders them, for one operation.
//!
//! [`read`] turns what a parse of the tool's clap command left (`ArgMatches`) and the process around it (the environment,
//! stdin, files: [`Host`]) into the operation's input document, or into the refusal that stops the request:
//!
//! 1. **Read and frame** `--input <JSON|FILE|->` ([`frame`], ATIP-0034 1 and 2, ATIP-0047 1.1): `input.maxBytes` before parsing
//!    (`INPUT_TOO_LARGE`, `TOO_MANY_BYTES`), then `EMPTY`, `UNREADABLE`, `STDIN_TTY`, `NOT_JSON`, `NOT_OBJECT`,
//!    `BATCH_UNSUPPORTED` or `CONTROL_IN_DOCUMENT` (`INPUT_INVALID`), a batch over `input.maxItems` `TOO_MANY_ITEMS`,
//!    all with `field` `""` except where a member or item is at fault (`/<key>`, `/<index>`, `/<index>/…`). `--input` given twice is
//!    `SYNTAX`.
//! 2. **Parse argv** ([`argv_document`]): only the values the command line gave, each argument named with
//!    [`id::clap_argument_name`] and typed by its `valueType` (ATIP-0033 2.3): an integer word is
//!    `-?(0|[1-9][0-9]*)` within ±(2^53−1), a number is in JSON syntax, a `json` word is parsed (a top-level `null`
//!    refused), a comma list is split with an empty piece refused, a count is the number of occurrences.
//! 3. **Merge** ([`merge`]): the same value given on both sides merges, a different one is `INPUT_CONFLICT`, `field`
//!    `/<name>`.
//! 4. **Fill** the absent arguments from `cli.env`, then from `default`; what is filled is not given for constraints.
//! 5. **Validate** ([`validate`]) the document against the `Input` the operation's arguments derive (ATIP-0019 3.1) without a
//!    JSON Schema validator: `UNKNOWN_ARGUMENT`, `MISSING_ARGUMENT`, `INVALID_VALUE` (type, `possibleValues`, and the
//!    domain, by [`domain::admits`]), or the tool's `IDEMPOTENCY_KEY_REQUIRED` for a missing key (ATIP-0043 1 step 10);
//!    several errors are listed in `details`, each with its own code. Then the `constraints`
//!    ([`check_constraints`]) with their `code` or `INPUT_INVALID` (reason `CONSTRAINT`), `field` an argument the caller
//!    can add or remove, and the pairing of `commit` and `planDigest` ([`crate::plan::mode`]).
//!
//! A batch runs steps 2–5 on every item before anything executes, and refuses with `field` `/<index>/…`.
//!
//! The operation is described by [`Spec`]: its full argument set (ATIP-0019 5.1) as [`doc::Argument`]s, its constraints,
//! its `input` bound, and the tool's error registry, which resolves the `code` of a constraint and of a missing key.
//! [`reserved`] is a reserved argument as an `Argument`, for the set a tool assembles. HTTP and MCP read the request
//! body with [`document`]: steps 4 and 5 without argv and without `cli.env`.

use std::collections::BTreeSet;
use std::io::{IsTerminal, Read as _};

use clap::{ArgAction, ArgMatches, Command, parser::ValueSource};
use serde_json::{Map, Number, Value};

use crate::catalog::{self, Catalog, SAFE_INTEGER};
use crate::condition::{KEY_REQUIRED, core_code};
use crate::doc::{Argument, ArgumentItem, Cli, Constraint, InputDoc, Output, Rule, ValueType};
use crate::domain;
use crate::error::{CodeInfo, Error, Hint, ReasonInfo, find_code, pointer};
use crate::fields;
use crate::help::nearest;
use crate::id;
use crate::plan;
use crate::query::{self, QueryArguments};
use crate::step::is_control;

/// The names no operation defines as an argument: CLI transport flags (ATIP-0019 4.3).
const TRANSPORT: [&str; 4] = ["json", "input", "help", "version"];

/// One operation as the request processing sees it.
#[derive(Debug, Clone, Copy)]
pub struct Spec<'a> {
    /// The operation id.
    pub operation: &'a str,
    /// The full argument set: its own, the shared and reserved ones it names, and `fields` when an output declares it
    /// (ATIP-0019 5.1, ATIP-0022 7).
    pub arguments: &'a [Argument],
    pub constraints: &'a [Constraint],
    pub input: InputDoc,
    /// The tool's error registry, sorted by code ([`find_code`]): what the `code` of a constraint and of a missing key
    /// resolves in.
    pub errors: &'a [CodeInfo],
    /// The catalog of the binding: the operation's collection, its `query` registry, the registries of its relations'
    /// targets and the actions an `id` or `parent` never equals (ATIP-0018 1.3 R2, ATIP-0031 and ATIP-0032).
    pub catalog: &'a Catalog,
}

/// The process a request runs in: the environment, stdin and the file system. [`Process`] is the real one.
pub trait Host {
    /// The value of the environment variable `name`.
    fn env(&self, name: &str) -> Option<String>;
    /// Whether stdin is attached to a terminal.
    fn stdin_is_terminal(&self) -> bool;
    /// Stdin.
    fn stdin(&self) -> Box<dyn std::io::Read>;
    /// The file at `path`, relative to the current working directory.
    ///
    /// # Errors
    /// When it cannot be opened.
    fn open(&self, path: &str) -> std::io::Result<Box<dyn std::io::Read>>;
}

/// The real environment, standard input and file system.
#[derive(Debug, Clone, Copy, Default)]
pub struct Process;

impl Host for Process {
    fn env(&self, name: &str) -> Option<String> {
        std::env::var(name).ok()
    }

    fn stdin_is_terminal(&self) -> bool {
        std::io::stdin().is_terminal()
    }

    fn stdin(&self) -> Box<dyn std::io::Read> {
        Box::new(std::io::stdin())
    }

    fn open(&self, path: &str) -> std::io::Result<Box<dyn std::io::Read>> {
        Ok(Box::new(std::fs::File::open(path)?))
    }
}

/// One request's input document, ready to execute.
#[derive(Debug, Clone, PartialEq)]
pub struct Request {
    /// The whole validated document: what was given, the environment and defaults filled in, a whole number as an integer,
    /// a `false` switch left out. This is what a cursor binds ([`crate::cursor`]) and the operation runs on.
    pub arguments: Map<String, Value>,
    /// What the command line and `--input` gave: what `constraints` are judged on.
    pub given: Map<String, Value>,
    defaulted: BTreeSet<String>,
}

impl Request {
    /// The arguments a step carries to repeat the request (ATIP-0021 1.1): the whole document without what a default filled,
    /// which the same operation fills again; an environment value stays, so the step runs as it stands anywhere.
    pub fn carried(&self) -> Map<String, Value> {
        self.arguments
            .iter()
            .filter(|(name, _)| !self.defaulted.contains(*name))
            .map(|(name, value)| (name.clone(), value.clone()))
            .collect()
    }
}

/// What a command line asked for.
#[derive(Debug, Clone, PartialEq)]
pub enum Received {
    One(Request),
    /// The items of a batch, each preflighted (ATIP-0047 2).
    Batch(Vec<Request>),
}

/// What `--input` held (ATIP-0034 2.1, ATIP-0047 1.1).
#[derive(Debug, Clone, PartialEq)]
pub enum Frame {
    One(Map<String, Value>),
    Batch(Vec<Map<String, Value>>),
}

const fn row(reason: &'static str, meaning: &'static str, fix: &'static str) -> ReasonInfo {
    ReasonInfo {
        reason,
        meaning,
        fix,
    }
}

/// The reasons of `INPUT_INVALID`, the closed list of ATIP-0002 4.3 (`spec/registries/reasons.json`), sorted by name: the
/// `reasons` of the code's row in a tool's error registry. A tool gives its row the ones of the bindings it serves:
/// `BODY_TIMEOUT` is HTTP's, `BATCH_UNSUPPORTED`, `STDIN_TTY` and `UNREADABLE` are the CLI's and `WRONG_TOOL` is MCP's.
pub const INPUT_INVALID_REASONS: &[ReasonInfo] = &[
    row(
        "BATCH_UNSUPPORTED",
        "The input is an array or NDJSON, and the operation takes no batch",
        "Give one JSON object",
    ),
    row(
        "BODY_TIMEOUT",
        "The request body was not complete in the time the server allows",
        "Send the whole body again",
    ),
    row(
        "CONSTRAINT",
        "The arguments break a relation of the operation's constraints",
        "Give or leave out the argument `field` points at, as the constraint says",
    ),
    row(
        "CONTROL_IN_DOCUMENT",
        "A control argument is a key of the input document",
        "Give the control argument on the command line",
    ),
    row("EMPTY", "The input source is empty", "Give one JSON object"),
    row(
        "INVALID_VALUE",
        "An argument's value breaks its type, possible values or domain",
        "Give the argument `field` points at a value of its type and domain",
    ),
    row(
        "MISSING_ARGUMENT",
        "A required argument is missing",
        "Give the argument `field` points at",
    ),
    row("NOT_JSON", "The input is not JSON", "Give one JSON object"),
    row(
        "NOT_OBJECT",
        "The input is JSON and not an object",
        "Give one JSON object",
    ),
    row(
        "OPERATOR_NOT_ALLOWED",
        "A `$` operator of `where` is not allowed there",
        "Use one of the operators in `expected`",
    ),
    row(
        "RELATION_NOT_ALLOWED",
        "A key of `include` is no relation of the collection",
        "Use one of the relations in `expected`",
    ),
    row(
        "SORT_NOT_ALLOWED",
        "An entry of `sort` names a field that is not sortable",
        "Use one of the fields in `expected`",
    ),
    row(
        "STDIN_TTY",
        "The input is to be read from standard input, which is a terminal",
        "Pipe the document to standard input, or give it inline",
    ),
    row(
        "SYNTAX",
        "The request is malformed",
        "Write the request as the operation's `schema` answer describes it",
    ),
    row(
        "UNKNOWN_ARGUMENT",
        "A given argument is not one the operation declares there",
        "Use the arguments in `expected`",
    ),
    row(
        "UNKNOWN_FIELD",
        "A key of `where` is no queryable field of the collection",
        "Use one of the fields in `expected`",
    ),
    row(
        "UNREADABLE",
        "The input file cannot be read",
        "Give the path of a readable file",
    ),
    row(
        "WRONG_TOOL",
        "The operation was called through the tool of another effect",
        "Call it through the tool of its effect",
    ),
];

fn invalid(reason: &'static str, message: impl Into<String>) -> Error {
    Error::core("INPUT_INVALID", message).reason(reason)
}

fn framing(reason: &'static str, message: impl Into<String>) -> Error {
    invalid(reason, message).field("")
}

/// The reserved argument `name` (ATIP-0019 4.1) as an [`Argument`] with its bare fixed shape.
pub fn reserved(name: &str) -> Option<Argument> {
    let reserved = catalog::reserved_argument(name)?;
    let help = match name {
        "id" => "The item's identifier",
        "parent" => "The identifier of the item of the parent collection",
        "where" => "Filter the items: a JSON object of conditions on the queryable fields",
        "sort" => "Sort by these fields, -field for descending",
        "include" => "Embed related items: a JSON object of relations and their options",
        "commit" => "Carry out the previewed plan",
        "planDigest" => "Digest of the previewed plan to commit",
        "limit" => "Maximum number of items in one page",
        "cursor" => "Continuation token from the previous page",
        "all" => "Return every item without a page bound",
        "fields" => "Keep only these field paths",
        "dryRun" => "Check everything and change nothing",
        "idempotencyKey" => "Caller-chosen retry identity",
        "wait" => "Wait for the work to finish",
        _ => "Longest wait, a duration such as 30s",
    };
    let mut argument = Argument::new(reserved.name, help);
    argument.value_type = reserved.value_type;
    argument.repeatable = reserved.repeatable;
    argument.domain = reserved.domain();
    Some(argument)
}

/// The reserved argument `name` as an operation that lists it by name has it (ATIP-0019 5.1, as
/// [`Catalog::reserved_in`]): `required` on `id` of an operation on an item (`item`) and on `parent`; in a CLI catalog
/// (`cli`) the operand `cli.position: 0` on such an `id` and `cli.commaList` on `sort`.
pub fn reserved_in(name: &str, item: bool, cli: bool) -> Option<Argument> {
    let mut argument = reserved(name)?;
    argument.required = (name == "id" && item) || name == "parent";
    if cli && name == "id" && item {
        argument.cli = Some(Cli {
            position: Some(0),
            ..Cli::default()
        });
    }
    if cli && name == "sort" {
        argument.cli = Some(Cli {
            comma_list: true,
            ..Cli::default()
        });
    }
    Some(argument)
}

/// The full argument set of an operation (ATIP-0019 5.1): the arguments of `items`, a name resolved among the tree's
/// `shared` arguments and then the reserved ones ([`reserved_in`]: `item` for an operation on an item, `cli` in a CLI
/// catalog), and `fields` when an output declares it.
pub fn full_arguments(
    items: &[ArgumentItem],
    outputs: &[Output],
    shared: &[Argument],
    item: bool,
    cli: bool,
) -> Vec<Argument> {
    let mut out: Vec<Argument> = items
        .iter()
        .filter_map(|entry| match entry {
            ArgumentItem::Defined(argument) => Some((**argument).clone()),
            ArgumentItem::Named(name) => shared
                .iter()
                .find(|argument| argument.name == *name)
                .cloned()
                .or_else(|| reserved_in(name, item, cli)),
        })
        .collect();
    let fields = outputs.iter().any(|output| {
        matches!(
            output,
            Output::Report {
                fields: Some(_),
                ..
            }
        )
    });
    if fields && !out.iter().any(|argument| argument.name == "fields") {
        out.extend(reserved("fields"));
    }
    out
}

// ------------------------------------------------------------------------------------------------- framing

/// Reads up to `limit` + 1 bytes of `source`: one more than the bound shows that the bound is passed.
fn read_bounded(source: &mut dyn std::io::Read, limit: u64) -> std::io::Result<Vec<u8>> {
    let mut bytes = Vec::new();
    source
        .take(limit.saturating_add(1))
        .read_to_end(&mut bytes)?;
    Ok(bytes)
}

fn too_many_bytes(limit: u64) -> Error {
    Error::core(
        "INPUT_TOO_LARGE",
        format!("the --input source is longer than the {limit} bytes this operation reads"),
    )
    .reason("TOO_MANY_BYTES")
    .field("")
}

/// Reads and frames the `--input` value `source` (ATIP-0034 1, 2 and 3.1, ATIP-0047 1.1): inline JSON when it starts with `{` or
/// `[`, `-` for stdin, else a file; a batch is a JSON array of objects or NDJSON.
///
/// # Errors
/// As the module documents for step 1.
pub fn frame(spec: &Spec<'_>, source: &str, host: &dyn Host) -> Result<Frame, Error> {
    let limit = spec.input.max_bytes;
    let bytes = if source.is_empty() {
        return Err(framing("EMPTY", "the --input value is empty"));
    } else if source.starts_with(['{', '[']) {
        if u64::try_from(source.len()).unwrap_or(u64::MAX) > limit {
            return Err(too_many_bytes(limit));
        }
        source.as_bytes().to_vec()
    } else if source == "-" {
        if host.stdin_is_terminal() {
            return Err(framing(
                "STDIN_TTY",
                "--input - reads stdin, which is a terminal: pipe the document in",
            ));
        }
        let read = read_bounded(&mut *host.stdin(), limit);
        read.map_err(|error| framing("UNREADABLE", format!("stdin could not be read: {error}")))?
    } else {
        let mut file = host.open(source).map_err(|error| {
            framing(
                "UNREADABLE",
                format!("the --input source could not be read: {error}"),
            )
        })?;
        read_bounded(&mut *file, limit).map_err(|error| {
            framing(
                "UNREADABLE",
                format!("the --input source could not be read: {error}"),
            )
        })?
    };
    if u64::try_from(bytes.len()).unwrap_or(u64::MAX) > limit {
        return Err(too_many_bytes(limit));
    }
    let text = String::from_utf8(bytes).map_err(|error| {
        framing(
            "NOT_JSON",
            format!("the --input document is not UTF-8: {error}"),
        )
    })?;
    if text.trim().is_empty() {
        return Err(framing("EMPTY", "the --input source is empty"));
    }
    let mut values = Vec::new();
    for value in serde_json::Deserializer::from_str(&text).into_iter::<Value>() {
        values.push(value.map_err(|error| {
            framing(
                "NOT_JSON",
                format!("the --input document is not valid JSON: {error}"),
            )
        })?);
    }
    let (documents, batch) = match values.as_slice() {
        [Value::Array(_)] => match values.pop() {
            Some(Value::Array(items)) => (items, true),
            _ => (Vec::new(), true),
        },
        [_] => (values, false),
        _ => (values, true),
    };
    if batch {
        if !spec.input.batch {
            return Err(framing(
                "BATCH_UNSUPPORTED",
                "this operation takes one input document, not an array or several documents",
            ));
        }
        if documents.is_empty() {
            return Err(framing("EMPTY", "the --input batch holds no document"));
        }
        if spec
            .input
            .max_items
            .is_some_and(|most| u64::try_from(documents.len()).unwrap_or(u64::MAX) > most)
        {
            return Err(Error::core(
                "INPUT_TOO_LARGE",
                format!(
                    "the batch holds {} items, more than this operation takes",
                    documents.len()
                ),
            )
            .reason("TOO_MANY_ITEMS")
            .field(""));
        }
    }
    let mut objects = Vec::new();
    for (index, document) in documents.into_iter().enumerate() {
        let Value::Object(object) = document else {
            let at = if batch {
                pointer([index.to_string()])
            } else {
                String::new()
            };
            return Err(
                invalid("NOT_OBJECT", "the --input document is not a JSON object").field(at),
            );
        };
        if let Some(key) = object.keys().find(|key| is_control(key)) {
            let at = if batch {
                pointer([index.to_string(), key.clone()])
            } else {
                pointer([key])
            };
            return Err(invalid(
                "CONTROL_IN_DOCUMENT",
                format!("{key} is a control argument: give it as a flag, never in --input"),
            )
            .field(at));
        }
        objects.push(object);
    }
    Ok(if batch {
        Frame::Batch(objects)
    } else {
        // One document: the loop above ran once.
        Frame::One(objects.pop().unwrap_or_default())
    })
}

// ------------------------------------------------------------------------------------------------- words

fn invalid_value(name: &str, element: Option<usize>, why: impl Into<String>) -> Error {
    let at = match element {
        Some(index) => pointer([name.to_string(), index.to_string()]),
        None => pointer([name]),
    };
    invalid("INVALID_VALUE", why).field(at)
}

/// The integer a word is: `-?(0|[1-9][0-9]*)` within ±(2^53−1).
fn integer_word(word: &str) -> Option<i64> {
    let digits = word.strip_prefix('-').unwrap_or(word);
    let plain = digits == "0"
        || (digits.starts_with(|c: char| ('1'..='9').contains(&c))
            && digits.chars().all(|c| c.is_ascii_digit()));
    plain
        .then(|| word.parse::<i64>().ok())
        .flatten()
        .filter(|number| (-SAFE_INTEGER..=SAFE_INTEGER).contains(number))
}

/// The value of one argv or `cli.env` word of `argument` (ATIP-0033 2.3).
fn word_value(argument: &Argument, word: &str, element: Option<usize>) -> Result<Value, Error> {
    let name = argument.name.as_str();
    let refuse = |why: &str| invalid_value(name, element, why);
    match argument.value_type {
        ValueType::String | ValueType::Path | ValueType::Enum => {
            Ok(Value::String(word.to_string()))
        }
        ValueType::Boolean => match word {
            "true" => Ok(Value::Bool(true)),
            "false" => Ok(Value::Bool(false)),
            _ => Err(refuse("a boolean is `true` or `false`")),
        },
        ValueType::Integer => integer_word(word).map(Value::from).ok_or_else(|| {
            refuse("an integer is digits with an optional minus sign, within ±(2^53−1)")
        }),
        ValueType::Number => match serde_json::from_str::<Value>(word) {
            Ok(number @ Value::Number(_)) => Ok(number),
            _ => Err(refuse(
                "a number is written in JSON syntax and fits a binary64",
            )),
        },
        ValueType::Json => match serde_json::from_str::<Value>(word) {
            Ok(Value::Null) => Err(refuse("a json value is never a top-level null")),
            Ok(value) => Ok(value),
            Err(error) => Err(refuse(&format!("not valid JSON: {error}"))),
        },
    }
}

/// The value the words `words` give for `argument`: one word, or the elements of a repeatable one, a comma list or `fields`
/// split at its commas (and, for `fields`, outside bracketed keys), an empty piece refused.
fn words_value(argument: &Argument, words: &[String]) -> Result<Value, Vec<Error>> {
    let cli = argument.cli.as_ref();
    let comma = cli.is_some_and(|cli| cli.comma_list);
    let paths = argument.name == "fields" && argument.repeatable;
    if !argument.repeatable {
        let Some(word) = words.last() else {
            return Err(Vec::new());
        };
        return word_value(argument, word, None).map_err(|error| vec![error]);
    }
    let mut pieces: Vec<String> = Vec::new();
    for word in words {
        if paths {
            pieces.extend(fields::split_list(word));
        } else if comma {
            pieces.extend(word.split(',').map(str::to_string));
        } else {
            pieces.push(word.clone());
        }
    }
    let (mut values, mut errors) = (Vec::new(), Vec::new());
    for (index, piece) in pieces.iter().enumerate() {
        if (comma || paths) && piece.is_empty() {
            errors.push(invalid_value(
                &argument.name,
                Some(index),
                "an empty piece of a comma-separated list",
            ));
            continue;
        }
        match word_value(argument, piece, Some(index)) {
            Ok(value) => values.push(value),
            Err(error) => errors.push(error),
        }
    }
    if errors.is_empty() {
        Ok(Value::Array(values))
    } else {
        Err(errors)
    }
}

/// Several errors of one class as one (ATIP-0002 1.1, ATIP-0024 1.1 step 2): the one error when there is one, else the first one's
/// code, reason, field, `expected` and `suggestions` with every error in `details`, each with its own code. The declared
/// arguments, which `expected` of a missing and of an unknown argument lists, stand on the error alone and not again on
/// each item. A hint is for the one error alone: neither several as one nor an item has it. `None` for none.
fn combine(mut errors: Vec<Error>) -> Option<Error> {
    match errors.len() {
        0 => None,
        1 => errors.pop(),
        count => {
            let mut top = errors[0].same_code(format!("the request has {count} problems"));
            if let Some(reason) = errors[0].reason_name() {
                top = top.reason(reason);
            }
            if let Some(field) = errors[0].field_pointer() {
                top = top.field(field);
            }
            top = top
                .expected(errors[0].expected_values().to_vec())
                .suggestions(errors[0].suggested().to_vec());
            let details = errors
                .into_iter()
                .map(|error| {
                    let error = error.without_hint();
                    let lists_arguments = matches!(
                        error.reason_name(),
                        Some("MISSING_ARGUMENT" | "UNKNOWN_ARGUMENT")
                    );
                    if lists_arguments && error.expected_values() == top.expected_values() {
                        error.expected(Vec::<String>::new())
                    } else {
                        error
                    }
                })
                .collect();
            Some(top.details(details))
        }
    }
}

/// The error with `/<index>` in front of its `field` and those of its details: a CLI batch item (ATIP-0047 2.2).
fn at_item(error: Error, index: usize) -> Error {
    let prefix = |field: Option<&str>| format!("/{index}{}", field.unwrap_or_default());
    let details: Vec<Error> = error
        .detail_errors()
        .iter()
        .cloned()
        .map(|detail| {
            let field = prefix(detail.field_pointer());
            detail.field(field)
        })
        .collect();
    let field = prefix(error.field_pointer());
    let error = error.field(field);
    if details.is_empty() {
        error
    } else {
        error.details(details)
    }
}

// ------------------------------------------------------------------------------------------------- argv

fn spec_argument<'a>(spec: &Spec<'a>, name: &str) -> Option<&'a Argument> {
    spec.arguments.iter().find(|argument| argument.name == name)
}

/// The `--input` values the command line gave, in order.
fn input_values(command: &Command, matches: &ArgMatches) -> Vec<String> {
    let declared = command.get_arguments().any(|arg| arg.get_id() == "input");
    if !declared || matches.value_source("input") != Some(ValueSource::CommandLine) {
        return Vec::new();
    }
    raw_words(matches, "input")
}

/// The raw values the command line gave for the clap argument `key`, in order.
fn raw_words(matches: &ArgMatches, key: &str) -> Vec<String> {
    matches
        .get_raw(key)
        .into_iter()
        .flatten()
        .map(|word| word.to_string_lossy().into_owned())
        .collect()
}

/// The input document the command line gives (step 2): only values from the command line (not clap's own defaults or
/// environment), each argument named by [`id::clap_argument_name`] and typed by its `valueType`. `command` is the leaf
/// command and `matches` its matches ([`crate::help::leaf`]).
///
/// # Errors
/// `INPUT_INVALID` (reason `INVALID_VALUE`, or `UNKNOWN_ARGUMENT` for an option the catalog does not declare), `field`
/// the argument's pointer (`/tags/1` for a piece), several listed in `details`.
pub fn argv_document(
    spec: &Spec<'_>,
    command: &Command,
    matches: &ArgMatches,
) -> Result<Map<String, Value>, Error> {
    let (mut document, mut errors) = (Map::new(), Vec::new());
    for arg in command.get_arguments() {
        let name = id::clap_argument_name(arg);
        if TRANSPORT.contains(&name.as_str())
            || matches.value_source(arg.get_id().as_str()) != Some(ValueSource::CommandLine)
        {
            continue;
        }
        let Some(argument) = spec_argument(spec, &name) else {
            errors.push(undeclared(spec, &name));
            continue;
        };
        let key = arg.get_id().as_str();
        let value = match arg.get_action() {
            ArgAction::SetTrue | ArgAction::SetFalse => Value::Bool(matches.get_flag(key)),
            ArgAction::Count => Value::from(matches.get_count(key)),
            _ => {
                let words = raw_words(matches, key);
                match words_value(argument, &words) {
                    Ok(value) => value,
                    Err(found) => {
                        errors.extend(found);
                        continue;
                    }
                }
            }
        };
        document.insert(name, value);
    }
    match combine(errors) {
        Some(error) => Err(error),
        None => Ok(document),
    }
}

// ------------------------------------------------------------------------------------------------- merge, fill

/// Whether two values are one value: numbers by value (`3` is `3.0`), arrays in element order, objects by members.
fn same(a: &Value, b: &Value) -> bool {
    match (a, b) {
        (Value::Number(x), Value::Number(y)) => x == y || x.as_f64() == y.as_f64(),
        (Value::Array(x), Value::Array(y)) => {
            x.len() == y.len() && x.iter().zip(y).all(|(x, y)| same(x, y))
        }
        (Value::Object(x), Value::Object(y)) => {
            x.len() == y.len()
                && x.iter()
                    .all(|(key, x)| y.get(key).is_some_and(|y| same(x, y)))
        }
        (x, y) => x == y,
    }
}

/// Merges the arguments the command line gave with the `--input` document (step 3): an argument given on both sides with
/// one value merges, with different values is `INPUT_CONFLICT`, `field` `/<name>`.
///
/// # Errors
/// `INPUT_CONFLICT` for the first argument (in name order) the two sides give differently.
pub fn merge(
    argv: &Map<String, Value>,
    document: &Map<String, Value>,
) -> Result<Map<String, Value>, Error> {
    let mut merged = document.clone();
    for (name, value) in argv {
        match document.get(name) {
            Some(other) if !same(value, other) => {
                return Err(Error::core(
                    "INPUT_CONFLICT",
                    "an argument is given on the command line and in --input with different values",
                )
                .argument(name)
                .hint(Hint::text(
                    "give the argument once, or give the same value twice",
                )));
            }
            _ => {
                merged.insert(name.clone(), value.clone());
            }
        }
    }
    Ok(merged)
}

/// Fills the arguments `document` lacks (step 4): from the `cli.env` variable when it is set, else from `default`. A
/// `false` boolean and a `0` count are the absent state and are not filled. Returns the names a default filled.
fn fill(
    spec: &Spec<'_>,
    host: &dyn Host,
    document: &mut Map<String, Value>,
) -> Result<BTreeSet<String>, Error> {
    let (mut defaulted, mut errors) = (BTreeSet::new(), Vec::new());
    for argument in spec.arguments {
        if document.contains_key(&argument.name) {
            continue;
        }
        let env = argument
            .cli
            .as_ref()
            .and_then(|cli| cli.env.as_deref())
            .and_then(|variable| host.env(variable));
        if let Some(word) = env {
            match words_value(argument, std::slice::from_ref(&word)) {
                Ok(value) => {
                    document.insert(argument.name.clone(), value);
                }
                Err(found) => errors.extend(found),
            }
        } else if let Some(default) = argument.default.as_ref().filter(|default| {
            !default.is_null()
                && *default != &Value::Bool(false)
                && !(argument.cli.as_ref().is_some_and(|cli| cli.count)
                    && default.as_i64() == Some(0))
        }) {
            document.insert(argument.name.clone(), default.clone());
            defaulted.insert(argument.name.clone());
        }
    }
    combine(errors).map_or(Ok(defaulted), Err)
}

// ------------------------------------------------------------------------------------------------- validation

/// The refusal of `name`, which `operation` does not declare: `expected` the declared arguments.
pub(crate) fn unknown_argument(operation: &str, expected: Vec<String>, name: &str) -> Error {
    let suggestions = nearest(name, &expected);
    let mut arguments = Map::new();
    arguments.insert(
        "operation".to_string(),
        Value::String(operation.to_string()),
    );
    invalid(
        "UNKNOWN_ARGUMENT",
        "an argument the operation does not declare",
    )
    .argument(name)
    .expected(expected)
    .suggestions(suggestions)
    .hint(
        Hint::operation("schema", arguments).with_text("the schema operation lists the arguments"),
    )
}

fn undeclared(spec: &Spec<'_>, name: &str) -> Error {
    let expected = spec.arguments.iter().map(|a| a.name.clone()).collect();
    unknown_argument(spec.operation, expected, name)
}

/// A whole number within ±(2^53−1) as the integer it is.
fn as_integer(number: &Number) -> Option<i64> {
    if let Some(integer) = number.as_i64() {
        return (-SAFE_INTEGER..=SAFE_INTEGER)
            .contains(&integer)
            .then_some(integer);
    }
    let float = number.as_f64()?;
    #[expect(
        clippy::cast_possible_truncation,
        reason = "the float is a whole number within ±(2^53−1), which an i64 holds exactly"
    )]
    (float.fract() == 0.0 && float.abs() <= 9_007_199_254_740_991.0).then_some(float as i64)
}

/// An integer beyond ±(2^53−1) anywhere in a `json` value, which digests and other JSON readers would not hold exactly.
/// The walk keeps its own stack.
fn has_unsafe_integer(value: &Value) -> bool {
    let mut todo = vec![value];
    while let Some(node) = todo.pop() {
        match node {
            Value::Number(number) => {
                if (number.is_i64() || number.is_u64()) && as_integer(number).is_none() {
                    return true;
                }
            }
            Value::Array(items) => todo.extend(items),
            Value::Object(members) => todo.extend(members.values()),
            _ => {}
        }
    }
    false
}

/// The value `value` of `argument` as the `Input` it derives reads it, normalised; or why it is not one.
fn element(argument: &Argument, value: &Value) -> Result<Value, (String, Vec<String>)> {
    let wrong = |why: &str| Err((why.to_string(), Vec::new()));
    let value = match (argument.value_type, value) {
        (_, Value::Null) => return wrong("null is not a value; leave the argument out"),
        (ValueType::Boolean, Value::Bool(_))
        | (ValueType::String | ValueType::Path, Value::String(_))
        | (ValueType::Number, Value::Number(_)) => value.clone(),
        (ValueType::Integer, Value::Number(number)) => match as_integer(number) {
            Some(integer) => Value::from(integer),
            None => {
                return wrong("an integer within ±(2^53−1) is a JSON number without a fraction");
            }
        },
        (ValueType::Enum, Value::String(text)) => {
            if !argument.possible_values.contains(text) {
                return Err((
                    "the value is not one of the values this argument takes".to_string(),
                    argument.possible_values.clone(),
                ));
            }
            value.clone()
        }
        (ValueType::Json, value) => {
            if has_unsafe_integer(value) {
                return wrong("a json value holds no integer beyond ±(2^53−1)");
            }
            value.clone()
        }
        (value_type, _) => {
            return wrong(&format!("a {} value was expected", value_type.as_str()));
        }
    };
    if let Some(domain) = &argument.domain {
        match domain::admits(domain, &value) {
            Ok(true) => {}
            Ok(false) => return wrong(&format!("the value is outside the domain {domain}")),
            Err(problem) => {
                return Err((
                    format!("the catalog's domain is unusable: {problem}"),
                    Vec::new(),
                ));
            }
        }
    }
    Ok(value)
}

/// The row of [`KEY_REQUIRED`] when the tool registers the code and the operation's `errors` lists it.
fn key_required<'a>(spec: &Spec<'a>) -> Option<&'a CodeInfo> {
    let listed = spec.catalog.operation(spec.operation)?["errors"]
        .as_array()?
        .iter()
        .any(|code| code == KEY_REQUIRED);
    listed
        .then(|| find_code(spec.errors, KEY_REQUIRED))
        .flatten()
}

/// The refusal of a document without the required argument `name`.
fn missing_argument(spec: &Spec<'_>, name: &str) -> Error {
    let message = format!("{name} is required");
    let own = (name == "idempotencyKey")
        .then(|| key_required(spec))
        .flatten();
    let error = match own {
        Some(row) => Error::new(row, message),
        None => invalid("MISSING_ARGUMENT", message)
            .expected(spec.arguments.iter().map(|argument| argument.name.clone())),
    };
    error
        .argument(name)
        .hint(Hint::text(format!("give the {name}")))
}

/// Validates an input document against the `Input` the operation's arguments derive (step 2 of ATIP-0024 1.1, step 5 of ATIP-0034 3.2), without a JSON Schema validator: no unknown key, every required argument present, every value of its
/// type, in `possibleValues` and inside its domain; `null` is refused. Returns the document normalised: a whole number as an
/// integer, and a `false` boolean left out unless its default is `true`.
///
/// # Errors
/// `INPUT_INVALID` with reason `UNKNOWN_ARGUMENT`, `MISSING_ARGUMENT` or `INVALID_VALUE`, `field` the pointer of the
/// argument or element (`/tags/0`), `expected` and `suggestions` where a closed set applies; for a missing
/// `idempotencyKey` the code `IDEMPOTENCY_KEY_REQUIRED` where the operation's `errors` lists it (ATIP-0043 1 step 10);
/// several errors of one class are the first's code, reason and field with all of them in `details`.
///
/// The checks run in the classes of ATIP-0024 1.1 step 2, and the first class that fails is the answer: (a) `query.limits` on
/// `where` and `include` ([`query::limits`], `INPUT_TOO_LARGE`); (b) `id`, then `parent` ([`query::identifiers`]); (c)
/// the query profile ([`query::profile`]); (d) `maxLimit` ([`query::max_limits`]); (e) the `Input` schema: required
/// arguments, then unknown keys, then values.
pub fn validate(
    spec: &Spec<'_>,
    document: &Map<String, Value>,
) -> Result<Map<String, Value>, Error> {
    let declared = |name: &str| spec_argument(spec, name).is_some();
    let arguments = QueryArguments::of(document, declared);
    let registry = spec.catalog.query_of(spec.operation);
    let classes: [&dyn Fn() -> Vec<Error>; 4] = [
        &|| {
            registry.map_or_else(Vec::new, |registry| {
                query::limits(spec.catalog, registry, arguments)
            })
        },
        &|| {
            query::identifiers(
                spec.catalog,
                spec.operation,
                document.get("id").filter(|_| declared("id")),
                document.get("parent").filter(|_| declared("parent")),
            )
        },
        &|| {
            registry.map_or_else(Vec::new, |registry| {
                query::profile(spec.catalog, registry, arguments)
            })
        },
        &|| registry.map_or_else(Vec::new, |registry| query::max_limits(registry, arguments)),
    ];
    for class in classes {
        if let Some(error) = combine(class()) {
            return Err(error);
        }
    }
    let (mut normal, mut missing, mut values) = (Map::new(), Vec::new(), Vec::new());
    for argument in spec.arguments {
        let name = argument.name.as_str();
        let Some(value) = document.get(name) else {
            if argument.required {
                missing.push(missing_argument(spec, name));
            }
            continue;
        };
        let keeps_false = argument.default == Some(Value::Bool(true));
        if argument.value_type == ValueType::Boolean
            && !argument.repeatable
            && *value == Value::Bool(false)
            && !keeps_false
        {
            continue;
        }
        if matches!(name, "where" | "include") && !value.is_object() {
            values.push(invalid_value(
                name,
                None,
                format!("{name} is a JSON object"),
            ));
            continue;
        }
        let checked = if argument.repeatable {
            repeated(argument, value)
        } else {
            element(argument, value).map_err(|problem| vec![(None, problem)])
        };
        // An empty `planDigest` or `cursor` is left to the codes that govern them, `PLAN_STALE` and `CURSOR_INVALID`
        // (ATIP-0019 4.1); an `idempotencyKey` outside its domain is refused by the domain.
        match checked {
            Ok(checked) => {
                normal.insert(name.to_string(), checked);
            }
            Err(problems) => {
                for (index, (why, expected)) in problems {
                    let given = index.and_then(|index| value.get(index)).unwrap_or(value);
                    let suggestions = given
                        .as_str()
                        .map_or_else(Vec::new, |text| nearest(text, &expected));
                    values.push(
                        invalid_value(name, index, why)
                            .expected(expected)
                            .suggestions(suggestions),
                    );
                }
            }
        }
    }
    let unknown: Vec<Error> = document
        .keys()
        .filter(|key| spec_argument(spec, key).is_none())
        .map(|key| undeclared(spec, key))
        .collect();
    missing.extend(unknown);
    missing.extend(values);
    match combine(missing) {
        Some(error) => Err(error),
        None => Ok(normal),
    }
}

/// The elements of a repeatable argument's value, each checked; the problems keep the index of the element at fault.
type Problems = Vec<(Option<usize>, (String, Vec<String>))>;

fn repeated(argument: &Argument, value: &Value) -> Result<Value, Problems> {
    let Value::Array(items) = value else {
        return Err(vec![(
            None,
            (
                "a list was expected: a repeatable argument is an array".to_string(),
                Vec::new(),
            ),
        )]);
    };
    if items.is_empty() && argument.required {
        return Err(vec![(
            None,
            (
                "a required list holds at least one value".to_string(),
                Vec::new(),
            ),
        )]);
    }
    let (mut checked, mut problems) = (Vec::new(), Vec::new());
    for (index, item) in items.iter().enumerate() {
        match element(argument, item) {
            Ok(item) => checked.push(item),
            Err(problem) => problems.push((Some(index), problem)),
        }
    }
    if problems.is_empty() {
        Ok(Value::Array(checked))
    } else {
        Err(problems)
    }
}

// ------------------------------------------------------------------------------------------------- constraints

/// The error of a broken constraint: its `code` (a row of the tool's registry, or a core code) or `INPUT_INVALID` with
/// reason `CONSTRAINT`; `field` an argument the caller can add or remove to satisfy the rule.
fn constraint_error(spec: &Spec<'_>, constraint: &Constraint, given: &Map<String, Value>) -> Error {
    let is_given = |name: &String| crate::doc::is_given(spec.arguments, given, name);
    let list = |names: &[String]| names.join(", ");
    let (message, field) = match (constraint.rule, &constraint.when) {
        (Rule::AtLeastOne, _) => (
            format!("give at least one of {}", list(&constraint.names)),
            constraint.names.first().cloned(),
        ),
        (Rule::ExactlyOne, _) if constraint.names.iter().any(is_given) => (
            format!("give only one of {}", list(&constraint.names)),
            constraint
                .names
                .iter()
                .filter(|name| is_given(name))
                .nth(1)
                .cloned(),
        ),
        (Rule::ExactlyOne, _) => (
            format!("give one of {}", list(&constraint.names)),
            constraint.names.first().cloned(),
        ),
        (Rule::AtMostOne, _) => (
            format!("give at most one of {}", list(&constraint.names)),
            constraint
                .names
                .iter()
                .filter(|name| is_given(name))
                .nth(1)
                .cloned(),
        ),
        (Rule::Requires, Some(when)) => (
            format!("{} needs {}", when.name, list(&constraint.targets)),
            constraint
                .targets
                .iter()
                .find(|name| !is_given(name))
                .cloned(),
        ),
        (Rule::Forbids, Some(when)) => (
            format!(
                "{} cannot be given with {}",
                when.name,
                list(&constraint.targets)
            ),
            constraint
                .targets
                .iter()
                .find(|name| is_given(name))
                .cloned(),
        ),
        (_, None) => (String::new(), None),
    };
    let message = constraint.help.clone().unwrap_or(message);
    let error = match constraint.code.as_deref() {
        None => invalid("CONSTRAINT", message),
        Some(code) => match core_code(code) {
            Some(core) => Error::core(core.code, message),
            None => match find_code(spec.errors, code) {
                Some(row) => Error::new(row, message),
                None => Error::core(
                    "INTERNAL",
                    format!(
                        "a constraint of {} declares {code}, which the tool's registry lacks",
                        spec.operation
                    ),
                ),
            },
        },
    };
    match field.or_else(|| constraint.members().first().map(|name| (*name).to_string())) {
        Some(name) => error.argument(&name),
        None => error,
    }
}

/// Checks the `constraints` (step 3 of ATIP-0024 1.1) on the arguments the caller gave: an argument filled from a default or an
/// environment variable is not given.
///
/// # Errors
/// The first broken constraint's refusal.
pub fn check_constraints(spec: &Spec<'_>, given: &Map<String, Value>) -> Result<(), Error> {
    match spec
        .constraints
        .iter()
        .find(|constraint| constraint.is_broken(spec.arguments, given))
    {
        Some(constraint) => Err(constraint_error(spec, constraint, given)),
        None => Ok(()),
    }
}

// ------------------------------------------------------------------------------------------------- the request

/// Whether the operation of `spec` remembers the plan it showed (`planMemory`, ATIP-0041 1.6).
fn remembers(spec: &Spec<'_>) -> bool {
    spec.catalog
        .operation(spec.operation)
        .is_some_and(|document| document["planMemory"].is_object())
}

/// Steps 2–5 for one document: merges `argv` with `document`, fills, validates, checks the constraints and the pairing of
/// `commit` and `planDigest`.
fn request_of(
    spec: &Spec<'_>,
    host: &dyn Host,
    argv: &Map<String, Value>,
    document: &Map<String, Value>,
) -> Result<Request, Error> {
    let mut merged = merge(argv, document)?;
    let defaulted = fill(spec, host, &mut merged)?;
    let arguments = validate(spec, &merged)?;
    let given: Map<String, Value> = arguments
        .iter()
        .filter(|(name, _)| document.contains_key(*name) || argv.contains_key(*name))
        .map(|(name, value)| (name.clone(), value.clone()))
        .collect();
    check_constraints(spec, &given)?;
    if spec_argument(spec, "commit").is_some() {
        match plan::mode(&given) {
            Ok(_) => {}
            // where the plan is remembered, a commit without its digest may be one of the plan shown (ATIP-0041 1.6):
            // the tool looks its note up
            Err(unpaired) if unpaired.missing == "planDigest" && remembers(spec) => {}
            Err(unpaired) => return Err(unpaired.error(None)),
        }
    }
    let defaulted = defaulted
        .into_iter()
        .filter(|name| arguments.contains_key(name))
        .collect();
    Ok(Request {
        arguments,
        given,
        defaulted,
    })
}

/// No process around the request: an HTTP or MCP body is the whole input, and a `cli.env` variable is a CLI source.
struct NoProcess;

impl Host for NoProcess {
    fn env(&self, _name: &str) -> Option<String> {
        None
    }

    fn stdin_is_terminal(&self) -> bool {
        false
    }

    fn stdin(&self) -> Box<dyn std::io::Read> {
        Box::new(std::io::empty())
    }

    fn open(&self, _path: &str) -> std::io::Result<Box<dyn std::io::Read>> {
        Err(std::io::Error::new(
            std::io::ErrorKind::Unsupported,
            "a body names no file",
        ))
    }
}

/// The request an HTTP or MCP body gives once it is framed (ATIP-0024 1.1 steps 2–3): the defaults filled (no `cli.env`, which
/// is a CLI source), the document validated against `Input`, the constraints and the pairing of `commit` and
/// `planDigest` checked.
///
/// # Errors
/// The first refusal, as [`validate`] and [`check_constraints`] give it.
pub fn document(spec: &Spec<'_>, document: &Map<String, Value>) -> Result<Request, Error> {
    request_of(spec, &NoProcess, &Map::new(), document)
}

/// The refusal of the `--input` source of `args` (the words after the program name), an argv [`crate::argv_refusal`]
/// accepted, or `None` when the source is read and framed or there is none.
///
/// clap reads the values of argv before a tool can read `--input`, and ATIP-0033 2.5 asks for the source first. So a tool
/// whose clap parse fails calls this before it answers clap's failure.
pub fn framing_refusal(spec: &Spec<'_>, args: &[String], host: &dyn Host) -> Option<Error> {
    let mut before = args.iter().take_while(|element| *element != "--");
    let source = before.find_map(|element| match element.strip_prefix("--input") {
        Some("") => Some(None),
        Some(joined) => joined.strip_prefix('=').map(Some),
        None => None,
    })?;
    let source = match source {
        Some(joined) => joined,
        None => before.next()?,
    };
    frame(spec, source, host).err()
}

/// The request a parse of the tool's command left (ATIP-0034 3.2 steps 1–5), for the operation `spec`. `command` is the
/// leaf clap command and `matches` its matches ([`crate::help::leaf`]); the command declares `--input` as an argument with
/// id `input`.
///
/// # Errors
/// The first refusal, as the module documents; a batch's items are preflighted in order and a refusal has `field`
/// `/<index>/…`.
pub fn read(
    spec: &Spec<'_>,
    command: &Command,
    matches: &ArgMatches,
    host: &dyn Host,
) -> Result<Received, Error> {
    let inputs = input_values(command, matches);
    if inputs.len() > 1 {
        return Err(invalid("SYNTAX", "--input is given more than once").field(""));
    }
    let frame = inputs
        .first()
        .map(|source| frame(spec, source, host))
        .transpose()?;
    let argv = argv_document(spec, command, matches)?;
    match frame {
        None => request_of(spec, host, &argv, &Map::new()).map(Received::One),
        Some(Frame::One(document)) => request_of(spec, host, &argv, &document).map(Received::One),
        Some(Frame::Batch(documents)) => {
            let mut requests = Vec::new();
            for (index, document) in documents.iter().enumerate() {
                requests.push(
                    request_of(spec, host, &argv, document)
                        .map_err(|error| at_item(error, index))?,
                );
            }
            Ok(Received::Batch(requests))
        }
    }
}
#[cfg(test)]
mod tests {
    use std::io::Cursor;

    use clap::Arg;
    use serde_json::json;

    use super::*;
    use crate::condition::Condition;
    use crate::help::leaf;

    #[test]
    fn the_reasons_of_input_invalid_are_the_ones_of_the_registry() {
        let registry: Value = serde_json::from_str(
            &std::fs::read_to_string(concat!(
                env!("CARGO_MANIFEST_DIR"),
                "/../../spec/registries/reasons.json"
            ))
            .expect("the registry of reasons"),
        )
        .expect("JSON");
        let mut registered: Vec<&str> = registry["rows"]
            .as_array()
            .expect("rows")
            .iter()
            .filter(|row| row["data"]["code"] == "INPUT_INVALID" && row["state"] == "active")
            .filter_map(|row| row["key"].as_str()?.strip_prefix("INPUT_INVALID/"))
            .collect();
        registered.sort_unstable();
        let exported: Vec<&str> = INPUT_INVALID_REASONS
            .iter()
            .map(|reason| reason.reason)
            .collect();
        assert_eq!(exported, registered);
    }

    #[derive(Default)]
    struct Fake {
        env: Vec<(&'static str, &'static str)>,
        tty: bool,
        stdin: Vec<u8>,
        files: Vec<(&'static str, &'static str)>,
    }

    impl Host for Fake {
        fn env(&self, name: &str) -> Option<String> {
            self.env
                .iter()
                .find(|(key, _)| *key == name)
                .map(|(_, value)| (*value).to_string())
        }
        fn stdin_is_terminal(&self) -> bool {
            self.tty
        }
        fn stdin(&self) -> Box<dyn std::io::Read> {
            Box::new(Cursor::new(self.stdin.clone()))
        }
        fn open(&self, path: &str) -> std::io::Result<Box<dyn std::io::Read>> {
            self.files
                .iter()
                .find(|(name, _)| *name == path)
                .map(|(_, text)| {
                    Box::new(Cursor::new(text.as_bytes().to_vec())) as Box<dyn std::io::Read>
                })
                .ok_or_else(|| std::io::Error::from(std::io::ErrorKind::NotFound))
        }
    }

    fn argument(name: &str, value_type: ValueType) -> Argument {
        let mut argument = Argument::new(name, "help");
        argument.value_type = value_type;
        argument
    }

    /// The full argument set of `acme list`: a required string from the environment, a count, a positional integer, a
    /// comma list with a domain, an enum with a default, a json value, and the reserved `limit`, `commit`, `planDigest`,
    /// `fields`.
    fn arguments() -> Vec<Argument> {
        let mut team = argument("team", ValueType::String);
        team.required = true;
        team.cli = Some(Cli {
            short: Some('t'),
            env: Some("ACME_TEAM".to_string()),
            ..Cli::default()
        });
        let mut tag = argument("tag", ValueType::String);
        tag.repeatable = true;
        tag.domain = Some(json!({"pattern": "^[a-z]+$"}));
        tag.cli = Some(Cli {
            comma_list: true,
            ..Cli::default()
        });
        let mut verbose = argument("verbose", ValueType::Integer);
        verbose.cli = Some(Cli {
            count: true,
            ..Cli::default()
        });
        let mut number = argument("number", ValueType::Integer);
        number.domain = Some(json!({"minimum": 1}));
        number.cli = Some(Cli {
            position: Some(0),
            ..Cli::default()
        });
        let mut format = argument("format", ValueType::Enum);
        format.possible_values = vec!["csv".to_string(), "json".to_string()];
        format.default = Some(json!("csv"));
        let mut filter = argument("filter", ValueType::Json);
        filter.domain = Some(json!({"type": ["boolean", "object"]}));
        let mut set = vec![team, tag, verbose, number, format, filter];
        for name in ["limit", "commit", "planDigest", "fields"] {
            set.push(reserved(name).expect("reserved"));
        }
        set
    }

    fn command() -> Command {
        Command::new("acme").subcommand(
            Command::new("list")
                .arg(Arg::new("team").long("team").short('t'))
                .arg(Arg::new("tag").long("tag").action(ArgAction::Append))
                .arg(Arg::new("verbose").long("verbose").action(ArgAction::Count))
                .arg(Arg::new("number").index(1))
                .arg(Arg::new("format").long("format"))
                .arg(Arg::new("filter").long("filter"))
                .arg(Arg::new("limit").long("limit"))
                .arg(Arg::new("commit").long("commit").action(ArgAction::SetTrue))
                .arg(Arg::new("plan-digest").long("plan-digest"))
                .arg(Arg::new("fields").long("fields").action(ArgAction::Append))
                .arg(Arg::new("input").long("input").action(ArgAction::Append))
                .arg(Arg::new("json").long("json").action(ArgAction::SetTrue)),
        )
    }

    fn input(max_bytes: u64, batch: bool) -> InputDoc {
        InputDoc {
            max_bytes,
            batch,
            max_items: batch.then_some(2),
        }
    }

    fn run(spec: &Spec<'_>, argv: &[&str], host: &Fake) -> Result<Received, Error> {
        let mut root = command();
        root.build();
        let matches = root
            .clone()
            .try_get_matches_from(
                std::iter::once("acme")
                    .chain(["list"])
                    .chain(argv.iter().copied()),
            )
            .expect("argv parses");
        let leaf = leaf(&root, &matches);
        read(spec, leaf.command, leaf.matches, host)
    }

    fn one(received: Result<Received, Error>) -> Request {
        match received.expect("the request reads") {
            Received::One(request) => request,
            Received::Batch(_) => panic!("a batch"),
        }
    }

    fn refusal(received: Result<Received, Error>) -> Error {
        received.expect_err("the request is refused")
    }

    fn shape(error: &Error) -> (&'static str, Option<&'static str>, Option<&str>) {
        (error.code(), error.reason_name(), error.field_pointer())
    }

    fn map(value: Value) -> Map<String, Value> {
        value.as_object().cloned().expect("an object")
    }

    #[test]
    fn the_flag_form_and_the_input_form_give_the_same_document() {
        let (set, none) = (arguments(), Fake::default());
        let spec = Spec {
            operation: "list",
            arguments: &set,
            constraints: &[],
            input: input(1024, false),
            errors: &[],
            catalog: &Catalog::default(),
        };
        let flags = one(run(
            &spec,
            &[
                "-t",
                "core",
                "--tag",
                "a,b",
                "--tag",
                "c",
                "7",
                "--verbose",
                "--verbose",
                "--limit",
                "3",
            ],
            &none,
        ));
        let document = one(run(
            &spec,
            &[
                "--input",
                r#"{"team":"core","tag":["a","b","c"],"number":7,"verbose":2}"#,
                "--limit=3",
            ],
            &none,
        ));
        let expected = map(
            json!({"team": "core", "tag": ["a", "b", "c"], "number": 7, "verbose": 2, "limit": 3, "format": "csv"}),
        );
        assert_eq!(flags.arguments, expected);
        assert_eq!(document.arguments, expected);
        assert_eq!(flags.given, document.given);
        assert!(
            !flags.given.contains_key("format"),
            "a default is not given"
        );
        assert_eq!(
            flags.carried(),
            map(
                json!({"team": "core", "tag": ["a", "b", "c"], "number": 7, "verbose": 2, "limit": 3})
            )
        );
    }

    #[test]
    fn a_control_key_in_input_is_refused_by_its_key() {
        let (set, none) = (arguments(), Fake::default());
        let spec = Spec {
            operation: "list",
            arguments: &set,
            constraints: &[],
            input: input(1024, false),
            errors: &[],
            catalog: &Catalog::default(),
        };
        for key in ["limit", "commit", "planDigest", "cursor", "all", "fields"] {
            let source = format!(r#"{{"team":"core","{key}":1}}"#);
            let error = refusal(run(&spec, &["--input", &source], &none));
            assert_eq!(
                shape(&error),
                (
                    "INPUT_INVALID",
                    Some("CONTROL_IN_DOCUMENT"),
                    Some(format!("/{key}").as_str())
                ),
                "{key}"
            );
        }
    }

    #[test]
    fn the_same_value_on_both_sides_merges_and_a_different_one_conflicts() {
        let (set, none) = (arguments(), Fake::default());
        let spec = Spec {
            operation: "list",
            arguments: &set,
            constraints: &[],
            input: input(1024, false),
            errors: &[],
            catalog: &Catalog::default(),
        };
        let merged = one(run(
            &spec,
            &[
                "--team",
                "core",
                "--input",
                r#"{"team":"core","number":7.0}"#,
                "7",
            ],
            &none,
        ));
        assert_eq!(
            merged.arguments["number"],
            json!(7),
            "3.0 and 3 are one value, normalised to the integer"
        );
        let error = refusal(run(
            &spec,
            &["--team", "core", "--input", r#"{"team":"ops"}"#],
            &none,
        ));
        assert_eq!(
            (error.code(), error.refused(), error.field_pointer()),
            ("INPUT_CONFLICT", true, Some("/team"))
        );
        let error = refusal(run(
            &spec,
            &["--tag", "a,b", "--input", r#"{"team":"x","tag":["b","a"]}"#],
            &none,
        ));
        assert_eq!(
            (error.code(), error.field_pointer()),
            ("INPUT_CONFLICT", Some("/tag")),
            "lists compare in element order"
        );
    }

    #[test]
    fn the_environment_and_defaults_fill_what_is_absent_and_are_not_given_for_constraints() {
        let set = arguments();
        let rule = Constraint::requires("format", vec![json!("json")], ["tag"]);
        let constraints = [rule];
        let spec = Spec {
            operation: "list",
            arguments: &set,
            constraints: &constraints,
            input: input(1024, false),
            errors: &[],
            catalog: &Catalog::default(),
        };
        let host = Fake {
            env: vec![("ACME_TEAM", "ops")],
            ..Fake::default()
        };
        let request = one(run(&spec, &[], &host));
        assert_eq!(
            request.arguments,
            map(json!({"team": "ops", "format": "csv"}))
        );
        assert!(
            request.given.is_empty(),
            "neither the environment nor a default is given"
        );
        assert_eq!(
            request.carried(),
            map(json!({"team": "ops"})),
            "the environment value travels, the default does not"
        );
        // The argv wins over the environment; a format given with a value other than its default counts for the
        // constraint, one equal to the default gives nothing.
        let error = refusal(run(&spec, &["--team", "core", "--format", "json"], &host));
        assert_eq!(
            shape(&error),
            ("INPUT_INVALID", Some("CONSTRAINT"), Some("/tag"))
        );
        let csv_format = one(run(&spec, &["--format", "csv"], &host));
        assert_eq!(csv_format.arguments["team"], json!("ops"));
    }

    #[test]
    fn a_constraint_with_a_code_is_refused_with_the_registered_code() {
        static ROWS: [CodeInfo; 1] = [CodeInfo::of(
            "FORMAT_INVALID",
            Condition::Invalid,
            "m",
            "f",
            &[],
        )];
        let set = arguments();
        let constraints = [Constraint::forbids("format", Vec::new(), ["filter"])
            .code("FORMAT_INVALID")
            .help("a filter has no format")];
        let spec = Spec {
            operation: "list",
            arguments: &set,
            constraints: &constraints,
            input: input(1024, false),
            errors: &ROWS,
            catalog: &Catalog::default(),
        };
        let error = refusal(run(
            &spec,
            &["--team", "a", "--format", "json", "--filter", "true"],
            &Fake::default(),
        ));
        assert_eq!(
            (error.code(), error.refused(), error.field_pointer()),
            ("FORMAT_INVALID", true, Some("/filter"))
        );
        assert_eq!(error.message(), "a filter has no format");
    }

    #[test]
    fn each_invalid_value_is_refused_by_its_pointer() {
        let (set, host) = (
            arguments(),
            Fake {
                env: vec![("ACME_TEAM", "ops")],
                ..Fake::default()
            },
        );
        let spec = Spec {
            operation: "list",
            arguments: &set,
            constraints: &[],
            input: input(1024, false),
            errors: &[],
            catalog: &Catalog::default(),
        };
        let case = |argv: &[&str]| {
            shape(&refusal(run(&spec, argv, &host)))
                .2
                .map(str::to_string)
        };
        let reason = |argv: &[&str]| refusal(run(&spec, argv, &host)).reason_name();
        assert_eq!(
            case(&["--limit", "0"]),
            Some("/limit".to_string()),
            "below the minimum of limit"
        );
        assert_eq!(
            case(&["--limit", "007"]),
            Some("/limit".to_string()),
            "an integer word has no leading zero"
        );
        assert_eq!(
            case(&["--limit", "9007199254740992"]),
            Some("/limit".to_string())
        );
        assert_eq!(case(&["--limit", "1.5"]), Some("/limit".to_string()));
        assert_eq!(
            case(&["--tag", "a,,b"]),
            Some("/tag/1".to_string()),
            "an empty piece of a comma list"
        );
        assert_eq!(
            case(&["--tag", "a,B"]),
            Some("/tag/1".to_string()),
            "outside the domain pattern"
        );
        assert_eq!(case(&["--format", "xml"]), Some("/format".to_string()));
        assert_eq!(
            case(&["--filter", "null"]),
            Some("/filter".to_string()),
            "a top-level null"
        );
        assert_eq!(case(&["--filter", "{"]), Some("/filter".to_string()));
        assert_eq!(
            case(&["--filter", "3"]),
            Some("/filter".to_string()),
            "the domain admits true, false and objects"
        );
        assert_eq!(
            case(&["--input", r#"{"number":"7"}"#]),
            Some("/number".to_string()),
            "no numeric string"
        );
        assert_eq!(
            case(&["--input", r#"{"number":7.5}"#]),
            Some("/number".to_string())
        );
        assert_eq!(
            case(&["--input", r#"{"team":null}"#]),
            Some("/team".to_string()),
            "null outside a json value"
        );
        assert_eq!(
            case(&["--input", r#"{"tag":"a"}"#]),
            Some("/tag".to_string()),
            "a repeatable argument is an array"
        );
        assert_eq!(
            case(&["--input", r#"{"tag":["a,b"]}"#]),
            Some("/tag/0".to_string()),
            "a comma inside an --input element fails the domain"
        );
        assert_eq!(
            case(&["--input", r#"{"filter":[1]}"#]),
            Some("/filter".to_string())
        );
        assert_eq!(reason(&["--limit", "0"]), Some("INVALID_VALUE"));
        let error = refusal(run(&spec, &["--format", "xml"], &host));
        assert_eq!(error.expected_values(), ["csv", "json"]);
        assert_eq!(error.received_value(), None);
        let ok = one(run(&spec, &["--filter", r#"{"a":1}"#, "--limit=5"], &host));
        assert!(ok.arguments.contains_key("filter"));
    }

    #[test]
    fn a_missing_and_an_unknown_argument_are_listed_together() {
        let (set, none) = (arguments(), Fake::default());
        let spec = Spec {
            operation: "list",
            arguments: &set,
            constraints: &[],
            input: input(1024, false),
            errors: &[],
            catalog: &Catalog::default(),
        };
        let error = refusal(run(&spec, &["--input", r#"{"bogus":1}"#], &none));
        assert_eq!(
            shape(&error),
            ("INPUT_INVALID", Some("MISSING_ARGUMENT"), Some("/team"))
        );
        let details = error.detail_errors();
        assert!(error.expected_values().contains(&"team".to_string()));
        assert_eq!(details.len(), 2);
        assert_eq!(
            shape(&details[1]),
            ("INPUT_INVALID", Some("UNKNOWN_ARGUMENT"), Some("/bogus"))
        );
        assert!(
            details
                .iter()
                .all(|detail| detail.expected_values().is_empty()),
            "the declared names are listed once, on the error"
        );
        let alone = refusal(run(
            &spec,
            &["--team", "a", "--input", r#"{"formt":"csv"}"#],
            &none,
        ));
        assert_eq!(
            shape(&alone),
            ("INPUT_INVALID", Some("UNKNOWN_ARGUMENT"), Some("/formt"))
        );
        assert_eq!(alone.suggested(), ["format"]);
        assert_eq!(
            alone.hint_value().and_then(|hint| hint.arguments.clone()),
            Some(map(json!({"operation": "list"})))
        );
    }

    #[test]
    fn commit_and_plan_digest_are_paired() {
        let (set, none) = (arguments(), Fake::default());
        let spec = Spec {
            operation: "list",
            arguments: &set,
            constraints: &[],
            input: input(1024, false),
            errors: &[],
            catalog: &Catalog::default(),
        };
        let error = refusal(run(&spec, &["--team", "a", "--commit"], &none));
        assert_eq!(
            shape(&error),
            ("INPUT_INVALID", Some("CONSTRAINT"), Some("/planDigest"))
        );
        let error = refusal(run(
            &spec,
            &["--team", "a", "--plan-digest", "sha256:aa"],
            &none,
        ));
        assert_eq!(error.field_pointer(), Some("/commit"));
        let both = one(run(
            &spec,
            &["--team", "a", "--commit", "--plan-digest=sha256:aa"],
            &none,
        ));
        assert_eq!(both.arguments["commit"], json!(true));
        assert_eq!(both.arguments["planDigest"], json!("sha256:aa"));
    }

    #[test]
    fn an_idempotency_key_outside_its_domain_is_refused_and_an_empty_plan_digest_is_left_to_plan_stale()
     {
        let set: Vec<Argument> = ["idempotencyKey", "planDigest", "commit"]
            .into_iter()
            .filter_map(reserved)
            .collect();
        let spec = Spec {
            operation: "prune",
            arguments: &set,
            constraints: &[],
            input: input(1024, false),
            errors: &[],
            catalog: &Catalog::default(),
        };
        let long = "k".repeat(256);
        for key in ["", "a b", "a\u{7}b", "é", long.as_str()] {
            let error =
                validate(&spec, &map(json!({ "idempotencyKey": key }))).expect_err("refused");
            assert_eq!(
                shape(&error),
                (
                    "INPUT_INVALID",
                    Some("INVALID_VALUE"),
                    Some("/idempotencyKey")
                ),
                "{key:?}"
            );
        }
        let longest = "k".repeat(255);
        for key in ["release-42", "~", "!", longest.as_str()] {
            validate(&spec, &map(json!({ "idempotencyKey": key }))).expect("admitted");
        }
        // ATIP-0019 4.1: the gate refuses an empty digest with PLAN_STALE, so the input document admits it
        let admitted =
            validate(&spec, &map(json!({"commit": true, "planDigest": ""}))).expect("admitted");
        assert_eq!(admitted["planDigest"], json!(""));
    }

    #[test]
    fn fields_is_split_outside_bracketed_keys_and_an_empty_item_is_refused() {
        let (set, none) = (arguments(), Fake::default());
        let spec = Spec {
            operation: "list",
            arguments: &set,
            constraints: &[],
            input: input(1024, false),
            errors: &[],
            catalog: &Catalog::default(),
        };
        let request = one(run(
            &spec,
            &[
                "--team",
                "a",
                r#"--fields=id,attributes["a,b"]"#,
                "--fields",
                "owners[].email",
            ],
            &none,
        ));
        assert_eq!(
            request.arguments["fields"],
            json!(["id", r#"attributes["a,b"]"#, "owners[].email"])
        );
        let error = refusal(run(&spec, &["--team", "a", "--fields=id,"], &none));
        assert_eq!(error.field_pointer(), Some("/fields/1"));
    }

    #[test]
    fn the_input_source_is_framed_before_it_is_read_as_a_document() {
        let set = arguments();
        let spec = Spec {
            operation: "list",
            arguments: &set,
            constraints: &[],
            input: input(40, false),
            errors: &[],
            catalog: &Catalog::default(),
        };
        let host = Fake {
            tty: false,
            stdin: br#"{"team":"piped"}"#.to_vec(),
            files: vec![
                ("doc.json", r#"{"team":"filed"}"#),
                ("empty.json", "  \n"),
                (
                    "big.json",
                    r#"{"team":"filed","tag":["aaaa","bbbb","cccc"]}"#,
                ),
            ],
            ..Fake::default()
        };
        let frame_of = |source: &str| {
            frame(&spec, source, &host).map_err(|error| shape(&error).1.map(str::to_string))
        };
        assert_eq!(frame_of("-"), Ok(Frame::One(map(json!({"team": "piped"})))));
        assert_eq!(
            frame_of("doc.json"),
            Ok(Frame::One(map(json!({"team": "filed"}))))
        );
        for (source, reason) in [
            ("", "EMPTY"),
            ("empty.json", "EMPTY"),
            ("missing.json", "UNREADABLE"),
            ("{", "NOT_JSON"),
            ("[1]", "BATCH_UNSUPPORTED"),
            ("{} {}", "BATCH_UNSUPPORTED"),
        ] {
            assert_eq!(frame_of(source), Err(Some(reason.to_string())), "{source}");
        }
        let tty = Fake {
            tty: true,
            ..Fake::default()
        };
        let error = frame(&spec, "-", &tty).expect_err("a terminal");
        assert_eq!(
            shape(&error),
            ("INPUT_INVALID", Some("STDIN_TTY"), Some(""))
        );
        for source in [
            "big.json",
            r#"{"team":"filed","tag":["aaaa","bbbb","cccc"]}"#,
        ] {
            let error = frame(&spec, source, &host).expect_err("over input.maxBytes");
            assert_eq!(
                shape(&error),
                ("INPUT_TOO_LARGE", Some("TOO_MANY_BYTES"), Some("")),
                "{source}"
            );
            assert!(error.refused());
        }
        let words = frame(
            &spec,
            "-",
            &Fake {
                stdin: vec![b'{'; 41],
                ..Fake::default()
            },
        )
        .expect_err("stdin is bounded too");
        assert_eq!(words.reason_name(), Some("TOO_MANY_BYTES"));
        let binary = frame(
            &spec,
            "-",
            &Fake {
                stdin: vec![0xff, 0xfe],
                ..Fake::default()
            },
        )
        .expect_err("not UTF-8");
        assert_eq!(binary.reason_name(), Some("NOT_JSON"));
    }

    #[test]
    fn input_twice_is_a_syntax_error_and_a_non_object_document_is_not_an_object() {
        let (set, none) = (arguments(), Fake::default());
        let spec = Spec {
            operation: "list",
            arguments: &set,
            constraints: &[],
            input: input(1024, false),
            errors: &[],
            catalog: &Catalog::default(),
        };
        let twice = refusal(run(
            &spec,
            &["--input", r#"{"team":"a"}"#, "--input", r#"{"team":"a"}"#],
            &none,
        ));
        assert_eq!(shape(&twice), ("INPUT_INVALID", Some("SYNTAX"), Some("")));
        let scalar = refusal(run(
            &spec,
            &["--input", "7.json"],
            &Fake {
                files: vec![("7.json", "7")],
                ..Fake::default()
            },
        ));
        assert_eq!(
            shape(&scalar),
            ("INPUT_INVALID", Some("NOT_OBJECT"), Some(""))
        );
    }

    #[test]
    fn a_batch_is_preflighted_item_by_item_and_refused_by_the_items_pointer() {
        let set = arguments();
        let spec = Spec {
            operation: "list",
            arguments: &set,
            constraints: &[],
            input: input(1024, true),
            errors: &[],
            catalog: &Catalog::default(),
        };
        let none = Fake::default();
        let batch = |argv: &[&str]| run(&spec, argv, &none);
        match batch(&[
            "--input",
            r#"[{"team":"a","number":1},{"team":"b"}]"#,
            "--limit",
            "5",
        ])
        .expect("a batch")
        {
            Received::Batch(items) => {
                assert_eq!(items.len(), 2);
                assert_eq!(
                    items[1].arguments["limit"],
                    json!(5),
                    "argv arguments apply to every item"
                );
            }
            Received::One(_) => panic!("one"),
        }
        let ndjson = Fake {
            files: vec![("b.ndjson", "{\"team\":\"a\"}\n{\"team\":\"b\"}\n")],
            ..Fake::default()
        };
        assert!(
            matches!(run(&spec, &["--input", "b.ndjson"], &ndjson), Ok(Received::Batch(items)) if items.len() == 2)
        );
        let error = refusal(batch(&[
            "--input",
            r#"[{"team":"a"},{"team":"b","number":0}]"#,
        ]));
        assert_eq!(
            shape(&error),
            ("INPUT_INVALID", Some("INVALID_VALUE"), Some("/1/number"))
        );
        let error = refusal(batch(&["--input", r#"[{"team":"a"},{"bogus":1}]"#]));
        assert_eq!(error.field_pointer(), Some("/1/team"));
        assert_eq!(
            error
                .detail_errors()
                .iter()
                .map(|d| d.field_pointer().unwrap_or_default().to_string())
                .collect::<Vec<_>>(),
            ["/1/team", "/1/bogus"]
        );
        let error = refusal(batch(&[
            "--input",
            r#"[{"team":"a"},{"team":"a","limit":1}]"#,
        ]));
        assert_eq!(
            shape(&error),
            (
                "INPUT_INVALID",
                Some("CONTROL_IN_DOCUMENT"),
                Some("/1/limit")
            )
        );
        let error = refusal(batch(&["--input", r#"[{"team":"a"},3]"#]));
        assert_eq!(
            shape(&error),
            ("INPUT_INVALID", Some("NOT_OBJECT"), Some("/1"))
        );
        let first = refusal(batch(&["--input", r#"[3,{"team":"a"}]"#]));
        assert_eq!(first.field_pointer(), Some("/0"), "the first such element");
        let stream = Fake {
            files: vec![("b.ndjson", "{\"team\":\"a\"}\n3\n")],
            ..Fake::default()
        };
        let error = refusal(run(&spec, &["--input", "b.ndjson"], &stream));
        assert_eq!(
            shape(&error),
            ("INPUT_INVALID", Some("NOT_OBJECT"), Some("/1"))
        );
        let error = refusal(batch(&[
            "--input",
            r#"[{"team":"a"},{"team":"a"},{"team":"a"}]"#,
        ]));
        assert_eq!(
            shape(&error),
            ("INPUT_TOO_LARGE", Some("TOO_MANY_ITEMS"), Some(""))
        );
        let error = refusal(batch(&["--input", "[]"]));
        assert_eq!(error.reason_name(), Some("EMPTY"));
    }

    #[test]
    fn validate_serves_a_document_from_any_binding() {
        let set = arguments();
        let spec = Spec {
            operation: "list",
            arguments: &set,
            constraints: &[],
            input: input(1024, false),
            errors: &[],
            catalog: &Catalog::default(),
        };
        let normal = validate(
            &spec,
            &map(json!({"team": "a", "verbose": 0, "commit": false, "number": 2.0})),
        )
        .expect("valid");
        assert_eq!(normal, map(json!({"team": "a", "verbose": 0, "number": 2})));
        assert!(
            validate(&spec, &map(json!({"team": "a", "tag": []}))).is_ok(),
            "an empty list is omitted input unless required"
        );
    }

    #[cfg(feature = "validate")]
    #[test]
    fn every_refusal_is_a_valid_error_object() {
        let (set, none) = (arguments(), Fake::default());
        let spec = Spec {
            operation: "list",
            arguments: &set,
            constraints: &[],
            input: input(1024, false),
            errors: &[],
            catalog: &Catalog::default(),
        };
        for argv in [
            vec!["--input", r#"{"bogus":1}"#],
            vec!["--team", "a", "--limit", "0"],
            vec!["--team", "a", "--commit"],
            vec!["--input", "{"],
        ] {
            let error = refusal(run(&spec, &argv, &none));
            let value = serde_json::to_value(&error).expect("JSON");
            assert_eq!(
                crate::schema::problems(crate::schema::Shape::Error, &value),
                Vec::<String>::new(),
                "{value}"
            );
        }
    }
}
