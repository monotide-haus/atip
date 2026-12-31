//! One request and response of the HTTP binding (ATIP-0037, ATIP-0038, ATIP-0014 to ATIP-0017, ATIP-0022 1.1, ATIP-0025 2.1, ATIP-0046, ATIP-0049 to ATIP-0052): authentication and the routes (ATIP-0038 Table T10 steps 1 to 5), the framing (steps 6 to 11), then the outcome of ATIP-0014 Table T3 and its headers, and the derived OpenAPI document.

use std::collections::BTreeMap;
use std::sync::LazyLock;

use regex::Regex;
use serde_json::{Map, Value, json};

use super::envelope_rules::{
    code_entry, contract_problem, envelope_problems, rest_of, stream_problems,
};
use super::exchange::{
    ENUMERATION, SCHEMA_ANSWER, SCHEMA_REFUSAL, js_text, recorded_envelope, render_http,
    request_answer_problems, schema_answer_problems, sse_events,
};
use super::json::{is_compact, list, omit, same, text};
use super::{Request, bad, rule_of};
use crate::catalog::Catalog;
use crate::condition::{Condition, condition_of};
use crate::http::{Route, Target, parse_sf_string, percent_decode, resolve};
use crate::id;
use crate::outcome::{code_statuses, timeout_status};
use crate::schema::{CONTRACT_VERSION, Shape};
use crate::step::{CONTROL_ARGUMENTS, encode_component};

/// What to tell a tool that declares `2.1` and still answers a `TIMEOUT` with `504`.
pub const TIMEOUT_504_FIX: &str = "a tool that declares 2.1 answers TIMEOUT with 503, since a gateway may replace the body of a 504: update the package that serves it (@monotide/atip 0.22.1, crate atip 0.16.3)";

const CHALLENGE: &str = "http.challenge-missing";
const CHALLENGE_BARE: &str = "http.challenge-bare";
const CHALLENGE_ERROR: &str = "http.challenge-error-attribute";
const DISCOVERY_STATUS: &str = "http.discovery-status";
const DISCOVERY_HEAD: &str = "http.discovery-head";
const DISCOVERY_TYPE: &str = "http.discovery-content-type";
const API_CATALOG: &str = "http.api-catalog";
const BODY: &str = "http.body-is-not-one-envelope";
const PROBLEM_MEMBERS: &str = "http.problem-members";
const PROBLEM_TYPE: &str = "http.problem-type";
const PROBLEM_TITLE: &str = "http.problem-title";
const PROBLEM_STATUS: &str = "http.problem-status-differs";
const PROBLEM_DETAIL: &str = "http.problem-detail";
const CONTENT_TYPE: &str = "http.content-type";
const SSE_FIELDS: &str = "http.sse-fields";
const SSE_DATA: &str = "http.sse-data-compact";
const SSE_EVENT: &str = "http.sse-event-name";
const SSE_STATUS: &str = "http.sse-status";
const T10: &str = "http.t10-order";
const STATUS: &str = "http.status";
const STATUS_VERDICT: &str = "http.status.verdict";
const STATUS_LIMITED: &str = "http.status.limited";
const STATUS_UNAVAILABLE: &str = "http.status.unavailable";
const STATUS_EXPIRED_ITEM: &str = "http.status.expired-item";
const STATUS_CREATED: &str = "http.status.created";
const STATUS_ACCEPTED: &str = "http.status.accepted";
const STATUS_PREVIEW: &str = "http.status.preview";
const ALLOW: &str = "http.allow";
const ACCEPT_QUERY: &str = "http.accept-query";
const LOCATION: &str = "http.location";
const LINK: &str = "http.link-next";
const RETRY_AFTER: &str = "http.retry-after";
const CACHE: &str = "http.cache-control";
const ETAG: &str = "http.etag";
const OPTIONS: &str = "http.options";
const FIELD_FRAMING: &str = "http.framing-field";

const OAS_VERSION: &str = "oas.version";
const OAS_INFO: &str = "oas.info";
const OAS_PATHS: &str = "oas.paths";
const OAS_METHODS: &str = "oas.methods";
const OAS_OPERATION_ID: &str = "oas.operation-id";
const OAS_MEMBERS: &str = "oas.operation-members";
const OAS_PARAMETERS: &str = "oas.parameters";
const OAS_REQUEST_BODY: &str = "oas.request-body";
const OAS_RESPONSES: &str = "oas.responses";
const OAS_COMPONENTS: &str = "oas.components";

static CACHE_PUBLIC: LazyLock<Regex> =
    LazyLock::new(|| Regex::new("^(public|private), max-age=[0-9]+$").expect("a fixed pattern"));
static BEARER: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?is)^\s*bearer\b\s*(.*)$").expect("a fixed pattern"));
static ERROR_ATTRIBUTE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?i)(^|[\s,])error\s*=").expect("a fixed pattern"));
static INVALID_TOKEN: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r#"(?i)(^|[\s,])error\s*=\s*"invalid_token""#).expect("a fixed pattern")
});
static LIMIT: LazyLock<Regex> =
    LazyLock::new(|| Regex::new("^(0|[1-9][0-9]*)$").expect("a fixed pattern"));

/// The headers of a recorded message, by lower-case name, each value as JavaScript's `String()` writes it.
fn headers(value: &Value) -> BTreeMap<String, String> {
    value.as_object().map_or_else(Default::default, |headers| {
        headers
            .iter()
            .map(|(name, value)| (name.to_ascii_lowercase(), text(value).into_owned()))
            .collect()
    })
}

fn header<'h>(headers: &'h BTreeMap<String, String>, name: &str) -> Option<&'h str> {
    headers.get(name).map(String::as_str)
}

/// The byte size of a recorded body: a string as UTF-8, any other JSON value as its JSON text.
fn body_bytes(value: Option<&Value>) -> usize {
    match value {
        None => 0,
        Some(Value::String(text)) => text.len(),
        Some(other) => other.to_string().len(),
    }
}

fn is_cache_public(value: Option<&str>) -> bool {
    CACHE_PUBLIC.is_match(value.unwrap_or_default())
}

