//! The checks of every document the run saw (ATIP-0001, ATIP-0002), and the document rules of `atip::check` (ATIP-0001 to ATIP-0003, ATIP-0008, ATIP-0021, ATIP-0028 to ATIP-0032, ATIP-0041 to ATIP-0045) given to
//! the checks that own them. What a binding alone adds to every answer (ATIP-0010 2; ATIP-0014 1.1, 2, 3, ATIP-0015 1, ATIP-0016 1, ATIP-0017 2, ATIP-0038 1, ATIP-0050 1; ATIP-0039 2.4, ATIP-0013 1, ATIP-0054 1) is judged by that binding's module, [`super::cli::judge`], [`super::http::judge`] and
//! [`super::mcp::judge`].

use std::collections::BTreeSet;

use serde_json::{Map, Value};

use atip::catalog::RESERVED_ARGUMENTS;
use atip::schema::Shape;

use super::{Ctx, Known};
use crate::driver::{Answer, Transport};
use crate::fixture::Registry;
use crate::glob;
use crate::report::Detail;

/// Runs the checks of this module over every answer of the run.
pub fn run(ctx: &mut Ctx<'_>) {
    let answers = ctx.answers.clone();
    // the findings of `L0.step-secrets`: a step the run saw many times is one finding
    let mut secrets = BTreeSet::new();
    for answer in &answers {
        // The runs of `L0.no-env-switch` under a changed environment or on a terminal are judged by it alone.
        if is_variation(answer) {
            continue;
        }
        if answer.json_mode() {
            envelope(ctx, answer);
            compact(ctx, answer);
        }
        match &answer.transport {
            Transport::Cli(_) => super::cli::judge(ctx, answer),
            Transport::Http(_) => super::http::judge(ctx, answer),
            Transport::Mcp(_) => super::mcp::judge(ctx, answer),
        }
        outcome(ctx, answer);
        error_class(ctx, answer);
        registered(ctx, answer);
        if ctx.runs("L0.refusal-effects") {
            refusal_effects(ctx, answer);
        }
        if ctx.runs("L1.constraints") {
            undeclared_constraint(ctx, answer);
        }
        if ctx.runs("L0.step-secrets") {
            step_secrets(ctx, answer, &mut secrets);
        }
        if ctx.deep || ctx.runs("L0.answers") {
            rules(ctx, answer);
        }
    }
    registry(ctx);
    if ctx.known.errors.is_none() && answers.iter().any(|answer| answer.code().is_some()) {
        ctx.unprovided(
            "L0.error-class",
            Detail::new(
                "missing-fixture-entry",
                "the tool answers no schema errors registry and the fixture lists none",
            ),
        );
    }
    if ctx.runs("L1.output-data") && !ctx.was_judged("L1.output-data") {
        let here = ctx.operation_ids();
        ctx.no_subject(
            "L1.output-data",
            "no request of an operation other than schema succeeded with data",
            |whole| {
                whole
                    .covered()
                    .iter()
                    .any(|(id, _)| id != "schema" && !here.contains(id))
            },
        );
    }
    let unanswered: Vec<String> = ctx
        .asked_operations()
        .iter()
        .filter(|asked| {
            // the operation the answer names, not the one the request did
            !answers
                .iter()
                .any(|answer| answer.succeeded() && answer.meta()["operation"] == asked.as_str())
        })
        .cloned()
        .collect();
    for operation in unanswered {
        ctx.unprovided(
            "L1.output-data",
            Detail::new(
                "missing-fixture-entry",
                format!("the run is asked for {operation}, and no request of it succeeded"),
            ),
        );
    }
}

/// Whether `answer` is a run of `L0.no-env-switch` under one of its variables or with stdout on a terminal.
fn is_variation(answer: &Answer) -> bool {
    let Transport::Cli(outcome) = &answer.transport else {
        return false;
    };
    outcome.call.pty
        || outcome.call.env.iter().any(|(name, _)| {
            super::cli::SWITCHES
                .iter()
                .any(|(switch, _)| switch == name)
        })
}

/// Whether `value` holds a `null` anywhere.
fn has_null(value: &Value) -> bool {
    match value {
        Value::Null => true,
        Value::Array(items) => items.iter().any(has_null),
        Value::Object(members) => members.values().any(has_null),
        _ => false,
    }
}

