//! The checks of argv: malformed command lines, the order of words and the comma lists.

use std::collections::BTreeSet;

use serde_json::Value;

use super::flags::{compared, differences, flag_form, same_answer};
use super::input::changing_nothing;
use super::{argv_of, before_json, one_per, refuses_malformed, send_calls};
use crate::checks::{Ctx, Res, valid_value};
use crate::exec::Call;
use crate::report::CheckResult;

/// The `read` operations of the catalog a refused argv can name, each with its full argument set, in id order.
fn read_operations(ctx: &Ctx<'_>) -> Vec<(String, Vec<Value>)> {
    let mut ids = ctx.operation_ids();
    ids.sort_unstable();
    ids.into_iter()
        .filter(|id| ctx.effect(id) == "read" && !ctx.fixture.is_not_run(id))
        .map(|id| {
            let arguments = ctx.arguments(&id);
            (id, arguments)
        })
        .collect()
}

/// One of `operations` for each operand shape: how many positions it has, and whether the last takes any number of words.
fn by_shape(operations: &[(String, Vec<Value>)]) -> impl Iterator<Item = (&str, (usize, bool))> {
    one_per(operations.iter().map(|(id, arguments)| {
        let positions = arguments
            .iter()
            .filter(|argument| argument["cli"]["position"].is_number());
        let variadic = positions
            .clone()
            .any(|argument| argument["cli"]["variadic"] == true);
        let shape = (positions.count(), variadic);
        (shape, (id.as_str(), shape))
    }))
}

/// Every option of `operations`, with its operation: an operand is none.
fn options(operations: &[(String, Vec<Value>)]) -> impl Iterator<Item = (&str, &Value)> {
    operations.iter().flat_map(|(id, arguments)| {
        arguments
            .iter()
            .filter(|argument| !argument["cli"]["position"].is_number())
            .map(move |argument| (id.as_str(), argument))
    })
}

/// One of `options` for each value type, repeatable or not.
fn by_type<'a>(
    options: impl IntoIterator<Item = (&'a str, &'a Value)>,
) -> impl Iterator<Item = (&'a str, &'a Value)> {
    one_per(options.into_iter().map(|(id, argument)| {
        let repeatable = atip::catalog::is_repeatable(argument);
        let kind = (atip::catalog::value_type_of(argument), repeatable);
        (kind, (id, argument))
    }))
}

/// `--name` of an argument.
fn flag_of(argument: &Value) -> String {
    let name = atip::catalog::name_of(argument);
    format!("--{}", atip::id::flag_name(name))
}

fn is_switch(argument: &Value) -> bool {
    atip::catalog::value_type_of(argument) == "boolean" || argument["cli"]["count"] == true
}

/// `cases` added to `calls`, and `note` for `id` when there is none: no operation shows that case.
fn add_cases(
    ctx: &mut Ctx<'_>,
    id: &'static str,
    calls: &mut Vec<Call>,
    cases: impl IntoIterator<Item = Call>,
    note: &str,
) {
    let before = calls.len();
    calls.extend(cases);
    if calls.len() == before {
        ctx.note(id, note);
    }
}

