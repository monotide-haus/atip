//! The HTTP routes, methods and failure statuses of an operation.

use std::collections::BTreeSet;

use serde_json::{Value, json};

use super::Catalog;
use super::arguments::{is_required, list, name_of};
use super::reserved::implied_codes;
use crate::id;
use crate::outcome::code_statuses;
use crate::step::CONTROL_ARGUMENTS;

/// The arguments that never travel in an HTTP body (ATIP-0037 Table T2): the six control arguments, `id`, `parent`
/// and `idempotencyKey`. On `create` and a collection action `id` is a body argument ([`Catalog::body_arguments`]).
pub const BODYLESS: [&str; 9] = [
    "commit",
    "planDigest",
    "limit",
    "cursor",
    "all",
    "fields",
    "id",
    "parent",
    "idempotencyKey",
];

/// One segment of an HTTP route (ATIP-0037 1.2): a literal word, or the place of `id` or `parent`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RouteSegment<'c> {
    Literal(&'c str),
    Id,
    Parent,
}

impl RouteSegment<'_> {
    /// The segment in a path template: the word, or `{id}`, `{parent}`.
    pub fn template(&self) -> &str {
        match self {
            RouteSegment::Literal(word) => word,
            RouteSegment::Id => "{id}",
            RouteSegment::Parent => "{parent}",
        }
    }
}

/// The HTTP methods in the order of `Allow`.
pub const METHOD_ORDER: [&str; 7] = ["GET", "HEAD", "QUERY", "POST", "PATCH", "DELETE", "OPTIONS"];

impl Catalog {
    /// The URL path segments of an operation's route after `{base}` (ATIP-0037 1.2, 4 step 2): the surface, then
    /// a root verb, or `[{parent collection}/{parent}/]{collection}[/{id}][/{verb}]`.
    pub fn route<'c>(&'c self, operation: &'c Value) -> Vec<RouteSegment<'c>> {
        let id = operation["operation"].as_str().unwrap_or_default();
        let mut segments = vec![RouteSegment::Literal(self.surface())];
        let (collection, verb) = id::split(id);
        let Some(collection) = collection else {
            segments.push(RouteSegment::Literal(verb));
            return segments;
        };
        if let Some(parent) = self
            .collections
            .get(collection)
            .and_then(|document| document["parent"].as_str())
        {
            segments.push(RouteSegment::Literal(parent));
            segments.push(RouteSegment::Parent);
        }
        segments.push(RouteSegment::Literal(collection));
        if self.is_item_operation(operation) {
            segments.push(RouteSegment::Id);
        }
        if !id::is_standard_verb(verb) {
            segments.push(RouteSegment::Literal(verb));
        }
        segments
    }

    /// The path template of an operation's route under `{base}`: `/v1/members/{id}/tag`.
    pub fn route_template(&self, operation: &Value) -> String {
        self.route(operation)
            .iter()
            .map(|segment| format!("/{}", segment.template()))
            .collect()
    }

    /// The arguments of an operation that travel in the JSON body on HTTP (ATIP-0037 Table T2): every argument but the control
    /// arguments, `parent`, `idempotencyKey`, and `id` on an operation on an item.
    pub fn body_arguments(&self, operation: &Value) -> Vec<Value> {
        let item = self.is_item_operation(operation);
        self.full_arguments(operation)
            .into_iter()
            .filter(|argument| {
                let name = name_of(argument);
                !(CONTROL_ARGUMENTS.contains(&name)
                    || name == "parent"
                    || name == "idempotencyKey"
                    || (name == "id" && item))
            })
            .collect()
    }

    /// The HTTP methods an operation's route takes (ATIP-0037 1.2, 2.2), in the order of `Allow`: a `read`
    /// operation takes `GET` and `HEAD` unless a body argument is required and `QUERY` when it has a body argument;
    /// `update` is `PATCH`, `delete` is `DELETE`, any other `write` or `destructive` operation `POST`.
    pub fn methods(&self, operation: &Value) -> Vec<&'static str> {
        let id = operation["operation"].as_str().unwrap_or_default();
        if operation["effect"] == json!("read") {
            let body = self.body_arguments(operation);
            let mut methods = Vec::new();
            if !body.iter().any(is_required) {
                methods.extend(["GET", "HEAD"]);
            }
            if !body.is_empty() {
                methods.push("QUERY");
            }
            return methods;
        }
        vec![match id::split(id).1 {
            "update" => "PATCH",
            "delete" => "DELETE",
            _ => "POST",
        }]
    }

    /// The codes an operation's route answers with as failures: its declared codes and its implied ones, the CLI-only
    /// `INPUT_CONFLICT` and `BATCH_INCOMPLETE` excepted.
    pub(crate) fn route_codes<'a>(&self, operation: &'a Value) -> impl Iterator<Item = &'a str> {
        let arguments = self.full_arguments(operation);
        let implied = implied_codes(operation, &arguments)
            .into_iter()
            .filter(|code| !matches!(*code, "INPUT_CONFLICT" | "BATCH_INCOMPLETE"));
        list(&operation["errors"])
            .iter()
            .filter_map(Value::as_str)
            .chain(implied)
    }

    /// The HTTP statuses an operation's failures map to (ATIP-0052 1.1, ATIP-0014 Table T3): those of
    /// its declared and implied codes (`INPUT_CONFLICT` and `BATCH_INCOMPLETE` excepted), and `415` for a method with a
    /// body, ascending.
    pub fn failure_statuses(&self, operation: &Value, has_body: bool) -> Vec<u16> {
        let item = self.is_item_operation(operation);
        let mut statuses: BTreeSet<u16> = BTreeSet::new();
        for code in self.route_codes(operation) {
            let verdict = self
                .error_entry(code)
                .is_some_and(|entry| entry["verdict"] == json!(true));
            statuses.extend(code_statuses(code, verdict, item));
        }
        if has_body {
            statuses.insert(415);
        }
        statuses.into_iter().collect()
    }
}
