//! The reference tool `acme` (`examples/README.md`) as a tool would write it for the crate: a clap tree whose top-level
//! commands are the root operations and the collections, plus one table of what clap does not say, keyed by operation id
//! and by collection. The projection of the two must be the catalog of `examples/core`: the tree, every collection,
//! every operation and every `schemas` answer, and a `Catalog` built from it must serve and derive what one loaded from
//! the example files does.
//!
//! `schema` and the `skills` collection come from the crate (`schema_command`, `skills_command`): the table has no row
//! for them. The registries and the output schemas are read from the examples: they pass through the projection as the
//! table gives them, and what the test holds the projection to is which of them each `schemas` answer carries and what
//! it derives next to them.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::LazyLock;

use clap::{Arg, ArgAction, Command, value_parser};
use serde_json::{Map, Value, json};

use atip::doc::{
    Binding, Fields, Idempotency, Level, Limits, On, Query, QueryField, Relation, Validator,
    ValueType,
};
use atip::error::{ReasonInfo, WarningInfo};
use atip::project::{Problem, point_help_at_schema, schema_command, skills_command};
use atip::{ArgRow, Catalog, CodeInfo, Collection, Documents, Op, Table};

// ---------------------------------------------------------------- the clap tree

/// `--team`/`-t`: the one argument several operations share.
fn team() -> Arg {
    Arg::new("team")
        .long("team")
        .short('t')
        .required(true)
        .help("The team")
}

/// A reserved argument as an operation names it: its fixed shape and no help.
fn reserved(name: &'static str) -> Arg {
    let flag = |long: &'static str| Arg::new(name).long(long);
    match name {
        "id" => Arg::new("id").required(true),
        "parent" => flag("parent").required(true),
        "all" | "commit" | "dry_run" | "wait" => flag(match name {
            "dry_run" => "dry-run",
            other => other,
        })
        .action(ArgAction::SetTrue),
        "limit" => flag("limit").value_parser(value_parser!(u64).range(1..)),
        "fields" => flag("fields").action(ArgAction::Append),
        "sort" => flag("sort").action(ArgAction::Append).value_delimiter(','),
        "plan_digest" => flag("plan-digest"),
        "idempotency_key" => flag("idempotency-key"),
        other => flag(other),
    }
}

/// A page bound of its own: a default, a domain and help.
fn page_limit() -> Arg {
    Arg::new("limit")
        .long("limit")
        .value_name("N")
        .value_parser(value_parser!(u64).range(1..))
        .default_value("50")
        .conflicts_with("all")
        .help("Return at most this many items")
}

fn flag(name: &'static str, help: &'static str) -> Arg {
    Arg::new(name)
        .long(name)
        .action(ArgAction::SetTrue)
        .help(help)
}

fn option(name: &'static str, value_name: &'static str, help: &'static str) -> Arg {
    Arg::new(name).long(name).value_name(value_name).help(help)
}

fn verb(name: &'static str, about: &'static str) -> Command {
    Command::new(name).about(about)
}

