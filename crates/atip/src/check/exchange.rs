//! Recorded sessions of a binding (`examples/<binding>/*.json`, the form `examples/README.md` defines) against the
//! binding's tables (T1 to T11): the requests a step renders to (T9), the scenarios of `examples/core`, the answers of
//! `schema`, and the CLI exchanges. The HTTP and MCP exchanges are in `http_exchange` and `mcp_exchange`.

use std::collections::BTreeMap;

use serde_json::{Map, Value, json};

use super::argv::{parse_argv, render_cli_forms};
use super::catalog_rules::catalog_problems;
use super::envelope_rules::{
    FRAMING_REASONS, contract_problem, envelope_problems, rest_of, stream_problems,
};
use super::input::{
    ID_DOT, ID_PATTERN_RULE, ID_VERB, PARENT_DOT, PARENT_PATTERN, PARENT_VERB, Q_BARE_ARRAY,
    Q_CONDITIONS, Q_DEPTH, Q_EMPTY, Q_INCLUDE_FIELDS, Q_LIST_ITEMS, Q_MAX_LIMIT, Q_NULL, Q_OPERAND,
    Q_OPERATOR, Q_OPTION, Q_RELATION, Q_SORT, Q_SORT_TWICE, Q_UNKNOWN_FIELD, input_problems,
};
use super::json::{list, omit, same, text};
use super::{Request, bad, http_exchange, mcp_exchange, rule_of};
use crate::catalog::{Catalog, RouteSegment};
use crate::condition::is_finer_input_code;
use crate::doc::Binding;
use crate::error::Error;
use crate::http::{Target, resolve};
use crate::id;
use crate::schema::Shape;
use crate::step::{CONTROL_ARGUMENTS, encode_component, encode_segment, sf_string};

const BINDING: &str = "exchange.binding";
pub(crate) const SHAPE: &str = "exchange.shape";
const ARGUMENTS_DIFFER: &str = "cli.flags-and-input-differ";
const STEP: &str = "exchange.from-without-step";
const RENDERING: &str = "exchange.step-not-rendered";
const SCENARIO: &str = "exchange.scenario-differs";
const SCENARIO_UNKNOWN: &str = "exchange.scenario-unknown";
const SAME_ARGUMENTS: &str = "exchange.same-arguments-other-answer";
pub(crate) const ENUMERATION: &str = "http.401-missing-answers-differ";

pub(crate) const SCHEMA_ANSWER: &str = "schema.answer-differs";
const SCHEMA_META: &str = "schema.answer-meta";
const SCHEMA_BROKEN: &str = "schema.answer-for-broken-input";
pub(crate) const SCHEMA_REFUSAL: &str = "schema.refusal-code";
const SCHEMA_UNKNOWN: &str = "schema.answers-unknown";
const SCHEMA_WARNINGS: &str = "schema.empty-registry-expected";

const CLI_ARGV: &str = "cli.request-words";
const CLI_JSON: &str = "cli.no-json-flag";
const CLI_EXIT: &str = "cli.exit-status";
const CLI_STDOUT: &str = "cli.stdout";
const CLI_STDOUT_COUNT: &str = "cli.stdout-document-count";
const CLI_STREAM_OUTPUT: &str = "cli.stream-success-as-one-envelope";
const CLI_MALFORMED: &str = "cli.malformed-argv";

const REQ_REFUSAL: &str = "input.refusal-reason-differs";
const REQ_TOO_COMPLEX: &str = "query.limit-answered-invalid";
const REQ_ACCEPTED: &str = "input.accepted-though-invalid";
const REQ_FIELD: &str = "input.refusal-field-differs";

/// The operations of the reference tool whose answer is fixed by their arguments alone (no store, no clock, no earlier
/// request): within one session, equal arguments get equal answers.
const FIXED_BY_ARGUMENTS: [&str; 1] = ["build"];

/// The documents of `examples/core` a session refers to: the catalog, the envelopes and the streams, by file name without
/// the extension.
#[derive(Debug, Clone, Default)]
pub struct Reference {
    pub catalog: Catalog,
    pub envelopes: BTreeMap<String, Value>,
    pub streams: BTreeMap<String, Vec<Value>>,
}

/// The documents of a session the exchange file replaces in the reference catalog.
fn replaced(file: &Value) -> Vec<&Value> {
    ["schemas", "operations", "collections"]
        .iter()
        .flat_map(|key| list(&file["catalog"][*key]))
        .collect()
}

/// One block of an SSE body: optional `id:` lines, `event:`, `data:` and any other line.
pub(crate) struct SseEvent {
    pub(crate) ids: Vec<String>,
    pub(crate) event: Option<String>,
    pub(crate) data: Option<String>,
    pub(crate) other: Vec<String>,
}

