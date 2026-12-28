//! The judgment of every HTTP answer: status, headers, problem details and server-sent events.

use serde_json::{Value, json};

use super::{expect, header, route_methods};
use crate::checks::Ctx;
use crate::driver::http::PROBLEM_MEMBERS;
use crate::driver::{Answer, Request};
use crate::wire;

/// What is wrong with the `WWW-Authenticate` `challenge` of a `401` (ATIP-0017 2.2, RFC 6750 section 3): none at
/// all; a Bearer challenge with no auth-param, with an `error` for a request that presented no credential (`MISSING`),
/// or without `error="invalid_token"` for one that presented an invalid, expired or replayed credential. Another scheme is not
/// judged.
fn challenge_problems(answer: &Answer, challenge: Option<&str>) -> Vec<String> {
    let Some(challenge) = challenge else {
        return vec![format!(
            "{} answered 401 without WWW-Authenticate",
            answer.rendering()
        )];
    };
    let (scheme, params) = challenge
        .trim()
        .split_once(char::is_whitespace)
        .unwrap_or((challenge.trim(), ""));
    if !scheme.eq_ignore_ascii_case("bearer") {
        return Vec::new();
    }
    let error = params.split(',').find_map(|param| {
        let (name, value) = param.split_once('=')?;
        name.trim()
            .eq_ignore_ascii_case("error")
            .then(|| value.trim().trim_matches('"'))
    });
    let rendering = answer.rendering();
    if params.trim().is_empty() {
        return vec![format!(
            "{rendering} answered the bare challenge {challenge:?}: a Bearer challenge carries at least a realm (RFC 6750 section 3)"
        )];
    }
    match (answer.reason(), error) {
        (Some("MISSING"), Some(error)) => vec![format!(
            "{rendering} answered {challenge:?} with error={error:?} for a request with no credential: no error attribute then (RFC 6750 section 3.1)"
        )],
        (Some("INVALID" | "EXPIRED" | "REPLAYED"), error) if error != Some("invalid_token") => {
            vec![format!(
                "{rendering} answered {challenge:?} for an invalid credential: error=\"invalid_token\" (RFC 6750 section 3.1)"
            )]
        }
        _ => Vec::new(),
    }
}

/// The statuses ATIP-0014 Table T3 allows a failure envelope's `error` (ATIP-0014 3, 4): `400` or `422` for
/// `INPUT_INVALID` by its reason, `410` or `409` for an `EXPIRED` code by its field, `422` for a registered `verdict`,
/// else the status of the code's condition.
fn failure_statuses(ctx: &Ctx<'_>, error: &Value) -> Vec<u16> {
    let code = error["code"].as_str().unwrap_or_default();
    if code == "INPUT_INVALID" {
        let framing = matches!(
            error["reason"].as_str(),
            Some("SYNTAX" | "NOT_JSON" | "NOT_OBJECT")
        );
        return vec![if framing { 400 } else { 422 }];
    }
    if atip::condition_of(code) == Some(atip::Condition::Expired) {
        return vec![if error["field"] == "/id" { 410 } else { 409 }];
    }
    if atip::condition_of(code) == Some(atip::Condition::Timeout) {
        return vec![atip::outcome::timeout_status(ctx.minor())];
    }
    let verdict = ctx
        .known
        .row(code)
        .is_some_and(|row| row["verdict"] == true);
    atip::outcome::code_statuses(code, verdict, false)
}

/// What is wrong with the RFC 9457 members of a problem body (ATIP-0015 1.1): `status` the response's status,
/// `type` the error's registry URI `{base}/{surface}/schema/errors/<CODE>`, `title` and `detail` strings.
fn problem_members(answer: &Answer, response: &wire::Response, surface: &str) -> Vec<String> {
    let Ok(body) = serde_json::from_slice::<Value>(&response.body) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    let missing: Vec<&str> = PROBLEM_MEMBERS
        .iter()
        .copied()
        .filter(|name| body.get(*name).is_none())
        .collect();
    if !missing.is_empty() {
        out.push(format!(
            "{} answered a problem body without {}",
            answer.rendering(),
            missing.join(", ")
        ));
        return out;
    }
    if body["status"] != json!(response.status) {
        out.push(format!(
            "{} answered a problem body with status {}, not the response's {}",
            answer.rendering(),
            body["status"],
            response.status
        ));
    }
    let code = body["error"]["code"].as_str().unwrap_or_default();
    let suffix = format!("/{surface}/schema/errors/{code}");
    if !body["type"]
        .as_str()
        .is_some_and(|kind| kind.ends_with(&suffix))
    {
        out.push(format!(
            "{} answered a problem body of type {}, not {{base}}{suffix}",
            answer.rendering(),
            body["type"]
        ));
    }
    for name in ["title", "detail"] {
        if !body[name].is_string() {
            out.push(format!(
                "{} answered a problem body whose {name} is no string",
                answer.rendering()
            ));
        }
    }
    out
}