/// The `WWW-Authenticate` challenge of a 401 (ATIP-0017 2.2): a Bearer one follows RFC 6750 section 3; another
/// scheme is the deployment's.
fn challenge_problems(value: Option<&str>, reason: &Value) -> Vec<String> {
    let Some(value) = value else {
        return vec![bad(CHALLENGE, "401 carries WWW-Authenticate")];
    };
    let Some(found) = BEARER.captures(value) else {
        return Vec::new();
    };
    let params = found.get(1).map_or("", |params| params.as_str()).trim();
    let quoted = Value::from(value);
    if params.is_empty() {
        return vec![bad(
            CHALLENGE_BARE,
            format!(
                "the Bearer challenge {quoted} is bare: it carries at least a realm (RFC 6750 3, ATIP-0017 2.2)"
            ),
        )];
    }
    if reason == "MISSING" && ERROR_ATTRIBUTE.is_match(params) {
        return vec![bad(
            CHALLENGE_ERROR,
            format!(
                "the challenge {quoted} carries an error attribute although the request presented no credential (RFC 6750 3.1, ATIP-0017 2.2)"
            ),
        )];
    }
    if (reason == "INVALID" || reason == "EXPIRED" || reason == "REPLAYED")
        && !INVALID_TOKEN.is_match(params)
    {
        return vec![bad(
            CHALLENGE_ERROR,
            format!(
                "the challenge {quoted} for an invalid, expired or replayed credential carries error=\"invalid_token\" (RFC 6750 3.1, ATIP-0017 2.2)"
            ),
        )];
    }
    Vec::new()
}

/// The status of a failure envelope (ATIP-0014 Table T3).
fn failure_status(catalog: &Catalog, envelope: &Value) -> u16 {
    let error = &envelope["error"];
    let code = text(&error["code"]);
    if code == "AUTHENTICATION_REQUIRED" {
        return 401;
    }
    if code == "INPUT_INVALID" {
        return match text(&error["reason"]).as_ref() {
            "SYNTAX" | "NOT_JSON" | "NOT_OBJECT" => 400,
            "BODY_TIMEOUT" => 408,
            _ => 422,
        };
    }
    if condition_of(&code) == Some(Condition::Expired) {
        return if error["field"] == "/id" { 410 } else { 409 };
    }
    if condition_of(&code) == Some(Condition::Timeout) {
        return timeout_status(&text(&envelope["meta"]["contractVersion"]));
    }
    let verdict = code_entry(catalog, &code).is_some_and(|entry| entry["verdict"] == true);
    code_statuses(&code, verdict, false)
        .first()
        .copied()
        .unwrap_or(500)
}

fn is_schema(operation: &Value) -> bool {
    operation["operation"] == "schema"
}

/// The failure a step of ATIP-0038 Table T10 expects.
struct Expect {
    status: u16,
    code: &'static str,
    reasons: &'static [&'static str],
    field: Option<String>,
    step: u8,
    headers: Vec<(&'static str, String)>,
}

impl Expect {
    fn new(status: u16, code: &'static str, reasons: &'static [&'static str], step: u8) -> Self {
        Self {
            status,
            code,
            reasons,
            field: None,
            step,
            headers: Vec::new(),
        }
    }

    fn syntax(status: u16, field: &str, step: u8) -> Self {
        Self {
            field: Some(field.to_string()),
            ..Self::new(status, "INPUT_INVALID", &["SYNTAX"], step)
        }
    }

    fn header(mut self, name: &'static str, value: String) -> Self {
        self.headers.push((name, value));
        self
    }
}

const MISSING: &[&str] = &["MISSING"];

/// The control arguments of a query string (ATIP-0037 3.1): the arguments, or the pointer of the first that is not
/// one (`""` for a key that is no control argument).
fn query_arguments(query: Option<&str>, names: &[String]) -> (Map<String, Value>, Option<String>) {
    let mut parsed = Map::new();
    let mut problem: Option<String> = None;
    for piece in query
        .filter(|query| !query.is_empty())
        .map(|query| query.split('&'))
        .into_iter()
        .flatten()
    {
        let (key, raw) = match piece.split_once('=') {
            Some((key, raw)) => (key, Some(raw)),
            None => (piece, None),
        };
        let control = CONTROL_ARGUMENTS.contains(&key);
        if !control || !names.iter().any(|name| name == key) || parsed.contains_key(key) {
            problem.get_or_insert_with(|| {
                if control {
                    format!("/{key}")
                } else {
                    String::new()
                }
            });
            continue;
        }
        let value = raw
            .and_then(|raw| {
                if key == "fields" {
                    Some(raw.to_string())
                } else {
                    percent_decode(raw)
                }
            })
            .filter(|text| !text.is_empty())
            .and_then(|text| match key {
                "limit" => LIMIT.is_match(&text).then(|| {
                    text.parse::<u64>().map_or_else(
                        |_| json!(text.parse::<f64>().unwrap_or(f64::INFINITY)),
                        Value::from,
                    )
                }),
                "all" | "commit" => match text.as_str() {
                    "true" => Some(Value::Bool(true)),
                    "false" => Some(Value::Bool(false)),
                    _ => None,
                },
                "fields" => {
                    let pieces: Option<Vec<String>> = text
                        .split(',')
                        .map(|piece| percent_decode(piece).filter(|piece| !piece.is_empty()))
                        .collect();
                    pieces.map(|pieces| Value::Array(pieces.into_iter().map(Value::from).collect()))
                }
                _ => Some(Value::from(text)),
            });
        match value {
            Some(value) => {
                parsed.insert(key.to_string(), value);
            }
            None => {
                problem.get_or_insert_with(|| format!("/{key}"));
            }
        }
    }
    (parsed, problem)
}

struct HttpExchangeContext<'a> {
    catalog: &'a Catalog,
    base: &'a str,
    surface: String,
    method: String,
    path: String,
    query_string: Option<&'a str>,
    request: &'a Value,
    response: &'a Value,
    request_headers: BTreeMap<String, String>,
    response_headers: BTreeMap<String, String>,
    target: Target<'a>,
}

impl HttpExchangeContext<'_> {
    fn response_header(&self, name: &str) -> Option<&str> {
        header(&self.response_headers, name)
    }
}

