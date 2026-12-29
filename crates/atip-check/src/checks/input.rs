//! The checks of the input document (ATIP-0019 1 to 4, ATIP-0024 1.1, ATIP-0023 1.1; ATIP-0020): an unknown argument, a wrong type, a missing
//! required argument, each domain bound, each constraint and each validator are refused with the pointer of the
//! argument, before any state is read.
//!
//! Every request is generated from a complete input document of the operation ([`Ctx::covered`]) by changing the fewest
//! arguments, so that it breaks exactly the rule it probes. `write` and `destructive` operations are probed only when
//! the fixture lists a request of theirs.

use serde_json::{Map, Value, json};

use super::{Ctx, Res, valid_value};
use crate::driver::{Answer, Request, State};
use crate::report::{CheckResult, Detail};

/// Runs the checks of this module.
pub fn run(ctx: &mut Ctx<'_>) -> Res<()> {
    if !ctx.deep || ctx.catalog.is_none() {
        return Ok(());
    }
    let covered = ctx.covered();
    let unlisted = ctx.unlisted_writes();
    let missing_requests: Vec<String> = ctx
        .asked_operations()
        .iter()
        .filter(|asked| !covered.iter().any(|(id, _)| id == *asked))
        .cloned()
        .collect();
    for id in [
        "L1.input-unknown",
        "L1.input-type",
        "L1.input-missing",
        "L1.domains",
        "L1.numbers",
        "L1.constraints",
        "L1.validators",
    ] {
        if !unlisted.is_empty() {
            ctx.note(
                id,
                format!(
                    "writes no fixture request covers, not probed: {}",
                    unlisted.join(", ")
                ),
            );
        }
        for operation in &missing_requests {
            ctx.unprovided(
                id,
                Detail::new(
                    "missing-fixture-entry",
                    format!("the run is asked for {operation}, and the fixture lists no request of it to change"),
                ),
            );
        }
    }
    if ctx.begins("L1.input-unknown") {
        unknown(ctx, &covered)?;
    }
    if ctx.begins("L1.input-type") {
        types(ctx, &covered)?;
    }
    if ctx.begins("L1.input-missing") {
        missing(ctx, &covered)?;
    }
    if ctx.begins("L1.domains") {
        domains(ctx, &covered)?;
    }
    if ctx.begins("L1.numbers") {
        numbers(ctx, &covered)?;
    }
    if ctx.begins("L1.constraints") {
        constraints(ctx, &covered)?;
    }
    if ctx.begins("L1.validators") {
        validators(ctx, &covered)?;
    }
    if ctx.begins("L1.check-order") {
        check_order(ctx, &covered)?;
    }
    Ok(())
}

/// Whether `answer` is a refusal whose `field` is `field` or a pointer below it.
fn refused_at(answer: &Answer, field: &str) -> bool {
    answer.refused()
        && answer
            .field()
            .is_some_and(|got| got == field || got.starts_with(&format!("{field}/")))
}

/// Whether the binding carries `request`; one it cannot is noted under `id` as `what` and not sent: it probes nothing of
/// the operation's input (an `id` that is no path segment on HTTP, a body argument on a route that takes no `QUERY`).
fn carried(ctx: &mut Ctx<'_>, id: &'static str, request: &Request, what: &str) -> bool {
    match ctx.carries(request) {
        Ok(()) => true,
        Err(why) => {
            ctx.skip(
                id,
                format!(
                    "{what} {} {}: {why}",
                    request.operation,
                    Value::Object(request.arguments.clone())
                ),
            );
            false
        }
    }
}

