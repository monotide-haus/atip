//! The checks of the input document: `--input` beside flags, its control members and its framing.

use std::collections::{BTreeMap, BTreeSet};

use serde_json::{Map, Value, json};

use super::flags::{compared, differences, flag_form, same_answer};
use super::{argv_of, before_json, one_per, refuses_malformed, send_call, send_calls};
use crate::checks::input::broken;
use crate::checks::{Ctx, Res};
use crate::driver::cli::render;
use crate::exec::Call;
use crate::report::{CheckResult, Detail};

/// Another value than `value` for `argument`, one the merge can tell apart.
fn other_value(argument: &Value, value: &Value) -> Option<Value> {
    match value {
        Value::String(text) => match atip::catalog::value_type_of(argument) {
            "enum" => argument["possibleValues"]
                .as_array()?
                .iter()
                .find(|other| *other != value)
                .cloned(),
            _ => Some(json!(format!("{text}x"))),
        },
        Value::Number(number) => number.as_i64().map(|n| json!(n + 1)),
        _ => None,
    }
}

/// `arguments` of the operation `id` in a form that changes nothing: as they are for a `read` operation and a preview,
/// else with `dryRun` where the operation declares it. `None` for a write that has no such form.
pub(crate) fn changing_nothing(
    ctx: &Ctx<'_>,
    id: &str,
    full: &[Value],
    arguments: &Map<String, Value>,
) -> Option<Map<String, Value>> {
    let declares = |name: &str| {
        full.iter()
            .any(|argument| atip::catalog::name_of(argument) == name)
    };
    let committed = arguments.get("commit") == Some(&Value::Bool(true));
    if ctx.effect(id) == "read" || (declares("commit") && !committed) {
        return Some(arguments.clone());
    }
    declares("dryRun").then(|| {
        let mut dry = arguments.clone();
        dry.insert("dryRun".to_string(), Value::Bool(true));
        dry
    })
}

/// `argv` with `--input` holding `document`.
fn with_input(argv: &[String], document: &Value) -> Call {
    before_json(argv, [format!("--input={document}")])
}

/// `L1.input-conflict`: an argument given on argv and in `--input` with different values is `INPUT_CONFLICT` at its
/// pointer, and with the same value it merges (ATIP-0034 3.2). Every request that can give an argument twice is refused
/// with two values. That equal values merge is the parser's: an argument of each value type shows it, in a `read` request
/// where one gives the type, else in another that changes nothing; where no request does, the write with the smallest id
/// shows it as it is.
pub(crate) fn input_conflict(ctx: &mut Ctx<'_>) -> Res<()> {
    const ID: &str = "L1.input-conflict";
    let mut names = Vec::new();
    let mut calls = Vec::new();
    // Per value type: the argv, the argument and its value.
    let mut merged = BTreeMap::new();
    let mut written = None;
    // The samples of each type are picked from every part's requests; a request's own refusal is its part's to show.
    let mut requests = ctx.of_whole(compared);
    requests.sort_by_cached_key(|(id, _)| ctx.effect(id) != "read");
    let part = ctx.operation_ids();
    let mut given = false;
    for (id, arguments) in requests {
        let full = ctx.arguments(&id);
        let still = changing_nothing(ctx, &id, &full, &arguments);
        let Some(argv) = flag_form(&id, still.as_ref().unwrap_or(&arguments), &full) else {
            continue;
        };
        let mut first = true;
        for (name, value) in &arguments {
            if atip::step::is_control(name) {
                continue;
            }
            let Some(argument) = full
                .iter()
                .find(|argument| atip::catalog::name_of(argument) == name)
            else {
                continue;
            };
            let Some(other) = other_value(argument, value) else {
                continue;
            };
            if first {
                first = false;
                given = true;
                if part.contains(&id) {
                    names.push(name.clone());
                    calls.push(with_input(&argv, &json!({ name.as_str(): other })));
                }
            }
            let sample = || (argv.clone(), name.clone(), value.clone());
            if still.is_some() {
                let kind = atip::catalog::value_type_of(argument).to_string();
                merged.entry(kind).or_insert_with(sample);
            } else if written.is_none() {
                written = Some(sample());
            }
        }
    }
    if !given {
        ctx.unprovided(
            ID,
            Detail::new(
                "missing-fixture-entry",
                "no request gives a string or number argument to give twice",
            ),
        );
        return Ok(());
    }
    if merged.is_empty() {
        merged.extend(written.map(|sample| (String::new(), sample)));
    }
    // One call with `--input` and one without per request, however many of its arguments are sampled.
    let mut samples: BTreeMap<Vec<String>, Map<String, Value>> = BTreeMap::new();
    for (argv, name, value) in merged.into_values() {
        samples.entry(argv).or_default().insert(name, value);
    }
    for (argv, document) in &samples {
        calls.push(with_input(argv, &json!(document)));
        calls.push(Call::new(argv.clone()));
    }
    let answers = send_calls(ctx, &calls)?;
    let (refused, pairs) = answers.split_at(names.len());
    for (name, answer) in names.iter().zip(refused) {
        if answer.code() != Some("INPUT_CONFLICT")
            || answer.field() != Some(atip::pointer([name.as_str()]).as_str())
        {
            ctx.fail_at(ID, answer, format!("{name} given twice with different values answered {}, not INPUT_CONFLICT at /{name}", answer.outcome_words()));
        }
    }
    for (document, [same, alone]) in samples.values().zip(pairs.as_chunks().0) {
        if same.code() == Some("INPUT_CONFLICT") || same.ok() != alone.ok() {
            let given: Vec<&str> = document.keys().map(String::as_str).collect();
            ctx.fail_at(
                ID,
                same,
                format!(
                    "{} given twice with one value answered {}, alone {}",
                    given.join(", "),
                    same.outcome_words(),
                    alone.outcome_words()
                ),
            );
        }
    }
    Ok(())
}

