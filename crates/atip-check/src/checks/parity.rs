//! The parity of two bindings of one tool (ATIP-0025 1.1): over the operations both catalogs hold (an operation one leaves
//! out, such as one with a `path` argument over a remote transport, is not compared), the operation documents are equal
//! once the removals of ATIP-0025 2.1 are made, and each request the fixture lists to succeed answers the same envelope on
//! both, apart from the places that vary between two runs of the same request on one binding.

use std::borrow::Cow;
use std::collections::BTreeSet;

use serde_json::{Map, Value};

use super::compare::{beyond, differences, show};
use super::{Ctx, Res};
use crate::driver::Request;
use crate::report::Detail;

/// Runs the parity checks of `first` and `second`; the findings go to `first`, whose report they are.
pub fn run(first: &mut Ctx<'_>, second: &mut Ctx<'_>) -> Res<()> {
    if first.begins("L1.parity-catalog") {
        catalog(first, second);
    }
    if first.begins("L1.parity-answers") {
        answers(first, second)?;
    }
    Ok(())
}

/// The operations both catalogs hold, in the first one's order; each one the other lacks is noted.
fn shared(first: &mut Ctx<'_>, second: &Ctx<'_>) -> Vec<String> {
    let theirs: BTreeSet<String> = second.asked_ids().into_iter().collect();
    let ours = first.asked_ids();
    let (a, b) = (first.binding.as_str(), second.binding.as_str());
    for id in ours.iter().filter(|id| !theirs.contains(*id)) {
        first.note(
            "L1.parity-catalog",
            format!("{id} is reachable on {a} alone"),
        );
    }
    for id in theirs.iter().filter(|id| !ours.contains(*id)) {
        first.note(
            "L1.parity-catalog",
            format!("{id} is reachable on {b} alone"),
        );
    }
    ours.into_iter().filter(|id| theirs.contains(id)).collect()
}

/// The operation document normalised for parity comparison (ATIP-0025 1.1, 2.1): the removals of ATIP-0025 2.1 are made,
/// for the built-in `schema` operation `examples` is omitted because each binding's `schema` examples name operations
/// and collections reachable on that binding, `idempotencyKey` and what is about it are omitted where one binding is an
/// MCP server that gives the keys (`filled`), and `planDigest` where one is an MCP server that does not show it
/// (`unshown`).
fn normalize_for_parity(id: &str, operation: &Value, filled: bool, unshown: bool) -> Value {
    let mut projected = atip::catalog::project_operation(operation);
    if let Some(object) = projected.as_object_mut() {
        if id == "schema" {
            object.remove("examples");
        }
        if filled {
            without_argument(object, KEY);
            without_key_rules(object);
        }
        if unshown {
            without_argument(object, DIGEST);
            without_constraints_on(object, DIGEST);
        }
    }
    projected
}

/// An operation document without the argument `name`, in its arguments and its examples.
fn without_argument(operation: &mut Map<String, Value>, name: &str) {
    if let Some(arguments) = operation.get_mut("arguments").and_then(Value::as_array_mut) {
        // an entry is an argument object, or the name of a shared or reserved one
        arguments.retain(|argument| {
            argument.as_str() != Some(name) && atip::catalog::name_of(argument) != name
        });
        if arguments.is_empty() {
            operation.remove("arguments");
        }
    }
    if let Some(examples) = operation.get_mut("examples").and_then(Value::as_array_mut) {
        for example in examples.iter_mut().filter_map(Value::as_object_mut) {
            example.remove(name);
        }
    }
}

/// An operation document without the constraints that name the argument `name`.
fn without_constraints_on(operation: &mut Map<String, Value>, name: &str) {
    let Some(constraints) = operation
        .get_mut("constraints")
        .and_then(Value::as_array_mut)
    else {
        return;
    };
    constraints.retain(|constraint| {
        constraint["if"]["name"] != name
            && ["names", "require", "forbid"].iter().all(|member| {
                constraint[*member]
                    .as_array()
                    .is_none_or(|names| names.iter().all(|other| other != name))
            })
    });
    if constraints.is_empty() {
        operation.remove("constraints");
    }
}

