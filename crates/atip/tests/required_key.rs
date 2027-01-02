//! An operation that requires `idempotencyKey` and lists `IDEMPOTENCY_KEY_REQUIRED` refuses a request without the key with
//! that code (ATIP-0043 1 step 10, ATIP-0002 4.2), beside other problems of the input document too. Scenarios
//! idempotency.required-key.01 to .07, .09 and .10; the package's are in `packages/atip/test/required-key.test.ts`.

use atip::catalog::{Catalog, derive_input};
use atip::doc::{Argument, InputDoc, ValueType};
use atip::error::{CodeInfo, Error};
use atip::input::{self, Process, Spec};
use atip::outcome::failure_status;
use atip::{Binding, Condition, help};
use clap::{Arg, ArgAction, Command};
use serde_json::{Map, Value, json};

const SENTINEL: &str = "s3cr3t-Zq9!Xk";

const REGISTRY: &[CodeInfo] = &[
    CodeInfo::of(
        "IDEMPOTENCY_KEY_REQUIRED",
        Condition::Required,
        "A charge is made only under a key",
        "Make a new key and send it with the charge",
        &[],
    ),
    CodeInfo::core("INPUT_INVALID", "m", "f", input::INPUT_INVALID_REASONS),
];

/// The arguments of `charge`: a required `amount`, the required key and an optional `note`.
fn arguments() -> Vec<Argument> {
    let mut amount = Argument::new("amount", "Cents");
    amount.value_type = ValueType::Integer;
    amount.required = true;
    let mut key = input::reserved("idempotencyKey").expect("a reserved argument");
    key.required = true;
    vec![amount, key, Argument::new("note", "A line on the receipt")]
}

/// The catalog of `charge`, whose `errors` are `errors`.
fn catalog(errors: &[&str]) -> Catalog {
    let mut catalog = Catalog::new("till", "1.0.0");
    let entry = json!({"operation": "charge", "summary": "Charge a card", "effect": "write"});
    catalog.insert(
        json!({"kind": "tree", "binding": "cli", "level": "L1", "surface": "v1", "operations": [entry]}),
    );
    catalog.insert(
        json!({"kind": "operation", "operation": "charge", "summary": "Charge a card", "effect": "write",
        "idempotency": "replay-safe", "arguments": arguments(), "errors": errors, "outputs": [],
        "input": {"maxBytes": 4096, "batch": true, "maxItems": 5}}),
    );
    let listed: Vec<Value> = arguments().iter().map(|argument| json!(argument)).collect();
    catalog.insert(
        json!({"kind": "schemas", "operation": "charge", "schemas": {"Input": derive_input(&listed, None)}}),
    );
    catalog
}

fn spec<'a>(arguments: &'a [Argument], catalog: &'a Catalog) -> Spec<'a> {
    Spec {
        operation: "charge",
        arguments,
        constraints: &[],
        input: InputDoc {
            max_bytes: 4096,
            batch: true,
            max_items: Some(5),
        },
        errors: REGISTRY,
        catalog,
    }
}

fn object(value: Value) -> Map<String, Value> {
    value.as_object().cloned().expect("an object")
}

/// The refusal of `document` where the operation lists `errors`.
fn refused(errors: &[&str], document: Value) -> Error {
    let (arguments, catalog) = (arguments(), catalog(errors));
    input::document(&spec(&arguments, &catalog), &object(document)).expect_err("refused")
}

const LISTED: &[&str] = &["IDEMPOTENCY_KEY_REQUIRED"];

#[test]
fn idempotency_required_key_01_a_request_without_the_key_has_the_tools_code() {
    let error = refused(LISTED, json!({"amount": 5}));
    assert_eq!(
        serde_json::to_value(&error).expect("JSON"),
        json!({"code": "IDEMPOTENCY_KEY_REQUIRED", "message": "idempotencyKey is required", "retryable": false,
            "refused": true, "field": "/idempotencyKey", "hint": {"text": "give the idempotencyKey"}})
    );
    assert_eq!((failure_status(&error), error.outcome().exit()), (400, 2));
}

#[test]
fn idempotency_required_key_02_an_operation_that_does_not_list_the_code_answers_as_before() {
    let error = refused(&[], json!({"amount": 5}));
    assert_eq!(
        (error.code(), error.reason_name(), error.field_pointer()),
        (
            "INPUT_INVALID",
            Some("MISSING_ARGUMENT"),
            Some("/idempotencyKey")
        )
    );
    assert_eq!(
        error.expected_values(),
        ["amount", "idempotencyKey", "note"]
    );
    assert_eq!(
        error.hint_value().and_then(|hint| hint.text.as_deref()),
        Some("give the idempotencyKey")
    );
    assert_eq!(failure_status(&error), 422);
}

#[test]
fn idempotency_required_key_03_a_request_with_the_key_is_admitted() {
    let (arguments, catalog) = (arguments(), catalog(LISTED));
    let document = object(json!({"amount": 5, "idempotencyKey": "k-1"}));
    let request = input::document(&spec(&arguments, &catalog), &document).expect("admitted");
    assert_eq!(request.arguments, document);
}

