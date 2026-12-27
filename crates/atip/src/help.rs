//! The command words of a request over the CLI catalog, and `--help --json` and `--version --json`, refused (ATIP-0033 1, ATIP-0035 1.2).
//!
//! The machine-readable self-description is `schema`, never `--help`: with `--json`, `--help` and `--version` first
//! resolve the command words (so a word that is no command still answers `OPERATION_NOT_FOUND`) and then refuse with
//! `INPUT_INVALID`, `field` `""`. `--help` carries the hint `{text, operation: "schema", arguments}` with the
//! `arguments` that describe what the words resolved to (`{operation}`, `{collection}`, `{}` at the root); `--version`
//! carries a hint whose text names `<tool> --version` and `meta.toolVersion`. [`json_request`] reads the flag from argv
//! before clap has parsed it, and [`Request::refusal`] builds the refusal.
//!
//! [`resolve`] and [`require_operation`] are the resolution itself, for the request that is not a help request: the
//! first word is a root operation or a collection, the second a verb of the collection (ATIP-0018 1.1); a word that names
//! nothing is `OPERATION_NOT_FOUND`, and a request that stops at a collection or names nothing is `OPERATION_REQUIRED`.
//! Both list in `expected` the ids valid at that position ([`Catalog::expected_at`], ATIP-0018 1.2), and
//! `OPERATION_NOT_FOUND` adds the nearest of them as `suggestions`. [`leaf`] follows a clap parse to the command whose
//! arguments [`crate::input`] reads.

use std::ffi::OsStr;

use clap::{ArgMatches, Command};
use serde_json::{Map, Value};

use crate::catalog::Catalog;
use crate::error::{Error, Hint};
use crate::id;

/// Which of the text flags was given with `--json`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Flag {
    /// `--help` or `-h`.
    Help,
    /// `--version` or `-V`.
    Version,
}

/// A call that asks for `--help` or `--version` and `--json`: the flag, and the words of argv that can be the command path.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Request {
    /// The first of the text flags on argv.
    pub flag: Flag,
    /// The elements of argv before `--` that do not start with `-`, in order: the command path, then perhaps operands.
    /// Their values are not read here; the path is what resolves over the tool's tree.
    pub words: Vec<String>,
}

/// The request in `args` (the words after the program name), or `None` when argv does not hold both a text flag (`--help`,
/// `-h`, `--version`, `-V`) and `--json`, before the first `--`. When both text flags are given, the first one wins.
pub fn json_request<I, S>(args: I) -> Option<Request>
where
    I: IntoIterator<Item = S>,
    S: AsRef<OsStr>,
{
    let mut json = false;
    let mut flag = None;
    let mut words = Vec::new();
    for arg in args {
        let arg = arg.as_ref();
        if arg == "--" {
            break;
        }
        match arg.to_str() {
            Some("--json") => json = true,
            Some("--help" | "-h") => flag = flag.or(Some(Flag::Help)),
            Some("--version" | "-V") => flag = flag.or(Some(Flag::Version)),
            Some(word) if !word.starts_with('-') => words.push(word.to_string()),
            _ => {}
        }
    }
    flag.filter(|_| json).map(|flag| Request { flag, words })
}

impl Request {
    /// The refusal of this request over the tool `tool` whose catalog is `catalog`: `OPERATION_NOT_FOUND` for a path that
    /// does not resolve, else the `INPUT_INVALID` refusal of the flag.
    pub fn refusal(&self, catalog: &Catalog, tool: &str) -> Error {
        match self.flag {
            Flag::Help => refuse_help(catalog, &self.words),
            Flag::Version => refuse_version(catalog, tool, &self.words),
        }
    }
}

/// What command words resolved to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Resolved {
    /// No word: the root.
    Root,
    /// A collection without a verb.
    Collection(String),
    /// An operation id. Words after it are its operands and are not read.
    Operation(String),
}

impl Resolved {
    /// The `schema` arguments that describe what the words resolved to: `{operation}`, `{collection}`, or none.
    fn schema_arguments(&self) -> Map<String, Value> {
        let mut arguments = Map::new();
        match self {
            Resolved::Root => {}
            Resolved::Collection(name) => {
                arguments.insert("collection".to_string(), Value::String(name.clone()));
            }
            Resolved::Operation(id) => {
                arguments.insert("operation".to_string(), Value::String(id.clone()));
            }
        }
        arguments
    }
}