pub(crate) fn sse_events(body: &str) -> Vec<SseEvent> {
    body.split("\n\n")
        .filter(|block| !block.is_empty())
        .map(|block| {
            let mut event = SseEvent {
                ids: Vec::new(),
                event: None,
                data: None,
                other: Vec::new(),
            };
            for line in block.split('\n') {
                if let Some(id) = line.strip_prefix("id: ") {
                    event.ids.push(id.to_string());
                } else if let Some(name) = line.strip_prefix("event: ") {
                    event.event = Some(name.to_string());
                } else if let Some(data) = line.strip_prefix("data: ") {
                    event.data = Some(data.to_string());
                } else {
                    event.other.push(line.to_string());
                }
            }
            event
        })
        .collect()
}

/// The envelope an exchange recorded, whatever the binding.
pub(crate) fn recorded_envelope(binding: &str, exchange: &Value) -> Option<Value> {
    let response = &exchange["response"];
    match binding {
        "cli" => list(&response["stdout"]).last().cloned(),
        "mcp" => {
            if response["result"].is_object() {
                response["result"].get("structuredContent").cloned()
            } else if response["error"].is_object() {
                response["error"].get("data").cloned()
            } else {
                None
            }
        }
        _ => {
            let body = &response["body"];
            if !body.is_object() {
                return None;
            }
            if body["error"].is_object() && body["type"].is_string() {
                Some(omit(
                    body,
                    &["type", "title", "status", "detail", "instance"],
                ))
            } else {
                Some(body.clone())
            }
        }
    }
}

/// The step an exchange follows (`from`): a `meta.next` step or the hint of an earlier answer.
fn rendered_step(binding: &str, exchange: &Value, all: &[Value]) -> Option<Value> {
    let from = exchange.get("from")?;
    let source = from["exchange"]
        .as_u64()
        .and_then(|at| all.get(usize::try_from(at).ok()?))?;
    let envelope = recorded_envelope(binding, source)?;
    if from["hint"] == true {
        return envelope["error"]["hint"]
            .as_object()
            .map(|_| envelope["error"]["hint"].clone());
    }
    let at = from["next"].as_u64().unwrap_or(0);
    list(&envelope["meta"]["next"])
        .get(usize::try_from(at).ok()?)
        .cloned()
}

/// Whether an answer is a refusal before the operation ran (ATIP-0024 1.1 step 1), which no argument of the operation decides.
fn refused_before_the_operation(envelope: Option<&Value>) -> bool {
    let Some(error) = envelope
        .map(|envelope| &envelope["error"])
        .filter(|error| error.is_object())
    else {
        return false;
    };
    if error["code"] == "AUTHENTICATION_REQUIRED" {
        return true;
    }
    if error["code"] == "INPUT_INVALID" {
        return error["reason"] == "WRONG_TOOL"
            || FRAMING_REASONS.contains(&text(&error["reason"]).as_ref());
    }
    error["code"] == "INPUT_TOO_LARGE" && error["reason"] == "TOO_MANY_BYTES"
}

/// The operation a recorded request names, and the request without what does not belong to the arguments.
fn requested_operation(
    binding: &str,
    exchange: &Value,
    catalog: &Catalog,
    base: &str,
) -> Option<(String, Value)> {
    let request = &exchange["request"];
    match binding {
        "cli" => {
            let argv: Vec<String> = request["argv"]
                .as_array()?
                .iter()
                .map(|word| text(word).into_owned())
                .collect();
            let parsed = parse_argv(catalog, &argv);
            // a malformed argv gives no arguments an answer could be fixed by
            parsed
                .operation
                .filter(|_| parsed.malformed.is_none())
                .map(|operation| (operation, Value::Object(parsed.arguments)))
        }
        "http" => {
            let path = text(&request["path"]);
            let Target::Route(route) =
                resolve(catalog, base, path.split('?').next().unwrap_or_default())
            else {
                return None;
            };
            let operation = route.operation(catalog, &text(&request["method"]))?;
            Some((
                text(&operation["operation"]).into_owned(),
                request_of(binding, exchange),
            ))
        }
        _ => {
            let inner = &request["params"]["arguments"];
            inner["operation"]
                .as_str()
                .map(|operation| (operation.to_string(), request_of(binding, exchange)))
        }
    }
}