/// `L1.control-in-document`: each control argument an operation takes, inside `--input`, is refused with `INPUT_INVALID`,
/// reason `CONTROL_IN_DOCUMENT`, at its pointer (ATIP-0019 4.2, ATIP-0034 3.1).
pub(crate) fn control_in_document(ctx: &mut Ctx<'_>) -> Res<()> {
    const ID: &str = "L1.control-in-document";
    let samples: [(&str, Value); 6] = [
        ("commit", json!(true)),
        ("planDigest", json!("x")),
        ("limit", json!(1)),
        ("cursor", json!("x")),
        ("all", json!(true)),
        ("fields", json!(["x"])),
    ];
    let mut calls = Vec::new();
    let mut names = Vec::new();
    for (id, base) in ctx.covered() {
        let full = ctx.arguments(&id);
        for (name, value) in &samples {
            if !full
                .iter()
                .any(|argument| atip::catalog::name_of(argument) == *name)
            {
                continue;
            }
            let mut document: Map<String, Value> = base
                .iter()
                .filter(|(key, _)| !atip::step::is_control(key))
                .map(|(k, v)| (k.clone(), v.clone()))
                .collect();
            document.insert((*name).to_string(), value.clone());
            let mut argv: Vec<String> = atip::id::words(&id).map(str::to_string).collect();
            argv.push(format!("--input={}", Value::Object(document)));
            argv.push("--json".to_string());
            calls.push(Call::new(argv));
            names.push(*name);
        }
    }
    if calls.is_empty() {
        ctx.set(ID, CheckResult::Unsupported);
        return Ok(());
    }
    let answers = send_calls(ctx, &calls)?;
    for (name, answer) in names.into_iter().zip(answers) {
        let pointer = atip::pointer([name]);
        if answer.code() != Some("INPUT_INVALID")
            || answer.reason() != Some("CONTROL_IN_DOCUMENT")
            || answer.field() != Some(pointer.as_str())
        {
            ctx.fail_at(
                ID,
                &answer,
                format!(
                    "{name} inside --input answered {}, not CONTROL_IN_DOCUMENT at {pointer}",
                    answer.outcome_words()
                ),
            );
        }
    }
    Ok(())
}

/// The framing failures of `--input` for the operation `id`, which reads `max` bytes at most and takes a batch or none,
/// each with its reason.
fn framing_cases(id: &str, batch: bool, max: u64) -> Vec<(&'static str, Call)> {
    let one = |input: &str| argv_of(id, &[input, "--json"]);
    let piped = |bytes: Vec<u8>| argv_of(id, &["--input", "-", "--json"]).with_stdin(bytes);
    let padding = " ".repeat(usize::try_from(max).unwrap_or(4096) + 1);
    let long = piped(format!("{{}}{padding}").into_bytes());
    let twice = argv_of(id, &["--input={}", "--input={}", "--json"]);
    let mut cases = vec![
        ("NOT_JSON", one("--input={nope")),
        ("NOT_OBJECT", piped(b"42".to_vec())),
        ("EMPTY", one("--input=")),
        ("UNREADABLE", one("--input=./missing-xyz.json")),
        ("TOO_MANY_BYTES", long),
        ("SYNTAX", twice),
        ("SYNTAX", one("--input")),
    ];
    if !batch {
        cases.push(("BATCH_UNSUPPORTED", one("--input=[{}]")));
    }
    cases
}

