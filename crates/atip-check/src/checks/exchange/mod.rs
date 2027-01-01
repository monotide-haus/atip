//! The checks of the exchanges built on the envelope (ATIP-0008, ATIP-0021, ATIP-0026, ATIP-0028 to ATIP-0032, ATIP-0041 to ATIP-0046): steps, paging, field selection, preview and
//! commit, dry run, idempotency, accepted work, streams, the guide, search and the effects of what changes nothing.

mod destructive;
mod idempotency;
mod reading;
mod skills;
mod work;

use destructive::{destructive, destructive_key};
use idempotency::{dry_run, dry_run_key, idempotency, idempotency_key};
use reading::{effects, fields, included, paging, search, steps};
use serde_json::Value;
use skills::skills;
use work::{stream, stream_resume, work};

use super::{Ctx, Res};
use crate::driver::{Answer, Request};
use crate::glob;
use crate::report::{CheckResult, Detail};

pub(crate) use idempotency::repeats_data;

/// Runs the checks of this module.
pub fn run(ctx: &mut Ctx<'_>) -> Res<()> {
    if !ctx.deep {
        return Ok(());
    }
    // its requests are the fixture's, so it needs no catalog
    if ctx.begins("L0.unverifiable") {
        unverifiable(ctx)?;
    }
    if ctx.catalog.is_none() {
        return Ok(());
    }
    if ctx.begins("L1.steps") {
        steps(ctx)?;
    }
    if ctx.begins("L1.paging") {
        paging(ctx)?;
    }
    if ctx.begins("L1.fields") {
        fields(ctx)?;
    }
    if ctx.begins("L1.included") {
        included(ctx)?;
    }
    if ctx.begins_any(&[
        "L2.destructive-preview",
        "L2.destructive-stale",
        "L2.destructive-half",
        "L2.destructive-commit",
    ]) {
        destructive(ctx)?;
    }
    if ctx.begins(DESTRUCTIVE_KEY) {
        destructive_key(ctx)?;
    }
    if ctx.begins("L2.dry-run") {
        dry_run(ctx)?;
    }
    if ctx.begins("L2.dry-run-key") {
        dry_run_key(ctx)?;
    }
    if ctx.begins("L1.idempotency") {
        idempotency(ctx)?;
    }
    if ctx.begins("L2.idempotency-key") {
        idempotency_key(ctx)?;
    }
    if ctx.begins("L2.work") {
        work(ctx)?;
    }
    if ctx.begins("L2.stream") {
        stream(ctx)?;
    }
    if ctx.begins("L2.stream-resume") {
        stream_resume(ctx)?;
    }
    if ctx.begins_any(&["L2.skills", "L2.guide-commands"]) {
        skills(ctx)?;
    }
    if ctx.begins("L1.search") {
        search(ctx)?;
    }
    if ctx.begins("L0.effects") {
        effects(ctx)?;
    }
    Ok(())
}

fn missing(ctx: &mut Ctx<'_>, id: &'static str, message: impl Into<String>) {
    ctx.unprovided(id, Detail::new("missing-fixture-entry", message));
}

/// The ids of the operations whose document satisfies `keep`.
fn operations_where(ctx: &Ctx<'_>, keep: impl Fn(&Value, &[Value]) -> bool) -> Vec<String> {
    ctx.operation_ids()
        .into_iter()
        .filter(|id| ctx.op(id).is_some_and(|op| keep(op, &ctx.arguments(id))))
        .collect()
}

fn takes(arguments: &[Value], name: &str) -> bool {
    arguments
        .iter()
        .any(|argument| atip::catalog::name_of(argument) == name)
}

fn commits_with_key(op: &Value, arguments: &[Value]) -> bool {
    op["effect"] == "destructive" && takes(arguments, "idempotencyKey")
}

const DESTRUCTIVE_KEY: &str = "L2.destructive-key";