/// Whether `operation` is a discovery operation, whose answers are cached (ATIP-0016 1).
fn is_discovery(operation: &str) -> bool {
    matches!(operation, "schema" | "skills.list" | "skills.get")
}

/// The checks of the HTTP binding over every answer of the run: the status of ATIP-0014 Table T3 and the `201` with `Location`
/// of ATIP-0014 2 (`L0.http-status`, a success of accepted work `L2.http-accepted`), the media type (ATIP-0014 1.1, ATIP-0015 1.1),
/// the problem body (ATIP-0015 1.1) and `Cache-Control` (ATIP-0016 1) (`L0.http-content-type`), `Accept-Query` on a route that
/// takes `QUERY` (ATIP-0014 3, ATIP-0052 1.2, `L1.http-method`), `WWW-Authenticate` on a `401` (ATIP-0017 2, `L0.http-authentication`), and the
/// framing of an event stream (`L2.http-sse`).
pub fn judge(ctx: &mut Ctx<'_>, answer: &Answer) {
    let Some(exchange) = answer.http() else {
        return;
    };
    let Some(response) = &exchange.response else {
        return;
    };
    if response.is_event_stream() {
        if ctx.runs("L2.http-sse") {
            sse(ctx, answer, response);
        }
        return;
    }
    let Some(envelope) = answer.envelope() else {
        return;
    };
    let ok = envelope["ok"] == true;
    let surface = ctx.http().surface().to_string();
    if ctx.runs("L0.http-content-type") {
        const ID: &str = "L0.http-content-type";
        let want = if ok {
            atip::http::JSON
        } else {
            atip::http::PROBLEM_JSON
        };
        if response.media_type().as_deref() != Some(want) {
            ctx.fail_at(
                ID,
                answer,
                format!(
                    "{} answered {} with Content-Type {:?}, not {want}",
                    answer.rendering(),
                    answer.outcome_words(),
                    response.header("content-type")
                ),
            );
        } else if !ok {
            for problem in problem_members(answer, response, &surface) {
                ctx.fail_at(ID, answer, problem);
            }
        }
        let cache = response.header("cache-control").unwrap_or_default();
        let operation = answer.operation.as_deref().unwrap_or_default();
        if exchange.rendered && ok && is_discovery(operation) {
            if !cache.contains("max-age") || response.header("etag").is_none() {
                ctx.fail_at(
                    ID,
                    answer,
                    format!(
                        "{} answered {operation} with Cache-Control {cache:?} and ETag {:?}: a discovery answer is cached with max-age and an ETag",
                        answer.rendering(),
                        response.header("etag")
                    ),
                );
            }
        } else if (!ok || (exchange.rendered && !is_discovery(operation))) && cache != "no-store" {
            ctx.fail_at(
                ID,
                answer,
                format!(
                    "{} answered {} with Cache-Control {cache:?}, not no-store",
                    answer.rendering(),
                    answer.outcome_words()
                ),
            );
        }
        ctx.judged(ID);
    }
    if answer.code() == Some("AUTHENTICATION_REQUIRED")
        && response.status == 401
        && ctx.runs("L0.http-authentication")
    {
        for problem in challenge_problems(answer, response.header("www-authenticate")) {
            ctx.fail_at("L0.http-authentication", answer, problem);
        }
    }
    if ctx.runs("L1.http-method") && !is_unauthenticated(response.status, answer.code()) {
        let path = exchange.request.target.clone();
        let base_len = path.find(&format!("/{surface}")).unwrap_or(0);
        let takes_query =
            route_methods(ctx, &path[base_len..]).is_some_and(|methods| methods.contains("QUERY"));
        if takes_query && response.header("accept-query") != Some(atip::http::JSON) {
            ctx.fail_at(
                "L1.http-method",
                answer,
                format!(
                    "{} answered without Accept-Query: application/json, though its route takes QUERY",
                    answer.rendering()
                ),
            );
        }
    }
    if !exchange.rendered {
        return;
    }
    let status = response.status;
    if ok {
        success_status(ctx, answer, envelope, status);
    } else if ctx.runs("L0.http-status") && !(200..300).contains(&status) {
        // a failure answered with a 2xx contradicts the outcome signal itself, which is `L0.outcome`'s
        let want = failure_statuses(ctx, &envelope["error"]);
        // a 2.1 tool answering a TIMEOUT 504 is a package from before 503: said once, with what to do
        let code = envelope["error"]["code"].as_str().unwrap_or_default();
        let old_timeout = status == 504
            && want == [503]
            && atip::condition_of(code) == Some(atip::Condition::Timeout);
        if !want.contains(&status) && !(old_timeout && ctx.told_timeout_504) {
            let fix = if old_timeout {
                ctx.told_timeout_504 = true;
                format!(": {}", atip::check::TIMEOUT_504_FIX)
            } else {
                String::new()
            };
            ctx.fail_at(
                "L0.http-status",
                answer,
                format!(
                    "{} answered {} with status {status}: ATIP-0014 Table T3 makes it {want:?}{fix}",
                    answer.rendering(),
                    answer.outcome_words()
                ),
            );
        }
        ctx.judged("L0.http-status");
    }
}

