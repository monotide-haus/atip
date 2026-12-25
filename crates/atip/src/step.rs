//! Steps (ATIP-0021 1.1) and their rendering on each binding (ATIP-0034 Table T9, ATIP-0037 Table T9, ATIP-0040 Table T9).
//!
//! A [`Step`] is a transport-free invocation `{operation, arguments, reason?}`: what `meta.next` lists and what an
//! `error.hint` names. It never holds a command line, a URL or another binding's syntax (ATIP-0021 3.1); a caller renders it
//! with the binding's rule:
//!
//! - CLI ([`Step::to_argv`], ATIP-0034 4): the words of the id, each control argument as its flag in a fixed order,
//!   the other arguments as `--input=<compact JSON>`, then `--json`; no catalog needed;
//! - HTTP ([`Step::to_http`], ATIP-0037 4): from the catalog tree, the route with `parent` and an item's `id` as
//!   path segments, the control arguments in the query string, `idempotencyKey` as the `Idempotency-Key` header, the rest
//!   as the JSON body of `GET`/`QUERY` (a read), `POST`, `PATCH` (`update`) or `DELETE` (`delete`, no body); a `parent` or
//!   an item `id` that the path cannot carry is refused before anything is sent;
//! - MCP ([`Step::to_mcp`]): `tools/call` of the tool of the operation's effect ([`crate::mcp::tool_name`]), whose
//!   `arguments` are `{operation, arguments}`.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use crate::catalog::{Catalog, RouteSegment};
use crate::id;

/// The six control arguments (ATIP-0019 4.2), in the order a CLI rendering gives their flags (ATIP-0034 4) and an HTTP
/// rendering their query parameters (ATIP-0037 4).
pub const CONTROL_ARGUMENTS: [&str; 6] =
    ["commit", "planDigest", "limit", "cursor", "all", "fields"];

/// Whether `name` is one of the six control arguments, which select a view or authorise a commit and are given on the
/// CLI only as flags.
pub fn is_control(name: &str) -> bool {
    CONTROL_ARGUMENTS.contains(&name)
}

/// A runnable step: an operation of the catalog and an input document that validates against its `Input` and
/// constraints, so that a caller can run it as it stands (ATIP-0021 1.1).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Step {
    pub operation: String,
    pub arguments: Map<String, Value>,
    /// One short description of why to run this step.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
    /// The tool's own members (`x-<tool>`).
    #[serde(flatten)]
    pub extensions: BTreeMap<String, Value>,
}

/// An HTTP request a step renders to (ATIP-0037 4).
#[derive(Debug, Clone, PartialEq)]
pub struct HttpRequest {
    /// `GET`, `QUERY`, `POST`, `PATCH` or `DELETE`.
    pub method: &'static str,
    /// The path under the deployment's base, each segment percent-encoded, then `?` and the query string when the step
    /// has control arguments.
    pub path: String,
    /// The value of the `Idempotency-Key` header: the key as an RFC 9651 Structured Field String.
    pub idempotency_key: Option<String>,
    /// The JSON body, with `Content-Type: application/json`; `None` for `GET` and `DELETE`.
    pub body: Option<Value>,
}

/// Why a step does not render to an HTTP request (ATIP-0037 4 steps 1 and 5).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RenderError {
    /// The operation is not in the catalog.
    UnknownOperation(String),
    /// `id` or `parent` is missing, is no string, breaks `^[A-Za-z0-9._~:@-]+$`, is `.` or `..`, or is the verb of an
    /// action on its collection (ATIP-0018 1.3 R2, 1.4): the argument's name.
    PathArgument(&'static str),
    /// A `delete` has an argument that neither its path, its query string nor its headers carry, and a `DELETE` has no body
    /// (ATIP-0018 1.5, ATIP-0037 4 step 5): the argument's name.
    BodyArgument(String),
}

impl std::fmt::Display for RenderError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            RenderError::UnknownOperation(operation) => {
                write!(f, "{operation} is no operation of the catalog")
            }
            RenderError::PathArgument(name) => write!(
                f,
                "{name} cannot be a path segment: it is missing, breaks ^[A-Za-z0-9._~:@-]+$, is . or .., or is the verb of a collection action"
            ),
            RenderError::BodyArgument(name) => {
                write!(
                    f,
                    "{name} has no place in a DELETE request, which has no body"
                )
            }
        }
    }
}

