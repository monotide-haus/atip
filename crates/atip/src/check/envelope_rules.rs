//! One envelope (ATIP-0001 to ATIP-0003, ATIP-0008, ATIP-0021, ATIP-0028 to ATIP-0032, ATIP-0041 to ATIP-0045) or stream (ATIP-0045 1) in the context of its tool's catalog and, when known, of the request
//! it answers: the contract's shapes, `meta`, the error and its registry entry, steps and hints, `data` and its
//! projection, preview and commit, paging, accepted work, CLI batches.

use std::borrow::Cow;
use std::collections::BTreeSet;

use serde_json::{Map, Value, json};

use super::input::{MISSING, addable_arguments, input_problems, query_of};
use super::json::{has, list, omit, pointer_get, pointer_tokens, same, text, texts};
use super::projection::{Plan, key_path, present_in, projected_root, selection_plan};
use super::validator::{describe, named_rejection, user_validator};
use super::{Request, bad, rule_of};
use crate::catalog::{Catalog, cut_node, name_of, name_of_ref};
use crate::condition::{Condition, condition_of, is_refusal};
use crate::mcp;
use crate::schema::{Shape, def_problems, problems};
use crate::step::CONTROL_ARGUMENTS;

const SHAPE_ENVELOPE: &str = "shape.envelope";
const SHAPE_CATALOG: &str = "shape.catalog";
const SHAPE_STREAM: &str = "shape.stream-line";
const SHAPE_CLI_INPUT: &str = "shape.cli-input";
const SHAPE_BATCH: &str = "shape.batch-report";
const NAME_GRAMMAR: &str = "name.grammar";
const NAME_MEMBERS: [&str; 4] = ["operation", "collection", "parent", "monitor"];

const STEP_OPERATION: &str = "step.operation-unknown";
pub(crate) const HINT_OPERATION: &str = "hint.operation-unknown";
const HINT_MISSING_NAME: &str = "hint.missing-not-argument";
const HINT_BOTH: &str = "hint.argument-also-missing";
const HINT_UNFILLED: &str = "hint.required-unfilled";

const FIELD_UNRESOLVED: &str = "error.field-unresolved";
const FIELD_MISSING: &str = "error.field-missing-argument";
const FIELD_FRAME: &str = "error.field-frame";
const FIELD_WRONG_TOOL: &str = "error.field-wrong-tool";
const FIELD_NOT_OBJECT: &str = "error.field-not-object";
const FIELD_UNKNOWN_ARGUMENT: &str = "error.field-names-no-argument";

const META_TOOL: &str = "meta.tool";
const META_TOOL_VERSION: &str = "meta.tool-version";
const OPERATION_UNKNOWN: &str = "meta.operation-unknown";
const OPERATION_ABSENT: &str = "meta.operation-absent";
const NOT_FOUND_OPERATION: &str = "meta.operation-on-not-found";
const REQUIRED_OPERATION: &str = "meta.operation-on-required";
const AUTH_OPERATION: &str = "meta.operation-on-authentication";
const RESOLVED: &str = "meta.operation-differs-from-request";
const CODE_UNREGISTERED: &str = "error.code-unregistered";
const REFUSED_REGISTRY: &str = "error.refused-differs-from-registry";
const RETRYABLE_REGISTRY: &str = "error.retryable-differs-from-registry";
const REASON: &str = "error.reason-unregistered";
const REFUSAL_DATA: &str = "error.refusal-with-data";
const BATCH_DATA: &str = "error.batch-incomplete-without-data";
const EXPECTED_UNKNOWN: &str = "error.expected-unknown";
const EXPECTED_WRONG: &str = "error.expected-differs";
const REQUIRED_OR_NOT_FOUND: &str = "error.operation-required-or-not-found";
const EXPECTED_MISSING: &str = "error.expected-missing";
const REFUSAL_WORK: &str = "meta.work-on-refusal";
const DETAILS_CODE: &str = "error.details-code-unregistered";
const DETAILS_REASON: &str = "error.details-reason-unregistered";
const RETIRED: &str = "error.code-of-atip1";
const RETRY_AFTER: &str = "error.retry-after-not-retryable";
const WARNING: &str = "meta.warning-unregistered";

const DATA_OUTPUT: &str = "data.output-unknown";
const DATA_SCHEMA: &str = "data.schema";
const FIELDS_ORDER: &str = "fields.meta-order";
const FIELDS_NONE: &str = "fields.meta-without-declaration";
const FIELDS_META: &str = "fields.meta-differs";
const FIELDS_RELATION_ONLY: &str = "fields.meta-relation-only";
const FIELDS_LEAK: &str = "fields.record-holds-unselected";
const FIELDS_RELATION: &str = "fields.relation-unprojected";
const FIELDS_UNDECLARED: &str = "fields.meta-lists-undeclared";
const FIELDS_KEEP: &str = "fields.keep-missing-from-meta";
const FIELDS_ABSENT: &str = "fields.projection-without-meta";

const PREVIEW_COMMITTED: &str = "preview.committed-missing";
const PREVIEW_DIGEST: &str = "preview.digest-missing";
const PREVIEW_EFFECTS: &str = "preview.effects-missing";
const PREVIEW_NEXT: &str = "preview.commit-step-missing";
const PREVIEW_NEXT_WRONG: &str = "preview.commit-step-differs";
const PREVIEW_NEXT_ARGS: &str = "preview.commit-step-arguments";
const PREVIEW_COMMIT_IS_PREVIEW: &str = "preview.request-with-commit";
const PREVIEW_COMMITTED_WITHOUT: &str = "preview.committed-without-commit";
const PREVIEW_STALE: &str = "preview.stale-next-missing";
const PREVIEW_STALE_WRONG: &str = "preview.stale-next-not-preview";
const PREVIEW_STALE_ARGS: &str = "preview.stale-next-arguments";

const PAGE_CURSOR_STEP: &str = "page.cursor-step-without-next-cursor";
const PAGE_NEXT_MISSING: &str = "page.next-cursor-without-step";
const PAGE_NEXT_ARGUMENTS: &str = "page.step-arguments";
const PAGE_RETURNED: &str = "page.returned-differs";

const WORK_ACCEPTED: &str = "work.accepted-not-working";
const WORK_ACCEPTED_NEXT: &str = "work.accepted-next-not-monitor";
const WORK_ACCEPTED_ID: &str = "work.monitor-step-other-work";
const WORK_MONITOR_WORK: &str = "work.monitor-without-work";
const WORK_WAIT_DONE: &str = "work.wait-ends-done";
const WORK_FAILED_DONE: &str = "work.failed-answer-state-done";
const WORK_WORKING_CODE: &str = "work.working-not-timeout";
const WORK_TIMEOUT_STATE: &str = "work.timeout-state";
const WORK_TIMEOUT_NEXT: &str = "work.timeout-next-not-wait";
const WORK_ENDED_CODE: &str = "work.ended-not-failed-or-incomplete";
const WORK_NO_WAIT: &str = "work.monitor-without-wait-fails";
const WORK_STRAY: &str = "work.on-other-operation";
const WORK_STAMPS: &str = "work.timestamps-order";
const WORK_MONITOR_NEXT: &str = "work.monitor-next-missing";

const BATCH_INDEX: &str = "batch.index";
const BATCH_ORDER: &str = "batch.order";
const BATCH_TWO_FAILED: &str = "batch.two-failed";
const BATCH_COUNT: &str = "batch.count";
const BATCH_ITEM_ERROR: &str = "batch.item-error";
const BATCH_ITEM_DATA: &str = "batch.item-data";
const BATCH_INCOMPLETE: &str = "batch.incomplete-code";
const BATCH_NO_FAILURE: &str = "batch.success-with-failure";
const BATCH_SKIPPED: &str = "batch.skipped-without-failure";

pub(crate) const STREAM_START: &str = "stream.no-start";
const STREAM_END: &str = "stream.cut-off";
const STREAM_AFTER: &str = "stream.line-after-end";
const STREAM_TWICE: &str = "stream.start-or-end-twice";
const STREAM_OPERATION: &str = "stream.operation-unknown";
const STREAM_NO_OUTPUT: &str = "stream.operation-declares-no-stream";
const STREAM_AGREE: &str = "stream.start-end-differ";
const STREAM_OUTPUT: &str = "stream.output";
const STREAM_EVENT: &str = "stream.event-schema";
pub(crate) const STREAM_COMPACT: &str = "stream.not-compact";

/// The code names of atip/1 that atip/2 no longer has.
const RETIRED_CODES: [&str; 4] = [
    "USAGE",
    "UNKNOWN_COMMAND",
    "COMMAND_REQUIRED",
    "OPERATION_REUSED",
];
/// The framing reasons: the document as a whole failed.
pub(crate) const FRAMING_REASONS: [&str; 8] = [
    "SYNTAX",
    "NOT_JSON",
    "NOT_OBJECT",
    "BODY_TIMEOUT",
    "EMPTY",
    "UNREADABLE",
    "STDIN_TTY",
    "BATCH_UNSUPPORTED",
];

/// The deepest issue of a list of `"<pointer> <message>"` lines.
fn deepest(lines: &[String]) -> Option<(&str, &str)> {
    lines
        .iter()
        .map(|line| line.split_once(' ').unwrap_or((line.as_str(), "")))
        .max_by_key(|(at, _)| at.matches('/').count())
}

/// Why a contract schema rejects `value`, as a problem of the rule of that schema; an operation id that breaks the
/// grammar is `name.grammar`. `None` when the schema accepts it.
pub fn contract_problem(shape: Shape, value: &Value) -> Option<String> {
    let whole = problems(shape, value);
    if whole.is_empty() {
        return None;
    }
    let mut found = whole;
    let mut label = shape.stem().to_string();
    let mut prefix = "";
    match shape {
        Shape::Envelope => {
            if let Some(ok) = value["ok"].as_bool()
                && let Some(branch) =
                    def_problems(shape, if ok { "success" } else { "failure" }, value)
                        .filter(|lines| !lines.is_empty())
            {
                found = branch;
                label = "envelope".to_string();
            }
        }
        Shape::StreamLine => {
            if let Some(kind) = value["type"].as_str()
                && let Some(branch) =
                    def_problems(shape, kind, value).filter(|lines| !lines.is_empty())
            {
                found = branch;
            }
        }
        Shape::Catalog => {
            if let Some(kind) = value["data"]["kind"].as_str()
                && let Some(branch) =
                    def_problems(shape, kind, &value["data"]).filter(|lines| !lines.is_empty())
            {
                found = branch;
                prefix = "/data ";
            }
        }
        _ => {}
    }
    let (at, message) = deepest(&found).unwrap_or_default();
    let last = at.rsplit('/').next().unwrap_or_default();
    let grammar = NAME_MEMBERS.contains(&last)
        && (message.contains("does not match") || message.contains("is not a \""));
    let rule = if grammar {
        NAME_GRAMMAR
    } else {
        match shape {
            Shape::Envelope => SHAPE_ENVELOPE,
            Shape::Catalog => SHAPE_CATALOG,
            Shape::StreamLine => SHAPE_STREAM,
            Shape::CliInput => SHAPE_CLI_INPUT,
            Shape::BatchReport => SHAPE_BATCH,
            _ => "shape.other",
        }
    };
    Some(bad(
        rule,
        format!("{label}: {prefix}{}", describe(found).unwrap_or_default()),
    ))
}

