//! A run of `atip check` as a caller sees it: the interface mode and its report, the level taken from the tool's tree,
//! and the refusals of a binary or a fixture that cannot be used.

#[expect(dead_code, reason = "this test uses a part of the shared helpers")]
mod support;

use serde_json::{Value, json};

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
    assert!(
        data["deepChecks"]
            .as_array()
            .is_some_and(|checks| checks.contains(&json!("L1.catalog")))
    );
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

/// A run that is not deep reads the collection documents of a short MCP tree (ATIP-0022 3.1), so `tools/list` is judged
/// against every operation.
#[test]
fn the_interface_mode_judges_a_short_mcp_tree_by_the_whole_list() {
    let dir = scratch();
    let bin = seeded_fake(dir.path(), &[]);
    let fixture = fixture();
    let output = check(
        dir.path(),
        &[
            "check",
            "--bin",
            bin.to_str().expect("a UTF-8 path"),
            "--fixture",
            fixture.to_str().expect("a UTF-8 path"),
            "--binding",
            "mcp",
            "--json",
        ],
    );
    assert_eq!(output.code, Some(0), "{}", output.stdout);
}

/// `--check` and `--tool-operation`: only what is named runs, whatever its level, and nothing is said of the level; what
/// would judge nothing is refused.
#[test]
fn a_run_of_named_checks_and_operations_judges_those_alone() {
    let dir = scratch();
    let bin = seeded_fake(dir.path(), &["digestUnbound"]);
    let run = |more: &[&str]| {
        let file = fixture();
        let mut words = vec![
            "check",
            "--bin",
            bin.to_str().expect("a UTF-8 path"),
            "--fixture",
            file.to_str().expect("a UTF-8 path"),
            "--level",
            "L1",
            "--deep",
            "--json",
        ];
        words.extend(more);
        check(dir.path(), &words)
    };
    let ids = |output: &support::Output| {
        output
            .results()
            .into_iter()
            .map(|(id, _, result)| format!("{id} {result}"))
            .collect::<Vec<_>>()
    };
    let two = run(&[
        "--check=L2.destructive-stale,L1.input-unknown",
        "--tool-operation",
        "items.prune",
    ]);
    assert_eq!(two.code, Some(0), "{}", two.stdout);
    assert_eq!(
        ids(&two),
        // the stale commit is made from what the preview answered, so the preview is judged with it
        [
            "L1.input-unknown pass",
            "L2.destructive-preview pass",
            "L2.destructive-stale pass",
        ]
    );
    let data = &two.envelope()["data"];
    assert_eq!(
        data["only"],
        json!({"checks": ["L2.destructive-stale", "L1.input-unknown"], "operations": ["items.prune"]})
    );
    // the seed's own check, beyond the level the run claims
    let seeded = run(&["--check", "L2.destructive-key"]);
    assert_eq!(seeded.code, Some(1), "{}", seeded.stdout);
    assert_eq!(ids(&seeded), ["L2.destructive-key fail"]);
    // a check that judges every answer has the answers of its whole level to judge, on a run of a lower level too
    for (seed, level, id) in [
        ("refusalEchoes", "L1", "L0.no-echo"),
        ("missingFieldWrong", "L0", "L1.error-field"),
    ] {
        let wrong = seeded_fake(dir.path(), &[seed]);
        let file = fixture();
        let judged = check(
            dir.path(),
            &[
                "check",
                "--bin",
                wrong.to_str().expect("a UTF-8 path"),
                "--fixture",
                file.to_str().expect("a UTF-8 path"),
                "--level",
                level,
                "--deep",
                "--json",
                "--check",
                id,
            ],
        );
        assert_eq!(ids(&judged), [format!("{id} fail")], "{}", judged.stdout);
    }
    // an operation the run is asked for and never answers is not passed for the answers of another
    let mut lacking: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(fixture()).expect("the fixture"))
            .expect("json");
    lacking["operations"]
        .as_object_mut()
        .expect("operations")
        .remove("items.prune");
    let without = dir.path().join("without-prune.json");
    std::fs::write(&without, lacking.to_string()).expect("write the fixture");
    let unanswered = check(
        dir.path(),
        &[
            "check",
            "--bin",
            bin.to_str().expect("a UTF-8 path"),
            "--fixture",
            without.to_str().expect("a UTF-8 path"),
            "--level",
            "L1",
            "--deep",
            "--json",
            "--check=L1.output-data",
            "--tool-operation=items.get,items.prune",
        ],
    );
    assert_eq!(
        ids(&unanswered),
        ["L1.output-data unprovided"],
        "{}",
        unanswered.stdout
    );
    for (more, field) in [
        (["--check", "L0.http-order"], "/check"),
        (["--check", "L1.nosuch"], "/check"),
        (["--tool-operation", "items.nosuch"], "/toolOperation"),
    ] {
        let refused = run(&more);
        assert_eq!(refused.code, Some(2), "{more:?}: {}", refused.stdout);
        let error = &refused.envelope()["error"];
        assert_eq!(
            (error["code"].as_str(), error["field"].as_str()),
            (Some("INPUT_INVALID"), Some(field)),
            "{more:?}"
        );
    }
}