fn check_http_options(ctx: &HttpExchangeContext<'_>, allowed: &[&str]) -> Vec<String> {
    let mut out = Vec::new();
    if ctx.response["status"] != 204 {
        out.push(bad(
            OPTIONS,
            format!(
                "OPTIONS answers 204, not {}",
                js_text(ctx.response.get("status"))
            ),
        ));
    }
    if ctx.response_header("allow") != Some(allowed.join(", ").as_str()) {
        out.push(bad(
            ALLOW,
            format!("OPTIONS carries Allow: {}", allowed.join(", ")),
        ));
    }
    if allowed.contains(&"QUERY") && ctx.response_header("accept-query") != Some("application/json")
    {
        out.push(bad(
            ACCEPT_QUERY,
            "OPTIONS on a route that accepts QUERY carries Accept-Query: application/json",
        ));
    }
    if ctx.response_header("link")
        != Some(
            format!(
                "<{}/{}/openapi.json>; rel=\"service-desc\"",
                ctx.base, ctx.surface
            )
            .as_str(),
        )
    {
        out.push(bad(
            OPTIONS,
            "OPTIONS carries Link: <…/openapi.json>; rel=\"service-desc\"",
        ));
    }
    if ctx.response.get("body").is_some() {
        out.push(bad(OPTIONS, "OPTIONS answers no body"));
    }
    out
}

fn check_http_framing(
    ctx: &HttpExchangeContext<'_>,
    operation: &Value,
    route: &Route,
    accepts_query: bool,
) -> (Option<Expect>, Map<String, Value>) {
    let bytes = body_bytes(ctx.request.get("body"));
    let has_body = bytes > 0 || ctx.request_headers.contains_key("transfer-encoding");
    let media = header(&ctx.request_headers, "content-type").map(|kind| {
        kind.split(';')
            .next()
            .unwrap_or_default()
            .trim()
            .to_ascii_lowercase()
    });
    let names: Vec<String> = ctx
        .catalog
        .full_arguments(operation)
        .iter()
        .map(|argument| text(&argument["name"]).into_owned())
        .collect();
    let (parsed_query, query_problem) = query_arguments(ctx.query_string, &names);
    let body_method = ["QUERY", "POST", "PATCH"].contains(&ctx.method.as_str());
    let max_bytes = operation["input"]["maxBytes"]
        .as_f64()
        .unwrap_or(f64::INFINITY);
    let key = header(&ctx.request_headers, "idempotency-key");
    let json_media = media.as_deref() == Some("application/json");
    let over = crate::judge::exceeds_limit(bytes, max_bytes);
    let mut expect = if (["GET", "HEAD", "DELETE"].contains(&ctx.method.as_str()) && has_body)
        || (ctx.method == "QUERY" && media.is_none())
    {
        Some(Expect::syntax(400, "", 6))
    } else if ctx.method == "QUERY" && !json_media {
        Some(Expect::syntax(415, "", 6).header("accept-query", "application/json".into()))
    } else if (ctx.method == "POST" || ctx.method == "PATCH") && has_body && media.is_none() {
        Some(Expect::syntax(400, "", 6))
    } else if (ctx.method == "POST" || ctx.method == "PATCH") && has_body && !json_media {
        Some(Expect::syntax(415, "", 6).header(
            if accepts_query {
                "accept-query"
            } else {
                "accept"
            },
            "application/json".into(),
        ))
    } else if let Some(field) = &query_problem {
        Some(Expect::syntax(400, field, 7))
    } else if key.is_some_and(|key| parse_sf_string(key).is_none()) {
        Some(Expect::syntax(400, "/idempotencyKey", 8))
    } else if body_method && over {
        Some(Expect {
            field: Some(String::new()),
            ..Expect::new(413, "INPUT_TOO_LARGE", &["TOO_MANY_BYTES"], 9)
        })
    } else if body_method
        && ctx.request["body"]
            .as_str()
            .is_some_and(|body| !body.is_empty())
    {
        Some(Expect {
            field: Some(String::new()),
            ..Expect::new(400, "INPUT_INVALID", &["NOT_JSON"], 10)
        })
    } else if body_method
        && ctx
            .request
            .get("body")
            .is_some_and(|body| !body.is_string() && !body.is_object())
    {
        Some(Expect {
            field: Some(String::new()),
            ..Expect::new(400, "INPUT_INVALID", &["NOT_OBJECT"], 10)
        })
    } else {
        None
    };
    let mut arguments = Map::new();
    if expect.is_none() {
        let empty = Map::new();
        let raw_body = ctx.request["body"].as_object().unwrap_or(&empty);
        // an argument that travels outside the body: a control argument, the key, and a path segment (`id` only on
        // an operation on an item, so it is a body argument on `create` and on an action on the collection)
        let misplaced = raw_body.keys().find(|name| {
            CONTROL_ARGUMENTS.contains(&name.as_str())
                || name.as_str() == "idempotencyKey"
                || (name.as_str() == "id" && route.id.is_some())
                || (name.as_str() == "parent" && route.parent.is_some())
        });
        if let Some(id) = &route.id {
            arguments.insert("id".into(), Value::from(id.as_str()));
        }
        if let Some(parent) = &route.parent {
            arguments.insert("parent".into(), Value::from(parent.as_str()));
        }
        arguments.extend(parsed_query);
        arguments.extend(
            raw_body
                .iter()
                .map(|(name, value)| (name.clone(), value.clone())),
        );
        if let Some(key) = key.and_then(parse_sf_string) {
            arguments.insert("idempotencyKey".into(), Value::from(key));
        }
        if let Some(name) = misplaced {
            expect = Some(Expect {
                field: Some(format!("/{name}")),
                ..Expect::new(422, "INPUT_INVALID", &["UNKNOWN_ARGUMENT"], 11)
            });
        }
    }
    (expect, arguments)
}