/// The rules over one exchange file of a binding (T1 to T11): one line per problem, empty when the session is right.
pub fn exchange_problems(file: &Value, reference: &Reference) -> Vec<String> {
    let mut out = Vec::new();
    let binding = text(&file["binding"]).into_owned();
    let binding_kind = match binding.as_str() {
        "cli" => Binding::Cli,
        "http" => Binding::Http,
        "mcp" => Binding::Mcp,
        _ => {
            return vec![bad(
                BINDING,
                format!("binding {binding} is none of cli, http, mcp"),
            )];
        }
    };
    let Some(exchanges) = file["exchanges"].as_array() else {
        return vec![bad(
            SHAPE,
            "an exchange file has binding, tool and exchanges",
        )];
    };
    let stdio = binding == "mcp" && file["transport"] == "stdio";
    // A session may talk to the reference catalog with some operation documents replaced; that catalog is judged too.
    let mut served = reference.catalog.clone();
    for document in replaced(file) {
        served = substitute(&served, document);
    }
    if file.get("catalog").is_some() {
        out.extend(catalog_problems(&served));
    }
    let catalog = served.project(binding_kind, stdio);
    let base = file["base"].as_str().unwrap_or_default();
    let mut arguments_of: BTreeMap<String, Value> = BTreeMap::new();
    let mut missing_401: Option<Value> = None;
    let mut state = mcp_exchange::State::default();
    let mut fixed_answers: BTreeMap<String, (Value, usize)> = BTreeMap::new();
    for (index, exchange) in exchanges.iter().enumerate() {
        let at = format!("exchange {index}");
        if let (Some(scenario), "cli", Some(argv)) = (
            exchange["scenario"].as_str(),
            binding.as_str(),
            exchange["request"]["argv"].as_array(),
        ) {
            let words: Vec<String> = argv.iter().map(|word| text(word).into_owned()).collect();
            let parsed = parse_argv(&catalog, &words);
            if parsed.malformed.is_none() {
                let key = json!([parsed.operation, parsed.arguments, parsed.batch]);
                if arguments_of
                    .get(scenario)
                    .is_some_and(|first| !same(first, &key))
                {
                    out.push(bad(ARGUMENTS_DIFFER, format!("{at}: the argv gives other arguments than an earlier exchange with the same answer")));
                }
                arguments_of.insert(scenario.to_string(), key);
            }
        }
        let problems = match binding.as_str() {
            "cli" => cli_exchange(exchange, &catalog),
            "http" => {
                http_exchange::http_exchange(exchange, &catalog, base, file.get("authentication"))
            }
            _ => mcp_exchange::mcp_exchange(exchange, &catalog, reference, &mut state),
        };
        out.extend(
            problems
                .iter()
                .map(|problem| bad(rule_of(problem), format!("{at}: {}", rest_of(problem)))),
        );
        let step = rendered_step(&binding, exchange, exchanges);
        if exchange.get("from").is_some() && step.is_none() {
            out.push(bad(
                STEP,
                format!("{at}: from names a step that does not exist"),
            ));
        }
        if let Some(step) = step.filter(Value::is_object) {
            let rendered = render_request(&binding, &step, base, &catalog);
            let actual = request_of(&binding, exchange);
            if !rendered
                .iter()
                .any(|candidate| same_request(candidate, &actual))
            {
                out.push(bad(
                    RENDERING,
                    format!("{at}: the request is not the rendering of the step it follows (T9): expected {}", rendered.first().unwrap_or(&Value::Null)),
                ));
            }
        }
        if exchange["scenario"].is_string() {
            out.extend(scenario_problems(&binding, exchange, reference, &at));
        }
        let response = &exchange["response"];
        let body = &response["body"];
        if binding == "http"
            && body["error"].is_object()
            && response["status"] == 401
            && body["error"]["code"] == "AUTHENTICATION_REQUIRED"
            && body["error"]["reason"] == "MISSING"
        {
            let mut stripped = body.clone();
            if let Some(meta) = stripped["meta"].as_object_mut() {
                meta.retain(|key, _| !key.starts_with("x-"));
            }
            let key = json!([
                response["status"],
                response
                    .get("headers")
                    .cloned()
                    .unwrap_or_else(|| json!({})),
                stripped
            ]);
            match &missing_401 {
                Some(first) if !same(first, &key) => out.push(bad(
                    ENUMERATION,
                    format!("{at}: the 401 MISSING answer differs from an earlier one of the session; a caller without a credential could tell which routes exist (ATIP-0017 2.1)"),
                )),
                Some(_) => {}
                None => missing_401 = Some(key),
            }
        }
        if let Some((operation, request)) = requested_operation(&binding, exchange, &catalog, base)
            && FIXED_BY_ARGUMENTS.contains(&operation.as_str())
            && !refused_before_the_operation(recorded_envelope(&binding, exchange).as_ref())
        {
            let key = json!([operation, request]).to_string();
            let answer = response
                .get("result")
                .or_else(|| response.get("body"))
                .unwrap_or(response)
                .clone();
            match fixed_answers.get(&key) {
                None => {
                    fixed_answers.insert(key, (answer, index));
                }
                Some((first, first_at)) if !same(first, &answer) => out.push(bad(
                    SAME_ARGUMENTS,
                    format!("{at}: the request of exchange {first_at}, answered otherwise: {operation} answers the same arguments the same way"),
                )),
                Some(_) => {}
            }
        }
    }
    out
}

/// Two requests are the same; a CLI `--input=<json>` word is compared as parsed JSON.
fn same_request(a: &Value, b: &Value) -> bool {
    if let (Some(a), Some(b)) = (a.as_array(), b.as_array())
        && a.iter().chain(b).all(Value::is_string)
    {
        let word = |word: &Value| -> Value {
            let raw = text(word);
            match raw
                .strip_prefix("--input=")
                .and_then(|json| serde_json::from_str::<Value>(json).ok())
            {
                Some(parsed) => json!({ "input": parsed }),
                None => Value::from(raw.as_ref()),
            }
        };
        return a.len() == b.len() && a.iter().zip(b).all(|(x, y)| same(&word(x), &word(y)));
    }
    same(a, b)
}

