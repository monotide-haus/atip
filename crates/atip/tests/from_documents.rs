//! `Table::from_documents` on what the `acme` reference (`project_acme.rs`) does not declare: a declared singular, a
//! remembered plan, a relation only the table states, two schemas of one name, and the caller's own registry rows over
//! the served ones.

use std::sync::LazyLock;

use atip::condition::Condition;
use atip::doc::{Constraint, Idempotency, Level};
use atip::project::schema_command;
use atip::{ArgRow, Catalog, CodeInfo, Collection, Documents, Op, Table};
use clap::{Arg, ArgAction, Command, value_parser};
use serde_json::{Value, json};

const MOTTO_INVALID: CodeInfo = CodeInfo::of(
    "MOTTO_INVALID",
    Condition::Invalid,
    "A nickname comes with a motto",
    "Give a motto",
    &[],
);

/// The clap tree of the tool; `conflict`: whether it says itself that `--limit` and `--all` exclude each other.
fn tree(conflict: bool) -> Command {
    let option = |name: &'static str| Arg::new(name).long(name).help("A word");
    let switch = |name: &'static str| Arg::new(name).long(name).action(ArgAction::SetTrue);
    let mut limit = Arg::new("limit")
        .long("limit")
        .value_parser(value_parser!(u64).range(1..));
    if conflict {
        limit = limit.conflicts_with("all");
    }
    let people = Command::new("people")
        .about("People")
        .subcommand(
            Command::new("create")
                .about("Add a person")
                .arg(option("name").required(true))
                .arg(option("nickname"))
                .arg(option("motto")),
        )
        .subcommand(
            Command::new("delete")
                .about("Remove a person, after a preview")
                .arg(Arg::new("id").required(true))
                .arg(switch("commit"))
                .arg(Arg::new("plan_digest").long("plan-digest")),
        )
        .subcommand(
            Command::new("list")
                .about("List people")
                .arg(limit)
                .arg(switch("all")),
        );
    Command::new("zoo")
        .subcommand(people)
        .subcommand(schema_command())
}

fn table() -> Table {
    Table::new("zoo", "1.0.0", Level::L1)
        .errors([MOTTO_INVALID])
        .schema_example("people.list")
        .extension("x-zoo", json!({"open": true}))
        .schema("Person", json!({"type": "object"}))
        .collection(
            "people",
            Collection::new()
                .singular("person")
                .item("Person")
                .extension("x-zoo", json!(1)),
        )
        .op(
            "people.create",
            Op::write(Idempotency::ReplaySafe)
                .errors([MOTTO_INVALID.code])
                .report("Person")
                .argument("name", ArgRow::new().extension("x-zoo", json!(2)))
                .argument("nickname", ArgRow::new().default_note("the name"))
                .constraint(
                    Constraint::requires("nickname", Vec::new(), ["motto"])
                        .code(MOTTO_INVALID.code)
                        .help("A nickname comes with a motto"),
                )
                .example(json!({"name": "Ada"})),
        )
        .op(
            "people.delete",
            Op::destructive(Idempotency::ReplaySafe)
                .remembers("plans")
                .report("Person")
                .schema("Person", json!({"type": "object", "required": ["name"]}))
                .example(json!({"id": "1"})),
        )
        .op(
            "people.list",
            Op::read().report("Person").example(json!({"limit": 2})),
        )
}

static DECLARED: LazyLock<Catalog> = LazyLock::new(|| {
    table()
        .project(&tree(true))
        .expect("the tree and the table project")
        .catalog
});

static DOCUMENTS: LazyLock<Documents> = LazyLock::new(|| Documents::new(DECLARED.clone()));

#[test]
fn the_documents_read_back_whether_or_not_the_tree_states_their_relations() {
    for conflict in [true, false] {
        let read = Table::from_documents(&DOCUMENTS)
            .expect("the documents read")
            .project(&tree(conflict))
            .expect("the tree and the read table project");
        assert_eq!(read.catalog, *DECLARED, "conflicts_with: {conflict}");
    }
}

#[test]
fn a_row_the_caller_gives_replaces_the_served_one_of_its_code() {
    let own = CodeInfo {
        fix: "Give --motto",
        ..MOTTO_INVALID
    };
    let table = Table::from_documents(&DOCUMENTS)
        .expect("the documents read")
        .errors([own]);
    assert_eq!(table.error_registry(), [own]);
    let errors = table.project(&tree(true)).expect("projects").catalog.errors;
    let fixes: Vec<&Value> = errors.iter().map(|row| &row["fix"]).collect();
    assert_eq!(fixes, [&json!("Give --motto")]);
}