/// `L1.malformed-argv`: a value missing, a value on a switch (`--json=true` among them), an option given twice, an
/// element that is no option (`--=x` among them) and an operand beyond the positions, before and after `--`, are each
/// `SYNTAX` at `""` (ATIP-0033 2.4). The reading of argv is the parser's: a `read` operation of each operand shape and
/// an option of each value type show it.
pub(crate) fn malformed_argv(ctx: &mut Ctx<'_>) -> Res<()> {
    const ID: &str = "L1.malformed-argv";
    let operations = ctx.of_whole(read_operations);
    if operations.is_empty() {
        ctx.set(ID, CheckResult::Unsupported);
        return Ok(());
    }
    let mut calls = Vec::new();
    let mut operands = Vec::new();
    for (id, (positions, variadic)) in by_shape(&operations) {
        calls.push(argv_of(id, &["--json=true", "--json"]));
        calls.push(argv_of(id, &["--=x", "--json"]));
        calls.push(argv_of(id, &["-ab", "--json"]));
        if !variadic {
            let mut before = vec!["xyz"; positions + 1];
            before.push("--json");
            let mut after = vec!["--json", "--"];
            after.resize(positions + 3, "xyz");
            operands.extend([argv_of(id, &before), argv_of(id, &after)]);
        }
    }
    add_cases(
        ctx,
        ID,
        &mut calls,
        operands,
        "unsupported: an operand too many (every read operation takes any number of them)",
    );
    let every = options(&operations);
    let (valued, switches): (Vec<_>, Vec<_>) = every.partition(|(_, found)| !is_switch(found));
    let missing = by_type(valued.iter().copied()).map(|(id, argument)| {
        let flag = flag_of(argument);
        argv_of(id, &[flag.as_str(), "--json"])
    });
    add_cases(
        ctx,
        ID,
        &mut calls,
        missing,
        "unsupported: a value missing (no read operation declares an option that takes a value)",
    );
    let once = valued
        .iter()
        .copied()
        .filter(|(_, argument)| !atip::catalog::is_repeatable(argument));
    let twice = by_type(once).map(|(id, argument)| {
        let given = format!("{}=xyz", flag_of(argument));
        argv_of(id, &[given.as_str(), given.as_str(), "--json"])
    });
    add_cases(
        ctx,
        ID,
        &mut calls,
        twice,
        "unsupported: an option given twice (no read operation declares a one-value option)",
    );
    let on_switch = by_type(switches).map(|(id, argument)| {
        let given = format!("{}=true", flag_of(argument));
        argv_of(id, &[given.as_str(), "--json"])
    });
    add_cases(
        ctx,
        ID,
        &mut calls,
        on_switch,
        "unsupported: a value on a switch (no read operation declares a boolean or a count)",
    );
    for answer in send_calls(ctx, &calls)? {
        if !refuses_malformed(&answer, "SYNTAX", "") {
            ctx.fail_at(
                ID,
                &answer,
                format!(
                    "a malformed argv answered {}, not INPUT_INVALID (SYNTAX) at \"\"",
                    answer.outcome_words()
                ),
            );
        }
    }
    Ok(())
}

/// `L1.argv-order`: an undeclared option is `OPERATION_REQUIRED` when no operation is named, and `UNKNOWN_ARGUMENT`
/// ahead of a required argument missing, of an operand too many and of an `--input` file that does not exist (ATIP-0033
/// 2.5). The order is the parser's: a `read` operation of each operand shape shows the file and the operand, one of each
/// kind of required argument the missing one.
pub(crate) fn argv_order(ctx: &mut Ctx<'_>) -> Res<()> {
    const ID: &str = "L1.argv-order";
    let operations = ctx.of_whole(read_operations);
    let unnamed = send_calls(ctx, &[Call::new(["--bogus-xyz", "--json"])])?.remove(0);
    if unnamed.code() != Some("OPERATION_REQUIRED") {
        ctx.fail_at(
            ID,
            &unnamed,
            format!(
                "an unknown option with no operation answered {}, not OPERATION_REQUIRED",
                unnamed.outcome_words()
            ),
        );
    }
    if operations.is_empty() {
        return Ok(());
    }
    let mut calls = Vec::new();
    let mut operands = Vec::new();
    for (id, (positions, variadic)) in by_shape(&operations) {
        calls.push(argv_of(
            id,
            &["--input=./missing-xyz.json", "--bogus-xyz", "--json"],
        ));
        if !variadic {
            let mut words = vec!["xyz"; positions + 1];
            words.extend(["--bogus-xyz", "--json"]);
            operands.push(argv_of(id, &words));
        }
    }
    add_cases(
        ctx,
        ID,
        &mut calls,
        operands,
        "unsupported: an unknown option beside an extra operand (no read operation bounds them)",
    );
    let required = operations.iter().flat_map(|(id, arguments)| {
        arguments
            .iter()
            .filter(|argument| atip::catalog::is_required(argument))
            .map(move |argument| {
                let operand = argument["cli"]["position"].is_number();
                let kind = (operand, atip::catalog::value_type_of(argument));
                (kind, id.as_str())
            })
    });
    let missing = one_per(required).map(|id| argv_of(id, &["--bogus-xyz", "--json"]));
    add_cases(
        ctx,
        ID,
        &mut calls,
        missing,
        "unsupported: an unknown option beside a missing argument (none is required by a read)",
    );
    for answer in send_calls(ctx, &calls)? {
        if !refuses_malformed(&answer, "UNKNOWN_ARGUMENT", "/bogusXyz") {
            ctx.fail_at(
                ID,
                &answer,
                format!(
                    "an unknown option beside another fault answered {}, not INPUT_INVALID (UNKNOWN_ARGUMENT) at \"/bogusXyz\"",
                    answer.outcome_words()
                ),
            );
        }
    }
    Ok(())
}