/// The `schema` step that describes what the words resolved to: the recovery a refusal's hint names.
fn schema_hint(resolved: &Resolved, text: &str) -> Hint {
    Hint::operation("schema", resolved.schema_arguments()).with_text(text)
}

/// Resolves the command words `words` over the CLI catalog (ATIP-0033 1, ATIP-0018 1.2): the first word is a root
/// operation or a collection, the second the verb of a collection's operation. There are no aliases and no
/// abbreviations (ATIP-0024 2.1, ATIP-0004 4).
///
/// # Errors
/// `OPERATION_NOT_FOUND` for a word that names nothing, `expected` the ids valid at that
/// position ([`Catalog::expected_at`]: the collection's operations after a known collection, else the root operations
/// and the collections), `suggestions` the nearest of them, and a hint to `schema` there. It names no `field`.
pub fn resolve(catalog: &Catalog, words: &[String]) -> Result<Resolved, Error> {
    let Some(first) = words.first() else {
        return Ok(Resolved::Root);
    };
    if catalog.collections.contains_key(first.as_str()) {
        let Some(verb) = words.get(1) else {
            return Ok(Resolved::Collection(first.clone()));
        };
        let id = id::join(Some(first), verb);
        if catalog.operation(&id).is_some() {
            return Ok(Resolved::Operation(id));
        }
        return Err(not_found(catalog, &id, Some(first)));
    }
    if id::split(first).0.is_none() && catalog.operation(first).is_some() {
        return Ok(Resolved::Operation(first.clone()));
    }
    Err(not_found(catalog, first, None))
}

/// `OPERATION_NOT_FOUND` for `attempted`, the id at the position of `collection` (the root for `None`), without repeating it.
fn not_found(catalog: &Catalog, attempted: &str, collection: Option<&str>) -> Error {
    let expected: Vec<String> = catalog
        .expected_at(collection)
        .into_iter()
        .map(str::to_string)
        .collect();
    let suggestions = nearest(attempted, &expected);
    let at = collection.map_or(Resolved::Root, |name| {
        Resolved::Collection(name.to_string())
    });
    let message = if collection.is_some() {
        "no operation of the collection has this id"
    } else {
        "no operation or collection has this id"
    };
    Error::core("OPERATION_NOT_FOUND", message)
        .expected(expected)
        .suggestions(suggestions)
        .hint(schema_hint(
            &at,
            "the schema operation lists the operations",
        ))
}

/// The id of the operation `words` name over the CLI catalog.
///
/// # Errors
/// `OPERATION_NOT_FOUND` as [`resolve`]; `OPERATION_REQUIRED` (ATIP-0018 1.2) when the words stop at a collection or name
/// nothing, with `expected` the collection's operation ids (the root operations and collections at the root) and a hint
/// to `schema` there. With the error, what the words resolved to: the answer's `meta.operation` is the collection, none
/// at the root or for an unknown word.
pub fn require_operation(catalog: &Catalog, words: &[String]) -> Result<String, (Resolved, Error)> {
    let resolved = resolve(catalog, words).map_err(|error| (Resolved::Root, error))?;
    let collection = match &resolved {
        Resolved::Operation(id) => return Ok(id.clone()),
        Resolved::Collection(name) => Some(name.as_str()),
        Resolved::Root => None,
    };
    let message = match collection {
        Some(name) => format!("{name} is a collection: name one of its operations"),
        None => "no operation was named".to_string(),
    };
    let error = Error::core("OPERATION_REQUIRED", message)
        .expected(catalog.expected_at(collection))
        .hint(schema_hint(
            &resolved,
            "pick one of the operations listed; the schema operation describes them",
        ));
    Err((resolved, error))
}

/// The command a parse resolved to: its words, its clap command and its matches.
#[derive(Debug, Clone)]
pub struct Leaf<'a> {
    /// The subcommand names from the root: `["member", "list"]`.
    pub words: Vec<String>,
    /// The deepest command the parse reached.
    pub command: &'a Command,
    /// The matches of that command.
    pub matches: &'a ArgMatches,
}