/// An operation document without what its constraints and `errors` say of the idempotency key, as an MCP server that
/// gives the keys shows it (ATIP-0043 1 step 9). A document does not say which code answers a repeat that cannot be
/// reconciled; step 5 gives that one the condition `REQUIRED`, so every code of that condition stays.
fn without_key_rules(operation: &mut Map<String, Value>) {
    if let Some(constraints) = operation
        .get_mut("constraints")
        .and_then(Value::as_array_mut)
    {
        constraints.retain_mut(holds_without_key);
        // two rules may read alike once the key is out: the first stays
        let mut seen: Vec<Value> = Vec::new();
        constraints.retain(|constraint| {
            let first = !seen.contains(constraint);
            if first {
                seen.push(constraint.clone());
            }
            first
        });
        if constraints.is_empty() {
            operation.remove("constraints");
        }
    }
    let named: BTreeSet<String> = ["constraints", "validators"]
        .iter()
        .filter_map(|member| operation.get(*member).and_then(Value::as_array))
        .flatten()
        .filter_map(|rule| rule["code"].as_str().map(str::to_string))
        .collect();
    if let Some(errors) = operation.get_mut("errors").and_then(Value::as_array_mut) {
        errors.retain(|code| {
            code.as_str().is_none_or(|code| {
                !code.starts_with("IDEMPOTENCY_")
                    || named.contains(code)
                    || atip::condition_of(code) == Some(atip::Condition::Required)
            })
        });
        if errors.is_empty() {
            operation.remove("errors");
        }
    }
}

/// Takes the key's name out of a constraint, and says whether the constraint still asks something of the caller.
fn holds_without_key(constraint: &mut Value) -> bool {
    if constraint["if"]["name"] == KEY {
        return false;
    }
    for member in ["names", "require", "forbid"] {
        let Some(names) = constraint.get_mut(member).and_then(Value::as_array_mut) else {
            continue;
        };
        let before = names.len();
        names.retain(|name| name != KEY);
        let left = names.len();
        if left == before {
            continue;
        }
        if member != "names" {
            return left > 0;
        }
        // the server's key meets an `atLeastOne`
        if left < 2 || constraint["rule"] == "atLeastOne" {
            return false;
        }
        constraint["rule"] = Value::from("atMostOne");
    }
    true
}

/// The argument an MCP server that gives idempotency keys leaves out of its catalog (ATIP-0025 2.1, ATIP-0043 1 step 9).
const KEY: &str = "idempotencyKey";

/// The argument, and member of a preview's data, that an MCP server may not show (ATIP-0041 1.7).
const DIGEST: &str = "planDigest";

/// The MCP side and the other side of the two bindings, when one of them is MCP.
fn mcp_and_other<'c, 'a>(
    first: &'c Ctx<'a>,
    second: &'c Ctx<'a>,
) -> Option<(&'c Ctx<'a>, &'c Ctx<'a>)> {
    match (first.binding, second.binding) {
        (atip::Binding::Mcp, _) => Some((first, second)),
        (_, atip::Binding::Mcp) => Some((second, first)),
        _ => None,
    }
}

fn takes(ctx: &Ctx<'_>, id: &str, name: &str) -> bool {
    ctx.arguments(id)
        .iter()
        .any(|argument| atip::catalog::name_of(argument) == name)
}

/// Whether, of the two bindings, the MCP one gives the keys of `id` itself: the other one's operation takes
/// `idempotencyKey`, no MCP operation does (a server gives the keys of the whole tool), and the tool declares a minor
/// that has this.
fn fills_keys(first: &Ctx<'_>, second: &Ctx<'_>, id: &str) -> bool {
    mcp_and_other(first, second).is_some_and(|(mcp, other)| {
        mcp.minor() != atip::CONTRACT_VERSION
            && takes(other, id, KEY)
            && mcp
                .catalog
                .as_ref()
                .is_some_and(|catalog| !catalog.operations.keys().any(|id| takes(mcp, id, KEY)))
    })
}

/// Whether, of the two bindings, the MCP one leaves `planDigest` out of `id`, which remembers plans (ATIP-0041 1.7).
fn hides_digest(first: &Ctx<'_>, second: &Ctx<'_>, id: &str) -> bool {
    mcp_and_other(first, second).is_some_and(|(mcp, other)| {
        mcp.op(id)
            .is_some_and(|operation| operation["planMemory"].is_object())
            && !takes(mcp, id, DIGEST)
            && takes(other, id, DIGEST)
    })
}

