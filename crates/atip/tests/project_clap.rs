//! What a tool author notices of the projection of a clap tree: the value type each clap argument becomes, the members left
//! out at their default, a parser the projection cannot read refused rather than guessed, the shared and reserved
//! arguments named, and the line `--help` opens with. The reference tool `acme` is `tests/project_acme.rs`.

use clap::{Arg, ArgAction, Command, value_parser};
use serde_json::{Value, json};

use atip::check::catalog_problems;
use atip::doc::{Constraint, Level, ValueType};
use atip::project::{help_line, point_help_at_schema, schema_command};
use atip::{ArgRow, Collection, Op, Problem, Projection, Table};

/// A one-operation tool (`tool run`) at L1: the operation's command, and its row, with an output and the examples given.
fn tool(run: Command, row: Op) -> Result<Projection, Problem> {
    tool_with(run, row, Table::new("tool", "0.1.0", Level::L1))
}

fn tool_with(run: Command, row: Op, table: Table) -> Result<Projection, Problem> {
    let root = Command::new("tool")
        .arg(
            Arg::new("json")
                .long("json")
                .global(true)
                .action(ArgAction::SetTrue),
        )
        .subcommand(run.name("run").about("Runs"))
        .subcommand(schema_command());
    table.schema_example("run").op("run", row).project(&root)
}

fn row() -> Op {
    Op::read()
        .report("Report")
        .schema("Report", json!({ "type": "object" }))
}

fn arguments(projection: &Projection) -> Value {
    serde_json::to_value(&projection.operations[0].arguments).expect("arguments serialize")
}

#[test]
fn value_types_come_from_the_action_and_the_parser_and_a_default_is_left_out() {
    let run = Command::new("run")
        .arg(Arg::new("target").required(true).help("What to run"))
        .arg(
            Arg::new("quiet")
                .long("quiet")
                .action(ArgAction::SetTrue)
                .help("Say little"),
        )
        .arg(
            Arg::new("verbose")
                .long("verbose")
                .short('v')
                .action(ArgAction::Count)
                .help("Say more"),
        )
        .arg(
            Arg::new("retries")
                .long("retries")
                .value_parser(value_parser!(u32))
                .default_value("3")
                .help("How often"),
        )
        .arg(
            Arg::new("ratio")
                .long("ratio")
                .value_parser(value_parser!(f64))
                .help("A ratio"),
        )
        .arg(
            Arg::new("out")
                .long("out")
                .value_parser(value_parser!(std::path::PathBuf))
                .help("Where"),
        )
        .arg(
            Arg::new("mode")
                .long("mode")
                .value_parser(["fast", "slow"])
                .default_value("fast")
                .help("How"),
        )
        .arg(
            Arg::new("for_agent")
                .long("for-agent")
                .value_name("WHO")
                .env("TOOL_AGENT")
                .help("For whom"),
        );
    let projection = tool(run, row().example(json!({ "target": "a" }))).expect("a tree");
    assert_eq!(
        arguments(&projection),
        json!([
            {"name": "target", "required": true, "help": "What to run", "cli": {"position": 0}},
            {"name": "quiet", "valueType": "boolean", "help": "Say little"},
            {"name": "verbose", "valueType": "integer", "domain": {"minimum": 0}, "help": "Say more",
                "cli": {"short": "v", "count": true}},
            {"name": "retries", "valueType": "integer", "default": 3,
                "domain": {"minimum": 0, "maximum": 4_294_967_295_u64}, "help": "How often"},
            {"name": "ratio", "valueType": "number", "help": "A ratio"},
            {"name": "out", "valueType": "path", "help": "Where"},
            {"name": "mode", "valueType": "enum", "possibleValues": ["fast", "slow"], "default": "fast", "help": "How"},
            {"name": "forAgent", "help": "For whom", "cli": {"valueName": "WHO", "env": "TOOL_AGENT"}},
        ])
    );
}

#[test]
fn a_parser_the_projection_cannot_read_is_refused_until_the_table_types_it() {
    fn id(text: &str) -> Result<String, String> {
        Ok(text.to_string())
    }
    let run =
        || Command::new("run").arg(Arg::new("who").long("who").value_parser(id).help("Whose"));
    let problem = tool(run(), row().example(json!({}))).expect_err("an unreadable parser");
    assert!(
        matches!(&problem, Problem::UnknownParser { operation, argument, .. } if operation == "run" && argument == "who"),
        "{problem}"
    );
    assert!(
        problem.to_string().contains("ArgRow::value_type"),
        "{problem}"
    );
    let told = row()
        .example(json!({}))
        .argument("who", ArgRow::new().value_type(ValueType::String));
    assert!(tool(run(), told).is_ok(), "the table gives the type");
    let json_arg = Command::new("run").arg(Arg::new("filter").long("filter").help("A filter"));
    let told = row()
        .example(json!({}))
        .argument("filter", ArgRow::new().value_type(ValueType::Json));
    let projection = tool(json_arg, told).expect("text the table reads as JSON");
    assert_eq!(arguments(&projection)[0]["valueType"], json!("json"));
}

