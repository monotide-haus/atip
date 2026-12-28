//! The checks of a batch: items, keys and the report.

use serde_json::{Map, Value, json};

use super::send_calls;
use crate::checks::exchange::repeats_data;
use crate::checks::{Ctx, Res};
use crate::driver::Answer;
use crate::exec::Call;
use crate::report::{CheckResult, Detail};

/// The arguments of `arguments` a batch item holds: no control argument (ATIP-0019 4.2).
fn item(arguments: &Map<String, Value>) -> Value {
    Value::Object(
        arguments
            .iter()
            .filter(|(name, _)| !atip::step::is_control(name))
            .map(|(k, v)| (k.clone(), v.clone()))
            .collect(),
    )
}

/// The call of operation `id` with the batch `items`.
fn batch_call(id: &str, items: &Value) -> Call {
    let mut words: Vec<String> = atip::id::words(id).map(str::to_string).collect();
    words.push(format!("--input={items}"));
    words.push("--json".to_string());
    Call::new(words)
}

/// The operations that take a batch whose elements carry an `idempotencyKey` of their own.
pub(crate) fn keyed_batch_operations(ctx: &Ctx<'_>) -> Vec<String> {
    ctx.operation_ids()
        .into_iter()
        .filter(|id| {
            ctx.op(id).is_some_and(|op| op["input"]["batch"] == true)
                && ctx
                    .arguments(id)
                    .iter()
                    .any(|argument| atip::catalog::name_of(argument) == "idempotencyKey")
        })
        .collect()
}

pub(crate) fn no_keyed_batches(ctx: &mut Ctx<'_>, id: &str) {
    ctx.unprovided(
        "L2.idempotency-key",
        Detail::new(
            "missing-fixture-entry",
            format!(
                "{id} takes a batch and idempotencyKey and the fixture lists no keyedBatches of it"
            ),
        ),
    );
}

/// The items of a batch report.
fn report_items(answer: &Answer) -> &[Value] {
    answer
        .data()
        .and_then(|data| data["items"].as_array())
        .map_or(&[], Vec::as_slice)
}

/// `L2.idempotency-key`, its batches: each `keyedBatches` entry of the fixture is sent twice, and the second run reports
/// every item with the `status` and `data` of the first and makes no new effect (ATIP-0047 2.5).
pub(crate) fn keyed_batches(ctx: &mut Ctx<'_>) -> Res<()> {
    const ID: &str = "L2.idempotency-key";
    let fixture = ctx.fixture;
    for id in keyed_batch_operations(ctx) {
        if fixture.is_not_run(&id) {
            ctx.skip(ID, format!("{id}: keyedBatches: notRun"));
            continue;
        }
        let batches = &fixture.entries(&id).keyed_batches;
        if batches.is_empty() {
            no_keyed_batches(ctx, &id);
        }
        for batch in batches {
            let call = batch_call(&id, &Value::Array(batch.clone()));
            let first = ctx.cli().run(&call)?;
            ctx.seen(&first);
            if !ctx.listed_ok(ID, &first) {
                continue;
            }
            ctx.keep(&first);
            let again = ctx.cli().run_after(&first, &call.measured())?;
            ctx.seen(&again);
            let catalog = ctx.catalog.clone().unwrap_or_default();
            let (reported, repeated) = (report_items(&first), report_items(&again));
            if !again.succeeded()
                || reported.len() != repeated.len()
                || reported.iter().zip(repeated).any(|(one, other)| {
                    one["status"] != other["status"]
                        || !repeats_data(&catalog, &id, &one["data"], &other["data"])
                })
            {
                ctx.fail_at(
                    ID,
                    &again,
                    format!(
                        "the keyed batch sent again answered {}, not the status and data of each item of its first run",
                        again.outcome_words()
                    ),
                );
            } else if !again.changes.is_empty() {
                ctx.fail_at(
                    ID,
                    &again,
                    format!(
                        "the keyed batch sent again changed {}",
                        again.changes.join(", ")
                    ),
                );
            }
        }
    }
    Ok(())
}

