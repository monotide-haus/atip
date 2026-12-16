//! A run of `atip check` as a caller sees it: the interface mode and its report, the level taken from the tool's tree,
//! and the refusals of a binary or a fixture that cannot be used.

#[expect(dead_code, reason = "this test uses a part of the shared helpers")]
mod support;

use serde_json::json;

use support::{atip_in, fixture, scratch, seeded_fake};

fn check(dir: &std::path::Path, args: &[&str]) -> support::Output {
    let tmp = dir.join("tmp");
    std::fs::create_dir_all(&tmp).expect("tmp");
    atip_in(dir, &tmp, args, None)
}

#[test]
fn the_interface_mode_judges_its_checks_and_names_the_deep_ones() {
    let dir = scratch();
    let bin = seeded_fake(dir.path(), &[]);
    let bin = bin.to_str().expect("a UTF-8 path");
    let fixture = fixture();
    let output = check(
        dir.path(),
        &[
            "check",
            "--bin",
            bin,
            "--fixture",
            fixture.to_str().expect("a UTF-8 path"),
            "--json",
        ],
    );
    assert_eq!(output.code, Some(0), "{}", output.stdout);
    let envelope = output.envelope();
    let data = &envelope["data"];
    assert_eq!(data["mode"], "interface");
    assert_eq!(data["level"], "L2", "the level comes from the tool's tree");
    assert_eq!(data["binding"], "cli");
    assert!(data["deepChecks"]
        .as_array()
        .is_some_and(|checks| checks.contains(&json!("L1.catalog"))));
    assert_eq!(envelope["meta"]["operation"], "check");
    let text = check(
        dir.path(),
        &[
            "check",
            "--bin",
            bin,
            "--fixture",
            fixture.to_str().expect("a UTF-8 path"),
            "--level",
            "L1",
        ],
    );
    assert_eq!(text.code, Some(0));
    assert!(
        text.stdout
            .trim_end()
            .ends_with("0 MUST failed, 0 MUST unprovided, 0 not applicable, 0 SHOULD advisories")
            && text
                .stdout
                .contains("ATIP 2.0 CLI L1 interface checks passed"),
        "{}",
        text.stdout
    );
}

#[test]
fn a_failed_level_exits_1_with_the_report() {
    let dir = scratch();
    let bin = seeded_fake(dir.path(), &["nullHint"]);
    let output = check(
        dir.path(),
        &[
            "check",
            "--bin",
            bin.to_str().expect("a UTF-8 path"),
            "--fixture",
            fixture().to_str().expect("a UTF-8 path"),
            "--json",
        ],
    );
    assert_eq!(output.code, Some(1), "{}", output.stdout);
    let envelope = output.envelope();
    assert_eq!(envelope["error"]["code"], "LEVEL_FAILED");
    assert_eq!(envelope["error"]["refused"], false);
    assert_eq!(output.check("L0.no-null")["result"], "fail");
}