/// Sends `probes` (each with what it should be refused at) and fails `id` for each one not refused there.
fn expect_refused(
    ctx: &mut Ctx<'_>,
    id: &'static str,
    probes: Vec<(Request, String, &'static str)>,
) -> Res<()> {
    let mut sent = Vec::new();
    for probe in probes {
        if carried(ctx, id, &probe.0, probe.2) {
            sent.push(probe);
        }
    }
    let probes = sent;
    let requests: Vec<Request> = probes
        .iter()
        .map(|(request, _, _)| request.clone().must_refuse())
        .collect();
    let answers = ctx.send_many(&requests)?;
    for ((_, field, what), answer) in probes.into_iter().zip(answers) {
        if refused_at(&answer, &field) {
            ctx.judged(id);
            super::documents::no_echo(ctx, &answer);
        } else {
            ctx.fail_at(
                id,
                &answer,
                format!(
                    "{what} {} answered {}, not a refusal at {field}",
                    answer.describe(),
                    answer.outcome_words()
                ),
            );
        }
    }
    Ok(())
}

/// `L1.input-unknown`: a key that is no argument is refused with `INPUT_INVALID`, `field` its pointer (ATIP-0024 1.1 step 2).
fn unknown(ctx: &mut Ctx<'_>, covered: &[(String, Map<String, Value>)]) -> Res<()> {
    const ID: &str = "L1.input-unknown";
    let probes = covered
        .iter()
        .map(|(id, base)| {
            (
                Request::new(id.clone(), base.clone()).with("bogusXyz", json!(1)),
                "/bogusXyz".to_string(),
                "an unknown argument:",
            )
        })
        .collect();
    expect_refused(ctx, ID, probes)
}

/// A JSON value of another type than `argument` takes.
fn wrong_type(argument: &Value) -> Option<Value> {
    let value = match atip::catalog::value_type_of(argument) {
        "boolean" => json!("yes"),
        "integer" | "number" => json!("1"),
        "string" | "enum" | "path" => json!(1),
        _ => return None,
    };
    Some(if atip::catalog::is_repeatable(argument) {
        json!([value])
    } else {
        value
    })
}

/// `L1.input-type`: each argument given a value of another JSON type is refused at its pointer (ATIP-0019 1.1, ATIP-0024 1.1).
fn types(ctx: &mut Ctx<'_>, covered: &[(String, Map<String, Value>)]) -> Res<()> {
    const ID: &str = "L1.input-type";
    let mut probes = Vec::new();
    for (id, base) in covered {
        for argument in ctx.arguments(id) {
            let name = atip::catalog::name_of(&argument).to_string();
            // A control argument is a flag on the CLI: its type is the argv parser's, which `L1.argv-grammar` reads.
            if atip::step::is_control(&name) {
                continue;
            }
            if let Some(value) = wrong_type(&argument) {
                probes.push((
                    Request::new(id.clone(), base.clone()).with(&name, value),
                    atip::pointer([name.as_str()]),
                    "a wrong type:",
                ));
            }
        }
    }
    expect_refused(ctx, ID, probes)
}

/// `L1.input-missing`: each required argument left out is refused at its pointer (ATIP-0024 1.1).
fn missing(ctx: &mut Ctx<'_>, covered: &[(String, Map<String, Value>)]) -> Res<()> {
    const ID: &str = "L1.input-missing";
    let mut probes = Vec::new();
    for (id, base) in covered {
        for argument in ctx.arguments(id) {
            if !atip::catalog::is_required(&argument) || ctx.fills(&argument) {
                continue;
            }
            let name = atip::catalog::name_of(&argument).to_string();
            probes.push((
                Request::new(id.clone(), base.clone()).without(&name),
                atip::pointer([name.as_str()]),
                "a missing argument:",
            ));
        }
    }
    if probes.is_empty() {
        ctx.set(ID, CheckResult::Unsupported);
        return Ok(());
    }
    expect_refused(ctx, ID, probes)
}

/// The values just outside `domain`, and those just inside it, that the profile of ATIP-0020 lets the checker make.
fn domain_values(argument: &Value) -> (Vec<Value>, Vec<Value>) {
    let domain = &argument["domain"];
    let (mut outside, mut inside) = (Vec::new(), Vec::new());
    let integer = atip::catalog::value_type_of(argument) == "integer";
    let number = |value: f64| -> Value {
        if integer {
            #[expect(
                clippy::cast_possible_truncation,
                reason = "a bound of an integer domain is a whole number within the safe range"
            )]
            let whole = value as i64;
            json!(whole)
        } else {
            json!(value)
        }
    };
    let step = if integer { 1.0 } else { 0.5 };
    // Past a magnitude of 2^53 a step of 0.5 is lost to rounding: the next double outside the bound is then the witness.
    let below = |bound: f64| {
        let value = bound - step;
        if value < bound {
            value
        } else {
            bound.next_down()
        }
    };
    let above = |bound: f64| {
        let value = bound + step;
        if value > bound {
            value
        } else {
            bound.next_up()
        }
    };
    if let Some(minimum) = domain["minimum"].as_f64() {
        outside.push(number(below(minimum)));
        inside.push(number(minimum));
    }
    if let Some(maximum) = domain["maximum"].as_f64() {
        if maximum < 9_007_199_254_740_991.0 {
            outside.push(number(above(maximum)));
        }
        inside.push(number(maximum));
    }
    if let Some(low) = domain["exclusiveMinimum"].as_f64() {
        outside.push(number(low));
    }
    if let Some(high) = domain["exclusiveMaximum"].as_f64() {
        outside.push(number(high));
    }
    if let Some(length) = domain["minLength"].as_u64().filter(|length| *length > 0) {
        outside.push(json!("a".repeat(usize::try_from(length - 1).unwrap_or(0))));
    }
    if let Some(length) = domain["maxLength"].as_u64().filter(|length| *length < 4096) {
        outside.push(json!("a".repeat(usize::try_from(length + 1).unwrap_or(0))));
    }
    if atip::catalog::value_type_of(argument) == "enum" {
        outside.push(json!("nosuch-xyz"));
    }
    (outside, inside)
}

