//! The request processing of the CLI binding (ATIP-0034 3.2) driven end to end: a clap command, the catalog arguments
//! of its operation, `atip::input::read` over what clap parsed, and the steps the answer renders back to argv (ATIP-0034 Table T9)
//! read again by the same command.

use atip::catalog::{Catalog, derive_input};
use atip::doc::{Argument, Cli, Constraint, InputDoc, ValueType};
use atip::input::{self, Process, Received, Request, Spec};
use atip::{cursor, help, plan};
use clap::{Arg, ArgAction, Command};
use serde_json::{Map, Value, json};

fn argument(name: &str, value_type: ValueType) -> Argument {
    let mut argument = Argument::new(name, "help");
    argument.value_type = value_type;
    argument
}

/// The full argument set of `acme members list`: the `team` context argument, a repeatable `tag` comma list, and the
/// reserved `limit`, `cursor`, `commit`, `planDigest` and `fields`.
fn arguments() -> Vec<Argument> {
    let mut team = argument("team", ValueType::String);
    team.required = true;
    team.cli = Some(Cli {
        short: Some('t'),
        ..Cli::default()
    });
    let mut tag = argument("tag", ValueType::String);
    tag.repeatable = true;
    tag.domain = Some(json!({"pattern": "^[a-z][a-z0-9-]*$"}));
    tag.cli = Some(Cli {
        comma_list: true,
        ..Cli::default()
    });
    let mut set = vec![team, tag];
    for name in ["limit", "cursor", "commit", "planDigest", "fields"] {
        set.push(input::reserved(name).expect("a reserved argument"));
    }
    set
}

fn command() -> Command {
    Command::new("acme").subcommand(
        Command::new("members").subcommand(
            Command::new("list")
                .arg(Arg::new("team").long("team").short('t'))
                .arg(Arg::new("tag").long("tag").action(ArgAction::Append))
                .arg(Arg::new("limit").long("limit"))
                .arg(Arg::new("cursor").long("cursor"))
                .arg(Arg::new("commit").long("commit").action(ArgAction::SetTrue))
                .arg(Arg::new("plan-digest").long("plan-digest"))
                .arg(Arg::new("fields").long("fields").action(ArgAction::Append))
                .arg(Arg::new("input").long("input").action(ArgAction::Append))
                .arg(Arg::new("json").long("json").action(ArgAction::SetTrue)),
        ),
    )
}

/// The operation's argument set and constraints, which a [`Spec`] borrows.
struct Fixture {
    arguments: Vec<Argument>,
    constraints: Vec<Constraint>,
    catalog: Catalog,
}

impl Fixture {
    fn new(constraints: Vec<Constraint>) -> Fixture {
        Fixture {
            arguments: arguments(),
            constraints,
            catalog: Catalog::default(),
        }
    }

    fn spec(&self) -> Spec<'_> {
        Spec {
            operation: "members.list",
            arguments: &self.arguments,
            constraints: &self.constraints,
            input: InputDoc {
                max_bytes: 4096,
                batch: false,
                max_items: None,
            },
            errors: &[],
            catalog: &self.catalog,
        }
    }
}

fn read(spec: &Spec<'_>, argv: &[String]) -> Result<Request, atip::Error> {
    let mut root = command();
    root.build();
    let matches = root
        .clone()
        .try_get_matches_from(std::iter::once("acme".to_string()).chain(argv.iter().cloned()))
        .expect("argv parses");
    let leaf = help::leaf(&root, &matches);
    assert_eq!(id_of(&leaf.words), spec.operation);
    match input::read(spec, leaf.command, leaf.matches, &Process)? {
        Received::One(request) => Ok(request),
        Received::Batch(_) => panic!("one document"),
    }
}

fn id_of(words: &[String]) -> String {
    atip::id::join(
        words.first().map(String::as_str),
        words.get(1).map_or("", String::as_str),
    )
}

fn words(argv: &[&str]) -> Vec<String> {
    ["members", "list"]
        .iter()
        .chain(argv)
        .map(|word| (*word).to_string())
        .collect()
}

fn object(value: Value) -> Map<String, Value> {
    value.as_object().cloned().expect("an object")
}

