//! The checks of a destructive operation: its preview, its plan digest and its commit, with and without a key.

use std::path::{Component, Path};
use std::rc::Rc;

use serde_json::{Value, json};

use super::idempotency::{answer_one, returns_first};
use super::{DESTRUCTIVE_KEY, commits_with_key, missing, operations_where};
use crate::checks::{Ctx, Res};
use crate::driver::{Answer, Request};
use crate::report::CheckResult;

/// `L2.destructive-*`: each preview of a destructive operation answers its plan and changes nothing; its commit step with
/// a digest changed by one character is `PLAN_STALE` leading with the preview; half a commit is refused; the commit step
/// commits and the effects happen (ATIP-0041 1). Where the operation remembers the plan it showed (`planMemory`,
/// ATIP-0041 1.6) the step may leave the digest out, a preview writes its note and nothing else, and on the CLI
/// [`remembered_commits`] probes who may commit without a digest.
pub(crate) fn destructive(ctx: &mut Ctx<'_>) -> Res<()> {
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
        return Ok(());
    }
    for op in ops {
        let memory = ctx.op(&op).map(|document| &document["planMemory"]);
        let remembers = memory.is_some_and(Value::is_object);
        let directory = memory
            .and_then(|memory| memory["directory"].as_str())
            .map(str::to_string);
        let notes = match &directory {
            Some(directory) if ctx.binding == atip::Binding::Cli => {
                scratch_directory(directory, ctx.cli().scratch())
            }
            _ => None,
        };
        let previews = ctx.fixture.entries(&op).preview.clone();
        if previews.is_empty() {
            for id in IDS {
                missing(
                    ctx,
                    id,
                    format!("{op} is destructive and the fixture lists no preview of it"),
                );
            }
            continue;
        }
        for invocation in previews {
            let request = Request::new(op.clone(), invocation.arguments);
            let preview = ctx.send(&request.clone().measured())?;
            ctx.keep(&preview);
            if !ctx.listed_ok(IDS[0], &preview) {
                for id in &IDS[1..] {
                    missing(ctx, id, format!("the preview of {op} did not succeed"));
                }
                continue;
            }
            let data = preview.data().cloned().unwrap_or_default();
            // an MCP server that knows the party may show no digest (ATIP-0041 1.7)
            let unnamed = ctx.binding == atip::Binding::Mcp
                && remembers
                && data.get("planDigest").is_none()
                && preview
                    .next(0)
                    .is_some_and(|step| !step.arguments.contains_key("planDigest"));
            if data["committed"] != false
                || (!unnamed && !data["planDigest"].is_string())
                || !data["effects"].is_array()
            {
                ctx.fail_at(
                    IDS[0],
                    &preview,
                    "a preview answers committed false, a planDigest and its effects",
                );
            }
            let written = beyond_notes(&preview.changes, notes.as_deref());
            if !written.is_empty() {
                ctx.fail_at(
                    IDS[0],
                    &preview,
                    format!("the preview changed {}", written.join(", ")),
                );
            }
            let Some(commit) = preview.next(0).filter(|step| {
                step.operation == op
                    && step.arguments.get("commit") == Some(&Value::Bool(true))
                    && match step.arguments.get("planDigest") {
                        // the party was named by the server's host, and its note holds this plan
                        None => remembers,
                        given => given == data.get("planDigest"),
                    }
            }) else {
                ctx.fail_at(
                    IDS[0],
                    &preview,
                    "meta.next[0] is not the commit step with the previewed planDigest",
                );
                continue;
            };
            // where none is shown, the probes of a given digest make one up: a given digest still wins
            let digest = data["planDigest"].as_str().unwrap_or("sha256:0");
            let stale = stale_digest(digest);
            let refused = ctx.send(
                &Request::step(&commit)
                    .with("planDigest", json!(stale))
                    .must_refuse(),
            )?;
            let leads = refused.next(0).is_some_and(|step| {
                step.operation == op
                    && !step.arguments.contains_key("commit")
                    && !step.arguments.contains_key("planDigest")
            });
            if refused.code() != Some("PLAN_STALE")
                || refused.field() != Some("/planDigest")
                || !leads
            {
                ctx.fail_at(
                    IDS[1],
                    &refused,
                    format!("a digest changed by one character answered {}, not PLAN_STALE at /planDigest leading with the preview", refused.outcome_words()),
                );
            }
            let unshown = request.clone().with("commit", json!(true));
            let halves = ctx.send_many(&[
                // a server that remembers may hold a note of a preview it answered before: this one needs its own
                if remembers {
                    unshown
                } else {
                    unshown.must_refuse()
                },
                request
                    .clone()
                    .with("planDigest", json!(digest))
                    .must_refuse(),
            ])?;
            for half in halves {
                let at = half
                    .field()
                    .is_some_and(|field| field == "/commit" || field == "/planDigest");
                if !half.refused() || !at {
                    ctx.fail_at(
                        IDS[2],
                        &half,
                        format!(
                            "half a commit answered {}, not a refusal at /commit or /planDigest",
                            half.outcome_words()
                        ),
                    );
                }
            }
            let committed = ctx.send_after(&preview, &Request::step(&commit).measured())?;
            if !has_committed(&committed) {
                ctx.fail_at(
                    IDS[3],
                    &committed,
                    format!(
                        "the commit step answered {}, not committed: true",
                        committed.outcome_words()
                    ),
                );
            } else if beyond_notes(&committed.changes, notes.as_deref()).is_empty() {
                // The effects may live where no snapshot reaches (a server's memory, a database): the plan the same
                // preview answers after the commit is then the evidence that the commit did something. So is a member the
                // preview did not have (an id, a receipt): the plan of a request to a remote service covers no state that
                // the commit changes.
                let again = ctx.send_after(
                    &preview,
                    &Request::new(op.clone(), preview.arguments.clone()),
                )?;
                let replanned = again.data().is_some_and(|after| {
                    if unnamed {
                        *after != data
                    } else {
                        after["planDigest"] != data["planDigest"]
                    }
                });
                let receipt = committed
                    .data()
                    .and_then(Value::as_object)
                    .and_then(|made| {
                        made.keys()
                            .find(|member| *member != "planDigest" && data.get(member).is_none())
                    })
                    .cloned();
                if !replanned {
                    if let Some(member) = receipt {
                        ctx.note(
                            IDS[3],
                            format!("{op} answers the same plan after its commit, whose data names what it made at /{member}: the commit is taken at its word"),
                        );
                    } else if unnamed && again.data().is_some() {
                        // nothing the run sees tells a commit that did nothing from one that changed the digest alone
                        ctx.note(
                            IDS[3],
                            format!("{op} shows no digest: the commit is taken at its word"),
                        );
                    } else {
                        ctx.fail_at(
                            IDS[3],
                            &committed,
                            "the commit changed no file and the same preview after it answers the same plan",
                        );
                    }
                }
            }
            if remembers && ctx.binding == atip::Binding::Cli {
                // notes under `.git/` need a repository, and the tool does not make one (ATIP-0041 1.6)
                let homeless =
                    directory.as_deref().is_some_and(under_git) && !ctx.cli().in_repository();
                match (
                    ctx.fixture.session_env.clone(),
                    &directory,
                    notes.as_deref(),
                ) {
                    (None, ..) => missing(
                        ctx,
                        IDS[2],
                        format!("{op} declares planMemory and the fixture names no sessionEnv"),
                    ),
                    (Some(_), Some(directory), None) => missing(
                        ctx,
                        IDS[2],
                        format!(
                            "{op} keeps its notes in {directory}, outside the run's scratch tree"
                        ),
                    ),
                    (Some(_), Some(directory), _) if homeless => missing(
                        ctx,
                        IDS[2],
                        format!(
                            "{op} keeps its notes in {directory}, and the fixture makes no repository to hold them"
                        ),
                    ),
                    (Some(variable), _, notes) => {
                        remembered_commits(ctx, &request, &variable, notes)?;
                    }
                }
            }
        }
    }
    Ok(())
}

