//! The checks of the CLI binding alone (ATIP-0010, ATIP-0011 and ATIP-0033 to ATIP-0035): what a command line, a terminal and the process's channels
//! add to the core. They send argv the rendering of ATIP-0034 Table T9 never makes, through [`crate::driver::CliDriver`].

use std::collections::{BTreeMap, BTreeSet};
use std::rc::Rc;
use std::time::Duration;

use serde_json::{Map, Value, json};

use super::exchange::repeats_data;
use super::{Ctx, Res, plain, valid_value};
use crate::driver::cli::render;
use crate::driver::{Answer, Request};
use crate::exec::{Call, Exit};
use crate::progress;
use crate::report::{CheckResult, Detail};

/// The argv of `request` without its closing `--json`.
fn words_of(request: &Request) -> Vec<String> {
    let mut argv = render(&request.operation, &request.arguments);
    argv.pop();
    argv
}

/// A raw call in the state the run's mode gives read-only requests.
fn send_call(ctx: &mut Ctx<'_>, call: &Call) -> Res<Rc<Answer>> {
    let answer = if ctx.deep {
        ctx.cli().run(call)?
    } else {
        ctx.cli().run_shared(call)?
    };
    ctx.seen(&answer);
    Ok(answer)
}

fn send_calls(ctx: &mut Ctx<'_>, calls: &[Call]) -> Res<Vec<Rc<Answer>>> {
    let answers = ctx.cli().run_many(calls)?;
    for answer in &answers {
        ctx.seen(answer);
    }
    Ok(answers)
}

fn stdout(answer: &Answer) -> String {
    String::from_utf8_lossy(&answer.cli().stdout).into_owned()
}

/// The checks that read what the tool prints for a few fixed calls, run before the core checks.
pub fn run(ctx: &mut Ctx<'_>) -> Res<()> {
    progress::check("L1.version");
    version(ctx)?;
    progress::check("L0.text-refusal");
    text_refusal(ctx)?;
    progress::check("L0.json-mode");
    probe_variants(ctx)?;
    if ctx.begins("L0.help-schema") || ctx.begins("L1.help-line") || ctx.begins("L2.help-guide") {
        help_line(ctx)?;
    }
    if ctx.begins("L1.help-json") {
        help_json(ctx)?;
    }
    progress::check("L0.no-prompt");
    no_prompt(ctx)?;
    if ctx.begins("L0.no-env-switch") {
        no_env_switch(ctx)?;
    }
    Ok(())
}

/// The deep checks of the CLI binding that need the catalog, run after the core checks.
pub fn run_after(ctx: &mut Ctx<'_>) -> Res<()> {
    if !ctx.deep || ctx.catalog.is_none() {
        return Ok(());
    }
    if ctx.begins("L1.flag-form") {
        flag_form_run(ctx)?;
    }
    if ctx.begins("L1.input-conflict") {
        input_conflict(ctx)?;
    }
    if ctx.begins("L1.control-in-document") {
        control_in_document(ctx)?;
    }
    if ctx.begins("L1.input-framing") {
        input_framing(ctx)?;
    }
    if ctx.begins("L1.argv-grammar") {
        argv_grammar(ctx)?;
    }
    if ctx.begins("L1.malformed-argv") {
        malformed_argv(ctx)?;
    }
    if ctx.begins("L1.argv-order") {
        argv_order(ctx)?;
    }
    if ctx.begins("L2.batch") {
        batch(ctx)?;
    }
    if ctx.begins("L2.idempotency-key") {
        keyed_batches(ctx)?;
    }
    if ctx.begins("L0.effects") {
        text_effects(ctx)?;
    }
    Ok(())
}

/// `L1.version`, `L1.version-format`: `--version` exits 0 and prints `<tool> <version>` on stdout, nothing on stderr (ATIP-0035 1.1).
fn version(ctx: &mut Ctx<'_>) -> Res<()> {
    let answer = send_call(ctx, &Call::new(["--version"]))?;
    let text = stdout(&answer);
    if answer.cli().exit != Exit::Code(0)
        || text.trim().is_empty()
        || !answer.cli().stderr.is_empty()
    {
        ctx.fail_at(
            "L1.version",
            &answer,
            format!(
                "--version exited {:?} with stdout {:?} and stderr of {} bytes",
                answer.cli().exit,
                text.trim(),
                answer.cli().stderr.len()
            ),
        );
    }
    let words: Vec<&str> = text.split_whitespace().collect();
    let tool = ctx.tool_name().to_string();
    if text.trim().lines().count() != 1 || words.len() != 2 || words[0] != tool {
        ctx.fail_at(
            "L1.version-format",
            &answer,
            format!(
                "--version printed {:?}, not `{tool} <version>`",
                text.trim()
            ),
        );
    }
    Ok(())
}