/// The status of a success (ATIP-0014 Table T3): `202` with the `Location` of the monitor for accepted work (`L2.http-accepted`),
/// `201` with the `Location` of the item for a `create` that created one, `200` for the rest (`L0.http-status`).
fn success_status(ctx: &mut Ctx<'_>, answer: &Answer, envelope: &Value, status: u16) {
    let operation = answer.operation.as_deref().unwrap_or_default();
    let accepted = ctx.op(operation).is_some_and(|op| op["async"].is_object())
        && envelope["meta"]["work"].is_object();
    if accepted {
        if !ctx.runs("L2.http-accepted") {
            return;
        }
        let mut problems = Vec::new();
        if status != 202 {
            problems.push(format!(
                "{} accepted work and answered {status}, not 202",
                answer.rendering()
            ));
        }
        let monitor = answer.next(0).map(|step| {
            let mut arguments = step.arguments.clone();
            arguments.remove("wait");
            arguments.remove("timeout");
            Request::new(step.operation, arguments)
        });
        let route = monitor.and_then(|request| ctx.http().route(&request).ok());
        let location = header(answer, "location");
        match route {
            Some((method, target)) if method == "GET" => {
                if !location.is_some_and(|location| location.ends_with(&target)) {
                    problems.push(format!(
                        "{} accepted work with Location {location:?}, not the GET of its monitor {target}",
                        answer.rendering()
                    ));
                }
            }
            _ => {
                if location.is_some() {
                    problems.push(format!(
                        "{} accepted work with Location {location:?}, though its monitor step renders to no GET",
                        answer.rendering()
                    ));
                }
            }
        }
        expect(ctx, "L2.http-accepted", answer, problems);
        return;
    }
    if !ctx.runs("L0.http-status") {
        return;
    }
    let created = atip::id::split(operation).1 == "create"
        && answer.arguments.get("dryRun") != Some(&Value::Bool(true));
    if created {
        let collection = atip::id::split(operation).0.unwrap_or_default();
        let item = answer.data().and_then(|data| data["id"].as_str());
        let suffix = item.map(|id| format!("/{collection}/{}", atip::step::encode_segment(id)));
        let location = header(answer, "location");
        if status != 201 {
            ctx.fail_at(
                "L0.http-status",
                answer,
                format!(
                    "{} created an item and answered {status}, not 201",
                    answer.rendering()
                ),
            );
        } else if !location
            .zip(suffix.as_deref())
            .is_some_and(|(location, suffix)| location.ends_with(suffix))
        {
            ctx.fail_at(
                "L0.http-status",
                answer,
                format!(
                    "{} answered 201 with Location {location:?}, not the route of the item it created",
                    answer.rendering()
                ),
            );
        }
    } else if status != 200 {
        ctx.fail_at(
            "L0.http-status",
            answer,
            format!(
                "{} succeeded with status {status}, not 200",
                answer.rendering()
            ),
        );
    }
    ctx.judged("L0.http-status");
}

/// `L2.http-sse`, for one event-stream response: status `200`, the answer of an operation with a stream output and no
/// refusal before the stream; each event one `event:` line naming the line's `type`, one `data:` line of JSON, and an
/// `id:` line if and only if `<type>` is `event` and the JSON item carries `id`, no other field, ended by a blank line
/// (ATIP-0050 1.1). That the JSON is compact is `L0.compact`'s.
fn sse(ctx: &mut Ctx<'_>, answer: &Answer, response: &wire::Response) {
    const ID: &str = "L2.http-sse";
    let mut problems = Vec::new();
    if response.status != 200 {
        problems.push(format!(
            "an event stream answered status {}, not 200",
            response.status
        ));
    }
    let streams = answer
        .operation
        .as_deref()
        .and_then(|id| ctx.op(id))
        .is_some_and(|op| {
            op["outputs"]
                .as_array()
                .into_iter()
                .flatten()
                .any(|output| output["kind"] == "stream")
        });
    if answer.operation.is_some() && !streams {
        problems.push("an operation without a stream output answered an event stream".to_string());
    }
    if !answer.is_stream() && answer.refused() {
        problems.push(format!(
            "a refusal before the stream ({}) came as an event stream, not as a problem body with its status",
            answer.outcome_words()
        ));
    }
    let (events, ended) = wire::events(&response.body);
    if response.complete && !ended {
        problems.push("the event stream does not end with a blank line".to_string());
    }
    problems.extend(sse_event_problems(&events));
    expect(ctx, ID, answer, problems);
}