/// Whether the answer refused a commit that no plan shown to its caller covers (ATIP-0041 1.6).
fn refused_unshown(ctx: &mut Ctx<'_>, answer: &Answer, what: &str) {
    if !answer.refused() || answer.field() != Some("/planDigest") {
        ctx.fail_at(
            "L2.destructive-half",
            answer,
            format!(
                "a commit without planDigest {what} answered {}, not a refusal at /planDigest",
                answer.outcome_words()
            ),
        );
    }
}

/// `planMemory` on the CLI (ATIP-0041 1.6), each party named by `variable`, in one copy: the party a preview was shown to
/// commits without the digest, once; a party that was shown none, and a caller of no party, cannot; and the commit of a
/// plan another party has carried out since is stale.
fn remembered_commits(
    ctx: &mut Ctx<'_>,
    request: &Request,
    variable: &str,
    notes: Option<&str>,
) -> Res<()> {
    // a key would answer the second commit from the first: the probes are of the note alone
    let mut request = request.clone();
    request.arguments.remove("idempotencyKey");
    let of = |party: &str| request.clone().with_env(variable, party).measured();
    let commits = |request: Request| request.with("commit", json!(true));
    let first = of("atip-check-1");
    let second = of("atip-check-2");

    let unshown = ctx.send(&commits(first.clone()))?;
    refused_unshown(ctx, &unshown, "before any preview");
    let preview = ctx.send(&first)?;
    ctx.keep(&preview);
    if !ctx.listed_ok("L2.destructive-commit", &preview) {
        return Ok(());
    }
    let written = beyond_notes(&preview.changes, notes);
    if !written.is_empty() {
        ctx.fail_at(
            "L2.destructive-preview",
            &preview,
            format!("the preview changed {}", written.join(", ")),
        );
    }
    if preview
        .next(0)
        .is_none_or(|step| step.arguments.contains_key("planDigest"))
    {
        ctx.fail_at(
            "L2.destructive-preview",
            &preview,
            "the commit step of a preview shown to a named party leaves planDigest out (ATIP-0041 1.6)",
        );
    }
    for (caller, what) in [
        (second.clone(), "by another party than the preview's"),
        (request.clone().measured(), "by a caller of no party"),
    ] {
        let answer = ctx.send_after(&preview, &commits(caller))?;
        refused_unshown(ctx, &answer, what);
    }
    let shown = ctx.send_after(&preview, &second)?;
    if !ctx.listed_ok("L2.destructive-commit", &shown) {
        return Ok(());
    }
    let committed = ctx.send_after(&preview, &commits(second.clone()))?;
    if !has_committed(&committed) {
        ctx.fail_at(
            "L2.destructive-commit",
            &committed,
            format!(
                "a commit without planDigest after its party's preview answered {}, not committed: true",
                committed.outcome_words()
            ),
        );
        return Ok(());
    }
    let again = ctx.send_after(&preview, &commits(second))?;
    refused_unshown(ctx, &again, "a second time on one preview");
    // the first party was shown the plan before that commit: stale, where the commit changed it
    let now = ctx.send_after(&preview, &of("atip-check-3"))?;
    if now.data().is_some() && plan_digest(&now) != plan_digest(&preview) {
        let stale = ctx.send_after(&preview, &commits(first))?;
        if stale.code() != Some("PLAN_STALE") || stale.field() != Some("/commit") {
            ctx.fail_at(
                "L2.destructive-stale",
                &stale,
                format!(
                    "a commit without planDigest of a plan that is gone answered {}, not PLAN_STALE at /commit",
                    stale.outcome_words()
                ),
            );
        }
    }
    Ok(())
}