/// `L0.text-refusal`: an unknown operation in text mode prints nothing on stdout, its error on stderr, and exits 2 (ATIP-0010 2.3).
fn text_refusal(ctx: &mut Ctx<'_>) -> Res<()> {
    let answer = send_call(ctx, &Call::new(["nosuch-xyz"]))?;
    let outcome = answer.cli();
    if !outcome.stdout.is_empty() || outcome.stderr.is_empty() || outcome.exit != Exit::Code(2) {
        ctx.fail_at(
            "L0.text-refusal",
            &answer,
            format!(
                "a refusal in text mode exited {:?} with {} bytes on stdout and {} on stderr",
                outcome.exit,
                outcome.stdout.len(),
                outcome.stderr.len()
            ),
        );
    }
    Ok(())
}

/// `L0.json-mode` and `L1.unknown-argument`: the probe with an unknown option is refused in JSON mode with `--json`
/// before or after the unknown option, and after `--`, `--json` is an operand and selects nothing (ATIP-0010 1.4).
fn probe_variants(ctx: &mut Ctx<'_>) -> Res<()> {
    let Some(probe) = ctx.probe() else {
        for id in ["L1.unknown-argument", "L0.json-mode"] {
            ctx.unprovided(
                id,
                Detail::new(
                    "missing-fixture-entry",
                    "the fixture has no probe, and the tool no schema",
                ),
            );
        }
        return Ok(());
    };
    let words = words_of(&probe);
    let with = |tail: &[&str]| {
        Call::new(
            words
                .iter()
                .cloned()
                .chain(tail.iter().map(|word| (*word).to_string())),
        )
    };
    let after = send_call(ctx, &with(&["--bogus-xyz", "--json"]))?;
    let before = send_call(ctx, &with(&["--json", "--bogus-xyz"]))?;
    let dashed = send_call(ctx, &with(&["--", "--json"]))?;
    for answer in [&after, &before] {
        if answer.ok() != Some(false) {
            ctx.fail_at(
                "L0.json-mode",
                answer,
                "a parse failure with --json printed no failure envelope",
            );
        }
    }
    if dashed.envelope().is_some() {
        ctx.fail_at(
            "L0.json-mode",
            &dashed,
            "--json after -- selected JSON mode",
        );
    }
    if ctx.runs("L1.unknown-argument") {
        unknown_argument(ctx, &probe, &after, with)?;
    }
    Ok(())
}

/// The full argument set of the operation `id`, asking `schema` for its document when discovery read none (the interface
/// mode reads the tree alone); `None` when the tool answers neither.
fn declared(ctx: &mut Ctx<'_>, id: &str) -> Res<Option<Vec<Value>>> {
    if ctx.op(id).is_some() {
        return Ok(Some(ctx.arguments(id)));
    }
    let mut arguments = Map::new();
    arguments.insert("operation".to_string(), json!(id));
    let request = plain(ctx, Request::new("schema", arguments));
    let answer = ctx.send(&request)?;
    Ok(ctx
        .catalog
        .as_ref()
        .zip(answer.data().filter(|data| data["kind"] == "operation"))
        .map(|(catalog, document)| catalog.full_arguments(document)))
}

/// Whether `answer` refuses a malformed argv as ATIP-0033 2.4 asks: `INPUT_INVALID` with `reason` and `field`, or a finer
/// code in its place (ATIP-0002 4.2), whose reason is not judged. That a refusal exits 2 is `L0.outcome`'s to judge.
fn refuses_malformed(answer: &Answer, reason: &str, field: &str) -> bool {
    answer.refused()
        && match answer.code() {
            Some("INPUT_INVALID") => {
                answer.reason() == Some(reason) && answer.field() == Some(field)
            }
            Some(code) => atip::is_finer_input_code(code),
            None => false,
        }
}