/// The request a value of the argument `name` is probed in (ATIP-0023 1.1): the first of `requests` that, with `value`
/// put in, breaks no constraint of `constraints`, so that the answer speaks of the domain alone; else the index of the
/// constraint the first of them breaks. A value `outside` the domain makes its argument given, whatever it is. What the
/// fixture's `env` fills is not given (ATIP-0034 3.2 step 4), so a request is judged by what it holds.
fn request_for(
    arguments: &[Value],
    constraints: &[Value],
    requests: &[&Map<String, Value>],
    name: &str,
    value: &Value,
    outside: bool,
) -> Result<Map<String, Value>, usize> {
    let mut first = None;
    for request in requests {
        let mut document = (*request).clone();
        document.insert(name.to_string(), value.clone());
        let present =
            |other: &str| (outside && other == name) || given(arguments, &document, other);
        let at = constraints
            .iter()
            .position(|constraint| breaks(present, constraint, &document));
        match at {
            None => return Ok(document),
            Some(at) => {
                first.get_or_insert(at);
            }
        }
    }
    Err(first.unwrap_or_default())
}

/// Notes under `id` a probe `what` of the argument `name` that no request takes without breaking a constraint.
fn not_taken(
    ctx: &mut Ctx<'_>,
    id: &'static str,
    what: &str,
    operation: &str,
    name: &str,
    at: usize,
) {
    ctx.skip(
        id,
        format!(
            "{what} {operation} {name}: every request with it breaks a constraint, the first {operation} constraint {at}"
        ),
    );
}