/// Follows the subcommands `matches` records down `root` to the command the parse reached, which is the one whose
/// arguments [`crate::input`] reads. `root` MUST be the command that produced `matches`, built (`Command::build`) so that
/// a parent's global options have reached its children.
pub fn leaf<'a>(root: &'a Command, matches: &'a ArgMatches) -> Leaf<'a> {
    let (mut command, mut matches) = (root, matches);
    let mut words = Vec::new();
    while let Some((name, sub_matches)) = matches.subcommand() {
        let Some(sub) = command.find_subcommand(name) else {
            break;
        };
        words.push(name.to_string());
        command = sub;
        matches = sub_matches;
    }
    Leaf {
        words,
        command,
        matches,
    }
}

/// `--help --json` over the path `words` (ATIP-0035 1.2): `OPERATION_NOT_FOUND` when a word is no command, else
/// `INPUT_INVALID` with `field` `""` and the hint to `schema` with the arguments that describe what the words resolved
/// to (`{operation}`, `{collection}`, or `{}` at the root).
pub fn refuse_help(catalog: &Catalog, words: &[String]) -> Error {
    match resolve(catalog, words) {
        Ok(resolved) => Error::core(
            "INPUT_INVALID",
            "`--help` prints text for people and has no JSON form; the machine-readable description is the schema operation",
        )
        .field("")
        .hint(schema_hint(
            &resolved,
            "use schema for machine-readable self-description",
        )),
        Err(unknown) => unknown,
    }
}

/// `--version --json` over the path `words` (ATIP-0035 1.2): `OPERATION_NOT_FOUND` when a word is no command, else
/// `INPUT_INVALID` with `field` `""` and a hint whose text names `<tool> --version` and `meta.toolVersion`.
pub fn refuse_version(catalog: &Catalog, tool: &str, words: &[String]) -> Error {
    match resolve(catalog, words) {
        Ok(_) => Error::core(
            "INPUT_INVALID",
            "`--version` prints text for people and has no JSON form; `meta.toolVersion` of every answer carries the version",
        )
        .field("")
        .hint(Hint::text(format!(
            "run `{tool} --version` for the text, or read meta.toolVersion"
        ))),
        Err(unknown) => unknown,
    }
}

/// The candidates nearest to `word` by edit distance, best first, at most three: what a refusal lists as `suggestions`.
/// A candidate is near when its distance is at most a third of the word's length (at least two), and below that length: a
/// name that keeps no character of the word is never near (`x` and `id`). A candidate whose length
/// differs from the word's by more than that is never near and is skipped before any distance is computed, so a long
/// unknown word costs one length comparison per candidate. `pub(crate)`: the one edit-distance helper of the crate's
/// refusals.
pub(crate) fn nearest(word: &str, candidates: &[String]) -> Vec<String> {
    let length = word.chars().count();
    let limit = (length / 3).max(2).min(length.saturating_sub(1));
    let mut near: Vec<(usize, &String)> = candidates
        .iter()
        .filter(|candidate| candidate.chars().count().abs_diff(length) <= limit)
        .map(|candidate| (distance(word, candidate), candidate))
        .filter(|(distance, _)| *distance <= limit)
        .collect();
    near.sort();
    near.into_iter()
        .take(3)
        .map(|(_, candidate)| candidate.clone())
        .collect()
}