/// `L1.unknown-argument`: an option the probe's operation does not declare (long, joined to a value, with a word after
/// it, short) is refused as `UNKNOWN_ARGUMENT` at its name, `expected` the declared arguments (ATIP-0033 2.4, ATIP-0002
/// 1.1). `after` answered the long one alone.
fn unknown_argument(
    ctx: &mut Ctx<'_>,
    probe: &Request,
    after: &Answer,
    with: impl Fn(&[&str]) -> Call,
) -> Res<()> {
    const ID: &str = "L1.unknown-argument";
    let arguments = declared(ctx, &probe.operation)?;
    let taken = |letter: char| {
        arguments.iter().flatten().any(|argument| {
            argument["cli"]["short"]
                .as_str()
                .is_some_and(|short| short.chars().eq([letter]))
        })
    };
    let letter = ('a'..='z')
        .rev()
        .find(|letter| *letter != 'h' && !taken(*letter))
        .unwrap_or('Q');
    let short = format!("-{letter}");
    let joined = send_call(ctx, &with(&["--bogus-xyz=1", "--json"]))?;
    let worded = send_call(ctx, &with(&["--bogus-xyz", "xyz", "--json"]))?;
    let lettered = send_call(ctx, &with(&[&short, "--json"]))?;
    let names: Option<BTreeSet<&str>> = arguments
        .as_ref()
        .map(|arguments| arguments.iter().map(atip::catalog::name_of).collect());
    let letter = format!("/{letter}");
    for (answer, field) in [
        (after, "/bogusXyz"),
        (&*joined, "/bogusXyz"),
        (&*worded, "/bogusXyz"),
        (&*lettered, letter.as_str()),
    ] {
        if !refuses_malformed(answer, "UNKNOWN_ARGUMENT", field)
            || answer.meta()["operation"] != probe.operation.as_str()
        {
            ctx.fail_at(
                ID,
                answer,
                format!(
                    "an unknown option answered {}, not INPUT_INVALID (UNKNOWN_ARGUMENT) at {field:?} of {}",
                    answer.outcome_words(),
                    probe.operation
                ),
            );
            continue;
        }
        let (Some(names), Some("INPUT_INVALID")) = (&names, answer.code()) else {
            continue;
        };
        let expected: BTreeSet<&str> = answer
            .envelope()
            .and_then(|envelope| envelope["error"]["expected"].as_array())
            .into_iter()
            .flatten()
            .filter_map(Value::as_str)
            .collect();
        if expected != *names {
            ctx.fail_at(
                ID,
                answer,
                format!("an unknown option lists {expected:?} as expected, not the declared arguments {names:?}"),
            );
        }
    }
    Ok(())
}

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