fn check_http_sse(
    ctx: &HttpExchangeContext<'_>,
    body: &Value,
    call: Option<&Request>,
) -> Vec<String> {
    let mut out = Vec::new();
    let events = sse_events(&text(body));
    let mut lines = Vec::new();
    for event in &events {
        if !event.other.is_empty() {
            out.push(bad(
                SSE_FIELDS,
                format!(
                    "an SSE event has fields other than id, event and data: {}",
                    event.other.join(" | ")
                ),
            ));
        }
        let (Some(data), Some(name)) = (&event.data, &event.event) else {
            out.push(bad(SSE_FIELDS, "every SSE event has event: and data:"));
            continue;
        };
        if !is_compact(data) {
            out.push(bad(SSE_DATA, "an SSE event's data is compact JSON"));
        }
        let line: Value = serde_json::from_str(data).unwrap_or(Value::Null);
        if line["type"] != name.as_str() {
            out.push(bad(
                SSE_EVENT,
                format!(
                    "event: {name} is not the line's type {}",
                    js_text(line.get("type"))
                ),
            ));
        }
        let sse_ids: Vec<&str> = event.ids.iter().map(String::as_str).collect();
        if let Some(problem) = crate::http::sse_event_id_problem(&line, &sse_ids) {
            out.push(bad(SSE_FIELDS, problem));
        }
    }
    lines.extend(
        events
            .iter()
            .filter_map(|event| event.data.as_deref())
            .map(|data| serde_json::from_str(data).unwrap_or(Value::Null)),
    );
    out.extend(stream_problems(ctx.catalog, &lines, call));
    if ctx.response["status"] != 200 {
        out.push(bad(
            SSE_STATUS,
            "a stream answers 200; the end event decides the outcome",
        ));
    }
    if ctx.response_header("cache-control") != Some("no-store") {
        out.push(bad(CACHE, "a stream answers Cache-Control: no-store"));
    }
    out
}

fn check_http_discovery(
    ctx: &HttpExchangeContext<'_>,
    expect: Option<&Expect>,
    body: &Value,
) -> Vec<String> {
    let mut out = Vec::new();
    if let Some(expect) = expect {
        out.extend(expect_problems(expect, ctx.response, &ctx.response_headers));
        return out;
    }
    if ctx.response["status"] != 200 {
        out.push(bad(DISCOVERY_STATUS, "discovery answers 200"));
    }
    if ctx.method == "HEAD" {
        if ctx.response.get("body").is_some() {
            out.push(bad(
                DISCOVERY_HEAD,
                "HEAD answers the headers of GET and no body (RFC 9110 9.3.2)",
            ));
        }
    } else if ctx.target == Target::OpenApi {
        // a tool may declare 2.0 where nothing it shows needs 2.1: a TIMEOUT is then `504`
        let declared_2_0 = body["info"]["x-atip"]["contractVersion"] == CONTRACT_VERSION;
        let minor = if declared_2_0 && !ctx.catalog.needs_2_1() {
            CONTRACT_VERSION
        } else {
            ctx.catalog.contract_version()
        };
        if let Some(difference) = open_api_difference(body, &ctx.catalog.openapi_for(minor)) {
            out.push(bad(
                rule_of(&difference),
                format!(
                    "openapi.json differs from the document derived from the catalog: {}",
                    rest_of(&difference)
                ),
            ));
        }
    } else {
        let href = &body["linkset"][0]["service-desc"][0]["href"];
        if !text(href).ends_with(&format!("{}/{}/openapi.json", ctx.base, ctx.surface))
            || href.is_null()
        {
            out.push(bad(
                API_CATALOG,
                "the api-catalog links the service-desc openapi.json (RFC 9727)",
            ));
        }
    }
    if !ctx
        .response_header("content-type")
        .is_some_and(|kind| kind.starts_with("application/"))
    {
        out.push(bad(
            DISCOVERY_TYPE,
            "a discovery route has an application/ content type",
        ));
    }
    if !is_cache_public(ctx.response_header("cache-control")) {
        out.push(bad(
            CACHE,
            "a discovery answer carries Cache-Control: public or private, max-age=<n>",
        ));
    }
    if ctx.response_header("etag").is_none() {
        out.push(bad(ETAG, "a discovery answer carries an ETag"));
    }
    out
}

fn check_http_envelope_headers(
    ctx: &HttpExchangeContext<'_>,
    body: &Value,
    envelope: &Value,
    failure: bool,
    out: &mut Vec<String>,
) {
    if (envelope["ok"] == true) == failure {
        out.push(bad(
            STATUS,
            format!(
                "status {} does not fit ok {} (T3)",
                js_text(ctx.response.get("status")),
                js_text(envelope.get("ok"))
            ),
        ));
    }
    if failure {
        let code = js_text(envelope["error"].get("code"));
        for member in ["type", "title", "status", "detail"] {
            if body.get(member).is_none() {
                out.push(bad(
                    PROBLEM_MEMBERS,
                    format!("a failure body carries {member} (RFC 9457)"),
                ));
            }
        }
        let wanted_type = format!("{}/{}/schema/errors/{code}", ctx.base, ctx.surface);
        if body
            .get("type")
            .is_some_and(|kind| *kind != wanted_type.as_str())
        {
            out.push(bad(PROBLEM_TYPE, format!("type is {wanted_type}")));
        }
        if let Some(entry) = code_entry(ctx.catalog, &code)
            && body
                .get("title")
                .is_some_and(|title| *title != entry["meaning"])
        {
            out.push(bad(PROBLEM_TITLE, "title is the code's registered meaning"));
        }
        if body
            .get("status")
            .is_some_and(|held| *held != ctx.response["status"])
        {
            out.push(bad(
                PROBLEM_STATUS,
                format!(
                    "status {} in the body is not the response status {}",
                    js_text(body.get("status")),
                    js_text(ctx.response.get("status"))
                ),
            ));
        }
        if body
            .get("detail")
            .is_some_and(|detail| *detail != envelope["error"]["message"])
        {
            out.push(bad(PROBLEM_DETAIL, "detail is error.message"));
        }
        if ctx.response_header("content-type") != Some("application/problem+json") {
            out.push(bad(
                CONTENT_TYPE,
                "a failure has Content-Type application/problem+json",
            ));
        }
    } else if ctx.response_header("content-type") != Some("application/json") {
        out.push(bad(
            CONTENT_TYPE,
            "a success has Content-Type application/json",
        ));
    }
    if envelope["error"].is_object() && !failure {
        out.push(bad(
            STATUS,
            "a failure envelope is answered with a 4xx or 5xx status",
        ));
    }
}