/// Whether an envelope holds a `null` outside `data` (ATIP-0001 1.4).
fn null_outside_data(envelope: &Value) -> bool {
    envelope.as_object().is_some_and(|members| {
        members
            .iter()
            .any(|(key, value)| key != "data" && has_null(value))
    })
}

/// What breaks the contract markers of a document: `contract` and `contractVersion` of an envelope's `meta` or a start
/// line, and `meta.schemaVersion` of a `schema` answer (ATIP-0001 1.5, ATIP-0004 2.4). `minor` is the one the tool
/// declares, which every answer carries.
fn contract_problems(document: &Value, minor: &str) -> Vec<String> {
    let (holder, what) = if document["type"] == "start" {
        (document, "the start line")
    } else if document["type"] == "end" {
        (&document["result"]["meta"], "the end line's meta")
    } else if document.get("type").is_some() {
        return Vec::new();
    } else {
        (&document["meta"], "meta")
    };
    let mut out = Vec::new();
    if holder["contract"] != atip::CONTRACT {
        out.push(format!(
            "{what}.contract is {}, not {}",
            holder["contract"],
            atip::CONTRACT
        ));
    }
    if holder["contractVersion"] != minor {
        out.push(format!(
            "{what}.contractVersion is {}, not {minor}",
            holder["contractVersion"]
        ));
    }
    if document["ok"] == true
        && document["meta"]["operation"] == "schema"
        && document["meta"]["schemaVersion"] != minor
    {
        out.push(format!(
            "meta.schemaVersion of a schema answer is {}, not {minor}",
            document["meta"]["schemaVersion"]
        ));
    }
    out
}

/// `L0.envelope`, `L0.no-null`, `L0.contract`: each document of a JSON-mode answer is a valid envelope or stream line,
/// holds no `null` outside `data`, and carries the contract and the minor. A schema finding that is a `null` or a marker
/// is reported by its own check. An answer with no document at all is `L0.json-mode`'s on the CLI and `L0.envelope`'s on
/// HTTP, whose body is the envelope (ATIP-0014 1.1, ATIP-0015 1.1), and on MCP, whose result carries it (ATIP-0013 1); a call of
/// a tool that is none of the three is `L1.mcp-unknown-tool`'s.
fn envelope(ctx: &mut Ctx<'_>, answer: &Answer) {
    if answer.documents.is_empty() {
        if !answer.ended_early() {
            match &answer.transport {
                Transport::Cli(_) => ctx.fail_at(
                    "L0.json-mode",
                    answer,
                    "a JSON-mode request printed no JSON document",
                ),
                // a 204, a 304 and the answer to a HEAD have no body by definition (RFC 9110 9.3.2, 15.3.5, 15.4.5)
                Transport::Http(exchange)
                    if exchange.request.method == "HEAD"
                        || exchange
                            .response
                            .as_ref()
                            .is_some_and(|response| matches!(response.status, 204 | 304)) => {}
                Transport::Http(_) => ctx.fail_at(
                    "L0.envelope",
                    answer,
                    "the response body is not one JSON document",
                ),
                Transport::Mcp(exchange) => {
                    let umbrella = exchange.request["params"]["name"]
                        .as_str()
                        .and_then(atip::mcp::tool_effect)
                        .is_some();
                    if umbrella {
                        ctx.fail_at(
                            "L0.envelope",
                            answer,
                            "the call answered no envelope in structuredContent",
                        );
                    }
                }
            }
        }
        return;
    }
    let stream = answer.is_stream();
    for document in &answer.documents {
        let nulls = if stream {
            document["type"] == "end" && null_outside_data(&document["result"])
        } else {
            null_outside_data(document)
        };
        if nulls {
            ctx.fail_at("L0.no-null", answer, "a member outside data is null");
        }
        let markers = contract_problems(document, ctx.minor());
        for problem in &markers {
            ctx.fail_at("L0.contract", answer, problem.clone());
        }
        if nulls || !markers.is_empty() {
            continue;
        }
        let shape = if stream {
            Shape::StreamLine
        } else {
            Shape::Envelope
        };
        if let Some(why) = atip::check::contract_problem(shape, document) {
            // a stream line is a stream's, judged from L2 (ATIP-0045 1.1)
            ctx.fail_at(
                if stream { "L2.stream" } else { "L0.envelope" },
                answer,
                why,
            );
        }
    }
    if let Some(tool) = answer.meta()["tool"].as_str()
        && !ctx.tool.is_empty()
        && tool != ctx.tool
    {
        ctx.fail_at(
            "L0.envelope",
            answer,
            format!("meta.tool is {tool}, another tool than {}", ctx.tool),
        );
    }
}

