//! The flag form of a request and the answers it gives: the environment switches and the same answer either way.

use std::collections::BTreeSet;

use serde_json::{Map, Value, json};

use super::{send_calls, words_of};
use crate::checks::{Ctx, Res};
use crate::driver::{Answer, Request};
use crate::exec::Call;
use crate::report::Detail;

/// What an envelope's shape is for `L0.no-env-switch`: `ok`, the code, the operation, the version and the keys of `data`.
fn shape(answer: &Answer) -> Option<Value> {
    let envelope = answer.envelope()?;
    let keys: Vec<&String> = envelope["data"]
        .as_object()
        .map_or_default(|data| data.keys().collect());
    Some(json!([
        envelope["ok"],
        envelope["error"]["code"],
        envelope["meta"]["operation"],
        envelope["meta"]["schemaVersion"],
        keys
    ]))
}

/// The variables `L0.no-env-switch` sets one at a time: the output kind and shape must not follow them.
pub const SWITCHES: [(&str, &str); 5] = [
    ("CI", "1"),
    ("CLAUDECODE", "1"),
    ("OUTPUT_FORMAT", "text"),
    ("NO_COLOR", "1"),
    ("TERM", "dumb"),
];

/// `L0.no-env-switch`: the probe answers the same kind and shape with `CI`, `CLAUDECODE`, `OUTPUT_FORMAT`, `NO_COLOR`,
/// `TERM` set and with stdout on a terminal, in JSON mode and in text mode (ATIP-0010 1.3).
pub(crate) fn no_env_switch(ctx: &mut Ctx<'_>) -> Res<()> {
    const ID: &str = "L0.no-env-switch";
    let Some(probe) = ctx.probe() else {
        ctx.unprovided(
            ID,
            Detail::new(
                "missing-fixture-entry",
                "the fixture has no probe, and the tool no schema",
            ),
        );
        return Ok(());
    };
    let words = words_of(&probe);
    for json in [true, false] {
        let mut argv = words.clone();
        if json {
            argv.push("--json".to_string());
        }
        let base = Call::new(argv.clone());
        let mut calls = vec![base.clone()];
        calls.extend(
            SWITCHES
                .iter()
                .map(|(name, value)| base.clone().with_env(name, value)),
        );
        calls.push(base.on_pty());
        let answers = send_calls(ctx, &calls)?;
        let plain_shape = shape(&answers[0]);
        for answer in &answers[1..] {
            let differs = if json {
                shape(answer) != plain_shape
            } else {
                answer.envelope().is_some() != plain_shape.is_some()
            };
            if differs {
                let what = answer.cli().call.env.first().map_or_else(
                    || "stdout on a terminal".to_string(),
                    |(name, value)| format!("{name}={value}"),
                );
                ctx.fail_at(
                    ID,
                    answer,
                    format!(
                        "with {what} the {} answer changed its kind or shape",
                        if json { "JSON-mode" } else { "text-mode" }
                    ),
                );
            }
        }
    }
    Ok(())
}

/// The flag and operand form of `arguments` for `operation` (ATIP-0033 2): operands by `cli.position`, each other
/// argument as `--name=value` (a repeatable one once per value, a count once per step, a switch as `--name`), then
/// `--json`. `None` when an argument is no argument of the operation.
pub fn flag_form(
    operation: &str,
    arguments: &Map<String, Value>,
    full: &[Value],
) -> Option<Vec<String>> {
    let mut argv: Vec<String> = atip::id::words(operation).map(str::to_string).collect();
    let mut operands: Vec<(u64, Vec<String>)> = Vec::new();
    let word = |value: &Value| match value {
        Value::String(text) => text.clone(),
        other => other.to_string(),
    };
    for (name, value) in arguments {
        let argument = full
            .iter()
            .find(|argument| atip::catalog::name_of(argument) == name)?;
        let cli = &argument["cli"];
        let flag = format!("--{}", atip::id::flag_name(name));
        if let Some(position) = cli["position"].as_u64() {
            let values: Vec<String> = match value {
                Value::Array(items) => items.iter().map(word).collect(),
                single => vec![word(single)],
            };
            operands.push((position, values));
        } else if cli["count"] == true {
            for _ in 0..value.as_u64().unwrap_or(0) {
                argv.push(flag.clone());
            }
        } else {
            match value {
                Value::Bool(true) => argv.push(flag),
                Value::Bool(false) => {}
                Value::Array(items) if atip::catalog::value_type_of(argument) != "json" => {
                    for item in items {
                        argv.push(format!("{flag}={}", word(item)));
                    }
                }
                other if atip::catalog::value_type_of(argument) == "json" => {
                    argv.push(format!("{flag}={other}"));
                }
                other => argv.push(format!("{flag}={}", word(other))),
            }
        }
    }
    argv.push("--json".to_string());
    operands.sort_by_key(|(position, _)| *position);
    let operands: Vec<String> = operands
        .into_iter()
        .flat_map(|(_, values)| values)
        .collect();
    if !operands.is_empty() {
        if operands.iter().any(|operand| operand.starts_with('-')) {
            argv.push("--".to_string());
        }
        argv.extend(operands);
    }
    Some(argv)
}