/// The text of a problem after its rule id.
pub(crate) fn rest_of(problem: &str) -> &str {
    problem.split_once(": ").map_or(problem, |(_, rest)| rest)
}

/// A step `{operation, arguments}` of `meta.next` (ATIP-0021 1.1): its operation is in the catalog and its arguments are a
/// complete input document of it.
pub(crate) fn step_problems(catalog: &Catalog, step: &Value, at: &str) -> Vec<String> {
    let id = text(&step["operation"]);
    let Some(operation) = catalog.operations.get(id.as_ref()) else {
        return vec![bad(
            STEP_OPERATION,
            format!("{at}: {id} is not an operation of the catalog"),
        )];
    };
    let empty = json!({});
    let arguments = if step["arguments"].is_object() {
        &step["arguments"]
    } else {
        &empty
    };
    // a preview whose plan no note keeps names its digest even where the catalog leaves the argument out (ATIP-0041 1.7)
    let unlisted = catalog.binding() == "mcp"
        && operation["planMemory"].is_object()
        && arguments["commit"] == true
        && has(arguments, "planDigest")
        && !catalog
            .full_arguments(operation)
            .iter()
            .any(|argument| name_of(argument) == "planDigest");
    let arguments = if unlisted {
        Cow::Owned(omit(arguments, &["planDigest"]))
    } else {
        Cow::Borrowed(arguments)
    };
    input_problems(catalog, operation, &arguments, &[])
        .into_iter()
        .map(|why| {
            bad(
                rule_of(&why),
                format!(
                    "{at}: the arguments do not validate against {id}: {}",
                    rest_of(&why)
                ),
            )
        })
        .collect()
}

/// A hint (ATIP-0021 2.1): its operation is in the catalog, `missing` names declared arguments the hint does not give, and
/// the rest is a complete input document once `missing` is supplied.
pub(crate) fn hint_problems(catalog: &Catalog, hint: &Value, at: &str) -> Vec<String> {
    if !has(hint, "operation") {
        return Vec::new();
    }
    let id = text(&hint["operation"]);
    let Some(operation) = catalog.operations.get(id.as_ref()) else {
        return vec![bad(
            HINT_OPERATION,
            format!("{at}: the hint's operation {id} is not in the catalog"),
        )];
    };
    let mut out = Vec::new();
    let empty = json!({});
    let arguments = if hint["arguments"].is_object() {
        &hint["arguments"]
    } else {
        &empty
    };
    let missing = texts(&hint["missing"]);
    let full = catalog.full_arguments(operation);
    let names: Vec<String> = full
        .iter()
        .map(|argument| text(&argument["name"]).into_owned())
        .collect();
    for name in &missing {
        if !names.contains(name) {
            out.push(bad(
                HINT_MISSING_NAME,
                format!("{at}: missing names {name}, which is no argument of {id}"),
            ));
        }
        if has(arguments, name) {
            out.push(bad(
                HINT_BOTH,
                format!("{at}: {name} is both given and missing"),
            ));
        }
    }
    for why in input_problems(catalog, operation, arguments, &missing) {
        let rule = if rule_of(&why) == MISSING {
            HINT_UNFILLED
        } else {
            rule_of(&why)
        };
        out.push(bad(rule, format!("{at}: the hint's arguments do not validate against {id} once missing is supplied: {}", rest_of(&why))));
    }
    for argument in &full {
        let name = text(&argument["name"]);
        if argument["required"] == true
            && !has(arguments, &name)
            && !missing.iter().any(|held| *held == name)
        {
            out.push(bad(
                HINT_UNFILLED,
                format!("{at}: required {name} is neither given nor in missing"),
            ));
        }
    }
    out
}

/// The RFC 6901 pointer of an error resolves in the request's input document.
fn field_problems(
    catalog: &Catalog,
    error: &Value,
    operation_id: Option<&str>,
    request: Option<&Request>,
    at: &str,
) -> Vec<String> {
    let not_object = || {
        if error["field"] == "/arguments" {
            Vec::new()
        } else {
            vec![bad(
                FIELD_NOT_OBJECT,
                format!(
                    "{at}: NOT_OBJECT on an MCP tool call names the arguments member: field \"/arguments\""
                ),
            )]
        }
    };
    if error["reason"] == "NOT_OBJECT" && catalog.binding() == "mcp" && operation_id.is_some() {
        return not_object();
    }
    let Some(field) = error["field"].as_str() else {
        return Vec::new();
    };
    if error["reason"] == "WRONG_TOOL" {
        return if field == "/operation" {
            Vec::new()
        } else {
            vec![bad(
                FIELD_WRONG_TOOL,
                format!(
                    "{at}: WRONG_TOOL names the operation member of the tool arguments: field \"/operation\""
                ),
            )]
        };
    }
    let operation = operation_id.and_then(|id| catalog.operations.get(id));
    let arguments = operation.map_or_else(Default::default, |operation| {
        catalog.full_arguments(operation)
    });
    let names: Vec<String> = arguments
        .iter()
        .map(|argument| text(&argument["name"]).into_owned())
        .collect();
    let tokens = pointer_tokens(field);
    let reason = text(&error["reason"]);
    let frame = FRAMING_REASONS.contains(&reason.as_ref());
    // A batch element that is not an object is named by its index, the first such element of the request's batch.
    if reason == "NOT_OBJECT"
        && let Some(first) = request
            .and_then(|request| request.batch.as_deref())
            .and_then(|items| items.iter().position(|item| !item.is_object()))
    {
        let named = format!("/{first}");
        return if field == named {
            Vec::new()
        } else {
            vec![bad(
                FIELD_FRAME,
                format!(
                    "{at}: a batch element that is not an object is named by its index (\"{named}\"), not by field {field:?}"
                ),
            )]
        };
    }
    if field.is_empty() {
        return Vec::new();
    }
    let reserved_syntax = reason == "SYNTAX"
        && tokens.len() == 1
        && (CONTROL_ARGUMENTS.contains(&tokens[0].as_str()) || tokens[0] == "idempotencyKey");
    if frame && !reserved_syntax {
        return vec![bad(
            FIELD_FRAME,
            format!("{at}: a framing failure names the document as a whole (\"\")"),
        )];
    }
    if frame || error["code"] == "OPERATION_NOT_FOUND" {
        return Vec::new();
    }
    if let Some(request) = request {
        let document: Value = match &request.batch {
            Some(batch) => Value::Array(batch.clone()),
            None => Value::Object(request.arguments.clone()),
        };
        let inner: &[String] = if request.batch.is_some() {
            tokens.get(1..).unwrap_or_default()
        } else {
            &tokens
        };
        let base: Value = match &request.batch {
            Some(batch) => tokens
                .first()
                .and_then(|index| index.parse::<usize>().ok())
                .and_then(|index| batch.get(index))
                .cloned()
                .unwrap_or_else(|| json!({})),
            None => Value::Object(request.arguments.clone()),
        };
        if reason == "MISSING_ARGUMENT" {
            if inner.len() != 1 || !names.contains(&inner[0]) || has(&base, &inner[0]) {
                return vec![bad(
                    FIELD_MISSING,
                    format!("{at}: field {field} must name a declared argument the document lacks"),
                )];
            }
            return Vec::new();
        }
        if pointer_get(&document, field).is_none() {
            let addable = inner.len() == 1
                && names.contains(&inner[0])
                && operation.is_some_and(|operation| {
                    addable_arguments(operation, &arguments, &base, error).contains(&inner[0])
                });
            let schema_pointer = operation
                .is_some_and(|operation| operation["operation"] == "schema")
                && inner.len() == 1
                && matches!(
                    field,
                    "/operation" | "/collection" | "/error" | "/warning" | "/schemas"
                );
            if !(addable || schema_pointer) {
                return vec![bad(
                    FIELD_UNRESOLVED,
                    format!("{at}: field {field} does not resolve in the input document"),
                )];
            }
        }
        return Vec::new();
    }
    if reason == "UNKNOWN_ARGUMENT" {
        return Vec::new();
    }
    if let Some(first) = tokens.first()
        && !names.is_empty()
        && !names.contains(first)
    {
        return vec![bad(
            FIELD_UNKNOWN_ARGUMENT,
            format!(
                "{at}: field {field} names {first}, which is no argument of {}",
                operation_id.unwrap_or("undefined")
            ),
        )];
    }
    Vec::new()
}

/// The registry entry of `code`.
pub(crate) fn code_entry<'c>(catalog: &'c Catalog, code: &str) -> Option<&'c Value> {
    catalog.errors.iter().find(|entry| entry["code"] == code)
}

/// The names `error.expected` may hold.
fn known_names(catalog: &Catalog) -> BTreeSet<String> {
    let mut known: BTreeSet<String> = catalog.operations.keys().cloned().collect();
    known.extend(catalog.collections.keys().cloned());
    if catalog.binding() == "mcp" {
        known.extend(
            mcp::TOOLS
                .iter()
                .map(|effect| mcp::tool_name(*effect).to_string()),
        );
    }
    known
}

/// `expected_at` as JSON.
fn expected_value(catalog: &Catalog, named: Option<&str>) -> Value {
    Value::Array(
        catalog
            .expected_at(named)
            .into_iter()
            .map(Value::from)
            .collect(),
    )
}