/// The switch half of `L1.argv-grammar`: every read operation answers the same with `--json` once and twice, and with
/// each of its declared booleans once and twice (ATIP-0033 2.4). The words are the operation's alone, so that nothing
/// runs long.
fn switch_again(ctx: &mut Ctx<'_>, tried: &mut bool) -> Res<()> {
    const ID: &str = "L1.argv-grammar";
    let mut once = Vec::new();
    let mut twice = Vec::new();
    for (id, arguments) in read_operations(ctx) {
        once.push(argv_of(&id, &["--json"]));
        twice.push(argv_of(&id, &["--json", "--json"]));
        for argument in arguments.iter().filter(|argument| {
            !argument["cli"]["position"].is_number()
                && atip::catalog::value_type_of(argument) == "boolean"
        }) {
            let flag = format!(
                "--{}",
                atip::id::flag_name(atip::catalog::name_of(argument))
            );
            once.push(argv_of(&id, &[flag.as_str(), "--json"]));
            twice.push(argv_of(&id, &[flag.as_str(), flag.as_str(), "--json"]));
        }
    }
    *tried |= !once.is_empty();
    let first = send_calls(ctx, &once)?;
    let between = send_calls(ctx, &twice)?;
    let last = send_calls(ctx, &once)?;
    for ((first, twice), last) in first.iter().zip(&between).zip(&last) {
        let mut volatile = BTreeSet::new();
        differences(
            first.data().unwrap_or(&Value::Null),
            last.data().unwrap_or(&Value::Null),
            "",
            &mut volatile,
        );
        if !same_answer(first, twice, &volatile) {
            ctx.fail_at(
                ID,
                twice,
                format!(
                    "a switch given twice answered {}, once {}",
                    twice.outcome_words(),
                    first.outcome_words()
                ),
            );
        }
    }
    Ok(())
}

/// `L1.argv-grammar`: a valued option answers the same joined (`--name=value`) and separate (`--name value`), operands
/// answer the same after `--`, and a comma list answers the same split on `,` and repeated, and refuses an empty piece
/// (ATIP-0033 2, 3.2).
pub(crate) fn argv_grammar(ctx: &mut Ctx<'_>) -> Res<()> {
    const ID: &str = "L1.argv-grammar";
    // Of every listed request that has another form: its joined call, how many other forms it has, and those forms.
    let mut joined = Vec::new();
    let mut counts = Vec::new();
    let mut others = Vec::new();
    for (id, arguments) in compared(ctx) {
        let full = ctx.arguments(&id);
        let Some(argv) = flag_form(&id, &arguments, &full) else {
            continue;
        };
        let separate: Vec<String> = argv
            .iter()
            .flat_map(|word| match word.split_once('=') {
                Some((flag, value))
                    if flag.starts_with("--")
                        && !value.is_empty()
                        && !value.starts_with('-')
                        && flag != "--input" =>
                {
                    vec![flag.to_string(), value.to_string()]
                }
                _ => vec![word.clone()],
            })
            .collect();
        let dashed = if argv.contains(&"--".to_string()) {
            None
        } else {
            let at = argv
                .iter()
                .position(|word| word == "--json")
                .map_or(argv.len(), |at| at + 1);
            (at < argv.len()).then(|| {
                let mut words = argv[..at].to_vec();
                words.push("--".to_string());
                words.extend(argv[at..].iter().cloned());
                words
            })
        };
        let before = others.len();
        if separate != argv {
            others.push(Call::new(separate));
        }
        others.extend(dashed.map(Call::new));
        if others.len() > before {
            counts.push(others.len() - before);
            joined.push(Call::new(argv));
        }
    }
    let mut tried = !joined.is_empty();
    // The joined forms run first and again after the others, so a clock reading differs between the two answers of one
    // whenever it differs between the first and a form in between. Each call has a copy of the state of its own.
    let first = send_calls(ctx, &joined)?;
    let between = send_calls(ctx, &others)?;
    let last = send_calls(ctx, &joined)?;
    let mut between = between.iter();
    for ((first, last), count) in first.iter().zip(&last).zip(counts) {
        let mut volatile = BTreeSet::new();
        differences(
            first.data().unwrap_or(&Value::Null),
            last.data().unwrap_or(&Value::Null),
            "",
            &mut volatile,
        );
        for answer in between.by_ref().take(count) {
            if !same_answer(first, answer, &volatile) {
                ctx.fail_at(
                    ID,
                    answer,
                    format!(
                        "this form answered {}, the joined form {}",
                        answer.outcome_words(),
                        first.outcome_words()
                    ),
                );
            }
        }
    }
    switch_again(ctx, &mut tried)?;
    comma_lists(ctx, &mut tried)?;
    if !tried {
        ctx.set(ID, CheckResult::Unsupported);
    }
    Ok(())
}

