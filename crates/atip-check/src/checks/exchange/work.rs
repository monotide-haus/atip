//! The checks of what outlives one answer: accepted work, streams and their resumption.

use serde_json::{Value, json};

use super::idempotency::beside;
use super::{missing, operations_where, resumable, streams, takes};
use crate::checks::{Ctx, Res};
use crate::driver::{Answer, Request};
use crate::report::CheckResult;

/// `L2.work`: accepted work answers `working` and leads with the monitor step with `wait`; that step, the worker driven to
/// each outcome, ends `done` (a success), `failed` (a failure that ran) or by the time limit (a retryable failure that
/// ran, `working`, the same step next); the monitor without `wait` succeeds; an unknown work id is refused with a
/// `NOT_FOUND` code and no `meta.work` (ATIP-0044 1).
pub(crate) fn work(ctx: &mut Ctx<'_>) -> Res<()> {
    const ID: &str = "L2.work";
    let ops = operations_where(ctx, |op, _| op["async"]["monitor"].is_string());
    if ops.is_empty() {
        ctx.set(ID, CheckResult::Unsupported);
        return Ok(());
    }
    for op in ops {
        let Some(asynchronous) = ctx.fixture.entries(&op).asynchronous.clone() else {
            missing(
                ctx,
                ID,
                format!("{op} accepts work and the fixture lists no async entry of it"),
            );
            continue;
        };
        for outcome in ["done", "failed", "timeout"] {
            if !asynchronous.outcomes.iter().any(|listed| listed == outcome) {
                missing(
                    ctx,
                    ID,
                    format!("{op}: the fixture's worker does not support the outcome {outcome}"),
                );
            }
        }
        let monitor = ctx
            .op(&op)
            .and_then(|doc| doc["async"]["monitor"].as_str())
            .unwrap_or_default()
            .to_string();
        let monitor_arguments = ctx.arguments(&monitor);
        for (at, outcome) in asynchronous.outcomes.iter().enumerate() {
            let start = ctx.send(
                &Request::new(op.clone(), asynchronous.start.arguments.clone())
                    .with_env(&asynchronous.worker, outcome),
            )?;
            ctx.keep(&start);
            if !ctx.listed_ok(ID, &start) {
                continue;
            }
            if start.meta()["work"]["state"] != "working" || !start.meta()["work"]["id"].is_string()
            {
                ctx.fail_at(
                    ID,
                    &start,
                    "an accepted answer carries meta.work with state working and an id",
                );
            }
            let Some(step) = start.next(0).filter(|step| {
                step.operation == monitor && step.arguments.get("wait") == Some(&Value::Bool(true))
            }) else {
                ctx.fail_at(
                    ID,
                    &start,
                    "meta.next[0] of an accepted answer is not the monitor step with wait: true",
                );
                continue;
            };
            let mut wait = Request::step(&step).with_env(&asynchronous.worker, outcome);
            if outcome == "timeout"
                && !step.arguments.contains_key("timeout")
                && takes(&monitor_arguments, "timeout")
            {
                wait = wait.with("timeout", json!("1s"));
            }
            let ended = ctx.send_after(&start, &wait)?;
            let envelope = ended.envelope().cloned().unwrap_or_default();
            let state = &envelope["meta"]["work"]["state"];
            let problem = match outcome.as_str() {
                "done" => (!ended.succeeded() || state != "done")
                    .then_some("a wait for done work succeeds with state done"),
                "failed" => (ended.ok() != Some(false) || ended.refused() || state != "failed")
                    .then_some("a wait for failed work is a failure that ran, state failed"),
                _ => {
                    let same = ended
                        .next(0)
                        .is_some_and(|next| next.operation == step.operation);
                    (ended.ok() != Some(false) || ended.refused() || envelope["error"]["retryable"] != true || state != "working" || !same)
                        .then_some("a wait that runs out of time is a retryable failure that ran, state working, the same step next")
                }
            };
            if let Some(problem) = problem {
                ctx.fail_at(
                    ID,
                    &ended,
                    format!("{problem}; it answered {}", ended.outcome_words()),
                );
            }
            if at > 0 {
                continue;
            }
            let read = ctx.send_after(
                &start,
                &Request::step(&step)
                    .without("wait")
                    .with_env(&asynchronous.worker, outcome),
            )?;
            if !read.succeeded() || !read.meta()["work"].is_object() {
                ctx.fail_at(
                    ID,
                    &read,
                    format!(
                        "the monitor without wait answered {}, not a success with meta.work",
                        read.outcome_words()
                    ),
                );
            }
            let required: Vec<String> = monitor_arguments
                .iter()
                .filter(|argument| atip::catalog::is_required(argument))
                .map(|argument| atip::catalog::name_of(argument).to_string())
                .collect();
            if let [work_id] = required.as_slice() {
                let named = |id: &str| {
                    Request::step(&step)
                        .without("wait")
                        .with(work_id, json!(id))
                };
                let mut unknown = ctx.send(&named("nosuch-xyz"))?;
                // a tool whose ids have a form refuses another form as input: then an id of the form it gave, with
                // enough of it changed to be no neighbour of a counted one
                if unknown.code() == Some("INPUT_INVALID")
                    && let Some(id) = step
                        .arguments
                        .get(work_id)
                        .and_then(Value::as_str)
                        .and_then(|id| beside(id, 8))
                {
                    unknown = ctx.send(&named(&id))?;
                }
                let not_found = unknown
                    .code()
                    .and_then(atip::condition_of)
                    .is_some_and(|condition| condition == atip::Condition::NotFound);
                if !unknown.refused() || !not_found || unknown.meta().get("work").is_some() {
                    ctx.fail_at(ID, &unknown, format!("an unknown work id answered {}, not a NOT_FOUND refusal without meta.work", unknown.outcome_words()));
                }
            }
        }
    }
    Ok(())
}