#[test]
fn a_flag_that_sets_false_and_an_alias_are_refused_naming_the_operation_and_the_argument() {
    for (arg, shape) in [
        (
            Arg::new("color")
                .long("no-color")
                .action(ArgAction::SetFalse)
                .help("h"),
            "sets `false`",
        ),
        (Arg::new("mode").long("mode").alias("m").help("h"), "alias"),
    ] {
        let problem =
            tool(Command::new("run").arg(arg), row().example(json!({}))).expect_err("refused");
        assert!(
            matches!(&problem, Problem::Unsupported { operation, .. } if operation == "run"),
            "{problem}"
        );
        assert!(problem.to_string().contains(shape), "{problem}");
    }
}

#[test]
fn the_table_and_the_tree_name_the_same_operations() {
    let run = Command::new("run");
    let root = Command::new("tool")
        .subcommand(run.about("Runs"))
        .subcommand(schema_command());
    let none = Table::new("tool", "0.1.0", Level::L1)
        .schema_example("run")
        .project(&root);
    assert!(none.expect_err("no row").to_string().contains("`run`"));
    let extra = Table::new("tool", "0.1.0", Level::L1)
        .schema_example("run")
        .op("run", row().example(json!({})))
        .op("gone", row().example(json!({})))
        .project(&root)
        .expect_err("a row for no command");
    assert!(extra.to_string().contains("gone"), "{extra}");
}

#[test]
fn the_implied_codes_are_left_out_and_a_code_no_registry_row_has_is_refused() {
    let listed = row()
        .example(json!({}))
        .errors(["INPUT_INVALID", "RUN_FAILED"]);
    let problem = tool(Command::new("run"), listed).expect_err("RUN_FAILED has no row");
    assert!(problem.to_string().contains("RUN_FAILED"), "{problem}");
    let registered = Table::new("tool", "0.1.0", Level::L1).errors([atip::CodeInfo::of(
        "RUN_FAILED",
        atip::Condition::Failed,
        "The run failed",
        "Read the report",
        &[],
    )]);
    let listed = row()
        .example(json!({}))
        .errors(["INPUT_INVALID", "RUN_FAILED"]);
    let projection = tool_with(Command::new("run"), listed, registered).expect("registered");
    assert_eq!(projection.operations[0].errors, ["RUN_FAILED"]);
}

#[test]
fn clap_relations_become_constraints_and_an_example_that_breaks_one_is_refused() {
    let run = || {
        Command::new("run")
            .arg(
                Arg::new("a")
                    .long("a")
                    .action(ArgAction::SetTrue)
                    .conflicts_with("b")
                    .help("a"),
            )
            .arg(Arg::new("b").long("b").action(ArgAction::SetTrue).help("b"))
            .arg(Arg::new("mode").long("mode").help("m"))
            .arg(Arg::new("delay").long("delay").help("d"))
    };
    let requires =
        Constraint::requires("mode", vec![json!("slow")], ["delay"]).help("slow needs a delay");
    let ok = row()
        .constraint(requires.clone())
        .example(json!({ "a": true }))
        .example(json!({ "mode": "slow", "delay": "1s" }));
    let projection = tool(run(), ok).expect("examples that hold");
    assert_eq!(
        serde_json::to_value(&projection.operations[0].constraints).expect("JSON"),
        json!([
            {"rule": "atMostOne", "names": ["a", "b"]},
            {"rule": "requires", "if": {"name": "mode", "in": ["slow"]}, "require": ["delay"], "help": "slow needs a delay"},
        ])
    );
    for example in [
        json!({ "a": true, "b": true }),
        json!({ "mode": "slow" }),
        json!({ "nope": 1 }),
    ] {
        let problem = tool(run(), row().constraint(requires.clone()).example(example))
            .expect_err("breaks the rules");
        assert!(matches!(problem, Problem::Table { .. }), "{problem}");
    }
    let twice = row()
        .constraint(Constraint::at_most_one(["b", "a"]))
        .example(json!({}));
    let problem = tool(run(), twice).expect_err("stated twice");
    assert!(problem.to_string().contains("stated twice"), "{problem}");
}