/// `L1.parity-catalog`: the operation documents both catalogs hold are equal once the removals of ATIP-0025 2.1 are made
/// (every argument's `cli`, `input.batch`, `input.maxItems`, batch and artifact outputs; ATIP-0025 1.1), apart from the
/// `examples` of the built-in `schema` operation.
fn catalog(first: &mut Ctx<'_>, second: &Ctx<'_>) {
    const ID: &str = "L1.parity-catalog";
    let (Some(_), Some(theirs)) = (first.catalog.clone(), second.catalog.clone()) else {
        first.fail(
            ID,
            Detail::new(
                "parity-catalog",
                "one of the bindings answers no schema tree: there is no catalog to compare",
            ),
        );
        return;
    };
    let (a, b) = (first.binding.as_str(), second.binding.as_str());
    for id in shared(first, second) {
        let (Some(ours), Some(other)) = (first.op(&id).cloned(), theirs.operation(&id)) else {
            first.unprovided(
                ID,
                Detail::new(
                    "parity-catalog",
                    format!("the operation document of {id} was not read on both bindings"),
                ),
            );
            continue;
        };
        let filled = fills_keys(first, second, &id);
        let unshown = hides_digest(first, second, &id);
        let (ours, other) = (
            normalize_for_parity(&id, &ours, filled, unshown),
            normalize_for_parity(&id, other, filled, unshown),
        );
        if let Some(at) = differences(&ours, &other).first() {
            first.fail(
                ID,
                Detail::new(
                    "parity-catalog",
                    format!(
                        "the operation document of {id} differs on {a} and {b} at {}",
                        show(&ours, &other, at)
                    ),
                ),
            );
        }
        first.judged(ID);
    }
}

/// The operation a request of `schema` asks the document of, and what an MCP binding may leave out of that document
/// (`normalize_for_parity`).
struct Shown {
    operation: String,
    filled: bool,
    unshown: bool,
}

/// The envelope of a request as two bindings are compared. Where the operation remembers plans, the digest of the commit
/// step is left out: a binding that knows the party omits it and one that does not keeps it (ATIP-0025 1.1). So is the
/// digest of the data where the MCP server does not show it (`unshown`, ATIP-0041 1.7). Where `schema` answers with an
/// operation document (`shown`), that document is compared as the catalogs' are.
fn comparable<'e>(
    envelope: &'e Value,
    shown: Option<&Shown>,
    remembers: bool,
    unshown: bool,
) -> Cow<'e, Value> {
    let step = remembers && !envelope["meta"]["next"][0]["arguments"][DIGEST].is_null();
    let data = unshown && !envelope["data"][DIGEST].is_null();
    let shown = shown.filter(|_| envelope["data"]["kind"] == "operation");
    if !step && !data && shown.is_none() {
        return Cow::Borrowed(envelope);
    }
    let mut envelope = envelope.clone();
    if step && let Some(arguments) = envelope["meta"]["next"][0]["arguments"].as_object_mut() {
        arguments.remove(DIGEST);
    }
    if data && let Some(data) = envelope["data"].as_object_mut() {
        data.remove(DIGEST);
    }
    if let Some(shown) = shown {
        envelope["data"] = normalize_for_parity(
            &shown.operation,
            &envelope["data"],
            shown.filled,
            shown.unshown,
        );
    }
    Cow::Owned(envelope)
}

/// Whether `envelope`, a preview's answered on `binding`, is an MCP server's that shows no digest (ATIP-0041 1.7).
fn shows_no_digest(binding: atip::Binding, envelope: &Value) -> bool {
    binding == atip::Binding::Mcp
        && envelope["data"]["committed"] == false
        && envelope["data"][DIGEST].is_null()
}