/// The first sample of each key, in key order. With the samples in id order, the one a check takes for a kind does not
/// depend on the order the catalog lists its operations in.
fn one_per<K: Ord, T>(samples: impl IntoIterator<Item = (K, T)>) -> impl Iterator<Item = T> {
    let mut first = BTreeMap::new();
    for (key, sample) in samples {
        first.entry(key).or_insert(sample);
    }
    first.into_values()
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

/// The command words of the operation `id`, then `tail`.
fn argv_of<S: AsRef<str>>(id: &str, tail: &[S]) -> Call {
    Call::new(
        atip::id::words(id)
            .map(str::to_string)
            .chain(tail.iter().map(|word| word.as_ref().to_string())),
    )
}

/// `argv` with `words` before its closing `--json`.
fn before_json(argv: &[String], words: impl IntoIterator<Item = String>) -> Call {
    let at = argv
        .iter()
        .position(|word| word == "--json")
        .unwrap_or(argv.len());
    let mut out = argv.to_vec();
    out.splice(at..at, words);
    Call::new(out)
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
fn malformed_argv(ctx: &mut Ctx<'_>) -> Res<()> {
    const ID: &str = "L1.malformed-argv";
    let operations = read_operations(ctx);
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
fn argv_order(ctx: &mut Ctx<'_>) -> Res<()> {
    const ID: &str = "L1.argv-order";
    let operations = read_operations(ctx);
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

/// `L1.help-line`, `L2.help-guide`: the first line of the root `--help` names `<tool> schema --json` and, at L2,
/// `<tool> skills list` and `<tool> skills get <ID>`. `L0.help-schema`: a first line that names `<tool> schema --json`
/// is followed once, and the call answers a success (ATIP-0035 1.3).
fn help_line(ctx: &mut Ctx<'_>) -> Res<()> {
    let answer = send_call(ctx, &Call::new(["--help"]))?;
    let text = stdout(&answer);
    let first = text.lines().next().unwrap_or_default().to_string();
    let tool = ctx.tool_name().to_string();
    if ctx.runs("L1.help-line") && answer.cli().exit != Exit::Code(0) {
        ctx.fail_at(
            "L1.help-line",
            &answer,
            format!("--help exited {:?}", answer.cli().exit),
        );
    }
    let schema = first.contains(&format!("{tool} schema --json"));
    if ctx.runs("L1.help-line") && !schema {
        ctx.fail_at(
            "L1.help-line",
            &answer,
            format!("the first line of --help, {first:?}, does not name `{tool} schema --json`"),
        );
    }
    if ctx.runs("L0.help-schema") && schema {
        let described = send_call(ctx, &Call::new(["schema", "--json"]))?;
        if !described.succeeded() {
            ctx.fail_at(
                "L0.help-schema",
                &described,
                format!(
                    "the first line of --help names `{tool} schema --json`, which answered {}",
                    described.outcome_words()
                ),
            );
        }
    }
    if ctx.runs("L2.help-guide") {
        let unnamed: Vec<String> = [
            format!("{tool} skills list"),
            format!("{tool} skills get <ID>"),
        ]
        .into_iter()
        .filter(|command| !first.contains(command.as_str()))
        .collect();
        if !unnamed.is_empty() {
            ctx.fail_at(
                "L2.help-guide",
                &answer,
                format!(
                    "the first line of --help, {first:?}, does not name `{}`",
                    unnamed.join("` or `")
                ),
            );
        }
    }
    Ok(())
}

/// `L1.help-json`: `--help` and `--version` with `--json` are refused with `INPUT_INVALID`, `field` `""`, after the path
/// resolved; `--help` hints at `schema` for the node (ATIP-0035 1.2).
fn help_json(ctx: &mut Ctx<'_>) -> Res<()> {
    const ID: &str = "L1.help-json";
    let operation = ctx
        .probe()
        .map_or_else(|| "schema".to_string(), |probe| probe.operation);
    let mut words: Vec<String> = atip::id::words(&operation).map(str::to_string).collect();
    words.extend(["--help".to_string(), "--json".to_string()]);
    let calls = [
        Call::new(["--help", "--json"]),
        Call::new(words),
        Call::new(["nosuch-xyz", "--help", "--json"]),
        Call::new(["--version", "--json"]),
    ];
    let mut answers = Vec::new();
    for call in &calls {
        answers.push(send_call(ctx, call)?);
    }
    let hint = |answer: &Answer| {
        answer
            .envelope()
            .map_or_default(|envelope| envelope["error"]["hint"].clone())
    };
    let refused_here =
        |answer: &Answer| answer.code() == Some("INPUT_INVALID") && answer.field() == Some("");
    if !refused_here(&answers[0])
        || hint(&answers[0])["operation"] != "schema"
        || hint(&answers[0])["arguments"].get("operation").is_some()
    {
        ctx.fail_at(
            ID,
            &answers[0],
            format!(
                "--help --json answered {}, not INPUT_INVALID at \"\" hinting at schema",
                answers[0].outcome_words()
            ),
        );
    }
    if !refused_here(&answers[1])
        || hint(&answers[1])["arguments"]["operation"] != operation.as_str()
    {
        ctx.fail_at(ID, &answers[1], format!("{operation} --help --json answered {}, not INPUT_INVALID hinting at schema of {operation}", answers[1].outcome_words()));
    }
    if answers[2].code() != Some("OPERATION_NOT_FOUND") {
        ctx.fail_at(
            ID,
            &answers[2],
            format!(
                "an unknown word with --help --json answered {}, not OPERATION_NOT_FOUND",
                answers[2].outcome_words()
            ),
        );
    }
    if !refused_here(&answers[3]) {
        ctx.fail_at(
            ID,
            &answers[3],
            format!(
                "--version --json answered {}, not INPUT_INVALID at \"\"",
                answers[3].outcome_words()
            ),
        );
    }
    Ok(())
}

/// The requests that leave a required value out: each `missingValue` the fixture lists and, for each covered operation
/// it lists none for, its request without the first required argument it holds that the environment does not fill. An effect other than `read` is sent
/// only in a deep run, whose calls have copies of their own.
fn missing_values(ctx: &Ctx<'_>) -> Vec<Request> {
    let mut requests: Vec<Request> = ctx
        .fixture
        .operations
        .values()
        .flat_map(|entries| &entries.missing_value)
        .map(|invocation| Request::new(invocation.operation.clone(), invocation.arguments.clone()))
        .collect();
    for (id, base) in ctx.covered() {
        if !ctx.fixture.entries(&id).missing_value.is_empty()
            || (!ctx.deep && ctx.effect(&id) != "read")
        {
            continue;
        }
        let arguments = ctx.arguments(&id);
        let given = arguments.iter().find(|argument| {
            atip::catalog::is_required(argument)
                && !ctx.fills(argument)
                && base.contains_key(atip::catalog::name_of(argument))
        });
        if let Some(argument) = given {
            let name = atip::catalog::name_of(argument);
            requests.push(Request::new(id, base).without(name));
        }
    }
    requests
}

/// `L0.no-prompt`: a request that leaves a required value out is refused at once, with stdin at end of file and, in a
/// deep run, with stdin and stdout on a terminal (ATIP-0010 2.4). Each operation asks for its own values, so each is
/// sent one ([`missing_values`]).
fn no_prompt(ctx: &mut Ctx<'_>) -> Res<()> {
    const ID: &str = "L0.no-prompt";
    let calls: Vec<Call> = missing_values(ctx)
        .iter()
        .map(|request| Call::new(render(&request.operation, &request.arguments)))
        .collect();
    if calls.is_empty() {
        ctx.unprovided(ID, Detail::new("missing-fixture-entry", "the fixture lists no missingValue request, and no covered operation has a required argument to leave out"));
        return Ok(());
    }
    // The calls of a deep run have copies of their own and go together; the others share one, in turn.
    let controls = if ctx.deep {
        send_calls(ctx, &calls)?
    } else {
        calls
            .iter()
            .map(|call| send_call(ctx, call))
            .collect::<Res<_>>()?
    };
    let limit = ctx.cli().timeout();
    for (call, control) in calls.into_iter().zip(&controls) {
        if !control.refused() {
            ctx.fail_at(
                ID,
                control,
                format!(
                    "a request without a required value answered {} with stdin at end of file",
                    control.outcome_words()
                ),
            );
            continue;
        }
        if !ctx.deep {
            continue;
        }
        let deadline = (control.cli().elapsed * 2 + Duration::from_secs(2)).min(limit);
        let terminal = ctx.cli().run_on_terminal(&call.on_terminal(), deadline)?;
        ctx.seen(&terminal);
        match &terminal.cli().at_deadline {
            None if terminal.refused() => {}
            None => ctx.fail_at(ID, &terminal, format!("on a terminal it answered {}", terminal.outcome_words())),
            Some(seen) if seen.reacted_to_eof || !seen.output.is_empty() => ctx.fail_at(
                ID,
                &terminal,
                format!("on a terminal it waited for input: {:?}", String::from_utf8_lossy(&seen.output)),
            ),
            Some(_) => ctx.unprovided(ID, terminal.detail("ran-over-time-limit", "on a terminal it ran past the deadline without output or a reaction to end of file")),
        }
    }
    Ok(())
}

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
fn no_env_switch(ctx: &mut Ctx<'_>) -> Res<()> {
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
fn same_answer(a: &Answer, b: &Answer, volatile: &BTreeSet<String>) -> bool {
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
fn compared(ctx: &Ctx<'_>) -> Vec<(String, Map<String, Value>)> {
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
            && ctx.effect(&id) == "read"
            && let Some(example) = ctx
                .op(&id)
                .and_then(|op| op["examples"].get(0))
                .and_then(Value::as_object)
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

fn flag_form_run(ctx: &mut Ctx<'_>) -> Res<()> {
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
fn changing_nothing(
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
fn input_conflict(ctx: &mut Ctx<'_>) -> Res<()> {
    const ID: &str = "L1.input-conflict";
    let mut names = Vec::new();
    let mut calls = Vec::new();
    // Per value type: the argv, the argument and its value.
    let mut merged = BTreeMap::new();
    let mut written = None;
    let mut requests = compared(ctx);
    requests.sort_by_cached_key(|(id, _)| ctx.effect(id) != "read");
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
                names.push(name.clone());
                calls.push(with_input(&argv, &json!({ name.as_str(): other })));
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
    if names.is_empty() {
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
fn control_in_document(ctx: &mut Ctx<'_>) -> Res<()> {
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
fn input_framing(ctx: &mut Ctx<'_>) -> Res<()> {
    const ID: &str = "L1.input-framing";
    let mut covered = ctx.covered();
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

/// `L1.argv-grammar`: a valued option answers the same joined (`--name=value`) and separate (`--name value`), operands
/// answer the same after `--`, and a comma list answers the same split on `,` and repeated, and refuses an empty piece
/// (ATIP-0033 2, 3.2).
fn argv_grammar(ctx: &mut Ctx<'_>) -> Res<()> {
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

/// One comma list of a covered request: the flag, its pointer and the three forms of it.
struct CommaList {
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
    let mut covered = ctx.covered();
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
    let one_write = lists.iter().all(|list| !list.still);
    let paired: Vec<&CommaList> = lists
        .iter()
        .enumerate()
        .filter(|(at, list)| list.still || (one_write && *at == 0))
        .map(|(_, list)| list)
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

/// The arguments of `arguments` a batch item holds: no control argument (ATIP-0019 4.2).
fn item(arguments: &Map<String, Value>) -> Value {
    Value::Object(
        arguments
            .iter()
            .filter(|(name, _)| !atip::step::is_control(name))
            .map(|(k, v)| (k.clone(), v.clone()))
            .collect(),
    )
}

/// The call of operation `id` with the batch `items`.
fn batch_call(id: &str, items: &Value) -> Call {
    let mut words: Vec<String> = atip::id::words(id).map(str::to_string).collect();
    words.push(format!("--input={items}"));
    words.push("--json".to_string());
    Call::new(words)
}

/// The operations that take a batch whose elements carry an `idempotencyKey` of their own.
fn keyed_batch_operations(ctx: &Ctx<'_>) -> Vec<String> {
    ctx.operation_ids()
        .into_iter()
        .filter(|id| {
            ctx.op(id).is_some_and(|op| op["input"]["batch"] == true)
                && ctx
                    .arguments(id)
                    .iter()
                    .any(|argument| atip::catalog::name_of(argument) == "idempotencyKey")
        })
        .collect()
}

fn no_keyed_batches(ctx: &mut Ctx<'_>, id: &str) {
    ctx.unprovided(
        "L2.idempotency-key",
        Detail::new(
            "missing-fixture-entry",
            format!(
                "{id} takes a batch and idempotencyKey and the fixture lists no keyedBatches of it"
            ),
        ),
    );
}

/// The items of a batch report.
fn report_items(answer: &Answer) -> &[Value] {
    answer
        .data()
        .and_then(|data| data["items"].as_array())
        .map_or(&[], Vec::as_slice)
}

/// `L2.idempotency-key`, its batches: each `keyedBatches` entry of the fixture is sent twice, and the second run reports
/// every item with the `status` and `data` of the first and makes no new effect (ATIP-0047 2.5).
fn keyed_batches(ctx: &mut Ctx<'_>) -> Res<()> {
    const ID: &str = "L2.idempotency-key";
    let fixture = ctx.fixture;
    for id in keyed_batch_operations(ctx) {
        if fixture.is_not_run(&id) {
            ctx.skip(ID, format!("{id}: keyedBatches: notRun"));
            continue;
        }
        let batches = &fixture.entries(&id).keyed_batches;
        if batches.is_empty() {
            no_keyed_batches(ctx, &id);
        }
        for batch in batches {
            let call = batch_call(&id, &Value::Array(batch.clone()));
            let first = ctx.cli().run(&call)?;
            ctx.seen(&first);
            if !ctx.listed_ok(ID, &first) {
                continue;
            }
            ctx.keep(&first);
            let again = ctx.cli().run_after(&first, &call.measured())?;
            ctx.seen(&again);
            let catalog = ctx.catalog.clone().unwrap_or_default();
            let (reported, repeated) = (report_items(&first), report_items(&again));
            if !again.succeeded()
                || reported.len() != repeated.len()
                || reported.iter().zip(repeated).any(|(one, other)| {
                    one["status"] != other["status"]
                        || !repeats_data(&catalog, &id, &one["data"], &other["data"])
                })
            {
                ctx.fail_at(
                    ID,
                    &again,
                    format!(
                        "the keyed batch sent again answered {}, not the status and data of each item of its first run",
                        again.outcome_words()
                    ),
                );
            } else if !again.changes.is_empty() {
                ctx.fail_at(
                    ID,
                    &again,
                    format!(
                        "the keyed batch sent again changed {}",
                        again.changes.join(", ")
                    ),
                );
            }
        }
    }
    Ok(())
}

/// Static fixture-coverage check of the CLI binding's batches: `L2.batch` (issue #180) and the `keyedBatches` of
/// `L2.idempotency-key`.
pub(crate) fn check_static(ctx: &mut Ctx<'_>) {
    if ctx.runs("L2.idempotency-key") {
        for id in keyed_batch_operations(ctx) {
            if ctx.fixture.entries(&id).keyed_batches.is_empty() {
                no_keyed_batches(ctx, &id);
            }
        }
    }
    if !ctx.runs("L2.batch") {
        return;
    }
    const ID: &str = "L2.batch";
    let ops: Vec<String> = ctx
        .operation_ids()
        .into_iter()
        .filter(|id| ctx.op(id).is_some_and(|op| op["input"]["batch"] == true))
        .collect();
    if ops.is_empty() {
        ctx.set(ID, CheckResult::Unsupported);
        return;
    }
    for id in ops {
        let entries = ctx.fixture.entries(&id);
        if entries.ok.is_empty() {
            ctx.unprovided(
                ID,
                Detail::new(
                    "missing-fixture-entry",
                    format!("{id} takes a batch and the fixture lists no ok request of it"),
                ),
            );
        }
        if entries.batch_fails_at.is_empty() {
            ctx.unprovided(
                ID,
                Detail::new(
                    "missing-fixture-entry",
                    format!("{id}: the fixture lists no batchFailsAt"),
                ),
            );
        }
    }
}

/// `L2.batch`: a batch of one `ok` request succeeds with its item written or unchanged (the same request twice would
/// ask a create to succeed twice); a batch whose last item breaks a
/// stateless check is refused at `/<index>/…` with no `data`; a batch whose last element is not an object is refused
/// with `NOT_OBJECT` at `/<index>` of that element; a batch the fixture expects to stop at an item fails with
/// `BATCH_INCOMPLETE` at `/<index>` and the items' statuses (ATIP-0047 1.2, 2).
fn batch(ctx: &mut Ctx<'_>) -> Res<()> {
    const ID: &str = "L2.batch";
    let ops: Vec<String> = ctx
        .operation_ids()
        .into_iter()
        .filter(|id| ctx.op(id).is_some_and(|op| op["input"]["batch"] == true))
        .collect();
    if ops.is_empty() {
        ctx.set(ID, CheckResult::Unsupported);
        return Ok(());
    }
    for id in ops {
        let entries = ctx.fixture.entries(&id).clone();
        let Some(invocation) = entries.ok.first() else {
            ctx.unprovided(
                ID,
                Detail::new(
                    "missing-fixture-entry",
                    format!("{id} takes a batch and the fixture lists no ok request of it"),
                ),
            );
            continue;
        };
        let one = item(&invocation.arguments);
        let mut bad = one.clone();
        bad["bogusXyz"] = json!(1);
        let call = |items: &Value| batch_call(&id, items);
        let mut calls = vec![
            call(&json!([one.clone()])),
            call(&json!([one.clone(), bad])),
            call(&json!([one, 3])),
        ];
        calls.extend(
            entries
                .batch_fails_at
                .iter()
                .map(|case| call(&Value::Array(case.input.clone()))),
        );
        let answers = send_calls(ctx, &calls)?;
        let statuses = |answer: &Answer| -> Vec<String> {
            answer
                .data()
                .and_then(|data| data["items"].as_array())
                .into_iter()
                .flatten()
                .map(|item| item["status"].as_str().unwrap_or_default().to_string())
                .collect()
        };
        let all = statuses(&answers[0]);
        if !answers[0].succeeded()
            || all.len() != 1
            || all
                .iter()
                .any(|status| status != "written" && status != "unchanged")
        {
            ctx.fail_at(
                ID,
                &answers[0],
                format!(
                    "a batch of one ok request answered {} with statuses {all:?}",
                    answers[0].outcome_words()
                ),
            );
        }
        if !answers[1].refused()
            || !answers[1]
                .field()
                .is_some_and(|field| field.starts_with("/1/"))
            || answers[1].data().is_some()
        {
            ctx.fail_at(ID, &answers[1], format!("a batch whose last item breaks a stateless check answered {}, not a refusal at /1/…", answers[1].outcome_words()));
        }
        if answers[2].code() != Some("INPUT_INVALID")
            || answers[2]
                .reason()
                .is_some_and(|reason| reason != "NOT_OBJECT")
            || !answers[2].refused()
            || answers[2].field() != Some("/1")
            || answers[2].data().is_some()
        {
            ctx.fail_at(ID, &answers[2], format!("a batch whose last element is not an object answered {}, not a refusal NOT_OBJECT at /1", answers[2].outcome_words()));
        }
        if entries.batch_fails_at.is_empty() {
            ctx.unprovided(
                ID,
                Detail::new(
                    "missing-fixture-entry",
                    format!("{id}: the fixture lists no batchFailsAt"),
                ),
            );
        }
        for (case, answer) in entries.batch_fails_at.iter().zip(&answers[3..]) {
            let expected: Vec<&str> = (0..case.input.len())
                .map(|at| match at.cmp(&case.index) {
                    std::cmp::Ordering::Less => "done",
                    std::cmp::Ordering::Equal => "failed",
                    std::cmp::Ordering::Greater => "skipped",
                })
                .collect();
            let got = statuses(answer);
            let fits = got.len() == expected.len()
                && got
                    .iter()
                    .zip(&expected)
                    .all(|(got, expected)| match *expected {
                        "done" => got == "written" || got == "unchanged",
                        other => got == other,
                    });
            let field = format!("/{}", case.index);
            if answer.code() != Some("BATCH_INCOMPLETE")
                || answer.field() != Some(field.as_str())
                || !fits
            {
                ctx.fail_at(
                    ID,
                    answer,
                    format!(
                        "a batch that stops at item {} answered {} with statuses {got:?}",
                        case.index,
                        answer.outcome_words()
                    ),
                );
            }
        }
    }
    Ok(())
}

/// `L0.effects`, for the text flags: `--help` and `--version` change nothing (ATIP-0008 2).
fn text_effects(ctx: &mut Ctx<'_>) -> Res<()> {
    let answers = send_calls(
        ctx,
        &[
            Call::new(["--help"]).measured(),
            Call::new(["--version"]).measured(),
        ],
    )?;
    for answer in answers {
        if !answer.changes.is_empty() {
            ctx.fail_at(
                "L0.effects",
                &answer,
                format!(
                    "{} changed {}",
                    answer.cli().call.argv.join(" "),
                    answer.changes.join(", ")
                ),
            );
        }
    }
    Ok(())
}

/// The checks of the CLI binding over every answer of the run, in JSON mode: one document on stdout and nothing on stderr
/// (ATIP-0010 2.1, 2.2).
pub fn judge(ctx: &mut Ctx<'_>, answer: &Answer) {
    if answer.cli().call.json_mode() {
        one_document(ctx, answer);
        stderr(ctx, answer);
    }
}

/// `L0.one-document`: stdout of a JSON-mode answer that is no stream is exactly one JSON document and one newline (ATIP-0010 2.1).
fn one_document(ctx: &mut Ctx<'_>, answer: &Answer) {
    if answer.is_stream() || answer.ended_early() || answer.documents.is_empty() {
        return;
    }
    let stdout = &answer.cli().stdout;
    let body = stdout.strip_suffix(b"\n");
    let one = body.is_some_and(|body| {
        !body.ends_with(b"\n")
            && std::str::from_utf8(body).is_ok()
            && serde_json::from_slice::<Value>(body).is_ok()
    });
    if !one {
        ctx.fail_at(
            "L0.one-document",
            answer,
            format!(
                "stdout holds {} JSON documents, or more than one document and its newline",
                answer.documents.len()
            ),
        );
    }
}

/// `L0.stderr`, `L0.stderr-quiet`: stderr of a JSON-mode answer carries neither the result nor the error, and is empty
/// (ATIP-0010 2.2).
fn stderr(ctx: &mut Ctx<'_>, answer: &Answer) {
    let outcome = answer.cli();
    if outcome.stderr.is_empty() {
        return;
    }
    let text = String::from_utf8_lossy(&outcome.stderr);
    let carries = text.lines().any(|line| {
        serde_json::from_str::<Value>(line)
            .is_ok_and(|value| value.get("ok").is_some() || answer.documents.contains(&value))
    });
    if carries {
        ctx.fail_at("L0.stderr", answer, "stderr carries the envelope");
    }
    ctx.fail_at(
        "L0.stderr-quiet",
        answer,
        format!(
            "stderr is not empty in JSON mode: {}",
            text.lines().next().unwrap_or_default()
        ),
    );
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