/// `String(value)` as JavaScript writes an absent member: `undefined`.
pub(crate) fn js_text(value: Option<&Value>) -> String {
    value.map_or_else(|| "undefined".to_string(), |value| text(value).into_owned())
}

/// The path of a step's request (ATIP-0037 4 step 2).
pub(crate) fn render_path(
    catalog: &Catalog,
    base: &str,
    operation: &Value,
    arguments: &Map<String, Value>,
) -> String {
    let mut path = base.to_string();
    for segment in catalog.route(operation) {
        let word = match segment {
            RouteSegment::Literal(word) => word.to_string(),
            RouteSegment::Id => js_text(arguments.get("id")),
            RouteSegment::Parent => js_text(arguments.get("parent")),
        };
        path.push('/');
        path.push_str(&encode_segment(&word));
    }
    path
}

/// T9 (ATIP-0037 4): the request a step renders to.
pub(crate) fn render_http(catalog: &Catalog, base: &str, step: &Value) -> Value {
    let empty = Map::new();
    let arguments = step["arguments"].as_object().unwrap_or(&empty);
    let Some(operation) = catalog.operations.get(text(&step["operation"]).as_ref()) else {
        return Value::Null;
    };
    let mut params: Vec<String> = Vec::new();
    for name in CONTROL_ARGUMENTS {
        let Some(value) = arguments.get(name) else {
            continue;
        };
        let rendered = match value {
            Value::Array(items) => items
                .iter()
                .map(|item| encode_component(&text(item)))
                .collect::<Vec<_>>()
                .join(","),
            other => encode_component(&text(other)),
        };
        params.push(format!("{name}={rendered}"));
    }
    let item = catalog.is_item_operation(operation);
    let body: Map<String, Value> = arguments
        .iter()
        .filter(|(name, _)| {
            !(CONTROL_ARGUMENTS.contains(&name.as_str())
                || *name == "idempotencyKey"
                || *name == "parent"
                || (item && *name == "id"))
        })
        .map(|(name, value)| (name.clone(), value.clone()))
        .collect();
    let verb = id::split(&text(&operation["operation"])).1.to_string();
    let method = if operation["effect"] == "read" {
        if body.is_empty() { "GET" } else { "QUERY" }
    } else {
        match verb.as_str() {
            "update" => "PATCH",
            "delete" => "DELETE",
            _ => "POST",
        }
    };
    let query = if params.is_empty() {
        String::new()
    } else {
        format!("?{}", params.join("&"))
    };
    let mut out = Map::new();
    out.insert("method".into(), Value::from(method));
    out.insert(
        "path".into(),
        Value::from(format!(
            "{}{query}",
            render_path(catalog, base, operation, arguments)
        )),
    );
    if let Some(key) = arguments.get("idempotencyKey").and_then(Value::as_str) {
        out.insert("idempotencyKey".into(), Value::from(sf_string(key)));
    }
    if method != "GET" && method != "DELETE" {
        out.insert("body".into(), Value::Object(body));
    }
    Value::Object(out)
}

/// The requests a step renders to on a binding (T9).
fn render_request(binding: &str, step: &Value, base: &str, catalog: &Catalog) -> Vec<Value> {
    match binding {
        "cli" => {
            if step.get("operation").is_none() {
                return vec![json!([])];
            }
            render_cli_forms(catalog, step)
                .into_iter()
                .map(|argv| Value::Array(argv.into_iter().map(Value::from).collect()))
                .collect()
        }
        "http" => vec![render_http(catalog, base, step)],
        _ => {
            let effect = catalog
                .operations
                .get(text(&step["operation"]).as_ref())
                .map_or_else(|| Value::from(""), |operation| operation["effect"].clone());
            vec![json!({
                "name": effect,
                "arguments": {"operation": step["operation"], "arguments": step.get("arguments").cloned().unwrap_or_else(|| json!({}))},
            })]
        }
    }
}

/// The request an exchange recorded, in the form a rendering is compared with.
pub(crate) fn request_of(binding: &str, exchange: &Value) -> Value {
    let request = &exchange["request"];
    match binding {
        "cli" => request["argv"].clone(),
        "http" => {
            let mut out = Map::new();
            out.insert("method".into(), request["method"].clone());
            out.insert("path".into(), request["path"].clone());
            if let Some((_, key)) = request["headers"].as_object().and_then(|headers| {
                headers
                    .iter()
                    .find(|(name, _)| name.eq_ignore_ascii_case("idempotency-key"))
            }) {
                out.insert("idempotencyKey".into(), key.clone());
            }
            if request["method"] != "GET" && request["method"] != "DELETE" {
                out.insert(
                    "body".into(),
                    request.get("body").cloned().unwrap_or_else(|| json!({})),
                );
            }
            Value::Object(out)
        }
        _ => {
            let params = &request["params"];
            let arguments = &params["arguments"];
            json!({
                "name": params["name"],
                "arguments": {"operation": arguments["operation"], "arguments": arguments.get("arguments").cloned().unwrap_or_else(|| json!({}))},
            })
        }
    }
}