/// Whether `planMemory.directory` lies in the git directory of the repository around the directory the tool runs in
/// (ATIP-0041 1.6).
fn under_git(directory: &str) -> bool {
    Path::new(directory.strip_prefix("./").unwrap_or(directory)).starts_with(".git")
}

/// `planMemory.directory` as the changes of a run spell what lies in it: under `./` where it is relative to the directory
/// the tool runs in, under `~/` where it is below the `HOME` of a copy in `scratch` (a tool that keeps its own state there
/// names it absolutely, ATIP-0022 5.1), and `None` where it lies outside the run's scratch tree.
fn scratch_directory(directory: &str, scratch: &Path) -> Option<String> {
    let path = Path::new(directory);
    let (root, inside) = if path.is_absolute() {
        // the `HOME` of the copy that answered `schema`: `<scratch>/<copy>/home`
        let mut within = path.strip_prefix(scratch).ok()?.components();
        within.next()?;
        if within.next()?.as_os_str() != "home" {
            return None;
        }
        ("~", within.as_path())
    } else {
        (".", path.strip_prefix("./").unwrap_or(path))
    };
    let names = inside
        .components()
        .map(|component| match component {
            Component::Normal(name) => name.to_str(),
            _ => None,
        })
        .collect::<Option<Vec<_>>>()?;
    (!names.is_empty()).then(|| format!("{root}/{}/", names.join("/")))
}

