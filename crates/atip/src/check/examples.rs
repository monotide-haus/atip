//! The files of an example tree (`examples/README.md`): the core documents of `examples/core` and the sessions and CLI
//! input documents of `examples/<binding>`, each judged as `scripts/check.ts` judges it.

use std::sync::LazyLock;

use regex::Regex;
use serde_json::Value;

use super::catalog_rules::catalog_problems;
use super::envelope_rules::{
    STREAM_COMPACT, contract_problem, envelope_problems, rest_of, stream_problems,
};
use super::exchange::{Reference, SHAPE, exchange_problems};
use super::input::input_problems;
use super::json::{is_compact, list, same, text};
use super::{bad, rule_of};
use crate::catalog::Catalog;
use crate::schema::Shape;

const INPUT_OPERATION: &str = "input.operation-unknown";
const INPUT_NOT_OBJECT: &str = "input.not-object";
pub(crate) const BATCH_ACCEPTED: &str = "cli-input.batch-not-accepted";
pub(crate) const BATCH_ITEMS: &str = "cli-input.batch-over-max-items";
const ENTRY: &str = "registry.entry-differs";
const SEARCH_ENTRY: &str = "schema.search-lists-unknown";
const SEARCH_DIFFERS: &str = "schema.search-entry-differs";
const SCHEMA_VERSION: &str = "schema.answer-schema-version";
const FOREIGN_TOOL: &str = "schema.foreign-tool";
const COMPACT: &str = "document.not-compact";
const OBJECT: &str = "document.not-object";

/// The tool the catalog of `examples/core` describes. A `schema-*` answer of another tool stands alone: it is judged by
/// shape, not against this catalog.
pub const REFERENCE_TOOL: &str = "acme";

static SCHEMA_FILE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"^schema-(tree|collection|operation|schemas|errors|error|warnings|warning)-([a-z][a-z0-9-]*)(?:\..*)?\.json$").expect("a fixed pattern")
});
static INPUT_FILE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"^(?:cli-)?input-[a-z][a-z0-9-]*\.(.+)\.json$").expect("a fixed pattern")
});

/// The tool a `schema-<kind>-<tool>[.<rest>].json` file name gives.
fn schema_file_tool(name: &str) -> Option<&str> {
    SCHEMA_FILE
        .captures(name)
        .and_then(|found| found.get(2))
        .map(|tool| tool.as_str())
}

/// Whether a file of `examples/core` is a `schema` answer of a tool other than [`REFERENCE_TOOL`] (or no `schema` answer
/// the file name pattern knows).
pub fn is_foreign(name: &str) -> bool {
    schema_file_tool(name) != Some(REFERENCE_TOOL)
}

/// The operation an `input-<tool>.<operation>.<case>.json` file names: the longest operation id that begins its name.
fn input_operation<'c>(catalog: &'c Catalog, name: &str) -> Option<&'c Value> {
    let rest = INPUT_FILE.captures(name)?.get(1)?.as_str();
    catalog
        .operations
        .iter()
        .filter(|(id, _)| {
            rest.strip_prefix(id.as_str())
                .is_some_and(|tail| tail.starts_with('.'))
        })
        .max_by_key(|(id, _)| id.len())
        .map(|(_, operation)| operation)
}

/// A `schema-error-*` and `schema-warning-*` answer is the registry's entry.
fn entry_problems(catalog: &Catalog, data: &Value) -> Vec<String> {
    match data["kind"].as_str() {
        Some("error")
            if !catalog
                .errors
                .iter()
                .any(|entry| same(entry, &data["error"])) =>
        {
            vec![bad(ENTRY, "the entry is not the registry's")]
        }
        Some("warning")
            if !catalog
                .warnings
                .iter()
                .any(|entry| same(entry, &data["warning"])) =>
        {
            vec![bad(ENTRY, "the entry is not the warning registry's")]
        }
        _ => Vec::new(),
    }
}

