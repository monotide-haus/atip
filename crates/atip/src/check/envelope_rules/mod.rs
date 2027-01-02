//! One envelope (ATIP-0001 to ATIP-0003, ATIP-0008, ATIP-0021, ATIP-0028 to ATIP-0032, ATIP-0041 to ATIP-0045) or stream (ATIP-0045 1) in the context of its tool's catalog and, when known, of the request
//! it answers: the contract's shapes, `meta`, the error and its registry entry, steps and hints, `data` and its
//! projection, preview and commit, paging, accepted work, CLI batches.

mod batch;
mod data;
mod errors;
mod included;
mod next;
mod stream;
mod work;

use data::data_problems;
use errors::{expected_value, field_problems, hint_problems, known_names, step_problems};
use included::included_problems;
use next::{page_problems, preview_problems};
use serde_json::{Value, json};
use work::work_problems;

use super::json::{has, list, omit, same, text};
use super::validator::describe;
use super::{Request, bad, rule_of};
use crate::catalog::Catalog;
use crate::mcp;
use crate::schema::{Shape, def_problems, problems};

pub(crate) use errors::code_entry;
pub use stream::stream_problems;

const SHAPE_ENVELOPE: &str = "shape.envelope";
const SHAPE_CATALOG: &str = "shape.catalog";
const SHAPE_STREAM: &str = "shape.stream-line";
const SHAPE_CLI_INPUT: &str = "shape.cli-input";
const SHAPE_BATCH: &str = "shape.batch-report";
const NAME_GRAMMAR: &str = "name.grammar";
const NAME_MEMBERS: [&str; 4] = ["operation", "collection", "parent", "monitor"];

pub(crate) const HINT_OPERATION: &str = "hint.operation-unknown";

const FIELD_UNRESOLVED: &str = "error.field-unresolved";

const FIELD_FRAME: &str = "error.field-frame";

const FIELD_NOT_OBJECT: &str = "error.field-not-object";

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

pub(crate) const STREAM_START: &str = "stream.no-start";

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

fn check_meta_operation(
    catalog: &Catalog,
    meta: &Value,
    error: Option<&Value>,
    operation_id: Option<&str>,
    operation: Option<&Value>,
    request: Option<&Request>,
    out: &mut Vec<String>,
) {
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
}

fn check_operation_lookup_error(
    catalog: &Catalog,
    code: &str,
    error: &Value,
    request: Option<&Request>,
    out: &mut Vec<String>,
) {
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

fn check_envelope_error(
    catalog: &Catalog,
    envelope: &Value,
    meta: &Value,
    error: &Value,
    operation_id: Option<&str>,
    request: Option<&Request>,
    out: &mut Vec<String>,
) {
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
        check_operation_lookup_error(catalog, &code, error, request, out);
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

/// All the rules over one envelope in the context of its tool's catalog, and of the request it answers when that is
/// known: one line per problem, empty when the envelope is right.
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
    check_meta_operation(
        catalog,
        meta,
        error,
        operation_id,
        operation,
        request,
        &mut out,
    );
    if let Some(error) = error {
        check_envelope_error(
            catalog,
            envelope,
            meta,
            error,
            operation_id,
            request,
            &mut out,
        );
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
    out.extend(included_problems(catalog, operation, envelope, request));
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

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::envelope_problems_without_catalog;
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

    pub(crate) fn success(meta: serde_json::Value) -> serde_json::Value {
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
        catalog.insert(json!({"kind": "operation", "operation": "items.prune", "summary": "s", "effect": "destructive",
            "on": "collection"}));
        let request = Request {
            operation: Some("items.prune".to_string()),
            attempted: Some("items.prune".to_string()),
            arguments:
                json!({"limit": 2, "cursor": "c2", "commit": true, "planDigest": "sha256:old"})
                    .as_object()
                    .cloned()
                    .expect("object"),
            batch: None,
        };
        let stale = |step: serde_json::Value| {
            let mut answer = failure("PLAN_STALE", json!({"field": "/planDigest"}));
            answer["meta"]["operation"] = json!("items.prune");
            answer["meta"]["next"] = json!([{"operation": "items.prune", "arguments": step}]);
            super::envelope_problems(&catalog, &answer, Some(&request))
                .iter()
                .map(|line| rule_of(line).to_string())
                .filter(|rule| rule == "preview.stale-next-arguments")
                .count()
        };
        // ATIP-0041 1.5: the commit step of a preview repeats the controls it was given, its cursor included
        let mut preview = json!({"ok": true, "data": {"committed": false, "planDigest": "sha256:a", "effects": []},
            "meta": {"contract": "atip/2", "contractVersion": "2.0", "schemaVersion": "1.0", "tool": "fake", "toolVersion": "1.0.0",
            "operation": "items.prune"}});
        let paged = Request {
            arguments: json!({"limit": 2, "cursor": "c2"})
                .as_object()
                .cloned()
                .expect("object"),
            ..request.clone()
        };
        let mut commit_step = |arguments: serde_json::Value| {
            preview["meta"]["next"] = json!([{"operation": "items.prune", "arguments": arguments}]);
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

    /// Scenarios idempotency.required-key.11 (the required key) and .12 (any other argument).
    #[test]
    fn idempotency_required_key_11_12_the_own_code_points_at_the_required_key_alone() {
        let mut catalog = Catalog::new("fake", "1.0.0");
        catalog.insert(
            json!({"kind": "operation", "operation": "charge", "summary": "s", "effect": "write",
            "arguments": [{"name": "environment", "required": true, "help": "h"},
                {"name": "idempotencyKey", "required": true, "help": "h"}, {"name": "note", "help": "h"}],
            "errors": ["IDEMPOTENCY_KEY_REQUIRED"]}),
        );
        let request = Request {
            operation: Some("charge".to_string()),
            attempted: Some("charge".to_string()),
            arguments: serde_json::Map::new(),
            batch: None,
        };
        let unresolved = |field: &str| {
            let mut answer = failure("IDEMPOTENCY_KEY_REQUIRED", json!({"field": field}));
            answer["meta"]["operation"] = json!("charge");
            super::envelope_problems(&catalog, &answer, Some(&request))
                .iter()
                .filter(|line| rule_of(line) == "error.field-unresolved")
                .count()
        };
        assert_eq!(unresolved("/idempotencyKey"), 0);
        assert_eq!(unresolved("/environment"), 1);
        assert_eq!(unresolved("/note"), 1);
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
}
