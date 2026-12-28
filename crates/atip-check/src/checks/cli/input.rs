//! The checks of the input document: `--input` beside flags, its control members and its framing.

use std::collections::BTreeMap;

use serde_json::{Map, Value, json};

use super::flags::{compared, flag_form};
use super::{argv_of, before_json, one_per, refuses_malformed, send_calls};
use crate::checks::{Ctx, Res};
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
