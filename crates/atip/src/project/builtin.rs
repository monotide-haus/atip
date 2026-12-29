//! What the crate supplies: the root operation `schema` (ATIP-0022 1) and, at L2, the collection `skills` with `skills.list`
//! and `skills.get` (ATIP-0046 1), with their clap commands, and the line `--help` opens with (ATIP-0035 1.3).
//!
//! A tool adds [`schema_command`] (and, at L2, [`skills_command`]) to its root command and writes no document for them: the
//! projection reads their arguments from the clap commands and takes their constraints, outputs, schemas and examples from
//! here, exactly as the `acme` reference shows them (`examples/core/schema-operation-acme.schema.json`,
//! `schema-operation-acme.skills.get.json`, `schema-operation-acme.skills.list.json`).

use clap::{Arg, ArgAction, ArgGroup, Command, value_parser};
use serde_json::json;

use crate::condition::Condition;
use crate::doc::{Constraint, Fields, Level};
use crate::error::CodeInfo;
use crate::schema::ID_BASE;

use super::{ArgRow, Op};

/// `SKILL_NOT_FOUND`, the refusal of `skills.get` for an unknown guide (ATIP-0046 1.1). An L2 tool has it in its error
/// registry.
pub const SKILL_NOT_FOUND: CodeInfo = CodeInfo::of(
    "SKILL_NOT_FOUND",
    Condition::NotFound,
    "No guide has this id",
    "Pick one of `expected`",
    &[],
);

/// The `schema` command (ATIP-0035 2): `schema [OPERATION] [--collection COLLECTION] [--schemas] [--errors]
/// [--error CODE] [--warnings] [--warning CODE] [--search TASK]`. The selectors exclude one another.
pub fn schema_command() -> Command {
    let flag = |name: &'static str, help: &'static str| {
        Arg::new(name)
            .long(name)
            .action(ArgAction::SetTrue)
            .help(help)
    };
    let code = |name: &'static str, help: &'static str| {
        Arg::new(name).long(name).value_name("CODE").help(help)
    };
    Command::new("schema")
        .about("Describe the tool: its collections, operations, arguments, schemas and errors")
        .arg(Arg::new("operation").help("An operation or a collection; without it, the tree"))
        .arg(
            Arg::new("collection")
                .long("collection")
                .help("A collection: its document, query registry and operations"),
        )
        .arg(flag(
            "schemas",
            "The JSON Schemas of the operation: its input and its outputs",
        ))
        .arg(flag("errors", "The error registry"))
        .arg(code("error", "One entry of the error registry, by code"))
        .arg(flag("warnings", "The warning registry"))
        .arg(code(
            "warning",
            "One entry of the warning registry, by code",
        ))
        .arg(
            Arg::new("search")
                .long("search")
                .value_name("TASK")
                .help("Operations ranked for a task"),
        )
        .group(
            ArgGroup::new("selector")
                .args([
                    "operation",
                    "collection",
                    "errors",
                    "error",
                    "warnings",
                    "warning",
                    "search",
                ])
                .multiple(false),
        )
}

/// The `skills` collection (ATIP-0035 3), added at L2: `skills list [--limit N] [--cursor CURSOR] [--all] [--fields
/// PATHS]` and `skills get <ID> [--full]`.
pub fn skills_command() -> Command {
    Command::new("skills")
        .about("Guides for agents: get, list")
        .subcommand(
            Command::new("get")
                .about("Show one guide for agents")
                // required by the table, not by clap: `id` may arrive in `--input` instead (ATIP-0034 4 step 2)
                .arg(Arg::new("id"))
                .arg(
                    Arg::new("full")
                        .long("full")
                        .action(ArgAction::SetTrue)
                        .help("Include the full material"),
                ),
        )
        .subcommand(
            Command::new("list")
                .about("List the guides for agents")
                .arg(
                    Arg::new("limit")
                        .long("limit")
                        .value_parser(value_parser!(u64).range(1..)),
                )
                .arg(Arg::new("cursor").long("cursor"))
                .arg(Arg::new("all").long("all").action(ArgAction::SetTrue))
                .arg(Arg::new("fields").long("fields").action(ArgAction::Append)),
        )
}

/// The table row of `schema`: `example` is an operation of the tool the examples name, and `collection` the collection
/// the examples name, when the tool has one. The selectors' `atMostOne` comes from the `selector` group of
/// [`schema_command`]; the row adds what clap cannot say, `schemas` requiring `operation`.
pub fn schema_row(example: &str, collection: Option<&str>) -> Op {
    let mut row = Op::read()
        .constraint(Constraint::requires("schemas", Vec::new(), ["operation"]))
        .report("SchemaAnswer")
        .schema(
            "SchemaAnswer",
            json!({ "$ref": format!("{ID_BASE}catalog.schema.json#/$defs/data") }),
        )
        .example(json!({}))
        .example(json!({ "operation": example }));
    if let Some(collection) = collection {
        row = row.example(json!({ "collection": collection }));
    }
    row.example(json!({ "operation": example, "schemas": true }))
        .example(json!({ "errors": true }))
}

/// The table row of `skills.get`: the examples name the guides `first` and `second`.
pub fn skills_get_row(first: &str, second: &str) -> Op {
    Op::read()
        .errors([SKILL_NOT_FOUND.code])
        .argument("id", ArgRow::new().required(true))
        .report("Guide")
        .schema(
            "Guide",
            json!({ "$ref": format!("{ID_BASE}guide.schema.json") }),
        )
        .example(json!({ "id": first }))
        .example(json!({ "id": second, "full": true }))
}

/// The table row of `skills.list`.
pub fn skills_list_row() -> Op {
    Op::read()
        .report_with_fields(
            "GuideList",
            Fields {
                records: "/items".to_string(),
                paths: vec!["description".to_string()],
                keep: vec!["id".to_string()],
                default: Vec::new(),
            },
        )
        .schema(
            "GuideList",
            json!({
                "type": "object",
                "required": ["items"],
                "properties": {
                    "items": {
                        "type": "array",
                        "items": {
                            "type": "object",
                            "required": ["id", "description"],
                            "properties": {
                                "id": { "type": "string" },
                                "description": { "type": "string" }
                            },
                            "additionalProperties": false
                        }
                    }
                },
                "additionalProperties": false
            }),
        )
        .example(json!({}))
        .example(json!({ "limit": 1 }))
}

/// The first line of `--help` (ATIP-0035 1.3): it names `<tool> schema --json` and, at L2, `<tool> skills list` and
/// `<tool> skills get <ID>`.
pub fn help_line(tool: &str, level: Level) -> String {
    let schema = format!(
        "Agents: \"{tool} schema --json\" lists what {tool} does and \"{tool} schema <ID> --json\" describes one operation or collection"
    );
    match level {
        Level::L1 => format!("{schema}."),
        Level::L2 => format!(
            "{schema}; \"{tool} skills list\" lists the guides and \"{tool} skills get <ID>\" shows one."
        ),
    }
}

/// `cmd` and every command below it with [`help_line`] as the first line of its `--help`. Call it on the finished root
/// command.
pub fn point_help_at_schema(cmd: Command, tool: &str, level: Level) -> Command {
    fn point(cmd: Command, line: &str) -> Command {
        cmd.before_help(line.to_string())
            .mut_subcommands(|sub| point(sub, line))
    }
    point(cmd, &help_line(tool, level))
}