/// `changes` without what lies in the directory of a CLI's plan notes, the one thing a preview writes (ATIP-0041 1.6).
fn beyond_notes<'c>(changes: &'c [String], notes: Option<&str>) -> Vec<&'c str> {
    changes
        .iter()
        .map(String::as_str)
        .filter(|path| !notes.is_some_and(|notes| path.starts_with(notes)))
        .collect()
}

/// `digest` with its last character changed: the digest of a plan that is gone.
fn stale_digest(digest: &str) -> String {
    let mut stale = digest.to_string();
    let last = stale.pop().unwrap_or('0');
    stale.push(if last == '0' { '1' } else { '0' });
    stale
}

/// Whether `answer` reports a commit that was carried out.
fn has_committed(answer: &Answer) -> bool {
    answer.succeeded() && answer.data().is_some_and(|data| data["committed"] == true)
}

/// `L2.destructive-key`: the key of a destructive operation is the commit's. A preview neither reserves it nor is compared
/// with it (ATIP-0043 1 step 7) and the plan digest does not cover it (ATIP-0041 1.2), so a commit with a key follows a
/// preview with that key and a preview without one. The key then keeps the rules of ATIP-0043 1: the commit repeated
/// answers the first answer (step 3), a commit of another plan is a conflict (step 4), two commits at once run once
/// (steps 2 and 3), and a refused commit leaves the key free (step 8).
pub(crate) fn destructive_key(ctx: &mut Ctx<'_>) -> Res<()> {
    let ops = operations_where(ctx, commits_with_key);
    if ops.is_empty() {
        ctx.set(DESTRUCTIVE_KEY, CheckResult::Unsupported);
        return Ok(());
    }
    for op in ops {
        let Some(invocation) = ctx.fixture.entries(&op).preview.first().cloned() else {
            missing(
                ctx,
                DESTRUCTIVE_KEY,
                format!("{op} is destructive and the fixture lists no preview of it"),
            );
            continue;
        };
        let plain = Request::new(op, invocation.arguments);
        let keyed = plain
            .clone()
            .with("idempotencyKey", json!("atip-check-key-4"));
        keyed_commit(ctx, &plain, &keyed, "without a key")?;
        keyed_commit(ctx, &keyed, &keyed, "with the same key")?;
        commits_at_once(ctx, &plain)?;
        commit_after_refusal(ctx, &plain)?;
    }
    Ok(())
}

/// The answer of the preview `request`, in a copy kept for what follows it; `None` when it did not succeed.
fn kept_preview(ctx: &mut Ctx<'_>, request: &Request) -> Res<Option<Rc<Answer>>> {
    let preview = ctx.send(request)?;
    ctx.keep(&preview);
    Ok(ctx.listed_ok(DESTRUCTIVE_KEY, &preview).then_some(preview))
}

fn plan_digest(preview: &Answer) -> &str {
    preview
        .data()
        .and_then(|data| data["planDigest"].as_str())
        .unwrap_or_default()
}

/// The commit step of the preview `request` for the plan of `digest`, which is empty where the preview showed none: the
/// party's note then names the plan (ATIP-0041 1.7).
fn commit_of(request: &Request, digest: &str) -> Request {
    let commit = request.clone().with("commit", json!(true));
    if digest.is_empty() {
        commit
    } else {
        commit.with("planDigest", json!(digest))
    }
}