fn acme_command() -> Command {
    let comments = Command::new("comments")
        .about("Comments on a wiki page: create, list")
        .subcommand(
            verb("create", "Add a comment to a wiki page")
                .arg(reserved("parent"))
                .arg(
                    Arg::new("body")
                        .long("body")
                        .required(true)
                        .help("The comment text, one paragraph"),
                )
                .arg(reserved("idempotency_key")),
        )
        .subcommand(
            verb("list", "List the comments of a wiki page, a page at a time")
                .arg(reserved("parent"))
                .arg(page_limit())
                .arg(reserved("cursor"))
                .arg(reserved("all")),
        );
    let deploys = Command::new("deploys")
        .about("Deployments: create, get, history")
        .subcommand(
            verb("create", "Start deploying the project to an environment; the deployment runs on a worker and is followed with deploys.get")
                .arg(Arg::new("environment").required(true).help("The environment to deploy to (staging, production)"))
                .arg(reserved("idempotency_key")),
        )
        .subcommand(
            verb("get", "Show a deployment's state, or wait until it ends")
                .arg(reserved("id"))
                .arg(reserved("wait"))
                .arg(
                    Arg::new("timeout")
                        .long("timeout")
                        .value_name("DURATION")
                        .default_value("10m")
                        .help("How long wait holds the request (90s, 10m, 1h30m)"),
                ),
        )
        .subcommand(
            verb("history", "List the past deployments to the environments of a deployment group").arg(
                Arg::new("group")
                    .long("group")
                    .required(true)
                    .value_name("DEPLOY_GROUP")
                    .help("The deployment group: a named set of environments, unrelated to member groups"),
            ),
        );
    let filters = Command::new("filters").about("Member filters: test").subcommand(
        verb("test", "Count the members a JSON filter matches (true matches everyone, false no one)")
            .arg(
                Arg::new("filter")
                    .required(true)
                    .value_name("FILTER_JSON")
                    .help("The filter: an object of field conditions, or true/false"),
            )
            .arg(option(
                "scope",
                "JSON",
                "Restrict the count to members matching this JSON value; {\"$ref\": \"<member>\"} names one member",
            ))
            .arg(
                Arg::new("weight")
                    .long("weight")
                    .value_parser(value_parser!(f64))
                    .help("Weigh each match by this factor; any number up to 1e20 in magnitude"),
            ),
    );
    let name = |help: &'static str| Arg::new("name").long("name").required(true).help(help);
    let members = Command::new("members")
        .about("Team members: create, delete, export, find, get, list, prune, roster, select, tag, update")
        .subcommand(
            verb("create", "Add a member to a team")
                .arg(team())
                .arg(name("The member's display name"))
                .arg(reserved("idempotency_key"))
                .arg(reserved("dry_run")),
        )
        .subcommand(
            verb("delete", "Delete a member, after a preview")
                .arg(reserved("id"))
                .arg(reserved("commit"))
                .arg(reserved("plan_digest"))
                .arg(reserved("idempotency_key")),
        )
        .subcommand(
            verb("export", "Export a team's members in the directory's paged envelope (records at /items/items)")
                .arg(team())
                .arg(reserved("fields")),
        )
        .subcommand(
            verb("find", "Find the members of a team by display name")
                .arg(team())
                .arg(name("The display name: one line, without leading or trailing white space")),
        )
        .subcommand(
            verb("get", "Show one member by id")
                .arg(reserved("id"))
                .arg(reserved("include"))
                .arg(reserved("fields")),
        )
        .subcommand(
            verb("list", "List the members of a team, a page at a time")
                .arg(team())
                .arg(page_limit())
                .arg(reserved("cursor"))
                .arg(reserved("all"))
                .arg(reserved("where"))
                .arg(
                    Arg::new("sort")
                        .long("sort")
                        .action(ArgAction::Append)
                        .value_delimiter(',')
                        .help("Sort order: field paths, - before one for descending (-joinedAt,name)"),
                )
                .arg(reserved("include"))
                .arg(reserved("fields")),
        )
        .subcommand(
            verb("prune", "Delete the member records of a team older than a date, after a preview")
                .arg(team())
                .arg(
                    Arg::new("before")
                        .long("before")
                        .required(true)
                        .value_name("DATE")
                        .help("Delete records dated before this day (YYYY-MM-DD)"),
                )
                .arg(reserved("commit"))
                .arg(reserved("plan_digest")),
        )
        .subcommand(
            verb("roster", "Print a team's roster as published to the directory (records under the key member/list)")
                .arg(team())
                .arg(reserved("fields")),
        )
        .subcommand(
            verb("select", "List the members of a team that carry every given tag and hold one of the given roles")
                .arg(team())
                .arg(
                    Arg::new("tag")
                        .long("tag")
                        .required(true)
                        .action(ArgAction::Append)
                        .value_delimiter(',')
                        .help("A tag the member carries; repeat it or give a comma-separated list"),
                )
                .arg(
                    Arg::new("role")
                        .long("role")
                        .value_parser(["owner", "maintainer", "member"])
                        .action(ArgAction::Append)
                        .value_delimiter(',')
                        .help("A role the member holds, any of them; repeat it or give a comma-separated list"),
                )
                .arg(option(
                    "group",
                    "MEMBER_GROUP",
                    "Only the members of this member group (a set of members within the team)",
                )),
        )
        .subcommand(
            verb("tag", "Add a tag to a member")
                .arg(reserved("id"))
                .arg(Arg::new("tag").long("tag").required(true).help("The tag to add"))
                .arg(option("by", "EMAIL", "Who adds the tag, an email address (recorded, not checked)")),
        )
        .subcommand(
            verb("update", "Rename a member")
                .arg(reserved("id"))
                .arg(name("The member's new display name"))
                .arg(reserved("idempotency_key")),
        );
    let pages = Command::new("pages")
        .about("Wiki pages: label, recent")
        .subcommand(
            verb("label", "Add labels to a wiki page, recording each change in the page's label history")
                .arg(reserved("id"))
                .arg(
                    Arg::new("label")
                        .long("label")
                        .required(true)
                        .action(ArgAction::Append)
                        .help("A label, lowercase group:value (topic:setup, status:draft); repeat it for several labels"),
                )
                .arg(option("reason", "TEXT", "Why, one sentence (kept in the history)"))
                .arg(reserved("dry_run")),
        )
        .subcommand(verb("recent", "List the most recently changed wiki pages"));
    let quota = Command::new("quota")
        .about("The team's request quota: get")
        .subcommand(verb("get", "Show the team's request quota"));
    let users = Command::new("users").about("Users: list").subcommand(
        verb("list", "List the users, a page at a time")
            .arg(
                Arg::new("limit")
                    .long("limit")
                    .value_name("N")
                    .value_parser(value_parser!(u64).range(1..))
                    .default_value("50")
                    .conflicts_with("all")
                    .help("Return at most this many items"),
            )
            .arg(reserved("cursor"))
            .arg(reserved("all"))
            .arg(reserved("where"))
            .arg(reserved("sort"))
            .arg(reserved("fields")),
    );
    Command::new("acme")
        .arg(
            Arg::new("json")
                .long("json")
                .global(true)
                .action(ArgAction::SetTrue)
                .help("Print the answer as one JSON document"),
        )
        .arg(
            Arg::new("input")
                .long("input")
                .global(true)
                .value_name("JSON|FILE|-")
                .help("The input document"),
        )
        .subcommand(
            verb("build", "Build the project, streaming one event per step")
                .arg(flag("quiet", "Print no step events, only the result"))
                .arg(
                    Arg::new("verbose")
                        .long("verbose")
                        .short('v')
                        .action(ArgAction::Count)
                        .help("Print more detail per step: 1 adds timings, 2 adds commands (at most 2)"),
                ),
        )
        .subcommand(comments)
        .subcommand(deploys)
        .subcommand(filters)
        .subcommand(
            verb("lint", "Check project files for problems; with no file, the project file acme.yaml").arg(
                Arg::new("file")
                    .num_args(1..)
                    .value_parser(value_parser!(PathBuf))
                    .default_value("acme.yaml")
                    .help("The files to check (default: acme.yaml)"),
            ),
        )
        .subcommand(members)
        .subcommand(pages)
        .subcommand(quota)
        .subcommand(schema_command())
        .subcommand(skills_command())
        .subcommand(users)
}

