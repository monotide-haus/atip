//! The rules of an error and of what it tells the caller to do: steps, hints, field pointers and the registry.

use std::borrow::Cow;
use std::collections::BTreeSet;

use serde_json::{Value, json};

use super::{
    FIELD_FRAME, FIELD_NOT_OBJECT, FIELD_UNRESOLVED, FRAMING_REASONS, HINT_OPERATION, rest_of,
};
use crate::catalog::{Catalog, name_of};
use crate::check::input::{MISSING, addable_arguments, input_problems};
use crate::check::json::{has, omit, pointer_get, pointer_tokens, text, texts};
use crate::check::{Request, bad, rule_of};
use crate::mcp;
use crate::step::CONTROL_ARGUMENTS;

const STEP_OPERATION: &str = "step.operation-unknown";

const HINT_MISSING_NAME: &str = "hint.missing-not-argument";
const HINT_BOTH: &str = "hint.argument-also-missing";
const HINT_UNFILLED: &str = "hint.required-unfilled";

const FIELD_MISSING: &str = "error.field-missing-argument";

const FIELD_WRONG_TOOL: &str = "error.field-wrong-tool";

const FIELD_UNKNOWN_ARGUMENT: &str = "error.field-names-no-argument";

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
pub(crate) fn field_problems(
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
pub(crate) fn known_names(catalog: &Catalog) -> BTreeSet<String> {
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
pub(crate) fn expected_value(catalog: &Catalog, named: Option<&str>) -> Value {
    Value::Array(
        catalog
            .expected_at(named)
            .into_iter()
            .map(Value::from)
            .collect(),
    )
}