/// After the preview `previewed`, the commit of `keyed` commits, its repeat answers the first answer, a commit of another
/// plan under its key is refused as a conflict, and a preview under its key is not.
fn keyed_commit(ctx: &mut Ctx<'_>, previewed: &Request, keyed: &Request, how: &str) -> Res<()> {
    let Some(preview) = kept_preview(ctx, previewed)? else {
        return Ok(());
    };
    let digest = plan_digest(&preview);
    let commit = commit_of(keyed, digest);
    let committed = ctx.send_after(&preview, &commit)?;
    if !has_committed(&committed) {
        ctx.fail_at(
            DESTRUCTIVE_KEY,
            &committed,
            format!(
                "a commit with a key after a preview {how} answered {}, not committed: true",
                committed.outcome_words()
            ),
        );
        return Ok(());
    }
    let repeat = ctx.send_after(&preview, &commit.measured())?;
    let catalog = ctx.catalog.clone().unwrap_or_default();
    if !repeat.succeeded() || !returns_first(&catalog, &keyed.operation, &committed, &repeat) {
        ctx.fail_at(
            DESTRUCTIVE_KEY,
            &repeat,
            format!(
                "the commit repeated with its key answered {}, not the first answer",
                repeat.outcome_words()
            ),
        );
    } else if !repeat.changes.is_empty() {
        ctx.fail_at(
            DESTRUCTIVE_KEY,
            &repeat,
            format!(
                "the commit repeated with its key changed {}",
                repeat.changes.join(", ")
            ),
        );
    }
    // another digest is another payload, refused for the key before the plan is compared
    let other = ctx.send_after(&preview, &commit_of(keyed, &stale_digest(digest)))?;
    if other.code() != Some("IDEMPOTENCY_KEY_CONFLICT") || other.field() != Some("/idempotencyKey")
    {
        ctx.fail_at(
            DESTRUCTIVE_KEY,
            &other,
            format!(
                "a commit of another plan under the key of a commit answered {}, not IDEMPOTENCY_KEY_CONFLICT at /idempotencyKey",
                other.outcome_words()
            ),
        );
    }
    // the state has changed, so the preview may be refused by a precondition: only the key must not refuse it
    let again = ctx.send_after(&preview, keyed)?;
    if again.code() == Some("IDEMPOTENCY_KEY_CONFLICT") {
        ctx.fail_at(
            DESTRUCTIVE_KEY,
            &again,
            "a preview under the key of a commit was compared with the commit",
        );
    }
    Ok(())
}

/// Two commits of one plan at once with a fresh key both answer the one commit (ATIP-0043 1 steps 2 and 3).
fn commits_at_once(ctx: &mut Ctx<'_>, plain: &Request) -> Res<()> {
    // the pair joins the preview's copy: a plan may name what only that copy holds, such as a path or a time
    let Some(preview) = kept_preview(ctx, plain)? else {
        return Ok(());
    };
    let keyed = plain
        .clone()
        .with("idempotencyKey", json!("atip-check-key-5"));
    let commit = commit_of(&keyed, plan_digest(&preview));
    let pair = ctx.send_together(Some(&preview), &[commit.clone(), commit])?;
    let catalog = ctx.catalog.clone().unwrap_or_default();
    if pair.iter().any(|answer| !has_committed(answer))
        || !answer_one(&catalog, &plain.operation, &pair[0], &pair[1])
    {
        ctx.fail_at(
            DESTRUCTIVE_KEY,
            &pair[1],
            format!(
                "two commits with one fresh key at once answered {} and {}, not one commit",
                pair[0].outcome_words(),
                pair[1].outcome_words()
            ),
        );
    }
    Ok(())
}

/// A commit refused for a stale digest leaves its key free: the commit with the right digest under the same key commits
/// (ATIP-0043 1 step 8). A tool that does not refuse the stale digest is `L2.destructive-stale`'s.
fn commit_after_refusal(ctx: &mut Ctx<'_>, plain: &Request) -> Res<()> {
    let Some(preview) = kept_preview(ctx, plain)? else {
        return Ok(());
    };
    let keyed = plain
        .clone()
        .with("idempotencyKey", json!("atip-check-key-6"));
    let digest = plan_digest(&preview);
    let refused = ctx.send_after(&preview, &commit_of(&keyed, &stale_digest(digest)))?;
    if !refused.refused() {
        return Ok(());
    }
    let committed = ctx.send_after(&preview, &commit_of(&keyed, digest))?;
    if !has_committed(&committed) {
        ctx.fail_at(
            DESTRUCTIVE_KEY,
            &committed,
            format!(
                "a commit under the key of a refused commit answered {}, not committed: true",
                committed.outcome_words()
            ),
        );
    }
    Ok(())
}