/// `L2.stream`: each request of a stream operation answers `start`, events and `end` by the rules of
/// `atip::check::stream_problems` (on MCP, which has no stream frame, the `end` line's envelope), and a refusal before
/// the stream is one plain failure envelope (ATIP-0045 1, ATIP-0048 1, ATIP-0054 1.1).
pub(crate) fn stream(ctx: &mut Ctx<'_>) -> Res<()> {
    const ID: &str = "L2.stream";
    let ops = operations_where(ctx, |op, _| streams(op));
    if ops.is_empty() {
        ctx.set(ID, CheckResult::Unsupported);
        return Ok(());
    }
    let catalog = ctx.catalog.clone().unwrap_or_default();
    let covered = ctx.covered();
    for op in ops {
        if ctx.fixture.is_not_run(&op) {
            ctx.skip(ID, format!("{op}: stream: notRun"));
            continue;
        }
        let Some((_, base)) = covered.iter().find(|(id, _)| *id == op).cloned() else {
            missing(
                ctx,
                ID,
                format!("{op} streams and the fixture lists no request of it"),
            );
            continue;
        };
        let answer = ctx.send(&Request::new(op.clone(), base.clone()))?;
        if ctx.binding == atip::Binding::Mcp {
            // MCP has no stream frame: the result is the `end` line's envelope, the events are progress notifications
            // (ATIP-0054 1), which `L2.mcp-progress` owns.
            if ctx.listed_ok(ID, &answer) {
                ctx.judged(ID);
            }
        } else if !answer.is_stream() {
            if ctx.listed_ok(ID, &answer) {
                ctx.fail_at(ID, &answer, "a stream operation answered no stream");
            }
        } else {
            for problem in
                atip::check::stream_problems(&catalog, &answer.documents, answer.request().as_ref())
            {
                ctx.fail_at(ID, &answer, problem);
            }
        }
        let refused = ctx.send(
            &Request::new(op, base)
                .with("bogusXyz", json!(1))
                .must_refuse(),
        )?;
        if refused.is_stream() || !refused.refused() {
            ctx.fail_at(
                ID,
                &refused,
                format!(
                    "a refusal before the stream answered {}",
                    refused.outcome_words()
                ),
            );
        }
    }
    Ok(())
}