fn check_http_expected_failure(
    ctx: &HttpExchangeContext<'_>,
    expect: &Expect,
    operation: Option<&Value>,
    envelope: &Value,
    out: &mut Vec<String>,
) {
    out.extend(expect_problems(expect, ctx.response, &ctx.response_headers));
    let judged = match operation {
        Some(operation) if expect.step >= 6 => {
            let id = text(&operation["operation"]).into_owned();
            let given = if expect.step == 11 {
                ctx.request["body"].as_object().cloned().unwrap_or_default()
            } else {
                Map::new()
            };
            Request {
                operation: Some(id.clone()),
                attempted: Some(id),
                arguments: given,
                batch: None,
            }
        }
        _ => {
            let attempted = match &ctx.target {
                Target::Route(_) => String::new(),
                Target::NotFound(prefix) => prefix.clone().unwrap_or_else(|| "~".to_string()),
                _ => "~".to_string(),
            };
            Request {
                operation: None,
                attempted: Some(attempted),
                arguments: Map::new(),
                batch: None,
            }
        }
    };
    out.extend(envelope_problems(ctx.catalog, envelope, Some(&judged)));
    if expect.step <= 5
        && envelope["meta"].get("operation").is_some()
        && ![
            "OPERATION_REQUIRED",
            "OPERATION_NOT_FOUND",
            "AUTHENTICATION_REQUIRED",
        ]
        .contains(&expect.code)
    {
        out.push(bad(
            T10,
            "meta.operation is omitted before the route resolves (T10 steps 1 to 5, ATIP-0038 1)",
        ));
    }
    if let Some(operation) = operation.filter(|_| expect.step >= 6) {
        // a `schema` answer follows its contract minor
        let version = if is_schema(operation) {
            text(&envelope["meta"]["contractVersion"]).into_owned()
        } else {
            list(&operation["outputs"])
                .iter()
                .find(|output| output.is_object() && output["batch"] != true)
                .and_then(|output| output.get("schemaVersion"))
                .map_or_else(|| "1.0".to_string(), |version| text(version).into_owned())
        };
        if envelope["meta"]["schemaVersion"] != version.as_str() {
            out.push(bad(
                T10,
                format!(
                    "meta.schemaVersion is {}, the version of the output the request would have produced is {version} (ATIP-0001 1.7)",
                    js_text(envelope["meta"].get("schemaVersion"))
                ),
            ));
        }
    }
}

fn check_http_error_entry(
    ctx: &HttpExchangeContext<'_>,
    code: &str,
    envelope: &Value,
    out: &mut Vec<String>,
) {
    let mut asked = Map::new();
    asked.insert("error".into(), Value::from(code));
    let wanted = ctx.catalog.schema_answer(&asked);
    if envelope["ok"] == true
        && !wanted
            .as_ref()
            .is_ok_and(|data| same(&envelope["data"], data))
    {
        out.push(bad(
            SCHEMA_ANSWER,
            "GET /schema/errors/{CODE} answers the entry of the error registry",
        ));
    }
    let wanted_code = wanted
        .as_ref()
        .err()
        .map_or(Value::Null, |refusal| Value::from(refusal.code));
    if envelope["ok"] == false && wanted_code != envelope["error"]["code"] {
        out.push(bad(
            SCHEMA_REFUSAL,
            "an unknown code is INPUT_INVALID, field /error",
        ));
    }
    let want = if envelope["ok"] == true { 200 } else { 422 };
    if ctx.response["status"] != want {
        out.push(bad(
            STATUS,
            format!(
                "status {}, expected {want}",
                js_text(ctx.response.get("status"))
            ),
        ));
    }
    if envelope["ok"] == true && !is_cache_public(ctx.response_header("cache-control")) {
        out.push(bad(
            CACHE,
            "an error entry answer carries Cache-Control: public or private, max-age=<n>",
        ));
    }
}