/// `L1.domains`: each value just outside an argument's domain (and each of the fixture's `domainRejects`) is refused at
/// the argument's pointer, and the bounds themselves are not refused there (ATIP-0024 1.1, ATIP-0020). Each value is put
/// into the operation's covered request, or else into the first that keeps the constraints with it of the examples of a
/// `read`, or of the `ok` and `preview` requests the fixture lists of a write.
fn domains(ctx: &mut Ctx<'_>, covered: &[(String, Map<String, Value>)]) -> Res<()> {
    const ID: &str = "L1.domains";
    let mut outside_probes = Vec::new();
    let mut inside_probes = Vec::new();
    for (id, base) in covered {
        let rejects = ctx.fixture.entries(id).domain_rejects.clone();
        let Some(op) = ctx.op(id).cloned() else {
            continue;
        };
        let arguments = ctx.arguments(id);
        let constraints = op["constraints"].as_array().map_or(&[][..], Vec::as_slice);
        // a write is sent only as the fixture lists it: what an example of one reaches, no copy of the state holds
        let others: Vec<Map<String, Value>> = if ctx.effect(id) == "read" {
            op["examples"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(|example| example.as_object().cloned())
                .collect()
        } else {
            let entries = ctx.fixture.entries(id);
            entries
                .ok
                .iter()
                .chain(&entries.preview)
                .map(|invocation| invocation.arguments.clone())
                .collect()
        };
        let requests: Vec<&Map<String, Value>> = std::iter::once(base).chain(&others).collect();
        for argument in &arguments {
            let name = atip::catalog::name_of(argument).to_string();
            if name == "fields" || name == "cursor" || name == "planDigest" || name == "commit" {
                continue;
            }
            let (mut outside, inside) = domain_values(argument);
            outside.extend(rejects.get(&name).cloned().unwrap_or_default());
            let wrap = |value: Value| {
                if atip::catalog::is_repeatable(argument) {
                    json!([value])
                } else {
                    value
                }
            };
            let pointer = atip::pointer([name.as_str()]);
            for value in outside {
                let what = "a value outside the domain:";
                match request_for(
                    &arguments,
                    constraints,
                    &requests,
                    &name,
                    &wrap(value),
                    true,
                ) {
                    Ok(document) => {
                        let probe = Request::new(id.clone(), document);
                        outside_probes.push((probe, pointer.clone(), what));
                    }
                    Err(at) => not_taken(ctx, ID, what, id, &name, at),
                }
            }
            for value in inside {
                match request_for(
                    &arguments,
                    constraints,
                    &requests,
                    &name,
                    &wrap(value),
                    false,
                ) {
                    Ok(document) => {
                        inside_probes.push((Request::new(id.clone(), document), pointer.clone()));
                    }
                    Err(at) => not_taken(ctx, ID, "a bound of the domain:", id, &name, at),
                }
            }
        }
    }
    if outside_probes.is_empty() && inside_probes.is_empty() {
        ctx.set(ID, CheckResult::Unsupported);
        return Ok(());
    }
    expect_refused(ctx, ID, outside_probes)?;
    let mut inside = Vec::new();
    for probe in inside_probes {
        if carried(ctx, ID, &probe.0, "a bound of the domain:") {
            inside.push(probe);
        }
    }
    let inside_probes = inside;
    let requests: Vec<Request> = inside_probes
        .iter()
        .map(|(request, _)| request.clone())
        .collect();
    let answers = ctx.send_many(&requests)?;
    for ((_, pointer), answer) in inside_probes.into_iter().zip(answers) {
        if refused_at(&answer, &pointer) {
            ctx.fail_at(
                ID,
                &answer,
                format!(
                    "a bound of the domain {} was refused at {pointer}",
                    answer.describe()
                ),
            );
        }
    }
    Ok(())
}

/// Integers outside the safe integer range ±(2^53−1) (ATIP-0019 2): `2^53`, `-2^53`, and `2^53 + 1` (odd precision loss).
const UNSAFE_INTEGERS: [i64; 3] = [
    9_007_199_254_740_992,
    -9_007_199_254_740_992,
    9_007_199_254_740_993,
];

/// `L1.numbers`: each integer argument given an integer outside ±(2^53−1) is refused at its pointer, never rounded into
/// range (ATIP-0019 2).
fn numbers(ctx: &mut Ctx<'_>, covered: &[(String, Map<String, Value>)]) -> Res<()> {
    const ID: &str = "L1.numbers";
    let mut probes = Vec::new();
    for (id, base) in covered {
        let Some(op) = ctx.op(id).cloned() else {
            continue;
        };
        let arguments = ctx.arguments(id);
        let constraints = op["constraints"].as_array().map_or(&[][..], Vec::as_slice);
        let others: Vec<Map<String, Value>> = if ctx.effect(id) == "read" {
            op["examples"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(|example| example.as_object().cloned())
                .collect()
        } else {
            let entries = ctx.fixture.entries(id);
            entries
                .ok
                .iter()
                .chain(&entries.preview)
                .map(|invocation| invocation.arguments.clone())
                .collect()
        };
        let requests: Vec<&Map<String, Value>> = std::iter::once(base).chain(&others).collect();
        for argument in &arguments {
            if atip::catalog::value_type_of(argument) != "integer" {
                continue;
            }
            let name = atip::catalog::name_of(argument).to_string();
            let wrap = |value: Value| {
                if atip::catalog::is_repeatable(argument) {
                    json!([value])
                } else {
                    value
                }
            };
            let pointer = atip::pointer([name.as_str()]);
            for value in UNSAFE_INTEGERS {
                let what = "an integer outside the safe range:";
                match request_for(
                    &arguments,
                    constraints,
                    &requests,
                    &name,
                    &wrap(json!(value)),
                    true,
                ) {
                    Ok(document) => {
                        let probe = Request::new(id.clone(), document);
                        probes.push((probe, pointer.clone(), what));
                    }
                    Err(at) => not_taken(ctx, ID, what, id, &name, at),
                }
            }
        }
    }
    if probes.is_empty() {
        ctx.set(ID, CheckResult::Unsupported);
        return Ok(());
    }
    expect_refused(ctx, ID, probes)
}

/// Whether `document` gives `name` (ATIP-0023 1.1): present, with a value other than the default `arguments` declare.
fn given(arguments: &[Value], document: &Map<String, Value>, name: &str) -> bool {
    document.get(name).is_some_and(|value| {
        !arguments
            .iter()
            .find(|argument| atip::catalog::name_of(argument) == name)
            .is_some_and(|argument| atip::catalog::is_default(argument, value))
    })
}

/// The argument names of the member `key` of a constraint.
fn named<'a>(constraint: &'a Value, key: &str) -> impl Iterator<Item = &'a str> {
    constraint[key]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
}