/// `L1.input-framing`: each framing failure of `--input` is refused at `""` with its code and, when the tool gives one,
/// its reserved reason; `--input` given twice or without a value is `SYNTAX`, the reason required (ATIP-0033 2.4,
/// ATIP-0034 1 and 2). The framing is the parser's, by what an operation declares as its `input`: one operation for each
/// pair of `batch` and `maxBytes` is sent every case, a `read` one where one declares the pair.
pub(crate) fn input_framing(ctx: &mut Ctx<'_>) -> Res<()> {
    const ID: &str = "L1.input-framing";
    let mut covered = ctx.of_whole(Ctx::covered);
    covered.sort_by_cached_key(|(id, _)| (ctx.effect(id) != "read", id.clone()));
    let samples: Vec<(&str, bool, u64)> = one_per(covered.iter().map(|(id, _)| {
        let op = ctx.op(id);
        let batch = op.is_some_and(|op| op["input"]["batch"] == true);
        let max = op
            .and_then(|op| op["input"]["maxBytes"].as_u64())
            .unwrap_or(4096);
        ((batch, max), (id.as_str(), batch, max))
    }))
    .collect();
    if samples.is_empty() {
        ctx.unprovided(
            ID,
            Detail::new("missing-fixture-entry", "no operation has a request"),
        );
        return Ok(());
    }
    let (mut reasons, calls): (Vec<&str>, Vec<Call>) = samples
        .iter()
        .flat_map(|&(id, batch, max)| framing_cases(id, batch, max))
        .unzip();
    let mut answers = send_calls(ctx, &calls)?;
    let limit = ctx.cli().timeout();
    for &(id, ..) in &samples {
        let call = argv_of(id, &["--input", "-", "--json"]).on_terminal();
        let tty = ctx.cli().run_on_terminal(&call, limit)?;
        ctx.seen(&tty);
        answers.push(tty);
        reasons.push("STDIN_TTY");
    }
    for (reason, answer) in reasons.into_iter().zip(answers) {
        let code = if reason == "TOO_MANY_BYTES" {
            "INPUT_TOO_LARGE"
        } else {
            "INPUT_INVALID"
        };
        let reason_ok = answer.reason().is_none_or(|got| got == reason);
        // argv at fault is answered by the table of ATIP-0033 2.4: the reason is required, a finer code takes its place
        let right = if reason == "SYNTAX" {
            refuses_malformed(&answer, reason, "")
        } else {
            answer.code() == Some(code) && answer.field() == Some("") && reason_ok
        };
        if !right {
            ctx.fail_at(
                ID,
                &answer,
                format!(
                    "a {reason} framing failure answered {}, not {code} ({reason}) at \"\"",
                    answer.outcome_words()
                ),
            );
        }
    }
    Ok(())
}

/// A scalar argument value rendered as an environment variable string, or `None` when the argument is not a scalar env
/// target (repeatable, `json`, `boolean`).
fn env_text(argument: &Value, value: &Value) -> Option<String> {
    if atip::catalog::is_repeatable(argument) {
        return None;
    }
    match atip::catalog::value_type_of(argument) {
        "string" | "enum" | "path" => value.as_str().map(str::to_string),
        "integer" | "number" => value.as_number().map(ToString::to_string),
        _ => None,
    }
}

/// Whether `candidate` lies within `domain`'s integer bounds and ±(2^53−1).
fn int_in_domain(domain: &Value, candidate: i64) -> bool {
    if candidate.unsigned_abs() > 9_007_199_254_740_991 {
        return false;
    }
    if let Some(min) = domain["minimum"].as_i64()
        && candidate < min
    {
        return false;
    }
    if let Some(min) = domain["exclusiveMinimum"].as_i64()
        && candidate <= min
    {
        return false;
    }
    if let Some(max) = domain["maximum"].as_i64()
        && candidate > max
    {
        return false;
    }
    if let Some(max) = domain["exclusiveMaximum"].as_i64()
        && candidate >= max
    {
        return false;
    }
    true
}