#[test]
fn the_flag_form_and_the_input_form_give_the_same_document_and_the_input_schema_accepts_it() {
    let fixture = Fixture::new(Vec::new());
    let spec = fixture.spec();
    let flags = read(
        &spec,
        &words(&[
            "-t",
            "core",
            "--tag",
            "a,b",
            "--limit",
            "2",
            "--fields=id,profile.name",
        ]),
    )
    .expect("flags");
    let document = read(
        &spec,
        &words(&[
            "--input",
            r#"{"team":"core","tag":["a","b"]}"#,
            "--limit=2",
            "--fields=id,profile.name",
        ]),
    )
    .expect("input");
    let expected = object(
        json!({"team": "core", "tag": ["a", "b"], "limit": 2, "fields": ["id", "profile.name"]}),
    );
    assert_eq!(flags.arguments, expected);
    assert_eq!(document.arguments, expected);
    // The document is one the derived `Input` schema accepts: the validator and the processing agree.
    let values: Vec<Value> = spec
        .arguments
        .iter()
        .map(|argument| serde_json::to_value(argument).expect("JSON"))
        .collect();
    let validator = atip::schema::compile(&derive_input(&values, None)).expect("Input compiles");
    let value = Value::Object(flags.arguments);
    assert_eq!(
        atip::schema::problems_of(&validator, &value),
        Vec::<String>::new()
    );
    assert!(!validator.is_valid(&json!({"team": "core", "bogus": true})));
}

#[test]
fn a_control_argument_inside_input_is_refused_by_its_key() {
    let fixture = Fixture::new(Vec::new());
    let spec = fixture.spec();
    let error =
        read(&spec, &words(&["--input", r#"{"team":"core","limit":2}"#])).expect_err("control key");
    assert_eq!(
        (
            error.code(),
            error.reason_name(),
            error.field_pointer(),
            error.refused()
        ),
        (
            "INPUT_INVALID",
            Some("CONTROL_IN_DOCUMENT"),
            Some("/limit"),
            true
        )
    );
    let value = serde_json::to_value(&error).expect("JSON");
    assert_eq!(
        atip::schema::problems(atip::schema::Shape::Error, &value),
        Vec::<String>::new()
    );
}

#[test]
fn the_next_page_step_rendered_to_argv_is_read_back_as_the_same_request() {
    let fixture = Fixture::new(Vec::new());
    let spec = fixture.spec();
    let first = read(
        &spec,
        &words(&["-t", "core", "--tag", "a,b", "--limit", "2"]),
    )
    .expect("first page");
    let issued = cursor::issue(
        "members.list",
        &first.arguments,
        &Map::new(),
        None,
        "member:2",
    )
    .expect("cursor");
    let step = cursor::next_page("members.list", &first.carried(), &issued);
    let mut argv = step.to_argv();
    assert_eq!(argv.pop().as_deref(), Some("--json"));
    let second = read(&spec, &argv).expect("the step runs as it stands");
    assert_eq!(second.arguments["cursor"], json!(issued));
    assert_eq!(
        cursor::resume(
            &issued,
            "members.list",
            &second.arguments,
            &Map::new(),
            None
        ),
        Ok("member:2".to_string()),
        "the cursor binds the same arguments the step carried"
    );
    // Another team under the same cursor is refused.
    let other = read(
        &spec,
        &words(&["-t", "ops", "--tag", "a,b", "--cursor", &issued]),
    )
    .expect("reads");
    let error = cursor::resume(&issued, "members.list", &other.arguments, &Map::new(), None)
        .expect_err("other team");
    assert_eq!(
        (error.code(), error.reason_name(), error.field_pointer()),
        ("CURSOR_INVALID", Some("ARGUMENTS_CHANGED"), Some("/cursor"))
    );
}

#[test]
fn the_commit_step_rendered_to_argv_commits_exactly_the_previewed_plan() {
    let fixture = Fixture::new(plan::commit_constraints().to_vec());
    let spec = fixture.spec();
    let preview = read(&spec, &words(&["-t", "core"])).expect("preview");
    assert_eq!(plan::mode(&preview.arguments), Ok(plan::Mode::Preview));
    let digest =
        plan::digest_of(&json!({"effects": [], "inputs": {"arguments": preview.carried()}}))
            .expect("digest");
    let step = plan::commit_step("members.list", &preview.carried(), &digest);
    let mut argv = step.to_argv();
    argv.pop();
    let commit = read(&spec, &argv).expect("the commit step runs as it stands");
    assert_eq!(
        plan::mode(&commit.arguments),
        Ok(plan::Mode::Commit(digest.to_string()))
    );
    // `commit` without the digest is refused by the constraints the operation declares.
    let error = read(&spec, &words(&["-t", "core", "--commit"])).expect_err("unpaired");
    assert_eq!(
        (error.code(), error.reason_name(), error.field_pointer()),
        ("INPUT_INVALID", Some("CONSTRAINT"), Some("/planDigest"))
    );
}