/// Whether a constraint (as JSON) is broken by `document` (ATIP-0023 1.1); `arguments` are the declarations of the
/// operation's full argument set, which say what an argument's default is.
pub fn broken(arguments: &[Value], constraint: &Value, document: &Map<String, Value>) -> bool {
    let given = |name: &str| given(arguments, document, name);
    breaks(given, constraint, document)
}

/// [`broken`] where `given` says which arguments `document` gives.
fn breaks(given: impl Fn(&str) -> bool, constraint: &Value, document: &Map<String, Value>) -> bool {
    let count = named(constraint, "names")
        .filter(|name| given(name))
        .count();
    match constraint["rule"].as_str().unwrap_or_default() {
        "atLeastOne" => count < 1,
        "exactlyOne" => count != 1,
        "atMostOne" => count > 1,
        rule @ ("requires" | "forbids") => {
            let when = &constraint["if"];
            let name = when["name"].as_str().unwrap_or_default();
            let values = when["in"].as_array();
            let holds = given(name)
                && values.is_none_or(|values| {
                    document.get(name).is_some_and(|value| match value {
                        Value::Array(items) => items.iter().any(|item| values.contains(item)),
                        value => values.contains(value),
                    })
                });
            let key = if rule == "requires" {
                "require"
            } else {
                "forbid"
            };
            holds && named(constraint, key).any(|target| given(target) == (rule == "forbids"))
        }
        _ => false,
    }
}

/// The names of a constraint's arguments.
fn members(constraint: &Value) -> Vec<String> {
    ["names", "require", "forbid"]
        .into_iter()
        .flat_map(|key| named(constraint, key))
        .chain(constraint["if"]["name"].as_str())
        .map(str::to_string)
        .collect()
}

