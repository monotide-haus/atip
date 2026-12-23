//! The HTTP binding's request processing and answer framing, free of any server (ATIP-0037 Tables T1 and T2, ATIP-0038 Table T10, ATIP-0014 to ATIP-0017, ATIP-0022 1.1, ATIP-0025 2.1, ATIP-0046, ATIP-0049 to ATIP-0052).
//!
//! A server reads the head of a request, checks its credential (ATIP-0038 Table T10 step 1, the deployment's own concern:
//! [`Refusal::unauthenticated`] with `INVALID`, `EXPIRED` or `REPLAYED`), and then:
//!
//! 1. [`frame`] (steps 2 to 9): resolves the path over the catalog's routes ([`resolve`], ATIP-0037 1.3: each segment
//!    percent-decoded once, no dot-segment reduction, an empty or non-UTF-8 segment matching nothing, a literal winning
//!    over an `id`), the caller the route requires, the method ([`Framed::Options`] answers `OPTIONS`), the body
//!    presence and media type, the control arguments of the query string (ATIP-0037 3.1), the `Idempotency-Key` Structured Field
//!    String (ATIP-0049 1.1), and a declared `Content-Length` over `input.maxBytes`;
//! 2. the server reads the body of a [`Call`] to at most [`Call::read_limit`] bytes (`input.maxBytes + 1`, ATIP-0038 2), and
//!    [`Call::assemble`] (steps 9 to 11) refuses a body over the bound, one that is not a JSON object, and a body member
//!    that has another carrier (ATIP-0037 3.2), and assembles the input document: the path arguments, the control arguments,
//!    `idempotencyKey` and the body;
//! 3. the operation validates it ([`crate::input::document`]) and runs; [`respond`] frames its envelope (status, headers,
//!    problem details) and [`Refusal::respond`] a refusal of any step.
//!
//! The discovery routes (ATIP-0015 2.1, ATIP-0052 1) are [`Framed::Discovery`]; [`discovery`] answers them.

use serde_json::{json, Map, Value};

use crate::catalog::{Catalog, RouteSegment, METHOD_ORDER};
use crate::envelope::{line, Envelope, Meta};
use crate::error::Error;
use crate::fields::split_list;
use crate::id;
use crate::jcs;
use crate::outcome::failure_status;
use crate::step::{is_control, Step};

/// The media type of every success that is not a stream, and of a request body (ATIP-0037 3.3, ATIP-0014 1.1).
pub const JSON: &str = "application/json";
/// The media type of every failure (ATIP-0015 1.1, RFC 9457).
pub const PROBLEM_JSON: &str = "application/problem+json";
/// The media type of a stream (ATIP-0050 1.1).
pub const EVENT_STREAM: &str = "text/event-stream";
/// The media type of `/.well-known/api-catalog` (RFC 9727).
pub const LINKSET_JSON: &str = "application/linkset+json";

/// A path segment percent-decoded once (ATIP-0037 1.3); `None` when it is empty, holds a `%` not followed by two hex
/// digits, or decodes to bytes that are not UTF-8: such a segment matches nothing.
pub fn decode_segment(segment: &str) -> Option<String> {
    if segment.is_empty() {
        return None;
    }
    percent_decode(segment)
}

/// `text` percent-decoded once (RFC 3986): a `+` stays a plus sign; `None` for a malformed escape or bytes that are not
/// UTF-8.
pub fn percent_decode(text: &str) -> Option<String> {
    let bytes = text.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut at = 0;
    while at < bytes.len() {
        if bytes[at] == b'%' {
            let hex = bytes.get(at + 1..at + 3)?;
            let high = char::from(hex[0]).to_digit(16)?;
            let low = char::from(hex[1]).to_digit(16)?;
            out.push(u8::try_from(high * 16 + low).ok()?);
            at += 3;
        } else {
            out.push(bytes[at]);
            at += 1;
        }
    }
    String::from_utf8(out).ok()
}

/// The operations one route serves (ATIP-0037 1.2): every operation whose path template is the route's, one per
/// method, with the `id` and `parent` the path holds.
#[derive(Debug, Clone, PartialEq)]
pub struct Route<'c> {
    pub operations: Vec<&'c Value>,
    pub id: Option<String>,
    pub parent: Option<String>,
}

impl<'c> Route<'c> {
    /// The methods the route takes, in the order of `Allow`, `OPTIONS` last.
    pub fn methods(&self, catalog: &Catalog) -> Vec<&'static str> {
        let mut held: Vec<&'static str> = self
            .operations
            .iter()
            .flat_map(|operation| catalog.methods(operation))
            .collect();
        held.push("OPTIONS");
        METHOD_ORDER
            .into_iter()
            .filter(|method| held.contains(method))
            .collect()
    }

    /// Whether the route takes `QUERY`: every response of it carries `Accept-Query` (ATIP-0037 2.2).
    pub fn accepts_query(&self, catalog: &Catalog) -> bool {
        self.methods(catalog).contains(&"QUERY")
    }

    /// The operation `method` selects (`HEAD` the one of `GET`).
    pub fn operation(&self, catalog: &Catalog, method: &str) -> Option<&'c Value> {
        let method = if method == "HEAD" { "GET" } else { method };
        self.operations
            .iter()
            .copied()
            .find(|operation| catalog.methods(operation).contains(&method))
    }
}

/// What a request path names (ATIP-0037 1.3, ATIP-0015 2.1, ATIP-0052 1).
#[derive(Debug, Clone, PartialEq)]
pub enum Target<'c> {
    /// Bare `{base}` or `{base}/{surface}`: `OPERATION_REQUIRED`.
    Required,
    /// A path no route matches: `OPERATION_NOT_FOUND`, with the deepest collection the path resolved (its operations are
    /// `expected`), `None` when none did.
    NotFound(Option<String>),
    /// An operation route.
    Route(Route<'c>),
    /// `{base}/{surface}/openapi.json`.
    OpenApi,
    /// `/.well-known/api-catalog`.
    ApiCatalog,
    /// `{base}/{surface}/schema/errors/{CODE}`.
    ErrorEntry(String),
}

/// What `path` (without its query string) names under `base` (a prefix without a trailing `/`, possibly empty) in an HTTP
/// catalog (ATIP-0037 1.3): after `/{surface}`, each segment percent-decoded once and matched from left to right,
/// a literal winning over an `id`; no dot-segment reduction, so a `.` or `..` that reaches the server is an `id` or
/// `parent` value, which the operation refuses (ATIP-0018 1.4).
pub fn resolve<'c>(catalog: &'c Catalog, base: &str, path: &str) -> Target<'c> {
    if path == "/.well-known/api-catalog" {
        return Target::ApiCatalog;
    }
    let Some(rest) = path.strip_prefix(base) else {
        return Target::NotFound(None);
    };
    let surface = catalog.surface();
    let parts: Vec<&str> = match rest.strip_prefix('/') {
        None if rest.is_empty() => return Target::Required,
        None => return Target::NotFound(None),
        Some(rest) => rest.split('/').collect(),
    };
    match parts.as_slice() {
        [""] => return Target::Required,
        [first] | [first, ""] if *first == surface => return Target::Required,
        [first, ..] if *first == surface => {}
        _ => return Target::NotFound(None),
    }
    let mut segments = Vec::with_capacity(parts.len() - 1);
    for part in &parts[1..] {
        match decode_segment(part) {
            Some(segment) => segments.push(segment),
            None => return Target::NotFound(deepest_collection(catalog, &parts[1..])),
        }
    }
    match segments.as_slice() {
        [only] if only == "openapi.json" => return Target::OpenApi,
        [schema, errors, code] if schema == "schema" && errors == "errors" => {
            return Target::ErrorEntry(code.clone())
        }
        _ => {}
    }
    let mut best: Option<(usize, Route<'c>)> = None;
    for id in catalog.operation_ids() {
        let Some(operation) = catalog.operation(id) else {
            continue;
        };
        let pattern = catalog.route(operation);
        if pattern.len() != segments.len() + 1 {
            continue;
        }
        let (mut literals, mut item, mut parent) = (0, None, None);
        let matched = pattern[1..]
            .iter()
            .zip(&segments)
            .all(|(want, have)| match want {
                RouteSegment::Literal(word) => {
                    literals += 1;
                    *word == have.as_str()
                }
                RouteSegment::Id => {
                    item = Some(have.clone());
                    true
                }
                RouteSegment::Parent => {
                    parent = Some(have.clone());
                    true
                }
            });
        if !matched {
            continue;
        }
        match &mut best {
            Some((held, route)) if *held == literals => route.operations.push(operation),
            Some((held, _)) if *held > literals => {}
            _ => {
                best = Some((
                    literals,
                    Route {
                        operations: vec![operation],
                        id: item,
                        parent,
                    },
                ));
            }
        }
    }
    match best {
        Some((_, route)) => Target::Route(route),
        None => Target::NotFound(deepest_collection(catalog, &parts[1..])),
    }
}