/// Whether `text` has no space, tab, CR or LF outside JSON strings.
pub fn is_compact(text: &str) -> bool {
    let mut in_string = false;
    let mut escaped = false;
    for c in text.chars() {
        if in_string {
            if escaped {
                escaped = false;
            } else if c == '\\' {
                escaped = true;
            } else if c == '"' {
                in_string = false;
            }
        } else if c == '"' {
            in_string = true;
        } else if matches!(c, ' ' | '\t' | '\r' | '\n') {
            return false;
        }
    }
    true
}

/// `L0.compact`: every JSON document is one compact line (ATIP-0001 1): on stdout, in a response body, in an event's `data`.
fn compact(ctx: &mut Ctx<'_>, answer: &Answer) {
    if answer.documents.is_empty() {
        return;
    }
    let stdout = answer.document_text();
    let indented = stdout
        .split('\n')
        .filter(|line| !line.is_empty())
        .any(|line| !is_compact(line))
        || stdout
            .split('\n')
            .filter(|line| !line.trim().is_empty())
            .count()
            > answer.documents.len();
    if indented {
        ctx.fail_at(
            "L0.compact",
            answer,
            "a JSON document is not one compact line",
        );
    }
}

/// `L0.outcome`: the binding's outcome signal agrees with `ok` and `error.refused` (ATIP-0011 Table T3, ATIP-0014 Table T3, ATIP-0013 Table T3), and a refusal carries no
/// `data` (ATIP-0002 1.3).
fn outcome(ctx: &mut Ctx<'_>, answer: &Answer) {
    for problem in ctx.outcome_problems(answer) {
        ctx.fail_at("L0.outcome", answer, problem);
    }
    if answer.refused() && answer.data().is_some() {
        ctx.fail_at("L0.outcome", answer, "a refusal carries data");
    }
    ctx.judged("L0.outcome");
}

/// `L0.error-class`: `error.refused` is the code's condition, and `refused` and `retryable` are the registry's (ATIP-0002 1.2, 5.2). A code the registry lacks is `L0.registry`'s.
fn error_class(ctx: &mut Ctx<'_>, answer: &Answer) {
    let Some(envelope) = answer.envelope() else {
        return;
    };
    let error = &envelope["error"];
    let Some(code) = error["code"].as_str() else {
        return;
    };
    if let Some(refusal) = atip::is_refusal(code)
        && error["refused"] != refusal
    {
        ctx.fail_at(
            "L0.error-class",
            answer,
            format!(
                "{code}: error.refused is {}, its condition makes it {refusal}",
                error["refused"]
            ),
        );
    }
    let row = ctx.known.row(code).cloned();
    if let Some(row) = row {
        for member in ["refused", "retryable"] {
            if error[member] != row[member] {
                ctx.fail_at(
                    "L0.error-class",
                    answer,
                    format!(
                        "{code}: error.{member} is {}, the registry's is {}",
                        error[member], row[member]
                    ),
                );
            }
        }
    }
}

/// The emitted codes, reasons and warnings of `answer` that the known registries lack.
fn unregistered(known: &Known, answer: &Answer) -> Vec<String> {
    let Some(envelope) = answer.envelope() else {
        return Vec::new();
    };
    let mut out = Vec::new();
    let mut errors = vec![&envelope["error"]];
    if let Some(details) = envelope["error"]["details"].as_array() {
        errors.extend(details);
    }
    if known.errors.is_some() {
        for error in errors {
            let Some(code) = error["code"].as_str() else {
                continue;
            };
            match known.row(code) {
                None => out.push(format!("the code {code} is not in the error registry")),
                Some(row) => {
                    if let Some(reason) = error["reason"].as_str() {
                        let listed = row["reasons"]
                            .as_array()
                            .is_some_and(|reasons| reasons.iter().any(|r| r["reason"] == reason));
                        if !listed {
                            out.push(format!(
                                "the reason {reason} is not registered under {code}"
                            ));
                        }
                    }
                }
            }
        }
    }
    if let Some(warnings) = &known.warnings {
        for warning in envelope["meta"]["warnings"]
            .as_array()
            .into_iter()
            .flatten()
        {
            if let Some(code) = warning["code"].as_str()
                && !warnings.iter().any(|known| known == code)
            {
                out.push(format!("the warning {code} is not in the warning registry"));
            }
        }
    }
    out
}