/// Whether `candidate` is finite and lies within `domain`'s numeric bounds.
fn float_in_domain(domain: &Value, candidate: f64) -> bool {
    if !candidate.is_finite() {
        return false;
    }
    if let Some(min) = domain["minimum"].as_f64()
        && candidate < min
    {
        return false;
    }
    if let Some(min) = domain["exclusiveMinimum"].as_f64()
        && candidate <= min
    {
        return false;
    }
    if let Some(max) = domain["maximum"].as_f64()
        && candidate > max
    {
        return false;
    }
    if let Some(max) = domain["exclusiveMaximum"].as_f64()
        && candidate >= max
    {
        return false;
    }
    true
}

/// Another valid value than `value` for `argument` when testing `cli.env`: respects `domain` bounds so a parser that
/// validates an environment variable before `--input` merge does not reject the probe value.
fn env_other_value(argument: &Value, value: &Value, seen: &[&Map<String, Value>]) -> Option<Value> {
    let domain = &argument["domain"];
    match atip::catalog::value_type_of(argument) {
        "enum" => argument["possibleValues"]
            .as_array()?
            .iter()
            .find(|other| *other != value)
            .cloned(),
        "integer" => {
            let n = value.as_i64()?;
            [n.checked_add(1), n.checked_sub(1)]
                .into_iter()
                .flatten()
                .find(|candidate| int_in_domain(domain, *candidate))
                .map(Value::from)
        }
        "number" => {
            let n = value.as_f64()?;
            [n + 1.0, n - 1.0]
                .into_iter()
                .find(|candidate| {
                    candidate.to_bits() != n.to_bits() && float_in_domain(domain, *candidate)
                })
                .map(Value::from)
        }
        "string" | "path" => {
            let text = value.as_str()?;
            if domain["pattern"].is_string() {
                let name = atip::catalog::name_of(argument);
                return seen
                    .iter()
                    .filter_map(|doc| doc.get(name))
                    .find(|other| *other != value && other.is_string())
                    .cloned();
            }
            let max_len = domain["maxLength"]
                .as_u64()
                .and_then(|n| usize::try_from(n).ok());
            let len = text.chars().count();
            if max_len.is_none_or(|max| len < max) {
                return Some(json!(format!("{text}x")));
            }
            let mut chars = text.chars();
            let first = chars.next()?;
            let replacement = if first == 'a' { 'b' } else { 'a' };
            let rest: String = chars.collect();
            Some(json!(format!("{replacement}{rest}")))
        }
        _ => None,
    }
}