/// The deepest collection a path that matches no route resolved before the segment that matched nothing (ATIP-0037 1.3): a top-level collection, then after an item `id` a child collection of it.
fn deepest_collection(catalog: &Catalog, parts: &[&str]) -> Option<String> {
    let mut deepest: Option<String> = None;
    let mut at = 0;
    while let Some(name) = parts.get(at).and_then(|part| decode_segment(part)) {
        let Some(collection) = catalog.collections.get(&name) else {
            break;
        };
        let parent = collection["parent"].as_str();
        if parent != deepest.as_deref() {
            break;
        }
        deepest = Some(name.clone());
        let next = parts.get(at + 1).and_then(|part| decode_segment(part));
        match next {
            Some(item)
                if !catalog
                    .collection_action_verbs(&name)
                    .contains(&item.as_str()) =>
            {
                at += 2;
            }
            _ => break,
        }
    }
    deepest
}

/// The head of a request as the server read it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Head<'a> {
    pub method: &'a str,
    /// The path of the request target, without its query string.
    pub path: &'a str,
    /// The query string after `?`; `None` when the target has no `?`.
    pub query: Option<&'a str>,
    /// The `Content-Type` header.
    pub content_type: Option<&'a str>,
    /// The `Content-Length` header.
    pub content_length: Option<u64>,
    /// Whether the request has a `Transfer-Encoding` header, whatever its value: a body of no declared length.
    pub transfer_encoding: bool,
    /// The `Idempotency-Key` header, as it arrived.
    pub idempotency_key: Option<&'a str>,
    /// The `If-None-Match` header, as it arrived: a cached discovery answer is `304` when it matches (ATIP-0016 1).
    pub if_none_match: Option<&'a str>,
}

impl<'a> Head<'a> {
    /// The head of `method` on `target` (`/v1/members?limit=2`), without headers.
    pub fn new(method: &'a str, target: &'a str) -> Head<'a> {
        let (path, query) = match target.split_once('?') {
            Some((path, query)) => (path, Some(query)),
            None => (target, None),
        };
        Head {
            method,
            path,
            query,
            content_type: None,
            content_length: None,
            transfer_encoding: false,
            idempotency_key: None,
            if_none_match: None,
        }
    }

    /// Whether the request has a body (ATIP-0037 3.3): a `Content-Length` over 0, or any `Transfer-Encoding`.
    pub fn has_body(&self) -> bool {
        self.content_length.is_some_and(|length| length > 0) || self.transfer_encoding
    }
}

/// Whether a `Content-Type` is `application/json`, parameters such as `charset=utf-8` allowed (ATIP-0037 3.3).
pub fn is_json(content_type: Option<&str>) -> bool {
    content_type
        .and_then(|value| value.split(';').next())
        .is_some_and(|media| media.trim().eq_ignore_ascii_case(JSON))
}

/// Who sent a request, once its credential was read (ATIP-0038 Table T10 step 1), and which operations answer without a caller:
/// a deployment's choice, which the catalog does not record (ATIP-0017 1.1).
#[derive(Clone, Copy)]
pub struct Access<'a> {
    /// Whether the request presented a valid credential.
    pub caller: bool,
    /// Whether the operation `id` answers a request without a caller.
    pub open: &'a dyn Fn(&str) -> bool,
}

impl std::fmt::Debug for Access<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Access")
            .field("caller", &self.caller)
            .finish_non_exhaustive()
    }
}

fn every_operation(_id: &str) -> bool {
    true
}

impl Access<'static> {
    /// A deployment that takes no credential: every operation answers every request.
    pub const ANYONE: Access<'static> = Access {
        caller: false,
        open: &every_operation,
    };
}

impl Access<'_> {
    /// Whether a request without a caller is refused before it can learn which routes exist: it has none and the
    /// deployment keeps some operation closed (ATIP-0017 2.1).
    fn closed(&self, catalog: &Catalog) -> bool {
        !self.caller && catalog.operation_ids().iter().any(|id| !(self.open)(id))
    }

    fn admits(&self, operation: &str) -> bool {
        self.caller || (self.open)(operation)
    }
}

/// A request answered before its operation runs: the status, its headers, the operation `meta.operation` names (from
/// step 6 on), and the error.
#[derive(Debug, Clone, PartialEq)]
pub struct Refusal {
    pub status: u16,
    /// The `Allow` of a 405.
    pub allow: Vec<&'static str>,
    /// Whether the route takes `QUERY`, so the answer carries `Accept-Query` (never on a `401`, ATIP-0037 2.2).
    pub accept_query: bool,
    /// Whether the server closes the connection after the answer: the body of a request that is too large is not read
    /// to its end (ATIP-0038 2).
    pub close: bool,
    pub operation: Option<String>,
    pub error: Error,
}

impl Refusal {
    fn new(status: u16, error: Error) -> Refusal {
        Refusal {
            status,
            allow: Vec::new(),
            accept_query: false,
            close: false,
            operation: None,
            error,
        }
    }

    fn syntax(field: &str, message: impl Into<String>) -> Refusal {
        Refusal::new(
            400,
            Error::core("INPUT_INVALID", message)
                .reason("SYNTAX")
                .field(field),
        )
    }

    /// `AUTHENTICATION_REQUIRED` with `reason` (`MISSING`, `INVALID`, `EXPIRED`, `REPLAYED`): `401`, which the server sends with its
    /// `WWW-Authenticate` challenge (ATIP-0038 Table T10 steps 1 to 5). It names no operation and carries no `hint` or `field`.
    pub fn unauthenticated(reason: &'static str, message: impl Into<String>) -> Refusal {
        Refusal::new(
            401,
            Error::core("AUTHENTICATION_REQUIRED", message).reason(reason),
        )
    }

    /// The one `401 MISSING` of a request without a caller (ATIP-0017 2.1).
    fn missing() -> Refusal {
        Refusal::unauthenticated("MISSING", "the request has no credential")
    }

    /// A refusal of the operation's own validation (ATIP-0024 1.1 steps 2 and 3): the status of its error (ATIP-0014 Table T3).
    pub fn of_error(error: Error) -> Refusal {
        Refusal::new(failure_status(&error), error)
    }

    /// This refusal for the request that selected `operation` on a route that takes `QUERY` or not.
    #[must_use]
    pub fn on(self, operation: &str, accept_query: bool) -> Refusal {
        Refusal {
            operation: Some(operation.to_string()),
            accept_query,
            ..self
        }
    }

    /// The answer of this refusal (ATIP-0015 1.1, ATIP-0014 3): the problem details with the failure envelope, whose
    /// `meta` names the operation once one was selected.
    pub fn respond(&self, catalog: &Catalog, deployment: &Deployment<'_>) -> Response {
        let operation = self.operation.as_deref();
        let mut meta = Meta::new(
            catalog.tool.clone(),
            catalog.tool_version.clone(),
            catalog.schema_version(operation.unwrap_or_default()),
        );
        meta.contract_version = catalog.contract_version();
        if let Some(operation) = operation {
            meta = meta.operation(operation);
        }
        let envelope: Envelope = Envelope::failure(self.error.clone(), meta);
        let mut response = failure(
            catalog,
            deployment,
            self.status,
            &envelope,
            self.accept_query,
        );
        if !self.allow.is_empty() {
            response.header("Allow", self.allow.join(", "));
        }
        // `failure` already answers `Accept-Query` on a route that takes QUERY
        if self.status == 415 && !self.accept_query {
            response.header("Accept", JSON);
        }
        if self.close {
            response.header("Connection", "close");
        }
        response
    }
}