/// The envelope of a scenario of `examples/core` equals the one the exchange records, on every binding.
fn scenario_problems(
    binding: &str,
    exchange: &Value,
    reference: &Reference,
    at: &str,
) -> Vec<String> {
    let scenario = text(&exchange["scenario"]).into_owned();
    let stream = reference.streams.get(&scenario);
    let single = reference.envelopes.get(&scenario);
    if stream.is_none() && single.is_none() {
        return vec![bad(
            SCENARIO_UNKNOWN,
            format!("{at}: scenario {scenario} is no document of core/"),
        )];
    }
    let response = &exchange["response"];
    let differs = |what: String| vec![bad(SCENARIO, format!("{at}: {what}"))];
    let single_value = single.cloned().unwrap_or(Value::Null);
    let recorded = || recorded_envelope(binding, exchange).unwrap_or(Value::Null);
    match binding {
        "cli" => {
            let lines = Value::Array(list(&response["stdout"]).to_vec());
            if let Some(stream) = stream {
                return if same(&lines, &Value::Array(stream.clone())) {
                    Vec::new()
                } else {
                    differs(format!("stdout differs from core/{scenario}.ndjson"))
                };
            }
            if same(&lines, &Value::Array(vec![single_value])) {
                Vec::new()
            } else {
                differs(format!("the envelope differs from core/{scenario}.json"))
            }
        }
        "http" => {
            if let Some(stream) = stream {
                let events: Vec<Value> = sse_events(&text(&response["body"]))
                    .into_iter()
                    .map(|event| {
                        event
                            .data
                            .and_then(|data| serde_json::from_str(&data).ok())
                            .unwrap_or(Value::Null)
                    })
                    .collect();
                return if same(&Value::Array(events), &Value::Array(stream.clone())) {
                    Vec::new()
                } else {
                    differs(format!("the SSE events differ from core/{scenario}.ndjson"))
                };
            }
            if same(&recorded(), &single_value) {
                Vec::new()
            } else {
                differs(format!("the envelope differs from core/{scenario}.json"))
            }
        }
        _ => {
            if let Some(stream) = stream {
                let events: Vec<Value> = stream
                    .iter()
                    .filter(|line| line["type"] == "event")
                    .map(|line| Value::from(line["data"].to_string()))
                    .collect();
                let messages: Vec<Value> = list(&exchange["notifications"])
                    .iter()
                    .map(|note| {
                        let message = &note["params"]["message"];
                        match serde_json::from_str::<Value>(&text(message)) {
                            Ok(parsed) => Value::from(parsed.to_string()),
                            Err(_) => message.clone(),
                        }
                    })
                    .collect();
                if !messages.is_empty() && !same(&Value::Array(messages), &Value::Array(events)) {
                    return differs(format!(
                        "the progress messages are not the events of core/{scenario}.ndjson"
                    ));
                }
                let end = stream
                    .last()
                    .map_or(Value::Null, |line| line["result"].clone());
                return if same(&recorded(), &end) {
                    Vec::new()
                } else {
                    differs(format!(
                        "the result differs from the end line of core/{scenario}.ndjson"
                    ))
                };
            }
            if response["result"]["resultType"] == "task"
                || (response["result"].is_object() && exchange["request"]["method"] == "tasks/get")
            {
                return Vec::new();
            }
            if same(&recorded(), &single_value) {
                Vec::new()
            } else {
                differs(format!("the envelope differs from core/{scenario}.json"))
            }
        }
    }
}