impl std::error::Error for RenderError {}

/// Whether `value` matches the pattern of `id` and `parent`, `^[A-Za-z0-9._~:@-]+$` (ATIP-0018 1.4). The one place the
/// crate states the character set.
pub fn matches_id_pattern(value: &str) -> bool {
    !value.is_empty()
        && value.bytes().all(|byte| {
            byte.is_ascii_alphanumeric() || matches!(byte, b'.' | b'_' | b'~' | b':' | b'@' | b'-')
        })
}

/// Whether `value` may stand as an `id` or `parent` (ATIP-0018 1.4): the pattern, and neither `.` nor `..`.
pub fn is_identifier(value: &str) -> bool {
    value != "." && value != ".." && matches_id_pattern(value)
}

/// A string percent-encoded as ECMAScript's `encodeURIComponent` does: every byte of its UTF-8 but `A-Z a-z 0-9` and
/// `- _ . ! ~ * ' ( )` as `%XX`.
pub fn encode_component(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for byte in text.bytes() {
        if byte.is_ascii_alphanumeric()
            || matches!(
                byte,
                b'-' | b'_' | b'.' | b'!' | b'~' | b'*' | b'\'' | b'(' | b')'
            )
        {
            out.push(char::from(byte));
        } else {
            out.push_str(&format!("%{byte:02X}"));
        }
    }
    out
}

/// A path segment: `encode_component` but for `:` and `@`, which RFC 3986 3.3 allows in a segment (`pchar`) and which the
/// pattern of `id` and `parent` admits (ATIP-0018 1.4), so an `id` travels as it is written.
pub fn encode_segment(text: &str) -> String {
    encode_component(text)
        .replace("%3A", ":")
        .replace("%40", "@")
}

/// A string as an RFC 9651 Structured Field String: in double quotes, `\` and `"` escaped.
pub fn sf_string(text: &str) -> String {
    let mut out = String::with_capacity(text.len() + 2);
    out.push('"');
    for c in text.chars() {
        if matches!(c, '\\' | '"') {
            out.push('\\');
        }
        out.push(c);
    }
    out.push('"');
    out
}

impl Step {
    /// A step that calls `operation` with `arguments`.
    pub fn new(operation: impl Into<String>, arguments: Map<String, Value>) -> Step {
        Step {
            operation: operation.into(),
            arguments,
            reason: None,
            extensions: BTreeMap::new(),
        }
    }

    /// The same step with the one-line reason to run it.
    pub fn reason(mut self, reason: impl Into<String>) -> Step {
        self.reason = Some(reason.into());
        self
    }

    /// The same step with the argument `name` set to `value`.
    pub fn with(mut self, name: impl Into<String>, value: impl Into<Value>) -> Step {
        self.arguments.insert(name.into(), value.into());
        self
    }

    /// The argv words after the tool name (ATIP-0034 4, Table T9): the words of the id; `commit: true` as
    /// `--commit`, `planDigest` as `--plan-digest=<v>`, `limit` as `--limit=<n>`, `cursor` as `--cursor=<v>`,
    /// `all: true` as `--all` and `fields` as `--fields=<a>,<b>`, in that order; the other arguments (`id` and `parent`
    /// among them), when there are any, as `--input=<compact JSON>`; then `--json`. A control argument that is `false`
    /// gives no flag.
    pub fn to_argv(&self) -> Vec<String> {
        let mut argv: Vec<String> = id::words(&self.operation).map(str::to_string).collect();
        for name in CONTROL_ARGUMENTS {
            let Some(value) = self.arguments.get(name) else {
                continue;
            };
            let flag = id::flag_name(name);
            match value {
                Value::Bool(true) => argv.push(format!("--{flag}")),
                Value::Bool(false) => {}
                Value::Array(items) => {
                    let joined: Vec<String> = items.iter().map(word_of).collect();
                    argv.push(format!("--{flag}={}", joined.join(",")));
                }
                other => argv.push(format!("--{flag}={}", word_of(other))),
            }
        }
        let rest: Map<String, Value> = self
            .arguments
            .iter()
            .filter(|(name, _)| !is_control(name))
            .map(|(name, value)| (name.clone(), value.clone()))
            .collect();
        if !rest.is_empty() {
            argv.push(format!("--input={}", Value::Object(rest)));
        }
        argv.push("--json".to_string());
        argv
    }