/// What a framed request asks for.
#[derive(Debug, Clone, PartialEq)]
pub enum Framed<'c> {
    /// `OPTIONS` of an operation route or a discovery route: `204` with `Allow`, `Accept-Query` and `Link` (ATIP-0037 2.3).
    Options {
        allow: Vec<&'static str>,
        accept_query: bool,
    },
    /// `GET` or `HEAD` of a discovery route.
    Discovery(Target<'c>),
    /// A request of one operation.
    Call(Call<'c>),
}

/// A request of one operation, framed: what the body is read against and what travels outside it.
#[derive(Debug, Clone, PartialEq)]
pub struct Call<'c> {
    pub operation: &'c Value,
    /// The method of the request (`HEAD` answers as `GET` with no body).
    pub method: &'static str,
    /// Whether the route takes `QUERY`.
    pub accept_query: bool,
    /// Whether the request has a body to read.
    pub has_body: bool,
    /// The arguments from the path, the query string and `Idempotency-Key`.
    pub arguments: Map<String, Value>,
}

impl Call<'_> {
    /// The operation id.
    pub fn id(&self) -> &str {
        self.operation["operation"].as_str().unwrap_or_default()
    }

    /// `input.maxBytes` of the operation; no bound when it has none.
    pub fn max_bytes(&self) -> u64 {
        self.operation["input"]["maxBytes"]
            .as_u64()
            .unwrap_or(u64::MAX)
    }

    /// The most bytes the server reads of the body: `input.maxBytes` and one more, which shows that the bound is passed
    /// without reading a body of no declared length to its end (ATIP-0038 2).
    pub fn read_limit(&self) -> u64 {
        self.max_bytes().saturating_add(1)
    }

    fn refuse(&self, refusal: Refusal) -> Refusal {
        let accept_query = self.accept_query;
        refusal.on(self.id(), accept_query)
    }

    /// The input document of this call with the body `bytes`, read up to [`Call::read_limit`] bytes (ATIP-0038 Table T10 steps 9 to 11): more than `input.maxBytes` is `INPUT_TOO_LARGE` (413, the connection closed); an empty body is `{}`; one
    /// that is not UTF-8 JSON is `NOT_JSON`, JSON that is not an object `NOT_OBJECT` (400); a body member that travels
    /// elsewhere on HTTP (the control arguments, `parent`, `idempotencyKey`, and `id` of an operation on an item) is
    /// `UNKNOWN_ARGUMENT` (422, ATIP-0037 3.2). The path, query and header arguments are added to what is left.
    ///
    /// # Errors
    /// The [`Refusal`] of the first step that fails.
    pub fn assemble(&self, catalog: &Catalog, bytes: &[u8]) -> Result<Map<String, Value>, Refusal> {
        let max = self.max_bytes();
        if u64::try_from(bytes.len()).map_or(true, |length| length > max) {
            return Err(self.refuse(too_large(max)));
        }
        let mut document = if bytes.is_empty() {
            Map::new()
        } else {
            match serde_json::from_slice::<Value>(bytes) {
                Ok(Value::Object(document)) => document,
                Ok(_) => {
                    return Err(self.refuse(Refusal::new(
                        400,
                        Error::core("INPUT_INVALID", "the body is JSON and not an object")
                            .reason("NOT_OBJECT")
                            .field(""),
                    )))
                }
                Err(error) => {
                    return Err(self.refuse(Refusal::new(
                        400,
                        Error::core(
                            "INPUT_INVALID",
                            format!("the body is not UTF-8 JSON: {error}"),
                        )
                        .reason("NOT_JSON")
                        .field(""),
                    )))
                }
            }
        };
        let item = catalog.is_item_operation(self.operation);
        let elsewhere = document.keys().find(|key| {
            is_control(key)
                || matches!(key.as_str(), "parent" | "idempotencyKey")
                || (item && key.as_str() == "id")
        });
        if let Some(key) = elsewhere {
            let error = Error::core(
                "INPUT_INVALID",
                format!("{key} travels outside the body on HTTP"),
            )
            .reason("UNKNOWN_ARGUMENT")
            .argument(key);
            return Err(self.refuse(Refusal::of_error(error)));
        }
        document.extend(self.arguments.clone());
        Ok(document)
    }
}

fn too_large(max: u64) -> Refusal {
    Refusal {
        close: true,
        ..Refusal::new(
            413,
            Error::core(
                "INPUT_TOO_LARGE",
                format!("the body is over input.maxBytes {max}"),
            )
            .reason("TOO_MANY_BYTES")
            .field(""),
        )
    }
}

/// The value of an `Idempotency-Key` header as an RFC 9651 Structured Field String: in double quotes, printable ASCII,
/// `\` escaping only `"` and `\`; `None` for anything else.
pub fn parse_sf_string(text: &str) -> Option<String> {
    let inner = text
        .trim_matches(' ')
        .strip_prefix('"')?
        .strip_suffix('"')?;
    let mut out = String::with_capacity(inner.len());
    let mut chars = inner.chars();
    while let Some(c) = chars.next() {
        match c {
            '\\' => match chars.next()? {
                escaped @ ('"' | '\\') => out.push(escaped),
                _ => return None,
            },
            '"' => return None,
            ' '..='~' => out.push(c),
            _ => return None,
        }
    }
    Some(out)
}

/// The control arguments of a query string (ATIP-0037 3.1, ATIP-0038 Table T10 step 7), against the operation's `accepted`
/// ones: each at most once, its value percent-decoded once and read in its text form.
///
/// # Errors
/// `INPUT_INVALID`, reason `SYNTAX` (400), `field` the control argument's pointer, `""` for any other name.
fn controls(query: &str, accepted: &[String]) -> Result<Map<String, Value>, Refusal> {
    let mut out = Map::new();
    for pair in query.split('&').filter(|pair| !pair.is_empty()) {
        let (raw_name, raw_value) = match pair.split_once('=') {
            Some((name, value)) => (name, Some(value)),
            None => (pair, None),
        };
        let name = percent_decode(raw_name).unwrap_or_default();
        let field = if is_control(&name) {
            format!("/{name}")
        } else {
            String::new()
        };
        if !is_control(&name) || !accepted.contains(&name) {
            return Err(Refusal::syntax(
                &field,
                "this name is no control argument of the operation",
            ));
        }
        if out.contains_key(&name) {
            return Err(Refusal::syntax(
                &field,
                format!("{name} is given more than once"),
            ));
        }
        let malformed = || Refusal::syntax(&field, format!("{name} is not in its text form"));
        let text = raw_value.ok_or_else(malformed)?;
        let text = percent_decode(text).ok_or_else(malformed)?;
        let value = match name.as_str() {
            "limit" => {
                let plain = text == "0"
                    || (text.starts_with(|c: char| ('1'..='9').contains(&c))
                        && text.bytes().all(|b| b.is_ascii_digit()));
                let number = text
                    .parse::<i64>()
                    .ok()
                    .filter(|number| plain && *number <= crate::catalog::SAFE_INTEGER)
                    .ok_or_else(malformed)?;
                Value::from(number)
            }
            "all" | "commit" => match text.as_str() {
                "true" => Value::Bool(true),
                "false" => Value::Bool(false),
                _ => return Err(malformed()),
            },
            "fields" => Value::Array(split_list(&text).into_iter().map(Value::String).collect()),
            _ => Value::String(text),
        };
        out.insert(name, value);
    }
    Ok(out)
}

