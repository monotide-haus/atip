//! `Table::from_documents` on what the `acme` reference (`project_acme.rs`) does not declare: a declared singular, a
//! remembered plan, a relation only the table states, two schemas of one name, a global argument of the root, the
//! caller's own registry rows over the served ones, and the members the reader refuses.

use std::sync::LazyLock;

use atip::condition::Condition;
use atip::doc::{Constraint, Idempotency, Level, ValueType};
use atip::project::schema_command;
use atip::{ArgRow, Catalog, CodeInfo, Collection, Documents, Op, Problem, Table};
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
    let workspace = Arg::new("workspace")
        .long("workspace")
        .global(true)
        .help("The workspace")
        .value_parser(|text: &str| Ok::<_, std::convert::Infallible>(text.to_string()));
    Command::new("zoo")
        .arg(workspace)
        .subcommand(people)
        .subcommand(schema_command())
}

fn table() -> Table {
    Table::new("zoo", "1.0.0", Level::L1)
        .errors([MOTTO_INVALID])
        .schema_example("people.list")
        .extension("x-zoo", json!({"open": true}))
        .argument(
            "workspace",
            ArgRow::new()
                .value_type(ValueType::String)
                .domain(json!({"pattern": "^[a-z]+$"}))
                .extension("x-zoo", json!(3)),
        )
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

#[test]
fn an_argument_a_served_operation_states_in_full_takes_nothing_of_the_shared_one() {
    static SERVED: LazyLock<Catalog> = LazyLock::new(|| {
        let mut served = DECLARED.clone();
        let list = served
            .operations
            .get_mut("people.list")
            .expect("people.list");
        for argument in list["arguments"].as_array_mut().expect("arguments") {
            if *argument == "workspace" {
                *argument = json!({"name": "workspace", "help": "The workspace"});
            }
        }
        served
    });
    static OWN: LazyLock<Documents> = LazyLock::new(|| Documents::new(SERVED.clone()));
    let read = Table::from_documents(&OWN)
        .expect("the documents read")
        .project(&tree(true))
        .expect("projects");
    assert_eq!(
        read.catalog.operations["people.list"],
        SERVED.operations["people.list"]
    );
}

/// The documents with every member of [`REFUSED`] present and as its schema has it.
static QUERIED: LazyLock<Catalog> = LazyLock::new(|| {
    let mut queried = DECLARED.clone();
    queried.collections.get_mut("people").expect("people")["query"] = json!({
        "fields": [{"name": "name", "valueType": "string", "operators": ["$eq"], "help": "The name"}],
        "relations": [{"name": "friends", "collection": "people", "many": true, "maxLimit": 5}],
        "limits": {"depth": 127, "conditions": 1, "listItems": 1, "maxLimit": 1}
    });
    let create = queried
        .operations
        .get_mut("people.create")
        .expect("people.create");
    create["constraints"][0]["if"]["in"] = json!(["Ada", 1]);
    let list = queried
        .operations
        .get_mut("people.list")
        .expect("people.list");
    list["input"] = json!({"maxBytes": 4096, "batch": true, "maxItems": 1});
    queried
});

/// A value the schema of its member refuses: the document's kind and name, the member, the value.
const REFUSED: [(&str, &str, &str, &str); 12] = [
    (
        "collection",
        "people",
        "/query/fields/0/operators/0",
        r#""$regex""#,
    ),
    (
        "collection",
        "people",
        "/query/fields/0/valueType",
        r#""path""#,
    ),
    (
        "collection",
        "people",
        "/query/fields/0/valueType",
        r#""json""#,
    ),
    ("collection", "people", "/query/limits/depth", "0"),
    ("collection", "people", "/query/limits/depth", "128"),
    ("collection", "people", "/query/limits/conditions", "0"),
    ("collection", "people", "/query/limits/listItems", "0"),
    ("collection", "people", "/query/limits/maxLimit", "0"),
    ("collection", "people", "/query/relations/0/maxLimit", "0"),
    ("operation", "people.list", "/input/maxItems", "0"),
    (
        "operation",
        "people.create",
        "/constraints/0/if/in/1",
        "true",
    ),
    ("schemas", "people.list", "/schemas/Person", r#""Person""#),
];

#[test]
fn a_value_its_schema_refuses_is_named_by_document_and_member() {
    static READ: LazyLock<Documents> = LazyLock::new(|| Documents::new(QUERIED.clone()));
    static BROKEN: LazyLock<Vec<Documents>> = LazyLock::new(|| {
        REFUSED
            .iter()
            .map(|(kind, name, member, value)| {
                let mut broken = QUERIED.clone();
                let documents = match *kind {
                    "collection" => &mut broken.collections,
                    "operation" => &mut broken.operations,
                    _ => &mut broken.schemas,
                };
                *documents
                    .get_mut(*name)
                    .and_then(|document| document.pointer_mut(member))
                    .expect("the member") = serde_json::from_str(value).expect("JSON");
                Documents::new(broken)
            })
            .collect()
    });
    Table::from_documents(&READ).expect("the documents read before one member is broken");
    for ((kind, name, member, value), broken) in REFUSED.iter().zip(BROKEN.iter()) {
        let problem = Table::from_documents(broken).expect_err(value);
        assert!(
            matches!(
                &problem,
                Problem::Document { kind: of, operation, member: at, .. }
                    if of == kind && operation == name && at == member
            ),
            "{member} = {value}: {problem}"
        );
    }
}