/// `L1.input-env`: declared `cli.env` variables fill absent arguments after argv and `--input` merge, and never
/// override or conflict with an explicitly given argument (ATIP-0034 3.2 step 4).
pub(crate) fn input_env(ctx: &mut Ctx<'_>) -> Res<()> {
    const ID: &str = "L1.input-env";
    let any_declared = ctx.of_whole(|whole| {
        whole.operation_ids().iter().any(|id| {
            whole.arguments(id).iter().any(|arg| {
                !atip::step::is_control(atip::catalog::name_of(arg))
                    && arg["cli"]["env"].is_string()
            })
        })
    });
    if !any_declared {
        ctx.set(ID, CheckResult::Unsupported);
        return Ok(());
    }
    let part: BTreeSet<String> = ctx.operation_ids().into_iter().collect();
    let mut requests = ctx.of_whole(compared);
    requests.sort_by_cached_key(|(id, _)| (ctx.effect(id) != "read", id.clone()));

    let mut probed = false;
    let mut seen_env_arg = false;
    let mut elsewhere = false;
    for (id, arguments) in requests {
        let full = ctx.arguments(&id);
        let still = changing_nothing(ctx, &id, &full, &arguments);
        let args_doc = still.as_ref().unwrap_or(&arguments);
        let constraints = ctx
            .op(&id)
            .and_then(|op| op["constraints"].as_array())
            .cloned()
            .unwrap_or_default();
        let examples: Vec<Map<String, Value>> = ctx
            .op(&id)
            .and_then(|op| op["examples"].as_array())
            .into_iter()
            .flatten()
            .filter_map(|example| example.as_object().cloned())
            .collect();
        let entries = ctx.fixture.entries(&id);
        let fixture_docs: Vec<Map<String, Value>> = entries
            .ok
            .iter()
            .chain(&entries.preview)
            .chain(&entries.empty_scope)
            .map(|invocation| invocation.arguments.clone())
            .collect();
        let seen_docs: Vec<&Map<String, Value>> = examples.iter().chain(&fixture_docs).collect();
        for (name, value) in args_doc {
            if atip::step::is_control(name) {
                continue;
            }
            let Some(argument) = full
                .iter()
                .find(|argument| atip::catalog::name_of(argument) == name)
            else {
                continue;
            };
            let Some(env_var) = argument["cli"]["env"].as_str() else {
                continue;
            };
            seen_env_arg = true;
            let Some(value_text) = env_text(argument, value) else {
                continue;
            };
            let Some(other) = env_other_value(argument, value, &seen_docs) else {
                continue;
            };
            let Some(other_text) = env_text(argument, &other) else {
                continue;
            };
            if !part.contains(&id) {
                elsewhere = true;
                continue;
            }
            probed = true;

            let base_call = Call::new(render(&id, args_doc));
            let explicit_t9 = base_call.clone().with_env(env_var, &other_text);
            let explicit_flag = flag_form(&id, args_doc, &full)
                .map(|argv| Call::new(argv).with_env(env_var, &other_text));

            let mut omitted = args_doc.clone();
            omitted.remove(name);
            let can_fill = still.is_some()
                && !constraints
                    .iter()
                    .any(|constraint| broken(&full, constraint, &omitted));
            let fill_call =
                can_fill.then(|| Call::new(render(&id, &omitted)).with_env(env_var, &value_text));
            if still.is_some() && !can_fill {
                ctx.skip(
                    ID,
                    format!("{id} {name}: omitting it breaks a constraint, so fill-from-env is not probed"),
                );
            }

            // Bracket probes with sequential baseline calls when `still.is_some()` so clock/id drift is captured in `volatile`.
            let baseline = send_call(ctx, &base_call)?;
            let mut probes = vec![explicit_t9];
            let flag_index = explicit_flag.map(|call| {
                let idx = probes.len();
                probes.push(call);
                idx
            });
            let fill_index = fill_call.map(|call| {
                let idx = probes.len();
                probes.push(call);
                idx
            });
            let answers = send_calls(ctx, &probes)?;
            let mut volatile = BTreeSet::new();
            if still.is_some() {
                let second = send_call(ctx, &base_call)?;
                differences(
                    baseline.data().unwrap_or(&Value::Null),
                    second.data().unwrap_or(&Value::Null),
                    "",
                    &mut volatile,
                );
            }

            let check_explicit = |ctx: &mut Ctx<'_>,
                                  label: &str,
                                  answer: &crate::driver::Answer| {
                if answer.code() == Some("INPUT_CONFLICT") {
                    ctx.fail_at(
                        ID,
                        answer,
                        format!(
                            "{name} given explicitly ({label}) with {env_var}={other_text} answered INPUT_CONFLICT"
                        ),
                    );
                } else if still.is_some() {
                    if !same_answer(&baseline, answer, &volatile) {
                        ctx.fail_at(
                            ID,
                            answer,
                            format!(
                                "{name} given explicitly ({label}) with {env_var}={other_text} answered {}, without env {}",
                                answer.outcome_words(),
                                baseline.outcome_words()
                            ),
                        );
                    }
                } else if answer.ok() != baseline.ok() || answer.code() != baseline.code() {
                    ctx.fail_at(
                        ID,
                        answer,
                        format!(
                            "{name} given explicitly ({label}) with {env_var}={other_text} answered {}, without env {}",
                            answer.outcome_words(),
                            baseline.outcome_words()
                        ),
                    );
                }
            };

            check_explicit(ctx, "--input", &answers[0]);
            if let Some(idx) = flag_index {
                check_explicit(ctx, "flag", &answers[idx]);
            }
            if let Some(idx) = fill_index {
                let filled = &answers[idx];
                if !same_answer(&baseline, filled, &volatile) {
                    ctx.fail_at(
                        ID,
                        filled,
                        format!(
                            "{name} omitted with {env_var}={value_text} answered {}, explicit answered {}",
                            filled.outcome_words(),
                            baseline.outcome_words()
                        ),
                    );
                }
            }
        }
    }
    if !probed {
        if elsewhere {
            ctx.skip(ID, "no operation of this part gives a cli.env argument");
        } else {
            let reason = if seen_env_arg {
                "no fixture request gives a probeable scalar cli.env argument"
            } else {
                "no fixture request gives an argument declaring cli.env"
            };
            ctx.skip(ID, reason);
            ctx.set(ID, CheckResult::Unsupported);
        }
    }
    Ok(())
}