/// One request and response of the HTTP binding: authentication and the routes (T10 steps 1 to 5), framing (steps 6 to
/// 11), then the outcome of ATIP-0014 Table T3 and its headers.
pub(crate) fn http_exchange(
    exchange: &Value,
    catalog: &Catalog,
    base: &str,
    authentication: Option<&Value>,
) -> Vec<String> {
    let request = &exchange["request"];
    let response = &exchange["response"];
    let path = text(&request["path"]).into_owned();
    let (route_path, query_string) = match path.split_once('?') {
        Some((route, query)) => (route, Some(query)),
        None => (path.as_str(), None),
    };
    let target = resolve(catalog, base, route_path);
    let ctx = HttpExchangeContext {
        catalog,
        base,
        surface: catalog.surface().to_string(),
        method: text(&request["method"]).into_owned(),
        path: path.clone(),
        query_string,
        request,
        response,
        request_headers: headers(&request["headers"]),
        response_headers: headers(&response["headers"]),
        target,
    };
    let credential = header(&ctx.request_headers, "authorization");
    let credentials: Vec<&str> = authentication.map_or_else(Default::default, |auth| {
        list(&auth["credentials"])
            .iter()
            .filter_map(Value::as_str)
            .collect()
    });
    let open_ids: Vec<&str> = authentication.map_or_else(Default::default, |auth| {
        list(&auth["open"])
            .iter()
            .filter_map(Value::as_str)
            .collect()
    });
    let open = |id: &str| open_ids.contains(&id);
    let authenticated = authentication.is_some();
    let caller = credential.is_some_and(|credential| credentials.contains(&credential));
    let invalid_credential = authenticated && credential.is_some() && !caller;
    let requires_caller = authenticated && catalog.operations.keys().any(|id| !open(id));
    let body = &response["body"];
    let is_sse = body.is_string()
        && ctx
            .response_header("content-type")
            .is_some_and(|kind| kind.starts_with("text/event-stream"));
    let route = match &ctx.target {
        Target::Route(route) => Some(route),
        _ => None,
    };
    let route_methods: Vec<&str> =
        route.map_or_else(|| vec!["OPTIONS"], |route| route.methods(catalog));
    let discovery = matches!(
        ctx.target,
        Target::OpenApi | Target::ApiCatalog | Target::ErrorEntry(_)
    );
    let allowed: Vec<&str> = if discovery {
        vec!["GET", "HEAD", "OPTIONS"]
    } else {
        route_methods.clone()
    };
    let operation = route.and_then(|route| route.operation(catalog, &ctx.method));
    let accepts_query = route_methods.contains(&"QUERY");
    let mut expect: Option<Expect> = None;
    if invalid_credential {
        expect = Some(Expect::new(
            401,
            "AUTHENTICATION_REQUIRED",
            &["INVALID", "EXPIRED", "REPLAYED"],
            1,
        ));
    } else if matches!(ctx.target, Target::Required | Target::NotFound(_)) {
        expect = Some(if !caller && requires_caller {
            Expect::new(401, "AUTHENTICATION_REQUIRED", MISSING, 2)
        } else if ctx.target == Target::Required {
            Expect::new(400, "OPERATION_REQUIRED", &[], 2)
        } else {
            Expect::new(404, "OPERATION_NOT_FOUND", &[], 2)
        });
    } else if discovery {
        if !caller && authenticated && !open("schema") {
            expect = Some(Expect::new(401, "AUTHENTICATION_REQUIRED", MISSING, 3));
        } else if !allowed.contains(&ctx.method.as_str()) {
            expect = Some(Expect::syntax(405, "", 4).header("allow", allowed.join(", ")));
        }
    } else if let Some(route) = route {
        if authenticated
            && !caller
            && route
                .operations
                .iter()
                .all(|operation| !open(&text(&operation["operation"])))
        {
            expect = Some(Expect::new(401, "AUTHENTICATION_REQUIRED", MISSING, 3));
        } else if ctx.method != "OPTIONS"
            && !(route_methods.contains(&ctx.method.as_str())
                || (ctx.method == "HEAD" && route_methods.contains(&"GET")))
        {
            expect = Some(Expect::syntax(405, "", 4).header("allow", route_methods.join(", ")));
        } else if ctx.method != "OPTIONS"
            && authenticated
            && !caller
            && operation.is_some_and(|operation| !open(&text(&operation["operation"])))
        {
            expect = Some(Expect::new(401, "AUTHENTICATION_REQUIRED", MISSING, 5));
        }
    }
    // OPTIONS: 204 with the methods of the route (ATIP-0037 2.3)
    if expect.is_none() && ctx.method == "OPTIONS" {
        return check_http_options(&ctx, &allowed);
    }
    let mut arguments = Map::new();
    if let (None, Some(operation), Some(route)) = (&expect, operation, route) {
        let (framing_expect, parsed) = check_http_framing(&ctx, operation, route, accepts_query);
        expect = framing_expect;
        arguments = parsed;
    }
    let call = operation.map(|operation| {
        let id = text(&operation["operation"]).into_owned();
        Request {
            operation: Some(id.clone()),
            attempted: Some(id),
            arguments: arguments.clone(),
            batch: None,
        }
    });
    if is_sse {
        return check_http_sse(&ctx, body, call.as_ref());
    }
    if response["status"] == 204 || response["status"] == 304 {
        return Vec::new();
    }
    if matches!(ctx.target, Target::OpenApi | Target::ApiCatalog) {
        return check_http_discovery(&ctx, expect.as_ref(), body);
    }
    let mut out = Vec::new();
    if !body.is_object()
        || (!body["ok"].is_boolean() && !(body["type"].is_string() && body["error"].is_object()))
    {
        out.push(bad(BODY, "the response body is one envelope"));
        return out;
    }
    let envelope = recorded_envelope("http", exchange).unwrap_or(Value::Null);
    let failure = response["status"]
        .as_f64()
        .is_some_and(|status| status >= 400.0);
    check_http_envelope_headers(&ctx, body, &envelope, failure, &mut out);
    if let Some(expect) = &expect {
        check_http_expected_failure(&ctx, expect, operation, &envelope, &mut out);
        return out;
    }
    let error = envelope["error"].as_object();
    if error.is_some_and(|error| error.get("code") == Some(&json!("AUTHENTICATION_REQUIRED")))
        && authenticated
        && (caller
            || (credential.is_none()
                && operation.is_some_and(|operation| open(&text(&operation["operation"])))))
    {
        out.push(bad(T10, "AUTHENTICATION_REQUIRED is not the answer to a request with a caller or to an open operation (T10 steps 3 and 5)"));
    }
    if let Target::ErrorEntry(code) = &ctx.target {
        check_http_error_entry(&ctx, code, &envelope, &mut out);
        return out;
    }
    let Some(operation) = operation else {
        return out;
    };
    if is_schema(operation) {
        if envelope["ok"] == true {
            out.extend(contract_problem(Shape::Catalog, &envelope));
        } else {
            out.extend(envelope_problems(catalog, &envelope, call.as_ref()));
        }
        out.extend(schema_answer_problems(catalog, &envelope, &arguments));
    } else {
        out.extend(envelope_problems(catalog, &envelope, call.as_ref()));
        out.extend(request_answer_problems(
            catalog, operation, &arguments, &envelope,
        ));
    }
    if (envelope["ok"] == true) != failure {
        let seen = Seen {
            response,
            headers: &ctx.response_headers,
            method: &ctx.method,
            path: &ctx.path,
            base,
        };
        out.extend(status_problems(
            catalog, operation, &envelope, &arguments, &seen,
        ));
    }
    out
}