/// All the rules over one envelope in the context of its tool's catalog, and of the request it answers when that is
/// known: one line per problem, empty when the envelope is right.
#[expect(
    clippy::too_many_lines,
    reason = "one pass over the rules of ATIP-0001, ATIP-0002 and ATIP-0021 in the order check.ts reports them"
)]
pub fn envelope_problems(
    catalog: &Catalog,
    envelope: &Value,
    request: Option<&Request>,
) -> Vec<String> {
    if let Some(problem) = contract_problem(Shape::Envelope, envelope) {
        return vec![problem];
    }
    let meta = &envelope["meta"];
    let mut out = Vec::new();
    let error = envelope["error"].as_object().map(|_| &envelope["error"]);
    if let Some(error) = error {
        let code = text(&error["code"]);
        if RETIRED_CODES.contains(&code.as_ref()) {
            return vec![bad(
                RETIRED,
                format!(
                    "error.code {code} is a code name of atip/1 and no atip/2 code (ATIP-0002 4)"
                ),
            )];
        }
    }
    let operation_id = meta["operation"].as_str();
    let operation = operation_id.and_then(|id| catalog.operations.get(id));
    // A next-page step is the request's arguments plus the cursor (ATIP-0028 1.1).
    let inferred: Option<Request> = if request.is_none() {
        list(&meta["next"])
            .iter()
            .find(|step| {
                step["operation"].as_str() == operation_id
                    && step["arguments"]
                        .as_object()
                        .is_some_and(|arguments| arguments.contains_key("cursor"))
            })
            .map(|step| Request {
                operation: operation_id.map(str::to_string),
                attempted: operation_id.map(str::to_string),
                arguments: omit(&step["arguments"], &["cursor"])
                    .as_object()
                    .cloned()
                    .unwrap_or_default(),
                batch: None,
            })
    } else {
        None
    };
    let request = request.or(inferred.as_ref());
    if meta["tool"] != catalog.tool.as_str() {
        out.push(bad(
            META_TOOL,
            format!("meta.tool {} is not {}", text(&meta["tool"]), catalog.tool),
        ));
    }
    if meta["toolVersion"] != catalog.tool_version.as_str() {
        out.push(bad(
            META_TOOL_VERSION,
            format!(
                "meta.toolVersion {} is not {}",
                text(&meta["toolVersion"]),
                catalog.tool_version
            ),
        ));
    }
    let code_is = |code: &str| error.is_some_and(|error| error["code"] == code);
    if let Some(id) = operation_id
        && operation.is_none()
        && !(code_is("OPERATION_REQUIRED") && catalog.collections.contains_key(id))
    {
        out.push(bad(
            OPERATION_UNKNOWN,
            format!("meta.operation {id} is not an operation of the catalog"),
        ));
    }
    let unresolved = [
        "OPERATION_NOT_FOUND",
        "OPERATION_REQUIRED",
        "AUTHENTICATION_REQUIRED",
        "INPUT_TOO_LARGE",
        "INTERNAL",
        "INPUT_INVALID",
    ];
    if operation_id.is_none() && !unresolved.iter().any(|code| code_is(code)) {
        out.push(bad(
            OPERATION_ABSENT,
            "meta.operation is absent although an operation resolved",
        ));
    }
    if let Some(id) = operation_id
        && id != "schema"
        && code_is("OPERATION_NOT_FOUND")
    {
        out.push(bad(
            NOT_FOUND_OPERATION,
            format!("OPERATION_NOT_FOUND names no operation, yet meta.operation is {id}"),
        ));
    }
    if operation.is_some() && code_is("OPERATION_REQUIRED") {
        out.push(bad(REQUIRED_OPERATION, format!("OPERATION_REQUIRED names a collection or nothing, yet meta.operation is the operation {}", operation_id.unwrap_or_default())));
    }
    if code_is("AUTHENTICATION_REQUIRED")
        && let Some(id) = operation_id
    {
        out.push(bad(AUTH_OPERATION, format!("AUTHENTICATION_REQUIRED tells a caller without a credential nothing about the route, yet meta.operation is {id} (ATIP-0001 1.5)")));
    }
    if let (true, Some(error)) = (code_is("OPERATION_REQUIRED"), error) {
        let named: Option<String> = request
            .and_then(|request| request.attempted.clone())
            .or_else(|| {
                catalog
                    .collections
                    .keys()
                    .map(String::as_str)
                    .chain([""])
                    .find(|name| {
                        same(
                            &expected_value(catalog, (!name.is_empty()).then_some(*name)),
                            &error["expected"],
                        )
                    })
                    .map(str::to_string)
            });
        if let Some(named) = named {
            let want = catalog
                .collections
                .contains_key(&named)
                .then_some(named.as_str());
            if operation_id != want {
                out.push(bad(
                    REQUIRED_OPERATION,
                    match want {
                        None => format!("OPERATION_REQUIRED at the root names no collection, yet meta.operation is {} (ATIP-0001 1.5)", operation_id.unwrap_or("undefined")),
                        Some(want) => format!("OPERATION_REQUIRED names the collection {want}, so meta.operation is {want}, not {} (ATIP-0001 1.5)", operation_id.unwrap_or("undefined")),
                    },
                ));
            }
        }
    }
    if let (Some(resolved), Some(id)) = (
        request.and_then(|request| request.operation.as_deref()),
        operation_id,
    ) && catalog.operations.contains_key(resolved)
        && id != resolved
    {
        out.push(bad(
            RESOLVED,
            format!(
                "meta.operation is {id}, but the request resolved to {resolved} (ATIP-0001 1.5)"
            ),
        ));
    }
    for (index, step) in list(&meta["next"]).iter().enumerate() {
        out.extend(step_problems(catalog, step, &format!("meta.next[{index}]")));
    }

    if let Some(error) = error {
        let code = text(&error["code"]).into_owned();
        match code_entry(catalog, &code) {
            None => out.push(bad(
                CODE_UNREGISTERED,
                format!("error.code {code} is not in the registry"),
            )),
            Some(entry) => {
                if entry["refused"] != error["refused"] {
                    out.push(bad(
                        REFUSED_REGISTRY,
                        format!(
                            "error.refused {} differs from the registry's {} for {code}",
                            text(&error["refused"]),
                            text(&entry["refused"])
                        ),
                    ));
                }
                if entry["retryable"] != error["retryable"] {
                    out.push(bad(
                        RETRYABLE_REGISTRY,
                        format!(
                            "error.retryable {} differs from the registry's {} for {code}",
                            text(&error["retryable"]),
                            text(&entry["retryable"])
                        ),
                    ));
                }
                if has(error, "reason")
                    && !list(&entry["reasons"])
                        .iter()
                        .any(|reason| reason["reason"] == error["reason"])
                {
                    out.push(bad(
                        REASON,
                        format!(
                            "error.reason {} is not registered under {code}",
                            text(&error["reason"])
                        ),
                    ));
                }
            }
        }
        if has(error, "retryAfter") && error["retryable"] != true {
            out.push(bad(
                RETRY_AFTER,
                "error.retryAfter only when retryable is true (ATIP-0002 1.1)",
            ));
        }
        if error["refused"] == true && has(envelope, "data") {
            out.push(bad(REFUSAL_DATA, "a refusal carries no data"));
        }
        if code == "BATCH_INCOMPLETE" && !envelope["data"]["items"].is_array() {
            out.push(bad(
                BATCH_DATA,
                "BATCH_INCOMPLETE carries the batch report in data",
            ));
        }
        if code == "OPERATION_NOT_FOUND" || code == "OPERATION_REQUIRED" {
            if let Some(attempted) = request.and_then(|request| request.attempted.as_deref()) {
                let schema_lookup = request.and_then(|request| request.operation.as_deref())
                    == Some("schema")
                    && code == "OPERATION_NOT_FOUND";
                if attempted != "~" && !schema_lookup {
                    let names = catalog.collections.contains_key(attempted);
                    if code == "OPERATION_NOT_FOUND" && names && catalog.binding() != "http" {
                        out.push(bad(REQUIRED_OR_NOT_FOUND, format!("{attempted} is a collection: naming it without a verb is OPERATION_REQUIRED, not OPERATION_NOT_FOUND (ATIP-0018 1.2)")));
                    }
                    if code == "OPERATION_REQUIRED" && !attempted.is_empty() && !names {
                        out.push(bad(REQUIRED_OR_NOT_FOUND, format!("{attempted} is no collection: OPERATION_REQUIRED names a collection or nothing, an unknown name is OPERATION_NOT_FOUND (ATIP-0018 1.2)")));
                    }
                }
            }
            let known = known_names(catalog);
            for expected in list(&error["expected"]) {
                if !known.contains(text(expected).as_ref()) {
                    out.push(bad(
                        EXPECTED_UNKNOWN,
                        format!(
                            "error.expected lists {}, which the catalog does not have",
                            text(expected)
                        ),
                    ));
                }
            }
            if code == "OPERATION_REQUIRED" && !has(error, "expected") {
                out.push(bad(EXPECTED_MISSING, "OPERATION_REQUIRED carries expected"));
            }
            let named: Option<String> = request.and_then(|request| {
                if request.operation.as_deref() == Some("schema") && code == "OPERATION_NOT_FOUND" {
                    request
                        .arguments
                        .get("operation")
                        .and_then(Value::as_str)
                        .or_else(|| request.arguments.get("collection").and_then(Value::as_str))
                        .map(str::to_string)
                } else {
                    request.attempted.clone()
                }
            });
            let all_tools = catalog.binding() == "mcp"
                && mcp::TOOLS.iter().all(|effect| {
                    list(&error["expected"])
                        .iter()
                        .any(|name| *name == mcp::tool_name(*effect))
                });
            if let (Some(named), true) = (&named, has(error, "expected"))
                && !all_tools
            {
                let want = expected_value(catalog, Some(named));
                if !same(&error["expected"], &want) {
                    out.push(bad(
                        EXPECTED_WRONG,
                        format!(
                            "error.expected {} is not what is valid at {}: {want} (ATIP-0018 1.2)",
                            error["expected"],
                            json!(named)
                        ),
                    ));
                }
            }
            if named.is_none()
                && has(error, "expected")
                && catalog.binding() != "mcp"
                && list(&error["expected"])
                    .iter()
                    .all(|name| known.contains(text(name).as_ref()))
                && !std::iter::once(None)
                    .chain(catalog.collections.keys().map(|name| Some(name.as_str())))
                    .any(|at| same(&error["expected"], &expected_value(catalog, at)))
            {
                out.push(bad(
                    EXPECTED_WRONG,
                    format!(
                        "error.expected {} is valid at no point of the catalog: the root operation ids then the collection names, or the operation ids of one collection, in tree order (ATIP-0018 1.2)",
                        error["expected"]
                    ),
                ));
            }
        }
        if error["refused"] == true && has(meta, "work") {
            out.push(bad(REFUSAL_WORK, "a refusal carries no meta.work"));
        }
        for (index, detail) in list(&error["details"]).iter().enumerate() {
            if !detail.is_object() {
                continue;
            }
            match code_entry(catalog, &text(&detail["code"])) {
                None => out.push(bad(
                    DETAILS_CODE,
                    format!(
                        "error.details[{index}].code {} is not in the registry",
                        text(&detail["code"])
                    ),
                )),
                Some(entry) => {
                    if has(detail, "reason")
                        && !list(&entry["reasons"])
                            .iter()
                            .any(|reason| reason["reason"] == detail["reason"])
                    {
                        out.push(bad(
                            DETAILS_REASON,
                            format!(
                                "error.details[{index}].reason {} is not registered under {}",
                                text(&detail["reason"]),
                                text(&detail["code"])
                            ),
                        ));
                    }
                }
            }
            if detail["hint"].is_object() {
                out.extend(hint_problems(
                    catalog,
                    &detail["hint"],
                    &format!("error.details[{index}].hint"),
                ));
            }
            out.extend(field_problems(
                catalog,
                detail,
                operation_id,
                request,
                &format!("error.details[{index}]"),
            ));
        }
        // A WRONG_TOOL hint reroutes arguments the tool never read: only its operation is judged (ATIP-0021 2.1, ATIP-0040 1.4 and 1.5).
        if error["hint"].is_object() && error["reason"] == "WRONG_TOOL" {
            if has(&error["hint"], "operation")
                && !catalog
                    .operations
                    .contains_key(text(&error["hint"]["operation"]).as_ref())
            {
                out.push(bad(
                    HINT_OPERATION,
                    format!(
                        "error.hint: the hint's operation {} is not in the catalog",
                        text(&error["hint"]["operation"])
                    ),
                ));
            }
        } else if error["hint"].is_object() {
            out.extend(hint_problems(catalog, &error["hint"], "error.hint"));
        }
        out.extend(field_problems(
            catalog,
            error,
            operation_id,
            request,
            "error",
        ));
    }

    for warning in list(&meta["warnings"]) {
        if warning.is_object()
            && !catalog
                .warnings
                .iter()
                .any(|entry| entry["code"] == warning["code"])
        {
            out.push(bad(
                WARNING,
                format!(
                    "warning {} is not in the warning registry",
                    text(&warning["code"])
                ),
            ));
        }
    }

    if let Some(operation) = operation {
        out.extend(preview_problems(
            catalog.binding(),
            operation,
            envelope,
            request,
        ));
        out.extend(page_problems(envelope, request));
        out.extend(work_problems(catalog, operation, envelope, request));
        out.extend(data_problems(catalog, operation, envelope, request));
    }
    out
}