#[test]
fn a_shared_argument_is_defined_once_and_an_operation_whose_own_differs_defines_it_in_full() {
    let team = |required: bool| {
        Arg::new("team")
            .long("team")
            .required(required)
            .help("The team")
    };
    let root = Command::new("tool")
        .subcommand(Command::new("one").about("One").arg(team(true)))
        .subcommand(Command::new("two").about("Two").arg(team(true)))
        .subcommand(Command::new("three").about("Three").arg(team(false)))
        .subcommand(schema_command());
    let op = || row().example(json!({ "team": "core" }));
    let projection = Table::new("tool", "0.1.0", Level::L1)
        .share("team")
        .schema_example("one")
        .op("one", op())
        .op("two", op())
        .op("three", op())
        .project(&root)
        .expect("a tree");
    assert_eq!(
        serde_json::to_value(&projection.tree.arguments).expect("JSON"),
        json!([{"name": "team", "required": true, "help": "The team"}])
    );
    let shown = |id: &str| {
        let doc = projection
            .operations
            .iter()
            .find(|doc| doc.operation == id)
            .expect("an operation");
        serde_json::to_value(&doc.arguments).expect("JSON")
    };
    assert_eq!(shown("one"), json!(["team"]));
    assert_eq!(shown("two"), json!(["team"]));
    assert_eq!(
        shown("three"),
        json!([{"name": "team", "help": "The team"}])
    );
}

#[test]
fn a_reserved_argument_is_named_when_it_has_the_fixed_shape_and_no_help_and_defined_when_it_says_more()
 {
    let run = |limit: Arg| {
        Command::new("run")
            .arg(limit)
            .arg(Arg::new("all").long("all").action(ArgAction::SetTrue))
    };
    let bare = Arg::new("limit")
        .long("limit")
        .value_parser(value_parser!(u64).range(1..));
    let projection = tool(run(bare), row().example(json!({}))).expect("a tree");
    assert_eq!(arguments(&projection), json!(["limit", "all"]));
    let helped = Arg::new("limit")
        .long("limit")
        .value_parser(value_parser!(u64).range(1..))
        .help("A page");
    let projection = tool(run(helped), row().example(json!({}))).expect("a tree");
    assert_eq!(
        arguments(&projection),
        json!([{"name": "limit", "valueType": "integer", "domain": {"minimum": 1}, "help": "A page"}, "all"]),
        "help is more than the reserved definition says"
    );
    let more = Arg::new("limit")
        .long("limit")
        .value_parser(value_parser!(u64).range(1..))
        .default_value("20")
        .help("A page");
    let projection = tool(run(more), row().example(json!({}))).expect("a tree");
    assert_eq!(
        arguments(&projection),
        json!([{"name": "limit", "valueType": "integer", "default": 20, "domain": {"minimum": 1}, "help": "A page"}, "all"])
    );
    let wrong = Arg::new("limit").long("limit").help("A page");
    let problem = tool(run(wrong), row().example(json!({}))).expect_err("limit is an integer");
    assert!(
        problem.to_string().contains("reserved argument"),
        "{problem}"
    );
}

#[test]
fn operands_take_their_positions_in_order_and_the_last_may_take_several_words() {
    let run = Command::new("run")
        .arg(Arg::new("source").required(true).help("From"))
        .arg(Arg::new("target").num_args(1..).help("To"));
    let projection = tool(run, row().example(json!({ "source": "a" }))).expect("a tree");
    assert_eq!(
        arguments(&projection),
        json!([
            {"name": "source", "required": true, "help": "From", "cli": {"position": 0}},
            {"name": "target", "repeatable": true, "help": "To", "cli": {"position": 1, "variadic": true}},
        ])
    );
    let pair = Command::new("run").arg(Arg::new("pair").num_args(2).help("Two words"));
    let problem = tool(pair, row().example(json!({}))).expect_err("a fixed number of words");
    assert!(
        problem.to_string().contains("one word, or one or more"),
        "{problem}"
    );
}

#[test]
fn the_first_line_of_help_names_schema_and_at_l2_the_guide() {
    assert!(help_line("tool", Level::L1).contains("tool schema --json"));
    assert!(!help_line("tool", Level::L1).contains("skills"));
    assert!(help_line("tool", Level::L2).contains("tool skills list"));
    assert!(help_line("tool", Level::L2).contains("tool skills get"));
    let root = point_help_at_schema(
        Command::new("tool")
            .about("Does things")
            .subcommand(Command::new("run").about("Runs")),
        "tool",
        Level::L1,
    );
    for cmd in [Some(&root), root.find_subcommand("run")]
        .into_iter()
        .flatten()
    {
        let help = cmd.clone().render_help().to_string();
        assert_eq!(
            help.lines().next(),
            Some(help_line("tool", Level::L1).as_str()),
            "{help}"
        );
    }
}

