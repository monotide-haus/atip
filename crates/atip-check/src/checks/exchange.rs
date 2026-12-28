//! The checks of the exchanges built on the envelope (ATIP-0008, ATIP-0021, ATIP-0026, ATIP-0028 to ATIP-0032, ATIP-0041 to ATIP-0046): steps, paging, field selection, preview and
//! commit, dry run, idempotency, accepted work, streams, the guide, search and the effects of what changes nothing.

use std::collections::BTreeSet;
use std::path::{Component, Path};
use std::rc::Rc;

use serde_json::{Map, Value, json};

use super::{Ctx, Res};
use crate::driver::{Answer, Request, State};
use crate::glob;
use crate::report::{CheckResult, Detail};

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

/// `L1.steps`, its run: every `next` step of a `read` operation the run saw runs as it stands, without a refusal of the
/// stateless steps (ATIP-0021 1.1). Whether a step resolves and validates is read from the documents (`documents::rules`).
fn steps(ctx: &mut Ctx<'_>) -> Res<()> {
    const ID: &str = "L1.steps";
    let mut seen: BTreeSet<String> = BTreeSet::new();
    let mut requests = Vec::new();
    for answer in ctx.answers.clone() {
        for step in answer.meta()["next"].as_array().into_iter().flatten() {
            let Ok(step) = serde_json::from_value::<atip::Step>(step.clone()) else {
                continue;
            };
            if ctx.effect(&step.operation) != "read" || ctx.op(&step.operation).is_none() {
                continue;
            }
            if ctx.fixture.is_not_run(&step.operation) {
                ctx.skip(ID, format!("{}: a next step: notRun", step.operation));
                continue;
            }
            let key =
                serde_json::to_string(&json!([step.operation, step.arguments])).unwrap_or_default();
            if seen.insert(key) {
                requests.push(Request::step(&step));
            }
        }
    }
    // A next step has to run in another process than the one that answered it.
    ctx.driver.restart();
    let answers = ctx.send_many(&requests)?;
    for answer in answers {
        let stateless = answer.refused()
            && (ctx.is_stateless_code(&answer) || matches!(answer.code(), Some("CURSOR_INVALID")));
        if stateless || answer.envelope().is_none() {
            ctx.fail_at(
                ID,
                &answer,
                format!(
                    "the next step {} answered {}",
                    answer.describe(),
                    answer.outcome_words()
                ),
            );
        }
    }
    Ok(())
}