/// Checks the per-event SSE framing rules of ATIP-0050 1.1 across parsed event blocks, delegating `id:` validation to
/// `atip::http::sse_event_id_problem`.
fn sse_event_problems(events: &[wire::Event]) -> Vec<String> {
    let mut problems = Vec::new();
    for (at, event) in events.iter().enumerate() {
        let ids = event.field("id");
        let names = event.field("event");
        let data = event.field("data");
        let others: Vec<&String> = event
            .lines
            .iter()
            .filter(|line| {
                !line.starts_with("id:")
                    && !line.starts_with("event:")
                    && !line.starts_with("data:")
            })
            .collect();
        if !others.is_empty() {
            problems.push(format!(
                "event {at} has lines other than id:, event: and data: {others:?}"
            ));
        }
        if names.len() != 1 || data.len() != 1 {
            problems.push(format!(
                "event {at} has {} event: and {} data: lines, not one of each",
                names.len(),
                data.len()
            ));
            continue;
        }
        match serde_json::from_str::<Value>(data[0]) {
            Ok(line) => {
                if line["type"] != json!(names[0]) {
                    problems.push(format!(
                        "event {at} is named {} and its line's type is {}",
                        names[0], line["type"]
                    ));
                }
                if let Some(problem) = atip::http::sse_event_id_problem(&line, &ids) {
                    problems.push(format!("event {at}: {problem}"));
                }
            }
            Err(error) => problems.push(format!("event {at}'s data is not JSON: {error}")),
        }
    }
    problems
}

/// Whether an answer is the `401 AUTHENTICATION_REQUIRED` of any reason: ATIP-0038 1 gives it at step 1, 3 or 5 before the
/// route is resolved, and ATIP-0037 2.2 exempts it from `Accept-Query`, which would leak the shape of a route.
fn is_unauthenticated(status: u16, code: Option<&str>) -> bool {
    status == 401 && code == Some("AUTHENTICATION_REQUIRED")
}

#[cfg(test)]
mod tests {
    use super::{is_unauthenticated, sse_event_problems};
    use crate::wire;

    #[test]
    fn a_401_of_any_reason_is_exempt_from_accept_query() {
        // the reasons MISSING, INVALID, EXPIRED and REPLAYED share the code and the status, so none of them is judged for the header
        assert!(is_unauthenticated(401, Some("AUTHENTICATION_REQUIRED")));
        assert!(!is_unauthenticated(403, Some("AUTHENTICATION_REQUIRED")));
        assert!(!is_unauthenticated(401, Some("INPUT_INVALID")));
        assert!(!is_unauthenticated(422, None));
    }

    #[test]
    fn sse_event_problems_matches_shared_http_example_vectors() {
        let examples = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/http");
        let read_body = |rel: &str| -> String {
            let raw = std::fs::read_to_string(examples.join(rel)).expect(rel);
            let doc: serde_json::Value = serde_json::from_str(&raw).expect(rel);
            doc["exchanges"][0]["response"]["body"]
                .as_str()
                .expect("SSE body")
                .to_string()
        };

        let valid = read_body("stream-resumable.json");
        let (events, ended) = wire::events(valid.as_bytes());
        assert!(ended);
        assert!(
            sse_event_problems(&events).is_empty(),
            "{:?}",
            sse_event_problems(&events)
        );

        for invalid in [
            "invalid/sse-event-with-id.json",
            "invalid/sse-event-id-empty.json",
            "invalid/sse-event-id-missing.json",
            "invalid/sse-event-id-mismatch.json",
            "invalid/sse-event-id-nul.json",
            "invalid/sse-event-id-spurious.json",
            "invalid/sse-event-id-duplicate.json",
            "invalid/sse-event-id-on-end.json",
        ] {
            let body = read_body(invalid);
            let (events, _) = wire::events(body.as_bytes());
            assert!(
                !sse_event_problems(&events).is_empty(),
                "{invalid}: expected L2.http-sse failure"
            );
        }

        let (retry_events, _) =
            wire::events(b"retry: 1000\nevent: start\ndata: {\"type\":\"start\"}\n\n");
        assert!(!sse_event_problems(&retry_events).is_empty());
    }
}
