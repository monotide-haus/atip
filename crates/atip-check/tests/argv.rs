//! Malformed command lines of `atip` as a caller sees them (ATIP-0033 2.4 and 2.5): code, reason, `field` and exit
//! status.

#[expect(dead_code, reason = "this test uses a part of the shared helpers")]
mod support;

use serde_json::{Value, json};

use support::{atip_in, scratch};

/// The answer of `atip` to `args` and its exit status.
fn answer(args: &[&str]) -> (Value, Option<i32>) {
    let dir = scratch();
    let output = atip_in(dir.path(), dir.path(), args, None);
    (output.envelope(), output.code)
}

/// Asserts that `args` are refused with exit 2 and `code`, `reason` and `field` (`None`: the member is absent).
fn refused(args: &[&str], code: &str, reason: Option<&str>, field: Option<&str>) -> Value {
    let (envelope, exit) = answer(args);
    let error = envelope["error"].clone();
    assert_eq!(
        (
            exit,
            error["code"].as_str(),
            error["reason"].as_str(),
            error["field"].as_str()
        ),
        (Some(2), Some(code), reason, field),
        "{args:?}: {envelope}"
    );
    error
}

#[test]
fn one_fault_has_the_reason_and_field_of_its_case() {
    for args in [
        &["check", "--level", "--json"][..],
        &["schema", "--input", "--json"],
        &["schema", "skills", "get", "--json"],
        &["skills", "get", "a", "b", "--json"],
        &["check", "--deep=true", "--json"],
        &["check", "--json=true", "--json"],
        &["check", "--level", "L0", "--level", "L1", "--json"],
        &["check", "--json", "--", "--level", "L0"],
        &["check", "--=x", "--json"],
        &["check", "--Bin", "a", "--json"],
        &["check", "-xyz", "--json"],
        &["check", "-h=1", "--json"],
    ] {
        refused(args, "INPUT_INVALID", Some("SYNTAX"), Some(""));
    }
}

#[test]
fn an_undeclared_option_is_named_and_lists_the_declared_arguments() {
    for (args, field) in [
        (&["check", "--bogus-xyz", "--json"][..], "/bogusXyz"),
        (&["check", "--leve", "L0", "--json"], "/leve"),
        (&["check", "-x", "--json"], "/x"),
        (&["skills", "get", "--id", "x", "--json"], "/id"),
    ] {
        let error = refused(args, "INPUT_INVALID", Some("UNKNOWN_ARGUMENT"), Some(field));
        let operation = if args[0] == "check" {
            json!([
                "bin",
                "fixture",
                "level",
                "binding",
                "deep",
                "static",
                "spec",
                "check",
                "toolOperation",
                "shard",
                "jobs",
                "quiet"
            ])
        } else {
            json!(["id", "full"])
        };
        assert_eq!(error["expected"], operation, "{args:?}");
    }
}

#[test]
fn a_switch_given_twice_means_what_it_means_once() {
    let once = ["schema", "check", "--schemas", "--json"];
    let twice = [
        "schema",
        "check",
        "--schemas",
        "--schemas",
        "--json",
        "--json",
    ];
    let (expected, exit) = answer(&once);
    assert_eq!(exit, Some(0), "{expected}");
    assert_eq!(answer(&twice), (expected, Some(0)));
    let missing = refused(
        &["check", "--deep", "--deep", "--json"],
        "INPUT_INVALID",
        Some("MISSING_ARGUMENT"),
        Some("/fixture"),
    );
    assert_eq!(missing["refused"], true);
}

#[test]
fn an_option_after_the_double_dash_is_an_operand_where_a_position_is_left() {
    refused(
        &["skills", "get", "--json", "--", "--full"],
        "SKILL_NOT_FOUND",
        None,
        Some("/id"),
    );
}

#[test]
fn of_several_faults_the_first_in_order_is_the_answer() {
    refused(&["--bogus", "--json"], "OPERATION_REQUIRED", None, None);
    for args in [
        &["check", "--bogus", "--json"][..],
        &["skills", "get", "--bogus", "a b", "--json"],
        &["check", "--bogus", "--level", "--json"],
        &["check", "--input=./missing-xyz.json", "--bogus", "--json"],
    ] {
        refused(
            args,
            "INPUT_INVALID",
            Some("UNKNOWN_ARGUMENT"),
            Some("/bogus"),
        );
    }
    refused(
        &["check", "--input={nope", "--level", "--json"],
        "INPUT_INVALID",
        Some("SYNTAX"),
        Some(""),
    );
    // the source of --input before a value, and a value that is wrong beside a source that can be read
    for (args, reason, field) in [
        (
            &[
                "check",
                "--level",
                "L9",
                "--input=./missing-xyz.json",
                "--json",
            ][..],
            "UNREADABLE",
            "",
        ),
        (
            &["check", "--input", "{nope", "--level", "L9", "--json"],
            "NOT_JSON",
            "",
        ),
        (
            &["check", "--input={}", "--level", "L9", "--json"],
            "INVALID_VALUE",
            "/level",
        ),
    ] {
        refused(args, "INPUT_INVALID", Some(reason), Some(field));
    }
}

#[test]
fn both_forms_of_a_rendered_step_are_answered_alike() {
    for (flags, input) in [
        (
            ["skills", "get", "checker", "--json"].as_slice(),
            ["skills", "get", r#"--input={"id":"checker"}"#, "--json"].as_slice(),
        ),
        (
            &["schema", "check", "--json"],
            &["schema", r#"--input={"operation":"check"}"#, "--json"],
        ),
    ] {
        let (expected, exit) = answer(flags);
        assert_eq!(exit, Some(0), "{expected}");
        assert_eq!(answer(input), (expected, Some(0)), "{input:?}");
    }
}
