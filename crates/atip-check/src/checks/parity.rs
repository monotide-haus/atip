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
    let theirs: BTreeSet<String> = second.operation_ids().into_iter().collect();
    let ours = first.operation_ids();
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
/// and collections reachable on that binding, and `idempotencyKey` is omitted where one binding is an MCP server that
/// gives the keys (`filled`).
fn normalize_for_parity(id: &str, operation: &Value, filled: bool) -> Value {
    let mut projected = atip::catalog::project_operation(operation);
    if let Some(object) = projected.as_object_mut() {
        if id == "schema" {
            object.remove("examples");
        }
        if filled {
            without_key(object);
        }
    }
    projected
}

/// An operation document without the argument `idempotencyKey`, in its arguments and its examples.
fn without_key(operation: &mut Map<String, Value>) {
    if let Some(arguments) = operation.get_mut("arguments").and_then(Value::as_array_mut) {
        arguments.retain(|argument| atip::catalog::name_of(argument) != KEY);
        if arguments.is_empty() {
            operation.remove("arguments");
        }
    }
    if let Some(examples) = operation.get_mut("examples").and_then(Value::as_array_mut) {
        for example in examples.iter_mut().filter_map(Value::as_object_mut) {
            example.remove(KEY);
        }
    }
}

/// The argument an MCP server that gives idempotency keys leaves out of its catalog (ATIP-0025 2.1, ATIP-0043 1 step 9).
const KEY: &str = "idempotencyKey";

/// Whether, of the two bindings, the MCP one gives the keys of `id` itself: its operation takes no `idempotencyKey`, the
/// other one's does, and the tool declares a minor that has this.
fn fills_keys(first: &Ctx<'_>, second: &Ctx<'_>, id: &str) -> bool {
    let (mcp, other) = match (first.binding, second.binding) {
        (atip::Binding::Mcp, _) => (first, second),
        (_, atip::Binding::Mcp) => (second, first),
        _ => return false,
    };
    let takes = |ctx: &Ctx<'_>| {
        ctx.arguments(id)
            .iter()
            .any(|argument| atip::catalog::name_of(argument) == KEY)
    };
    mcp.minor() != atip::CONTRACT_VERSION && !takes(mcp) && takes(other)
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
        let (ours, other) = (
            normalize_for_parity(&id, &ours, filled),
            normalize_for_parity(&id, other, filled),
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

/// The envelope as two bindings are compared. Where the operation remembers plans, the digest of the commit step is left
/// out: a binding that knows the party omits it and one that does not keeps it (ATIP-0025 1.1).
fn comparable(envelope: &Value, remembers: bool) -> Cow<'_, Value> {
    if !remembers || envelope["meta"]["next"][0]["arguments"]["planDigest"].is_null() {
        return Cow::Borrowed(envelope);
    }
    let mut envelope = envelope.clone();
    if let Some(arguments) = envelope["meta"]["next"][0]["arguments"].as_object_mut() {
        arguments.remove("planDigest");
    }
    Cow::Owned(envelope)
}

/// `L1.parity-answers`: each request the fixture lists to succeed (`ok`, `paged`, `preview`, the `async` start) of an
/// operation both catalogs hold answers the same envelope on both bindings, apart from the places where a second run on
/// the first binding answers otherwise (ATIP-0025 1.1).
fn answers(first: &mut Ctx<'_>, second: &mut Ctx<'_>) -> Res<()> {
    const ID: &str = "L1.parity-answers";
    let (a, b) = (first.binding.as_str(), second.binding.as_str());
    let ids = shared(first, second);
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
                    (request, remembers)
                }),
        );
    }
    if requests.is_empty() {
        first.unprovided(
            ID,
            Detail::new(
                "missing-fixture-entry",
                "the fixture lists no request of an operation both bindings serve",
            ),
        );
        return Ok(());
    }
    for (request, remembers) in requests {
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
        let (one, other) = (comparable(one, remembers), comparable(other, remembers));
        if differences(&one, &other).is_empty() {
            first.judged(ID);
            continue;
        }
        // Again from another process: what varies between two processes is not the binding's difference.
        first.driver.restart();
        let again = first.send(&request)?;
        let varying = again
            .envelope()
            .map_or_default(|again| differences(&one, &comparable(again, remembers)));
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
