//! The derived surface: OpenAPI 3.2.1 and the schema fragments it carries.

use std::collections::BTreeSet;

use serde_json::{Map, Value, json};

use super::Catalog;
use super::arguments::{is_required, list, name_of};
use super::routes::{BODYLESS, RouteSegment};
use super::schemas::{data_refs, name_of_ref, walk_schemas_mut};
use crate::condition::{Condition, condition_of};
use crate::outcome::{status_description, timeout_status};
use crate::schema::CONTRACT;
use crate::step::CONTROL_ARGUMENTS;
use crate::{bundle, id};

impl Catalog {
    /// The schemas of an operation as a derived surface carries them (ATIP-0022 6.1, ATIP-0030 5): cut nodes relaxed,
    /// `#/schemas/X` rewritten by `target`, `Input` left out.
    pub fn surface_schemas(
        &self,
        operation: &Value,
        answer: &Value,
        target: &dyn Fn(&str) -> String,
    ) -> Map<String, Value> {
        self.relaxed_schemas(operation, answer)
            .into_iter()
            .filter(|(name, _)| name != "Input")
            .map(|(name, mut schema)| {
                rewrite_refs(&mut schema, target);
                (name, schema)
            })
            .collect()
    }

    /// The OpenAPI 3.2.1 document of this (HTTP) catalog (ATIP-0052 1.1): a pure function of the catalog, in
    /// catalog order.
    pub fn openapi(&self) -> Value {
        self.openapi_for(self.contract_version())
    }