/// The rules of [`envelope_problems`] that need no catalog, by their ids: what `atip-check` judges of a tool that serves no tree
/// (`L0.answers`: no `meta.operation` where an operation resolved, none on `AUTHENTICATION_REQUIRED` or `OPERATION_NOT_FOUND`,
/// `retryAfter` only on a retryable error; `L0.error-field`: `field` resolves in the request, and a framing failure names the
/// document as a whole, a batch element that is not an object by its index).
const WITHOUT_CATALOG: [&str; 7] = [
    OPERATION_ABSENT,
    NOT_FOUND_OPERATION,
    AUTH_OPERATION,
    RETRY_AFTER,
    FIELD_UNRESOLVED,
    FIELD_FRAME,
    FIELD_NOT_OBJECT,
];

/// The rules of [`envelope_problems`] that need no catalog, over `envelope` of a tool served over `binding` (`cli`, `http` or
/// `mcp`), and of the request it answers when that is known. Without the declared arguments only what the request alone
/// proves is judged: a pointer the request lacks is not (it may name an argument to add, or a value from the environment).
#[must_use]
pub fn envelope_problems_without_catalog(
    binding: &str,
    envelope: &Value,
    request: Option<&Request>,
) -> Vec<String> {
    let mut catalog = Catalog::new("", "");
    catalog.insert(json!({"kind": "tree", "binding": binding}));
    // The request is what the checker sent. A pointer it lacks may name an argument the caller can add to satisfy a
    // constraint (ATIP-0023 1.1), one the tool filled from its environment or a default (ATIP-0034 3.2), or one of the
    // tool's own: none of that is known without the declared arguments, so such a pointer is not judged.
    let code = text(&envelope["error"]["code"]);
    let may_add = matches!(
        text(&envelope["error"]["reason"]).as_ref(),
        "CONSTRAINT" | "INVALID_VALUE" | "MISSING_ARGUMENT" | "UNKNOWN_ARGUMENT"
    ) || crate::condition::core_code(&code).is_none();
    envelope_problems(&catalog, envelope, request)
        .into_iter()
        .filter(|line| {
            let rule = rule_of(line);
            WITHOUT_CATALOG.contains(&rule) && !(rule == FIELD_UNRESOLVED && may_add)
        })
        .collect()
}

/// The output `data` follows: the one `meta.output` names, or the operation's only one.
fn output_of<'o>(operation: &'o Value, meta: &Value) -> Option<&'o Value> {
    let outputs: Vec<&Value> = list(&operation["outputs"])
        .iter()
        .filter(|output| output.is_object() && output["batch"] != true)
        .collect();
    match meta["output"].as_str() {
        Some(name) => outputs
            .into_iter()
            .find(|output| name_of_ref(&text(&output["schemaRef"])) == name),
        None if outputs.len() == 1 => outputs.into_iter().next(),
        None => None,
    }
}

/// The paths `meta.fields` may hold: selectable or kept in the output and the target of each relation.
fn declared_field_paths(catalog: &Catalog, operation: &Value, output: &Value) -> BTreeSet<String> {
    let mut set: BTreeSet<String> = texts(&output["fields"]["paths"])
        .into_iter()
        .chain(texts(&output["fields"]["keep"]))
        .collect();
    if let Some(query) = query_of(catalog, operation) {
        for relation in list(&query["relations"]) {
            let name = text(&relation["name"]).into_owned();
            let member = if relation["many"] == true {
                format!("{name}[]")
            } else {
                name.clone()
            };
            set.insert(name);
            if let Some((paths, keep)) = relation["collection"]
                .as_str()
                .and_then(|collection| catalog.target_fields(collection))
            {
                for path in paths.iter().chain(&keep) {
                    set.insert(format!("{member}.{path}"));
                }
            }
        }
    }
    set
}

fn data_problems(
    catalog: &Catalog,
    operation: &Value,
    envelope: &Value,
    request: Option<&Request>,
) -> Vec<String> {
    let meta = &envelope["meta"];
    let mut out = Vec::new();
    if envelope["ok"] == true && operation["operation"] == "schema" {
        return out;
    }
    let data = &envelope["data"];
    let is_batch = data["items"].is_array()
        && list(&operation["outputs"])
            .iter()
            .any(|output| output["batch"] == true);
    if is_batch {
        return batch_problems(catalog, operation, envelope, request);
    }
    if envelope["ok"] == false && !has(envelope, "data") {
        return out;
    }
    let Some(output) = output_of(operation, meta) else {
        if list(&operation["outputs"])
            .iter()
            .filter(|output| output.is_object() && output["batch"] != true)
            .count()
            > 1
        {
            out.push(bad(
                DATA_OUTPUT,
                "meta.output names none of the operation's outputs (more than one is declared)",
            ));
        } else if has(meta, "output") {
            out.push(bad(
                DATA_OUTPUT,
                format!(
                    "meta.output {} names none of the operation's outputs",
                    text(&meta["output"])
                ),
            ));
        }
        return out;
    };
    let empty = Map::new();
    let schemas = catalog
        .schemas
        .get(text(&meta["operation"]).as_ref())
        .and_then(|answer| answer["schemas"].as_object())
        .unwrap_or(&empty);
    let fields = output["fields"].as_object();
    let mut plan: Option<Plan> = None;
    if let Some(fields) = fields {
        let arguments = match request {
            Some(request) => Value::Object(request.arguments.clone()),
            None => infer_arguments(catalog, operation, fields, meta),
        };
        plan = Some(selection_plan(catalog, operation, output, &arguments));
        if request.is_none()
            && meta["fields"].is_array()
            && plan.as_ref().is_some_and(|plan| plan.meta.is_none())
        {
            plan = None;
        }
    }
    let planned = plan.as_ref().filter(|plan| plan.meta.is_some());
    let root = match planned {
        Some(planned) => projected_root(schemas, output, planned),
        None => json!({"$ref": text(&output["schemaRef"])}),
    };
    if let Some((at, text_of)) = rooted_rejection(schemas, &root, data) {
        let bare: Vec<&str> = planned.map_or_else(Default::default, |planned| {
            planned
                .relations
                .iter()
                .filter(|relation| relation.kept.is_none())
                .map(|relation| relation.name.as_str())
                .collect()
        });
        let unprojected = bare.iter().any(|name| {
            let token = format!("/{name}");
            at.match_indices(&token).any(|(start, _)| {
                let after = &at[start + token.len()..];
                after.is_empty() || after.starts_with('/')
            })
        });
        let rule = if unprojected {
            FIELDS_RELATION
        } else {
            DATA_SCHEMA
        };
        let tolerated = envelope["ok"] == false && envelope["error"]["refused"] == false;
        if envelope["ok"] == true || !tolerated {
            out.push(bad(
                rule,
                format!(
                    "data does not follow {}{}: {text_of}",
                    text(&output["schemaRef"]),
                    if planned.is_some() {
                        " as projected"
                    } else {
                        ""
                    }
                ),
            ));
        }
    }
    if let Some(listed) = meta["fields"].as_array() {
        match (fields, &plan) {
            (None, _) => out.push(bad(
                FIELDS_NONE,
                "meta.fields on an operation whose output declares no fields",
            )),
            (Some(_), plan) => {
                let listed: Vec<String> =
                    listed.iter().map(|path| text(path).into_owned()).collect();
                out.extend(projection_problems(
                    catalog,
                    operation,
                    output,
                    plan.as_ref(),
                    data,
                    &listed,
                    request.is_some(),
                ));
            }
        }
    } else if plan.as_ref().is_some_and(|plan| plan.meta.is_some()) && request.is_some() {
        out.push(bad(
            FIELDS_ABSENT,
            "a projection ran, so meta.fields lists the kept paths (ATIP-0030 1.1)",
        ));
    }
    out
}

/// Why `root` (a schema whose `#/schemas/X` references resolve in `schemas`) rejects `value`: the deepest issue's pointer
/// and the text. `None` when it accepts it.
fn rooted_rejection(
    schemas: &Map<String, Value>,
    root: &Value,
    value: &Value,
) -> Option<(String, String)> {
    let mut with_root = schemas.clone();
    let name = "__Root";
    with_root.insert(name.to_string(), root.clone());
    match user_validator(&with_root, name) {
        Ok(validator) => {
            let lines: Vec<String> = validator
                .iter_errors(value)
                .map(|error| {
                    let at = error.instance_path().to_string();
                    format!("{} {error}", if at.is_empty() { "/" } else { &at })
                })
                .collect();
            let at = deepest(&lines).map(|(at, _)| at.to_string())?;
            Some((at, describe(lines).unwrap_or_default()))
        }
        Err(error) => Some((String::new(), error)),
    }
}

