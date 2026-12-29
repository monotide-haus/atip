//! The checks of what a tool says of a command line: `--help`, `--help --json` and no prompt for a missing value.

use std::time::Duration;

use super::{send_call, send_calls, stdout};
use crate::checks::{Ctx, Res};
use crate::driver::cli::render;
use crate::driver::{Answer, Request};
use crate::exec::{Call, Exit};

/// The most characters the text of the root `--help` holds (ATIP-0035 1.5).
const ROOT_HELP_LIMIT: usize = 10_000;

/// `L1.help-line`, `L2.help-guide`: the first line of the root `--help` names `<tool> schema --json` and, at L2,
/// `<tool> skills list` and `<tool> skills get <ID>`. `L0.help-schema`: a first line that names `<tool> schema --json`
/// is followed once, and the call answers a success (ATIP-0035 1.3). `L1.help-length`: the same text is at most
/// [`ROOT_HELP_LIMIT`] code points (ATIP-0035 1.5).
pub(crate) fn help_line(ctx: &mut Ctx<'_>) -> Res<()> {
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
    if ctx.runs("L1.help-length") {
        let length = text.chars().count();
        if length > ROOT_HELP_LIMIT {
            ctx.fail_at(
                "L1.help-length",
                &answer,
                format!(
                    "the root --help prints {length} characters, more than {ROOT_HELP_LIMIT}: declare `groups` in the tree and show them in --help; `{tool} <collection> --help` lists the operations of a collection"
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
pub(crate) fn help_json(ctx: &mut Ctx<'_>) -> Res<()> {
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
pub(crate) fn no_prompt(ctx: &mut Ctx<'_>) -> Res<()> {
    const ID: &str = "L0.no-prompt";
    let calls: Vec<Call> = missing_values(ctx)
        .iter()
        .map(|request| Call::new(render(&request.operation, &request.arguments)))
        .collect();
    if calls.is_empty() {
        ctx.no_subject(
            ID,
            "the fixture lists no missingValue request, and no covered operation has a required argument to leave out",
            |whole| !missing_values(whole).is_empty(),
        );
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