// -------------------------------------------------------------------- the examples

fn core_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/core")
}

/// Every `schema` answer of acme the catalog holds, by file name: not an `invalid/` one, not a search answer.
fn answers() -> BTreeMap<String, Value> {
    std::fs::read_dir(core_dir())
        .expect("examples/core")
        .map(|entry| entry.expect("an entry").path())
        .filter_map(|path| {
            let name = path.file_name()?.to_str()?.to_string();
            let acme = name
                .strip_prefix("schema-")
                .and_then(|rest| rest.split_once('-'))
                .is_some_and(|(_, tool)| tool.starts_with("acme."));
            let whole = name == "schema-tree-acme.json";
            ((acme || whole) && !name.contains(".search")).then(|| {
                let text = std::fs::read_to_string(&path).expect("readable");
                (name, serde_json::from_str(&text).expect("JSON"))
            })
        })
        .collect()
}

fn answer<'a>(answers: &'a BTreeMap<String, Value>, file: &str) -> &'a Value {
    &answers
        .get(file)
        .unwrap_or_else(|| panic!("the examples have no {file}"))["data"]
}

/// A registry answer of `examples/core`, read once: the registry rows borrow their `&'static str`s from it.
fn registry_answer(file: &str) -> Value {
    let text = std::fs::read_to_string(core_dir().join(file)).expect("readable");
    serde_json::from_str::<Value>(&text).expect("JSON")["data"].take()
}

static ERRORS: LazyLock<Value> = LazyLock::new(|| registry_answer("schema-errors-acme.json"));
static WARNINGS: LazyLock<Value> = LazyLock::new(|| registry_answer("schema-warnings-acme.json"));