/// Static fixture-coverage checks for exchange MUSTs: reports every `unprovided` gap from the
/// catalog and fixture alone without sending operation requests (issue #180).
pub(crate) fn check_static(ctx: &mut Ctx<'_>) {
    if ctx.runs("L2.destructive-preview") {
        const IDS: [&str; 4] = [
            "L2.destructive-preview",
            "L2.destructive-stale",
            "L2.destructive-half",
            "L2.destructive-commit",
        ];
        let ops = operations_where(ctx, |op, _| op["effect"] == "destructive");
        if ops.is_empty() {
            for id in IDS {
                ctx.set(id, CheckResult::Unsupported);
            }
        } else {
            for op in ops {
                if ctx.fixture.entries(&op).preview.is_empty() {
                    for id in IDS {
                        missing(
                            ctx,
                            id,
                            format!("{op} is destructive and the fixture lists no preview of it"),
                        );
                    }
                }
            }
        }
    }
    if ctx.runs(DESTRUCTIVE_KEY) {
        let ops = operations_where(ctx, commits_with_key);
        if ops.is_empty() {
            ctx.set(DESTRUCTIVE_KEY, CheckResult::Unsupported);
        } else {
            for op in ops {
                if ctx.fixture.entries(&op).preview.is_empty() {
                    missing(
                        ctx,
                        DESTRUCTIVE_KEY,
                        format!("{op} is destructive and the fixture lists no preview of it"),
                    );
                }
            }
        }
    }
    if ctx.runs("L2.dry-run") {
        const ID: &str = "L2.dry-run";
        let ops = operations_where(ctx, |_, arguments| takes(arguments, "dryRun"));
        if ops.is_empty() {
            ctx.set(ID, CheckResult::Unsupported);
        } else {
            for op in ops {
                if listed_request(ctx, &op).is_none() {
                    missing(
                        ctx,
                        ID,
                        format!("{op} takes dryRun and the fixture lists no request of it"),
                    );
                }
            }
        }
    }
    if ctx.runs("L2.dry-run-key") {
        const ID: &str = "L2.dry-run-key";
        let ops = operations_where(ctx, takes_dry_run_and_key);
        if ops.is_empty() {
            ctx.set(ID, CheckResult::Unsupported);
        } else {
            for op in ops {
                if listed_request(ctx, &op).is_none() {
                    missing(
                        ctx,
                        ID,
                        format!(
                            "{op} takes dryRun and idempotencyKey and the fixture lists no request of it"
                        ),
                    );
                }
            }
        }
    }
    if ctx.runs("L2.idempotency-key") {
        const ID: &str = "L2.idempotency-key";
        let ops = operations_where(ctx, works_with_key);
        if ops.is_empty() {
            ctx.set(ID, CheckResult::Unsupported);
        } else {
            for op in ops {
                if listed_request(ctx, &op).is_none() {
                    missing(
                        ctx,
                        ID,
                        format!("{op} takes idempotencyKey and the fixture lists no request of it"),
                    );
                }
            }
        }
    }
    if ctx.runs("L2.work") {
        const ID: &str = "L2.work";
        let ops = operations_where(ctx, |op, _| op["async"]["monitor"].is_string());
        if ops.is_empty() {
            ctx.set(ID, CheckResult::Unsupported);
        } else {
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
                            format!(
                                "{op}: the fixture's worker does not support the outcome {outcome}"
                            ),
                        );
                    }
                }
            }
        }
    }
    if ctx.runs("L2.stream") {
        const ID: &str = "L2.stream";
        let ops = operations_where(ctx, |op, _| streams(op));
        if ops.is_empty() {
            ctx.set(ID, CheckResult::Unsupported);
        } else {
            let covered = ctx.covered();
            for op in ops {
                if ctx.fixture.is_not_run(&op) {
                    ctx.skip(ID, format!("{op}: stream: notRun"));
                    continue;
                }
                if !covered.iter().any(|(id, _)| *id == op) {
                    missing(
                        ctx,
                        ID,
                        format!("{op} streams and the fixture lists no request of it"),
                    );
                }
            }
        }
    }
    if ctx.runs("L2.stream-resume") {
        const ID: &str = "L2.stream-resume";
        let ops = operations_where(ctx, resumable);
        if ops.is_empty() {
            ctx.set(ID, CheckResult::Unsupported);
        } else {
            for op in ops {
                if ctx.fixture.is_not_run(&op) {
                    ctx.skip(ID, format!("{op}: stream: notRun"));
                } else if ctx.fixture.entries(&op).ok.is_empty() {
                    missing(
                        ctx,
                        ID,
                        format!("{op} resumes a stream and the fixture lists no ok request of it"),
                    );
                }
            }
        }
    }
}