/// `L2.batch`: a batch of one `ok` request succeeds with its item written or unchanged (the same request twice would
/// ask a create to succeed twice); a batch whose last item breaks a
/// stateless check is refused at `/<index>/…` with no `data`; a batch whose last element is not an object is refused
/// with `NOT_OBJECT` at `/<index>` of that element; a batch the fixture expects to stop at an item fails with
/// `BATCH_INCOMPLETE` at `/<index>` and the items' statuses (ATIP-0047 1.2, 2).
pub(crate) fn batch(ctx: &mut Ctx<'_>) -> Res<()> {
    const ID: &str = "L2.batch";
    let ops: Vec<String> = ctx
        .operation_ids()
        .into_iter()
        .filter(|id| ctx.op(id).is_some_and(|op| op["input"]["batch"] == true))
        .collect();
    if ops.is_empty() {
        ctx.set(ID, CheckResult::Unsupported);
        return Ok(());
    }
    for id in ops {
        let entries = ctx.fixture.entries(&id).clone();
        let Some(invocation) = entries.ok.first() else {
            ctx.unprovided(
                ID,
                Detail::new(
                    "missing-fixture-entry",
                    format!("{id} takes a batch and the fixture lists no ok request of it"),
                ),
            );
            continue;
        };
        let one = item(&invocation.arguments);
        let mut bad = one.clone();
        bad["bogusXyz"] = json!(1);
        let call = |items: &Value| batch_call(&id, items);
        let mut calls = vec![
            call(&json!([one.clone()])),
            call(&json!([one.clone(), bad])),
            call(&json!([one, 3])),
        ];
        calls.extend(
            entries
                .batch_fails_at
                .iter()
                .map(|case| call(&Value::Array(case.input.clone()))),
        );
        let answers = send_calls(ctx, &calls)?;
        let statuses = |answer: &Answer| -> Vec<String> {
            answer
                .data()
                .and_then(|data| data["items"].as_array())
                .into_iter()
                .flatten()
                .map(|item| item["status"].as_str().unwrap_or_default().to_string())
                .collect()
        };
        let all = statuses(&answers[0]);
        if !answers[0].succeeded()
            || all.len() != 1
            || all
                .iter()
                .any(|status| status != "written" && status != "unchanged")
        {
            ctx.fail_at(
                ID,
                &answers[0],
                format!(
                    "a batch of one ok request answered {} with statuses {all:?}",
                    answers[0].outcome_words()
                ),
            );
        }
        if !answers[1].refused()
            || !answers[1]
                .field()
                .is_some_and(|field| field.starts_with("/1/"))
            || answers[1].data().is_some()
        {
            ctx.fail_at(ID, &answers[1], format!("a batch whose last item breaks a stateless check answered {}, not a refusal at /1/…", answers[1].outcome_words()));
        }
        if answers[2].code() != Some("INPUT_INVALID")
            || answers[2]
                .reason()
                .is_some_and(|reason| reason != "NOT_OBJECT")
            || !answers[2].refused()
            || answers[2].field() != Some("/1")
            || answers[2].data().is_some()
        {
            ctx.fail_at(ID, &answers[2], format!("a batch whose last element is not an object answered {}, not a refusal NOT_OBJECT at /1", answers[2].outcome_words()));
        }
        if entries.batch_fails_at.is_empty() {
            ctx.unprovided(
                ID,
                Detail::new(
                    "missing-fixture-entry",
                    format!("{id}: the fixture lists no batchFailsAt"),
                ),
            );
        }
        for (case, answer) in entries.batch_fails_at.iter().zip(&answers[3..]) {
            let expected: Vec<&str> = (0..case.input.len())
                .map(|at| match at.cmp(&case.index) {
                    std::cmp::Ordering::Less => "done",
                    std::cmp::Ordering::Equal => "failed",
                    std::cmp::Ordering::Greater => "skipped",
                })
                .collect();
            let got = statuses(answer);
            let fits = got.len() == expected.len()
                && got
                    .iter()
                    .zip(&expected)
                    .all(|(got, expected)| match *expected {
                        "done" => got == "written" || got == "unchanged",
                        other => got == other,
                    });
            let field = format!("/{}", case.index);
            if answer.code() != Some("BATCH_INCOMPLETE")
                || answer.field() != Some(field.as_str())
                || !fits
            {
                ctx.fail_at(
                    ID,
                    answer,
                    format!(
                        "a batch that stops at item {} answered {} with statuses {got:?}",
                        case.index,
                        answer.outcome_words()
                    ),
                );
            }
        }
    }
    Ok(())
}