/// `L1.parity-answers`: each request the fixture lists to succeed (`ok`, `paged`, `preview`, the `async` start) of an
/// operation both catalogs hold answers the same envelope on both bindings, apart from the places where a second run on
/// the first binding answers otherwise, and from what the catalogs may differ in where `schema` answers an operation
/// document (ATIP-0025 1.1, 2.1).
fn answers(first: &mut Ctx<'_>, second: &mut Ctx<'_>) -> Res<()> {
    const ID: &str = "L1.parity-answers";
    let (a, b) = (first.binding.as_str(), second.binding.as_str());
    let mut ids = shared(first, second);
    // the documents are compared whole; the requests are those of this run's part, the same on both bindings
    let part = first.operation_ids();
    ids.retain(|id| part.contains(id));
    let mut requests = Vec::new();
    for id in ids.iter().filter(|id| !first.fixture.is_not_run(id)) {
        let entries = first.fixture.entries(id);
        let filled = fills_keys(first, second, id);
        let remembers = first
            .op(id)
            .is_some_and(|operation| operation["planMemory"].is_object());
        requests.extend(
            entries
                .ok
                .iter()
                .chain(&entries.paged)
                .chain(&entries.preview)
                .chain(
                    entries
                        .asynchronous
                        .iter()
                        .map(|asynchronous| &asynchronous.start),
                )
                .map(|invocation| {
                    let mut request = Request::step(&invocation.step());
                    if filled {
                        request.arguments.remove(KEY);
                    }
                    let shown = request
                        .arguments
                        .get("operation")
                        .and_then(Value::as_str)
                        .filter(|_| id == "schema")
                        .map(|operation| Shown {
                            operation: operation.to_string(),
                            filled: fills_keys(first, second, operation),
                            unshown: hides_digest(first, second, operation),
                        });
                    (request, shown, remembers)
                }),
        );
    }
    if requests.is_empty() {
        first.no_subject(
            ID,
            "the fixture lists no request of an operation both bindings serve",
            |whole| {
                whole.catalog_ids().iter().any(|id| {
                    let entries = whole.fixture.entries(id);
                    !(entries.ok.is_empty()
                        && entries.paged.is_empty()
                        && entries.preview.is_empty()
                        && entries.asynchronous.is_none())
                })
            },
        );
        return Ok(());
    }
    for (request, shown, remembers) in requests {
        let shown = shown.as_ref();
        let ours = first.send(&request)?;
        let theirs = second.send(&request)?;
        let (Some(one), Some(other)) = (ours.envelope(), theirs.envelope()) else {
            first.fail_at(
                ID,
                &theirs,
                format!(
                    "{} answered {} on {a} and {} on {b}",
                    request.operation,
                    ours.outcome_words(),
                    theirs.outcome_words()
                ),
            );
            continue;
        };
        let unshown = remembers
            && (shows_no_digest(first.binding, one) || shows_no_digest(second.binding, other));
        let (one, other) = (
            comparable(one, shown, remembers, unshown),
            comparable(other, shown, remembers, unshown),
        );
        if differences(&one, &other).is_empty() {
            first.judged(ID);
            continue;
        }
        // Again from another process: what varies between two processes is not the binding's difference.
        first.driver.restart();
        let again = first.send(&request)?;
        let varying = again.envelope().map_or_default(|again| {
            differences(&one, &comparable(again, shown, remembers, unshown))
        });
        if let Some(at) = beyond(&one, &other, &varying).first() {
            first.fail_at(
                ID,
                &theirs,
                format!(
                    "{} answers otherwise on {a} and {b}, at {}",
                    request.operation,
                    show(&one, &other, at)
                ),
            );
        }
        first.judged(ID);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::normalize_for_parity;

    #[test]
    fn a_filled_key_leaves_no_rule_about_it_and_the_reconciliation_code() {
        let declared = json!({
            "operation": "send",
            "arguments": [{ "name": "to" }, { "name": "room" }, "idempotencyKey"],
            "constraints": [
                { "rule": "exactlyOne", "names": ["to", "room", "idempotencyKey"] },
                { "rule": "atMostOne", "names": ["to", "room"] },
                { "rule": "atLeastOne", "names": ["idempotencyKey", "to", "room"] },
                { "rule": "atMostOne", "names": ["idempotencyKey", "to"] },
                { "rule": "requires", "if": { "name": "to" }, "require": ["idempotencyKey"] },
                { "rule": "forbids", "if": { "name": "idempotencyKey" }, "forbid": ["to"] },
            ],
            "errors": ["IDEMPOTENCY_OUTCOME_REQUIRED", "IDEMPOTENCY_WINDOW_EXPIRED", "ROOM_NOT_FOUND"],
        });
        let shown = json!({
            "operation": "send",
            "arguments": [{ "name": "to" }, { "name": "room" }],
            "constraints": [{ "rule": "atMostOne", "names": ["to", "room"] }],
            "errors": ["IDEMPOTENCY_OUTCOME_REQUIRED", "ROOM_NOT_FOUND"],
        });
        let filled = |document| normalize_for_parity("send", document, true, false);
        assert_eq!(filled(&declared), filled(&shown));
        assert_eq!(filled(&declared)["constraints"], shown["constraints"]);
        assert_eq!(filled(&declared)["errors"], shown["errors"]);
    }
}