/// Frames the request `head` under `base` (ATIP-0038 Table T10 steps 2 to 9): the route and the caller it requires, the method
/// (answering `OPTIONS`), the caller of the selected operation, the body presence and media type, the control
/// arguments of the query string, the `Idempotency-Key`, and a declared length over `input.maxBytes`. A request
/// without a caller on a deployment that keeps some operation closed gets the one `401 MISSING` for an unknown route,
/// a closed route and a closed operation alike (ATIP-0017 2.1).
///
/// # Errors
/// The [`Refusal`] of the first step that fails.
pub fn frame<'c>(
    catalog: &'c Catalog,
    base: &str,
    head: &Head<'_>,
    access: Access<'_>,
) -> Result<Framed<'c>, Refusal> {
    let target = resolve(catalog, base, head.path);
    let route = match target {
        Target::Required => {
            if access.closed(catalog) {
                return Err(Refusal::missing());
            }
            return Err(Refusal::new(
                400,
                Error::core("OPERATION_REQUIRED", "the path names no operation")
                    .expected(catalog.expected_at(None)),
            ));
        }
        Target::NotFound(deepest) => {
            if access.closed(catalog) {
                return Err(Refusal::missing());
            }
            return Err(Refusal::new(
                404,
                Error::core("OPERATION_NOT_FOUND", "no route matches this path")
                    .expected(catalog.expected_at(deepest.as_deref())),
            ));
        }
        Target::OpenApi | Target::ApiCatalog | Target::ErrorEntry(_) => {
            if !access.admits("schema") {
                return Err(Refusal::missing());
            }
            let allow = vec!["GET", "HEAD", "OPTIONS"];
            return match head.method {
                "GET" | "HEAD" => Ok(Framed::Discovery(target)),
                "OPTIONS" => Ok(Framed::Options {
                    allow,
                    accept_query: false,
                }),
                _ => Err(Refusal {
                    status: 405,
                    allow,
                    ..Refusal::syntax("", "this method is not a method of a discovery route")
                }),
            };
        }
        Target::Route(route) => route,
    };
    if !route
        .operations
        .iter()
        .any(|operation| access.admits(operation["operation"].as_str().unwrap_or_default()))
    {
        return Err(Refusal::missing());
    }
    let allow = route.methods(catalog);
    let accept_query = allow.contains(&"QUERY");
    if head.method == "OPTIONS" {
        return Ok(Framed::Options {
            allow,
            accept_query,
        });
    }
    let Some(operation) = route.operation(catalog, head.method) else {
        return Err(Refusal {
            status: 405,
            allow,
            accept_query,
            ..Refusal::syntax("", "this method is not a method of this route")
        });
    };
    let id = operation["operation"].as_str().unwrap_or_default();
    if !access.admits(id) {
        return Err(Refusal::missing());
    }
    let on = |refusal: Refusal| refusal.on(id, accept_query);
    let method = METHOD_ORDER
        .into_iter()
        .find(|method| *method == head.method)
        .unwrap_or("GET");
    let has_body = head.has_body();
    let takes_body = matches!(method, "QUERY" | "POST" | "PATCH");
    if !takes_body && has_body {
        return Err(on(Refusal::syntax(
            "",
            format!("a {method} request has no body"),
        )));
    }
    if takes_body && (method == "QUERY" || has_body) {
        if head.content_type.is_none() {
            return Err(on(Refusal::syntax(
                "",
                "the body carries Content-Type: application/json",
            )));
        }
        if !is_json(head.content_type) {
            return Err(on(Refusal::new(
                415,
                Error::core("INPUT_INVALID", "the body is application/json")
                    .reason("SYNTAX")
                    .field(""),
            )));
        }
    }
    let accepted: Vec<String> = catalog
        .full_arguments(operation)
        .iter()
        .map(|argument| crate::catalog::name_of(argument).to_string())
        .filter(|name| is_control(name))
        .collect();
    let mut arguments = controls(head.query.unwrap_or_default(), &accepted).map_err(on)?;
    if let Some(raw) = head.idempotency_key {
        let key = parse_sf_string(raw).ok_or_else(|| {
            on(Refusal::syntax(
                "/idempotencyKey",
                "Idempotency-Key is an RFC 9651 Structured Field String",
            ))
        })?;
        arguments.insert("idempotencyKey".into(), Value::String(key));
    }
    if let Some(item) = route.id {
        arguments.insert("id".into(), Value::String(item));
    }
    if let Some(parent) = route.parent {
        arguments.insert("parent".into(), Value::String(parent));
    }
    let call = Call {
        operation,
        method,
        accept_query,
        has_body: has_body && takes_body,
        arguments,
    };
    if head
        .content_length
        .is_some_and(|length| length > call.max_bytes())
    {
        return Err(on(too_large(call.max_bytes())));
    }
    Ok(Framed::Call(call))
}

/// How a deployment answers: its base, the `WWW-Authenticate` challenge of a `401`, and the caching of the discovery
/// answers (ATIP-0016 1).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Deployment<'a> {
    pub base: &'a str,
    /// The challenge of a `401` without a credential (`Bearer realm="acme"`).
    pub challenge: &'a str,
    /// The challenge of a `401` for an invalid, expired or replayed credential (`Bearer realm="acme", error="invalid_token"`).
    pub invalid_challenge: &'a str,
    /// `max-age` of a cacheable discovery answer.
    pub max_age: u64,
    /// Whether the catalog is filtered by the caller (`private`) or the same for all (`public`).
    pub private: bool,
}

/// An HTTP answer: the status, the headers in order, the body.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Response {
    pub status: u16,
    pub headers: Vec<(&'static str, String)>,
    pub body: String,
}

impl Response {
    fn new(status: u16) -> Response {
        Response {
            status,
            headers: Vec::new(),
            body: String::new(),
        }
    }

    fn header(&mut self, name: &'static str, value: impl Into<String>) {
        self.headers.push((name, value.into()));
    }

    /// The value of the header `name` (case-insensitive).
    pub fn get(&self, name: &str) -> Option<&str> {
        self.headers
            .iter()
            .find(|(held, _)| held.eq_ignore_ascii_case(name))
            .map(|(_, value)| value.as_str())
    }
}

/// The problem details of a failure envelope (ATIP-0015 1.1): `type` the code's registry entry on this
/// deployment, `title` the code's registered `meaning`, `status`, `detail` the message, then the envelope's members.
pub fn problem(catalog: &Catalog, base: &str, status: u16, envelope: &Envelope) -> Value {
    let mut out = Map::new();
    let code = envelope.error().map_or("", Error::code);
    out.insert(
        "type".into(),
        json!(format!("{base}/{}/schema/errors/{code}", catalog.surface())),
    );
    out.insert(
        "title".into(),
        catalog
            .error_entry(code)
            .map_or_else(|| json!(code), |entry| entry["meaning"].clone()),
    );
    out.insert("status".into(), json!(status));
    out.insert(
        "detail".into(),
        json!(envelope.error().map_or("", Error::message)),
    );
    if let Ok(Value::Object(members)) = serde_json::to_value(envelope) {
        out.extend(members);
    }
    Value::Object(out)
}

/// The answer of a failure envelope with `status`.
fn failure(
    catalog: &Catalog,
    deployment: &Deployment<'_>,
    status: u16,
    envelope: &Envelope,
    accept_query: bool,
) -> Response {
    let mut response = Response::new(status);
    response.header("Content-Type", PROBLEM_JSON);
    response.header("Cache-Control", "no-store");
    let error = envelope.error();
    let missing = status == 401 && error.and_then(Error::reason_name) == Some("MISSING");
    if status == 401 {
        response.header(
            "WWW-Authenticate",
            if missing {
                deployment.challenge
            } else {
                deployment.invalid_challenge
            },
        );
    }
    if accept_query && status != 401 {
        response.header("Accept-Query", JSON);
    }
    if let Some(seconds) = error
        .and_then(Error::retry_after_seconds)
        .filter(|_| matches!(status, 429 | 503 | 504))
    {
        response.header("Retry-After", seconds.to_string());
    }
    response.body = line(&problem(catalog, deployment.base, status, envelope));
    response
}

/// Whether an `If-None-Match` value matches `etag` by weak comparison (RFC 9110 13.1.2).
pub fn matches_etag(if_none_match: &str, etag: &str) -> bool {
    let weak = |tag: &str| tag.trim().trim_start_matches("W/").to_string();
    if_none_match.trim() == "*" || if_none_match.split(',').any(|tag| weak(tag) == weak(etag))
}