/// `prompts get`: an operation on one item whose `id` is an operand clap does not require (`approaches/rust.md` 4), and the row of
/// the table that says whether the tool wants it required.
fn prompts_get(row: Op) -> Result<Projection, Problem> {
    let root = Command::new("tool")
        .arg(
            Arg::new("json")
                .long("json")
                .global(true)
                .action(ArgAction::SetTrue),
        )
        .subcommand(
            Command::new("prompts").about("Prompts").subcommand(
                Command::new("get")
                    .about("Show a prompt")
                    .arg(Arg::new("id").help("Which prompt")),
            ),
        )
        .subcommand(schema_command());
    Table::new("tool", "0.1.0", Level::L1)
        .schema_example("prompts.get")
        .collection("prompts", Collection::new().item("Bundle"))
        .op("prompts.get", row)
        .project(&root)
}

fn bundle_row() -> Op {
    Op::read()
        .report("Bundle")
        .schema("Bundle", json!({ "type": "object" }))
        .example(json!({ "id": "reviewer@1.0" }))
}

#[test]
fn the_id_of_an_operation_on_an_item_is_required_though_neither_clap_nor_the_table_says_so() {
    let projection = prompts_get(bundle_row()).expect("the projection");
    let id = projection
        .operations
        .iter()
        .find(|operation| operation.operation == "prompts.get")
        .and_then(|operation| {
            serde_json::to_value(&operation.arguments)
                .expect("arguments serialize")
                .as_array()
                .and_then(|arguments| arguments.iter().find(|a| a["name"] == "id").cloned())
        })
        .expect("the id argument");
    assert_eq!(id["required"], true, "{id}");
    // the registry rows are the tool's to add: the catalog rules on the operations are what the issue is about
    let rules: Vec<String> = catalog_problems(&projection.catalog)
        .into_iter()
        .filter(|problem| problem.starts_with("cat."))
        .collect();
    assert!(rules.is_empty(), "{rules:?}");
}

#[test]
fn a_table_row_cannot_make_the_id_of_an_operation_on_an_item_optional() {
    let row = bundle_row().argument("id", ArgRow::new().required(false));
    let problem = prompts_get(row).expect_err("a refusal");
    assert!(matches!(problem, Problem::Table { .. }), "{problem}");
    let words = problem.to_string();
    assert!(
        words.contains("`prompts.get`") && words.contains("`id`"),
        "{words}"
    );
    assert!(words.contains("ATIP-0018 1.5"), "{words}");
}

#[test]
fn a_root_operation_named_atip_is_refused_since_its_components_would_be_the_contract_s() {
    let root = Command::new("tool")
        .subcommand(Command::new("atip").about("Runs"))
        .subcommand(schema_command());
    let problem = Table::new("tool", "0.1.0", Level::L1)
        .schema_example("atip")
        .op("atip", row())
        .project(&root)
        .expect_err("a refusal");
    assert!(
        matches!(&problem, Problem::Unsupported { operation, .. } if operation == "atip"),
        "{problem}"
    );
    assert!(
        problem.to_string().contains("ATIP-0052 1.1 item 5"),
        "{problem}"
    );
}

#[test]
fn groups_name_collections_of_the_tool_and_a_guide_is_one_that_skills_list_lists() {
    let projected = |table: Table, collection: Collection| {
        let root = Command::new("tool")
            .subcommand(
                Command::new("prompts").about("Prompts").subcommand(
                    Command::new("get")
                        .about("Show a prompt")
                        .arg(Arg::new("id").help("Which prompt")),
                ),
            )
            .subcommand(schema_command());
        table
            .schema_example("prompts.get")
            .collection("prompts", collection)
            .op("prompts.get", bundle_row())
            .project(&root)
    };
    let table = || Table::new("tool", "0.1.0", Level::L1);
    let bundle = || Collection::new().item("Bundle");

    let grouped =
        projected(table().group("text", "Text", ["prompts"]), bundle()).expect("the projection");
    assert_eq!(
        grouped.catalog.tree["groups"],
        json!([{"group": "text", "summary": "Text", "collections": ["prompts"]}])
    );
    for (refused, collection, word) in [
        (
            table().group("text", "Text", ["nosuch"]),
            bundle(),
            "`nosuch`",
        ),
        (
            table()
                .group("text", "Text", ["prompts"])
                .group("more", "More", ["prompts"]),
            bundle(),
            "`prompts`",
        ),
        // a tool without `skills.list` lists no guide
        (table(), bundle().guides(["writing"]), "`writing`"),
    ] {
        let problem = projected(refused, collection).expect_err("a refusal");
        assert!(problem.to_string().contains(word), "{problem}");
    }
}