/// The input arguments a projected answer implies when the request is unknown: `fields` from the paths outside the
/// relations, `include` from the relation paths.
fn infer_arguments(
    catalog: &Catalog,
    operation: &Value,
    fields: &Map<String, Value>,
    meta: &Value,
) -> Value {
    let listed = texts(&meta["fields"]);
    let mut out = Map::new();
    let relations: Vec<&Value> = query_of(catalog, operation)
        .map_or_else(Default::default, |query| {
            list(&query["relations"]).iter().collect()
        });
    let names: Vec<String> = relations
        .iter()
        .map(|relation| text(&relation["name"]).into_owned())
        .collect();
    let under = |path: &str| -> Option<&String> {
        names.iter().find(|name| {
            path == name.as_str()
                || path.starts_with(&format!("{name}["))
                || path.starts_with(&format!("{name}."))
        })
    };
    let keep = texts(fields.get("keep").unwrap_or(&Value::Null));
    let top: Vec<&String> = listed.iter().filter(|path| under(path).is_none()).collect();
    if !top.is_empty() {
        out.insert(
            "fields".into(),
            json!(
                top.into_iter()
                    .filter(|path| !keep.contains(path))
                    .collect::<Vec<_>>()
            ),
        );
    }
    let mut include = Map::new();
    for (name, relation) in names.iter().zip(&relations) {
        let mine: Vec<&String> = listed
            .iter()
            .filter(|path| under(path) == Some(name))
            .collect();
        if mine.is_empty() {
            continue;
        }
        let target_keep = relation["collection"]
            .as_str()
            .and_then(|collection| catalog.target_fields(collection))
            .map_or_else(Default::default, |(_, keep)| keep);
        let selected: Vec<String> = mine
            .iter()
            .filter(|path| **path != name)
            .map(|path| {
                let rest = &path[name.len()..];
                let rest = rest.strip_prefix("[]").unwrap_or(rest);
                rest.strip_prefix('.').unwrap_or(rest).to_string()
            })
            .filter(|path| !path.is_empty() && !target_keep.contains(path))
            .collect();
        let options = if mine.contains(&name) {
            json!({})
        } else {
            json!({ "fields": selected })
        };
        include.insert(name.clone(), options);
    }
    if !include.is_empty() {
        out.insert("include".into(), Value::Object(include));
    }
    Value::Object(out)
}

/// Whether `path` is a key of a declared map: it extends a declared entry whose schema is a map (ATIP-0030 3).
fn is_map_key(
    catalog: &Catalog,
    operation: &Value,
    output: &Value,
    declared: &BTreeSet<String>,
    path: &str,
) -> bool {
    let Some(schemas) = catalog
        .schemas
        .get(text(&operation["operation"]).as_ref())
        .and_then(|answer| answer["schemas"].as_object())
    else {
        return false;
    };
    let mut record = cut_node(
        schemas,
        schemas.get(name_of_ref(&text(&output["schemaRef"]))),
    );
    for token in pointer_tokens(&text(&output["fields"]["records"])) {
        record = record.and_then(|node| cut_node(schemas, node["properties"].get(&token)));
    }
    if record.is_some_and(|node| node["type"] == "array") {
        record = record.and_then(|node| cut_node(schemas, node.get("items")));
    }
    let Some(record) = record else {
        return false;
    };
    let is_map = |node: &Value| {
        (node["additionalProperties"].is_object() || node["additionalProperties"] == true)
            && node["properties"].as_object().is_none_or(Map::is_empty)
    };
    declared.iter().any(|entry| {
        (path.starts_with(&format!("{entry}.")) || path.starts_with(&format!("{entry}[")))
            && super::catalog_rules::resolve_path(schemas, record, entry).is_some_and(is_map)
    })
}

/// ATIP-0030 4: `meta.fields` and the records follow the plan.
fn projection_problems(
    catalog: &Catalog,
    operation: &Value,
    output: &Value,
    plan: Option<&Plan>,
    data: &Value,
    listed: &[String],
    known: bool,
) -> Vec<String> {
    let fields = &output["fields"];
    let mut problems = Vec::new();
    let declared = declared_field_paths(catalog, operation, output);
    for path in listed {
        if !declared.contains(path) && !is_map_key(catalog, operation, output, &declared, path) {
            problems.push(bad(
                FIELDS_UNDECLARED,
                format!("meta.fields lists {path}, which the output does not declare"),
            ));
        }
    }
    if !problems.is_empty() {
        return problems;
    }
    let distinct: BTreeSet<&String> = listed.iter().collect();
    if distinct.len() != listed.len() {
        problems.push(bad(FIELDS_META, "meta.fields lists a path twice"));
    }
    let Some(plan) = plan else {
        problems.push(bad(
            FIELDS_META,
            "meta.fields on an answer that no projection ran for",
        ));
        return problems;
    };
    let Some(expected) = &plan.meta else {
        problems.push(bad(
            FIELDS_META,
            "meta.fields on an answer that no projection ran for",
        ));
        return problems;
    };
    let in_relation = |path: &str| {
        plan.relations.iter().any(|relation| {
            path == relation.name
                || path.starts_with(&format!("{}[", relation.name))
                || path.starts_with(&format!("{}.", relation.name))
        })
    };
    let keep = texts(&fields["keep"]);
    let sorted = |paths: &[String]| -> Vec<String> {
        let set: BTreeSet<&String> = paths.iter().collect();
        set.into_iter().cloned().collect()
    };
    let as_json = |paths: &[String]| {
        Value::Array(
            paths
                .iter()
                .map(|path| Value::from(path.as_str()))
                .collect(),
        )
    };
    if !plan.top && listed.iter().any(|path| !in_relation(path)) {
        problems.push(bad(FIELDS_RELATION_ONLY, "a relation-only selection lists only the relation's kept paths in meta.fields, nothing for the top level (ATIP-0032 2 rule 6)"));
    } else if let (true, Some(missing)) =
        (plan.top, keep.iter().find(|held| !listed.contains(held)))
    {
        problems.push(bad(
            FIELDS_KEEP,
            format!("the kept path {missing} is missing from meta.fields"),
        ));
    } else if sorted(listed) != sorted(expected) {
        problems.push(bad(
            FIELDS_META,
            format!(
                "meta.fields {} is not the kept paths {}{}",
                as_json(listed),
                as_json(expected),
                if known {
                    ""
                } else {
                    " (as implied by the answer)"
                }
            ),
        ));
    } else if listed != expected.as_slice() {
        problems.push(bad(
            FIELDS_ORDER,
            format!("meta.fields {} lists the kept paths in another order than the declarations give: {} (ATIP-0030 4 rule 5)", as_json(listed), as_json(expected)),
        ));
    }
    if !problems.is_empty() {
        return problems;
    }
    let Some(there) = pointer_get(data, &text(&fields["records"])) else {
        return problems;
    };
    let records: Vec<&Value> = match there {
        Value::Array(items) => items.iter().collect(),
        other => vec![other],
    };
    for (index, record) in records.into_iter().enumerate() {
        let mut stack: Vec<(&Value, String)> = vec![(record, String::new())];
        while let Some((value, path)) = stack.pop() {
            match value {
                Value::Array(items) => {
                    stack.extend(items.iter().rev().map(|item| (item, path.clone())));
                }
                Value::Object(object) => {
                    let mut children = Vec::new();
                    for (key, child) in object {
                        let at = key_path(&path, key, false);
                        if path.is_empty() && plan.relations.is_empty() && !plan.top {
                            continue;
                        }
                        if !present_in(plan, &at) && !(path.is_empty() && !plan.top) {
                            problems.push(bad(FIELDS_LEAK, format!("record {index} holds {at}, which no selected path covers (ATIP-0030 4)")));
                        } else if child.is_object() || child.is_array() {
                            let next = if child.is_array() {
                                format!("{at}[]")
                            } else {
                                at
                            };
                            children.push((child, next));
                        }
                    }
                    stack.extend(children.into_iter().rev());
                }
                _ => {}
            }
        }
    }
    problems
}

/// ATIP-0041 1: preview and commit.
fn preview_problems(
    binding: &str,
    operation: &Value,
    envelope: &Value,
    request: Option<&Request>,
) -> Vec<String> {
    let meta = &envelope["meta"];
    let mut out = Vec::new();
    let next = list(&meta["next"]);
    let arguments = request.map(|request| Value::Object(request.arguments.clone()));
    // Without the declarations a value of `false` is the default (check.ts reads `given` so).
    let given = |document: &Value, name: &str| {
        document
            .get(name)
            .is_some_and(|value| *value != Value::Bool(false))
    };
    if envelope["ok"] == true && operation["effect"] == "destructive" {
        let data = &envelope["data"];
        let Some(committed) = data["committed"].as_bool() else {
            return vec![bad(
                PREVIEW_COMMITTED,
                "a destructive operation reports data.committed",
            )];
        };
        if committed {
            if let Some(arguments) = &arguments
                && !given(arguments, "commit")
            {
                out.push(bad(
                    PREVIEW_COMMITTED_WITHOUT,
                    "committed: true answers a request without commit",
                ));
            }
        } else {
            // an MCP server that knows the party may show no digest, in the data or in the step (ATIP-0041 1.7)
            let unnamed = binding == "mcp"
                && operation["planMemory"].is_object()
                && data.get("planDigest").is_none()
                && next
                    .first()
                    .is_some_and(|step| !has(&step["arguments"], "planDigest"));
            if !unnamed && !data["planDigest"].is_string() {
                out.push(bad(PREVIEW_DIGEST, "a preview answers data.planDigest"));
            }
            if !data["effects"].is_array() {
                out.push(bad(PREVIEW_EFFECTS, "a preview answers data.effects"));
            }
            let Some(step) = next.first() else {
                out.push(bad(
                    PREVIEW_NEXT,
                    "a preview's meta.next leads with the commit step",
                ));
                return out;
            };
            let empty = json!({});
            let step_arguments = if step["arguments"].is_object() {
                &step["arguments"]
            } else {
                &empty
            };
            // where the plan is remembered for the party, the step leaves its digest out (ATIP-0041 1.6)
            let digest_left_out =
                operation["planMemory"].is_object() && !has(step_arguments, "planDigest");
            if step["operation"] != meta["operation"]
                || step_arguments["commit"] != true
                || (!digest_left_out && step_arguments["planDigest"] != data["planDigest"])
            {
                out.push(bad(PREVIEW_NEXT_WRONG, "a preview's meta.next[0] is its operation with commit: true and the planDigest"));
            }
            if let Some(arguments) = &arguments {
                if !same(
                    &omit(step_arguments, &["commit", "planDigest"]),
                    &omit(arguments, &["commit", "planDigest"]),
                ) {
                    out.push(bad(
                        PREVIEW_NEXT_ARGS,
                        "a preview's commit step repeats the request's arguments",
                    ));
                }
                if given(arguments, "commit") {
                    out.push(bad(
                        PREVIEW_COMMIT_IS_PREVIEW,
                        "a request with commit is not a preview",
                    ));
                }
            }
        }
    }
    if envelope["ok"] == false && envelope["error"]["code"] == "PLAN_STALE" {
        match next.first() {
            None => out.push(bad(
                PREVIEW_STALE,
                "PLAN_STALE's meta.next leads with the preview",
            )),
            Some(step) => {
                let empty = json!({});
                let step_arguments = if step["arguments"].is_object() {
                    &step["arguments"]
                } else {
                    &empty
                };
                if step["operation"] != meta["operation"]
                    || has(step_arguments, "commit")
                    || has(step_arguments, "planDigest")
                {
                    out.push(bad(PREVIEW_STALE_WRONG, "PLAN_STALE's meta.next[0] is the preview: the operation without commit and planDigest"));
                }
                if let Some(arguments) = &arguments
                    && !same(
                        step_arguments,
                        &omit(arguments, &["commit", "planDigest", "cursor"]),
                    )
                {
                    out.push(bad(
                        PREVIEW_STALE_ARGS,
                        "PLAN_STALE's preview step repeats the request's other arguments, without its cursor (ATIP-0041 1.3)",
                    ));
                }
            }
        }
    }
    out
}

