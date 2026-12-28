//! The rules of accepted work and its timestamps.

use serde_json::{Value, json};

use crate::catalog::Catalog;
use crate::check::json::{list, text};
use crate::check::{Request, bad};
use crate::condition::{Condition, condition_of};

const WORK_ACCEPTED: &str = "work.accepted-not-working";
const WORK_ACCEPTED_NEXT: &str = "work.accepted-next-not-monitor";
const WORK_ACCEPTED_ID: &str = "work.monitor-step-other-work";
const WORK_MONITOR_WORK: &str = "work.monitor-without-work";
const WORK_WAIT_DONE: &str = "work.wait-ends-done";
const WORK_FAILED_DONE: &str = "work.failed-answer-state-done";
const WORK_WORKING_CODE: &str = "work.working-not-timeout";
const WORK_TIMEOUT_STATE: &str = "work.timeout-state";
const WORK_TIMEOUT_NEXT: &str = "work.timeout-next-not-wait";
const WORK_ENDED_CODE: &str = "work.ended-not-failed-or-incomplete";
const WORK_NO_WAIT: &str = "work.monitor-without-wait-fails";
const WORK_STRAY: &str = "work.on-other-operation";
const WORK_STAMPS: &str = "work.timestamps-order";
const WORK_MONITOR_NEXT: &str = "work.monitor-next-missing";

/// Milliseconds since the epoch of an RFC 3339 date-time, as `Date.parse` reads it; `None` when it does not parse.
pub(crate) fn epoch_millis(stamp: &str) -> Option<i128> {
    let bytes = stamp.as_bytes();
    let number = |from: usize, to: usize| -> Option<i128> {
        stamp
            .get(from..to)
            .filter(|digits| digits.bytes().all(|b| b.is_ascii_digit()))
            .and_then(|digits| digits.parse().ok())
    };
    if bytes.len() < 20
        || bytes[4] != b'-'
        || bytes[7] != b'-'
        || !matches!(bytes[10], b'T' | b't')
        || bytes[13] != b':'
        || bytes[16] != b':'
    {
        return None;
    }
    let (year, month, day) = (number(0, 4)?, number(5, 7)?, number(8, 10)?);
    let (hour, minute, second) = (number(11, 13)?, number(14, 16)?, number(17, 19)?);
    let mut at = 19;
    let mut millis: i128 = 0;
    if bytes.get(at) == Some(&b'.') {
        let start = at + 1;
        let mut end = start;
        while bytes.get(end).is_some_and(u8::is_ascii_digit) {
            end += 1;
        }
        let digits = stamp.get(start..end)?;
        let padded = format!("{digits:0<3}");
        millis = padded.get(..3)?.parse().ok()?;
        at = end;
    }
    let offset: i128 = match bytes.get(at) {
        Some(b'Z' | b'z') if at + 1 == bytes.len() => 0,
        Some(sign @ (b'+' | b'-')) if at + 6 == bytes.len() && bytes[at + 3] == b':' => {
            let minutes = number(at + 1, at + 3)? * 60 + number(at + 4, at + 6)?;
            if *sign == b'+' { minutes } else { -minutes }
        }
        _ => return None,
    };
    if !(1..=12).contains(&month)
        || !(1..=31).contains(&day)
        || hour > 23
        || minute > 59
        || second > 60
    {
        return None;
    }
    // Days from the civil date (Howard Hinnant's algorithm).
    let y = if month <= 2 { year - 1 } else { year };
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let mp = (month + 9) % 12;
    let doy = (153 * mp + 2) / 5 + day - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    let days = era * 146_097 + doe - 719_468;
    Some(((days * 86_400 + hour * 3600 + minute * 60 + second - offset * 60) * 1000) + millis)
}