/// One comma list of a covered request: its operation, the flag, its pointer and the three forms of it.
struct CommaList {
    id: String,
    flag: String,
    pointer: String,
    split: Call,
    repeated: Call,
    empty: Call,
    /// Whether the request is in a form that changes nothing.
    still: bool,
}

/// The comma-list half of `L1.argv-grammar`: every comma list of every covered request answers the same split on `,` and
/// repeated, and refuses an empty piece (ATIP-0033 3.2), for each argument splits its own. The split and repeated forms
/// run where they change nothing; another write is sent the empty piece alone, which is refused, unless no comma list
/// has such a form: then the write with the smallest id is sent all three.
fn comma_lists(ctx: &mut Ctx<'_>, tried: &mut bool) -> Res<()> {
    const ID: &str = "L1.argv-grammar";
    let mut lists = Vec::new();
    let mut covered = ctx.of_whole(Ctx::covered);
    covered.sort_unstable_by(|a, b| a.0.cmp(&b.0));
    for (id, base) in covered {
        let full = ctx.arguments(&id);
        let examples = ctx.op(&id).and_then(|op| op["examples"].as_array());
        let mut seen = vec![&base];
        seen.extend(examples.into_iter().flatten().filter_map(Value::as_object));
        for argument in &full {
            if argument["cli"]["commaList"] != true {
                continue;
            }
            let Some(Value::Array(values)) = valid_value(argument, &seen) else {
                continue;
            };
            let Some(first) = values.first() else {
                continue;
            };
            let piece = first
                .as_str()
                .map_or_else(|| first.to_string(), str::to_string);
            let name = atip::catalog::name_of(argument);
            let mut rest = base.clone();
            rest.remove(name);
            let still = changing_nothing(ctx, &id, &full, &rest);
            let Some(prefix) = flag_form(&id, still.as_ref().unwrap_or(&rest), &full) else {
                continue;
            };
            let flag = flag_of(argument);
            let one = format!("{flag}={piece}");
            lists.push(CommaList {
                id: id.clone(),
                split: before_json(&prefix, [format!("{one},{piece}")]),
                repeated: before_json(&prefix, [one.clone(), one.clone()]),
                empty: before_json(&prefix, [format!("{one},")]),
                pointer: atip::pointer([name]),
                still: still.is_some(),
                flag,
            });
        }
    }
    *tried |= !lists.is_empty();
    // Which write shows the split form is picked from every part's lists; each part then sends its own.
    let one_write = lists.iter().all(|list| !list.still);
    let part = ctx.operation_ids();
    let paired: Vec<&CommaList> = lists
        .iter()
        .enumerate()
        .filter(|(at, list)| (list.still || (one_write && *at == 0)) && part.contains(&list.id))
        .map(|(_, list)| list)
        .collect();
    let lists: Vec<&CommaList> = lists
        .iter()
        .filter(|list| part.contains(&list.id))
        .collect();
    let mut calls: Vec<Call> = lists.iter().map(|list| list.empty.clone()).collect();
    for list in &paired {
        calls.extend([list.split.clone(), list.repeated.clone()]);
    }
    let answers = send_calls(ctx, &calls)?;
    let (empties, pairs) = answers.split_at(lists.len());
    for (list, answer) in lists.iter().zip(empties) {
        if !answer.refused()
            || !answer
                .field()
                .is_some_and(|field| field.starts_with(&list.pointer))
        {
            ctx.fail_at(
                ID,
                answer,
                format!(
                    "an empty piece of {} answered {}, not a refusal at {}",
                    list.flag,
                    answer.outcome_words(),
                    list.pointer
                ),
            );
        }
    }
    for (list, [split, repeated]) in paired.into_iter().zip(pairs.as_chunks().0) {
        if same_answer(split, repeated, &BTreeSet::new()) {
            continue;
        }
        // What differs between two runs of the split form is left out, a clock reading say.
        let mut volatile = BTreeSet::new();
        if list.still {
            let again = send_calls(ctx, std::slice::from_ref(&list.split))?.remove(0);
            differences(
                split.data().unwrap_or(&Value::Null),
                again.data().unwrap_or(&Value::Null),
                "",
                &mut volatile,
            );
        }
        if !same_answer(split, repeated, &volatile) {
            let flag = &list.flag;
            ctx.fail_at(
                ID,
                split,
                format!(
                    "{flag}=a,a answered {}, {flag}=a {flag}=a {}",
                    split.outcome_words(),
                    repeated.outcome_words()
                ),
            );
        }
    }
    Ok(())
}