    /// [`Catalog::openapi`] of a tool that declares the contract `minor`, which may not be the one this build would
    /// declare ([`Catalog::contract_version`]): a reader of another tool's answers takes what that tool declares.
    pub fn openapi_for(&self, minor: &str) -> Value {
        let mut paths = Map::new();
        let mut components = Map::new();
        let mut contract = BTreeSet::new();
        components.insert(
            "FailureProblem".into(),
            json!({"type": "object", "required": ["type", "title", "status", "detail", "ok", "error", "meta"],
                "properties": {"type": {"type": "string"}, "title": {"type": "string"}, "status": {"type": "integer"},
                    "detail": {"type": "string"}, "instance": {"type": "string"}, "ok": {"const": false},
                    "error": error_fragment(), "meta": meta_fragment()}}),
        );
        let surface = self.surface();
        for id in self.operation_ids() {
            let (Some(operation), Some(answer)) = (self.operations.get(id), self.schemas.get(id))
            else {
                continue;
            };
            let target = |name: &str| format!("#/components/schemas/{id}.{name}");
            for (name, mut schema) in self.surface_schemas(operation, answer, &target) {
                bundle::rewrite(&mut schema, &mut contract);
                components.insert(format!("{id}.{name}"), schema);
            }
            let stream = list(&operation["outputs"])
                .iter()
                .find(|output| output["kind"] == json!("stream"));
            if let Some(stream) = stream {
                components.insert(
                    format!("{id}.StreamItem"),
                    stream_item(
                        &target(name_of_ref(stream["eventRef"].as_str().unwrap_or_default())),
                        &target(name_of_ref(
                            stream["schemaRef"].as_str().unwrap_or_default(),
                        )),
                    ),
                );
            }
            let input = &answer["schemas"]["Input"];
            let properties = &input["properties"];
            let arguments = self.full_arguments(operation);
            let argument = |name: &str| arguments.iter().find(|argument| name_of(argument) == name);
            let route = self.route(operation);
            let item = self.is_item_operation(operation);
            let mut parameters = Vec::new();
            for segment in &route {
                let name = match segment {
                    RouteSegment::Id => "id",
                    RouteSegment::Parent => "parent",
                    RouteSegment::Literal(_) => continue,
                };
                parameters.push(json!({"name": name, "in": "path", "required": true, "schema": properties[name]}));
            }
            for control in CONTROL_ARGUMENTS {
                if let Some(found) = argument(control) {
                    parameters.push(
                        json!({"name": control, "in": "query", "required": is_required(found),
                        "schema": properties[control]}),
                    );
                }
            }
            let methods = self.methods(operation);
            let async_status = operation.get("async").is_some();
            let own = if async_status {
                "202"
            } else if id::split(id).1 == "create" {
                "201"
            } else {
                "200"
            };
            let previews =
                argument("dryRun").is_some() || operation["effect"] == json!("destructive");
            let ok: Vec<&str> = if own != "200" && previews {
                vec![own, "200"]
            } else {
                vec![own]
            };
            // `503` answers `UNAVAILABLE` and, from 2.1 on, `TIMEOUT`, which a 2.0 tool answers `504` (ATIP-0014 3)
            let (mut timeout, mut unavailable) = (false, false);
            for code in self.route_codes(operation) {
                match condition_of(code) {
                    Some(Condition::Timeout) => timeout = true,
                    Some(Condition::Unavailable) => unavailable = true,
                    _ => {}
                }
            }
            let wait_status = timeout_status(minor);
            let success = |status: &str| {
                let description =
                    status_description(status.parse().unwrap_or_default()).unwrap_or_default();
                if stream.is_some() {
                    json!({"description": description, "content": {"text/event-stream": {
                        "itemSchema": {"$ref": format!("#/components/schemas/{id}.StreamItem")}}}})
                } else {
                    json!({"description": description, "content": {"application/json": {"schema": {
                        "type": "object", "required": ["ok", "data", "meta"],
                        "properties": {"ok": {"const": true}, "data": data_schema(operation, &target),
                            "meta": meta_fragment()}}}}})
                }
            };
            let path_item = paths
                .entry(self.route_template(operation))
                .or_insert_with(|| json!({}));
            let lower: Vec<String> = methods.iter().map(|method| method.to_lowercase()).collect();
            for method in ["get", "query", "post", "patch", "delete"] {
                if !lower.iter().any(|held| held == method) {
                    continue;
                }
                let has_body = matches!(method, "query" | "post" | "patch");
                let operation_id = if method == "get" && lower.iter().any(|held| held == "query") {
                    format!("{id}.get")
                } else {
                    id.to_string()
                };
                let mut document = Map::new();
                document.insert("operationId".into(), json!(operation_id));
                document.insert("summary".into(), operation["summary"].clone());
                if let Some(note) = operation.get("effectNote") {
                    document.insert("description".into(), note.clone());
                }
                document.insert("x-atip-effect".into(), operation["effect"].clone());
                if let Some(idempotency) = operation.get("idempotency") {
                    document.insert("x-atip-idempotency".into(), idempotency.clone());
                }
                let mut params = parameters.clone();
                if let (Some(key), true) = (
                    argument("idempotencyKey"),
                    matches!(method, "post" | "patch" | "delete"),
                ) {
                    params.push(json!({"name": "Idempotency-Key", "in": "header", "required": is_required(key),
                        "schema": properties["idempotencyKey"]}));
                }
                document.insert("parameters".into(), Value::Array(params));
                if has_body {
                    let mut body = body_input(input, item, &target);
                    bundle::rewrite(&mut body, &mut contract);
                    document.insert(
                        "requestBody".into(),
                        json!({"required": true, "content": {"application/json": {
                            "schema": body}}}),
                    );
                }
                let mut statuses: Vec<u16> =
                    ok.iter().filter_map(|status| status.parse().ok()).collect();
                statuses.extend(self.failure_statuses(operation, has_body));
                if timeout {
                    statuses.push(wait_status);
                    if wait_status != 503 && !unavailable {
                        statuses.retain(|status| *status != 503);
                    }
                }
                statuses.sort_unstable();
                statuses.dedup();
                let mut responses = Map::new();
                for status in statuses {
                    let key = status.to_string();
                    let response = if ok.contains(&key.as_str()) {
                        success(&key)
                    } else {
                        let text = |status| status_description(status).unwrap_or_default();
                        // the description of `504` is the wait's, on either status that answers it (Table T12)
                        let description = match status {
                            503 if timeout && wait_status == 503 && unavailable => {
                                format!("{}. {}", text(503), text(504))
                            }
                            503 if timeout && wait_status == 503 => text(504).to_string(),
                            _ => text(status).to_string(),
                        };
                        json!({"description": description,
                            "content": {"application/problem+json": {"schema": {"$ref": "#/components/schemas/FailureProblem"}}}})
                    };
                    responses.insert(key, response);
                }
                document.insert("responses".into(), Value::Object(responses));
                path_item[method] = Value::Object(document);
            }
        }
        components.extend(bundle::components(contract));
        let guides = if self.level() == "L2" {
            "; the guides are the operations skills.list and skills.get"
        } else {
            ""
        };
        let mut document = json!({
            "openapi": "3.2.1",
            "info": {
                "title": self.tool,
                "version": self.tool_version,
                "description": format!("{} over HTTP: operations under /{surface}. The operation schema describes every collection, operation, argument and error{guides}.", self.tool),
                "x-atip": {"contract": CONTRACT, "contractVersion": minor, "surface": surface, "level": self.level()},
            },
            "paths": paths,
            "components": {"schemas": components},
        });
        bundle::mark_unions(&mut document);
        document
    }
}