/// The failure a framing step expects, against the response.
fn expect_problems(
    expect: &Expect,
    response: &Value,
    response_headers: &BTreeMap<String, String>,
) -> Vec<String> {
    let mut out = Vec::new();
    let body = &response["body"];
    if !body.is_object() || !body["error"].is_object() {
        return vec![bad(
            T10,
            format!(
                "a request that fails T10 step {} gets a failure envelope",
                expect.step
            ),
        )];
    }
    let envelope = omit(body, &["type", "title", "status", "detail", "instance"]);
    let error = &envelope["error"];
    let step = expect.step;
    if error["code"] != expect.code {
        out.push(bad(
            T10,
            format!(
                "the failure of T10 step {step} is {}, not {} (the first step that fails answers)",
                expect.code,
                js_text(error.get("code"))
            ),
        ));
    }
    let reason_ok = match error.get("reason") {
        None => expect.reasons.is_empty(),
        Some(reason) => expect.reasons.contains(&text(reason).as_ref()),
    };
    if !reason_ok {
        let wanted = if expect.reasons.is_empty() {
            "none".to_string()
        } else {
            expect.reasons.join(" or ")
        };
        out.push(bad(
            T10,
            format!(
                "the failure of T10 step {step} has reason {wanted}, not {}",
                js_text(error.get("reason"))
            ),
        ));
    }
    if let Some(field) = &expect.field
        && error["field"] != field.as_str()
    {
        out.push(bad(
            FIELD_FRAMING,
            format!(
                "a framing failure names field {} (T10), not {}",
                Value::from(field.as_str()),
                error
                    .get("field")
                    .map_or_else(|| "undefined".to_string(), Value::to_string)
            ),
        ));
    }
    if response["status"] != expect.status {
        out.push(bad(
            T10,
            format!(
                "status {}, expected {} (T1, T10)",
                js_text(response.get("status")),
                expect.status
            ),
        ));
    }
    for (name, value) in &expect.headers {
        if header(response_headers, name) != Some(value.as_str()) {
            out.push(bad(
                if *name == "allow" {
                    ALLOW
                } else {
                    ACCEPT_QUERY
                },
                format!("{} carries {name}: {value}", expect.status),
            ));
        }
    }
    if expect.status == 401 {
        out.extend(challenge_problems(
            header(response_headers, "www-authenticate"),
            &error["reason"],
        ));
        if error["reason"] == "MISSING" {
            for member in ["hint", "field", "expected"] {
                if error.get(member).is_some() {
                    out.push(bad(ENUMERATION, format!("a 401 MISSING tells a caller without a credential nothing: no error.{member} (ATIP-0017 2.1)")));
                }
            }
        }
        if response_headers.contains_key("accept-query") {
            out.push(bad(
                ENUMERATION,
                "an unauthenticated 401 carries no Accept-Query (ATIP-0017 2.1)",
            ));
        }
    }
    if expect.status == 413 && header(response_headers, "connection") != Some("close") {
        out.push(bad(T10, "a 413 carries Connection: close"));
    }
    if header(response_headers, "cache-control") != Some("no-store") {
        out.push(bad(CACHE, "a failure carries Cache-Control: no-store"));
    }
    out
}

/// What a status check reads of the exchange.
struct Seen<'a> {
    response: &'a Value,
    headers: &'a BTreeMap<String, String>,
    method: &'a str,
    path: &'a str,
    base: &'a str,
}

/// The status of an outcome and the headers it needs (ATIP-0014 Table T3, ATIP-0014 2, ATIP-0016 1, ATIP-0051 1.1).
fn status_problems(
    catalog: &Catalog,
    operation: &Value,
    envelope: &Value,
    arguments: &Map<String, Value>,
    seen: &Seen<'_>,
) -> Vec<String> {
    let mut out = Vec::new();
    let sh = |name: &str| header(seen.headers, name);
    let response = seen.response;
    let surface = catalog.surface();
    let operation_id = text(&operation["operation"]).into_owned();
    let verb = id::split(&operation_id).1;
    let meta = &envelope["meta"];
    let (want, rule) = if envelope["ok"] == true {
        let data = &envelope["data"];
        if operation.get("async").is_some() && meta["work"].is_object() {
            (202, STATUS_ACCEPTED)
        } else if operation["effect"] == "destructive" && data["committed"] == false {
            (200, STATUS_PREVIEW)
        } else if verb == "create"
            && arguments.get("dryRun") != Some(&Value::Bool(true))
            && operation.get("async").is_none()
        {
            (201, STATUS_CREATED)
        } else {
            (200, STATUS)
        }
    } else {
        let code = js_text(envelope["error"].get("code"));
        let rule = match condition_of(&code) {
            Some(Condition::Limited) => STATUS_LIMITED,
            Some(Condition::Unavailable) => STATUS_UNAVAILABLE,
            Some(Condition::Expired) if envelope["error"]["field"] == "/id" => STATUS_EXPIRED_ITEM,
            Some(Condition::Failed)
                if code_entry(catalog, &code).is_some_and(|entry| entry["verdict"] == true) =>
            {
                STATUS_VERDICT
            }
            _ if code == "UNVERIFIABLE" => STATUS_VERDICT,
            _ => STATUS,
        };
        (failure_status(catalog, envelope), rule)
    };
    if response["status"] != want {
        let timeout =
            condition_of(&js_text(envelope["error"].get("code"))) == Some(Condition::Timeout);
        let fix = if timeout && want == 503 && response["status"] == 504 {
            format!(": {TIMEOUT_504_FIX}")
        } else {
            String::new()
        };
        out.push(bad(
            rule,
            format!(
                "status {}, but the outcome is {want} (T3){fix}",
                js_text(response.get("status"))
            ),
        ));
    }
    let status = response["status"].as_u64();
    let error = envelope["error"].as_object();
    if status == Some(401) && sh("www-authenticate").is_none_or(str::is_empty) {
        out.push(bad(CHALLENGE, "401 carries WWW-Authenticate"));
    }
    if let Some(error) = error {
        match error.get("retryAfter") {
            Some(after) if sh("retry-after") != Some(text(after).as_ref()) => {
                out.push(bad(
                    RETRY_AFTER,
                    format!("Retry-After is error.retryAfter, {}", text(after)),
                ));
            }
            None if sh("retry-after").is_some() => {
                out.push(bad(RETRY_AFTER, "Retry-After only with error.retryAfter"));
            }
            _ => {}
        }
    }
    let cacheable = envelope["ok"] == true
        && status == Some(200)
        && (is_schema(operation) || operation_id.starts_with("skills."));
    if cacheable {
        if !is_cache_public(sh("cache-control")) {
            out.push(bad(
                CACHE,
                "a discovery or guide answer carries Cache-Control: public or private, max-age=<n>",
            ));
        }
        if sh("etag").is_none() {
            out.push(bad(ETAG, "a discovery or guide answer carries an ETag"));
        }
    } else if sh("cache-control") != Some("no-store") {
        out.push(bad(
            CACHE,
            "an operation response carries Cache-Control: no-store",
        ));
    }
    if catalog.methods(operation).contains(&"QUERY")
        && sh("accept-query") != Some("application/json")
        && status != Some(401)
    {
        out.push(bad(ACCEPT_QUERY, "every response from a route that accepts QUERY carries Accept-Query: application/json (ATIP-0037 2.2)"));
    }
    match status {
        Some(201) => {
            let collection = catalog.collection_of(&operation_id);
            let mut segments = vec![surface.to_string()];
            if let Some(parent) = collection.and_then(|collection| collection["parent"].as_str()) {
                segments.push(parent.to_string());
                segments.push(js_text(arguments.get("parent")));
            }
            segments.push(js_text(
                collection.and_then(|collection| collection.get("collection")),
            ));
            segments.push(js_text(envelope["data"].get("id")));
            let wanted = format!("{}/{}", seen.base, segments.join("/"));
            if sh("location") != Some(wanted.as_str()) {
                out.push(bad(LOCATION, format!("201 carries Location: {wanted}")));
            }
        }
        Some(202) => {
            if let Some(step) = list(&meta["next"]).iter().find(|step| step.is_object()) {
                let rendered = catalog
                    .operations
                    .get(text(&step["operation"]).as_ref())
                    .map(|_| {
                        let stripped = omit(&step["arguments"], &["wait", "timeout"]);
                        let stripped = if stripped.is_object() {
                            stripped
                        } else {
                            json!({})
                        };
                        render_http(
                            catalog,
                            seen.base,
                            &json!({"operation": step["operation"], "arguments": stripped}),
                        )
                    });
                let wanted = rendered
                    .filter(|rendered| rendered["method"] == "GET")
                    .map(|rendered| text(&rendered["path"]).into_owned());
                if sh("location") != wanted.as_deref() {
                    out.push(bad(
                        LOCATION,
                        wanted.map_or_else(
                            || {
                                "202 carries no Location when the monitor step renders to a QUERY"
                                    .to_string()
                            },
                            |wanted| format!("202 carries Location: {wanted}"),
                        ),
                    ));
                }
            }
        }
        _ => {
            if sh("location").is_some() {
                out.push(bad(LOCATION, "Location only on 201 and 202"));
            }
        }
    }
    let next_cursor = meta["page"]["nextCursor"].as_str();
    if seen.method == "GET" || seen.method == "HEAD" {
        if let Some(cursor) = next_cursor {
            let mut parts = seen.path.split('?');
            let path_only = parts.next().unwrap_or_default();
            let query = parts.next().unwrap_or_default();
            let mut params: Vec<String> = query
                .split('&')
                .filter(|param| !param.is_empty() && !param.starts_with("cursor="))
                .map(str::to_string)
                .collect();
            params.push(format!("cursor={}", encode_component(cursor)));
            let wanted = format!("<{path_only}?{}>; rel=\"next\"", params.join("&"));
            if sh("link") != Some(wanted.as_str()) {
                out.push(bad(
                    LINK,
                    format!("a GET list with nextCursor carries Link: {wanted}"),
                ));
            }
        } else if sh("link").is_some() {
            out.push(bad(LINK, "Link rel=next only with nextCursor"));
        }
    } else if sh("link").is_some_and(|link| link.contains("rel=\"next\"")) {
        out.push(bad(
            LINK,
            "a QUERY list answer carries no rel=next Link (ATIP-0014 2)",
        ));
    }
    out
}

