//! The servers of a deep run over HTTP and MCP (approaches/checker.md 3.4): the requests that change nothing share one, so
//! that a tool that starts slowly is not started once a request, and what a request to a shared server writes is still
//! caught.

#[expect(dead_code, reason = "this test uses a part of the shared helpers")]
mod support;

use std::net::TcpListener;
use std::path::Path;

use serde_json::{Value, json};
use support::{Output, atip_in, check_deep_on, fixture, scratch, seeded_fake};

/// How long the fake's server takes to start with `slowStart`.
const START_MS: u64 = 100;

/// [`check_deep_on`] with the fake tool's fixture as `change` leaves it.
fn check_given(
    dir: &Path,
    bin: &Path,
    level: &str,
    binding: &str,
    change: impl FnOnce(&mut Value),
) -> Output {
    let text = std::fs::read_to_string(fixture()).expect("the fixture");
    let mut given: Value = serde_json::from_str(&text).expect("JSON");
    change(&mut given);
    let path = dir.join("fixture.json");
    std::fs::write(&path, given.to_string()).expect("write the fixture");
    let tmp = dir.join("tmp");
    std::fs::create_dir_all(&tmp).expect("tmp");
    atip_in(
        dir,
        &tmp,
        &[
            "check",
            "--bin",
            bin.to_str().expect("a UTF-8 path"),
            "--fixture",
            path.to_str().expect("a UTF-8 path"),
            "--level",
            level,
            "--binding",
            binding,
            "--deep",
            "--jobs",
            "2",
            "--json",
        ],
        None,
    )
}

#[test]
fn a_slow_starting_server_is_started_far_less_often_than_it_is_asked() {
    for binding in ["http", "mcp"] {
        let dir = scratch();
        let bin = seeded_fake(dir.path(), &["slowStart"]);
        let output = check_deep_on(dir.path(), &bin, "L1", binding);
        let path = format!("{}.served", bin.display());
        let log = std::fs::read_to_string(path).expect("the log");
        let (starts, requests): (Vec<&str>, Vec<&str>) =
            log.lines().partition(|line| *line == "start");
        let started = u64::try_from(starts.len()).expect("a count");
        let envelope = output.envelope();
        let servers = &envelope["data"]["servers"];
        assert_eq!(servers["started"], started, "{binding}");
        assert!(
            servers["readyMs"].as_u64() >= Some(started * START_MS),
            "{binding}: {servers}"
        );
        assert!(
            requests.len() > 4 * starts.len(),
            "{binding}: {} requests, {} starts",
            requests.len(),
            starts.len()
        );
    }
}

#[test]
fn a_run_has_few_servers_at_once_however_many_requests_are_continued() {
    for binding in ["http", "mcp"] {
        let dir = scratch();
        let bin = seeded_fake(dir.path(), &["slowStart"]);
        // `L1.paging` continues each of these.
        let output = check_given(dir.path(), &bin, "L1", binding, |fixture| {
            let paged = &mut fixture["operations"]["items.list"]["paged"];
            let first = paged[0].clone();
            *paged = Value::Array(vec![first; 20]);
        });
        assert_eq!(
            output.envelope()["ok"],
            true,
            "{binding}: {}",
            output.stdout
        );
        let log = std::fs::read_to_string(format!("{}.running", bin.display())).expect("the log");
        let most = log
            .lines()
            .filter_map(|line| line.parse::<usize>().ok())
            .max();
        // With 2 jobs: 2 that share copies of the state, 2 of the empty one, 2 of a request each, and the kept one.
        assert!(
            most.is_some_and(|most| (1..=7).contains(&most)),
            "{binding}: {most:?} at once"
        );
    }
}

#[test]
fn a_read_or_a_refusal_that_writes_is_caught_on_a_shared_server() {
    for binding in ["http", "mcp"] {
        let dir = scratch();
        // `items.get` writes the same bytes each time: on a copy that already holds them it would show no change.
        let bin = seeded_fake(dir.path(), &["readWrites", "refusalWrites"]);
        let output = check_deep_on(dir.path(), &bin, "L1", binding);
        for (id, path) in [
            ("L0.effects", "access.log"),
            ("L0.refusal-effects", "refusals.log"),
        ] {
            let check = output.check(id);
            assert_eq!(check["result"], "fail", "{binding}: {check}");
            assert!(
                check["reason"]
                    .as_str()
                    .is_some_and(|reason| reason.contains(path)),
                "{binding}: {check}"
            );
        }
    }
}