/// ATIP-0028 1: paging. `nextCursor` is present exactly when `meta.next` holds the same step with `cursor`.
fn page_problems(envelope: &Value, request: Option<&Request>) -> Vec<String> {
    let meta = &envelope["meta"];
    let page = &meta["page"];
    if !page.is_object() {
        return Vec::new();
    }
    let mut out = Vec::new();
    // A next-page step carries a cursor; a preview's commit step echoes the page's own cursor with `commit: true`
    // (ATIP-0041 1.1) and is no next page.
    let cursor_steps: Vec<&Value> = list(&meta["next"])
        .iter()
        .filter(|step| {
            step["arguments"].as_object().is_some_and(|arguments| {
                arguments.contains_key("cursor")
                    && arguments.get("commit") != Some(&Value::Bool(true))
            })
        })
        .collect();
    if let Some(next_cursor) = page["nextCursor"].as_str() {
        match cursor_steps.iter().find(|step| step["operation"] == meta["operation"] && step["arguments"]["cursor"] == next_cursor) {
            None => out.push(bad(PAGE_NEXT_MISSING, "meta.page.nextCursor is present, but meta.next holds no step of this operation with that cursor")),
            Some(step) => {
                if let Some(request) = request {
                    let mut wanted = request.arguments.clone();
                    wanted.insert("cursor".into(), Value::from(next_cursor));
                    if !same(&step["arguments"], &Value::Object(wanted)) {
                        out.push(bad(PAGE_NEXT_ARGUMENTS, "the next-page step is the request's arguments plus cursor"));
                    }
                }
            }
        }
    } else if !cursor_steps.is_empty() {
        out.push(bad(
            PAGE_CURSOR_STEP,
            "meta.next holds a step with cursor, but meta.page has no nextCursor",
        ));
    }
    if let Some(records) = envelope["data"]["items"].as_array()
        && page["returned"].as_f64() != Some(records.len() as f64)
    {
        out.push(bad(
            PAGE_RETURNED,
            format!(
                "meta.page.returned {} is not the number of records, {}",
                text(&page["returned"]),
                records.len()
            ),
        ));
    }
    out
}

/// Milliseconds since the epoch of an RFC 3339 date-time, as `Date.parse` reads it; `None` when it does not parse.
pub(crate) fn epoch_millis(stamp: &str) -> Option<i128> {
    let bytes = stamp.as_bytes();
    let number = |from: usize, to: usize| -> Option<i128> {
        stamp
            .get(from..to)
            .filter(|digits| digits.bytes().all(|b| b.is_ascii_digit()))
            .and_then(|digits| digits.parse().ok())
    };
    if bytes.len() < 20
        || bytes[4] != b'-'
        || bytes[7] != b'-'
        || !matches!(bytes[10], b'T' | b't')
        || bytes[13] != b':'
        || bytes[16] != b':'
    {
        return None;
    }
    let (year, month, day) = (number(0, 4)?, number(5, 7)?, number(8, 10)?);
    let (hour, minute, second) = (number(11, 13)?, number(14, 16)?, number(17, 19)?);
    let mut at = 19;
    let mut millis: i128 = 0;
    if bytes.get(at) == Some(&b'.') {
        let start = at + 1;
        let mut end = start;
        while bytes.get(end).is_some_and(u8::is_ascii_digit) {
            end += 1;
        }
        let digits = stamp.get(start..end)?;
        let padded = format!("{digits:0<3}");
        millis = padded.get(..3)?.parse().ok()?;
        at = end;
    }
    let offset: i128 = match bytes.get(at) {
        Some(b'Z' | b'z') if at + 1 == bytes.len() => 0,
        Some(sign @ (b'+' | b'-')) if at + 6 == bytes.len() && bytes[at + 3] == b':' => {
            let minutes = number(at + 1, at + 3)? * 60 + number(at + 4, at + 6)?;
            if *sign == b'+' { minutes } else { -minutes }
        }
        _ => return None,
    };
    if !(1..=12).contains(&month)
        || !(1..=31).contains(&day)
        || hour > 23
        || minute > 59
        || second > 60
    {
        return None;
    }
    // Days from the civil date (Howard Hinnant's algorithm).
    let y = if month <= 2 { year - 1 } else { year };
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let mp = (month + 9) % 12;
    let doy = (153 * mp + 2) / 5 + day - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    let days = era * 146_097 + doe - 719_468;
    Some(((days * 86_400 + hour * 3600 + minute * 60 + second - offset * 60) * 1000) + millis)
}

/// ATIP-0044 1: accepted work and its monitor.
fn work_problems(
    catalog: &Catalog,
    operation: &Value,
    envelope: &Value,
    request: Option<&Request>,
) -> Vec<String> {
    let meta = &envelope["meta"];
    let work = meta["work"].as_object().map(|_| &meta["work"]);
    let mut out = Vec::new();
    let monitors: Vec<String> = catalog
        .operations
        .values()
        .filter(|candidate| candidate["async"].is_object())
        .map(|candidate| text(&candidate["async"]["monitor"]).into_owned())
        .collect();
    let id = text(&operation["operation"]);
    let is_monitor = monitors.iter().any(|monitor| *monitor == id);
    let refused = envelope["error"]["refused"] == true;
    if let Some(work) = work
        && let (Some(updated), Some(created)) = (
            work["updatedAt"].as_str().and_then(epoch_millis),
            work["createdAt"].as_str().and_then(epoch_millis),
        )
        && updated < created
    {
        out.push(bad(WORK_STAMPS, "meta.work.updatedAt is before createdAt"));
    }
    let first = list(&meta["next"]).iter().find(|step| step.is_object());
    // a preview or a dry run starts no work (ATIP-0044 1.1); without its request, an answer without work of an operation
    // that takes `dryRun` may be one
    let tried = operation["effect"] == "destructive" && envelope["data"]["committed"] == false
        || match request {
            Some(request) => request.arguments.get("dryRun") == Some(&Value::Bool(true)),
            None => {
                work.is_none()
                    && catalog
                        .full_arguments(operation)
                        .iter()
                        .any(|argument| argument["name"] == "dryRun")
            }
        };
    if operation["async"].is_object() && envelope["ok"] == true && tried {
        if work.is_some() {
            out.push(bad(
                WORK_STRAY,
                "meta.work on a preview or a dry run, which starts no work",
            ));
        }
    } else if operation["async"].is_object() && envelope["ok"] == true {
        if !work.is_some_and(|work| work["state"] == "working") {
            out.push(bad(
                WORK_ACCEPTED,
                "an accepted answer carries meta.work with state working, never done",
            ));
        }
        let empty = json!({});
        let arguments = first
            .map(|step| &step["arguments"])
            .filter(|arguments| arguments.is_object())
            .unwrap_or(&empty);
        if first.is_none_or(|step| {
            step["operation"] != operation["async"]["monitor"] || arguments["wait"] != true
        }) {
            out.push(bad(
                WORK_ACCEPTED_NEXT,
                "an accepted answer's meta.next[0] is the monitor step with wait: true",
            ));
        } else if work.is_some_and(|work| arguments["id"] != work["id"]) {
            out.push(bad(WORK_ACCEPTED_ID, "the monitor step names the work id"));
        }
    }
    if is_monitor {
        if !refused && work.is_none() {
            out.push(bad(
                WORK_MONITOR_WORK,
                "every answer of a monitor carries meta.work",
            ));
        }
        if let (Some(work), false) = (work, refused) {
            let waiting =
                request.map(|request| request.arguments.get("wait") == Some(&Value::Bool(true)));
            let condition = envelope["error"]["code"].as_str().and_then(condition_of);
            if envelope["ok"] == true {
                if waiting == Some(true) && work["state"] != "done" {
                    out.push(bad(
                        WORK_WAIT_DONE,
                        "a successful wait ends with state done",
                    ));
                }
                if work["state"] == "working"
                    && first.is_none_or(|step| step["operation"] != operation["operation"])
                {
                    out.push(bad(
                        WORK_MONITOR_NEXT,
                        "a monitor that reports working leads meta.next with the monitor step",
                    ));
                }
            } else {
                if work["state"] == "done" {
                    out.push(bad(
                        WORK_FAILED_DONE,
                        "a failed answer never reports state done",
                    ));
                }
                if work["state"] == "working" && condition != Some(Condition::Timeout) {
                    out.push(bad(
                        WORK_WORKING_CODE,
                        "a wait that ends with state working is the tool's TIMEOUT code",
                    ));
                }
                if condition == Some(Condition::Timeout) {
                    if work["state"] != "working" {
                        out.push(bad(
                            WORK_TIMEOUT_STATE,
                            "a TIMEOUT answer keeps state working",
                        ));
                    }
                    if first.is_none_or(|step| {
                        step["operation"] != operation["operation"]
                            || step["arguments"]["wait"] != true
                    }) {
                        out.push(bad(
                            WORK_TIMEOUT_NEXT,
                            "a TIMEOUT's meta.next[0] is the same wait",
                        ));
                    }
                }
                if (work["state"] == "failed" || work["state"] == "cancelled")
                    && !matches!(
                        condition,
                        Some(Condition::Failed | Condition::Incomplete | Condition::Timeout)
                    )
                {
                    out.push(bad(
                        WORK_ENDED_CODE,
                        "a wait that ends with failed or cancelled is a FAILED or INCOMPLETE code",
                    ));
                }
                if waiting == Some(false) {
                    out.push(bad(
                        WORK_NO_WAIT,
                        "a monitor without wait succeeds in every state",
                    ));
                }
            }
        }
    } else if work.is_some() && !operation["async"].is_object() {
        out.push(bad(
            WORK_STRAY,
            "meta.work on an operation that is neither accepted work nor a monitor",
        ));
    }
    out
}