/// An argument of `arguments` changed to another valid value, to bind a cursor to other arguments: another possible
/// value, a switch turned on. An enum the step leaves out stands at its `default`, so the default is not "another
/// value": a tool may bind its cursor to the arguments as given or with defaults filled in (ATIP-0028 1.2).
fn changed(arguments: &[Value], given: &Map<String, Value>) -> Option<(String, Value)> {
    for argument in arguments {
        let name = atip::catalog::name_of(argument);
        if atip::step::is_control(name) || name == "fields" {
            continue;
        }
        match atip::catalog::value_type_of(argument) {
            "enum" => {
                let current = given.get(name).or_else(|| argument.get("default"));
                let other = argument["possibleValues"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .find(|value| {
                        Some(*value) != current && !atip::catalog::is_repeatable(argument)
                    });
                if let Some(other) = other {
                    return Some((name.to_string(), other.clone()));
                }
            }
            "boolean" if given.get(name) != Some(&Value::Bool(true)) => {
                return Some((name.to_string(), json!(true)));
            }
            _ => {}
        }
    }
    None
}

/// `L1.paging`: a paged request with `limit: 1` returns at most one item and a next-page step that returns the next one,
/// and its cursor with other arguments is refused with `CURSOR_INVALID` at `/cursor` (ATIP-0028 1). An operation the
/// fixture lists no paged request of is asked for its list ([`derived_page`]): what it lists then pages unless it is at
/// most one item, which leaves nothing to page in the fixture state.
fn paging(ctx: &mut Ctx<'_>) -> Res<()> {
    const ID: &str = "L1.paging";
    let paged = operations_where(ctx, |_, arguments| takes(arguments, "cursor"));
    if paged.is_empty() {
        ctx.set(ID, CheckResult::Unsupported);
        return Ok(());
    }
    for id in paged {
        if ctx.fixture.is_not_run(&id) {
            ctx.skip(ID, format!("{id}: paged: notRun"));
            continue;
        }
        let mut entries: Vec<Map<String, Value>> = ctx
            .fixture
            .entries(&id)
            .paged
            .iter()
            .map(|invocation| invocation.arguments.clone())
            .collect();
        if entries.is_empty() {
            match derived_page(ctx, &id)? {
                Derived::Request(arguments) => entries.push(arguments),
                Derived::Nothing(count) => {
                    ctx.skip(
                        ID,
                        format!(
                            "{id}: lists {count} item(s) in the fixture state, nothing to page"
                        ),
                    );
                    continue;
                }
                Derived::Missing => {
                    missing(
                        ctx,
                        ID,
                        format!("{id} pages and the fixture lists no paged request of it"),
                    );
                    continue;
                }
            }
        }
        let arguments = ctx.arguments(&id);
        for given in entries {
            let request = Request::new(id.clone(), given).with("limit", json!(1));
            let first = ctx.send(&request)?;
            ctx.keep(&first);
            if !ctx.listed_ok(ID, &first) {
                continue;
            }
            let page = &first.meta()["page"];
            if page["returned"]
                .as_u64()
                .is_none_or(|returned| returned > 1)
            {
                ctx.fail_at(
                    ID,
                    &first,
                    format!("limit 1 answered meta.page.returned {}", page["returned"]),
                );
            }
            let Some(cursor) = page["nextCursor"].as_str().map(str::to_string) else {
                ctx.fail_at(
                    ID,
                    &first,
                    "a paged request answered no meta.page.nextCursor",
                );
                continue;
            };
            let next = first.meta()["next"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(|step| serde_json::from_value::<atip::Step>(step.clone()).ok())
                .find(|step| step.arguments.get("cursor") == Some(&Value::String(cursor.clone())));
            let Some(next) = next else {
                continue;
            };
            let second = ctx.send_after(&first, &Request::step(&next))?;
            if !second.succeeded() {
                ctx.fail_at(
                    ID,
                    &second,
                    format!("the next-page step answered {}", second.outcome_words()),
                );
            } else if second.data() == first.data() {
                ctx.fail_at(ID, &second, "the next page repeats the first");
            }
            match changed(&arguments, &next.arguments) {
                Some((name, value)) => {
                    let other = ctx.send(&Request::step(&next).with(&name, value))?;
                    if other.code() != Some("CURSOR_INVALID") || other.field() != Some("/cursor") {
                        ctx.fail_at(
                            ID,
                            &other,
                            format!("a cursor with {name} changed answered {}, not CURSOR_INVALID at /cursor", other.outcome_words()),
                        );
                    }
                }
                None => ctx.note(
                    ID,
                    format!("{id}: no argument to change for the cursor's binding"),
                ),
            }
        }
    }
    Ok(())
}

/// What a paged operation without a fixture entry gives the paging check.
enum Derived {
    /// The arguments of a request that lists more than one item, or has a next page.
    Request(Map<String, Value>),
    /// No request asked lists more than this many items, and none has a next page: nothing to page.
    Nothing(u64),
    /// No request to ask, or none answered a page: the fixture has to name a paged request.
    Missing,
}

/// Asks `id` what it lists in the fixture state: a `read` that needs no argument with none, anything else with the
/// arguments of each `ok` and `preview` request of it in turn, without their `limit`, `cursor` and `all`, until one shows
/// more than one item. So what is no `read` is sent only as the fixture lists it.
fn derived_page(ctx: &mut Ctx<'_>, id: &str) -> Res<Derived> {
    let bare =
        ctx.effect(id) == "read" && !ctx.arguments(id).iter().any(atip::catalog::is_required);
    let requests = if bare {
        vec![Map::new()]
    } else {
        let entries = ctx.fixture.entries(id);
        entries
            .ok
            .iter()
            .chain(&entries.preview)
            .map(|invocation| {
                let mut arguments = invocation.arguments.clone();
                for paging in ["limit", "cursor", "all"] {
                    arguments.remove(paging);
                }
                arguments
            })
            .collect()
    };
    let mut most = None;
    for arguments in requests {
        let listed = ctx.send(&Request::new(id.to_string(), arguments.clone()))?;
        let page = &listed.meta()["page"];
        let Some(returned) = page["returned"].as_u64().filter(|_| listed.succeeded()) else {
            continue;
        };
        if page["nextCursor"].is_string() || returned > 1 {
            return Ok(Derived::Request(arguments));
        }
        most = most.max(Some(returned));
    }
    Ok(most.map_or(Derived::Missing, Derived::Nothing))
}

/// `L1.fields`: a selection keeps its paths and the declared `keep` (`meta.fields`), every selected member the
/// unprojected answer has, and an unknown path is refused at `/fields` (ATIP-0030, ATIP-0029 1). What a projected record
/// holds beyond its selection is read from the documents.
fn fields(ctx: &mut Ctx<'_>) -> Res<()> {
    const ID: &str = "L1.fields";
    let covered = ctx.covered();
    let offered = operations_where(ctx, |op, _| {
        op["outputs"]
            .as_array()
            .into_iter()
            .flatten()
            .any(|output| output["fields"].is_object())
    });
    if offered.is_empty() {
        ctx.set(ID, CheckResult::Unsupported);
        return Ok(());
    }
    for id in offered {
        let Some((_, base)) = covered.iter().find(|(covered, _)| *covered == id).cloned() else {
            missing(
                ctx,
                ID,
                format!("{id} selects fields and has no request to select from"),
            );
            continue;
        };
        let Some(declared) = ctx.op(&id).and_then(|op| {
            op["outputs"]
                .as_array()
                .into_iter()
                .flatten()
                .find(|output| output["fields"].is_object())
                .map(|output| output["fields"].clone())
        }) else {
            continue;
        };
        let mut selections = ctx.fixture.entries(&id).fields.clone();
        if selections.is_empty()
            && let Some(path) = declared["paths"].get(0).and_then(Value::as_str)
        {
            selections.push(vec![path.to_string()]);
        }
        let whole = ctx.send(&Request::new(id.clone(), base.clone()))?;
        if !ctx.listed_ok(ID, &whole) {
            continue;
        }
        let outputs: Vec<Value> = ctx
            .op(&id)
            .and_then(|op| op["outputs"].as_array().cloned())
            .unwrap_or_default();
        for selection in selections {
            let projected =
                ctx.send(&Request::new(id.clone(), base.clone()).with("fields", json!(selection)))?;
            if !ctx.listed_ok(ID, &projected) {
                continue;
            }
            // The answer's `meta.output` names the output its data follows; an operation may select fields in more
            // than one output (a written report and a preview), each with its own `keep`.
            let fields = projected.meta()["output"]
                .as_str()
                .and_then(|name| {
                    outputs.iter().find(|output| {
                        output["schemaRef"].as_str().map(atip::catalog::name_of_ref) == Some(name)
                    })
                })
                .map_or(&declared, |output| &output["fields"]);
            let keep: Vec<String> = fields["keep"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(|path| path.as_str().map(str::to_string))
                .collect();
            let records = fields["records"].as_str().unwrap_or_default().to_string();
            let expected: BTreeSet<String> = selection.iter().chain(&keep).cloned().collect();
            let got: BTreeSet<String> = projected.meta()["fields"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(|path| path.as_str().map(str::to_string))
                .collect();
            if got != expected {
                ctx.fail_at(
                    ID,
                    &projected,
                    format!("meta.fields is {got:?}, not the selection and keep {expected:?}"),
                );
            }
            let list = |answer: &Answer| -> Vec<Value> {
                match answer.data().and_then(|data| data.pointer(&records)) {
                    Some(Value::Array(items)) => items.clone(),
                    Some(single) => vec![single.clone()],
                    None => Vec::new(),
                }
            };
            for (at, (cut, full)) in list(&projected).iter().zip(list(&whole)).enumerate() {
                for path in &selection {
                    let top = path.split(['.', '[']).next().unwrap_or_default();
                    if full.get(top).is_some() && cut.get(top).is_none() {
                        ctx.fail_at(
                            ID,
                            &projected,
                            format!("record {at} lost the selected {path}"),
                        );
                    }
                }
            }
        }
        let unknown = ctx.send(
            &Request::new(id, base)
                .with("fields", json!(["nosuchXyz"]))
                .must_refuse(),
        )?;
        if !unknown.refused()
            || !unknown
                .field()
                .is_some_and(|field| field.starts_with("/fields"))
        {
            ctx.fail_at(
                ID,
                &unknown,
                format!(
                    "an unknown field path answered {}, not a refusal at /fields",
                    unknown.outcome_words()
                ),
            );
        }
    }
    Ok(())
}

/// `L2.destructive-*`: each preview of a destructive operation answers its plan and changes nothing; its commit step with
/// a digest changed by one character is `PLAN_STALE` leading with the preview; half a commit is refused; the commit step
/// commits and the effects happen (ATIP-0041 1). Where the operation remembers the plan it showed (`planMemory`,
/// ATIP-0041 1.6) the step may leave the digest out, a preview writes its note and nothing else, and on the CLI
/// [`remembered_commits`] probes who may commit without a digest.
fn destructive(ctx: &mut Ctx<'_>) -> Res<()> {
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

fn commits_with_key(op: &Value, arguments: &[Value]) -> bool {
    op["effect"] == "destructive" && takes(arguments, "idempotencyKey")
}

const DESTRUCTIVE_KEY: &str = "L2.destructive-key";

/// `L2.destructive-key`: the key of a destructive operation is the commit's. A preview neither reserves it nor is compared
/// with it (ATIP-0043 1 step 7) and the plan digest does not cover it (ATIP-0041 1.2), so a commit with a key follows a
/// preview with that key and a preview without one. The key then keeps the rules of ATIP-0043 1: the commit repeated
/// answers the first answer (step 3), a commit of another plan is a conflict (step 4), two commits at once run once
/// (steps 2 and 3), and a refused commit leaves the key free (step 8).
fn destructive_key(ctx: &mut Ctx<'_>) -> Res<()> {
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

/// `L2.dry-run`: a request with `dryRun: true` succeeds and changes nothing (ATIP-0042 1, ATIP-0008 2).
fn dry_run(ctx: &mut Ctx<'_>) -> Res<()> {
    const ID: &str = "L2.dry-run";
    let ops = operations_where(ctx, |_, arguments| takes(arguments, "dryRun"));
    if ops.is_empty() {
        ctx.set(ID, CheckResult::Unsupported);
        return Ok(());
    }
    for op in ops {
        let Some(request) = listed_request(ctx, &op) else {
            missing(
                ctx,
                ID,
                format!("{op} takes dryRun and the fixture lists no request of it"),
            );
            continue;
        };
        let answer = ctx.send(&request.with("dryRun", json!(true)).measured())?;
        if ctx.listed_ok(ID, &answer) && !answer.changes.is_empty() {
            ctx.fail_at(
                ID,
                &answer,
                format!("a dry run changed {}", answer.changes.join(", ")),
            );
        }
    }
    Ok(())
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

/// `L2.dry-run-key`: a dry run neither reserves its `idempotencyKey` nor is compared with one: the write under the key of
/// a dry run does the work, and a dry run under the key of a write is no `IDEMPOTENCY_KEY_CONFLICT` (ATIP-0043 1 step 7).
fn dry_run_key(ctx: &mut Ctx<'_>) -> Res<()> {
    const ID: &str = "L2.dry-run-key";
    let ops = operations_where(ctx, takes_dry_run_and_key);
    if ops.is_empty() {
        ctx.set(ID, CheckResult::Unsupported);
        return Ok(());
    }
    for op in ops {
        let Some(request) = listed_request(ctx, &op) else {
            missing(
                ctx,
                ID,
                format!(
                    "{op} takes dryRun and idempotencyKey and the fixture lists no request of it"
                ),
            );
            continue;
        };
        let write = request
            .clone()
            .with("idempotencyKey", json!("atip-check-key-3"));
        let dry = write.clone().with("dryRun", json!(true));
        let tried = ctx.send(&dry)?;
        ctx.keep(&tried);
        if !ctx.listed_ok(ID, &tried) {
            continue;
        }
        let done = ctx.send_after(&tried, &write.measured())?;
        if !done.succeeded() {
            ctx.fail_at(
                ID,
                &done,
                format!(
                    "the write under the key of a dry run answered {}, not its own answer",
                    done.outcome_words()
                ),
            );
            continue;
        }
        if done.changes.is_empty() && identity(&done) == identity(&tried) {
            // The report of the dry run may be a replay, or what this write answers anyway: a write without a key tells.
            let plain = ctx.send(&request.measured())?;
            if plain.succeeded()
                && (!plain.changes.is_empty() || identity(&plain) != identity(&tried))
            {
                ctx.fail_at(
                    ID,
                    &done,
                    "the write under the key of a dry run answered the dry run's report and did nothing",
                );
                continue;
            }
        }
        // the state has changed, so the dry run may be refused by a precondition: only the key must not refuse it
        let again = ctx.send_after(&tried, &dry)?;
        if again.code() == Some("IDEMPOTENCY_KEY_CONFLICT") {
            ctx.fail_at(
                ID,
                &again,
                "a dry run under the key of a write was compared with the write",
            );
        }
    }
    Ok(())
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

/// `L1.idempotency`: each `ok` request of a `write` operation repeated in the state it left: `replay-safe` and
/// `content-keyed` change nothing more, `once` is refused and changes nothing (ATIP-0008 3).
fn idempotency(ctx: &mut Ctx<'_>) -> Res<()> {
    const ID: &str = "L1.idempotency";
    let writes = operations_where(ctx, |op, _| {
        op["effect"] == "write" && op["async"].is_null()
    });
    if writes.is_empty() {
        ctx.set(ID, CheckResult::Unsupported);
        return Ok(());
    }
    let mut any = false;
    for op in writes {
        let Some(invocation) = ctx.fixture.entries(&op).ok.first().cloned() else {
            continue;
        };
        any = true;
        let request = Request::new(op.clone(), invocation.arguments);
        let first = ctx.send(&request)?;
        ctx.keep(&first);
        if !ctx.listed_ok(ID, &first) {
            continue;
        }
        let second = ctx.send_after(&first, &request.clone().measured())?;
        let class = ctx
            .op(&op)
            .and_then(|doc| doc["idempotency"].as_str())
            .unwrap_or_default()
            .to_string();
        let more = unexplained(ctx, &op, &second);
        match class.as_str() {
            "replay-safe" | "content-keyed" => {
                if !second.succeeded() {
                    ctx.fail_at(
                        ID,
                        &second,
                        format!("a {class} repeat answered {}", second.outcome_words()),
                    );
                } else if !more.is_empty() {
                    ctx.fail_at(
                        ID,
                        &second,
                        format!("a {class} repeat changed {}", more.join(", ")),
                    );
                }
            }
            "once" if (!second.refused() || !second.changes.is_empty()) => {
                ctx.fail_at(
                    ID,
                    &second,
                    format!(
                        "a once repeat answered {} and changed {:?}",
                        second.outcome_words(),
                        second.changes
                    ),
                );
            }
            _ => {}
        }
    }
    if !any {
        missing(
            ctx,
            ID,
            "the fixture lists no ok request of a write operation",
        );
    }
    Ok(())
}

/// What identifies an answer's result: `meta.work.id` of accepted work, else its `data`.
fn identity(answer: &Answer) -> Value {
    match answer.meta()["work"]["id"].as_str() {
        Some(id) => json!(id),
        None => answer.data().cloned().unwrap_or_default(),
    }
}

/// Whether `repeat` returns the answer of `first`, but for a secret the tool shows once ([`repeats_data`]).
fn returns_first(catalog: &atip::Catalog, op: &str, first: &Answer, repeat: &Answer) -> bool {
    repeats_data(catalog, op, &identity(first), &identity(repeat))
}

/// Whether one of two answers sent at once returns the other, since either may have been the first.
fn answer_one(catalog: &atip::Catalog, op: &str, one: &Answer, other: &Answer) -> bool {
    returns_first(catalog, op, one, other) || returns_first(catalog, op, other, one)
}

/// Whether `repeat` is `first`, the `data` of an answer of `op`, but for a secret the tool shows once and does not keep: an
/// optional member that is a string of `format: "password"`, or holds one, may be missing (ATIP-0043 1 step 3).
pub(crate) fn repeats_data(
    catalog: &atip::Catalog,
    op: &str,
    first: &Value,
    repeat: &Value,
) -> bool {
    if first == repeat {
        return true;
    }
    let Some(operation) = catalog.operation(op) else {
        return false;
    };
    let schemas = catalog.schemas.get(op).map(|answer| &answer["schemas"]);
    let Some(schemas) = schemas.and_then(Value::as_object) else {
        return false;
    };
    let outputs: Vec<&Value> = atip::catalog::list(&operation["outputs"])
        .iter()
        .filter_map(|output| schemas.get(atip::catalog::name_of_ref(output["schemaRef"].as_str()?)))
        .collect();
    repeats(schemas, &outputs, first, repeat)
}

/// Whether `repeat` is `first`, a value of one of the schemas `nodes`, without a member that may be left out.
fn repeats(schemas: &Map<String, Value>, nodes: &[&Value], first: &Value, repeat: &Value) -> bool {
    let (Some(whole), Some(part)) = (first.as_object(), repeat.as_object()) else {
        return first == repeat;
    };
    let shapes = shapes(schemas, nodes);
    part.keys().all(|name| whole.contains_key(name))
        && whole.iter().all(|(name, value)| {
            let holding = || shapes.iter().filter(|it| !it["properties"][name].is_null());
            let members: Vec<&Value> = holding().map(|it| &it["properties"][name]).collect();
            match part.get(name) {
                Some(other) => repeats(schemas, &members, value, other),
                None => {
                    let required = holding().any(|it| {
                        atip::catalog::list(&it["required"])
                            .iter()
                            .any(|it| it == name)
                    });
                    !required && members.iter().any(|it| holds_secret(schemas, it))
                }
            }
        })
}

/// The schemas `nodes` stand for: each itself, what its `$ref` names and the arms of its unions and intersections.
fn shapes<'s>(schemas: &'s Map<String, Value>, nodes: &[&'s Value]) -> Vec<&'s Value> {
    let mut todo = nodes.to_vec();
    let mut seen: Vec<&Value> = Vec::new();
    while let Some(node) = todo.pop() {
        if seen.iter().any(|it| std::ptr::eq(*it, node)) {
            continue;
        }
        seen.push(node);
        if let Some(name) = node["$ref"].as_str() {
            todo.extend(schemas.get(atip::catalog::name_of_ref(name)));
        }
        for arms in ["anyOf", "oneOf", "allOf"] {
            todo.extend(atip::catalog::list(&node[arms]));
        }
    }
    seen
}

/// Whether `node`, or a schema it reaches, is a string of `format: "password"`.
fn holds_secret(schemas: &Map<String, Value>, node: &Value) -> bool {
    let mut found = false;
    let reached = atip::catalog::reach(schemas, &atip::catalog::schema_refs(node));
    for schema in std::iter::once(node).chain(reached.iter().filter_map(|name| schemas.get(name))) {
        atip::catalog::walk_schemas(schema, &mut |it| {
            found |= it.get("format").is_some_and(|format| format == "password");
        });
    }
    found
}

/// The payloads other than `arguments` to send with its key, best first, because a tool validates its input and may look
/// up what it names before it compares the key (ATIP-0024 1.1). The first of the requests `listed` that differs is
/// alone, since the fixture says the tool accepts it. Else each is `arguments` with one value changed inside its domain:
/// an argument without a domain goes first, then one whose domain gives no form, then a string of a given form, which
/// may name an object, and `id` and `parent` last.
fn other_payloads(
    declared: &[Value],
    arguments: &Map<String, Value>,
    listed: &[&Map<String, Value>],
) -> Vec<OtherPayload> {
    let argument = |name: &str| {
        declared
            .iter()
            .find(|argument| atip::catalog::name_of(argument) == name)
    };
    let payload = |document: &Map<String, Value>| -> Map<String, Value> {
        document
            .iter()
            .filter(|(name, value)| {
                !atip::step::is_control(name)
                    && name.as_str() != "idempotencyKey"
                    && !argument(name).is_some_and(|it| atip::catalog::is_default(it, value))
            })
            .map(|(name, value)| (name.clone(), value.clone()))
            .collect()
    };
    let given = payload(arguments);
    if let Some(other) = listed.iter().find(|other| payload(other) != given) {
        return vec![OtherPayload::Listed((*other).clone())];
    }
    let mut values: Vec<_> = given
        .iter()
        .filter_map(|(name, value)| {
            let argument = argument(name)?;
            let domain = &argument["domain"];
            let rank = match name.as_str() {
                "id" | "parent" => 3,
                _ if !domain["pattern"].is_null() || !domain["format"].is_null() => 2,
                _ => u8::from(!domain.is_null()),
            };
            Some((rank, name, value_beside(argument, value)?))
        })
        .collect();
    values.sort_by_key(|(rank, ..)| *rank);
    values
        .into_iter()
        .map(|(_, name, value)| {
            let mut other = arguments.clone();
            other.insert(name.clone(), value);
            OtherPayload::Made(other)
        })
        .collect()
}

/// A payload to send with a key that is bound to another.
#[derive(Debug, Clone, PartialEq)]
enum OtherPayload {
    /// A request the fixture lists as accepted.
    Listed(Map<String, Value>),
    /// One the checker made, which the tool may refuse for a value before it compares the key.
    Made(Map<String, Value>),
}

/// Whether `answer` may refuse the request for what it holds or names, before the tool came to compare the key.
fn refused_for_the_input(answer: &Answer) -> bool {
    answer.refused()
        && answer.field() != Some("/idempotencyKey")
        && answer
            .code()
            .and_then(atip::condition_of)
            .is_some_and(|condition| {
                matches!(
                    condition,
                    atip::Condition::Invalid | atip::Condition::Denied | atip::Condition::NotFound
                )
            })
}

/// `text` with the letters and digits at the end of its last word, `most` of them, replaced by others of their kind, so that a
/// code, a UUID or a hexadecimal digest keeps its form and an id its prefix.
fn beside(text: &str, most: usize) -> Option<String> {
    let mut bytes = text.as_bytes().to_vec();
    let word = bytes
        .iter_mut()
        .rev()
        .skip_while(|it| !it.is_ascii_alphanumeric())
        .take_while(|it| it.is_ascii_alphanumeric());
    for byte in word.take(most) {
        *byte = match *byte {
            digit @ b'0'..=b'9' => b'9' - (digit - b'0'),
            first @ (b'a' | b'A') => first + 1,
            other => other - 1,
        };
    }
    String::from_utf8(bytes).ok().filter(|other| other != text)
}

/// Another value than `value` that `argument` accepts, as far as its domain tells.
fn value_beside(argument: &Value, value: &Value) -> Option<Value> {
    let domain = &argument["domain"];
    let made = match value {
        _ if atip::catalog::value_type_of(argument) == "enum" => {
            atip::catalog::list(&argument["possibleValues"])
                .iter()
                .filter(|other| *other != value)
                .cloned()
                .collect()
        }
        Value::String(text) => {
            let mut shorter = text.clone();
            shorter.pop();
            let mut made: Vec<Value> = beside(text, 1).into_iter().map(Value::String).collect();
            made.extend([json!(format!("{text}z")), json!(shorter)]);
            made
        }
        Value::Number(number) => {
            let number = number.as_i64()?;
            vec![json!(number + 1), json!(number - 1)]
        }
        _ => return None,
    };
    made.into_iter()
        .find(|other| domain.is_null() || atip::domain::admits(domain, other) == Ok(true))
}

/// `L2.idempotency-key`: a repeated key with the same payload answers the first answer and changes nothing, a pair sent
/// at once with a fresh key answers one result, and the key with another payload is `IDEMPOTENCY_KEY_CONFLICT` at
/// `/idempotencyKey` (ATIP-0043 1).
fn idempotency_key(ctx: &mut Ctx<'_>) -> Res<()> {
    const ID: &str = "L2.idempotency-key";
    let ops = operations_where(ctx, works_with_key);
    if ops.is_empty() {
        ctx.set(ID, CheckResult::Unsupported);
        return Ok(());
    }
    let catalog = ctx.catalog.clone().unwrap_or_default();
    for op in ops {
        let Some(request) = listed_request(ctx, &op) else {
            missing(
                ctx,
                ID,
                format!("{op} takes idempotencyKey and the fixture lists no request of it"),
            );
            continue;
        };
        let keyed = |key: &str| request.clone().with("idempotencyKey", json!(key));
        let first = ctx.send(&keyed("atip-check-key-1"))?;
        ctx.keep(&first);
        if !ctx.listed_ok(ID, &first) {
            continue;
        }
        let repeat = ctx.send_after(&first, &keyed("atip-check-key-1").measured())?;
        if !repeat.succeeded() || !returns_first(&catalog, &op, &first, &repeat) {
            ctx.fail_at(
                ID,
                &repeat,
                format!(
                    "the repeated key answered {}, not the first answer",
                    repeat.outcome_words()
                ),
            );
        } else if !repeat.changes.is_empty() {
            ctx.fail_at(
                ID,
                &repeat,
                format!("the repeated key changed {}", repeat.changes.join(", ")),
            );
        }
        let twice = [keyed("atip-check-key-2"), keyed("atip-check-key-2")];
        let pair = ctx.send_together(None, &twice)?;
        if pair.iter().any(|answer| !answer.succeeded())
            || !answer_one(&catalog, &op, &pair[0], &pair[1])
        {
            ctx.fail_at(
                ID,
                &pair[1],
                "two requests with one fresh key at once answered two results",
            );
        }
        let ok = ctx.fixture.entries(&op).ok.clone();
        let listed: Vec<_> = ok.iter().map(|ok| &ok.arguments).collect();
        let mut judged = false;
        for (at, payload) in other_payloads(&ctx.arguments(&op), &request.arguments, &listed)
            .into_iter()
            .enumerate()
        {
            let (arguments, made) = match payload {
                OtherPayload::Listed(arguments) => (arguments, false),
                OtherPayload::Made(arguments) => (arguments, true),
            };
            let mut other = request.clone();
            other.arguments = arguments;
            let under = |key: String| other.clone().with("idempotencyKey", json!(key));
            let other = ctx.send_after(&first, &under("atip-check-key-1".to_string()))?;
            if made && refused_for_the_input(&other) {
                // refused the same under a key of its own, the payload is what the tool does not take
                let fresh = ctx.send_after(&first, &under(format!("atip-check-key-3-{at}")))?;
                if fresh.code() == other.code() && fresh.field() == other.field() {
                    continue;
                }
            }
            judged = true;
            if other.code() != Some("IDEMPOTENCY_KEY_CONFLICT")
                || other.field() != Some("/idempotencyKey")
            {
                ctx.fail_at(
                    ID,
                    &other,
                    format!("the key with another payload answered {}, not IDEMPOTENCY_KEY_CONFLICT at /idempotencyKey", other.outcome_words()),
                );
            }
            break;
        }
        if !judged {
            ctx.note(
                ID,
                format!("{op}: the key was not judged with another payload: the operation accepts none the checker can make, and the fixture lists no second ok request"),
            );
        }
    }
    Ok(())
}

/// `L2.work`: accepted work answers `working` and leads with the monitor step with `wait`; that step, the worker driven to
/// each outcome, ends `done` (a success), `failed` (a failure that ran) or by the time limit (a retryable failure that
/// ran, `working`, the same step next); the monitor without `wait` succeeds; an unknown work id is refused with a
/// `NOT_FOUND` code and no `meta.work` (ATIP-0044 1).
fn work(ctx: &mut Ctx<'_>) -> Res<()> {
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
fn stream(ctx: &mut Ctx<'_>) -> Res<()> {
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
fn stream_resume(ctx: &mut Ctx<'_>) -> Res<()> {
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
    for (op, entries) in &fixture.operations {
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

/// `L2.skills` and `L2.guide-commands`: `skills.list` answers without state and changes nothing, `skills.get` answers
/// each guide it lists, an unknown id is refused at `/id` with `expected`, and every fenced line of a guide that starts
/// with the tool name parses as a request of the catalog once its placeholders are filled (ATIP-0046 1, ATIP-0035 3).
fn skills(ctx: &mut Ctx<'_>) -> Res<()> {
    const ID: &str = "L2.skills";
    let listed = ctx.send(&Request::new("skills.list", Map::new()).in_state(State::Empty))?;
    if !listed.succeeded() {
        ctx.fail_at(
            ID,
            &listed,
            format!(
                "skills.list without state answered {}",
                listed.outcome_words()
            ),
        );
        return Ok(());
    }
    if !listed.changes.is_empty() {
        ctx.fail_at(
            ID,
            &listed,
            format!("skills.list changed {}", listed.changes.join(", ")),
        );
    }
    let ids: Vec<String> = listed
        .data()
        .and_then(|data| data["items"].as_array())
        .into_iter()
        .flatten()
        .filter_map(|guide| guide["id"].as_str().map(str::to_string))
        .collect();
    if ids.is_empty() {
        ctx.fail_at(ID, &listed, "skills.list lists no guide".to_string());
    }
    let mut requests: Vec<Request> = ids
        .iter()
        .map(|id| Request::new("skills.get", Map::new()).with("id", json!(id)))
        .collect();
    requests.push(Request::new("skills.get", Map::new()).with("id", json!(UNKNOWN_GUIDE)));
    let answers = ctx.send_many(&requests)?;
    let mut texts = Vec::new();
    for (id, answer) in ids.iter().zip(&answers) {
        let data = answer.data().cloned().unwrap_or_default();
        if !answer.succeeded() || data["id"] != *id.as_str() {
            ctx.fail_at(
                ID,
                answer,
                format!("the guide {id} answered {}", answer.outcome_words()),
            );
        } else if let Some(why) = atip::schema::problems(atip::schema::Shape::Guide, &data).first()
        {
            ctx.fail_at(ID, answer, format!("the guide {id}: {why}"));
        }
        texts.push(data["text"].as_str().unwrap_or_default().to_string());
    }
    if let Some(unknown) = answers.last() {
        let expected = unknown.envelope().is_some_and(|envelope| {
            envelope["error"]["expected"]
                .as_array()
                .is_some_and(|items| !items.is_empty())
        });
        if !unknown.refused() || unknown.field() != Some("/id") || !expected {
            ctx.fail_at(
                ID,
                unknown,
                format!(
                    "an unknown guide answered {}, not a refusal at /id with expected",
                    unknown.outcome_words()
                ),
            );
        }
    }
    if ctx.runs("L2.guide-commands") {
        guide_commands(ctx, &texts);
    }
    Ok(())
}

/// A guide id no tool has.
const UNKNOWN_GUIDE: &str = "nosuch-xyz";

/// The argv words of a fenced guide command line, with every `<UPPER_CASE>` placeholder replaced by `x`. The line is
/// shell text: it becomes words by the shell's quoting (single quotes literal; in double quotes a backslash escapes
/// `"`, `\`, `$` and `` ` ``; elsewhere a backslash escapes the next character). `Err` names why the line is no single
/// command: an unterminated quote, or an unquoted shell operator (`|`, `>`, `<`, `;`, `&`, `` ` ``, `$(`).
fn filled(line: &str) -> Result<Vec<String>, &'static str> {
    let mut out = String::new();
    let mut rest = line;
    while let Some(start) = rest.find('<') {
        let Some(end) = rest[start..].find('>') else {
            break;
        };
        let inner = &rest[start + 1..start + end];
        out.push_str(&rest[..start]);
        if !inner.is_empty()
            && inner
                .chars()
                .all(|c| c.is_ascii_uppercase() || c.is_ascii_digit() || c == '_')
        {
            out.push('x');
        } else {
            out.push_str(&rest[start..=start + end]);
        }
        rest = &rest[start + end + 1..];
    }
    out.push_str(rest);
    shell_words(&out)
}

/// The words of `line` by POSIX shell quoting, or why it is no single simple command.
fn shell_words(line: &str) -> Result<Vec<String>, &'static str> {
    let mut words = Vec::new();
    let mut word = String::new();
    let mut started = false;
    let mut chars = line.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '\'' => {
                started = true;
                loop {
                    match chars.next() {
                        Some('\'') => break,
                        Some(c) => word.push(c),
                        None => return Err("an unterminated quote"),
                    }
                }
            }
            '"' => {
                started = true;
                loop {
                    match chars.next() {
                        Some('"') => break,
                        Some('\\') => match chars.next() {
                            Some(c @ ('"' | '\\' | '$' | '`')) => word.push(c),
                            Some(c) => {
                                word.push('\\');
                                word.push(c);
                            }
                            None => return Err("an unterminated quote"),
                        },
                        Some('`') => return Err("a shell operator"),
                        Some('$') if chars.peek() == Some(&'(') => return Err("a shell operator"),
                        Some(c) => word.push(c),
                        None => return Err("an unterminated quote"),
                    }
                }
            }
            '\\' => {
                started = true;
                if let Some(c) = chars.next() {
                    word.push(c);
                }
            }
            '|' | '>' | '<' | ';' | '&' | '`' => return Err("a shell operator"),
            '$' if chars.peek() == Some(&'(') => return Err("a shell operator"),
            c if c.is_whitespace() => {
                if started {
                    words.push(std::mem::take(&mut word));
                    started = false;
                }
            }
            c => {
                started = true;
                word.push(c);
            }
        }
    }
    if started {
        words.push(word);
    }
    Ok(words)
}

/// What keeps a guide line that is a step, `{"operation": …, "arguments": …}`, from being a request of `catalog` (ATIP-0046 1.2, ATIP-0021 1.1): the operation is one of the catalog, and the arguments validate against its `Input` and constraints. An
/// argument whose value is a `<UPPER_CASE>` placeholder is the reader's to fill: it is left out and not required, and
/// the constraints are then not judged, as for a hint's `missing` (ATIP-0021 2.1). A step may carry `x-` members
/// (`schema/step.schema.json`). `None` for a line that is no invocation: no JSON object, or one with neither
/// `operation` nor `arguments` (a sample answer or a manifest in a fence).
fn step_problems(catalog: &atip::Catalog, line: &str) -> Option<Vec<String>> {
    let Ok(Value::Object(step)) = serde_json::from_str::<Value>(line) else {
        return None;
    };
    if !step.contains_key("operation") && !step.contains_key("arguments") {
        return None;
    }
    let id = step.get("operation").unwrap_or(&Value::Null);
    if let Some(other) = step.keys().find(|key| {
        !matches!(key.as_str(), "operation" | "arguments" | "reason") && !is_extension(key)
    }) {
        return Some(vec![format!(
            "a step has operation, arguments, reason and x- members, not {other}"
        )]);
    }
    let Some(id) = id.as_str() else {
        return Some(vec!["a step names its operation".to_string()]);
    };
    let Some(operation) = catalog.operation(id) else {
        return Some(vec![format!("{id} is no operation of the catalog")]);
    };
    let mut arguments = match step.get("arguments") {
        None => Map::new(),
        Some(Value::Object(arguments)) => arguments.clone(),
        Some(_) => return Some(vec!["arguments is an object".to_string()]),
    };
    let placeholders: Vec<String> = arguments
        .iter()
        .filter(|(_, value)| {
            value.as_str().is_some_and(|text| {
                text.len() > 2
                    && text.starts_with('<')
                    && text.ends_with('>')
                    && text[1..text.len() - 1]
                        .chars()
                        .all(|c| c.is_ascii_uppercase() || c.is_ascii_digit() || c == '_')
            })
        })
        .map(|(name, _)| name.clone())
        .collect();
    arguments.retain(|name, _| !placeholders.contains(name));
    Some(atip::check::input_problems(
        catalog,
        operation,
        &Value::Object(arguments),
        &placeholders,
    ))
}

/// `L2.guide-commands`: every fenced invocation of a guide is a request of the catalog (ATIP-0046 1.2). A line that is a
/// step is validated against its operation's `Input` on every binding. A line that starts with the tool name is the CLI
/// form: on the CLI it parses by the argv grammar once its placeholders are filled and the shell has split it into
/// words, a line ending in `\` continuing on the next; on another binding it is judged by the run on the CLI, whose
/// catalog this one does not hold. A line that is no single command (a pipe, a redirect, an unterminated quote) is
/// not judged.
fn guide_commands(ctx: &mut Ctx<'_>, texts: &[String]) {
    const ID: &str = "L2.guide-commands";
    let Some(catalog) = ctx.catalog.clone() else {
        return;
    };
    let prefix = format!("{} ", ctx.tool_name());
    let cli = ctx.binding == atip::Binding::Cli;
    let mut seen = BTreeSet::new();
    for text in texts {
        for line in fenced_lines(text) {
            let line = line.as_str();
            if !seen.insert(line.to_string()) {
                continue;
            }
            if let Some(problems) = step_problems(&catalog, line) {
                if !problems.is_empty() {
                    ctx.fail(
                        ID,
                        Detail::new(
                            "guide-commands",
                            format!(
                                "the guide step `{line}` is no request of the catalog: {}",
                                problems.join("; ")
                            ),
                        ),
                    );
                }
                ctx.judged(ID);
                continue;
            }
            let Some(rest) = line.strip_prefix(&prefix) else {
                continue;
            };
            let words = match filled(rest) {
                Ok(words) => words,
                Err(why) => {
                    ctx.note(ID, format!("the guide line `{line}` is not judged: {why}"));
                    continue;
                }
            };
            if !cli {
                ctx.note(
                    ID,
                    "the guide's command lines are the CLI form: the run on the CLI binding parses them",
                );
                continue;
            }
            let parsed = atip::check::parse_argv(&catalog, &words);
            if parsed.operation.is_none() || !parsed.problems.is_empty() {
                ctx.fail(
                    ID,
                    Detail::new(
                        "guide-commands",
                        format!(
                            "the guide line `{line}` does not parse: {}",
                            parsed.problems.join("; ")
                        ),
                    ),
                );
            }
            ctx.judged(ID);
        }
    }
}

/// The lines inside the fences of `text`, trimmed, a line ending in `\` joined with the next by one space; a fence
/// ends a pending continuation.
fn fenced_lines(text: &str) -> Vec<String> {
    let mut lines = Vec::new();
    let mut fenced = false;
    let mut pending = String::new();
    for raw in text.lines() {
        if raw.trim_start().starts_with("```") {
            fenced = !fenced;
            pending.clear();
            continue;
        }
        if !fenced {
            continue;
        }
        let raw = raw.trim();
        if let Some(head) = raw.strip_suffix('\\') {
            pending.push_str(head.trim_end());
            pending.push(' ');
            continue;
        }
        let joined = std::mem::take(&mut pending) + raw;
        lines.push(joined.trim().to_string());
    }
    lines
}

/// Whether `key` is a tool's extension member, `^x-[a-z][a-z0-9-]*$` (`schema/step.schema.json`).
fn is_extension(key: &str) -> bool {
    key.strip_prefix("x-").is_some_and(|rest| {
        rest.starts_with(|c: char| c.is_ascii_lowercase())
            && rest
                .chars()
                .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-')
    })
}

/// `L1.search`: each fixture query answers a tree with `query` whose first five operations hold the expected one (ATIP-0026 1.1).
fn search(ctx: &mut Ctx<'_>) -> Res<()> {
    const ID: &str = "L1.search";
    if ctx.fixture.search.is_empty() {
        ctx.set(ID, CheckResult::Unsupported);
        return Ok(());
    }
    for query in ctx.fixture.search.clone() {
        let answer =
            ctx.send(&Request::new("schema", Map::new()).with("search", json!(query.query)))?;
        let data = answer.data().cloned().unwrap_or_default();
        let found = data["operations"]
            .as_array()
            .into_iter()
            .flatten()
            .take(5)
            .any(|entry| entry["operation"] == query.expect.as_str());
        if !answer.succeeded() || data["query"] != query.query.as_str() || !found {
            ctx.fail_at(
                ID,
                &answer,
                format!(
                    "the search {:?} did not rank {} among the first five",
                    query.query, query.expect
                ),
            );
        }
    }
    Ok(())
}

/// `L0.effects`, for the requests: a successful `read` of the fixture changes nothing but the paths its `allowedEffects`
/// lists, when its document notes them (ATIP-0008 2).
fn effects(ctx: &mut Ctx<'_>) -> Res<()> {
    const ID: &str = "L0.effects";
    let mut requests = Vec::new();
    for op in ctx.operation_ids() {
        if ctx.effect(&op) != "read"
            || matches!(op.as_str(), "schema" | "skills.list" | "skills.get")
        {
            continue;
        }
        if ctx.fixture.is_not_run(&op) {
            ctx.skip(ID, format!("{op}: ok: notRun"));
            continue;
        }
        for invocation in &ctx.fixture.entries(&op).ok {
            requests.push(Request::new(op.clone(), invocation.arguments.clone()).measured());
        }
    }
    let answers = ctx.send_many(&requests)?;
    for answer in answers {
        // A stream cut off without its end line is `L2.stream`'s; what it changed is judged all the same.
        let cut = answer.is_stream() && answer.envelope().is_none();
        if !cut && !ctx.listed_ok(ID, &answer) {
            continue;
        }
        let op = answer.operation.clone().unwrap_or_default();
        let more = unexplained(ctx, &op, &answer);
        if !more.is_empty() {
            ctx.fail_at(ID, &answer, format!("a read changed {}", more.join(", ")));
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::{
        OtherPayload, beside, changed, fenced_lines, filled, other_payloads, repeats, step_problems,
    };

    #[test]
    fn another_payload_is_one_the_input_accepts() {
        let channel = json!({"name": "channel", "domain": {"pattern": "^ch_[0-9]{4}$"}});
        let id = json!({"name": "id"});
        let mode = json!({"name": "mode", "valueType": "enum", "possibleValues": ["fast", "slow"]});
        let note = json!({"name": "note"});
        let size =
            json!({"name": "size", "valueType": "integer", "domain": {"minimum": 1, "maximum": 9}});
        let code = json!({"name": "code", "domain": {"maxLength": 3}});
        let declared = [channel, id, mode, note, size, code];
        let other = |given: serde_json::Value, listed: serde_json::Value| {
            let listed: Vec<_> = listed
                .as_array()
                .unwrap()
                .iter()
                .filter_map(|it| it.as_object())
                .collect();
            other_payloads(&declared, given.as_object().unwrap(), &listed)
                .into_iter()
                .map(|payload| match payload {
                    OtherPayload::Listed(it) | OtherPayload::Made(it) => {
                        serde_json::Value::Object(it)
                    }
                })
                .collect::<Vec<_>>()
        };
        // a value of a given form, which may name an object, goes after the others
        assert_eq!(
            other(json!({"channel": "ch_0001", "note": "a"}), json!([])),
            [
                json!({"channel": "ch_0001", "note": "b"}),
                json!({"channel": "ch_0008", "note": "a"})
            ]
        );
        assert_eq!(
            other(json!({"mode": "fast"}), json!([])),
            [json!({"mode": "slow"})]
        );
        // an integer at its maximum and a string at its greatest length
        assert_eq!(other(json!({"size": 9}), json!([])), [json!({"size": 8})]);
        assert_eq!(
            other(json!({"code": "---"}), json!([])),
            [json!({"code": "--"})]
        );
        // no domain before a domain, and an id after both
        assert_eq!(
            other(json!({"id": "alpha", "note": "a", "size": 3}), json!([])),
            [
                json!({"id": "alpha", "note": "b", "size": 3}),
                json!({"id": "alpha", "note": "a", "size": 4}),
                json!({"id": "alphb", "note": "a", "size": 3})
            ]
        );
        // the fixture's own second request, not one that differs only in its key
        assert_eq!(
            other(
                json!({"channel": "ch_0001"}),
                json!([{"channel": "ch_0001", "idempotencyKey": "k"}, {"channel": "ch_0002"}])
            ),
            [json!({"channel": "ch_0002"})]
        );
    }

    #[test]
    fn a_value_beside_another_keeps_its_form() {
        for (given, most, other) in [
            ("WDJB-MJHT", 1, "WDJB-MJHS"),
            (
                "app_0193a1c0-7a12-7000-8000-00000000000f",
                8,
                "app_0193a1c0-7a12-7000-8000-00009999999e",
            ),
            ("w-0", 8, "w-9"),
            ("é a)", 1, "é b)"),
        ] {
            assert_eq!(beside(given, most).as_deref(), Some(other));
        }
        assert_eq!(beside("é", 1), None);
    }

    #[test]
    fn a_repeat_may_lack_only_an_optional_member_that_holds_a_secret() {
        let schemas = json!({
            "Invite": {"type": "object", "required": ["id", "pin"], "properties": {
                "id": {"type": "string"},
                "note": {"type": "string"},
                "pin": {"type": "string", "format": "password"},
                "code": {"type": "string", "format": "password"},
                "signIn": {"anyOf": [{"$ref": "#/schemas/SignIn"}, {"type": "null"}]},
            }},
            "SignIn": {"type": "object", "properties": {"url": {"type": "string", "format": "password"}}},
        });
        let schemas = schemas.as_object().unwrap();
        let first =
            json!({"id": "i-1", "note": "n", "pin": "1", "code": "c", "signIn": {"url": "u"}});
        let same = |change: &dyn Fn(&mut serde_json::Map<String, serde_json::Value>)| {
            let mut repeat = first.clone();
            change(repeat.as_object_mut().unwrap());
            repeats(schemas, &[&schemas["Invite"]], &first, &repeat)
        };
        assert!(same(&|_| ()));
        assert!(same(&|it| {
            it.remove("code");
            it.remove("signIn");
        }));
        assert!(same(&|it| it["signIn"] = json!({})));
        // no secret, a required one, another value, a member the first lacked
        assert!(!same(&|it| drop(it.remove("note"))));
        assert!(!same(&|it| drop(it.remove("pin"))));
        assert!(!same(&|it| it["code"] = json!("d")));
        assert!(!same(&|it| drop(it.insert("more".to_string(), json!(1)))));
    }

    #[test]
    fn an_argument_left_at_its_default_is_not_changed_to_that_default() {
        let none = serde_json::Map::new();
        let state = json!({"name": "state", "valueType": "enum", "possibleValues": ["open", "resolved"],
            "default": "open"});
        assert_eq!(
            changed(std::slice::from_ref(&state), &none),
            Some(("state".to_string(), json!("resolved")))
        );
        let given = json!({"state": "resolved"});
        assert_eq!(
            changed(&[state], given.as_object().unwrap()),
            Some(("state".to_string(), json!("open")))
        );
    }

    #[test]
    fn a_guide_step_is_a_request_of_the_catalog_with_its_placeholders_left_to_fill() {
        let mut catalog = atip::Catalog::new("fake", "1.0.0");
        catalog.insert(json!({"kind": "tree", "binding": "http", "level": "L2",
            "collections": [{"collection": "items", "summary": "Items"}],
            "operations": [{"operation": "items.find", "summary": "Find", "effect": "read", "on": "collection"}]}));
        catalog.insert(json!({"kind": "operation", "operation": "items.find", "summary": "Find", "effect": "read",
            "on": "collection",
            "arguments": [{"name": "name", "required": true, "domain": {"pattern": "^[a-z]+$"}}],
            "input": {"maxBytes": 4096}}));
        let problems = |line: &str| step_problems(&catalog, line);
        assert_eq!(
            problems(r#"{"operation":"items.find","arguments":{"name":"<NAME>"}}"#),
            Some(Vec::new())
        );
        assert_eq!(
            problems(r#"{"operation":"items.find","arguments":{"name":"alpha"}}"#),
            Some(Vec::new())
        );
        assert!(
            problems(r#"{"operation":"items.find","arguments":{"name":"Alpha"}}"#)
                .is_some_and(|found| !found.is_empty())
        );
        assert!(
            problems(r#"{"operation":"items.find","arguments":{}}"#)
                .is_some_and(|found| !found.is_empty())
        );
        assert!(problems(r#"{"operation":"items.nosuch"}"#).is_some_and(|found| !found.is_empty()));
        assert_eq!(problems("fake items find --name alpha --json"), None);
    }

    #[test]
    fn a_placeholder_becomes_a_value_and_a_line_splits_by_the_shells_quoting() {
        assert_eq!(
            filled("check --bin <BINARY> --level <LEVEL>"),
            Ok(vec!["check", "--bin", "x", "--level", "x"]
                .into_iter()
                .map(String::from)
                .collect())
        );
        assert_eq!(
            filled(
                r#"changes create --title "Add login" --input '[{"title":"Logs in"}]' --note it\'s"#
            ),
            Ok(vec![
                "changes",
                "create",
                "--title",
                "Add login",
                "--input",
                r#"[{"title":"Logs in"}]"#,
                "--note",
                "it's"
            ]
            .into_iter()
            .map(String::from)
            .collect())
        );
        assert_eq!(
            filled(r#"get --id "<ID>""#),
            Ok(vec!["get".into(), "--id".into(), "x".into()])
        );
        assert_eq!(
            filled(r#"find --where '{"a":">"}'"#).map(|w| w.len()),
            Ok(3)
        );
        assert_eq!(filled("show <a b>"), Err("a shell operator"));
        assert_eq!(filled("list | head"), Err("a shell operator"));
        assert_eq!(filled("get --id \"open"), Err("an unterminated quote"));
        assert_eq!(
            filled("tag --note ''"),
            Ok(vec!["tag".into(), "--note".into(), String::new()])
        );
    }

    #[test]
    fn a_line_ending_in_a_backslash_continues_until_a_fence_ends_it() {
        let text = "```sh\nfake items find \\\n  --name alpha\nfake items find \\\n```\n```\nfake quota\n```";
        assert_eq!(
            fenced_lines(text),
            ["fake items find --name alpha", "fake quota"]
        );
    }

    #[test]
    fn a_fenced_json_object_without_operation_is_no_invocation_and_a_step_may_carry_x_members() {
        let mut catalog = atip::Catalog::new("fake", "1.0.0");
        catalog.insert(json!({"kind": "tree", "binding": "cli", "level": "L2",
            "collections": [{"collection": "items", "summary": "Items"}],
            "operations": [{"operation": "items.find", "summary": "Find", "effect": "read", "on": "collection"}]}));
        catalog.insert(json!({"kind": "operation", "operation": "items.find", "summary": "Find", "effect": "read",
            "on": "collection", "arguments": [], "input": {"maxBytes": 4096}}));
        assert_eq!(
            step_problems(&catalog, r#"{"files": ["a.parquet"], "rows": 3}"#),
            None
        );
        assert_eq!(
            step_problems(
                &catalog,
                r#"{"operation":"items.find","arguments":{},"x-canon":{"why":"next"}}"#
            ),
            Some(Vec::new())
        );
        assert!(
            step_problems(
                &catalog,
                r#"{"operation":"items.find","arguments":{},"extra":1}"#
            )
            .is_some_and(|found| !found.is_empty())
        );
        assert!(
            step_problems(&catalog, r#"{"operaton":"items.find","arguments":{}}"#)
                .is_some_and(|found| !found.is_empty())
        );
    }
}