#[test]
fn a_server_is_not_ready_while_it_answers_5xx() {
    let dir = scratch();
    let bin = seeded_fake(dir.path(), &["httpWarmingUp"]);
    let output = check_deep_on(dir.path(), &bin, "L1", "http");
    assert_eq!(output.code, Some(0), "{}", output.stdout);
}

#[test]
fn a_finding_about_a_bare_failure_carries_the_body_and_the_server_stderr() {
    let dir = scratch();
    let bin = seeded_fake(dir.path(), &["httpBareFailure"]);
    let output = check_deep_on(dir.path(), &bin, "L0", "http");
    let check = output.check("L0.envelope");
    let message = check["findings"][0]["message"].as_str().unwrap_or_default();
    for part in [
        r#"the answer starts "boom\u{1b} for [redacted]""#,
        "the handler panicked on a body sent with [redacted]",
    ] {
        assert!(message.contains(part), "{check}");
    }
    // The fixture's token, which the server printed, is in no part of the report.
    assert!(!output.stdout.contains("fake-token"), "{}", output.stdout);
}

#[test]
fn an_answer_only_a_server_that_answered_others_gives_fails_the_run() {
    let dir = scratch();
    let bin = seeded_fake(dir.path(), &["httpFailsThirdSchema"]);
    let output = check_deep_on(dir.path(), &bin, "L1", "http");
    let check = output.check("L0.envelope");
    assert_eq!(check["result"], "fail", "{check}");
    let message = check["findings"][0]["message"].as_str().unwrap_or_default();
    for part in [
        r#"the answer starts "worn out""#,
        "on a server that had answered 2 requests and ok, status 200 on a new one",
    ] {
        assert!(message.contains(part), "{check}");
    }
}

#[test]
fn servers_of_one_address_run_one_at_a_time() {
    let dir = scratch();
    let bin = seeded_fake(dir.path(), &["slowStart"]);
    let port = TcpListener::bind("127.0.0.1:0")
        .and_then(|listener| listener.local_addr())
        .expect("a free port")
        .port();
    // At L0 no check keeps a server for a later request: a kept one holds the address until another is kept.
    let output = check_given(dir.path(), &bin, "L0", "http", |fixture| {
        let http = &mut fixture["serve"]["http"];
        http["env"]["FAKE_LISTEN"] = json!(format!("127.0.0.1:{port}"));
        http["url"] = json!(format!("http://127.0.0.1:{port}/fake"));
    });
    // A server started while another listened on the address logs that it could not.
    let log = std::fs::read_to_string(format!("{}.served", bin.display())).expect("the log");
    let starts = log.lines().filter(|line| *line == "start").count();
    assert!(starts > 1, "{}", output.stdout);
    assert!(!log.lines().any(|line| line == "refused"), "{log}");
}

#[test]
fn no_finding_shows_a_value_of_the_fixture_env() {
    let dir = scratch();
    let bin = seeded_fake(dir.path(), &["mcpBareFailure"]);
    // Neither name says the value is a secret, the password is shorter than 8 characters, and one value spans lines.
    let output = check_given(dir.path(), &bin, "L1", "mcp", |fixture| {
        let env = &mut fixture["serve"]["mcp"]["env"];
        env["SHOWN_DSN"] = json!("postgres://fake:hunter7@db.invalid/fake");
        env["SHOWN_PEM"] = json!("first-of-two\nsecond-of-two");
    });
    let check = output.check("L0.envelope");
    let message = check["findings"][0]["message"].as_str().unwrap_or_default();
    for part in [
        "SHOWN_DSN is [redacted]",
        "its password is [redacted]",
        "SHOWN_PEM is [redacted]",
    ] {
        assert!(message.contains(part), "{check}");
    }
    for secret in ["hunter7", "first-of-two", "second-of-two"] {
        assert!(!output.stdout.contains(secret), "{}", output.stdout);
    }
}

#[test]
fn mcp_revision_allows_older_initialize_translation_and_refuses_current_initialize() {
    let dir = scratch();
    let legacy = seeded_fake(dir.path(), &["mcpLegacyInitialize"]);
    let ok = check_given(dir.path(), &legacy, "L0", "mcp", |_| {});
    assert_eq!(
        ok.check("L0.mcp-revision")["result"],
        "pass",
        "{}",
        ok.stdout
    );

    let current = seeded_fake(dir.path(), &["mcpCurrentInitialize"]);
    let bad = check_given(dir.path(), &current, "L0", "mcp", |_| {});
    let revision = bad.check("L0.mcp-revision");
    assert_eq!(revision["result"], "fail", "{}", bad.stdout);
    assert!(
        revision["findings"][0]["message"]
            .as_str()
            .unwrap_or_default()
            .contains("initialize"),
        "{revision}"
    );
}