    /// The HTTP request under the deployment prefix `base` (ATIP-0037 4, Table T9), folded from the catalog tree.
    ///
    /// # Errors
    /// [`RenderError`] when the operation is unknown or an `id` or `parent` the path carries breaks ATIP-0018 1.4 or R2:
    /// such a step is never sent.
    pub fn to_http(&self, catalog: &Catalog, base: &str) -> Result<HttpRequest, RenderError> {
        let operation = catalog
            .operation(&self.operation)
            .ok_or_else(|| RenderError::UnknownOperation(self.operation.clone()))?;
        let item = catalog.is_item_operation(operation);
        let collection = id::split(&self.operation).0;
        let parent_collection = collection
            .and_then(|name| catalog.collections.get(name))
            .and_then(|document| document["parent"].as_str());
        let mut path = base.to_string();
        for segment in catalog.route(operation) {
            let (name, scope) = match segment {
                RouteSegment::Literal(word) => {
                    path.push('/');
                    path.push_str(&encode_segment(word));
                    continue;
                }
                RouteSegment::Id => ("id", collection),
                RouteSegment::Parent => ("parent", parent_collection),
            };
            let value = self
                .arguments
                .get(name)
                .and_then(Value::as_str)
                .filter(|value| is_identifier(value))
                .filter(|value| {
                    !scope
                        .is_some_and(|scope| catalog.collection_action_verbs(scope).contains(value))
                })
                .ok_or(RenderError::PathArgument(name))?;
            path.push('/');
            path.push_str(&encode_segment(value));
        }
        let mut query: Vec<String> = Vec::new();
        for name in CONTROL_ARGUMENTS {
            let Some(value) = self.arguments.get(name) else {
                continue;
            };
            let text = match value {
                Value::Array(items) => items
                    .iter()
                    .map(|item| encode_component(&word_of(item)))
                    .collect::<Vec<_>>()
                    .join(","),
                other => encode_component(&word_of(other)),
            };
            query.push(format!("{name}={text}"));
        }
        if !query.is_empty() {
            path.push('?');
            path.push_str(&query.join("&"));
        }
        let body: Map<String, Value> = self
            .arguments
            .iter()
            .filter(|(name, _)| {
                !(is_control(name)
                    || *name == "parent"
                    || *name == "idempotencyKey"
                    || (*name == "id" && item))
            })
            .map(|(name, value)| (name.clone(), value.clone()))
            .collect();
        let method = if operation["effect"] == "read" {
            if body.is_empty() { "GET" } else { "QUERY" }
        } else {
            match id::split(&self.operation).1 {
                "update" => "PATCH",
                "delete" => "DELETE",
                _ => "POST",
            }
        };
        if method == "DELETE"
            && let Some(name) = body.keys().next()
        {
            return Err(RenderError::BodyArgument(name.clone()));
        }
        Ok(HttpRequest {
            method,
            path,
            idempotency_key: self
                .arguments
                .get("idempotencyKey")
                .and_then(Value::as_str)
                .map(sf_string),
            body: (!matches!(method, "GET" | "DELETE")).then_some(Value::Object(body)),
        })
    }

    /// The `params` of the MCP `tools/call` request: `{name, arguments: {operation, arguments}}`, `name` the tool of the
    /// target operation's `effect` ([`crate::mcp::tool_name`]), which the caller reads from the catalog.
    pub fn to_mcp(&self, effect: crate::doc::Effect) -> Value {
        let mut inner = Map::new();
        inner.insert(
            "operation".to_string(),
            Value::String(self.operation.clone()),
        );
        inner.insert(
            "arguments".to_string(),
            Value::Object(self.arguments.clone()),
        );
        let mut params = Map::new();
        params.insert(
            "name".to_string(),
            Value::String(crate::mcp::tool_name(effect).to_string()),
        );
        params.insert("arguments".to_string(), Value::Object(inner));
        Value::Object(params)
    }
}