/// The JSON pointers at which two values differ, leaf by leaf.
pub fn differences(a: &Value, b: &Value, at: &str, out: &mut BTreeSet<String>) {
    match (a, b) {
        (Value::Object(x), Value::Object(y)) => {
            for key in x.keys().chain(y.keys()) {
                let path = format!("{at}/{key}");
                differences(
                    x.get(key).unwrap_or(&Value::Null),
                    y.get(key).unwrap_or(&Value::Null),
                    &path,
                    out,
                );
            }
        }
        (Value::Array(x), Value::Array(y)) if x.len() == y.len() => {
            for (index, (x, y)) in x.iter().zip(y).enumerate() {
                differences(x, y, &format!("{at}/{index}"), out);
            }
        }
        (x, y) if x != y => {
            out.insert(at.to_string());
        }
        _ => {}
    }
}

/// What two answers to the same request are compared by: the outcome, and `data` without the paths `volatile` names.
pub(crate) fn same_answer(a: &Answer, b: &Answer, volatile: &BTreeSet<String>) -> bool {
    if (a.ok(), a.code(), a.field()) != (b.ok(), b.code(), b.field())
        || a.cli().exit != b.cli().exit
    {
        return false;
    }
    let mut differ = BTreeSet::new();
    differences(
        a.data().unwrap_or(&Value::Null),
        b.data().unwrap_or(&Value::Null),
        "",
        &mut differ,
    );
    differ.iter().all(|path| {
        volatile
            .iter()
            .any(|known| path.starts_with(known.as_str()))
    })
}

/// The requests the CLI checks compare forms of, in operation id order: each fixture `ok` request and, for a `read`
/// operation, its first example; never a `notRun` operation.
pub(crate) fn compared(ctx: &Ctx<'_>) -> Vec<(String, Map<String, Value>)> {
    let mut out = Vec::new();
    let mut ids = ctx.operation_ids();
    ids.sort_unstable();
    for id in ids {
        if ctx.fixture.is_not_run(&id) {
            continue;
        }
        let entries = ctx.fixture.entries(&id);
        for invocation in &entries.ok {
            out.push((id.clone(), invocation.arguments.clone()));
        }
        if entries.ok.is_empty()
            && let Some(example) = ctx.read_example(&id)
        {
            out.push((id.clone(), example.clone()));
        }
    }
    out
}

/// `L1.flag-form`: every request answers the same in its T9 form (`--input`) and its flag and operand form (ATIP-0034
/// 1.1, 4). What differs between two runs of the T9 form is left out; the second runs after the flag form, so a clock
/// reading that moved between the compared answers moved between the two runs too.
fn flag_form_check(ctx: &mut Ctx<'_>, requests: &[(String, Map<String, Value>)]) -> Res<()> {
    const ID: &str = "L1.flag-form";
    for (id, arguments) in requests {
        let Some(argv) = flag_form(id, arguments, &ctx.arguments(id)) else {
            continue;
        };
        let request = Request::new(id.clone(), arguments.clone());
        let first = ctx.send(&request)?;
        let flags = ctx.cli().run(&Call::new(argv))?;
        let second = ctx.send(&request)?;
        ctx.seen(&flags);
        let mut volatile = BTreeSet::new();
        differences(
            first.data().unwrap_or(&Value::Null),
            second.data().unwrap_or(&Value::Null),
            "",
            &mut volatile,
        );
        if !same_answer(&first, &flags, &volatile) {
            ctx.fail_at(
                ID,
                &flags,
                format!(
                    "the flag form answered {}, the --input form {}",
                    flags.outcome_words(),
                    first.outcome_words()
                ),
            );
        }
    }
    Ok(())
}

pub(crate) fn flag_form_run(ctx: &mut Ctx<'_>) -> Res<()> {
    let requests = compared(ctx);
    if requests.is_empty() {
        ctx.unprovided(
            "L1.flag-form",
            Detail::new(
                "missing-fixture-entry",
                "no operation has an ok request or an example",
            ),
        );
        return Ok(());
    }
    flag_form_check(ctx, &requests)
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::flag_form;

    #[test]
    fn a_document_renders_as_operands_and_joined_flags() {
        let full = vec![
            json!({"name": "name", "required": true, "help": "h", "cli": {"position": 0}}),
            json!({"name": "size", "valueType": "integer", "help": "h"}),
            json!({"name": "tag", "repeatable": true, "help": "h"}),
            json!({"name": "quiet", "valueType": "boolean", "help": "h"}),
        ];
        let arguments = json!({"name": "alpha", "size": 3, "tag": ["a", "b"], "quiet": true});
        assert_eq!(
            flag_form(
                "items.create",
                arguments.as_object().expect("an object"),
                &full
            )
            .expect("a form"),
            [
                "items", "create", "--quiet", "--size=3", "--tag=a", "--tag=b", "--json", "alpha"
            ]
        );
    }
}