/// `--shard i/n`: every part of a conforming tool passes, a part without a request of some kind saying nothing where
/// another part has it, and the parts together probe every operation once; a value that names no part is a usage error.
#[test]
fn the_parts_of_a_deep_run_pass_as_the_whole_does() {
    let dir = scratch();
    let bin = seeded_fake(dir.path(), &[]);
    let run = |more: &[&str]| {
        let file = fixture();
        let mut words = vec![
            "check",
            "--bin",
            bin.to_str().expect("a UTF-8 path"),
            "--fixture",
            file.to_str().expect("a UTF-8 path"),
            "--json",
        ];
        words.extend(more);
        check(dir.path(), &words)
    };
    // more parts than some kinds of operation have members, so that parts without one of a kind are run
    for index in 1..=4 {
        let shard = format!("{index}/4");
        let part = run(&["--deep", "--shard", &shard]);
        assert_eq!(part.code, Some(0), "{shard}: {}", part.stdout);
        assert_eq!(part.envelope()["data"]["only"]["shard"], json!(shard));
    }
    for (more, field) in [
        (&["--deep", "--shard", "0/3"][..], Some("/shard")),
        (&["--deep", "--shard", "4/3"], Some("/shard")),
        (&["--deep", "--shard", "three"], Some("/shard")),
        // as `--check` without `--deep`: clap names no one argument of a requirement
        (&["--shard", "1/3"], None),
        (
            &["--deep", "--shard", "1/3", "--tool-operation", "items.get"],
            Some("/shard"),
        ),
    ] {
        let refused = run(more);
        assert_eq!(refused.code, Some(2), "{more:?}: {}", refused.stdout);
        let error = &refused.envelope()["error"];
        assert_eq!(
            (error["code"].as_str(), error["field"].as_str()),
            (Some("INPUT_INVALID"), field),
            "{more:?}"
        );
    }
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

    // 3. Equivalence with --deep on the same stripped fixture: every L2 static unprovided MUST matches --deep.
    let deep = check(
        dir.path(),
        &[
            "check",
            "--bin",
            bin,
            "--fixture",
            stripped_path.to_str().expect("a UTF-8 path"),
            "--level",
            "L2",
            "--deep",
            "--json",
        ],
    );
    assert_eq!(deep.code, Some(1), "{}", deep.stdout);
    let unprovided_l2 = |out: &support::Output| -> std::collections::BTreeSet<String> {
        out.envelope()["data"]["checks"]
            .as_array()
            .expect("checks array")
            .iter()
            .filter(|c| {
                c["strength"] == "MUST"
                    && c["result"] == "unprovided"
                    && c["id"].as_str().is_some_and(|id| id.starts_with("L2."))
            })
            .map(|c| c["id"].as_str().expect("id").to_string())
            .collect()
    };
    assert_eq!(
        unprovided_l2(&fail),
        unprovided_l2(&deep),
        "static and deep L2 unprovided MUST sets must match"
    );

    // 4. --deep and --static are mutually exclusive (CLI flags and --input JSON).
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

    let input_conflict = check(
        dir.path(),
        &[
            "check",
            "--input",
            &json!({
                "bin": bin,
                "fixture": fixture().to_str().expect("a UTF-8 path"),
                "deep": true,
                "static": true
            })
            .to_string(),
            "--json",
        ],
    );
    assert_eq!(input_conflict.code, Some(2), "{}", input_conflict.stdout);
    assert_eq!(input_conflict.envelope()["error"]["code"], "INPUT_INVALID");
    assert_eq!(input_conflict.envelope()["error"]["reason"], "CONSTRAINT");

    // 5. --binding parity pair with --static is refused.
    let parity_static = check(
        dir.path(),
        &[
            "check",
            "--bin",
            bin,
            "--fixture",
            fixture().to_str().expect("a UTF-8 path"),
            "--binding",
            "cli,http",
            "--static",
            "--json",
        ],
    );
    assert_eq!(parity_static.code, Some(2), "{}", parity_static.stdout);
    assert_eq!(parity_static.envelope()["error"]["code"], "INPUT_INVALID");
    assert_eq!(parity_static.envelope()["error"]["reason"], "CONSTRAINT");
}