fn text(value: &'static Value) -> &'static str {
    value.as_str().expect("a string")
}

fn rows(registry: &'static Value, key: &str) -> &'static [Value] {
    registry[key].as_array().expect("rows")
}

/// The reasons of each row of [`ERRORS`], in row order.
static REASONS: LazyLock<Vec<Vec<ReasonInfo>>> = LazyLock::new(|| {
    rows(&ERRORS, "errors")
        .iter()
        .map(|row| {
            row["reasons"]
                .as_array()
                .map_or_else(Default::default, |reasons| {
                    reasons
                        .iter()
                        .map(|reason| ReasonInfo {
                            reason: text(&reason["reason"]),
                            meaning: text(&reason["meaning"]),
                            fix: text(&reason["fix"]),
                        })
                        .collect()
                })
        })
        .collect()
});

/// The registry of `examples/core/schema-errors-acme.json`: every code, the core ones included.
fn registry() -> Vec<CodeInfo> {
    rows(&ERRORS, "errors")
        .iter()
        .zip(REASONS.iter())
        .map(|(row, reasons)| CodeInfo {
            code: text(&row["code"]),
            refused: row["refused"] == true,
            retryable: row["retryable"] == true,
            verdict: row["verdict"] == true,
            meaning: text(&row["meaning"]),
            fix: text(&row["fix"]),
            reasons,
        })
        .collect()
}

fn warnings() -> Vec<WarningInfo> {
    rows(&WARNINGS, "warnings")
        .iter()
        .map(|row| WarningInfo {
            code: text(&row["code"]),
            meaning: text(&row["meaning"]),
            fix: text(&row["fix"]),
        })
        .collect()
}

/// Whether the projection derives a schema of this name from the arguments and the collection (ATIP-0022 6.1).
fn derived(name: &str) -> bool {
    name == "Input" || name == "Include" || name.starts_with("Where")
}

/// The schemas the outputs of acme's operations reach, by name, from the `schemas` answers of the examples: each is the
/// same wherever it appears, so the table holds it once and the projection copies it to the answers that reach it.
fn output_schemas(answers: &BTreeMap<String, Value>) -> Map<String, Value> {
    let mut out = Map::new();
    for (file, answer) in answers {
        let Some(operation) = file
            .strip_prefix("schema-schemas-acme.")
            .and_then(|rest| rest.strip_suffix(".json"))
        else {
            continue;
        };
        if operation == "schema" || operation.starts_with("skills.") {
            continue;
        }
        for (name, schema) in answer["data"]["schemas"].as_object().expect("schemas") {
            if derived(name) {
                continue;
            }
            if let Some(held) = out.get(name) {
                assert_eq!(held, schema, "{name} reads alike wherever it is reached");
            }
            out.insert(name.clone(), schema.clone());
        }
    }
    out
}

// -------------------------------------------------------------------- the table

fn strings<const N: usize>(items: [&str; N]) -> Vec<String> {
    items.iter().map(|item| (*item).to_string()).collect()
}

fn field(name: &str, operators: &[&str], help: &str) -> QueryField {
    QueryField {
        name: name.to_string(),
        value_type: ValueType::String,
        possible_values: Vec::new(),
        domain: None,
        repeatable: false,
        operators: operators
            .iter()
            .map(|operator| (*operator).to_string())
            .collect(),
        sortable: false,
        help: help.to_string(),
    }
}

fn members_query() -> Query {
    Query {
        default_sort: strings(["name"]),
        fields: vec![
            QueryField {
                sortable: true,
                ..field(
                    "name",
                    &["$eq", "$ne", "$in", "$contains", "$startsWith"],
                    "The display name",
                )
            },
            QueryField {
                domain: Some(json!({"format": "date"})),
                sortable: true,
                ..field(
                    "joinedAt",
                    &["$eq", "$lt", "$lte", "$gt", "$gte", "$exists"],
                    "The day the member joined (YYYY-MM-DD)",
                )
            },
            QueryField {
                value_type: ValueType::Enum,
                possible_values: strings(["UTC", "Asia/Seoul", "Europe/Berlin"]),
                ..field(
                    "profile.timezone",
                    &["$eq", "$ne", "$in", "$exists"],
                    "The member's time zone",
                )
            },
            QueryField {
                repeatable: true,
                ..field(
                    "tags",
                    &["$contains", "$exists"],
                    "The tags the member carries",
                )
            },
            QueryField {
                value_type: ValueType::Boolean,
                ..field(
                    "active",
                    &["$eq", "$ne", "$exists"],
                    "Whether the member is active",
                )
            },
        ],
        relations: vec![Relation {
            name: "owners".to_string(),
            collection: "users".to_string(),
            many: true,
            max_limit: Some(20),
            default_limit: None,
            fields: None,
        }],
        limits: Limits {
            depth: 2,
            conditions: 8,
            list_items: 20,
            max_limit: 100,
        },
    }
}

fn users_query() -> Query {
    Query {
        default_sort: strings(["name"]),
        fields: vec![
            QueryField {
                sortable: true,
                ..field(
                    "name",
                    &["$eq", "$in", "$contains", "$startsWith"],
                    "The user's name",
                )
            },
            field(
                "email",
                &["$eq", "$in", "$startsWith"],
                "The user's email address",
            ),
        ],
        relations: Vec::new(),
        limits: Limits {
            depth: 1,
            conditions: 4,
            list_items: 10,
            max_limit: 50,
        },
    }
}

fn record_fields(records: &str, paths: Vec<String>, default: Vec<String>) -> Fields {
    Fields {
        records: records.to_string(),
        paths,
        keep: strings(["id"]),
        default,
    }
}

/// The selectable paths of a member.
fn member_paths() -> Vec<String> {
    strings([
        "name",
        "profile",
        "profile.name",
        "profile.email",
        "profile.timezone",
        "tags",
        "joinedAt",
        "active",
        "badge",
        "note",
        "[\"display-name\"]",
        "attributes",
        "labels",
        "labels[]",
        "settings",
    ])
}

fn acme_table(answers: &BTreeMap<String, Value>) -> Table {
    let tag = ArgRow::new().domain(json!({"pattern": "^[a-z][a-z0-9-]*$"}));
    let display_name = ArgRow::new().domain(json!({"maxLength": 100}));
    Table::new("acme", "1.0.0", Level::L2)
        .share("team")
        .argument("where", ArgRow::new().value_type(ValueType::Json))
        .argument("include", ArgRow::new().value_type(ValueType::Json))
        .errors(registry())
        .warnings(warnings())
        .schemas(output_schemas(answers))
        .schema_example("members.list")
        .guides(["acme", "deploy"])
        .group(
            "delivery",
            "Deployments and the request quota",
            ["deploys", "quota"],
        )
        .group(
            "directory",
            "Members, users and member filters",
            ["members", "users", "filters"],
        )
        .group(
            "wiki",
            "Wiki pages and their comments",
            ["pages", "comments"],
        )
        .verb(
            "find",
            "list",
            "Find the members of a team by display name",
            "list filters on declared fields, and find matches a display name",
        )
        .verb(
            "history",
            "list",
            "List the past deployments of a deployment group",
            "a deployment is read by id, and nothing lists the past of a group",
        )
        .verb(
            "label",
            "update",
            "Add labels to a wiki page and record the change",
            "update replaces what is stored and records no history",
        )
        .verb(
            "recent",
            "list",
            "List the wiki pages changed last",
            "list takes its order from the caller, and recent fixes it",
        )
        .verb(
            "roster",
            "get",
            "Print the roster of a team as the directory publishes it",
            "list answers the items of the tool, not the shape the directory publishes",
        )
        .verb(
            "select",
            "list",
            "List the members that carry every given tag and hold one of the given roles",
            "list compares one value in each condition, and select takes sets",
        )
        .verb(
            "tag",
            "update",
            "Add a tag to a member",
            "update replaces the tags and runs no check of a tag",
        )
        .verb(
            "test",
            "check",
            "Count the members a filter matches",
            "check reports what is wrong, and test counts matches",
        )
        .collection(
            "deploys",
            Collection::new().item("DeployStatus").guides(["deploy"]),
        )
        .collection("filters", Collection::new())
        .collection("members", Collection::new().item("Member").query(members_query()))
        .collection("pages", Collection::new())
        .collection("skills", Collection::new())
        .collection("comments", Collection::new().parent("pages").item("Comment"))
        .collection("quota", Collection::new().singleton().item("Quota"))
        .collection("users", Collection::new().item("User").query(users_query()))
        .op(
            "build",
            Op::write(Idempotency::ReplaySafe)
                .errors(["BUILD_FAILED"])
                .stream("BuildResult", "BuildEvent")
                .argument("verbose", ArgRow::new().domain(json!({"maximum": 2})))
                .example(json!({}))
                .example(json!({"verbose": 2}))
                .example(json!({"quiet": true})),
        )
        .op(
            "comments.create",
            Op::write(Idempotency::Appends)
                .errors(["PAGE_NOT_FOUND", "RECONCILIATION_REQUIRED"])
                .report("Comment")
                .example(json!({"parent": "getting-started", "body": "Thanks, this helped."}))
                .max_bytes(65536),
        )
        .op(
            "comments.list",
            Op::read()
                .errors(["PAGE_NOT_FOUND"])
                .report("CommentList")
                .example(json!({"parent": "getting-started"}))
                .example(json!({"parent": "getting-started", "limit": 10})),
        )
        .op(
            "deploys.create",
            Op::write(Idempotency::Appends)
                .note("records one deployment, then queues it on the deploy worker; a repeat with the same idempotencyKey and arguments returns the deployment it started")
                .monitor("deploys.get")
                .errors(["DEPLOYMENT_DENIED", "DEPLOYMENT_INCOMPLETE", "ENVIRONMENT_NOT_FOUND", "RATE_LIMITED", "RECONCILIATION_REQUIRED"])
                .report("DeployAccepted")
                .argument("environment", ArgRow::new().domain(json!({"pattern": "^[a-z][a-z0-9-]*$"})))
                .example(json!({"environment": "staging"}))
                .example(json!({"environment": "staging", "idempotencyKey": "release-42"})),
        )
        .op(
            "deploys.get",
            Op::read()
                .errors(["DEPLOYMENT_EXPIRED", "DEPLOYMENT_FAILED", "DEPLOYMENT_INCOMPLETE", "DEPLOYMENT_NOT_FOUND", "DEPLOYMENT_TIMEOUT"])
                .report("DeployStatus")
                .example(json!({"id": "d-7f3a"}))
                .example(json!({"id": "d-7f3a", "wait": true, "timeout": "10m"})),
        )
        .op(
            "deploys.history",
            Op::read().on(On::Collection).report("DeployHistoryReport").example(json!({"group": "production"})),
        )
        .op(
            "filters.test",
            Op::read()
                .on(On::Collection)
                .report("FilterTestReport")
                .argument("filter", ArgRow::new().value_type(ValueType::Json).domain(json!({"type": ["object", "boolean"]})))
                .argument(
                    "scope",
                    ArgRow::new()
                        .value_type(ValueType::Json)
                        .domain(json!({"properties": {"$ref": {"type": "string"}}, "description": "A member reference may be given as {\"$ref\": \"<member>\"}."})),
                )
                .argument("weight", ArgRow::new().domain(json!({"minimum": -1e20, "maximum": 1e20})))
                .example(json!({"filter": {"tag": "core"}}))
                .example(json!({"filter": false}))
                .example(json!({"filter": true, "scope": {"a": 1, "b": 2}}))
                .example(json!({"filter": true, "weight": 1}))
                .max_bytes(65536),
        )
        .op(
            "lint",
            Op::read()
                .errors(["FILE_NOT_FOUND", "LINT_FAILED"])
                .report("LintReport")
                .example(json!({}))
                .example(json!({"file": ["src/a.yaml", "src/b.yaml"]}))
                .max_bytes(65536),
        )
        .op(
            "members.create",
            Op::write(Idempotency::Appends)
                .errors(["RECONCILIATION_REQUIRED", "TEAM_NOT_FOUND"])
                .report("Member")
                .argument("name", display_name.clone())
                .example(json!({"team": "core", "name": "Grace Hopper"}))
                .example(json!({"team": "core", "name": "Grace Hopper", "dryRun": true})),
        )
        .op(
            "members.delete",
            Op::destructive(Idempotency::ReplaySafe)
                .note("appends one audit line for a commit; a preview writes nothing")
                .errors(["MEMBER_NOT_FOUND"])
                .report("DeleteReport")
                .example(json!({"id": "41"})),
        )
        .op(
            "members.export",
            Op::read()
                .on(On::Collection)
                .errors(["TEAM_NOT_FOUND"])
                .report_with_fields("ExportResult", record_fields("/items/items", strings(["name", "email"]), Vec::new()))
                .example(json!({"team": "core"}))
                .example(json!({"team": "core", "fields": ["email"]})),
        )
        .op(
            "members.find",
            Op::read()
                .on(On::Collection)
                .errors(["TEAM_NOT_FOUND"])
                .report("MemberFindReport")
                .argument(
                    "name",
                    ArgRow::new().domain(json!({"maxLength": 100, "pattern": "^\\P{White_Space}([\\P{White_Space}\\p{Zs}\\t]*\\P{White_Space})?$"})),
                )
                .example(json!({"team": "core", "name": "Ada Lovelace"}))
                .example(json!({"team": "core", "name": "Ada"})),
        )
        .op(
            "members.get",
            Op::read()
                .errors(["MEMBER_NOT_FOUND"])
                .report_with_fields("Member", record_fields("", member_paths(), Vec::new()))
                .example(json!({"id": "7"}))
                .example(json!({"id": "7", "include": {"owners": {}}}))
                .example(json!({"id": "7", "include": {"owners": {"fields": ["name"]}}}))
                .example(json!({"id": "9007199254740991"})),
        )
        .op(
            "members.list",
            Op::read()
                .errors(["TEAM_NOT_FOUND"])
                .report_with_fields("MemberList", record_fields("/items", member_paths(), strings(["name", "profile.name"])))
                .argument("limit", ArgRow::new().domain(json!({"maximum": 100})))
                .example(json!({"team": "core"}))
                .example(json!({"team": "core", "limit": 2, "fields": ["profile.name"], "where": {"tags": {"$contains": "core"}},
                    "sort": ["-joinedAt", "name"], "include": {"owners": {"fields": ["email"]}}}))
                .example(json!({"team": "core", "all": true}))
                .example(json!({"team": "core", "where": {"$or": [{"profile.timezone": "UTC"}, {"$not": {"active": true}}]}}))
                .max_bytes(65536),
        )
        .op(
            "members.prune",
            Op::destructive(Idempotency::ReplaySafe)
                .on(On::Collection)
                .note("appends one audit line for a commit; a preview writes nothing")
                .errors(["TEAM_NOT_FOUND"])
                .report("PruneReport")
                .argument("before", ArgRow::new().domain(json!({"pattern": "^[0-9]{4}-[0-9]{2}-[0-9]{2}$"})))
                .example(json!({"team": "core", "before": "2020-01-01"})),
        )
        .op(
            "members.roster",
            Op::read()
                .on(On::Collection)
                .errors(["TEAM_NOT_FOUND"])
                .report_with_fields("RosterReport", record_fields("/member~1list", strings(["name", "email"]), Vec::new()))
                .example(json!({"team": "core"}))
                .example(json!({"team": "core", "fields": ["email"]})),
        )
        .op(
            "members.select",
            Op::read()
                .on(On::Collection)
                .errors(["TEAM_NOT_FOUND"])
                .report("MemberSelectReport")
                .argument("tag", tag.clone())
                .example(json!({"team": "core", "tag": ["lead", "oncall"]}))
                .example(json!({"team": "core", "tag": ["lead"], "group": "platform"}))
                .example(json!({"team": "core", "tag": ["lead", "oncall"], "role": ["owner", "maintainer"]}))
                .max_bytes(65536),
        )
        .op(
            "members.tag",
            Op::write(Idempotency::ReplaySafe)
                .on(On::Item)
                .errors(["MEMBER_NOT_FOUND", "TAG_INVALID"])
                .report("MemberTagReport")
                .batch_report("BatchMemberTagReport", "the CLI input is an array")
                .argument("tag", tag)
                .argument("by", ArgRow::new().domain(json!({"format": "email", "maxLength": 254})))
                .validator(
                    Validator {
                        arguments: strings(["tag"]),
                        code: "TAG_INVALID".to_string(),
                        description: "The tags admin and owner are reserved for the directory and cannot be added by hand. The domain's pattern admits them; this check refuses them.".to_string(),
                        extensions: BTreeMap::new(),
                    },
                    vec![json!({"id": "7", "tag": "admin"})],
                )
                .example(json!({"id": "7", "tag": "core"}))
                .max_bytes(65536)
                .batch(100),
        )
        .op(
            "members.update",
            Op::write(Idempotency::ReplaySafe)
                .errors(["MEMBER_NOT_FOUND"])
                .report("Member")
                .argument("name", display_name)
                .example(json!({"id": "7", "name": "Ada King"})),
        )
        .op(
            "pages.label",
            Op::write(Idempotency::ReplaySafe)
                .on(On::Item)
                .note("appends one entry to the page's label history, none when every label is there already; never rewrites an entry")
                .errors(["PAGE_NOT_FOUND", "STORE_UNAVAILABLE"])
                .report("PageLabels")
                .example(json!({"id": "getting-started", "label": ["topic:setup", "status:draft"], "reason": "First draft of the setup guide"}))
                .example(json!({"id": "getting-started", "label": ["status:draft"]}))
                .max_bytes(1_048_576)
                .extension("x-acme", json!({"needsLogin": false})),
        )
        .op("pages.recent", Op::read().on(On::Collection).report("RecentPages").example(json!({})))
        .op("quota.get", Op::read().report("Quota").example(json!({})))
        .op(
            "users.list",
            Op::read()
                .report_with_fields("UserList", record_fields("/items", strings(["name", "email"]), Vec::new()))
                .argument("limit", ArgRow::new().domain(json!({"maximum": 50})))
                .example(json!({}))
                .example(json!({"limit": 2, "where": {"name": {"$startsWith": "G"}}, "sort": ["name"]})),
        )
}

// ------------------------------------------------------------------------ tests

fn value<T: serde::Serialize>(doc: &T) -> Value {
    serde_json::to_value(doc).expect("a document serializes")
}

#[test]
fn the_projection_of_the_acme_tree_and_table_is_every_schema_answer_of_the_examples() {
    let answers = answers();
    let projection = acme_table(&answers)
        .project(&acme_command())
        .expect("acme's tree and table project");
    let mut compared = 1;
    assert_eq!(
        value(&projection.tree),
        *answer(&answers, "schema-tree-acme.json"),
        "tree"
    );
    for collection in &projection.tree.collections {
        let file = format!("schema-collection-acme.{}.json", collection.collection);
        assert_eq!(value(collection), *answer(&answers, &file), "{file}");
        compared += 1;
    }
    for operation in &projection.operations {
        let file = format!("schema-operation-acme.{}.json", operation.operation);
        assert_eq!(value(operation), *answer(&answers, &file), "{file}");
        compared += 1;
    }
    for schemas in &projection.schemas {
        let file = format!("schema-schemas-acme.{}.json", schemas.operation);
        assert_eq!(value(schemas), *answer(&answers, &file), "{file}");
        compared += 1;
    }
    let documents = answers
        .keys()
        .filter(|file| {
            ["-tree-", "-collection-", "-operation-", "-schemas-"]
                .iter()
                .any(|kind| file.contains(kind))
        })
        .count();
    assert_eq!(
        compared, documents,
        "every tree, collection, operation and schemas answer of the examples is projected, and no other"
    );
}

#[test]
fn the_catalog_serves_the_schema_answers_and_derives_openapi_as_one_loaded_from_the_examples() {
    let answers = answers();
    let projected = acme_table(&answers)
        .project(&acme_command())
        .expect("acme's tree and table project")
        .catalog;
    let loaded = Catalog::from_answers(answers.values());
    assert_eq!(projected, loaded, "the catalog the tool serves");
    for binding in [Binding::Http, Binding::Mcp] {
        for stdio in [false, true] {
            assert_eq!(
                projected.project(binding, stdio),
                loaded.project(binding, stdio),
                "{binding:?} catalog, stdio {stdio}"
            );
        }
    }
    assert_eq!(
        projected.project(Binding::Http, false).openapi(),
        loaded.project(Binding::Http, false).openapi(),
        "OpenAPI"
    );
    for (file, answer) in &answers {
        let data = &answer["data"];
        let arguments = match data["kind"].as_str() {
            // acme has groups, so its bare answer is short (ATIP-0022 3.1); the example is the tree with nothing left out
            Some("tree") => {
                assert_eq!(&projected.tree, data, "the tree of {file}");
                continue;
            }
            Some("collection") => json!({ "collection": data["collection"] }),
            Some("operation") => json!({ "operation": data["operation"] }),
            Some("schemas") => json!({ "operation": data["operation"], "schemas": true }),
            Some("errors") => json!({ "errors": true }),
            Some("warnings") => json!({ "warnings": true }),
            Some("error") => json!({ "error": data["error"]["code"] }),
            Some("warning") => json!({ "warning": data["warning"]["code"] }),
            _ => continue,
        };
        assert_eq!(
            projected.schema_answer(arguments.as_object().expect("an object")),
            Ok(data.clone()),
            "the `schema` answer of {file}"
        );
    }
}

/// The documents acme's `schema` answers.
fn documents() -> Catalog {
    Catalog::from_answers(answers().values())
}

#[test]
fn a_table_read_from_the_documents_of_acme_projects_the_same_documents() {
    static DECLARED: LazyLock<Catalog> = LazyLock::new(|| {
        acme_table(&answers())
            .project(&acme_command())
            .expect("acme's tree and table project")
            .catalog
    });
    static READ: LazyLock<Documents> = LazyLock::new(|| Documents::new(DECLARED.clone()));
    let read = Table::from_documents(&READ)
        .expect("acme's documents read")
        .project(&acme_command())
        .expect("acme's tree and the read table project");
    assert_eq!(read.catalog, *DECLARED);
}

#[test]
fn a_member_that_breaks_its_schema_is_named_and_an_unknown_one_is_ignored() {
    static LATER: LazyLock<Documents> = LazyLock::new(|| {
        let mut later = documents();
        let update = later
            .operations
            .get_mut("members.update")
            .expect("members.update");
        update["addedLater"] = json!(true);
        update["arguments"][1]["addedLater"] = json!("x");
        Documents::new(later)
    });
    static BROKEN: LazyLock<Documents> = LazyLock::new(|| {
        let mut broken = documents();
        broken
            .operations
            .get_mut("members.update")
            .expect("members.update")["arguments"][1]["required"] = json!("yes");
        Documents::new(broken)
    });
    let read = Table::from_documents(&LATER)
        .expect("an unknown member is ignored")
        .project(&acme_command())
        .expect("projects");
    assert_eq!(
        read.catalog.operations["members.update"],
        documents().operations["members.update"]
    );

    let problem = Table::from_documents(&BROKEN).expect_err("`required` is a boolean");
    assert_eq!(
        problem,
        Problem::Document {
            kind: "operation",
            operation: "members.update".to_string(),
            member: "/arguments/1/required".to_string(),
            rule: "is not a boolean",
        }
    );
    assert_eq!(
        problem.to_string(),
        "the `operation` document of `members.update`: `/arguments/1/required` is not a boolean"
    );
}

#[test]
fn the_first_help_line_of_every_command_names_schema_and_at_l2_the_guides() {
    let root = point_help_at_schema(acme_command(), "acme", Level::L2);
    for words in [
        &[][..],
        &["members"],
        &["members", "list"],
        &["skills", "get"],
    ] {
        let mut cmd = &root;
        for word in words {
            cmd = cmd.find_subcommand(word).expect("a command");
        }
        let help = cmd.clone().render_help().to_string();
        let first = help.lines().next().expect("a line");
        assert!(
            first.contains("acme schema --json")
                && first.contains("acme skills list")
                && first.contains("acme skills get"),
            "{words:?}: {first}"
        );
    }
}