/// The weak `ETag` of a cacheable answer: over its `data`.
pub fn etag(data: &Value) -> String {
    let text = jcs::to_string(data).unwrap_or_else(|_| data.to_string());
    format!("W/\"{}\"", &jcs::sha256_hex(text.as_bytes())[..32])
}

fn cacheable(response: &mut Response, deployment: &Deployment<'_>, data: &Value) -> String {
    let scope = if deployment.private {
        "private"
    } else {
        "public"
    };
    response.header(
        "Cache-Control",
        format!("{scope}, max-age={}", deployment.max_age),
    );
    let tag = etag(data);
    response.header("ETag", tag.clone());
    tag
}

/// The answer of the envelope `envelope` of `call` (ATIP-0014 1.1, ATIP-0015 1.1, ATIP-0014 3, ATIP-0051 1.1), whose input document was `input`
/// ([`Call::assemble`]): a failure as problem details with the status of its code; a success `202` when it reports
/// accepted work (`meta.work`) of an `async` operation, with `Location` when the monitor step renders to a `GET`; `201`
/// with `Location` for a `create` that made its item (no `dryRun`); else `200`. `Link: rel="next"` on a `GET` list with
/// `meta.page.nextCursor`; `Cache-Control: no-store`, or the caching of `schema`, `skills.list` and `skills.get` with
/// `ETag` and `304` for a matching `If-None-Match`. A `HEAD` answer has no body.
pub fn respond(
    catalog: &Catalog,
    deployment: &Deployment<'_>,
    call: &Call<'_>,
    head: &Head<'_>,
    input: &Map<String, Value>,
    envelope: &Envelope,
) -> Response {
    let id = call.id();
    let mut response = match envelope {
        Envelope::Failure { error, .. } => failure(
            catalog,
            deployment,
            failure_status(error),
            envelope,
            call.accept_query,
        ),
        Envelope::Success { data, meta } => {
            let accepted = call.operation.get("async").is_some() && meta.work.is_some();
            // accepted work is 202 with the monitor's `Location` alone, a `create` among it (ATIP-0014 Table T3)
            let created = !accepted
                && id::split(id).1 == "create"
                && input.get("dryRun") != Some(&Value::Bool(true));
            let status = if accepted {
                202
            } else if created {
                201
            } else {
                200
            };
            let mut response = Response::new(status);
            response.header("Content-Type", JSON);
            let discovery = matches!(id, "schema" | "skills.list" | "skills.get");
            if discovery {
                let tag = cacheable(&mut response, deployment, data);
                if head
                    .if_none_match
                    .is_some_and(|value| matches_etag(value, &tag))
                {
                    response.status = 304;
                    response.headers.retain(|(name, _)| *name != "Content-Type");
                    if call.accept_query {
                        response.header("Accept-Query", JSON);
                    }
                    return response;
                }
            } else {
                response.header("Cache-Control", "no-store");
            }
            if call.accept_query {
                response.header("Accept-Query", JSON);
            }
            if created {
                if let Some(item) = data["id"].as_str() {
                    let mut location = format!("{}/{}", deployment.base, catalog.surface());
                    let collection = id::split(id).0.unwrap_or_default();
                    if let (Some(parent_collection), Some(parent)) = (
                        catalog
                            .collections
                            .get(collection)
                            .and_then(|c| c["parent"].as_str()),
                        input.get("parent").and_then(Value::as_str),
                    ) {
                        location.push_str(&format!(
                            "/{parent_collection}/{}",
                            crate::step::encode_segment(parent)
                        ));
                    }
                    location.push_str(&format!(
                        "/{collection}/{}",
                        crate::step::encode_segment(item)
                    ));
                    response.header("Location", location);
                }
            }
            if accepted {
                if let Some(location) =
                    monitor_location(catalog, deployment.base, meta.next.first())
                {
                    response.header("Location", location);
                }
            }
            if matches!(call.method, "GET" | "HEAD") {
                if let Some(cursor) = meta
                    .page
                    .as_ref()
                    .and_then(|page| page.next_cursor.as_deref())
                {
                    response.header("Link", next_link(head, cursor));
                }
            }
            response.body = line(envelope);
            response
        }
    };
    if head.method == "HEAD" {
        response.body.clear();
    }
    response
}

/// `Location` of an accepted answer (ATIP-0051 1.1): the monitor step without `wait` and `timeout`, when it renders
/// to a `GET`.
fn monitor_location(catalog: &Catalog, base: &str, step: Option<&Step>) -> Option<String> {
    let mut step = step?.clone();
    step.arguments.remove("wait");
    step.arguments.remove("timeout");
    let request = step.to_http(catalog, base).ok()?;
    (request.method == "GET").then_some(request.path)
}

/// `Link: <...>; rel="next"` of a `GET` list (ATIP-0014 2): the same path and query with `cursor` replaced.
fn next_link(head: &Head<'_>, cursor: &str) -> String {
    let mut params: Vec<&str> = head
        .query
        .unwrap_or_default()
        .split('&')
        .filter(|pair| !pair.is_empty() && pair.split('=').next() != Some("cursor"))
        .collect();
    let replaced = format!("cursor={}", crate::step::encode_component(cursor));
    params.push(&replaced);
    format!("<{}?{}>; rel=\"next\"", head.path, params.join("&"))
}

/// The `204` of an `OPTIONS` request (ATIP-0037 2.3).
pub fn options(catalog: &Catalog, base: &str, allow: &[&str], accept_query: bool) -> Response {
    let mut response = Response::new(204);
    response.header("Allow", allow.join(", "));
    if accept_query {
        response.header("Accept-Query", JSON);
    }
    response.header(
        "Link",
        format!(
            "<{base}/{}/openapi.json>; rel=\"service-desc\"",
            catalog.surface()
        ),
    );
    response.header("Cache-Control", "no-store");
    response
}

/// The answer of a discovery route (ATIP-0015 2.1, ATIP-0052 1): the OpenAPI document, the RFC 9727 API catalog, or the
/// registry entry of a code (the envelope of `schema` with `{"error": CODE}`: `200`, or `422` with `field` `/error`);
/// each cacheable, `304` for a matching `If-None-Match`; no body on `HEAD`.
pub fn discovery(
    catalog: &Catalog,
    deployment: &Deployment<'_>,
    target: &Target<'_>,
    head: &Head<'_>,
) -> Response {
    let surface = catalog.surface();
    let (content_type, data, body) = match target {
        Target::ApiCatalog => {
            let document = json!({"linkset": [{
                "anchor": format!("{}/{surface}", deployment.base),
                "service-desc": [{"href": format!("{}/{surface}/openapi.json", deployment.base),
                    "type": "application/openapi+json"}]}]});
            (LINKSET_JSON, document.clone(), line(&document))
        }
        Target::ErrorEntry(code) => {
            let mut arguments = Map::new();
            arguments.insert("error".into(), json!(code));
            let mut meta = Meta::new(
                catalog.tool.clone(),
                catalog.tool_version.clone(),
                catalog.schema_version("schema"),
            )
            .operation("schema");
            meta.contract_version = catalog.contract_version();
            match catalog.schema_answer(&arguments) {
                Ok(data) => {
                    let envelope = Envelope::success(data.clone(), meta);
                    (JSON, data, line(&envelope))
                }
                Err(refusal) => {
                    let error = Error::core(refusal.code, "this is no code of the error registry")
                        .reason("INVALID_VALUE")
                        .field(refusal.field);
                    let envelope: Envelope = Envelope::failure(error, meta);
                    let mut response = failure(catalog, deployment, 422, &envelope, false);
                    if head.method == "HEAD" {
                        response.body.clear();
                    }
                    return response;
                }
            }
        }
        _ => {
            let document = catalog.openapi();
            (JSON, document.clone(), line(&document))
        }
    };
    let mut response = Response::new(200);
    response.header("Content-Type", content_type);
    let tag = cacheable(&mut response, deployment, &data);
    if head
        .if_none_match
        .is_some_and(|value| matches_etag(value, &tag))
    {
        response.status = 304;
        response.headers.retain(|(name, _)| *name != "Content-Type");
        return response;
    }
    if head.method != "HEAD" {
        response.body = body;
    }
    response
}