#[test]
fn static_spec_mode_checks_real_spec_without_spawning_binary() {
    let dir = scratch();
    let spec = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../docs/atip.cli.json");
    let atip_fixture = dir.path().join("atip.fixture.json");
    std::fs::write(&atip_fixture, r#"{"operations":{}}"#).expect("write atip fixture");
    // 1. Real checked-in docs/atip.cli.json with no --bin passes.
    let ok = check(
        dir.path(),
        &[
            "check",
            "--spec",
            spec.to_str().expect("a UTF-8 path"),
            "--fixture",
            atip_fixture.to_str().expect("a UTF-8 path"),
            "--level",
            "L2",
            "--static",
            "--json",
        ],
    );
    assert_eq!(ok.code, Some(0), "{}", ok.stdout);
    assert_eq!(ok.envelope()["data"]["mode"], "static");
    assert_eq!(ok.envelope()["data"]["passed"], true);

    // 2. A spec whose tree carries groups and is short (ATIP-0022 3.1) is completed from its collection documents.
    let mut short: Value =
        serde_json::from_str(&std::fs::read_to_string(&spec).expect("read the spec"))
            .expect("a JSON spec");
    let tree = &mut short["answers"][0]["data"];
    tree["groups"] = json!([{"group": "help", "summary": "Help", "collections": ["skills"]}]);
    tree["operations"]
        .as_array_mut()
        .expect("the operations")
        .retain(|entry| {
            !entry["operation"]
                .as_str()
                .is_some_and(|id| id.contains('.'))
        });
    let short_spec = dir.path().join("short.cli.json");
    std::fs::write(&short_spec, short.to_string()).expect("write the short spec");
    let guides = dir.path().join("guides.fixture.json");
    std::fs::write(
        &guides,
        r#"{"operations":{"skills.list":{"ok":[{"operation":"skills.list","arguments":{}}]}}}"#,
    )
    .expect("write the fixture");
    let completed = check(
        dir.path(),
        &[
            "check",
            "--spec",
            short_spec.to_str().expect("a UTF-8 path"),
            "--fixture",
            guides.to_str().expect("a UTF-8 path"),
            "--level",
            "L2",
            "--static",
            "--json",
        ],
    );
    assert_eq!(completed.code, Some(0), "{}", completed.stdout);

    // 3. Non-standard spec format (without "answers") is refused cleanly.
    let bad_spec = dir.path().join("bad.cli.json");
    std::fs::write(&bad_spec, r#"{"tree":{},"operations":{}}"#).expect("write bad spec");
    let refused = check(
        dir.path(),
        &[
            "check",
            "--spec",
            bad_spec.to_str().expect("a UTF-8 path"),
            "--fixture",
            atip_fixture.to_str().expect("a UTF-8 path"),
            "--level",
            "L2",
            "--static",
            "--json",
        ],
    );
    assert_eq!(refused.code, Some(2), "{}", refused.stdout);
    assert_eq!(refused.envelope()["error"]["code"], "FIXTURE_INVALID");

    // 4. --input with spec + deep:true (without static) is refused by CONSTRAINT.
    let bad_input = check(
        dir.path(),
        &[
            "check",
            "--input",
            &json!({
                "spec": spec.to_str().expect("a UTF-8 path"),
                "fixture": atip_fixture.to_str().expect("a UTF-8 path"),
                "deep": true
            })
            .to_string(),
            "--json",
        ],
    );
    assert_eq!(bad_input.code, Some(2), "{}", bad_input.stdout);
    assert_eq!(bad_input.envelope()["error"]["code"], "INPUT_INVALID");
    assert_eq!(bad_input.envelope()["error"]["reason"], "CONSTRAINT");
}

/// `L1.names` reads the schema answers alone (ATIP-0018 1.7), so the interface run, `--static` and `--static --spec`
/// judge it, and a tool that declares 2.0 is advised. Scenarios checker.names.01 to .03.
#[test]
fn names_are_judged_without_a_deep_run_and_a_tool_of_2_0_is_advised() {
    let dir = scratch();
    let bin = seeded_fake(dir.path(), &["verbUnused"]);
    let bin = bin.to_str().expect("a UTF-8 path");
    let fixture = fixture();
    let fixture = fixture.to_str().expect("a UTF-8 path");
    for mode in [&[][..], &["--static"][..]] {
        let mut args = vec![
            "check",
            "--bin",
            bin,
            "--fixture",
            fixture,
            "--level",
            "L1",
            "--json",
        ];
        args.extend(mode);
        let output = check(dir.path(), &args);
        let names = output.check("L1.names");
        assert_eq!(names["strength"], "MUST", "{mode:?}: {names}");
        assert_eq!(names["result"], "fail", "{mode:?}: {names}");
        assert_eq!(output.code, Some(1), "{mode:?}: {}", output.stdout);
    }

    // a spec file that names a verb no list has, of a tool of 2.0 and then of 2.1, which its groups need
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../docs/atip.cli.json");
    let mut spec: Value = serde_json::from_str(&std::fs::read_to_string(path).expect("the spec"))
        .expect("a JSON spec");
    spec["answers"][0]["data"]["operations"]
        .as_array_mut()
        .expect("the operations")
        .push(json!({"operation": "skills.verify", "summary": "Verify", "effect": "read", "on": "collection"}));
    let empty = dir.path().join("empty.fixture.json");
    std::fs::write(&empty, r#"{"operations":{}}"#).expect("write the fixture");
    let judged = |spec: &Value| {
        let file = dir.path().join("names.cli.json");
        std::fs::write(&file, spec.to_string()).expect("write the spec");
        check(
            dir.path(),
            &[
                "check",
                "--spec",
                file.to_str().expect("a UTF-8 path"),
                "--fixture",
                empty.to_str().expect("a UTF-8 path"),
                "--level",
                "L1",
                "--static",
                "--json",
            ],
        )
    };
    let advised = judged(&spec);
    let names = advised.check("L1.names");
    assert_eq!(names["strength"], "SHOULD", "{names}");
    assert_eq!(names["result"], "fail", "{names}");
    assert!(
        names["reason"]
            .as_str()
            .is_some_and(|reason| reason.contains("use `check`")),
        "{names}"
    );
    assert_eq!(advised.code, Some(0), "{}", advised.stdout);
    spec["answers"][0]["data"]["groups"] =
        json!([{"group": "help", "summary": "Help", "collections": ["skills"]}]);
    let held = judged(&spec);
    assert_eq!(held.check("L1.names")["strength"], "MUST");
    assert_eq!(held.code, Some(1), "{}", held.stdout);

    // a transition on the collection is advice for a tool of 2.1 too, never a failure
    spec["answers"][0]["data"]["operations"]
        .as_array_mut()
        .expect("the operations")
        .last_mut()
        .expect("the entry")["operation"] = json!("skills.cancel");
    let shaped = judged(&spec);
    let shapes = shaped.check("L1.verb-shapes");
    assert_eq!(shapes["strength"], "SHOULD", "{shapes}");
    assert_eq!(shapes["result"], "fail", "{shapes}");
    assert_eq!(shaped.check("L1.names")["result"], "pass");
    assert_eq!(shaped.code, Some(0), "{}", shaped.stdout);
}
