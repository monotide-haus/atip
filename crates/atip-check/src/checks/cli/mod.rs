//! The checks of the CLI binding alone (ATIP-0010, ATIP-0011 and ATIP-0033 to ATIP-0035): what a command line, a terminal and the process's channels
//! add to the core. They send argv the rendering of ATIP-0034 Table T9 never makes, through [`crate::driver::CliDriver`].

mod argv;
mod batch;
mod flags;
mod help;
mod input;

use std::collections::{BTreeMap, BTreeSet};
use std::rc::Rc;

use argv::{argv_grammar, argv_order, malformed_argv};
use batch::{batch, keyed_batch_operations, keyed_batches, no_keyed_batches};
use flags::{flag_form_run, no_env_switch};
use help::{help_json, help_line, no_prompt};
use input::{control_in_document, input_conflict, input_dash_values, input_env, input_framing};
use serde_json::{Map, Value, json};

use super::{Ctx, Res, plain};
use crate::driver::cli::render;
use crate::driver::{Answer, Request};
use crate::exec::{Call, Exit};
use crate::progress;
use crate::report::{CheckResult, Detail};

pub use flags::{SWITCHES, differences};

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
    if ctx.begins_any(&[
        "L0.help-schema",
        "L1.help-line",
        "L1.help-length",
        "L2.help-guide",
    ]) {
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
    if ctx.begins("L1.input-env") {
        input_env(ctx)?;
    }
    if ctx.begins("L1.input-dash-values") {
        input_dash_values(ctx)?;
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

/// The first sample of each key, in key order. With the samples in id order, the one a check takes for a kind does not
/// depend on the order the catalog lists its operations in.
fn one_per<K: Ord, T>(samples: impl IntoIterator<Item = (K, T)>) -> impl Iterator<Item = T> {
    let mut first = BTreeMap::new();
    for (key, sample) in samples {
        first.entry(key).or_insert(sample);
    }
    first.into_values()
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