/// String values that look like CLI flags, `--help`, or an inline JSON prefix: an operation must read them as ordinary
/// string values, never as options, help requests, or `--input` file paths (ATIP-0034 1.2, 2.1).
const DASH_VALUES: [&str; 3] = ["-x", "--help", "{not-a-file"];

/// `L1.input-dash-values`: dash-leading and brace-leading string values inside `--input` (and joined flag form) are
/// read as string data, never misread as options, `--help`, or `--input` framing failures (ATIP-0034 1.2, 2.1).
pub(crate) fn input_dash_values(ctx: &mut Ctx<'_>) -> Res<()> {
    const ID: &str = "L1.input-dash-values";
    let mut covered = ctx.of_whole(Ctx::covered);
    covered.sort_by_cached_key(|(id, _)| (id == "schema", ctx.effect(id) != "read", id.clone()));

    struct DashTarget {
        id: String,
        base: Map<String, Value>,
        full: Vec<Value>,
        name: String,
        repeatable: bool,
    }

    let pick = |allow_constrained: bool| -> Option<DashTarget> {
        for (id, base) in &covered {
            let full = ctx.arguments(id);
            let constraints = ctx
                .op(id)
                .and_then(|op| op["constraints"].as_array())
                .cloned()
                .unwrap_or_default();
            for argument in &full {
                let name = atip::catalog::name_of(argument);
                if atip::step::is_control(name)
                    || atip::catalog::value_type_of(argument) != "string"
                {
                    continue;
                }
                if !allow_constrained {
                    if atip::catalog::reserved_argument(name).is_some() {
                        continue;
                    }
                    let domain = &argument["domain"];
                    if domain["pattern"].is_string()
                        || domain["minLength"].as_u64().is_some_and(|n| n > 2)
                        || domain["maxLength"].as_u64().is_some_and(|n| n < 11)
                    {
                        continue;
                    }
                }
                let repeatable = atip::catalog::is_repeatable(argument);
                let mut probe_doc = base.clone();
                let sample = if repeatable {
                    json!(["-x"])
                } else {
                    json!("-x")
                };
                probe_doc.insert(name.to_string(), sample);
                if constraints
                    .iter()
                    .any(|constraint| broken(&full, constraint, &probe_doc))
                {
                    continue;
                }
                let owned_name = name.to_string();
                return Some(DashTarget {
                    id: id.clone(),
                    base: base.clone(),
                    full,
                    name: owned_name,
                    repeatable,
                });
            }
        }
        None
    };

    let Some(DashTarget {
        id,
        base,
        full,
        name,
        repeatable,
    }) = pick(false).or_else(|| pick(true))
    else {
        ctx.set(ID, CheckResult::Unsupported);
        return Ok(());
    };

    let mut calls = Vec::new();
    let mut labels = Vec::new();
    for raw in DASH_VALUES {
        let mut doc = base.clone();
        let value = if repeatable { json!([raw]) } else { json!(raw) };
        doc.insert(name.clone(), value);
        calls.push(Call::new(render(&id, &doc)));
        labels.push((raw, "--input"));
        if let Some(argv) = flag_form(&id, &doc, &full) {
            calls.push(Call::new(argv));
            labels.push((raw, "flag"));
        }
    }

    let answers = send_calls(ctx, &calls)?;
    for ((raw, form), answer) in labels.into_iter().zip(answers) {
        let misread = answer.envelope().is_none()
            || (answer.code() == Some("INPUT_INVALID")
                && (answer.field() == Some("")
                    || matches!(
                        answer.reason(),
                        Some("SYNTAX" | "NOT_JSON" | "UNREADABLE" | "UNKNOWN_ARGUMENT")
                    )));
        if misread {
            ctx.fail_at(
                ID,
                &answer,
                format!(
                    "{id} {name}={raw:?} via {form} was misread as syntax or framing: {}",
                    answer.outcome_words()
                ),
            );
        }
    }
    Ok(())
}
