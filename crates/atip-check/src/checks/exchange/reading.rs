//! The checks of what a tool reads out: next steps, paging, field selection, search and the effects of what changes nothing.

use std::collections::BTreeSet;

use serde_json::{Map, Value, json};

use super::{missing, operations_where, takes, unexplained};
use crate::checks::{Ctx, Res};
use crate::driver::{Answer, Request};
use crate::report::CheckResult;

/// `L1.steps`, its run: every `next` step of a `read` operation the run saw runs as it stands, without a refusal of the
/// stateless steps (ATIP-0021 1.1). Whether a step resolves and validates is read from the documents (`documents::rules`).
pub(crate) fn steps(ctx: &mut Ctx<'_>) -> Res<()> {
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
pub(crate) fn paging(ctx: &mut Ctx<'_>) -> Res<()> {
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
            let next_step = first.meta()["next"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(|step| serde_json::from_value::<atip::Step>(step.clone()).ok())
                .find(|step| {
                    step.operation == id
                        && step.arguments.get("cursor") == Some(&Value::String(cursor.clone()))
                        && step.arguments.get("commit") != Some(&Value::Bool(true))
                });
            let next_request = match next_step {
                Some(step) => Request::step(&step),
                None if ctx.minor() == "2.0" => continue,
                None => request
                    .clone()
                    .with("cursor", Value::String(cursor.clone())),
            };
            let second = ctx.send_after(&first, &next_request)?;
            if !second.succeeded() {
                ctx.fail_at(
                    ID,
                    &second,
                    format!("the next-page request answered {}", second.outcome_words()),
                );
            } else if second.data() == first.data() {
                ctx.fail_at(ID, &second, "the next page repeats the first");
            }
            match changed(&arguments, &next_request.arguments) {
                Some((name, value)) => {
                    let other = ctx.send(&next_request.clone().with(&name, value))?;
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
pub(crate) fn fields(ctx: &mut Ctx<'_>) -> Res<()> {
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

/// `L1.search`: each fixture query answers a tree with `query` whose first five operations hold the expected one (ATIP-0026 1.1).
pub(crate) fn search(ctx: &mut Ctx<'_>) -> Res<()> {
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
pub(crate) fn effects(ctx: &mut Ctx<'_>) -> Res<()> {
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

    use super::changed;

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
}