/// `L1.constraints`: for each constraint, a request that breaks it and nothing else is refused with its code (or
/// `INPUT_INVALID`) at the pointer of one of its arguments. A constraint no request can break alone is `entailed`
/// (ATIP-0023 1.1).
fn constraints(ctx: &mut Ctx<'_>, covered: &[(String, Map<String, Value>)]) -> Res<()> {
    const ID: &str = "L1.constraints";
    let catalog = ctx.catalog.clone().unwrap_or_default();
    let mut probes = Vec::new();
    let mut entailed = Vec::new();
    for (id, base) in covered {
        let Some(op) = ctx.op(id).cloned() else {
            continue;
        };
        let arguments = ctx.arguments(id);
        let examples: Vec<Map<String, Value>> = op["examples"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|example| example.as_object().cloned())
            .collect();
        let seen: Vec<&Map<String, Value>> = std::iter::once(base).chain(examples.iter()).collect();
        let value_of = |name: &str| {
            arguments
                .iter()
                .find(|argument| atip::catalog::name_of(argument) == name)
                .and_then(|argument| valid_value(argument, &seen))
        };
        let all: Vec<Value> = op["constraints"].as_array().cloned().unwrap_or_default();
        for (at, constraint) in all.iter().enumerate() {
            let names = members(constraint);
            if names
                .iter()
                .any(|name| name == "commit" || name == "planDigest")
            {
                continue;
            }
            let mut document = base.clone();
            let give = |document: &mut Map<String, Value>, name: &str| -> bool {
                match value_of(name) {
                    Some(value) => {
                        document.insert(name.to_string(), value);
                        true
                    }
                    None => false,
                }
            };
            let made = match constraint["rule"].as_str().unwrap_or_default() {
                "atLeastOne" | "exactlyOne" => {
                    for name in &names {
                        document.remove(name);
                    }
                    true
                }
                "atMostOne" => names.iter().take(2).all(|name| give(&mut document, name)),
                "requires" => {
                    let when = constraint["if"]["name"].as_str().unwrap_or_default();
                    let condition = match constraint["if"]["in"].get(0) {
                        Some(value) => {
                            document.insert(when.to_string(), value.clone());
                            true
                        }
                        None => give(&mut document, when),
                    };
                    for target in named(constraint, "require") {
                        document.remove(target);
                    }
                    condition
                }
                "forbids" => {
                    let when = constraint["if"]["name"].as_str().unwrap_or_default();
                    let condition = match constraint["if"]["in"].get(0) {
                        Some(value) => {
                            document.insert(when.to_string(), value.clone());
                            true
                        }
                        None => give(&mut document, when),
                    };
                    let target = named(constraint, "forbid")
                        .next()
                        .unwrap_or_default()
                        .to_string();
                    condition && give(&mut document, &target)
                }
                _ => false,
            };
            let place = format!("{id} constraint {at}");
            if !made {
                ctx.note(ID, format!("{place}: no valid value to break it with"));
                continue;
            }
            let others_hold = all
                .iter()
                .enumerate()
                .all(|(other, rule)| other == at || !broken(&arguments, rule, &document));
            let input = catalog.input_schema(&op);
            let input_ok = atip::schema::compile(&input).is_ok_and(|validator| {
                atip::schema::problems_of(&validator, &Value::Object(document.clone())).is_empty()
            });
            if !broken(&arguments, constraint, &document) || !others_hold || !input_ok {
                entailed.push(place);
                continue;
            }
            let code = constraint["code"]
                .as_str()
                .unwrap_or("INPUT_INVALID")
                .to_string();
            probes.push((
                Request::new(id.clone(), document).must_refuse(),
                code,
                names,
            ));
        }
    }
    if probes.is_empty() {
        if entailed.is_empty() {
            ctx.set(ID, CheckResult::Unsupported);
        } else {
            ctx.set(ID, CheckResult::Entailed);
            ctx.note(
                ID,
                format!("no request breaks alone: {}", entailed.join(", ")),
            );
        }
        return Ok(());
    }
    if !entailed.is_empty() {
        ctx.note(ID, format!("entailed: {}", entailed.join(", ")));
    }
    let requests: Vec<Request> = probes
        .iter()
        .map(|(request, _, _)| request.clone())
        .collect();
    let answers = ctx.send_many(&requests)?;
    for ((_, code, names), answer) in probes.into_iter().zip(answers) {
        let at_member = answer.field().is_some_and(|field| {
            names
                .iter()
                .any(|name| field == atip::pointer([name.as_str()]))
        });
        if answer.code() != Some(code.as_str()) || !answer.refused() || !at_member {
            ctx.fail_at(
                ID,
                &answer,
                format!(
                    "{} breaks a constraint and answered {}, not {code} at one of {names:?}",
                    answer.describe(),
                    answer.outcome_words()
                ),
            );
        }
    }
    Ok(())
}