#[test]
fn a_binary_or_a_fixture_that_cannot_be_used_is_refused_with_its_reason() {
    let dir = scratch();
    let bin = seeded_fake(dir.path(), &[]);
    let bin = bin.to_str().expect("a UTF-8 path");
    let write = |name: &str, text: &str| {
        let path = dir.path().join(name);
        std::fs::write(&path, text).expect("a fixture");
        path.to_str().expect("a UTF-8 path").to_string()
    };
    let not_json = write("not.json", "{");
    let wrong = write(
        "wrong.json",
        r#"{"operations": {"items.get": {"ok": [{"operation": "items.list"}]}}}"#,
    );
    let setup = write(
        "setup.json",
        r#"{"setup": [{"operation": "items.get", "arguments": {"id": "nosuch"}}]}"#,
    );
    let unknown = write("unknown.json", r#"{"operations": {"nosuch_xyz": {}}}"#);
    for (args, code, reason, field) in [
        (
            vec!["--bin", "/nonexistent/fake", "--fixture", &not_json],
            "BINARY_INVALID",
            None,
            "/bin",
        ),
        (
            vec!["--bin", bin, "--fixture", "missing.json"],
            "FIXTURE_INVALID",
            Some("UNREADABLE"),
            "/fixture",
        ),
        (
            vec!["--bin", bin, "--fixture", &not_json],
            "FIXTURE_INVALID",
            Some("NOT_JSON"),
            "/fixture",
        ),
        (
            vec!["--bin", bin, "--fixture", &wrong],
            "FIXTURE_INVALID",
            Some("WRONG_SHAPE"),
            "/fixture",
        ),
        (
            vec!["--bin", bin, "--fixture", &setup],
            "FIXTURE_INVALID",
            Some("SETUP_FAILED"),
            "/fixture",
        ),
        (
            vec!["--bin", bin, "--fixture", &unknown],
            "FIXTURE_INVALID",
            Some("WRONG_SHAPE"),
            "/fixture",
        ),
    ] {
        let mut words = vec!["check"];
        words.extend(args.iter().copied());
        words.push("--json");
        let output = check(dir.path(), &words);
        let envelope = output.envelope();
        assert_eq!(
            (
                envelope["error"]["code"].as_str(),
                envelope["error"]["reason"].as_str(),
                envelope["error"]["field"].as_str()
            ),
            (Some(code), reason, Some(field)),
            "{words:?}: {}",
            output.stdout
        );
        assert_eq!(output.code, Some(2), "{words:?}");
    }
}

#[test]
fn static_mode_reports_unprovided_l2_gaps_without_running_requests() {
    let dir = scratch();
    let bin = seeded_fake(dir.path(), &[]);
    let bin = bin.to_str().expect("a UTF-8 path");

    // 1. Complete fixture passes static L2 checks.
    let ok = check(
        dir.path(),
        &[
            "check",
            "--bin",
            bin,
            "--fixture",
            fixture().to_str().expect("a UTF-8 path"),
            "--level",
            "L2",
            "--static",
            "--json",
        ],
    );
    assert_eq!(ok.code, Some(0), "{}", ok.stdout);
    let ok_env = ok.envelope();
    assert_eq!(ok_env["data"]["mode"], "static");
    assert_eq!(ok_env["data"]["passed"], true);

    // 2. Fixture missing `ok` requests for dryRun/batch operations fails with LEVEL_FAILED.
    let mut stripped: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(fixture()).expect("read fixture"))
            .expect("parse fixture");
    if let Some(ops) = stripped["operations"].as_object_mut() {
        for entry in ops.values_mut() {
            if let Some(obj) = entry.as_object_mut() {
                obj.remove("ok");
            }
        }
    }
    let stripped_path = dir.path().join("stripped.fixture.json");
    std::fs::write(
        &stripped_path,
        serde_json::to_string_pretty(&stripped).expect("serialize fixture"),
    )
    .expect("write stripped fixture");

    let fail = check(
        dir.path(),
        &[
            "check",
            "--bin",
            bin,
            "--fixture",
            stripped_path.to_str().expect("a UTF-8 path"),
            "--level",
            "L2",
            "--static",
            "--json",
        ],
    );
    assert_eq!(fail.code, Some(1), "{}", fail.stdout);
    let fail_env = fail.envelope();
    assert_eq!(fail_env["error"]["code"], "LEVEL_FAILED");
    assert_eq!(fail.check("L2.dry-run")["result"], "unprovided");
    assert_eq!(fail.check("L2.batch")["result"], "unprovided");

    // 3. --deep and --static are mutually exclusive.
    let conflict = check(
        dir.path(),
        &[
            "check",
            "--bin",
            bin,
            "--fixture",
            fixture().to_str().expect("a UTF-8 path"),
            "--deep",
            "--static",
            "--json",
        ],
    );
    assert_eq!(conflict.code, Some(2), "{}", conflict.stdout);
}