/// ATIP-0044 1: accepted work and its monitor.
pub(crate) fn work_problems(
    catalog: &Catalog,
    operation: &Value,
    envelope: &Value,
    request: Option<&Request>,
) -> Vec<String> {
    let meta = &envelope["meta"];
    let work = meta["work"].as_object().map(|_| &meta["work"]);
    let mut out = Vec::new();
    let monitors: Vec<String> = catalog
        .operations
        .values()
        .filter(|candidate| candidate["async"].is_object())
        .map(|candidate| text(&candidate["async"]["monitor"]).into_owned())
        .collect();
    let id = text(&operation["operation"]);
    let is_monitor = monitors.iter().any(|monitor| *monitor == id);
    let refused = envelope["error"]["refused"] == true;
    if let Some(work) = work
        && let (Some(updated), Some(created)) = (
            work["updatedAt"].as_str().and_then(epoch_millis),
            work["createdAt"].as_str().and_then(epoch_millis),
        )
        && updated < created
    {
        out.push(bad(WORK_STAMPS, "meta.work.updatedAt is before createdAt"));
    }
    let first = list(&meta["next"]).iter().find(|step| step.is_object());
    // a preview or a dry run starts no work (ATIP-0044 1.1); without its request, an answer without work of an operation
    // that takes `dryRun` may be one
    let tried = operation["effect"] == "destructive" && envelope["data"]["committed"] == false
        || match request {
            Some(request) => request.arguments.get("dryRun") == Some(&Value::Bool(true)),
            None => {
                work.is_none()
                    && catalog
                        .full_arguments(operation)
                        .iter()
                        .any(|argument| argument["name"] == "dryRun")
            }
        };
    if operation["async"].is_object() && envelope["ok"] == true && tried {
        if work.is_some() {
            out.push(bad(
                WORK_STRAY,
                "meta.work on a preview or a dry run, which starts no work",
            ));
        }
    } else if operation["async"].is_object() && envelope["ok"] == true {
        if !work.is_some_and(|work| work["state"] == "working") {
            out.push(bad(
                WORK_ACCEPTED,
                "an accepted answer carries meta.work with state working, never done",
            ));
        }
        let empty = json!({});
        let arguments = first
            .map(|step| &step["arguments"])
            .filter(|arguments| arguments.is_object())
            .unwrap_or(&empty);
        if first.is_none_or(|step| {
            step["operation"] != operation["async"]["monitor"] || arguments["wait"] != true
        }) {
            out.push(bad(
                WORK_ACCEPTED_NEXT,
                "an accepted answer's meta.next[0] is the monitor step with wait: true",
            ));
        } else if work.is_some_and(|work| arguments["id"] != work["id"]) {
            out.push(bad(WORK_ACCEPTED_ID, "the monitor step names the work id"));
        }
    }
    if is_monitor {
        if !refused && work.is_none() {
            out.push(bad(
                WORK_MONITOR_WORK,
                "every answer of a monitor carries meta.work",
            ));
        }
        if let (Some(work), false) = (work, refused) {
            let waiting =
                request.map(|request| request.arguments.get("wait") == Some(&Value::Bool(true)));
            let condition = envelope["error"]["code"].as_str().and_then(condition_of);
            if envelope["ok"] == true {
                if waiting == Some(true) && work["state"] != "done" {
                    out.push(bad(
                        WORK_WAIT_DONE,
                        "a successful wait ends with state done",
                    ));
                }
                if work["state"] == "working"
                    && first.is_none_or(|step| step["operation"] != operation["operation"])
                {
                    out.push(bad(
                        WORK_MONITOR_NEXT,
                        "a monitor that reports working leads meta.next with the monitor step",
                    ));
                }
            } else {
                if work["state"] == "done" {
                    out.push(bad(
                        WORK_FAILED_DONE,
                        "a failed answer never reports state done",
                    ));
                }
                if work["state"] == "working" && condition != Some(Condition::Timeout) {
                    out.push(bad(
                        WORK_WORKING_CODE,
                        "a wait that ends with state working is the tool's TIMEOUT code",
                    ));
                }
                if condition == Some(Condition::Timeout) {
                    if work["state"] != "working" {
                        out.push(bad(
                            WORK_TIMEOUT_STATE,
                            "a TIMEOUT answer keeps state working",
                        ));
                    }
                    if first.is_none_or(|step| {
                        step["operation"] != operation["operation"]
                            || step["arguments"]["wait"] != true
                    }) {
                        out.push(bad(
                            WORK_TIMEOUT_NEXT,
                            "a TIMEOUT's meta.next[0] is the same wait",
                        ));
                    }
                }
                if (work["state"] == "failed" || work["state"] == "cancelled")
                    && !matches!(
                        condition,
                        Some(Condition::Failed | Condition::Incomplete | Condition::Timeout)
                    )
                {
                    out.push(bad(
                        WORK_ENDED_CODE,
                        "a wait that ends with failed or cancelled is a FAILED or INCOMPLETE code",
                    ));
                }
                if waiting == Some(false) {
                    out.push(bad(
                        WORK_NO_WAIT,
                        "a monitor without wait succeeds in every state",
                    ));
                }
            }
        }
    } else if work.is_some() && !operation["async"].is_object() {
        out.push(bad(
            WORK_STRAY,
            "meta.work on an operation that is neither accepted work nor a monitor",
        ));
    }
    out
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::super::tests::success;
    use super::epoch_millis;
    use crate::Catalog;
    use crate::check::{Request, rule_of};

    #[test]
    fn a_preview_or_a_dry_run_of_an_async_operation_carries_no_work() {
        let mut catalog = Catalog::new("fake", "1.0.0");
        for (operation, effect, arguments) in [
            ("jobs.create", "write", json!(["dryRun"])),
            ("jobs.start", "write", json!([])),
            ("jobs.purge", "destructive", json!(["commit"])),
        ] {
            catalog.insert(json!({"kind": "operation", "operation": operation, "summary": "s", "effect": effect,
                "on": "collection", "async": {"monitor": "jobs.get"}, "arguments": arguments}));
        }
        let rules = |operation: &str,
                     data: serde_json::Value,
                     work: bool,
                     arguments: Option<serde_json::Value>| {
            let mut answer = success(json!({"operation": operation}));
            answer["data"] = data;
            if work {
                answer["meta"]["work"] = json!({"id": "w-1", "state": "working",
                    "createdAt": "2026-12-01T09:00:00Z", "updatedAt": "2026-12-01T09:00:00Z"});
                answer["meta"]["next"] =
                    json!([{"operation": "jobs.get", "arguments": {"id": "w-1", "wait": true}}]);
            }
            let request = arguments.map(|arguments| Request {
                operation: Some(operation.to_string()),
                attempted: Some(operation.to_string()),
                arguments: arguments.as_object().cloned().expect("object"),
                batch: None,
            });
            let operation = &catalog.operations[operation];
            super::work_problems(&catalog, operation, &answer, request.as_ref())
                .iter()
                .map(|line| rule_of(line).to_string())
                .collect::<Vec<_>>()
        };
        let accepted = [
            "work.accepted-not-working",
            "work.accepted-next-not-monitor",
        ];
        let dry = || Some(json!({"dryRun": true}));
        let plan = || json!({"committed": false});
        assert!(rules("jobs.create", json!({}), false, dry()).is_empty());
        assert!(rules("jobs.create", json!({}), false, None).is_empty());
        assert!(rules("jobs.create", json!({}), true, Some(json!({}))).is_empty());
        assert!(rules("jobs.purge", plan(), false, Some(json!({}))).is_empty());
        assert_eq!(
            rules("jobs.create", json!({}), true, dry()),
            ["work.on-other-operation"]
        );
        assert_eq!(
            rules("jobs.purge", plan(), true, Some(json!({}))),
            ["work.on-other-operation"]
        );
        assert_eq!(
            rules("jobs.create", json!({}), false, Some(json!({}))),
            accepted
        );
        assert_eq!(rules("jobs.start", json!({}), false, None), accepted);
    }

    #[test]
    fn a_timestamp_reads_as_date_parse_reads_it() {
        assert_eq!(epoch_millis("1970-01-01T00:00:00Z"), Some(0));
        assert_eq!(epoch_millis("1970-01-01T01:00:00+01:00"), Some(0));
        assert_eq!(
            epoch_millis("2026-12-01T10:00:00.5Z").map(|ms| ms % 1000),
            Some(500)
        );
        assert!(epoch_millis("2026-12-01T10:00:01Z") > epoch_millis("2026-12-01T10:00:00Z"));
        assert_eq!(epoch_millis("yesterday"), None);
    }
}