/// `L1.validators`: every `rejects` document of every validator, sent in the state before `setup`, is refused with the
/// validator's code at one of its arguments: a validator reads no state (ATIP-0023 1.1, ATIP-0024 1.1).
fn validators(ctx: &mut Ctx<'_>, covered: &[(String, Map<String, Value>)]) -> Res<()> {
    const ID: &str = "L1.validators";
    let catalog = ctx.catalog.clone().unwrap_or_default();
    let mut probes = Vec::new();
    for (id, _) in covered {
        let Some(op) = catalog.operation(id) else {
            continue;
        };
        let rejects = catalog
            .schemas
            .get(id)
            .map_or(Value::Null, |answer| answer["rejects"].clone());
        for (at, validator) in op["validators"]
            .as_array()
            .into_iter()
            .flatten()
            .enumerate()
        {
            let code = validator["code"].as_str().unwrap_or_default().to_string();
            let names: Vec<String> = validator["arguments"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(|name| name.as_str().map(str::to_string))
                .collect();
            for document in rejects[at].as_array().into_iter().flatten() {
                let arguments = document.as_object().cloned().unwrap_or_default();
                probes.push((
                    Request::new(id.clone(), arguments)
                        .in_state(State::WithoutSetup)
                        .must_refuse(),
                    code.clone(),
                    names.clone(),
                ));
            }
        }
    }
    if probes.is_empty() {
        ctx.set(ID, CheckResult::Unsupported);
        return Ok(());
    }
    let requests: Vec<Request> = probes
        .iter()
        .map(|(request, _, _)| request.clone())
        .collect();
    let answers = ctx.send_many(&requests)?;
    for ((_, code, names), answer) in probes.into_iter().zip(answers) {
        let at_member = answer.field().is_some_and(|field| {
            names.iter().any(|name| {
                refused_at(&answer, &atip::pointer([name.as_str()])) && field.starts_with('/')
            })
        });
        if answer.code() != Some(code.as_str()) || !at_member {
            ctx.fail_at(
                ID,
                &answer,
                format!(
                    "the reject {} answered {}, not {code} at one of {names:?}",
                    answer.describe(),
                    answer.outcome_words()
                ),
            );
        }
    }
    Ok(())
}

/// `L1.check-order`: the stateless checks come before any state is read: an unknown argument is refused the same way
/// in the state before `setup` as in the fixture state (ATIP-0024 1.1).
fn check_order(ctx: &mut Ctx<'_>, covered: &[(String, Map<String, Value>)]) -> Res<()> {
    const ID: &str = "L1.check-order";
    let mut requests = Vec::new();
    for (id, base) in covered {
        let request = Request::new(id.clone(), base.clone())
            .with("bogusXyz", json!(1))
            .in_state(State::WithoutSetup)
            .must_refuse();
        if carried(ctx, ID, &request, "an unknown argument:") {
            requests.push(request);
        }
    }
    if requests.is_empty() {
        ctx.no_subject(ID, "no operation has a request to probe", |whole| {
            !whole.covered().is_empty()
        });
        return Ok(());
    }
    let answers = ctx.send_many(&requests)?;
    for answer in answers {
        if !refused_at(&answer, "/bogusXyz") {
            ctx.fail_at(
                ID,
                &answer,
                format!(
                    "without the fixture state, an unknown argument {} answered {}: the request read state before its stateless checks",
                    answer.describe(),
                    answer.outcome_words()
                ),
            );
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::domain_values;

    #[test]
    fn a_bound_too_large_for_a_half_step_gets_the_next_double_outside_it() {
        let argument = json!({"name": "weight", "valueType": "number", "domain": {"minimum": -1e20, "maximum": 1e20}});
        let (outside, inside) = domain_values(&argument);
        assert_eq!(inside, [json!(-1e20), json!(1e20)]);
        // A maximum past 2^53 gets no witness above it; the minimum gets the next double below.
        assert_eq!(outside.len(), 1);
        assert!(outside[0].as_f64().is_some_and(|value| value < -1e20));
        let small =
            json!({"name": "ratio", "valueType": "number", "domain": {"minimum": 0, "maximum": 1}});
        assert_eq!(domain_values(&small).0, [json!(-0.5), json!(1.5)]);
    }
}