/// The `schema` operation answers the catalog's own documents (ATIP-0022), in the binding's projection; arguments that
/// break its input rules are refused as input before any lookup (ATIP-0024 1.1).
pub fn schema_answer_problems(
    catalog: &Catalog,
    envelope: &Value,
    arguments: &Map<String, Value>,
) -> Vec<String> {
    let schema = catalog.operations.get("schema");
    let document = Value::Object(arguments.clone());
    let broken =
        schema.is_some_and(|schema| !input_problems(catalog, schema, &document, &[]).is_empty());
    let expected = catalog.schema_answer(arguments);
    let meta = &envelope["meta"];
    if envelope["ok"] == true {
        if broken {
            return vec![bad(
                SCHEMA_BROKEN,
                format!("the schema operation answers although {document} breaks its input rules"),
            )];
        }
        let Ok(data) = expected else {
            return vec![bad(
                SCHEMA_UNKNOWN,
                format!("the schema operation answers although {document} names nothing"),
            )];
        };
        let mut out = Vec::new();
        // a tree that may leave entries out may also be whole (ATIP-0022 3.1)
        let whole = data["kind"] == "tree"
            && data.get("query").is_none()
            && same(&envelope["data"], &catalog.tree);
        if !whole && !same(&envelope["data"], &data) {
            out.push(bad(
                SCHEMA_ANSWER,
                "the schema answer differs from the catalog's document",
            ));
        }
        if meta["operation"] != "schema" || meta["schemaVersion"] != meta["contractVersion"] {
            out.push(bad(
                SCHEMA_META,
                "a schema answer has meta.operation schema and its contract minor as meta.schemaVersion",
            ));
        }
        return out;
    }
    let code = &envelope["error"]["code"];
    if broken {
        let declared = schema.is_some_and(|schema| {
            list(&schema["constraints"])
                .iter()
                .any(|constraint| constraint["code"] == *code)
        });
        return if code == "INPUT_INVALID" || declared {
            Vec::new()
        } else {
            vec![bad(
                SCHEMA_REFUSAL,
                format!(
                    "the schema operation refuses input that breaks its rules with {}, expected INPUT_INVALID",
                    text(code)
                ),
            )]
        };
    }
    let (wanted_code, wanted_field) = match &expected {
        Ok(_) => (None, None),
        Err(refusal) => (Some(refusal.code), Some(refusal.field)),
    };
    if wanted_code.map_or(Value::Null, Value::from) != *code {
        return vec![bad(
            SCHEMA_REFUSAL,
            format!(
                "the schema operation refuses with {}, expected {}",
                text(code),
                wanted_code.unwrap_or("undefined")
            ),
        )];
    }
    let error = &envelope["error"];
    if let Some(field) = wanted_field
        && error["field"] != field
    {
        return vec![bad(
            SCHEMA_REFUSAL,
            format!(
                "the schema refusal names field {}, expected {field}",
                error
                    .get("field")
                    .map_or_else(|| "undefined".to_string(), Value::to_string)
            ),
        )];
    }
    let bare = error.get("expected").is_some()
        && arguments.contains_key("warning")
        && catalog.warnings.is_empty();
    if bare {
        vec![bad(
            SCHEMA_WARNINGS,
            "an unknown warning on an empty warning registry carries no expected (ATIP-0022 1.4)",
        )]
    } else {
        Vec::new()
    }
}

/// Whether `envelope` answers a malformed argv as ATIP-0033 2.4 asks: `INPUT_INVALID` with the reason and `field` of
/// `refusal`, or a finer code registered in its place (ATIP-0002 4.2), whose reason and `field` are its own.
fn refuses_malformed(envelope: &Value, refusal: &Error) -> bool {
    if envelope["ok"] != false {
        return false;
    }
    let error = &envelope["error"];
    if error["code"] == "INPUT_INVALID" {
        return error["reason"].as_str() == refusal.reason_name()
            && error["field"].as_str() == refusal.field_pointer();
    }
    is_finer_input_code(&text(&error["code"]))
}