/// Whether `id` is a valid ATIP-0045 1.1 stream `event.id`: a non-empty single-line string containing no CR, LF, or
/// NUL characters.
pub fn is_valid_stream_event_id(id: &str) -> bool {
    !id.is_empty() && !id.contains(['\r', '\n', '\0'])
}

/// Validates ATIP-0050 1.1 SSE `id:` framing for one parsed stream line against the `id:` field values of its SSE
/// event block. Shared by the exchange validator (`atip::check`) and `atip-check` (`L2.http-sse`).
pub fn sse_event_id_problem(line_value: &Value, sse_ids: &[&str]) -> Option<String> {
    if sse_ids.len() > 1 {
        return Some(format!(
            "an SSE event has {} id: lines, at most one is allowed",
            sse_ids.len()
        ));
    }
    let expected = if line_value["type"] == "event" {
        line_value.get("id").and_then(Value::as_str)
    } else {
        None
    };
    match (expected, sse_ids.first().copied()) {
        (Some(expected), Some(actual)) => {
            if !is_valid_stream_event_id(expected) {
                Some(format!(
                    "event id {expected:?} is not a valid single-line stream event id"
                ))
            } else if actual == expected {
                None
            } else {
                Some(format!(
                    "SSE id: {actual:?} is not the line's id {expected:?}"
                ))
            }
        }
        (Some(expected), None) => Some(format!(
            "an event with id {expected:?} carries an SSE id: line"
        )),
        (None, Some(_)) => Some("only an event item with id carries an SSE id: line".to_string()),
        (None, None) => None,
    }
}

/// One Server-Sent Event of a stream line (ATIP-0050 1.1, Table T8): optional `id: <item.id>` on an `event` item with
/// a valid single-line `id`, `event: <type>`, `data: <compact JSON>` and the blank line that ends it.
pub fn sse_event(line_value: &Value) -> String {
    let kind = line_value["type"].as_str().unwrap_or_default();
    let id = if kind == "event" {
        line_value
            .get("id")
            .and_then(Value::as_str)
            .filter(|id| is_valid_stream_event_id(id))
    } else {
        None
    };
    match id {
        Some(id) => format!("id: {id}\nevent: {kind}\ndata: {}\n\n", line(line_value)),
        None => format!("event: {kind}\ndata: {}\n\n", line(line_value)),
    }
}