fn sorted_keys(value: &Value) -> Vec<&str> {
    value.as_object().map_or_else(Default::default, |object| {
        object.keys().map(String::as_str).collect()
    })
}

/// The first difference of a served OpenAPI document from the one derived from the catalog (ATIP-0052 1.1), as a
/// problem line.
pub(crate) fn open_api_difference(actual: &Value, derived: &Value) -> Option<String> {
    if !actual.is_object() {
        return Some(bad(OAS_VERSION, "openapi.json is one JSON object"));
    }
    if actual["openapi"] != derived["openapi"] {
        return Some(bad(
            OAS_VERSION,
            format!(
                "openapi is {}, expected {}",
                js_text(actual.get("openapi")),
                js_text(derived.get("openapi"))
            ),
        ));
    }
    if !same(&actual["info"], &derived["info"]) {
        return Some(bad(OAS_INFO, "info differs from the derivation"));
    }
    let empty = json!({});
    let paths = if actual["paths"].is_object() {
        &actual["paths"]
    } else {
        &empty
    };
    let wanted = &derived["paths"];
    // `serde_json::Map` keeps its keys sorted, so the key lists are already in the order check.ts sorts them into.
    if sorted_keys(paths) != sorted_keys(wanted) {
        return Some(bad(
            OAS_PATHS,
            format!(
                "paths {} differ from {}",
                sorted_keys(paths).join(" "),
                sorted_keys(wanted).join(" ")
            ),
        ));
    }
    for (path, methods) in wanted.as_object().into_iter().flatten() {
        let held = &paths[path.as_str()];
        if !held.is_object() || sorted_keys(held) != sorted_keys(methods) {
            let found = if held.is_object() {
                sorted_keys(held).join(" ")
            } else {
                "none".to_string()
            };
            return Some(bad(
                OAS_METHODS,
                format!(
                    "{path}: methods {found} differ from {}",
                    sorted_keys(methods).join(" ")
                ),
            ));
        }
        for (method, operation) in methods.as_object().into_iter().flatten() {
            let served = &held[method.as_str()];
            if !served.is_object() {
                return Some(bad(OAS_METHODS, format!("{path} {method}: not an object")));
            }
            if served["operationId"] != operation["operationId"] {
                return Some(bad(
                    OAS_OPERATION_ID,
                    format!(
                        "{path} {method}: operationId {}, expected {}",
                        js_text(served.get("operationId")),
                        js_text(operation.get("operationId"))
                    ),
                ));
            }
            for key in [
                "summary",
                "description",
                "x-atip-effect",
                "x-atip-idempotency",
            ] {
                if !same(&served[key], &operation[key]) {
                    return Some(bad(OAS_MEMBERS, format!("{path} {method}: {key} differs")));
                }
            }
            for (key, rule, what) in [
                ("parameters", OAS_PARAMETERS, "parameters differ"),
                ("requestBody", OAS_REQUEST_BODY, "requestBody differs"),
                ("responses", OAS_RESPONSES, "responses differ"),
            ] {
                if !same(&served[key], &operation[key]) {
                    return Some(bad(rule, format!("{path} {method}: {what}")));
                }
            }
            if !same(served, operation) {
                return Some(bad(OAS_MEMBERS, format!("{path} {method} differs")));
            }
        }
    }
    if !same(&actual["components"], &derived["components"]) {
        return Some(bad(OAS_COMPONENTS, "components differ from the derivation"));
    }
    (!same(actual, derived)).then(|| bad(OAS_INFO, "the document differs from the derivation"))
}