/// `L0.registry`, for one answer: every emitted code, reason and warning is registered (ATIP-0002 5, ATIP-0003 1, ATIP-0002 6).
fn registered(ctx: &mut Ctx<'_>, answer: &Answer) {
    for problem in unregistered(&ctx.known, answer) {
        ctx.fail_at("L0.registry", answer, problem);
    }
}

/// `L0.registry`, for the registries: the tool answers them, each row is a valid entry, and with a listed fixture
/// registry they equal the fixture's copy.
fn registry(ctx: &mut Ctx<'_>) {
    const ID: &str = "L0.registry";
    let Some(rows) = ctx.known.errors.clone() else {
        ctx.unprovided(
            ID,
            Detail::new(
                "missing-fixture-entry",
                "the tool answers no schema errors registry and the fixture lists none",
            ),
        );
        return;
    };
    let from_tool = ctx
        .schema_answers
        .get(1)
        .is_some_and(|(_, answer)| answer.succeeded());
    if from_tool {
        for row in &rows {
            if let Some(why) = atip::schema::problems(Shape::RegistryEntry, row).first() {
                ctx.fail(
                    ID,
                    Detail::new("registry", format!("{}: {why}", row["code"])),
                );
            }
        }
    }
    let Registry::Listed(listed) = &ctx.fixture.registry else {
        return;
    };
    if !from_tool {
        return;
    }
    let tool: BTreeSet<String> = rows
        .iter()
        .filter_map(|row| row["code"].as_str().map(str::to_string))
        .collect();
    let fixture: BTreeSet<String> = listed.iter().map(|row| row.code.clone()).collect();
    for code in tool.symmetric_difference(&fixture) {
        let side = if tool.contains(code) {
            "the tool's"
        } else {
            "the fixture's"
        };
        ctx.fail(
            ID,
            Detail::new("registry", format!("{code} is only in {side} registry")),
        );
    }
    for row in listed {
        let Some(found) = rows.iter().find(|entry| entry["code"] == row.code.as_str()) else {
            continue;
        };
        if found["refused"] != row.refused || found["retryable"] != row.retryable {
            ctx.fail(
                ID,
                Detail::new(
                    "registry",
                    format!(
                        "{}: the tool registers refused {} retryable {}, the fixture {} {}",
                        row.code, found["refused"], found["retryable"], row.refused, row.retryable
                    ),
                ),
            );
        }
        if let Some(reasons) = &row.reasons {
            let mut theirs: Vec<String> = found["reasons"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(|r| r["reason"].as_str().map(str::to_string))
                .collect();
            let mut ours = reasons.clone();
            theirs.sort();
            ours.sort();
            if theirs != ours {
                ctx.fail(
                    ID,
                    Detail::new(
                        "registry",
                        format!(
                            "{}: the reasons are {theirs:?}, the fixture lists {ours:?}",
                            row.code
                        ),
                    ),
                );
            }
        }
    }
    if let (Some(theirs), Some(ours)) = (&ctx.known.warnings, &ctx.fixture.warnings) {
        let theirs: BTreeSet<&String> = theirs.iter().collect();
        let ours: BTreeSet<&String> = ours.iter().collect();
        if theirs != ours {
            ctx.fail(
                ID,
                Detail::new(
                    "registry",
                    format!("the warning registry is {theirs:?}, the fixture lists {ours:?}"),
                ),
            );
        }
    }
}

/// The `received` members of `envelope`'s error and of the items of its `details`, each as a finding: a refusal the framework
/// answers repeats no value the caller sent (ATIP-0006 1.1).
fn echoes(envelope: &Value) -> Vec<String> {
    let error = &envelope["error"];
    std::iter::once(error)
        .chain(error["details"].as_array().into_iter().flatten())
        .filter(|error| error.get("received").is_some())
        .map(|error| {
            format!(
                "{} carries received {}: a refusal of the framework repeats no value the caller sent",
                error["code"].as_str().unwrap_or_default(),
                error["received"]
            )
        })
        .collect()
}

/// `L0.no-echo`, for an answer to a probe the checker sent to break the input rules (an unknown key, a wrong type, a missing
/// argument): the framework answers it, so its refusal carries no `received` (ATIP-0006 1.1). An answer a tool gives from
/// its own handler is never judged here: a tool's own refusal may carry `received` for a value it knows holds no secret.
pub fn no_echo(ctx: &mut Ctx<'_>, answer: &Answer) {
    if !ctx.runs("L0.no-echo") || !answer.refused() {
        return;
    }
    let Some(envelope) = answer.envelope() else {
        return;
    };
    let found = echoes(envelope);
    if found.is_empty() {
        ctx.judged("L0.no-echo");
    }
    for problem in found {
        ctx.fail_at("L0.no-echo", answer, problem);
    }
}

/// `L0.refusal-effects`: a refusal changed nothing in the directory and `HOME`, nor the remote state the probe reports
/// (ATIP-0024 1.1, ATIP-0008 2). A request that gave an idempotency key may have reserved it and freed it again, which can
/// change the files the fixture's `keyStore` lists (ATIP-0043 1 step 8); a key refused as a conflict was not reserved.
fn refusal_effects(ctx: &mut Ctx<'_>, answer: &Answer) {
    let refused = answer.refused() || answer.signals_refusal();
    if !refused {
        return;
    }
    let destructive = answer
        .operation
        .as_deref()
        .is_some_and(|id| ctx.effect(id) == "destructive");
    let keyed = answer.code() != Some("IDEMPOTENCY_KEY_CONFLICT")
        && (reserves_key(&answer.arguments, destructive)
            || answer
                .batch
                .iter()
                .flatten()
                .filter_map(Value::as_object)
                .any(|element| reserves_key(element, destructive)));
    let store = &ctx.fixture.key_store;
    let changes: Vec<&str> = answer
        .changes
        .iter()
        .filter(|path| !(keyed && store.iter().any(|pattern| glob::matches(pattern, path))))
        .map(String::as_str)
        .collect();
    if !changes.is_empty() {
        ctx.fail_at(
            "L0.refusal-effects",
            answer,
            format!(
                "the refusal {} changed {}",
                answer.outcome_words(),
                changes.join(", ")
            ),
        );
    }
}

/// Whether a request with `arguments` reserves an idempotency key: it gives one and is neither a dry run nor the preview
/// of a `destructive` operation (ATIP-0043 1 step 7).
fn reserves_key(arguments: &Map<String, Value>, destructive: bool) -> bool {
    let set = |name: &str| arguments.get(name) == Some(&Value::Bool(true));
    arguments.contains_key("idempotencyKey") && !set("dryRun") && (!destructive || set("commit"))
}

/// `L1.constraints`, over every answer: a refusal that says a constraint is broken comes from an operation whose
/// document declares one (ATIP-0023 1.1).
fn undeclared_constraint(ctx: &mut Ctx<'_>, answer: &Answer) {
    if answer.reason() != Some("CONSTRAINT")
        || answer.code() != Some("INPUT_INVALID")
        || !answer.refused()
    {
        return;
    }
    let Some(id) = answer.meta()["operation"].as_str() else {
        return;
    };
    // the pairing of `commit` and `planDigest` comes with the two arguments (ATIP-0041 1.3), as does the refusal of a
    // commit that no shown plan covers (1.6)
    let of_a_plan = matches!(answer.field(), Some("/commit" | "/planDigest"));
    let undeclared = ctx.op(id).is_some_and(|op| {
        op["constraints"].as_array().is_none_or(Vec::is_empty)
            && !(of_a_plan && op["effect"] == "destructive")
    });
    if undeclared {
        ctx.fail_at(
            "L1.constraints",
            answer,
            format!("{id} refused with INPUT_INVALID, reason CONSTRAINT, and its document declares no constraints"),
        );
    }
}

/// `L0.step-secrets`: no step a caller can follow, an `error.hint` or a detail's `hint` that names an operation, one of
/// `meta.next`, or one of `meta.included[].next`, carries a secret in an argument (ATIP-0006 1.1). A reserved argument (ATIP-0019 4.1) holds none but
/// `id` and `parent`, which travel in a URL (ATIP-0037 5.1); nor does a value of a closed set. A finding names the argument, never its value, and not the request, which may have
/// been such a step.
fn step_secrets(ctx: &mut Ctx<'_>, answer: &Answer, seen: &mut BTreeSet<String>) {
    const ID: &str = "L0.step-secrets";
    let Some(envelope) = answer.envelope() else {
        return;
    };
    let error = &envelope["error"];
    let hints = std::iter::once(error)
        .chain(error["details"].as_array().into_iter().flatten())
        .map(|error| &error["hint"]);
    let included = envelope["meta"]["included"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|entry| &entry["next"]);
    for step in hints
        .chain(envelope["meta"]["next"].as_array().into_iter().flatten())
        .chain(included)
    {
        let (Some(operation), Some(arguments)) =
            (step["operation"].as_str(), step["arguments"].as_object())
        else {
            continue;
        };
        for (name, value) in arguments {
            if RESERVED_ARGUMENTS
                .iter()
                .any(|reserved| reserved.name == name && !matches!(reserved.name, "id" | "parent"))
                || !atip::holds_secret(name, value)
                || ctx.arguments(operation).iter().any(|argument| {
                    atip::catalog::name_of(argument) == name
                        && atip::catalog::value_type_of(argument) == "enum"
                })
            {
                continue;
            }
            let message =
                format!("a followable step of {operation} carries a secret in its argument {name}");
            if seen.insert(message.clone()) {
                ctx.fail(ID, Detail::new("step-secrets", message));
            }
        }
    }
}

/// Which check owns a line of `atip::check::envelope_problems`, by its rule id ([`atip::check::rule_of`]); `None` for
/// the lines an L0 check judges itself.
fn route(line: &str) -> Option<&'static str> {
    let rule = atip::check::rule_of(line);
    let family = rule.split('.').next().unwrap_or_default();
    match rule {
        // the checks that judge a route and the ids valid at it (`L0.unknown-operation`, `L0.bare`, `L1.collections`,
        // `L1.unknown-argument`) own the lines about where an answer stopped
        "error.expected-differs"
        | "error.expected-missing"
        | "error.expected-unknown"
        | "error.operation-required-or-not-found"
        | "meta.operation-differs-from-request" => return None,
        // the registry checks (`L0.registry`, `L0.error-class`) judge the codes, reasons and warnings themselves
        "error.code-unregistered"
        | "error.details-code-unregistered"
        | "error.details-reason-unregistered"
        | "error.reason-unregistered"
        | "error.refused-differs-from-registry"
        | "error.retryable-differs-from-registry"
        | "error.refusal-with-data"
        | "meta.warning-unregistered" => return None,
        // `included.on-2-0` and `included.limit` are MUST on 2.0 as well as 2.1, whereas `L1.included` is advisory on 2.0
        "included.on-2-0" | "included.limit" => return Some("L1.answers"),
        _ => {}
    }
    Some(match family {
        "batch" => "L2.batch",
        "hint" | "step" => "L1.steps",
        "included" => "L1.included",
        "fields" => "L1.fields",
        "data" => "L1.output-data",
        "preview" => "L2.destructive-preview",
        "page" | "query" => "L1.paging",
        "work" => "L2.work",
        _ => match rule {
            "error.hint" => "L1.steps",
            "error.batch-incomplete-without-data" => "L2.batch",
            "meta.work-on-refusal" => "L2.work",
            "meta.operation-absent"
            | "meta.operation-on-authentication"
            | "meta.operation-on-not-found"
            | "error.retry-after-not-retryable" => "L0.answers",
            "error.field-unresolved" | "error.field-frame" | "error.field-not-object" => {
                "L0.error-field"
            }
            _ if rule.starts_with("error.field-") => "L1.error-field",
            _ => "L1.answers",
        },
    })
}