/// Every `#/schemas/X` of a schema rewritten by `target`.
fn rewrite_refs(schema: &mut Value, target: &dyn Fn(&str) -> String) {
    walk_schemas_mut(schema, &mut |node| {
        if let Some(Value::String(reference)) = node.get_mut("$ref")
            && let Some(name) = reference.strip_prefix("#/schemas/")
        {
            *reference = target(name);
        }
    });
}

/// The body schema of an HTTP request (ATIP-0052 1.1): `Input` without the path, query and header arguments
/// (`id` only on an operation on an item), its references rewritten by `target`.
fn body_input(input: &Value, item: bool, target: &dyn Fn(&str) -> String) -> Value {
    let mut body = input.clone();
    let travels = |name: &str| !(BODYLESS.contains(&name) && (name != "id" || item));
    if let Some(object) = body.as_object_mut() {
        if let Some(properties) = object.get_mut("properties").and_then(Value::as_object_mut) {
            properties.retain(|name, _| travels(name));
        }
        let required: Vec<Value> = list(object.get("required").unwrap_or(&Value::Null))
            .iter()
            .filter(|name| name.as_str().is_some_and(travels))
            .cloned()
            .collect();
        if required.is_empty() {
            object.remove("required");
        } else {
            object.insert("required".into(), Value::Array(required));
        }
    }
    rewrite_refs(&mut body, target);
    body
}

/// The members every `error` has, as the derived surfaces state them.
pub fn error_fragment() -> Value {
    json!({"type": "object", "required": ["code", "message", "retryable", "refused"],
        "properties": {"code": {"type": "string"}, "message": {"type": "string"}, "retryable": {"type": "boolean"},
            "refused": {"type": "boolean"}}})
}

/// The members every `meta` has, as the derived surfaces state them.
pub fn meta_fragment() -> Value {
    json!({"type": "object", "required": ["contract", "contractVersion", "schemaVersion", "tool", "toolVersion"],
        "properties": {"contract": {"const": CONTRACT}, "contractVersion": {"type": "string"},
            "schemaVersion": {"type": "string"}, "tool": {"type": "string"}, "toolVersion": {"type": "string"}}})
}

/// `<operation>.StreamItem`: `oneOf` the start line, an event and the end line (ATIP-0052 1.1); the arms are titled, so a
/// generator names them.
fn stream_item(event_ref: &str, result_ref: &str) -> Value {
    json!({"oneOf": [
        {"title": "Start", "type": "object", "required": ["type", "contract", "contractVersion", "tool", "toolVersion", "operation", "schemaVersion"],
            "properties": {"type": {"const": "start"}, "contract": {"const": CONTRACT}, "contractVersion": {"type": "string"},
                "tool": {"type": "string"}, "toolVersion": {"type": "string"}, "operation": {"type": "string"},
                "schemaVersion": {"type": "string"}, "output": {"type": "string"}}},
        {
            "title": "Event",
            "type": "object",
            "required": ["type", "data"],
            "properties": {
                "type": {"const": "event"},
                "id": {"type": "string", "minLength": 1, "pattern": "^[^\\r\\n\\u0000]+$"},
                "data": {"$ref": event_ref}
            }
        },
        {"title": "End", "type": "object", "required": ["type", "result"], "properties": {"type": {"const": "end"},
            "result": {"type": "object", "required": ["ok", "meta"], "properties": {"ok": {"type": "boolean"},
                "data": {"$ref": result_ref}, "error": error_fragment(), "meta": meta_fragment()}}}},
    ]})
}

/// The schema of a success's `data`: the one report output's, or a `oneOf` of them.
fn data_schema(operation: &Value, target: &dyn Fn(&str) -> String) -> Value {
    let refs: Vec<Value> = data_refs(operation)
        .into_iter()
        .map(|name| json!({ "$ref": target(name) }))
        .collect();
    match <[Value; 1]>::try_from(refs) {
        Ok([one]) => one,
        Err(refs) => json!({ "oneOf": refs }),
    }
}