/// A control argument's value as one word: a string as it is, any other value as its JSON text.
fn word_of(value: &Value) -> String {
    match value {
        Value::String(text) => text.clone(),
        other => other.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;
    #[cfg(feature = "validate")]
    use crate::schema::Shape;
    #[cfg(feature = "validate")]
    use crate::schema::drift::holds;

    #[test]
    fn the_id_pattern_admits_colon_and_at_and_no_other_delimiter() {
        for value in [
            "a",
            "sha256:9f2c1ab4",
            "name@1.0",
            "team:core@1.0",
            "A.b_c~d-e",
            ".",
        ] {
            assert!(matches_id_pattern(value), "{value}");
        }
        for value in ["", "a#b", "a/b", "a b", "a%3Ab", "a?b", "a=b", "é"] {
            assert!(!matches_id_pattern(value), "{value}");
        }
        assert!(is_identifier("sha256:9f2c1ab4") && !is_identifier(".") && !is_identifier(".."));
    }

    fn step(value: Value) -> Step {
        serde_json::from_value(value).expect("a step")
    }

    /// A catalog of `members` (`get`, `create`, `delete`, `tag` on an item, `select` on the collection, with an
    /// idempotency key on `create`) and `comments` under `pages`.
    fn catalog() -> Catalog {
        let mut catalog = Catalog::new("acme", "1.0.0");
        let entry = |id: &str, effect: &str, on: Option<&str>| {
            let mut entry = json!({"operation": id, "summary": "s", "effect": effect});
            if let Some(on) = on {
                entry["on"] = json!(on);
            }
            entry
        };
        let entries = [
            entry("comments.list", "read", None),
            entry("members.create", "write", None),
            entry("members.delete", "destructive", None),
            entry("members.get", "read", None),
            entry("members.select", "read", Some("collection")),
            entry("members.tag", "write", Some("item")),
            entry("pages.recent", "read", Some("collection")),
        ];
        catalog.insert(json!({"kind": "tree", "binding": "http", "level": "L2", "surface": "v1",
            "collections": [{"collection": "members", "summary": "m"}, {"collection": "pages", "summary": "p"},
                {"collection": "comments", "summary": "c", "parent": "pages"}],
            "operations": entries}));
        for (name, parent) in [
            ("members", None),
            ("pages", None),
            ("comments", Some("pages")),
        ] {
            let mut document = json!({"kind": "collection", "collection": name, "summary": "s",
                "operations": entries.iter().filter(|entry| entry["operation"].as_str().is_some_and(|id| id.starts_with(&format!("{name}.")))).collect::<Vec<_>>()});
            if let Some(parent) = parent {
                document["parent"] = json!(parent);
            }
            catalog.insert(document);
        }
        for entry in &entries {
            let mut document = entry.clone();
            document["kind"] = json!("operation");
            catalog.insert(document);
        }
        catalog
    }

    #[test]
    fn a_step_renders_to_argv_with_controls_as_flags_and_the_rest_as_input() {
        let commit = step(
            json!({"operation": "members.purge", "arguments": {"team": "core", "before": "2020-01-01",
            "commit": true, "planDigest": "sha256:9f2c"}}),
        );
        assert_eq!(
            commit.to_argv(),
            [
                "members",
                "purge",
                "--commit",
                "--plan-digest=sha256:9f2c",
                r#"--input={"before":"2020-01-01","team":"core"}"#,
                "--json"
            ]
        );
        let page = step(
            json!({"operation": "members.list", "arguments": {"team": "core", "limit": 2,
            "fields": ["profile.name", "owners[].email"], "cursor": "bWVt", "all": false}}),
        );
        assert_eq!(
            page.to_argv(),
            [
                "members",
                "list",
                "--limit=2",
                "--cursor=bWVt",
                "--fields=profile.name,owners[].email",
                r#"--input={"team":"core"}"#,
                "--json"
            ]
        );
        assert_eq!(
            step(json!({"operation": "schema", "arguments": {}})).to_argv(),
            ["schema", "--json"]
        );
    }

    #[test]
    fn a_step_renders_to_an_http_request_folded_from_the_catalog() {
        let catalog = catalog();
        let tag =
            step(json!({"operation": "members.tag", "arguments": {"id": "41", "tag": "oncall"}}));
        let request = tag.to_http(&catalog, "/api").expect("renders");
        assert_eq!(
            (request.method, request.path.as_str()),
            ("POST", "/api/v1/members/41/tag")
        );
        assert_eq!(request.body, Some(json!({"tag": "oncall"})));
        let get = step(
            json!({"operation": "members.get", "arguments": {"id": "a.b_c~d", "fields": ["name", "x,y"]}}),
        );
        let request = get.to_http(&catalog, "").expect("renders");
        assert_eq!(request.path, "/v1/members/a.b_c~d?fields=name,x%2Cy");
        assert_eq!((request.method, request.body), ("GET", None));
        let delete = step(
            json!({"operation": "members.delete", "arguments": {"id": "41", "commit": true,
            "planDigest": "sha256:9f2c", "idempotencyKey": "k\"7"}}),
        );
        let request = delete.to_http(&catalog, "").expect("renders");
        assert_eq!(
            (
                request.method,
                request.path.as_str(),
                request.idempotency_key.as_deref()
            ),
            (
                "DELETE",
                "/v1/members/41?commit=true&planDigest=sha256%3A9f2c",
                Some(r#""k\"7""#)
            )
        );
        let select = step(json!({"operation": "members.select", "arguments": {"tag": ["a"]}}));
        let request = select.to_http(&catalog, "").expect("renders");
        assert_eq!(
            (request.method, request.path.as_str()),
            ("QUERY", "/v1/members/select")
        );
        let comments = step(json!({"operation": "comments.list", "arguments": {"parent": "7"}}));
        assert_eq!(
            comments.to_http(&catalog, "").expect("renders").path,
            "/v1/pages/7/comments"
        );
    }

    #[test]
    fn id_leaves_the_body_only_on_an_operation_on_an_item() {
        let catalog = catalog();
        let create = step(
            json!({"operation": "members.create", "arguments": {"id": "41", "name": "Ada",
            "idempotencyKey": "k-7"}}),
        );
        let request = create.to_http(&catalog, "").expect("renders");
        assert_eq!(
            (request.method, request.path.as_str()),
            ("POST", "/v1/members")
        );
        assert_eq!(request.body, Some(json!({"id": "41", "name": "Ada"})));
        assert_eq!(request.idempotency_key.as_deref(), Some("\"k-7\""));
    }

    #[test]
    fn a_path_argument_the_path_cannot_carry_is_refused_before_sending() {
        let catalog = catalog();
        for id in [".", "..", "", "a/b", "select"] {
            let get = step(json!({"operation": "members.get", "arguments": {"id": id}}));
            assert_eq!(
                get.to_http(&catalog, ""),
                Err(RenderError::PathArgument("id")),
                "{id}"
            );
        }
        let comments =
            step(json!({"operation": "comments.list", "arguments": {"parent": "recent"}}));
        assert_eq!(
            comments.to_http(&catalog, ""),
            Err(RenderError::PathArgument("parent"))
        );
        step(json!({"operation": "members.get", "arguments": {}}))
            .to_http(&catalog, "")
            .unwrap_err();
    }

    #[test]
    fn a_delete_drops_no_argument_its_request_cannot_carry() {
        let delete =
            step(json!({"operation": "members.delete", "arguments": {"id": "41", "why": "left"}}));
        assert_eq!(
            delete.to_http(&catalog(), ""),
            Err(RenderError::BodyArgument("why".to_string()))
        );
    }

    #[test]
    fn a_step_renders_to_a_call_of_its_effect_s_tool() {
        let wait =
            step(json!({"operation": "deploys.get", "arguments": {"id": "d-7f3a", "wait": true}}));
        assert_eq!(
            wait.to_mcp(crate::doc::Effect::Read),
            json!({"name": "read", "arguments": {"operation": "deploys.get",
                "arguments": {"id": "d-7f3a", "wait": true}}})
        );
    }

    #[cfg(feature = "validate")]
    #[test]
    fn a_step_writes_the_members_of_its_schema_and_reads_them_back() {
        let empty = Step {
            operation: String::new(),
            arguments: Map::new(),
            reason: None,
            extensions: BTreeMap::new(),
        };
        holds(
            "Step",
            (Shape::Step, ""),
            &Step {
                operation: "members.get".to_string(),
                arguments: Map::from_iter([("id".to_string(), json!("41"))]),
                reason: Some("Read the member.".to_string()),
                extensions: BTreeMap::from([("x-acme".to_string(), json!(1))]),
            },
            &empty,
            &[],
        );
        let read: Step = serde_json::from_value(serde_json::to_value(&empty).expect("JSON"))
            .expect("a step reads");
        assert_eq!(read, empty);
    }
}