fn cli_exchange(exchange: &Value, catalog: &Catalog) -> Vec<String> {
    let mut out = Vec::new();
    let Some(argv) = exchange["request"]["argv"]
        .as_array()
        .filter(|argv| argv.iter().all(Value::is_string))
    else {
        return vec![bad(
            CLI_ARGV,
            "request.argv is a list of words without the tool name",
        )];
    };
    let words: Vec<String> = argv.iter().map(|word| text(word).into_owned()).collect();
    let parsed = parse_argv(catalog, &words);
    if !words.iter().any(|word| word == "--json") {
        out.push(bad(CLI_JSON, "the request has no --json"));
    }
    let response = &exchange["response"];
    let stdout = list(&response["stdout"]);
    if !response["exit"].is_number() {
        out.push(bad(CLI_EXIT, "the response has an exit status"));
        return out;
    }
    if stdout.is_empty() {
        out.push(bad(CLI_STDOUT, "stdout holds at least one document"));
        return out;
    }
    let request = Request {
        operation: parsed.operation.clone(),
        attempted: Some(parsed.attempted.clone()),
        arguments: parsed.arguments.clone(),
        batch: parsed.batch.clone(),
    };
    let operation = parsed
        .operation
        .as_deref()
        .and_then(|id| catalog.operations.get(id));
    let streams = operation.is_some_and(|operation| {
        list(&operation["outputs"])
            .iter()
            .any(|output| output["kind"] == "stream")
    });
    if stdout.len() > 1 && !streams {
        out.push(bad(
            CLI_STDOUT_COUNT,
            "stdout holds exactly one document unless the operation streams",
        ));
        return out;
    }
    let envelope: &Value = if stdout.len() > 1 || stdout[0]["type"] == "start" {
        out.extend(stream_problems(catalog, stdout, Some(&request)));
        let end = &stdout[stdout.len() - 1]["result"];
        if !end.is_object() {
            return out;
        }
        end
    } else {
        let envelope = &stdout[0];
        if !envelope["ok"].is_boolean() {
            out.push(bad(CLI_STDOUT, "stdout is one envelope"));
            return out;
        }
        if streams && envelope["ok"] == true {
            out.push(bad(
                CLI_STREAM_OUTPUT,
                "a stream operation's success is a stream",
            ));
        }
        if operation.is_some_and(|operation| operation["operation"] == "schema") {
            if envelope["ok"] == true {
                out.extend(contract_problem(Shape::Catalog, envelope));
            } else {
                out.extend(envelope_problems(catalog, envelope, Some(&request)));
            }
            if !parsed.unread {
                out.extend(schema_answer_problems(catalog, envelope, &parsed.arguments));
            }
        } else {
            out.extend(envelope_problems(catalog, envelope, Some(&request)));
            if let (Some(operation), None, false) = (operation, &parsed.batch, parsed.unread) {
                out.extend(request_answer_problems(
                    catalog,
                    operation,
                    &parsed.arguments,
                    envelope,
                ));
            }
        }
        envelope
    };
    if let Some(refusal) = &parsed.malformed {
        if !refuses_malformed(envelope, refusal) {
            out.push(bad(
                CLI_MALFORMED,
                format!(
                    "{}: the answer is INPUT_INVALID with reason {} and field \"{}\", or a finer code of its own",
                    refusal.message(),
                    refusal.reason_name().unwrap_or_default(),
                    refusal.field_pointer().unwrap_or_default()
                ),
            ));
        }
    } else if envelope["ok"] == true {
        // a success for an `--input` or a `json` word that is no JSON
        out.extend(
            parsed
                .problems
                .iter()
                .filter(|problem| !problem.starts_with("INPUT_CONFLICT"))
                .map(|problem| bad(REQ_ACCEPTED, problem)),
        );
    }
    let exit: u8 = if envelope["ok"] == true {
        0
    } else if envelope["error"]["refused"] == true {
        2
    } else {
        1
    };
    if response["exit"].as_f64() != Some(f64::from(exit)) {
        out.push(bad(
            CLI_EXIT,
            format!(
                "exit {}, but the outcome is {exit} (T3)",
                text(&response["exit"])
            ),
        ));
    }
    out
}

/// The refusal a problem of `input_problems` calls for, when its class is fixed by the spec (query and identifier rules).
fn refusal_of(problem: &str) -> Option<(&'static str, &'static str)> {
    let rule = rule_of(problem);
    if [Q_CONDITIONS, Q_DEPTH, Q_LIST_ITEMS].contains(&rule) {
        return Some(("INPUT_TOO_LARGE", "TOO_COMPLEX"));
    }
    let invalid_value = [
        Q_MAX_LIMIT,
        Q_OPERAND,
        Q_NULL,
        Q_EMPTY,
        Q_BARE_ARRAY,
        Q_SORT_TWICE,
        Q_OPTION,
        Q_INCLUDE_FIELDS,
        ID_PATTERN_RULE,
        ID_DOT,
        ID_VERB,
        PARENT_PATTERN,
        PARENT_DOT,
        PARENT_VERB,
    ];
    let reason = if rule == Q_UNKNOWN_FIELD {
        "UNKNOWN_FIELD"
    } else if rule == Q_OPERATOR {
        "OPERATOR_NOT_ALLOWED"
    } else if rule == Q_SORT {
        "SORT_NOT_ALLOWED"
    } else if rule == Q_RELATION {
        "RELATION_NOT_ALLOWED"
    } else if invalid_value.contains(&rule) {
        "INVALID_VALUE"
    } else {
        return None;
    };
    Some(("INPUT_INVALID", reason))
}

/// The recorded answer to a request agrees with the input rules: a request they refuse is not answered, and is refused
/// as they say.
pub(crate) fn request_answer_problems(
    catalog: &Catalog,
    operation: &Value,
    arguments: &Map<String, Value>,
    envelope: &Value,
) -> Vec<String> {
    let why = input_problems(catalog, operation, &Value::Object(arguments.clone()), &[]);
    let Some(first) = why.first() else {
        return Vec::new();
    };
    if envelope["ok"] == true {
        let rule = rule_of(first);
        let rule = if rule == ID_VERB || rule == PARENT_VERB {
            rule
        } else {
            REQ_ACCEPTED
        };
        return vec![bad(
            rule,
            format!("the request breaks the input rules but is answered ok: {first}"),
        )];
    }
    let Some((code, reason)) = refusal_of(first) else {
        return Vec::new();
    };
    let error = &envelope["error"];
    if !error.is_object() {
        return Vec::new();
    }
    if error["code"] == code && error["reason"] == reason {
        let pointer = rest_of(first)
            .split(' ')
            .next()
            .unwrap_or_default()
            .trim_end_matches(':');
        return if pointer.starts_with('/') && error["field"] != pointer {
            vec![bad(
                REQ_FIELD,
                format!(
                    "the request is refused at {pointer}, the first check that fails; the answer names {} (ATIP-0024 1.1 step 2)",
                    error
                        .get("field")
                        .map_or_else(|| "undefined".to_string(), Value::to_string)
                ),
            )]
        } else {
            Vec::new()
        };
    }
    if error["code"] != "INPUT_INVALID" && error["code"] != "INPUT_TOO_LARGE" {
        return Vec::new();
    }
    vec![bad(
        if code == "INPUT_TOO_LARGE" {
            REQ_TOO_COMPLEX
        } else {
            REQ_REFUSAL
        },
        format!(
            "the request is refused with {code}, reason {reason}; the answer says {}, reason {}",
            text(&error["code"]),
            text(&error["reason"])
        ),
    )]
}