/// CLI batches: the report's shape, order and its relation to the error.
fn batch_problems(
    catalog: &Catalog,
    operation: &Value,
    envelope: &Value,
    request: Option<&Request>,
) -> Vec<String> {
    let mut out = Vec::new();
    let data = &envelope["data"];
    if let Some(problem) = contract_problem(Shape::BatchReport, data) {
        return vec![problem];
    }
    let items = list(&data["items"]);
    for (index, item) in items.iter().enumerate() {
        if item["index"].as_f64() != Some(index as f64) {
            out.push(bad(
                BATCH_INDEX,
                format!("item {index} has index {}", text(&item["index"])),
            ));
        }
    }
    let rank = |status: &Value| match status.as_str() {
        Some("written" | "unchanged") => 0,
        Some("failed") => 1,
        _ => 2,
    };
    for pair in items.windows(2) {
        if rank(&pair[1]["status"]) < rank(&pair[0]["status"]) {
            out.push(bad(
                BATCH_ORDER,
                "items are written or unchanged, then at most one failed, then skipped",
            ));
        }
    }
    let failed: Vec<&Value> = items
        .iter()
        .filter(|item| item["status"] == "failed")
        .collect();
    if failed.len() > 1 {
        out.push(bad(BATCH_TWO_FAILED, "at most one item failed"));
    }
    if let Some(batch) = request.and_then(|request| request.batch.as_ref())
        && items.len() != batch.len()
    {
        out.push(bad(
            BATCH_COUNT,
            format!(
                "the report has {} items for {} submitted",
                items.len(),
                batch.len()
            ),
        ));
    }
    // An item's data follows one of the operation's single outputs: an operation may answer a written item and a dry
    // run with different reports (ATIP-0047 2.2 names no one output).
    let singles: Vec<&Value> = list(&operation["outputs"])
        .iter()
        .filter(|output| output.is_object() && output["batch"] != true)
        .collect();
    let empty = Map::new();
    let schemas = catalog
        .schemas
        .get(text(&operation["operation"]).as_ref())
        .and_then(|answer| answer["schemas"].as_object())
        .unwrap_or(&empty);
    for item in items {
        let error = &item["error"];
        if error.is_object() {
            match code_entry(catalog, &text(&error["code"])) {
                None => out.push(bad(
                    BATCH_ITEM_ERROR,
                    format!(
                        "item {}: {} is not in the registry",
                        text(&item["index"]),
                        text(&error["code"])
                    ),
                )),
                Some(entry) => {
                    if entry["refused"] != error["refused"]
                        || entry["retryable"] != error["retryable"]
                    {
                        out.push(bad(
                            BATCH_ITEM_ERROR,
                            format!(
                                "item {}: refused or retryable differs from the registry",
                                text(&item["index"])
                            ),
                        ));
                    }
                }
            }
            if error["refused"] == true
                && error["code"]
                    .as_str()
                    .is_some_and(|code| is_refusal(code) == Some(false))
            {
                out.push(bad(
                    BATCH_ITEM_ERROR,
                    format!(
                        "item {}: refused contradicts the condition",
                        text(&item["index"])
                    ),
                ));
            }
        }
        if let (Some(value), false) = (item.get("data"), singles.is_empty()) {
            let rejections: Vec<String> = singles
                .iter()
                .map_while(|single| {
                    let reference = text(&single["schemaRef"]);
                    named_rejection(schemas, name_of_ref(&reference), value)
                        .map(|why| format!("{reference}: {why}"))
                })
                .collect();
            if rejections.len() == singles.len() {
                out.push(bad(
                    BATCH_ITEM_DATA,
                    format!(
                        "item {}: data follows none of the operation's outputs ({})",
                        text(&item["index"]),
                        rejections.join("; ")
                    ),
                ));
            }
        }
    }
    let error = &envelope["error"];
    if failed.len() == 1 {
        let wanted = format!("/{}", text(&failed[0]["index"]));
        if !(error["code"] == "BATCH_INCOMPLETE"
            && error["field"] == wanted.as_str()
            && error["refused"] == false)
        {
            out.push(bad(
                BATCH_INCOMPLETE,
                "a failed item means BATCH_INCOMPLETE, refused false, field /<index>",
            ));
        }
    }
    if failed.is_empty() && envelope["ok"] == false {
        out.push(bad(
            BATCH_NO_FAILURE,
            "a batch with no failed item is a success",
        ));
    }
    if failed.is_empty()
        && envelope["ok"] == true
        && items.iter().any(|item| item["status"] == "skipped")
    {
        out.push(bad(BATCH_SKIPPED, "a skipped item follows a failed one"));
    }
    out
}