/// The request of `op` that does its work: the start of its accepted work, whose worker ends `done`, else its first `ok`
/// request.
fn listed_request(ctx: &Ctx<'_>, op: &str) -> Option<Request> {
    let entries = ctx.fixture.entries(op);
    match (&entries.asynchronous, entries.ok.first()) {
        (Some(asynchronous), _) => Some(
            Request::new(op.to_string(), asynchronous.start.arguments.clone())
                .with_env(&asynchronous.worker, "done"),
        ),
        (None, Some(invocation)) => {
            Some(Request::new(op.to_string(), invocation.arguments.clone()))
        }
        (None, None) => None,
    }
}

/// An operation whose key the listed request can carry; the key of a destructive one is `L2.destructive-key`'s.
fn works_with_key(op: &Value, arguments: &[Value]) -> bool {
    op["effect"] != "destructive" && takes(arguments, "idempotencyKey")
}

fn takes_dry_run_and_key(_: &Value, arguments: &[Value]) -> bool {
    takes(arguments, "dryRun") && takes(arguments, "idempotencyKey")
}

/// The changes of `answer` that the operation `op` may make beside its declared effect: paths its `allowedEffects` lists
/// when its document has an `effectNote`.
fn unexplained(ctx: &Ctx<'_>, op: &str, answer: &Answer) -> Vec<String> {
    let noted = ctx.op(op).is_some_and(|doc| {
        doc["effectNote"]
            .as_str()
            .is_some_and(|note| !note.is_empty())
    });
    let allowed = &ctx.fixture.entries(op).allowed_effects;
    answer
        .changes
        .iter()
        .filter(|path| !(noted && allowed.iter().any(|pattern| glob::matches(pattern, path))))
        .cloned()
        .collect()
}

/// Whether the operation has a stream output.
fn streams(op: &Value) -> bool {
    op["outputs"]
        .as_array()
        .into_iter()
        .flatten()
        .any(|output| output["kind"] == "stream")
}

/// A stream a caller can resume: the operation declares `cursor` (ATIP-0045 1.4).
fn resumable(op: &Value, arguments: &[Value]) -> bool {
    streams(op) && takes(arguments, "cursor")
}

/// `L0.unverifiable`: a check that could examine nothing in its scope does not succeed: each `emptyScope` request of
/// the fixture is `UNVERIFIABLE`, `refused: false` (ATIP-0002 3.3).
fn unverifiable(ctx: &mut Ctx<'_>) -> Res<()> {
    const ID: &str = "L0.unverifiable";
    let fixture = ctx.fixture;
    if fixture
        .operations
        .values()
        .all(|entries| entries.empty_scope.is_empty())
    {
        ctx.set(ID, CheckResult::Unsupported);
        return Ok(());
    }
    let part = ctx.operation_ids();
    for (op, entries) in &fixture.operations {
        if !part.contains(op) {
            continue;
        }
        if fixture.is_not_run(op) && !entries.empty_scope.is_empty() {
            ctx.skip(ID, format!("{op}: emptyScope: notRun"));
            continue;
        }
        for invocation in &entries.empty_scope {
            let answer = ctx.send(&Request::new(op.clone(), invocation.arguments.clone()))?;
            if answer.code() != Some("UNVERIFIABLE") || answer.refused() {
                ctx.fail_at(
                    ID,
                    &answer,
                    format!(
                        "a check of a scope that holds nothing answered {}, not UNVERIFIABLE with refused: false",
                        answer.outcome_words()
                    ),
                );
            }
        }
    }
    Ok(())
}