/// The events a stream answered, each with its `id`: the `event` lines' `data`; on MCP the message of each progress
/// notification, which carries no `id` (ATIP-0054 1.2).
fn events(answer: &Answer) -> Vec<(Option<&str>, &Value)> {
    match answer.mcp() {
        Some(exchange) => exchange
            .progress()
            .into_iter()
            .map(|note| (None, &note["params"]["message"]))
            .collect(),
        None => answer
            .documents
            .iter()
            .filter(|line| line["type"] == "event")
            .map(|line| (line["id"].as_str(), &line["data"]))
            .collect(),
    }
}

/// `L2.stream-resume`: a stream operation that declares `cursor` refuses one it never gave with `CURSOR_INVALID` before
/// any event, and goes on after the event whose `id` it is given as `cursor`. MCP carries no event id: there the stream
/// goes on from the `meta.page.nextCursor` of two events (ATIP-0045 1.4).
pub(crate) fn stream_resume(ctx: &mut Ctx<'_>) -> Res<()> {
    const ID: &str = "L2.stream-resume";
    let ops = operations_where(ctx, resumable);
    if ops.is_empty() {
        ctx.set(ID, CheckResult::Unsupported);
        return Ok(());
    }
    let mcp = ctx.binding == atip::Binding::Mcp;
    for op in ops {
        if ctx.fixture.is_not_run(&op) {
            ctx.skip(ID, format!("{op}: stream: notRun"));
            continue;
        }
        let Some(invocation) = ctx.fixture.entries(&op).ok.first().cloned() else {
            missing(
                ctx,
                ID,
                format!("{op} resumes a stream and the fixture lists no ok request of it"),
            );
            continue;
        };
        let mut request = Request::new(op.clone(), invocation.arguments);
        if mcp {
            request = request.with_progress();
        }
        let unknown = ctx.send(
            &request
                .clone()
                .with("cursor", json!("atip-check-unknown-cursor"))
                .must_refuse(),
        )?;
        if unknown.code() != Some("CURSOR_INVALID")
            || !unknown.refused()
            || unknown.is_stream()
            || !events(&unknown).is_empty()
        {
            ctx.fail_at(
                ID,
                &unknown,
                format!(
                    "an unknown cursor answered {}, not a CURSOR_INVALID refusal before the stream",
                    unknown.outcome_words()
                ),
            );
        }
        let first = ctx.send(&request)?;
        // a stream that was cut off without its end line is `L2.stream`'s
        if first.is_stream() && first.envelope().is_none() {
            continue;
        }
        ctx.keep(&first);
        if !ctx.listed_ok(ID, &first) {
            continue;
        }
        let all = events(&first);
        // what the resumed stream starts after, and the cursor it is asked with
        let (at, cursor) = if mcp {
            if all.len() < 2 || !takes(&ctx.arguments(&op), "limit") {
                ctx.note(
                    ID,
                    format!("{op}: resuming was not tried: it needs two events and limit"),
                );
                continue;
            }
            let two = ctx.send_after(&first, &request.clone().with("limit", json!(2)))?;
            let Some(cursor) = two.meta()["page"]["nextCursor"].as_str() else {
                if all.len() > 2 {
                    ctx.fail_at(
                        ID,
                        &two,
                        "a stream bounded by limit 2 answered no meta.page.nextCursor to go on from",
                    );
                }
                continue;
            };
            (1, cursor.to_string())
        } else {
            let Some((at, cursor)) = all
                .iter()
                .enumerate()
                .filter_map(|(at, (id, _))| id.map(|id| (at, id)))
                .nth(1)
            else {
                ctx.note(
                    ID,
                    format!(
                        "{op}: resuming was not tried: the stream has not two events with an id"
                    ),
                );
                continue;
            };
            (at, cursor.to_string())
        };
        let resumed = ctx.send_after(&first, &request.with("cursor", Value::String(cursor)))?;
        let expected = all.get(at + 1).map(|(_, data)| *data);
        if !resumed.succeeded() || events(&resumed).first().map(|(_, data)| *data) != expected {
            ctx.fail_at(
                ID,
                &resumed,
                format!(
                    "resuming after event {} answered {}, not the stream from the event after it",
                    at + 1,
                    resumed.outcome_words()
                ),
            );
        }
    }
    Ok(())
}