/// The problems of one file of `examples/core` (or of its `invalid/` or `accepted/`, with `substitute`: a `schema` answer then
/// takes the place of its counterpart and the whole catalog is judged), named `name` and holding `text`, against the
/// reference catalog.
pub fn core_file_problems(
    name: &str,
    text_of_file: &str,
    catalog: &Catalog,
    substitute: bool,
) -> Vec<String> {
    if name.ends_with(".ndjson") {
        let lines: Vec<&str> = text_of_file
            .split('\n')
            .filter(|line| !line.is_empty())
            .collect();
        if !lines.iter().all(|line| is_compact(line)) {
            return vec![bad(
                STREAM_COMPACT,
                "a stream line holds white space outside strings (every document is compact)",
            )];
        }
        let Ok(parsed) = lines
            .iter()
            .map(|line| serde_json::from_str::<Value>(line))
            .collect::<Result<Vec<_>, _>>()
        else {
            return vec![bad(OBJECT, "every line of a stream is one JSON document")];
        };
        return stream_problems(catalog, &parsed, None);
    }
    let Ok(document) = serde_json::from_str::<Value>(text_of_file) else {
        return vec![bad(OBJECT, "a document is one JSON value")];
    };
    if name.starts_with("input-") {
        let Some(operation) = input_operation(catalog, name) else {
            return vec![bad(
                INPUT_OPERATION,
                format!("{name} names no operation of the catalog"),
            )];
        };
        if !document.is_object() {
            return vec![bad(INPUT_NOT_OBJECT, "an input document is an object")];
        }
        return input_problems(catalog, operation, &document, &[]);
    }
    if !document.is_object() {
        return vec![bad(OBJECT, "a document is an object")];
    }
    if !is_compact(text_of_file.trim_end()) {
        return vec![bad(
            COMPACT,
            "the document holds white space outside strings (every document is compact)",
        )];
    }
    if name.starts_with("schema-") && is_foreign(name) {
        if let Some(problem) = contract_problem(Shape::Catalog, &document) {
            return vec![problem];
        }
        let tool = schema_file_tool(name);
        return if document["meta"]["tool"].as_str() == tool {
            Vec::new()
        } else {
            vec![bad(
                FOREIGN_TOOL,
                format!(
                    "meta.tool is not {}, the tool the file name gives",
                    tool.unwrap_or("undefined")
                ),
            )]
        };
    }
    if name.starts_with("schema-") {
        if let Some(problem) = contract_problem(Shape::Catalog, &document) {
            return vec![problem];
        }
        let data = &document["data"];
        let mut problems = entry_problems(catalog, data);
        let version = &document["meta"]["schemaVersion"];
        let minor = &document["meta"]["contractVersion"];
        if version != minor {
            problems.push(bad(
                SCHEMA_VERSION,
                format!(
                    "a schema answer's schemaVersion is its contract minor {}, not {}",
                    text(minor),
                    text(version)
                ),
            ));
        }
        if data["kind"] == "tree" && data.get("query").is_some() {
            // each entry is an entry of the tool's tree, unchanged; the order is the tool's ranking (ATIP-0026 1.1)
            for entry in list(&data["operations"])
                .iter()
                .filter(|entry| entry.is_object())
            {
                let id = text(&entry["operation"]);
                match list(&catalog.tree["operations"])
                    .iter()
                    .find(|own| own["operation"] == id.as_ref())
                {
                    None => problems.push(bad(
                        SEARCH_ENTRY,
                        format!("the search answer lists {id}, which the catalog lacks"),
                    )),
                    Some(own) if !same(entry, own) => problems.push(bad(
                        SEARCH_DIFFERS,
                        format!("the search answer's entry {id} is not the tree's entry"),
                    )),
                    Some(_) => {}
                }
            }
        } else if substitute {
            problems.extend(catalog_problems(&super::exchange::substitute(
                catalog, data,
            )));
        }
        return problems;
    }
    envelope_problems(catalog, &document, None)
}

/// Why `document` is not a value of the CLI's `--input` for `operation` (ATIP-0034 1 and 2, ATIP-0047 1.1 and 2): the shape
/// `cli-input.schema.json` gives, a batch only where `input.batch` is `true` and within `input.maxItems`, and each item a
/// complete input document.
pub fn cli_input_problems(catalog: &Catalog, operation: &Value, document: &Value) -> Vec<String> {
    match contract_problem(Shape::CliInput, document) {
        Some(problem) => vec![problem],
        None => batch_problems(catalog, operation, document),
    }
}

/// The rules of a `--input` value its shape has passed: the batch, then each item.
fn batch_problems(catalog: &Catalog, operation: &Value, document: &Value) -> Vec<String> {
    let input = &operation["input"];
    let documents: Vec<&Value> = match document {
        Value::Array(items) => {
            if input["batch"] != true {
                return vec![bad(
                    BATCH_ACCEPTED,
                    format!("{} accepts no batch", text(&operation["operation"])),
                )];
            }
            #[expect(
                clippy::cast_precision_loss,
                reason = "a batch is far shorter than 2^53"
            )]
            let over = input["maxItems"]
                .as_f64()
                .is_some_and(|max| items.len() as f64 > max);
            if over {
                return vec![bad(
                    BATCH_ITEMS,
                    "a batch has more items than input.maxItems",
                )];
            }
            items.iter().collect()
        }
        other => vec![other],
    };
    let mut out = Vec::new();
    for (index, item) in documents.into_iter().enumerate() {
        for problem in input_problems(catalog, operation, item, &[]) {
            out.push(bad(
                rule_of(&problem),
                format!("item {index}: {}", rest_of(&problem)),
            ));
        }
    }
    out
}

/// The problems of one file of `examples/<binding>` (or of its `invalid/`): a CLI input document (`input-*`) or a
/// session.
pub fn exchange_file_problems(name: &str, document: &Value, reference: &Reference) -> Vec<String> {
    if name.starts_with("input-") {
        if let Some(problem) = contract_problem(Shape::CliInput, document) {
            return vec![problem];
        }
        let Some(operation) = input_operation(&reference.catalog, name) else {
            return vec![bad(
                INPUT_OPERATION,
                format!("{name} names no operation of the catalog"),
            )];
        };
        return batch_problems(&reference.catalog, operation, document);
    }
    if !document.is_object()
        || !document["exchanges"].is_array()
        || !document["binding"].is_string()
    {
        return vec![bad(
            SHAPE,
            "an exchange file has binding, tool and exchanges",
        )];
    }
    exchange_problems(document, reference)
}