fn distance(a: &str, b: &str) -> usize {
    let b: Vec<char> = b.chars().collect();
    let mut previous: Vec<usize> = (0..=b.len()).collect();
    for (i, ca) in a.chars().enumerate() {
        let mut current = vec![i + 1];
        for (j, cb) in b.iter().enumerate() {
            current.push(
                (previous[j] + usize::from(ca != *cb))
                    .min(previous[j + 1] + 1)
                    .min(current[j] + 1),
            );
        }
        previous = current;
    }
    previous[b.len()]
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    /// The hint a `--help --json` refusal carries for what the words resolved to.
    fn schema_step(arguments: Value) -> Value {
        json!({"text": "use schema for machine-readable self-description", "operation": "schema", "arguments": arguments})
    }

    /// A CLI catalog with two root operations and one collection of two operations.
    fn catalog() -> Catalog {
        let entry = |id: &str| json!({"operation": id, "summary": id, "effect": "read"});
        let mut catalog = Catalog::default();
        catalog.insert(json!({"kind": "tree", "binding": "cli", "level": "L1",
            "collections": [{"collection": "members", "summary": "Members"}],
            "operations": [entry("build"), entry("members.get"), entry("members.list"), entry("schema")]}));
        catalog.insert(
            json!({"kind": "collection", "collection": "members", "summary": "Members",
            "operations": [entry("members.get"), entry("members.list")]}),
        );
        for id in ["build", "members.get", "members.list", "schema"] {
            catalog.insert(
                json!({"kind": "operation", "operation": id, "summary": id, "effect": "read"}),
            );
        }
        catalog
    }

    fn words(text: &str) -> Vec<String> {
        text.split_whitespace().map(str::to_string).collect()
    }

    fn hint_of(error: &Error) -> Value {
        serde_json::to_value(error.hint_value().expect("a hint")).expect("JSON")
    }

    #[test]
    fn the_flag_is_read_with_json_before_the_double_dash_only() {
        let request = |args: &[&str]| json_request(args.iter().copied());
        assert_eq!(
            request(&["member", "list", "--help", "--json"]),
            Some(Request {
                flag: Flag::Help,
                words: words("member list")
            })
        );
        assert_eq!(
            request(&["--json", "-h"]).map(|request| request.flag),
            Some(Flag::Help)
        );
        assert_eq!(
            request(&["-V", "--json"]).map(|request| request.flag),
            Some(Flag::Version)
        );
        assert_eq!(
            request(&["--version", "--help", "--json"]).map(|request| request.flag),
            Some(Flag::Version),
            "the first text flag wins"
        );
        assert_eq!(request(&["--help"]), None, "without --json it is text");
        assert_eq!(request(&["--version"]), None);
        assert_eq!(request(&["member", "--json"]), None, "no text flag");
        assert_eq!(request(&["member", "--", "--help", "--json"]), None);
        assert_eq!(
            request(&["member", "show", "7", "--help", "--json"]).map(|request| request.words),
            Some(words("member show 7")),
            "the words after a command are its operands"
        );
    }

    #[test]
    fn help_json_is_an_input_refusal_whose_hint_is_the_schema_step_of_the_path() {
        let catalog = catalog();
        let error = refuse_help(&catalog, &words("members list"));
        assert_eq!(
            (error.code(), error.refused(), error.retryable()),
            ("INPUT_INVALID", true, false)
        );
        assert_eq!(error.field_pointer(), Some(""));
        assert_eq!(
            hint_of(&error),
            schema_step(json!({"operation": "members.list"}))
        );
        let collection = refuse_help(&catalog, &words("members"));
        assert_eq!(
            hint_of(&collection),
            schema_step(json!({"collection": "members"}))
        );
        let at_root = refuse_help(&catalog, &[]);
        assert_eq!(
            hint_of(&at_root),
            json!({"text": "use schema for machine-readable self-description", "operation": "schema"})
        );
        let operands = refuse_help(&catalog, &words("members get 7 now"));
        assert_eq!(
            hint_of(&operands),
            schema_step(json!({"operation": "members.get"})),
            "operands are not path words"
        );
        let root_operation = refuse_help(&catalog, &words("build --quiet"));
        assert_eq!(
            hint_of(&root_operation),
            schema_step(json!({"operation": "build"}))
        );
    }

    #[test]
    fn the_path_is_resolved_first_so_an_unknown_word_is_operation_not_found() {
        let catalog = catalog();
        for error in [
            refuse_help(&catalog, &words("nosuch-xyz")),
            refuse_version(&catalog, "acme", &words("nosuch-xyz")),
        ] {
            assert_eq!(
                (error.code(), error.refused(), error.retryable()),
                ("OPERATION_NOT_FOUND", true, false)
            );
            assert_eq!(error.field_pointer(), None, "the id did not resolve");
            assert_eq!(error.received_value(), None);
            assert_eq!(error.expected_values(), ["build", "schema", "members"]);
        }
        let nested = refuse_help(&catalog, &words("members lst"));
        assert_eq!(nested.code(), "OPERATION_NOT_FOUND");
        assert_eq!(nested.received_value(), None);
        assert_eq!(nested.expected_values(), ["members.get", "members.list"]);
        assert_eq!(
            nested.suggested().first().map(String::as_str),
            Some("members.list"),
            "the nearest first"
        );
        assert_eq!(
            hint_of(&nested)["arguments"],
            json!({"collection": "members"}),
            "the schema of the collection that did resolve"
        );
        let dotted = refuse_help(&catalog, &words("members.list"));
        assert_eq!(
            dotted.code(),
            "OPERATION_NOT_FOUND",
            "an id is two words on the CLI, never one dotted word"
        );
    }

    #[test]
    fn version_json_is_an_input_refusal_whose_hint_names_the_text_flag_and_the_meta_member() {
        let catalog = catalog();
        for path in ["", "members", "members list"] {
            let error = refuse_version(&catalog, "acme", &words(path));
            assert_eq!(
                (error.code(), error.refused(), error.retryable()),
                ("INPUT_INVALID", true, false)
            );
            assert_eq!(error.field_pointer(), Some(""));
            let text = error
                .hint_value()
                .and_then(|hint| hint.text.as_deref())
                .expect("hint text");
            assert!(
                text.contains("acme --version") && text.contains("meta.toolVersion"),
                "{text}"
            );
            assert_eq!(
                error
                    .hint_value()
                    .and_then(|hint| hint.operation.as_deref()),
                None
            );
        }
        let request = json_request(["members", "list", "--version", "--json"]).expect("a request");
        assert_eq!(request.refusal(&catalog, "acme").code(), "INPUT_INVALID");
        let unknown = json_request(["nosuch-xyz", "--version", "--json"]).expect("a request");
        assert_eq!(
            unknown.refusal(&catalog, "acme").code(),
            "OPERATION_NOT_FOUND"
        );
    }

    #[test]
    fn a_collection_or_nothing_is_operation_required_with_the_ids_below_it() {
        let catalog = catalog();
        assert_eq!(
            require_operation(&catalog, &words("members list")),
            Ok("members.list".to_string())
        );
        let (resolved, collection) =
            require_operation(&catalog, &words("members")).expect_err("a collection");
        assert_eq!(resolved, Resolved::Collection("members".to_string()));
        assert_eq!(
            (
                collection.code(),
                collection.refused(),
                collection.retryable()
            ),
            ("OPERATION_REQUIRED", true, false)
        );
        assert_eq!(
            collection.expected_values(),
            ["members.get", "members.list"]
        );
        assert_eq!(collection.field_pointer(), None);
        let (resolved, nothing) = require_operation(&catalog, &[]).expect_err("no word");
        assert_eq!(resolved, Resolved::Root);
        assert_eq!(nothing.code(), "OPERATION_REQUIRED");
        assert_eq!(nothing.expected_values(), ["build", "schema", "members"]);
        assert_eq!(
            require_operation(&catalog, &words("memberx"))
                .expect_err("unknown")
                .1
                .code(),
            "OPERATION_NOT_FOUND"
        );
    }

    #[test]
    fn the_leaf_of_a_parse_is_the_command_and_matches_its_arguments_are_read_from() {
        let mut root = Command::new("acme").subcommand(
            Command::new("member").subcommand(Command::new("show").arg(clap::Arg::new("number"))),
        );
        root.build();
        let matches = root
            .clone()
            .try_get_matches_from(["acme", "member", "show", "7"])
            .expect("parses");
        let leaf = leaf(&root, &matches);
        assert_eq!(leaf.words, ["member", "show"]);
        assert_eq!(leaf.command.get_name(), "show");
        assert_eq!(
            leaf.matches.get_one::<String>("number").map(String::as_str),
            Some("7")
        );
    }

    #[cfg(feature = "validate")]
    #[test]
    fn every_refusal_is_a_valid_error_object() {
        let catalog = catalog();
        let refusals = [
            refuse_help(&catalog, &words("members list")),
            refuse_help(&catalog, &[]),
            refuse_version(&catalog, "acme", &[]),
            refuse_help(&catalog, &words("members lst")),
            require_operation(&catalog, &words("members"))
                .expect_err("a collection")
                .1,
        ];
        for error in refusals {
            let value = serde_json::to_value(&error).expect("JSON");
            assert_eq!(
                crate::schema::problems(crate::schema::Shape::Error, &value),
                Vec::<String>::new(),
                "{value}"
            );
        }
    }
}