#[test]
fn idempotency_required_key_04_behind_another_problem_the_first_gives_the_code() {
    let error = refused(LISTED, json!({}));
    assert_eq!(
        serde_json::to_value(&error).expect("JSON"),
        json!({"code": "INPUT_INVALID", "reason": "MISSING_ARGUMENT", "message": "the request has 2 problems",
            "retryable": false, "refused": true, "field": "/amount",
            "expected": ["amount", "idempotencyKey", "note"],
            "details": [
                {"code": "INPUT_INVALID", "reason": "MISSING_ARGUMENT", "message": "amount is required", "field": "/amount"},
                {"code": "IDEMPOTENCY_KEY_REQUIRED", "message": "idempotencyKey is required", "field": "/idempotencyKey"}]})
    );
    assert_eq!(failure_status(&error), 422);
}

#[test]
fn idempotency_required_key_05_ahead_of_other_problems_the_key_gives_the_code() {
    let error = refused(LISTED, json!({"amount": SENTINEL, "nope": SENTINEL}));
    assert_eq!(
        (error.code(), error.reason_name(), error.field_pointer()),
        ("IDEMPOTENCY_KEY_REQUIRED", None, Some("/idempotencyKey"))
    );
    assert!(error.refused() && !error.retryable());
    assert_eq!(failure_status(&error), 400);
    let items: Vec<_> = error
        .detail_errors()
        .iter()
        .map(|item| (item.code(), item.reason_name(), item.field_pointer()))
        .collect();
    assert_eq!(
        items,
        [
            ("IDEMPOTENCY_KEY_REQUIRED", None, Some("/idempotencyKey")),
            ("INPUT_INVALID", Some("UNKNOWN_ARGUMENT"), Some("/nope")),
            ("INPUT_INVALID", Some("INVALID_VALUE"), Some("/amount")),
        ]
    );
    assert_eq!(
        error.detail_errors()[1].expected_values(),
        ["amount", "idempotencyKey", "note"],
        "the refusal lists no arguments, so the item does"
    );
    let text = serde_json::to_string(&error).expect("JSON");
    assert!(!text.contains(SENTINEL), "{text}");
}

#[test]
fn idempotency_required_key_06_an_item_of_a_batch_is_refused_at_its_index() {
    let mut root = Command::new("till").subcommand(
        Command::new("charge")
            .arg(Arg::new("amount").long("amount"))
            .arg(Arg::new("idempotency-key").long("idempotency-key"))
            .arg(Arg::new("note").long("note"))
            .arg(Arg::new("input").long("input").action(ArgAction::Append)),
    );
    root.build();
    let matches = root
        .clone()
        .try_get_matches_from([
            "till",
            "charge",
            r#"--input=[{"amount":1,"idempotencyKey":"k-1"},{"amount":2}]"#,
        ])
        .expect("argv parses");
    let leaf = help::leaf(&root, &matches);
    let (arguments, catalog) = (arguments(), catalog(LISTED));
    let error = input::read(
        &spec(&arguments, &catalog),
        leaf.command,
        leaf.matches,
        &Process,
    )
    .expect_err("refused");
    assert_eq!(
        (error.code(), error.field_pointer(), error.outcome().exit()),
        ("IDEMPOTENCY_KEY_REQUIRED", Some("/1/idempotencyKey"), 2)
    );
}

#[test]
fn idempotency_required_key_07_schema_its_input_and_the_openapi_header_say_the_key_is_required() {
    let catalog = catalog(LISTED);
    for binding in [Binding::Cli, Binding::Http, Binding::Mcp] {
        let served = catalog.project(binding, false);
        let answer = |arguments: Value| {
            served
                .schema_answer(&object(arguments))
                .expect("an operation of the tool")
        };
        let document = answer(json!({"operation": "charge"}));
        let key = document["arguments"]
            .as_array()
            .and_then(|all| {
                all.iter()
                    .find(|argument| argument["name"] == "idempotencyKey")
            })
            .expect("the key is declared");
        assert_eq!(key["required"], true, "{binding:?}");
        assert_eq!(document["errors"], json!(LISTED), "{binding:?}");
        let schemas = answer(json!({"operation": "charge", "schemas": true}));
        assert_eq!(
            schemas["schemas"]["Input"]["required"],
            json!(["amount", "idempotencyKey"]),
            "{binding:?}"
        );
    }
    let post = &catalog.project(Binding::Http, false).openapi()["paths"]["/v1/charge"]["post"];
    assert_eq!(post["parameters"][0]["name"], "Idempotency-Key");
    assert_eq!(post["parameters"][0]["required"], true);
    assert!(post["responses"]["400"].is_object());
}

/// The crate has no projection that gives the key: the tool's server leaves the argument out itself
/// (`Catalog::mcp_fills_keys` declares only). This is what the crate does with the arguments such a server passes.
#[test]
fn idempotency_required_key_09_arguments_without_the_key_ask_for_none_though_the_code_is_listed() {
    let (mut arguments, catalog) = (arguments(), catalog(LISTED));
    arguments.retain(|argument| argument.name != "idempotencyKey");
    let document = object(json!({"amount": 5}));
    let request = input::document(&spec(&arguments, &catalog), &document).expect("admitted");
    assert_eq!(request.arguments, document);
}

#[test]
fn idempotency_required_key_10_an_mcp_server_that_does_not_give_the_key_answers_the_code() {
    let (arguments, catalog) = (arguments(), catalog(LISTED));
    let served = catalog.project(Binding::Mcp, false);
    let error = input::document(&spec(&arguments, &served), &object(json!({"amount": 5})))
        .expect_err("refused");
    assert_eq!(
        (error.code(), error.field_pointer()),
        ("IDEMPOTENCY_KEY_REQUIRED", Some("/idempotencyKey"))
    );
}
