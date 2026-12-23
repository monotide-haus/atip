//! The servers of a deep run over HTTP and MCP (approaches/checker.md 3.4): the requests that change nothing share one, so
//! that a tool that starts slowly is not started once a request, and what a request to a shared server writes is still
//! caught.

#[expect(dead_code, reason = "this test uses a part of the shared helpers")]
mod support;

use support::{check_deep_on, scratch, seeded_fake};

/// How long the fake's server takes to start with `slowStart`.
const START_MS: u64 = 100;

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
    let output = check_deep_on(dir.path(), &bin, "L0", "http");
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
        r#"the answer starts "boom\u{1b}""#,
        "the handler panicked on a body",
    ] {
        assert!(message.contains(part), "{check}");
    }
}