/// A stream (ATIP-0045 1): `start`, events that follow `eventRef`, `end` with an envelope that agrees with the start line.
pub fn stream_problems(
    catalog: &Catalog,
    lines: &[Value],
    request: Option<&Request>,
) -> Vec<String> {
    for (index, line) in lines.iter().enumerate() {
        if let Some(why) = contract_problem(Shape::StreamLine, line) {
            return vec![bad(
                rule_of(&why),
                format!("line {index}: {}", rest_of(&why)),
            )];
        }
    }
    if lines.first().is_none_or(|line| line["type"] != "start") {
        return vec![bad(STREAM_START, "a stream begins with a start line")];
    }
    let Some(end_at) = lines.iter().position(|line| line["type"] == "end") else {
        return vec![bad(STREAM_END, "a stream without an end line was cut off")];
    };
    if end_at != lines.len() - 1 {
        return vec![bad(STREAM_AFTER, "no line follows the end line")];
    }
    let count = |kind: &str| lines.iter().filter(|line| line["type"] == kind).count();
    if count("start") != 1 || count("end") != 1 {
        return vec![bad(STREAM_TWICE, "a stream has one start and one end line")];
    }
    let mut out = Vec::new();
    let start = &lines[0];
    let result = &lines[end_at]["result"];
    let meta = &result["meta"];
    let id = text(&start["operation"]);
    let Some(operation) = catalog.operations.get(id.as_ref()) else {
        return vec![bad(
            STREAM_OPERATION,
            format!("start.operation {id} is not an operation of the catalog"),
        )];
    };
    let streams: Vec<&Value> = list(&operation["outputs"])
        .iter()
        .filter(|output| output["kind"] == "stream")
        .collect();
    if streams.is_empty() {
        out.push(bad(
            STREAM_NO_OUTPUT,
            format!("{id} declares no stream output"),
        ));
    }
    for key in [
        "tool",
        "toolVersion",
        "contract",
        "contractVersion",
        "schemaVersion",
    ] {
        if start[key] != meta[key] {
            out.push(bad(
                STREAM_AGREE,
                format!(
                    "the start line's {key} {} differs from the end result's {}",
                    text(&start[key]),
                    text(&meta[key])
                ),
            ));
        }
    }
    if start["operation"] != meta["operation"] {
        out.push(bad(
            STREAM_AGREE,
            "the start line's operation differs from the end result's",
        ));
    }
    if start["output"] != meta["output"] {
        out.push(bad(
            STREAM_AGREE,
            "the start line's output differs from the end result's",
        ));
    }
    if streams.len() > 1 && !has(start, "output") {
        out.push(bad(
            STREAM_OUTPUT,
            "start.output names the stream output when the operation declares more than one output",
        ));
    }
    let output = match start["output"].as_str() {
        None if has(start, "output") => None,
        None => (streams.len() == 1).then(|| streams[0]),
        Some(name) => streams
            .iter()
            .copied()
            .find(|output| name_of_ref(&text(&output["schemaRef"])) == name),
    };
    let Some(output) = output else {
        out.push(bad(
            STREAM_OUTPUT,
            format!(
                "start.output {} names none of the stream outputs",
                text(&start["output"])
            ),
        ));
        return out;
    };
    let empty = Map::new();
    let schemas = catalog
        .schemas
        .get(id.as_ref())
        .and_then(|answer| answer["schemas"].as_object())
        .unwrap_or(&empty);
    let events = name_of_ref(&text(&output["eventRef"])).to_string();
    for (index, line) in lines.iter().enumerate() {
        if line["type"] == "event"
            && let Some(why) = named_rejection(schemas, &events, &line["data"])
        {
            out.push(bad(
                STREAM_EVENT,
                format!(
                    "line {index}: event data does not follow {}: {why}",
                    text(&output["eventRef"])
                ),
            ));
        }
    }
    out.extend(envelope_problems(catalog, result, request));
    out
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::{
        BATCH_ITEM_DATA, PAGE_CURSOR_STEP, batch_problems, envelope_problems_without_catalog,
        epoch_millis, page_problems,
    };
    use crate::Catalog;
    use crate::check::{Request, rule_of};

    /// The rules `envelope_problems_without_catalog` reports for `envelope` on every binding, which must agree.
    fn without_catalog(envelope: &serde_json::Value, request: Option<&Request>) -> Vec<String> {
        let mut each: Vec<Vec<String>> = ["cli", "http", "mcp"]
            .iter()
            .map(|binding| {
                envelope_problems_without_catalog(binding, envelope, request)
                    .iter()
                    .map(|line| rule_of(line).to_string())
                    .collect()
            })
            .collect();
        let first = each.remove(0);
        assert!(
            each.iter().all(|rules| *rules == first),
            "{each:?} {first:?}"
        );
        first
    }

    fn failure(code: &str, extra: serde_json::Value) -> serde_json::Value {
        let mut error = json!({"code": code, "message": "m", "refused": true, "retryable": false});
        for (name, member) in extra.as_object().expect("members") {
            error[name] = member.clone();
        }
        json!({"ok": false, "error": error, "meta": {"contract": "atip/2", "contractVersion": "2.0", "schemaVersion": "1.0",
            "tool": "fake", "toolVersion": "1.0.0"}})
    }

    fn success(meta: serde_json::Value) -> serde_json::Value {
        let mut answer = json!({"ok": true, "data": {}, "meta": {"contract": "atip/2", "contractVersion": "2.0",
            "schemaVersion": "1.0", "tool": "fake", "toolVersion": "1.0.0"}});
        for (name, member) in meta.as_object().expect("members") {
            answer["meta"][name] = member.clone();
        }
        answer
    }

    #[test]
    fn answers_that_need_no_catalog_are_judged_without_one() {
        let ok = success(json!({"operation": "items.get"}));
        assert!(without_catalog(&ok, None).is_empty());
        let not_found = failure("OPERATION_NOT_FOUND", json!({"expected": ["items"]}));
        assert!(without_catalog(&not_found, None).is_empty());
        let invalid = failure("INPUT_INVALID", json!({"reason": "SYNTAX", "field": ""}));
        assert!(without_catalog(&invalid, None).is_empty());

        let no_operation = success(json!({}));
        assert_eq!(
            without_catalog(&no_operation, None),
            ["meta.operation-absent"]
        );
        let mut authentication = failure("AUTHENTICATION_REQUIRED", json!({"reason": "MISSING"}));
        authentication["meta"]["operation"] = json!("items.get");
        assert_eq!(
            without_catalog(&authentication, None),
            ["meta.operation-on-authentication"]
        );
        let mut not_found = failure("OPERATION_NOT_FOUND", json!({"expected": ["items"]}));
        not_found["meta"]["operation"] = json!("items.get");
        assert_eq!(
            without_catalog(&not_found, None),
            ["meta.operation-on-not-found"]
        );
        let mut retry = failure("UNAVAILABLE", json!({"retryAfter": 5}));
        retry["meta"]["operation"] = json!("items.get");
        assert_eq!(
            without_catalog(&retry, None),
            ["error.retry-after-not-retryable"]
        );
        let framing = failure(
            "INPUT_INVALID",
            json!({"reason": "NOT_JSON", "field": "/name"}),
        );
        assert_eq!(without_catalog(&framing, None), ["error.field-frame"]);
    }

    #[test]
    fn a_batch_element_that_is_not_an_object_is_named_by_its_index() {
        let request = |batch: Option<Vec<serde_json::Value>>| Request {
            operation: Some("items.create".to_string()),
            attempted: Some("items.create".to_string()),
            arguments: serde_json::Map::new(),
            batch,
        };
        let not_object = |field: &str| {
            let mut answer = failure(
                "INPUT_INVALID",
                json!({"reason": "NOT_OBJECT", "field": field}),
            );
            answer["meta"]["operation"] = json!("items.create");
            answer
        };
        // on MCP a NOT_OBJECT names `/arguments` instead: the CLI is the binding with batches
        let on_cli = |envelope: &serde_json::Value, request: Option<&Request>| -> Vec<String> {
            envelope_problems_without_catalog("cli", envelope, request)
                .iter()
                .map(|line| rule_of(line).to_string())
                .collect()
        };
        let batch = request(Some(vec![json!({"name": "a"}), json!(3), json!(4)]));
        assert!(on_cli(&not_object("/1"), Some(&batch)).is_empty());
        // the whole document, or an element after the first, is not the element the batch is refused for
        assert_eq!(on_cli(&not_object(""), Some(&batch)), ["error.field-frame"]);
        assert_eq!(
            on_cli(&not_object("/2"), Some(&batch)),
            ["error.field-frame"]
        );
        // a document that is neither an object nor an array is the whole document
        let scalar = request(None);
        assert!(on_cli(&not_object(""), Some(&scalar)).is_empty());
        assert_eq!(
            on_cli(&not_object("/1"), Some(&scalar)),
            ["error.field-frame"]
        );
        // a batch of objects has no element to name
        let objects = request(Some(vec![json!({}), json!({})]));
        assert_eq!(
            on_cli(&not_object("/1"), Some(&objects)),
            ["error.field-frame"]
        );
    }

    #[test]
    fn the_preview_step_of_a_stale_commit_drops_the_cursor_and_keeps_the_other_controls() {
        let mut catalog = Catalog::new("fake", "1.0.0");
        catalog.insert(json!({"kind": "operation", "operation": "items.purge", "summary": "s", "effect": "destructive",
            "on": "collection"}));
        let request = Request {
            operation: Some("items.purge".to_string()),
            attempted: Some("items.purge".to_string()),
            arguments:
                json!({"limit": 2, "cursor": "c2", "commit": true, "planDigest": "sha256:old"})
                    .as_object()
                    .cloned()
                    .expect("object"),
            batch: None,
        };
        let stale = |step: serde_json::Value| {
            let mut answer = failure("PLAN_STALE", json!({"field": "/planDigest"}));
            answer["meta"]["operation"] = json!("items.purge");
            answer["meta"]["next"] = json!([{"operation": "items.purge", "arguments": step}]);
            super::envelope_problems(&catalog, &answer, Some(&request))
                .iter()
                .map(|line| rule_of(line).to_string())
                .filter(|rule| rule == "preview.stale-next-arguments")
                .count()
        };
        // ATIP-0041 1.5: the commit step of a preview repeats the controls it was given, its cursor included
        let mut preview = json!({"ok": true, "data": {"committed": false, "planDigest": "sha256:a", "effects": []},
            "meta": {"contract": "atip/2", "contractVersion": "2.0", "schemaVersion": "1.0", "tool": "fake", "toolVersion": "1.0.0",
            "operation": "items.purge"}});
        let paged = Request {
            arguments: json!({"limit": 2, "cursor": "c2"})
                .as_object()
                .cloned()
                .expect("object"),
            ..request.clone()
        };
        let mut commit_step = |arguments: serde_json::Value| {
            preview["meta"]["next"] = json!([{"operation": "items.purge", "arguments": arguments}]);
            super::envelope_problems(&catalog, &preview, Some(&paged))
                .iter()
                .filter(|line| rule_of(line) == "preview.commit-step-arguments")
                .count()
        };
        assert_eq!(
            commit_step(
                json!({"limit": 2, "cursor": "c2", "commit": true, "planDigest": "sha256:a"})
            ),
            0
        );
        assert_eq!(
            commit_step(json!({"limit": 2, "commit": true, "planDigest": "sha256:a"})),
            1
        );
        assert_eq!(stale(json!({"limit": 2})), 0);
        assert_eq!(stale(json!({"limit": 2, "cursor": "c2"})), 1);
        assert_eq!(stale(json!({"cursor": "c2"})), 1);
    }

    #[test]
    fn a_pointer_the_request_lacks_is_not_judged_without_the_declared_arguments() {
        let request = Request {
            operation: Some("items.list".to_string()),
            attempted: Some("items.list".to_string()),
            arguments: serde_json::Map::new(),
            batch: None,
        };
        // the value came from the tool's environment (ATIP-0034 3.2), a constraint or a default: none is in the request
        for reason in [
            "INVALID_VALUE",
            "CONSTRAINT",
            "MISSING_ARGUMENT",
            "UNKNOWN_ARGUMENT",
        ] {
            let mut answer = failure(
                "INPUT_INVALID",
                json!({"reason": reason, "field": "/limit"}),
            );
            answer["meta"]["operation"] = json!("items.list");
            assert!(
                without_catalog(&answer, Some(&request)).is_empty(),
                "{reason}"
            );
        }
        // a code of the tool's own is not judged either
        let mut own = failure("JOB_NOT_FOUND", json!({"field": "/idx"}));
        own["meta"]["operation"] = json!("jobs.get");
        assert!(without_catalog(&own, Some(&request)).is_empty());
    }

    #[test]
    fn a_last_pages_commit_step_keeps_its_cursor_and_is_no_next_page() {
        let page = |next: serde_json::Value| {
            json!({"ok": true, "data": {"items": [{"id": "a"}]},
                "meta": {"operation": "items.prune", "page": {"returned": 1}, "next": next}})
        };
        let cursor_step = |problems: Vec<String>| {
            problems
                .iter()
                .filter(|problem| problem.contains(PAGE_CURSOR_STEP))
                .count()
        };
        let commit = json!([{"operation": "items.prune",
            "arguments": {"cursor": "c2", "commit": true, "planDigest": "sha256:ab"}}]);
        assert_eq!(cursor_step(page_problems(&page(commit), None)), 0);
        let next_page = json!([{"operation": "items.prune", "arguments": {"cursor": "c3"}}]);
        assert_eq!(cursor_step(page_problems(&page(next_page), None)), 1);
    }

    #[test]
    fn a_preview_or_a_dry_run_of_an_async_operation_carries_no_work() {
        let mut catalog = Catalog::new("fake", "1.0.0");
        for (operation, effect, arguments) in [
            ("jobs.create", "write", json!(["dryRun"])),
            ("jobs.start", "write", json!([])),
            ("jobs.purge", "destructive", json!(["commit"])),
        ] {
            catalog.insert(json!({"kind": "operation", "operation": operation, "summary": "s", "effect": effect,
                "on": "collection", "async": {"monitor": "jobs.get"}, "arguments": arguments}));
        }
        let rules = |operation: &str,
                     data: serde_json::Value,
                     work: bool,
                     arguments: Option<serde_json::Value>| {
            let mut answer = success(json!({"operation": operation}));
            answer["data"] = data;
            if work {
                answer["meta"]["work"] = json!({"id": "w-1", "state": "working",
                    "createdAt": "2026-12-01T09:00:00Z", "updatedAt": "2026-12-01T09:00:00Z"});
                answer["meta"]["next"] =
                    json!([{"operation": "jobs.get", "arguments": {"id": "w-1", "wait": true}}]);
            }
            let request = arguments.map(|arguments| Request {
                operation: Some(operation.to_string()),
                attempted: Some(operation.to_string()),
                arguments: arguments.as_object().cloned().expect("object"),
                batch: None,
            });
            let operation = &catalog.operations[operation];
            super::work_problems(&catalog, operation, &answer, request.as_ref())
                .iter()
                .map(|line| rule_of(line).to_string())
                .collect::<Vec<_>>()
        };
        let accepted = [
            "work.accepted-not-working",
            "work.accepted-next-not-monitor",
        ];
        let dry = || Some(json!({"dryRun": true}));
        let plan = || json!({"committed": false});
        assert!(rules("jobs.create", json!({}), false, dry()).is_empty());
        assert!(rules("jobs.create", json!({}), false, None).is_empty());
        assert!(rules("jobs.create", json!({}), true, Some(json!({}))).is_empty());
        assert!(rules("jobs.purge", plan(), false, Some(json!({}))).is_empty());
        assert_eq!(
            rules("jobs.create", json!({}), true, dry()),
            ["work.on-other-operation"]
        );
        assert_eq!(
            rules("jobs.purge", plan(), true, Some(json!({}))),
            ["work.on-other-operation"]
        );
        assert_eq!(
            rules("jobs.create", json!({}), false, Some(json!({}))),
            accepted
        );
        assert_eq!(rules("jobs.start", json!({}), false, None), accepted);
    }

    #[test]
    fn a_batch_item_follows_any_single_output_of_its_operation() {
        let mut catalog = Catalog::new("fake", "1.0.0");
        let operation = json!({"kind": "operation", "operation": "items.export", "effect": "write",
            "outputs": [{"schemaRef": "#/schemas/Written"}, {"schemaRef": "#/schemas/Preview"},
                {"batch": true, "schemaRef": "#/schemas/Batch"}]});
        catalog.insert(operation.clone());
        catalog.insert(json!({"kind": "schemas", "operation": "items.export", "schemas": {
            "Written": {"type": "object", "required": ["path"], "properties": {"path": {"type": "string"}}},
            "Preview": {"type": "object", "required": ["dryRun"], "properties": {"dryRun": {"const": true}}}}}));
        let report = |data: serde_json::Value| json!({"ok": true, "data": {"items": [{"index": 0, "status": "written", "data": data}]}});
        let item_data = |data| {
            batch_problems(&catalog, &operation, &report(data), None)
                .into_iter()
                .filter(|problem| problem.contains(BATCH_ITEM_DATA))
                .count()
        };
        assert_eq!(item_data(json!({"path": "out.parquet"})), 0);
        assert_eq!(item_data(json!({"dryRun": true})), 0);
        assert_eq!(item_data(json!({"other": 1})), 1);
    }

    #[test]
    fn a_timestamp_reads_as_date_parse_reads_it() {
        assert_eq!(epoch_millis("1970-01-01T00:00:00Z"), Some(0));
        assert_eq!(epoch_millis("1970-01-01T01:00:00+01:00"), Some(0));
        assert_eq!(
            epoch_millis("2026-12-01T10:00:00.5Z").map(|ms| ms % 1000),
            Some(500)
        );
        assert!(epoch_millis("2026-12-01T10:00:01Z") > epoch_millis("2026-12-01T10:00:00Z"));
        assert_eq!(epoch_millis("yesterday"), None);
    }
}