/// The document under test is judged on its own: the derived `Input` and query layers of the affected `schemas` answers
/// follow it.
fn rederive(next: &mut Catalog, ids: &[String]) {
    for id in ids {
        let (Some(operation), Some(answer)) = (next.operations.get(id), next.schemas.get(id))
        else {
            continue;
        };
        let Some(schemas) = answer["schemas"].as_object() else {
            continue;
        };
        let mut kept: Map<String, Value> = schemas
            .iter()
            .filter(|(name, _)| {
                !(*name == "Input" || *name == "Include" || name.starts_with("Where"))
            })
            .map(|(name, schema)| (name.clone(), schema.clone()))
            .collect();
        kept.extend(next.operation_schemas(operation));
        let mut answer = answer.clone();
        answer["schemas"] = Value::Object(kept);
        next.schemas.insert(id.clone(), answer);
    }
}

/// A catalog with one `schema` answer's `data` replaced by `data`: the tree entry and the collection document follow an
/// operation document, the tree follows a collection document, and the derived schemas follow both. A tree of another
/// binding is judged in that binding's catalog (ATIP-0025 2.1).
pub fn substitute(base: &Catalog, data: &Value) -> Catalog {
    let projected = if data["kind"] == "tree" && data.get("query").is_none() {
        match data["binding"].as_str() {
            Some("http") => Some(base.project(Binding::Http, false)),
            Some("mcp") => Some(base.project(Binding::Mcp, false)),
            _ => None,
        }
    } else {
        None
    };
    let mut next = projected.unwrap_or_else(|| base.clone());
    match data["kind"].as_str() {
        Some("tree") => next.tree = data.clone(),
        Some("collection") => {
            let name = text(&data["collection"]).into_owned();
            next.collections.insert(name.clone(), data.clone());
            let mut entry = Map::new();
            entry.insert("collection".into(), data["collection"].clone());
            entry.insert("summary".into(), data["summary"].clone());
            for key in ["parent", "singleton", "singular", "item", "query"] {
                if let Some(value) = data.get(key) {
                    entry.insert(key.into(), value.clone());
                }
            }
            let entry = Value::Object(entry);
            if let Some(collections) = next
                .tree
                .get_mut("collections")
                .and_then(Value::as_array_mut)
            {
                for collection in collections
                    .iter_mut()
                    .filter(|collection| collection["collection"] == name.as_str())
                {
                    collection.clone_from(&entry);
                }
            }
            let prefix = format!("{name}.");
            let ids: Vec<String> = next
                .operations
                .keys()
                .filter(|id| id.starts_with(&prefix))
                .cloned()
                .collect();
            rederive(&mut next, &ids);
        }
        Some("operation") => {
            let id = text(&data["operation"]).into_owned();
            next.operations.insert(id.clone(), data.clone());
            let mut entry =
                json!({"operation": id, "summary": data["summary"], "effect": data["effect"]});
            if let Some(on) = data.get("on") {
                entry["on"] = on.clone();
            }
            match next
                .tree
                .get_mut("operations")
                .and_then(Value::as_array_mut)
            {
                Some(entries) => match entries
                    .iter_mut()
                    .find(|held| held["operation"] == id.as_str())
                {
                    Some(held) => held.clone_from(&entry),
                    None => entries.push(entry.clone()),
                },
                None => {
                    if let Some(tree) = next.tree.as_object_mut() {
                        tree.insert("operations".into(), json!([entry.clone()]));
                    }
                }
            }
            if let Some(owner) = id::split(&id).0
                && let Some(operations) = next
                    .collections
                    .get_mut(owner)
                    .and_then(|collection| collection.get_mut("operations"))
                    .and_then(Value::as_array_mut)
            {
                match operations
                    .iter_mut()
                    .find(|held| held["operation"] == id.as_str())
                {
                    Some(held) => *held = entry,
                    None => operations.push(entry),
                }
            }
            rederive(&mut next, &[id]);
        }
        Some("schemas") => {
            next.schemas
                .insert(text(&data["operation"]).into_owned(), data.clone());
        }
        Some("errors") => next.errors = list(&data["errors"]).to_vec(),
        Some("warnings") => next.warnings = list(&data["warnings"]).to_vec(),
        _ => {}
    }
    next
}