/// The headers of a stream that started (ATIP-0050 1.1).
pub fn stream_headers(accept_query: bool) -> Vec<(&'static str, String)> {
    let mut headers = vec![
        ("Content-Type", EVENT_STREAM.to_string()),
        ("Cache-Control", "no-store".to_string()),
    ];
    if accept_query {
        headers.push(("Accept-Query", JSON.to_string()));
    }
    headers
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::step::sf_string;

    /// acme's shape: `members` (list, get, create, delete, a collection action `select`, an item action `tag`),
    /// `pages` with a child `comments`, the singleton `quota`, and the root `schema`.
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
            entry("members.list", "read", None),
            entry("members.select", "read", Some("collection")),
            entry("members.tag", "write", Some("item")),
            entry("pages.get", "read", None),
            entry("quota.get", "read", None),
            entry("schema", "read", None),
        ];
        catalog.insert(
            json!({"kind": "tree", "binding": "http", "level": "L2", "surface": "v1",
            "collections": [{"collection": "comments", "summary": "c", "parent": "pages"},
                {"collection": "members", "summary": "m"}, {"collection": "pages", "summary": "p"},
                {"collection": "quota", "summary": "q", "singleton": true}],
            "operations": entries}),
        );
        for (name, extra) in [
            ("members", json!({})),
            ("pages", json!({})),
            ("comments", json!({"parent": "pages"})),
            ("quota", json!({"singleton": true})),
        ] {
            let mut document = json!({"kind": "collection", "collection": name, "summary": "s",
                "operations": entries.iter().filter(|entry| entry["operation"].as_str().is_some_and(|id| id.starts_with(&format!("{name}.")))).collect::<Vec<_>>()});
            for (key, value) in extra.as_object().into_iter().flatten() {
                document[key] = value.clone();
            }
            catalog.insert(document);
        }
        for entry in &entries {
            let mut document = entry.clone();
            document["kind"] = json!("operation");
            let id = entry["operation"].as_str().unwrap_or_default();
            document["arguments"] = match id {
                "members.list" => json!(["limit", "cursor", "where"]),
                "members.get" | "members.delete" => json!(["id"]),
                "members.tag" => {
                    json!(["id", {"name": "tag", "required": true, "help": "h"}, "idempotencyKey"])
                }
                "members.create" => {
                    json!([{"name": "name", "help": "h"}, {"name": "id", "help": "h"}, "dryRun"])
                }
                "comments.list" => json!(["parent"]),
                "pages.get" => json!(["id"]),
                _ => json!([]),
            };
            document["input"] = json!({"maxBytes": 64});
            catalog.insert(document);
        }
        catalog
    }

    fn operation_of(target: Target<'_>, method: &str, catalog: &Catalog) -> Option<String> {
        match target {
            Target::Route(route) => route
                .operation(catalog, method)
                .and_then(|operation| operation["operation"].as_str())
                .map(str::to_string),
            _ => None,
        }
    }

    #[test]
    fn a_path_resolves_by_its_segments_a_literal_winning_over_an_id() {
        let catalog = catalog();
        let at = |method: &str, path: &str| {
            operation_of(resolve(&catalog, "/api", path), method, &catalog)
        };
        assert_eq!(
            at("GET", "/api/v1/members").as_deref(),
            Some("members.list")
        );
        assert_eq!(
            at("POST", "/api/v1/members").as_deref(),
            Some("members.create")
        );
        assert_eq!(
            at("GET", "/api/v1/members/select").as_deref(),
            Some("members.select")
        );
        assert_eq!(
            at("GET", "/api/v1/members/41").as_deref(),
            Some("members.get")
        );
        assert_eq!(
            at("POST", "/api/v1/members/41/tag").as_deref(),
            Some("members.tag")
        );
        assert_eq!(
            at("GET", "/api/v1/pages/3/comments").as_deref(),
            Some("comments.list")
        );
        assert_eq!(at("GET", "/api/v1/quota").as_deref(), Some("quota.get"));
        assert_eq!(at("GET", "/api/v1/schema").as_deref(), Some("schema"));
        assert_eq!(resolve(&catalog, "/api", "/api"), Target::Required);
        assert_eq!(resolve(&catalog, "/api", "/api/v1/"), Target::Required);
        assert_eq!(
            resolve(&catalog, "/api", "/api/v1/openapi.json"),
            Target::OpenApi
        );
        assert_eq!(
            resolve(&catalog, "/api", "/api/v1/schema/errors/INTERNAL"),
            Target::ErrorEntry("INTERNAL".into())
        );
    }

    #[test]
    fn a_segment_is_decoded_once_and_never_reduced() {
        let catalog = catalog();
        for (path, id) in [
            ("/v1/members/..", ".."),
            ("/v1/members/%2e%2e", ".."),
            ("/v1/members/a%2Fb", "a/b"),
            ("/v1/members/%252e", "%2e"),
        ] {
            match resolve(&catalog, "", path) {
                Target::Route(route) => assert_eq!(route.id.as_deref(), Some(id), "{path}"),
                other => panic!("{path}: {other:?}"),
            }
        }
        for path in [
            "/v1/members/",
            "/v1/pages//comments",
            "/v1/members/%FF",
            "/v1/members/%ZZ",
        ] {
            assert!(
                matches!(resolve(&catalog, "", path), Target::NotFound(_)),
                "{path}"
            );
        }
    }

    #[test]
    fn a_path_that_matches_nothing_names_the_deepest_collection_it_resolved() {
        let catalog = catalog();
        assert_eq!(
            resolve(&catalog, "", "/v1/members/7/nope"),
            Target::NotFound(Some("members".into()))
        );
        assert_eq!(
            resolve(&catalog, "", "/v1/pages/3/comments/9/nope"),
            Target::NotFound(Some("comments".into()))
        );
        assert_eq!(resolve(&catalog, "", "/v1/nope"), Target::NotFound(None));
        assert_eq!(
            resolve(&catalog, "", "/v1/members/select/x"),
            Target::NotFound(Some("members".into()))
        );
    }

    fn refusal(result: Result<Framed<'_>, Refusal>) -> (u16, String, Option<String>) {
        let refusal = result.expect_err("a refusal");
        (
            refusal.status,
            refusal
                .error
                .reason_name()
                .unwrap_or(refusal.error.code())
                .to_string(),
            refusal.error.field_pointer().map(str::to_string),
        )
    }

    #[test]
    fn the_steps_of_table_t10_refuse_in_order() {
        let catalog = catalog();
        let frame_of = |head: Head<'_>| frame(&catalog, "", &head, Access::ANYONE);
        assert_eq!(refusal(frame_of(Head::new("GET", "/v1/nope"))).0, 404);
        let put = frame_of(Head::new("PUT", "/v1/members"));
        let allow = put.as_ref().err().map(|refusal| refusal.allow.clone());
        assert_eq!(refusal(put), (405, "SYNTAX".into(), Some(String::new())));
        assert_eq!(allow, Some(vec!["GET", "HEAD", "QUERY", "POST", "OPTIONS"]));
        let mut get = Head::new("GET", "/v1/members?limit=2");
        get.content_length = Some(3);
        assert_eq!(
            refusal(frame_of(get)),
            (400, "SYNTAX".into(), Some(String::new()))
        );
        let mut query = Head::new("QUERY", "/v1/members");
        query.content_type = Some("text/plain");
        assert_eq!(refusal(frame_of(query)).0, 415);
        let deployment = Deployment {
            base: "",
            challenge: "Bearer",
            invalid_challenge: "Bearer",
            max_age: 0,
            private: false,
        };
        let unsupported = frame_of(query)
            .expect_err("a refusal")
            .respond(&catalog, &deployment);
        let accept_query = unsupported
            .headers
            .iter()
            .filter(|(name, _)| *name == "Accept-Query")
            .count();
        assert_eq!(
            accept_query, 1,
            "one Accept-Query on a 415 of a QUERY route"
        );
        query.content_type = None;
        assert_eq!(refusal(frame_of(query)).0, 400);
        for (target, field) in [
            ("/v1/members?limit=05", "/limit"),
            ("/v1/members?limit=1&limit=2", "/limit"),
            ("/v1/members?fields=a", "/fields"),
            ("/v1/members?x=1", ""),
            ("/v1/members?cursor=%ZZ", "/cursor"),
        ] {
            assert_eq!(
                refusal(frame_of(Head::new("GET", target))),
                (400, "SYNTAX".into(), Some(field.into())),
                "{target}"
            );
        }
        let mut keyed = Head::new("POST", "/v1/members/41/tag");
        keyed.idempotency_key = Some("k-7");
        assert_eq!(
            refusal(frame_of(keyed)),
            (400, "SYNTAX".into(), Some("/idempotencyKey".into()))
        );
        let mut big = Head::new("POST", "/v1/members/41/tag");
        big.content_type = Some(JSON);
        big.content_length = Some(65);
        let refused = frame_of(big).expect_err("too large");
        assert_eq!(
            (refused.status, refused.close, refused.operation.as_deref()),
            (413, true, Some("members.tag"))
        );
    }

    #[test]
    fn a_framed_call_reassembles_its_input_document_from_its_carriers() {
        let catalog = catalog();
        let mut head = Head::new("POST", "/v1/members/41/tag");
        head.content_type = Some("application/json; charset=utf-8");
        head.content_length = Some(14);
        head.idempotency_key = Some(r#""k\"7""#);
        let Ok(Framed::Call(call)) = frame(&catalog, "", &head, Access::ANYONE) else {
            panic!("a call");
        };
        assert_eq!(call.read_limit(), 65);
        let document = call
            .assemble(&catalog, br#"{"tag":"x"}"#)
            .expect("assembled");
        assert_eq!(
            Value::Object(document),
            json!({"tag": "x", "id": "41", "idempotencyKey": "k\"7"})
        );
        let error = call
            .assemble(&catalog, br#"{"id":"42"}"#)
            .expect_err("id is in the path");
        assert_eq!(
            (error.status, error.error.field_pointer()),
            (422, Some("/id"))
        );
        assert_eq!(
            call.assemble(&catalog, b"[1]")
                .expect_err("not an object")
                .status,
            400
        );
        assert_eq!(
            call.assemble(&catalog, &[b' '; 65])
                .expect_err("over")
                .status,
            413
        );
        let mut create = Head::new("POST", "/v1/members");
        create.content_length = Some(0);
        let Ok(Framed::Call(call)) = frame(&catalog, "", &create, Access::ANYONE) else {
            panic!("a call");
        };
        assert_eq!(
            Value::Object(
                call.assemble(&catalog, br#"{"id":"41"}"#)
                    .expect("create takes id in the body")
            ),
            json!({"id": "41"})
        );
    }

    #[test]
    fn a_closed_deployment_answers_every_route_alike_to_a_request_without_a_caller() {
        let catalog = catalog();
        let open = |id: &str| id == "schema";
        let access = Access {
            caller: false,
            open: &open,
        };
        let answers: Vec<_> = ["/v1/nope", "/v1/members", "/v1"]
            .into_iter()
            .map(|path| frame(&catalog, "", &Head::new("GET", path), access).expect_err("closed"))
            .collect();
        assert!(answers.iter().all(|refusal| *refusal == answers[0]));
        assert_eq!(answers[0].status, 401);
        frame(&catalog, "", &Head::new("GET", "/v1/schema"), access).unwrap();
    }

    #[test]
    fn an_answer_carries_the_status_and_headers_of_its_envelope() {
        let catalog = catalog();
        let deployment = Deployment {
            base: "/api",
            challenge: "Bearer realm=\"acme\"",
            invalid_challenge: "Bearer realm=\"acme\", error=\"invalid_token\"",
            max_age: 60,
            private: false,
        };
        let head = Head::new("GET", "/api/v1/members?limit=2");
        let Ok(Framed::Call(call)) = frame(&catalog, "/api", &head, Access::ANYONE) else {
            panic!("a call");
        };
        let meta = Meta::new("acme", "1.0.0", "1.0").operation("members.list");
        let mut page = meta.clone();
        page.page = Some(crate::envelope::Page {
            returned: 2,
            next_cursor: Some("c/2".into()),
            total: None,
        });
        let response = respond(
            &catalog,
            &deployment,
            &call,
            &head,
            &Map::new(),
            &Envelope::success(json!({"items": []}), page),
        );
        assert_eq!(response.status, 200);
        assert_eq!(
            response.get("Link"),
            Some("</api/v1/members?limit=2&cursor=c%2F2>; rel=\"next\"")
        );
        assert_eq!(response.get("Accept-Query"), Some(JSON));
        assert_eq!(response.get("Cache-Control"), Some("no-store"));
        let limited: Envelope = Envelope::failure(
            Error::new(
                &crate::error::CodeInfo::of(
                    "RATE_LIMITED",
                    crate::condition::Condition::Limited,
                    "r",
                    "f",
                    &[],
                ),
                "slow down",
            )
            .retry_after(30),
            meta,
        );
        let response = respond(&catalog, &deployment, &call, &head, &Map::new(), &limited);
        assert_eq!(
            (response.status, response.get("Retry-After")),
            (429, Some("30"))
        );
        let problem: Value = serde_json::from_str(&response.body).expect("JSON");
        assert_eq!(problem["type"], "/api/v1/schema/errors/RATE_LIMITED");
        assert_eq!(
            (problem["status"].clone(), problem["detail"].clone()),
            (json!(429), json!("slow down"))
        );
        let missing = Refusal::missing().respond(&catalog, &deployment);
        assert_eq!(
            missing.get("WWW-Authenticate"),
            Some("Bearer realm=\"acme\"")
        );
        assert_eq!(missing.get("Accept-Query"), None);
        // every 401 on a route that takes QUERY, whatever its reason, carries no Accept-Query (ATIP-0037 2.2)
        for reason in ["MISSING", "INVALID", "EXPIRED", "REPLAYED"] {
            let refused = Refusal::unauthenticated(reason, "the credential is refused")
                .on("members.list", true)
                .respond(&catalog, &deployment);
            assert_eq!(
                (refused.status, refused.get("Accept-Query")),
                (401, None),
                "401 {reason}"
            );
        }
    }

    #[test]
    fn accepted_work_alone_is_202() {
        let mut catalog = catalog();
        let mut tag = catalog.operations["members.tag"].clone();
        tag["async"] = json!({"monitor": "members.get"});
        catalog.insert(tag);
        let deployment = Deployment {
            base: "",
            challenge: "Bearer realm=\"acme\"",
            invalid_challenge: "Bearer realm=\"acme\", error=\"invalid_token\"",
            max_age: 60,
            private: false,
        };
        let mut head = Head::new("POST", "/v1/members/41/tag");
        head.content_type = Some(JSON);
        head.content_length = Some(11);
        let Ok(Framed::Call(call)) = frame(&catalog, "", &head, Access::ANYONE) else {
            panic!("a call");
        };
        let meta = Meta::new("acme", "1.0.0", "1.0").operation("members.tag");
        let done = respond(
            &catalog,
            &deployment,
            &call,
            &head,
            &Map::new(),
            &Envelope::success(json!({"tags": ["x"]}), meta.clone()),
        );
        assert_eq!(
            done.status, 200,
            "an async operation that answers without work did the work"
        );
        let mut started = meta;
        started.work = Some(crate::envelope::Work {
            id: "w-1".into(),
            state: crate::envelope::WorkState::Working,
            created_at: "2026-01-01T00:00:00Z".into(),
            updated_at: "2026-01-01T00:00:00Z".into(),
        });
        let accepted = respond(
            &catalog,
            &deployment,
            &call,
            &head,
            &Map::new(),
            &Envelope::success(json!({}), started),
        );
        assert_eq!(accepted.status, 202);
        let mut create = catalog.operations["members.create"].clone();
        create["async"] = json!({"monitor": "members.get"});
        catalog.insert(create);
        let mut head = Head::new("POST", "/v1/members");
        head.content_type = Some(JSON);
        head.content_length = Some(2);
        let Ok(Framed::Call(call)) = frame(&catalog, "", &head, Access::ANYONE) else {
            panic!("a call");
        };
        let mut started = Meta::new("acme", "1.0.0", "1.0").operation("members.create");
        started.work = Some(crate::envelope::Work {
            id: "w-2".into(),
            state: crate::envelope::WorkState::Working,
            created_at: "2026-01-01T00:00:00Z".into(),
            updated_at: "2026-01-01T00:00:00Z".into(),
        });
        let mut wait = Map::new();
        wait.insert("id".into(), json!("w-2"));
        wait.insert("wait".into(), json!(true));
        let started = started.next(Step::new("members.get", wait));
        let accepted = respond(
            &catalog,
            &deployment,
            &call,
            &head,
            &Map::new(),
            &Envelope::success(json!({"id": "w-2"}), started),
        );
        let locations: Vec<&str> = accepted
            .headers
            .iter()
            .filter(|(name, _)| *name == "Location")
            .map(|(_, value)| value.as_str())
            .collect();
        assert_eq!(
            (accepted.status, locations),
            (202, vec!["/v1/members/w-2"]),
            "an accepted create is 202 with the monitor's Location alone"
        );
    }

    #[test]
    fn a_create_is_201_unless_its_body_asks_for_a_dry_run() {
        let catalog = catalog();
        let deployment = Deployment {
            base: "",
            challenge: "Bearer realm=\"acme\"",
            invalid_challenge: "Bearer realm=\"acme\", error=\"invalid_token\"",
            max_age: 60,
            private: false,
        };
        let mut head = Head::new("POST", "/v1/members");
        head.content_type = Some(JSON);
        let body = br#"{"name":"Ada","dryRun":true}"#;
        head.content_length = Some(body.len() as u64);
        let Ok(Framed::Call(call)) = frame(&catalog, "", &head, Access::ANYONE) else {
            panic!("a call");
        };
        let meta = Meta::new("acme", "1.0.0", "1.0").operation("members.create");
        let answer = Envelope::success(json!({"id": "m-1"}), meta);
        let dry = call.assemble(&catalog, body).expect("an input document");
        let previewed = respond(&catalog, &deployment, &call, &head, &dry, &answer);
        assert_eq!(
            (previewed.status, previewed.get("Location")),
            (200, None),
            "dryRun travels in the body, and a dry run creates nothing"
        );
        let made = respond(&catalog, &deployment, &call, &head, &Map::new(), &answer);
        assert_eq!(
            (made.status, made.get("Location")),
            (201, Some("/v1/members/m-1"))
        );
    }

    #[test]
    fn a_body_is_found_by_reading_not_by_its_declared_length() {
        let catalog = catalog();
        let mut chunked = Head::new("GET", "/v1/members");
        chunked.transfer_encoding = true;
        assert_eq!(
            refusal(frame(&catalog, "", &chunked, Access::ANYONE)),
            (400, "SYNTAX".into(), Some(String::new()))
        );
        let mut understated = Head::new("POST", "/v1/members/41/tag");
        understated.content_type = Some(JSON);
        understated.content_length = Some(2);
        let Ok(Framed::Call(call)) = frame(&catalog, "", &understated, Access::ANYONE) else {
            panic!("a call");
        };
        assert_eq!(
            call.read_limit(),
            65,
            "the server reads up to input.maxBytes + 1 whatever the header says"
        );
        let refused = call
            .assemble(&catalog, &[b' '; 65])
            .expect_err("over the bound");
        assert_eq!((refused.status, refused.close), (413, true));
    }

    #[test]
    fn a_dot_segment_that_reaches_the_tool_is_an_id_the_operation_refuses() {
        let catalog = catalog();
        for path in [
            "/v1/members/..",
            "/v1/members/%2e%2e",
            "/v1/members/.",
            "/v1/members/%2E",
        ] {
            let Ok(Framed::Call(call)) =
                frame(&catalog, "", &Head::new("GET", path), Access::ANYONE)
            else {
                panic!("{path}: a call");
            };
            let document = call.assemble(&catalog, b"").expect("assembled");
            let refused =
                crate::query::identifiers(&catalog, "members.get", document.get("id"), None);
            assert_eq!(
                refused.first().and_then(Error::field_pointer),
                Some("/id"),
                "{path}"
            );
        }
    }

    #[test]
    fn a_structured_field_string_is_read_as_rfc_9651_writes_it() {
        assert_eq!(parse_sf_string(r#""k-7""#).as_deref(), Some("k-7"));
        assert_eq!(parse_sf_string(r#""a\"b\\c""#).as_deref(), Some("a\"b\\c"));
        for bad in ["k-7", r#""a\nb""#, "\"a", "\"é\""] {
            assert_eq!(parse_sf_string(bad), None, "{bad}");
        }
        assert_eq!(parse_sf_string(&sf_string("x\"y")).as_deref(), Some("x\"y"));
    }

    #[test]
    fn sse_event_emits_id_only_for_event_items_with_a_valid_single_line_id() {
        let with_id = json!({"type": "event", "id": "evt-42", "data": {"n": 1}});
        assert_eq!(
            sse_event(&with_id),
            format!("id: evt-42\nevent: event\ndata: {}\n\n", line(&with_id))
        );

        let without_id = json!({"type": "event", "data": {"n": 2}});
        assert_eq!(
            sse_event(&without_id),
            format!("event: event\ndata: {}\n\n", line(&without_id))
        );

        for ignored in [
            json!({"type": "start", "id": "ignored", "operation": "tail"}),
            json!({"type": "event", "id": "", "data": {"n": 3}}),
            json!({"type": "event", "id": "bad\nid", "data": {"n": 4}}),
            json!({"type": "event", "id": "bad\0id", "data": {"n": 5}}),
        ] {
            assert!(
                !sse_event(&ignored).starts_with("id: "),
                "unexpected id: line for {ignored}"
            );
        }
    }
}