/// The document rules of `atip::check::envelope_problems` over `answer` in the context of the catalog and its request,
/// each finding given to its owner (`L1.answers` for the rest). A stream is `L2.stream`'s. The lines that need only the
/// envelope and its request (`L0.answers`, `L0.error-field`) are judged without a catalog too.
fn rules(ctx: &mut Ctx<'_>, answer: &Answer) {
    if answer.is_stream() || !answer.json_mode() {
        return;
    }
    let Some(envelope) = answer.envelope() else {
        return;
    };
    if atip::check::contract_problem(Shape::Envelope, envelope).is_some() {
        return;
    }
    let request = answer.request();
    let lines = match ctx.catalog.as_ref() {
        Some(catalog) => atip::check::envelope_problems(catalog, envelope, request.as_ref()),
        None => atip::check::envelope_problems_without_catalog(
            ctx.binding.as_str(),
            envelope,
            request.as_ref(),
        ),
    };
    for line in lines {
        let Some(owner) = route(&line) else {
            continue;
        };
        // a finding of a check the run was not asked for stays with that check, which the report leaves out
        let owner = if ctx.runs(owner) || ctx.in_level(owner) {
            owner
        } else {
            "L1.answers"
        };
        ctx.fail_at(owner, answer, line);
    }
    if answer.succeeded() && answer.operation.as_deref().is_some_and(|id| id != "schema") {
        ctx.judged("L1.output-data");
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::{echoes, is_compact, reserves_key, route};

    #[test]
    fn a_request_reserves_a_key_when_it_gives_one_and_is_no_dry_run_or_preview() {
        let write = json!({"id": "a", "idempotencyKey": "k"});
        let dry = json!({"idempotencyKey": "k", "dryRun": true});
        let commit = json!({"idempotencyKey": "k", "commit": true});
        let plain = json!({"id": "a"});
        for (arguments, destructive, reserves) in [
            (&write, false, true),
            (&dry, false, false),
            (&plain, false, false),
            (&write, true, false),
            (&commit, true, true),
        ] {
            let arguments = arguments.as_object().expect("an object");
            assert_eq!(reserves_key(arguments, destructive), reserves);
        }
    }

    #[test]
    fn a_refusal_of_the_framework_is_judged_for_received_in_its_error_and_its_details() {
        let clean = json!({"error": {"code": "INPUT_INVALID", "message": "m", "details": [{"code": "INPUT_INVALID", "message": "m"}]}});
        assert!(echoes(&clean).is_empty());
        let echoing = json!({"error": {"code": "INPUT_INVALID", "received": "x", "details": [{"code": "INPUT_INVALID", "received": 1}]}});
        assert_eq!(echoes(&echoing).len(), 2);
        // the probes of the input rules are the only answers it judges: a tool's own refusal, such as ITEM_NOT_FOUND of the
        // fake tool with `received`, is no probe's answer and is never passed to it (tests/seeds.rs runs the conforming fake)
        let own = json!({"error": {"code": "ITEM_NOT_FOUND", "received": "7"}});
        assert_eq!(echoes(&own).len(), 1);
    }

    #[test]
    fn compactness_is_read_outside_strings() {
        assert!(is_compact(r#"{"a":"b c","d":[1,2]}"#));
        assert!(!is_compact(r#"{"a": 1}"#));
        assert!(is_compact(r#"{"a":"\" x"}"#));
    }

    #[test]
    fn every_rule_line_has_one_owner() {
        assert_eq!(
            route("step.operation-unknown: meta.next[0]: x is not an operation of the catalog"),
            Some("L1.steps")
        );
        assert_eq!(
            route("error.code-unregistered: error.code X is not in the registry"),
            None
        );
        assert_eq!(
            route("error.field-unresolved: error: field /x does not resolve in the input document"),
            Some("L0.error-field")
        );
        assert_eq!(
            route("error.field-missing-argument: error: field /x names no argument"),
            Some("L1.error-field")
        );
        assert_eq!(
            route("data.schema: data does not follow #/schemas/R: y"),
            Some("L1.output-data")
        );
        assert_eq!(
            route("preview.digest-missing: a preview answers data.planDigest"),
            Some("L2.destructive-preview")
        );
        assert_eq!(
            route("page.next-cursor-without-step: meta.page.nextCursor is present, but"),
            Some("L1.paging")
        );
        assert_eq!(
            route("work.monitor-without-work: every answer of a monitor carries meta.work"),
            Some("L2.work")
        );
        assert_eq!(
            route("batch.item-error: item 1: refused contradicts the condition"),
            Some("L2.batch")
        );
        assert_eq!(
            route("error.expected-differs: error.expected [] is not what is valid at items"),
            None
        );
        assert_eq!(
            route("meta.operation-absent: meta.operation is absent although an operation resolved"),
            Some("L0.answers")
        );
        assert_eq!(route("meta.tool: meta.tool a is not b"), Some("L1.answers"));
    }
}
