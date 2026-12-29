//! The MCP binding (MCP `2026-07-28`), as pure functions a server calls: the three tools, the resolution of a
//! `tools/call`, `server/discover`, the Skills extension and the Tasks extension.
//!
//! - **Tools** (ATIP-0040 1, 4): `read`, `write` and `destructive`, each taking `{operation, arguments}` and serving
//!   the operations whose `effect` is its name; `tools/list` follows the catalog ([`tools_list_result`]); a step renders to a
//!   `tools/call` of the tool of its operation's effect ([`tool_name`], [`crate::Step::to_mcp`]).
//! - **Resolution** ([`resolve`], ATIP-0039 1.1): an unknown tool name is a JSON-RPC error; a missing operation, an unknown one,
//!   a collection without a verb, the wrong tool ([`wrong_tool`]), arguments over `input.maxBytes` and arguments that
//!   are no object are refusals in the tool result, in that order.
//! - **Protocol fields** ([`protocol_error`], ATIP-0012 2): every request carries the revision and the client's capabilities in
//!   `_meta`; another revision is `-32022`.
//! - **Discovery** ([`discover_result`], ATIP-0012 3.1) with the capabilities of the level, and the `instructions` whose first
//!   line points at `read` with `{"operation":"schema"}` ([`instructions`]).
//! - **Skills** ([`Skills`], ATIP-0053 1): each guide as `skill://<id>/SKILL.md` (and `references/full.md`), with its static
//!   manifest of SHA-256 digests and sizes, through `skills/list`, `skills/get`, `resources/list`,
//!   `resources/templates/list` and `resources/read`.
//! - **Tasks** (ATIP-0055 2): [`find_task`] looks a `taskId` up through the monitors, an answer is the task only when its
//!   `meta.work.id` equals the id, and the id is unknown (`-32602`) only when every monitor said it is no work the caller
//!   may see; [`task_result`] is a task object, the nested `result` without `resultType`. A task gets no progress.

use serde_json::{Map, Value, json};

use crate::catalog::Catalog;
use crate::condition::{Condition, condition_of};
use crate::doc::{Effect, Level};
use crate::envelope::line;
use crate::error::{Error, Hint};
use crate::id;
use crate::jcs::sha256_hex;

/// The three MCP tools, by effect, in the order `tools/list` gives them.
pub const TOOLS: [Effect; 3] = [Effect::Read, Effect::Write, Effect::Destructive];

/// The MCP tool that serves the operations of `effect`: the effect's word (`read`, `write`, `destructive`).
pub const fn tool_name(effect: Effect) -> &'static str {
    effect.as_str()
}

/// The effect whose tool is named `name`.
pub fn tool_effect(name: &str) -> Option<Effect> {
    TOOLS.into_iter().find(|effect| tool_name(*effect) == name)
}

/// The ids of the operations of `effect` in the order of `tree.operations`: what the tool of that effect serves, and
/// the `enum` of its `operation` (ATIP-0040 4.1).
pub fn operations_of(catalog: &Catalog, effect: Effect) -> Vec<&str> {
    catalog
        .entries()
        .iter()
        .filter(|entry| entry["effect"] == tool_name(effect))
        .filter_map(|entry| entry["operation"].as_str())
        .collect()
}

/// The `inputSchema` of a tool serving `operations` (ATIP-0040 4.1): `{operation, arguments?}`, `operation` one of
/// the operation ids, which Streamable HTTP clients mirror into `Mcp-Param-Operation`.
pub fn input_schema(operations: &[&str]) -> Value {
    json!({
        "type": "object",
        "required": ["operation"],
        "additionalProperties": false,
        "properties": {
            "operation": {
                "type": "string",
                "enum": operations,
                "x-mcp-header": "Operation",
            },
            "arguments": {"type": "object"},
        },
    })
}

/// The `outputSchema` every tool shares (ATIP-0040 4.1): the minimal envelope.
pub fn output_schema() -> Value {
    json!({"type": "object", "required": ["ok", "meta"], "properties": {"ok": {"type": "boolean"}}})
}

/// The annotations of the tool of `effect` (ATIP-0040 4.2, Table T3b): `read` is read-only and says nothing else;
/// `write` and `destructive` are not read-only, only `destructive` is destructive, and neither is idempotent as a tool.
pub fn annotations(effect: Effect) -> Value {
    match effect {
        Effect::Read => json!({"readOnlyHint": true}),
        Effect::Write | Effect::Destructive => json!({
            "readOnlyHint": false,
            "destructiveHint": effect == Effect::Destructive,
            "idempotentHint": false,
        }),
    }
}

fn description(effect: Effect) -> String {
    let runs = match effect {
        Effect::Read => "run an operation that only reads",
        Effect::Write => "run an operation that writes",
        Effect::Destructive => {
            "run an operation that deletes or rewrites data; without commit it only previews"
        }
    };
    format!(
        r#"{}: {runs}. For the arguments of an operation, call read with {{"operation":"schema","arguments":{{"operation":"<id>"}}}}. Only when no name fits, call read with {{"operation":"schema"}} for the collections, then {{"operation":"schema","arguments":{{"collection":"<name>"}}}} for the operations of one."#,
        tool_name(effect)
    )
}

/// The most characters the lines of one tool's operations hold (ATIP-0040 4.1 item 2).
const OPERATION_LINES_MAX: usize = 4000;

/// What each operation of `effect` does, one line each (ATIP-0040 4.1 item 2), or `None` when the lines hold more than
/// 4000 characters: the tool then has its `description` alone.
fn operation_lines(catalog: &Catalog, effect: Effect) -> Option<Vec<String>> {
    let lines: Vec<String> = catalog
        .entries()
        .iter()
        .filter(|entry| entry["effect"] == tool_name(effect))
        .map(|entry| {
            let id = entry["operation"].as_str().unwrap_or_default();
            let summary = entry["summary"].as_str().unwrap_or_default();
            let line = summary.split('\n').next().unwrap_or_default();
            let sentence = line.split(". ").next().unwrap_or_default();
            format!("{id}: {sentence}")
        })
        .collect();
    let characters = lines.iter().map(|line| line.chars().count()).sum::<usize>()
        + lines.len().saturating_sub(1);
    (characters <= OPERATION_LINES_MAX).then_some(lines)
}

/// Whether `given` is a description ATIP-0040 4.1 item 2 gives the tool of `effect`: the text every server has, alone or
/// with the line of each operation. `any_order` takes the lines in any order, for a catalog put together from several
/// `schema` answers, whose order is not the server's.
pub fn is_description(catalog: &Catalog, effect: Effect, given: &str, any_order: bool) -> bool {
    let base = description(effect);
    let Some(rest) = given.strip_prefix(base.as_str()) else {
        return false;
    };
    if rest.is_empty() {
        return true;
    }
    let (Some(given), Some(mut wanted)) = (
        rest.strip_prefix("\nOperations:\n"),
        operation_lines(catalog, effect),
    ) else {
        return false;
    };
    let mut given: Vec<&str> = given.split('\n').collect();
    if any_order {
        given.sort_unstable();
        wanted.sort_unstable();
    }
    given == wanted
}

/// `tools` of [`tools_list`], each tool whose operations fit saying what every one does (ATIP-0040 4.1 item 2).
pub fn describe_operations(catalog: &Catalog, tools: &mut [Value]) {
    for tool in tools {
        let Some(effect) = tool["name"].as_str().and_then(tool_effect) else {
            continue;
        };
        if let Some(lines) = operation_lines(catalog, effect) {
            tool["description"] = json!(format!(
                "{}\nOperations:\n{}",
                description(effect),
                lines.join("\n")
            ));
        }
    }
}

/// The `tools` of `tools/list` (ATIP-0040 4.1): the tools `read`, `write` and `destructive`, in that order, that
/// have at least one operation in `catalog`; a tool with none is not listed, because an `enum` is never empty.
pub fn tools_list(catalog: &Catalog) -> Vec<Value> {
    TOOLS
        .into_iter()
        .filter_map(|effect| {
            let operations = operations_of(catalog, effect);
            (!operations.is_empty()).then(|| {
                json!({
                    "name": tool_name(effect),
                    "description": description(effect),
                    "inputSchema": input_schema(&operations),
                    "outputSchema": output_schema(),
                    "annotations": annotations(effect),
                })
            })
        })
        .collect()
}

/// The result of `tools/list` (ATIP-0040 4.1): the tools of `catalog`, one page, cached publicly for `ttl_ms`. For a
/// server that answers every caller the same tree; a deployment that filters `schema` per caller passes the tree of
/// that caller to [`tools_list`] and says `"private"` itself, here and in [`discover_result`].
pub fn tools_list_result(catalog: &Catalog, ttl_ms: u64) -> Value {
    json!({
        "resultType": "complete",
        "tools": tools_list(catalog),
        "ttlMs": ttl_ms,
        "cacheScope": "public",
    })
}

/// The server's `instructions` (ATIP-0040 3.1): the first line points at `read` with `{"operation":"schema"}`, and
/// at L2 names `skills.list` and `skills.get`.
pub fn instructions(tool: &str, level: Level) -> String {
    let guides = if level == Level::L2 {
        r#"; the guides are `read` with {"operation":"skills.list"} and {"operation":"skills.get"}"#
    } else {
        ""
    };
    format!(
        r#"{tool}: call the tool `read` with {{"operation":"schema"}} to find operations, their arguments and errors{guides}. Every answer is one envelope in structuredContent."#
    )
}

/// What keeps the server's `instructions` from pointing at discovery (ATIP-0040 3.1): its first line names the tool
/// `read` with `{"operation":"schema"}`. `None` when it does.
pub fn instructions_problem(instructions: &str) -> Option<String> {
    let first = instructions.split('\n').next().unwrap_or_default();
    let points = first.contains("`read`") && first.contains(r#"{"operation":"schema"}"#);
    (!points).then(|| {
        format!(
            r#"the first line of the server instructions points at `read` with {{"operation":"schema"}}: {first:?}"#
        )
    })
}

/// What keeps the first line of the server's `instructions` from naming `skills.list` and `skills.get`, which a server at L2
/// does (ATIP-0040 3.1): the clause of L2 alone, whether or not the line points at `schema`. `None` when it does.
pub fn instructions_guides_problem(instructions: &str) -> Option<String> {
    let first = instructions.split('\n').next().unwrap_or_default();
    let names = first.contains("skills.list") && first.contains("skills.get");
    (!names).then(|| {
        format!(
            "the first line of the server instructions names skills.list and skills.get: {first:?}"
        )
    })
}

/// The refusal of `operation` called through the tool of `called` although its effect is `effect` (ATIP-0040 1.4):
/// `INPUT_INVALID`, reason `WRONG_TOOL`, `field` `/operation` (a pointer into the tool's arguments), and a hint that is
/// the step of the operation alone, whose text names the right tool: the arguments were not read, and none is repeated
/// (ATIP-0006 1.1).
pub fn wrong_tool(operation: &str, called: Effect, effect: Effect) -> Error {
    Error::core(
        "INPUT_INVALID",
        format!(
            "{operation} is a {} operation; call it through the tool {}, not {}",
            effect.as_str(),
            tool_name(effect),
            tool_name(called)
        ),
    )
    .reason("WRONG_TOOL")
    .field("/operation")
    .hint(Hint::operation(operation, Map::new()).with_text(format!(
        "call {operation} through the tool {}",
        tool_name(effect)
    )))
}

/// Why a `tools/call` is not run (ATIP-0039 1.1, 3).
#[derive(Debug, Clone, PartialEq)]
pub enum Refusal {
    /// `params.name` is none of the three tools: a JSON-RPC error `-32602` whose `data` is the failure envelope of this
    /// error (`OPERATION_NOT_FOUND`, `expected` the three names).
    UnknownTool(Error),
    /// A tool result with `isError: true` and the failure envelope of `error`; `meta.operation` is `operation`: the
    /// collection of `OPERATION_REQUIRED`, the operation once it resolved, absent before.
    Refused {
        operation: Option<String>,
        error: Error,
    },
}

/// The JSON-RPC error code of an unknown tool name, a request without the protocol fields, an unknown task id, skill or
/// resource: `-32602`, `Invalid params`.
pub const INVALID_PARAMS: i64 = -32602;
/// The JSON-RPC error code of a method the server does not answer.
pub const METHOD_NOT_FOUND: i64 = -32601;
/// The JSON-RPC error code of an internal error, such as a task lookup that could not look (ATIP-0055 2.4).
pub const INTERNAL_ERROR: i64 = -32603;
/// The JSON-RPC error code of a task method from a client that did not declare the Tasks extension (ATIP-0055 2.4).
pub const MISSING_REQUIRED_CLIENT_CAPABILITY: i64 = -32021;

/// The MCP revision the binding speaks, and the only one (ATIP-0012 1.1).
pub const REVISION: &str = "2026-07-28";
/// The `_meta` key of a request's protocol version (ATIP-0012 2.1).
pub const VERSION_KEY: &str = "io.modelcontextprotocol/protocolVersion";
/// The `_meta` key of the client's capabilities, which MCP requires on every request (ATIP-0012 2.1).
pub const CAPABILITIES_KEY: &str = "io.modelcontextprotocol/clientCapabilities";
/// The `_meta` key of the server's name and version on a result.
pub const SERVER_INFO_KEY: &str = "io.modelcontextprotocol/serverInfo";
/// The JSON-RPC error code of a request of another revision (ATIP-0012 2.2): `UnsupportedProtocolVersion`.
pub const UNSUPPORTED_PROTOCOL_VERSION: i64 = -32022;
/// The Tasks extension (ATIP-0055 2).
pub const TASKS: &str = "io.modelcontextprotocol/tasks";
/// The Skills extension (ATIP-0053 1).
pub const SKILLS: &str = "io.modelcontextprotocol/skills";

/// A JSON-RPC error object.
pub fn rpc_error(code: i64, message: &str, data: Option<Value>) -> Value {
    let mut error = json!({"code": code, "message": message});
    if let Some(data) = data {
        error["data"] = data;
    }
    error
}

/// The JSON-RPC `error` a request with `params` gets before anything the binding defines (ATIP-0012 2): `-32602`
/// when `_meta` lacks the protocol version or the client's capabilities (an `initialize` among them), its `data`
/// naming the supported revision; `-32022` with `{supported, requested}` for another revision. `None` for a request of
/// [`REVISION`].
pub fn protocol_error(params: &Value) -> Option<Value> {
    let meta = &params["_meta"];
    let Some(version) = meta[VERSION_KEY]
        .as_str()
        .filter(|_| meta[CAPABILITIES_KEY].is_object())
    else {
        return Some(rpc_error(
            INVALID_PARAMS,
            &format!(
                "Invalid params: every request carries {VERSION_KEY} and {CAPABILITIES_KEY} in _meta"
            ),
            Some(json!({"supported": [REVISION]})),
        ));
    };
    (version != REVISION).then(|| {
        rpc_error(
            UNSUPPORTED_PROTOCOL_VERSION,
            "Unsupported protocol version",
            Some(json!({"supported": [REVISION], "requested": version})),
        )
    })
}

/// Whether a request's client capabilities declare the Tasks extension (ATIP-0055 2.1).
pub fn declares_tasks(params: &Value) -> bool {
    params["_meta"][CAPABILITIES_KEY]["extensions"][TASKS].is_object()
}

/// The `-32021` error of a task method from a client that did not declare the Tasks extension (ATIP-0055 2.4).
pub fn tasks_required() -> Value {
    rpc_error(
        MISSING_REQUIRED_CLIENT_CAPABILITY,
        "The Tasks extension is required",
        Some(json!({"requiredCapabilities": {"extensions": {TASKS: {}}}})),
    )
}

/// The monitors of the catalog's `async` operations, each once, in catalog order: where a task is looked up.
pub fn monitors(catalog: &Catalog) -> Vec<&str> {
    let mut out: Vec<&str> = Vec::new();
    for id in catalog.operation_ids() {
        if let Some(monitor) = catalog
            .operation(id)
            .and_then(|operation| operation["async"]["monitor"].as_str())
            && !out.contains(&monitor)
        {
            out.push(monitor);
        }
    }
    out
}

/// The capabilities of `server/discover` (ATIP-0012 3.1, ATIP-0053 2.1, ATIP-0055 3.1): `tools`; at L2 `resources` and the Skills extension, and
/// the Tasks extension when an operation accepts work.
pub fn capabilities(catalog: &Catalog) -> Value {
    let mut capabilities = json!({"tools": {}});
    if catalog.level() == "L2" {
        capabilities["resources"] = json!({});
        let mut extensions = json!({SKILLS: {}});
        if !monitors(catalog).is_empty() {
            extensions[TASKS] = json!({});
        }
        capabilities["extensions"] = extensions;
    }
    capabilities
}

/// The result of `server/discover` (ATIP-0012 3.1), cached publicly for `ttl_ms`.
pub fn discover_result(catalog: &Catalog, ttl_ms: u64) -> Value {
    let level = if catalog.level() == "L2" {
        Level::L2
    } else {
        Level::L1
    };
    json!({
        "resultType": "complete",
        "supportedVersions": [REVISION],
        "capabilities": capabilities(catalog),
        "instructions": instructions(&catalog.tool, level),
        "ttlMs": ttl_ms,
        "cacheScope": "public",
        "_meta": {SERVER_INFO_KEY: {"name": catalog.tool, "version": catalog.tool_version}},
    })
}

/// The `CallToolResult` of an envelope (ATIP-0013 1, 3): the envelope in `structuredContent` and as the text of
/// `content[0]`, `isError` exactly when `ok` is not `true`; `resultType: "complete"`.
pub fn call_result(envelope: &Value) -> Value {
    let mut result = nested_result(envelope);
    result["resultType"] = json!("complete");
    result
}

/// A `CallToolResult` as a task's `result` carries it (ATIP-0055 2.3): no `resultType`.
fn nested_result(envelope: &Value) -> Value {
    json!({
        "content": [{"type": "text", "text": line(envelope)}],
        "structuredContent": envelope,
        "isError": envelope["ok"] != true,
    })
}

/// The `_meta` key that names the `subscriptions/listen` request a message belongs to (MCP `2026-07-28`, "Subscriptions").
pub const SUBSCRIPTION_ID_KEY: &str = "io.modelcontextprotocol/subscriptionId";

/// The first message of the answer to a `subscriptions/listen` request with the id `request_id`: the notification
/// `notifications/subscriptions/acknowledged` that lists no task id, since this binding sends no `notifications/tasks`
/// (ATIP-0055 2.4).
pub fn subscription_acknowledged(request_id: &Value) -> Value {
    json!({"jsonrpc": "2.0", "method": "notifications/subscriptions/acknowledged",
        "params": {"_meta": {SUBSCRIPTION_ID_KEY: request_id}, "notifications": {"taskIds": []}}})
}

/// The result of a `subscriptions/listen` request with the id `request_id`: the graceful closure that follows the
/// acknowledgement (ATIP-0055 2.4).
pub fn subscription_closed(request_id: &Value) -> Value {
    json!({"resultType": "complete", "_meta": {SUBSCRIPTION_ID_KEY: request_id}})
}

/// The `notifications/progress` of the `count`-th stream event `data` for the caller's `token` (ATIP-0054 1.2).
pub fn progress(token: &Value, count: u64, data: &Value) -> Value {
    json!({"jsonrpc": "2.0", "method": "notifications/progress",
        "params": {"progressToken": token, "progress": count, "message": line(data)}})
}

/// A `tools/call` of `tool` with the tool arguments `{operation, arguments}`, resolved against `catalog` in the order of
/// ATIP-0039 1.1: the tool name; `operation` present and a string; the operation in the catalog (a collection is
/// `OPERATION_REQUIRED` with its operations and `meta.operation` the collection, anything else `OPERATION_NOT_FOUND`
/// with the ids valid at that position, [`Catalog::expected_at`]); the tool of its effect ([`wrong_tool`]), before the
/// arguments are read; the size of `arguments` serialised as compact JSON against `input.maxBytes` (`INPUT_TOO_LARGE`,
/// `TOO_MANY_BYTES`, `field` `""`); then `arguments`: omitted is `{}`, an object is the input document, any other value
/// `INPUT_INVALID`, reason `NOT_OBJECT`, `field` `/arguments`, no `received`. On success, the operation id
/// and its input document, which the operation then validates.
///
/// # Errors
/// The [`Refusal`] of the first step that fails.
pub fn resolve(
    catalog: &Catalog,
    tool: &str,
    tool_arguments: &Map<String, Value>,
) -> Result<(String, Map<String, Value>), Refusal> {
    let Some(called) = tool_effect(tool) else {
        let mut discover = Map::new();
        discover.insert("operation".into(), json!("schema"));
        return Err(Refusal::UnknownTool(
            Error::core(
                "OPERATION_NOT_FOUND",
                "no MCP tool has this name: the tools are read, write and destructive",
            )
            .expected(TOOLS.map(tool_name))
            .hint(
                Hint::operation("schema", Map::new())
                    .with_text("call read with the operation schema to discover the operations"),
            ),
        ));
    };
    let refused = |operation: Option<&str>, error: Error| Refusal::Refused {
        operation: operation.map(str::to_string),
        error,
    };
    let operation = match tool_arguments.get("operation") {
        Some(Value::String(operation)) => operation.as_str(),
        Some(_) => {
            return Err(refused(
                None,
                Error::core("INPUT_INVALID", "operation is an operation id, a string")
                    .reason("INVALID_VALUE")
                    .field("/operation"),
            ));
        }
        None => {
            return Err(refused(
                None,
                Error::core("INPUT_INVALID", "the tool's arguments name no operation")
                    .reason("MISSING_ARGUMENT")
                    .field("/operation"),
            ));
        }
    };
    let given = tool_arguments.get("arguments");
    let Some(document) = catalog.operation(operation) else {
        if catalog.collections.contains_key(operation) {
            return Err(refused(
                Some(operation),
                Error::core(
                    "OPERATION_REQUIRED",
                    format!("{operation} is a collection: name one of its operations"),
                )
                .expected(catalog.expected_at(Some(operation))),
            ));
        }
        let known = id::split(operation)
            .0
            .filter(|collection| catalog.collections.contains_key(*collection));
        return Err(refused(
            None,
            Error::core(
                "OPERATION_NOT_FOUND",
                "no operation of this server has this id",
            )
            .expected(catalog.expected_at(known)),
        ));
    };
    let effect = match document["effect"].as_str() {
        Some("read") => Effect::Read,
        Some("write") => Effect::Write,
        _ => Effect::Destructive,
    };
    if effect != called {
        return Err(refused(
            Some(operation),
            wrong_tool(operation, called, effect),
        ));
    }
    let bytes = given.map_or(2, |given| line(given).len());
    let max = document["input"]["maxBytes"].as_u64().unwrap_or(u64::MAX);
    if u64::try_from(bytes).map_or(true, |bytes| bytes > max) {
        return Err(refused(
            Some(operation),
            Error::core(
                "INPUT_TOO_LARGE",
                format!("the arguments are {bytes} bytes, over input.maxBytes {max}"),
            )
            .reason("TOO_MANY_BYTES")
            .field(""),
        ));
    }
    match given {
        None => Ok((operation.to_string(), Map::new())),
        Some(Value::Object(arguments)) => Ok((operation.to_string(), arguments.clone())),
        Some(_) => Err(refused(
            Some(operation),
            Error::core(
                "INPUT_INVALID",
                "the tool's arguments member is the input document, a JSON object",
            )
            .reason("NOT_OBJECT")
            .field("/arguments"),
        )),
    }
}

/// One guide as `skills.get` answers it (ATIP-0046 1): its id, description, text and full material.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Guide {
    pub id: String,
    pub description: String,
    pub text: String,
    pub full: Option<String>,
}

/// One file of a skill.
#[derive(Debug, Clone, PartialEq, Eq)]
struct SkillFile {
    uri: String,
    name: String,
    description: String,
    text: String,
}

/// A YAML scalar as the frontmatter writes it: plain when YAML reads it back as the same string, else a JSON string
/// (a YAML double-quoted scalar) with every control character escaped.
fn yaml_scalar(text: &str) -> String {
    let plain = text.starts_with(|c: char| c.is_ascii_alphabetic())
        && !text
            .chars()
            .any(|c| c.is_control() || matches!(c, ':' | '#' | '\u{2028}' | '\u{2029}'))
        && !text.ends_with(char::is_whitespace)
        && !matches!(
            text.to_ascii_lowercase().as_str(),
            "y" | "n" | "yes" | "no" | "on" | "off" | "true" | "false" | "null"
        );
    if plain {
        return text.to_string();
    }
    let mut out = String::from("\"");
    for c in text.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            c if c.is_control() || matches!(c, '\u{85}' | '\u{2028}' | '\u{2029}') => {
                out.push_str(&format!("\\u{:04x}", u32::from(c)));
            }
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

/// The guides as the MCP Skills extension serves them (ATIP-0053 1).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Skills {
    guides: Vec<Guide>,
    files: Vec<SkillFile>,
    ttl_ms: u64,
}

impl Skills {
    /// The skills of `guides`, in catalog order, their lists cached publicly for `ttl_ms`.
    pub fn new(guides: Vec<Guide>, ttl_ms: u64) -> Skills {
        let mut files = Vec::new();
        for guide in &guides {
            files.push(SkillFile {
                uri: format!("skill://{}/SKILL.md", guide.id),
                name: guide.id.clone(),
                description: guide.description.clone(),
                text: format!(
                    "---\nname: {}\ndescription: {}\n---\n\n{}",
                    guide.id,
                    yaml_scalar(&guide.description),
                    guide.text
                ),
            });
            if let Some(full) = &guide.full {
                files.push(SkillFile {
                    uri: format!("skill://{}/references/full.md", guide.id),
                    name: format!("{}-full", guide.id),
                    description: format!("The full material of {}", guide.id),
                    text: full.clone(),
                });
            }
        }
        Skills {
            guides,
            files,
            ttl_ms,
        }
    }

    fn entry(&self, guide: &Guide) -> Value {
        let prefix = format!("skill://{}/", guide.id);
        let resources: Vec<Value> = self
            .files
            .iter()
            .filter(|file| file.uri.starts_with(&prefix))
            .map(|file| {
                json!({"uri": file.uri, "digest": format!("sha256:{}", sha256_hex(file.text.as_bytes())),
                    "size": file.text.len()})
            })
            .collect();
        json!({"uri": format!("skill://{}", guide.id),
            "frontmatter": {"name": guide.id, "description": guide.description}, "resources": resources})
    }

    fn cached(&self, mut result: Value) -> Value {
        result["resultType"] = json!("complete");
        result["ttlMs"] = json!(self.ttl_ms);
        result["cacheScope"] = json!("public");
        result
    }

    /// The result of a method of the Skills extension or of resources (ATIP-0053 1.1 steps 4 and 5), or the JSON-RPC
    /// error of an unknown URI (`-32602`); `None` for another method.
    ///
    /// # Errors
    /// The JSON-RPC error object.
    pub fn answer(&self, method: &str, params: &Value) -> Option<Result<Value, Value>> {
        let uri = params["uri"].as_str().unwrap_or_default();
        Some(match method {
            "skills/list" => {
                let skills: Vec<Value> =
                    self.guides.iter().map(|guide| self.entry(guide)).collect();
                Ok(self.cached(json!({ "skills": skills })))
            }
            "skills/get" => match self
                .guides
                .iter()
                .find(|guide| format!("skill://{}", guide.id) == uri)
            {
                Some(guide) => Ok(self.cached(self.entry(guide))),
                None => Err(rpc_error(
                    INVALID_PARAMS,
                    "Invalid params: unknown skill",
                    None,
                )),
            },
            "resources/list" => {
                let resources: Vec<Value> = self
                    .files
                    .iter()
                    .map(|file| {
                        json!({"uri": file.uri, "name": file.name, "description": file.description,
                            "mimeType": "text/markdown"})
                    })
                    .collect();
                Ok(self.cached(json!({ "resources": resources })))
            }
            "resources/templates/list" => {
                Ok(json!({"resultType": "complete", "resourceTemplates": []}))
            }
            "resources/read" => match self.files.iter().find(|file| file.uri == uri) {
                Some(file) => Ok(json!({"resultType": "complete",
                    "contents": [{"uri": file.uri, "mimeType": "text/markdown", "text": file.text}]})),
                None => Err(rpc_error(
                    INVALID_PARAMS,
                    "Invalid params: unknown resource",
                    None,
                )),
            },
            _ => return None,
        })
    }
}

/// The deployment's settings of the tasks it reports (ATIP-0055 2.2).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct TaskSettings {
    /// How long a task is kept from its creation; `None` states nothing (`ttlMs: null`).
    pub ttl_ms: Option<u64>,
    /// How often a client should poll; omitted when `None`.
    pub poll_interval_ms: Option<u64>,
}

/// The task object of the work `work` (`meta.work`) in `status` (ATIP-0055 2.2).
pub fn task(work: &Value, status: &str, settings: TaskSettings) -> Value {
    let mut task = json!({"taskId": work["id"], "status": status, "createdAt": work["createdAt"],
        "lastUpdatedAt": work["updatedAt"], "ttlMs": settings.ttl_ms});
    if let Some(interval) = settings.poll_interval_ms {
        task["pollIntervalMs"] = json!(interval);
    }
    task
}

/// The `CreateTaskResult` of an `async` operation that accepted work, for a client that declared the Tasks extension
/// (ATIP-0055 2.1): `resultType: "task"` and the task, `working`. `None` when the envelope reports no accepted work.
pub fn create_task_result(envelope: &Value, settings: TaskSettings) -> Option<Value> {
    let work = &envelope["meta"]["work"];
    if envelope["ok"] != true || !work.is_object() {
        return None;
    }
    let mut result = task(work, "working", settings);
    result["resultType"] = json!("task");
    Some(result)
}

/// Whether a monitor's answer says the id is no work the caller may see (ATIP-0055 2.4): a refusal whose condition
/// is `NOT_FOUND`, `EXPIRED` or `DENIED`, or `INVALID` with `field` `/id`.
pub fn not_mine(envelope: &Value) -> bool {
    let error = &envelope["error"];
    if error["refused"] != true {
        return false;
    }
    match error["code"].as_str().and_then(condition_of) {
        Some(Condition::NotFound | Condition::Expired | Condition::Denied) => true,
        Some(Condition::Invalid) => error["field"] == "/id",
        _ => false,
    }
}

/// What a task lookup found (ATIP-0055 2.4).
#[derive(Debug, Clone, PartialEq)]
pub enum Lookup<'m> {
    /// The monitor whose answer carries `meta.work` with this id, and that work.
    Task { monitor: &'m str, work: Value },
    /// Every monitor said the id is no work the caller may see: `-32602`.
    Unknown,
    /// Some monitor answered otherwise (or could not be asked): the server could not look, `-32603`, with the
    /// message of the first such answer.
    Unreachable(Option<String>),
}

/// Looks the task `task_id` up (ATIP-0055 2.4): asks each monitor in order for `{id: task_id}` without waiting
/// (`ask` returns its envelope, `None` when the monitor cannot be called so, such as one that also needs `parent`); the
/// first answer whose `meta.work.id` equals the id is the task. No other answer identifies a task, a refusal included.
pub fn find_task<'m>(
    monitors: &[&'m str],
    task_id: &Value,
    mut ask: impl FnMut(&str, Map<String, Value>) -> Option<Value>,
) -> Lookup<'m> {
    let Some(task_id) = task_id.as_str() else {
        return Lookup::Unknown;
    };
    let mut unreachable: Option<Lookup<'m>> = None;
    for monitor in monitors {
        let mut arguments = Map::new();
        arguments.insert("id".into(), json!(task_id));
        let Some(envelope) = ask(monitor, arguments) else {
            unreachable.get_or_insert(Lookup::Unreachable(None));
            continue;
        };
        let work = &envelope["meta"]["work"];
        if work["id"] == task_id && envelope["error"]["refused"] != true {
            return Lookup::Task {
                monitor,
                work: work.clone(),
            };
        }
        if !not_mine(&envelope) {
            unreachable.get_or_insert(Lookup::Unreachable(
                envelope["error"]["message"].as_str().map(str::to_string),
            ));
        }
    }
    unreachable.unwrap_or(Lookup::Unknown)
}

/// The JSON-RPC error of a lookup that found no task: `-32602` for an unknown id, `-32603` when the server could not
/// look. `None` for a task.
pub fn lookup_error(lookup: &Lookup<'_>) -> Option<Value> {
    match lookup {
        Lookup::Task { .. } => None,
        Lookup::Unknown => Some(rpc_error(
            INVALID_PARAMS,
            "Invalid params: unknown taskId",
            None,
        )),
        Lookup::Unreachable(why) => Some(rpc_error(
            INTERNAL_ERROR,
            &why.as_ref().map_or_else(
                || "Internal error".to_string(),
                |why| format!("Internal error: {why}"),
            ),
            None,
        )),
    }
}

/// The `tasks/get` result of the work `work` (ATIP-0055 2.2, 2.3): `working` and `cancelled` as they are; an
/// ended work `completed` with `result` the monitor's answer to a wait (`waited`, which ends at once), the nested result
/// without `resultType`.
pub fn task_result(work: &Value, waited: Option<&Value>, settings: TaskSettings) -> Value {
    let state = work["state"].as_str().unwrap_or_default();
    let mut result = match (state, waited) {
        ("working" | "cancelled", _) | (_, None) => task(work, state, settings),
        (_, Some(envelope)) => {
            let ended = &envelope["meta"]["work"];
            let mut task = task(
                if ended.is_object() { ended } else { work },
                "completed",
                settings,
            );
            task["result"] = nested_result(envelope);
            task
        }
    };
    result["resultType"] = json!("complete");
    result
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Step;

    #[test]
    fn a_request_without_the_protocol_fields_or_of_another_revision_is_a_protocol_error() {
        let meta = |version: &str| json!({"_meta": {VERSION_KEY: version, CAPABILITIES_KEY: {}}});
        assert_eq!(protocol_error(&meta(REVISION)), None);
        let other = protocol_error(&meta("2025-11-25")).expect("another revision");
        assert_eq!(other["code"], UNSUPPORTED_PROTOCOL_VERSION);
        assert_eq!(
            other["data"],
            json!({"supported": [REVISION], "requested": "2025-11-25"})
        );
        let initialize =
            protocol_error(&json!({"protocolVersion": "2025-11-25", "capabilities": {}}))
                .expect("no protocol fields");
        assert_eq!(
            (
                initialize["code"].clone(),
                initialize["data"]["supported"].clone()
            ),
            (json!(INVALID_PARAMS), json!([REVISION]))
        );
        assert!(protocol_error(&json!({"_meta": {VERSION_KEY: REVISION}})).is_some());
        assert_eq!(tools_list_result(&catalog(), 60_000)["ttlMs"], 60_000);
    }

    #[test]
    fn a_tool_lists_the_operations_of_its_effect_in_an_enum_and_a_tool_without_any_is_not_listed() {
        let tools = tools_list(&catalog());
        let names: Vec<Value> = tools.iter().map(|tool| tool["name"].clone()).collect();
        assert_eq!(names, [json!("read"), json!("destructive")]);
        let enum_of = |tool: &Value| tool["inputSchema"]["properties"]["operation"].clone();
        assert_eq!(
            enum_of(&tools[0]),
            json!({"type": "string", "enum": ["members.get", "schema"], "x-mcp-header": "Operation"})
        );
        assert_eq!(enum_of(&tools[1])["enum"], json!(["members.prune"]));
        assert_eq!(
            tools[0]["description"],
            json!(
                r#"read: run an operation that only reads. For the arguments of an operation, call read with {"operation":"schema","arguments":{"operation":"<id>"}}. Only when no name fits, call read with {"operation":"schema"} for the collections, then {"operation":"schema","arguments":{"collection":"<name>"}} for the operations of one."#
            )
        );
        assert_eq!(tools[0]["annotations"], json!({"readOnlyHint": true}));
        let mut described = tools.clone();
        describe_operations(&catalog(), &mut described);
        let read = described[0]["description"].as_str().unwrap();
        let (base, lines) = read.split_once("\nOperations:\n").unwrap();
        assert_eq!(tools[0]["description"], base);
        let lines: Vec<&str> = lines.split('\n').collect();
        assert!(lines[0].starts_with("members.get: ") && lines[1].starts_with("schema: "));
        assert!(is_description(&catalog(), Effect::Read, base, false));
        assert!(is_description(&catalog(), Effect::Read, read, false));
        let turned = format!("{base}\nOperations:\n{}\n{}", lines[1], lines[0]);
        assert!(!is_description(&catalog(), Effect::Read, &turned, false));
        assert!(is_description(&catalog(), Effect::Read, &turned, true));
        let partial = format!("{base}\nOperations:\n{}", lines[0]);
        assert!(!is_description(&catalog(), Effect::Read, &partial, true));
        assert_eq!(
            tools_list_result(&catalog(), 1)["tools"],
            Value::Array(tools)
        );
        assert_eq!(tool_effect("write"), Some(Effect::Write));
        assert_eq!(tool_effect("members.get"), None);
        assert_eq!(instructions_problem(&instructions("acme", Level::L1)), None);
        assert_eq!(instructions_problem(&instructions("acme", Level::L2)), None);
        assert!(instructions_problem("acme: call the tool `schema`").is_some());
        assert_eq!(
            instructions_guides_problem(&instructions("acme", Level::L2)),
            None
        );
        assert!(instructions_guides_problem(&instructions("acme", Level::L1)).is_some());
    }

    /// `members` with the destructive `members.prune` and the read `members.get`.
    fn catalog() -> Catalog {
        let mut catalog = Catalog::new("acme", "1.0.0");
        let entries = json!([{"operation": "members.get", "summary": "s", "effect": "read"},
            {"operation": "members.prune", "summary": "Prune", "effect": "destructive", "on": "collection"},
            {"operation": "schema", "summary": "s", "effect": "read"}]);
        catalog.insert(
            json!({"kind": "tree", "binding": "mcp", "level": "L1", "surface": "v1",
            "collections": [{"collection": "members", "summary": "m"}], "operations": entries}),
        );
        catalog.insert(
            json!({"kind": "collection", "collection": "members", "summary": "m",
            "operations": [entries[0], entries[1]]}),
        );
        for entry in entries.as_array().into_iter().flatten() {
            let mut document = entry.clone();
            document["kind"] = json!("operation");
            document["input"] = json!({"maxBytes": 32});
            catalog.insert(document);
        }
        catalog
    }

    fn call(
        catalog: &Catalog,
        tool: &str,
        arguments: Value,
    ) -> Result<(String, Map<String, Value>), Refusal> {
        resolve(catalog, tool, arguments.as_object().expect("an object"))
    }

    #[test]
    fn a_wrong_tool_is_refused_with_a_hint_through_the_right_one() {
        let catalog = catalog();
        let Err(Refusal::Refused { error, operation }) = call(
            &catalog,
            "write",
            json!({"operation": "members.prune", "arguments": {"team": "core"}}),
        ) else {
            panic!("a wrong tool is refused");
        };
        assert_eq!(operation.as_deref(), Some("members.prune"));
        assert_eq!(
            (error.reason_name(), error.field_pointer()),
            (Some("WRONG_TOOL"), Some("/operation"))
        );
        let step = error
            .hint_value()
            .and_then(Hint::step)
            .expect("a runnable hint");
        assert_eq!(
            step.to_mcp(Effect::Destructive),
            json!({"name": "destructive", "arguments": {"operation": "members.prune", "arguments": {}}})
        );
        assert!(matches!(
            call(&catalog, "members.prune", json!({})),
            Err(Refusal::UnknownTool(_))
        ));
        assert!(matches!(call(&catalog, "read", json!({})),
            Err(Refusal::Refused { error, .. }) if error.reason_name() == Some("MISSING_ARGUMENT")));
        assert_eq!(
            call(
                &catalog,
                "destructive",
                json!({"operation": "members.prune"})
            ),
            Ok(("members.prune".to_string(), Map::new()))
        );
        assert_eq!(
            Step::new("schema", Map::new()).to_mcp(Effect::Read)["name"],
            json!("read")
        );
    }

    #[test]
    fn an_unknown_operation_lists_the_ids_valid_at_its_position() {
        let catalog = catalog();
        let refused =
            |operation: &str| match call(&catalog, "read", json!({ "operation": operation })) {
                Err(Refusal::Refused { operation, error }) => (operation, error),
                other => panic!("{operation} is refused: {other:?}"),
            };
        let (operation, error) = refused("nope");
        assert_eq!((operation, error.code()), (None, "OPERATION_NOT_FOUND"));
        assert_eq!(
            error.expected_values(),
            ["schema", "members"],
            "the root operations, then the collections"
        );
        let (_, error) = refused("members.lst");
        assert_eq!(error.expected_values(), ["members.get", "members.prune"]);
        let (operation, error) = refused("members");
        assert_eq!(
            (operation.as_deref(), error.code()),
            (Some("members"), "OPERATION_REQUIRED")
        );
    }

    #[test]
    fn the_wrong_tool_comes_before_the_size_and_the_shape_of_the_arguments() {
        let catalog = catalog();
        for given in [json!([]), json!("bad"), json!(null)] {
            let refused = call(
                &catalog,
                "destructive",
                json!({"operation": "members.prune", "arguments": given}),
            );
            let Err(Refusal::Refused { operation, error }) = refused else {
                panic!("arguments {given} is refused: {refused:?}");
            };
            assert_eq!(operation.as_deref(), Some("members.prune"));
            assert_eq!(
                (error.code(), error.reason_name(), error.field_pointer()),
                ("INPUT_INVALID", Some("NOT_OBJECT"), Some("/arguments"))
            );
            assert_eq!(error.received_value(), None, "{given}");
        }
        let large = json!({"operation": "members.prune", "arguments": {"team": "a long team name over the bound"}});
        assert!(matches!(call(&catalog, "write", large.clone()),
            Err(Refusal::Refused { error, .. }) if error.reason_name() == Some("WRONG_TOOL")));
        assert!(matches!(call(&catalog, "destructive", large),
            Err(Refusal::Refused { error, .. }) if error.reason_name() == Some("TOO_MANY_BYTES")));
    }

    #[test]
    fn a_skill_is_its_guide_with_a_static_manifest() {
        let skills = Skills::new(
            vec![Guide {
                id: "onboarding".into(),
                description: "Start here: the first steps".into(),
                text: "Read the schema.".into(),
                full: Some("All of it.".into()),
            }],
            3_600_000,
        );
        let listed = skills
            .answer("skills/list", &json!({}))
            .expect("a method")
            .expect("a result");
        let entry = &listed["skills"][0];
        assert_eq!(entry["uri"], "skill://onboarding");
        let text = "---\nname: onboarding\ndescription: \"Start here: the first steps\"\n---\n\nRead the schema.";
        assert_eq!(
            entry["resources"][0],
            json!({"uri": "skill://onboarding/SKILL.md", "digest": format!("sha256:{}", sha256_hex(text.as_bytes())),
                "size": text.len()})
        );
        assert_eq!(
            entry["resources"][1]["uri"],
            "skill://onboarding/references/full.md"
        );
        let read = skills
            .answer(
                "resources/read",
                &json!({"uri": "skill://onboarding/SKILL.md"}),
            )
            .expect("a method")
            .expect("a result");
        assert_eq!(read["contents"][0]["text"], text);
        let unknown = skills
            .answer("skills/get", &json!({"uri": "skill://nope"}))
            .expect("a method");
        assert_eq!(unknown.expect_err("unknown")["code"], INVALID_PARAMS);
        assert_eq!(skills.answer("prompts/list", &json!({})), None);
    }

    #[test]
    fn a_task_is_found_only_by_a_monitor_answer_that_carries_its_work() {
        let work = json!({"id": "d-7", "state": "done", "createdAt": "t0", "updatedAt": "t1"});
        let monitors = ["deploys.get", "builds.get"];
        let found = find_task(&monitors, &json!("d-7"), |monitor, arguments| {
            assert_eq!(arguments.get("id"), Some(&json!("d-7")));
            Some(if monitor == "deploys.get" {
                json!({"ok": false, "error": {"code": "DEPLOY_NOT_FOUND", "refused": true}})
            } else {
                json!({"ok": true, "meta": {"work": work}})
            })
        });
        assert_eq!(
            found,
            Lookup::Task {
                monitor: "builds.get",
                work: work.clone()
            }
        );
        let refused_with_work = find_task(&monitors, &json!("d-8"), |_, _| {
            Some(
                json!({"ok": false, "error": {"code": "INPUT_INVALID", "refused": true, "field": "/id"},
                "meta": {"work": {"id": "d-8"}}}),
            )
        });
        assert_eq!(
            lookup_error(&refused_with_work).expect("unknown")["code"],
            INVALID_PARAMS
        );
        let busy = find_task(&monitors, &json!("d-8"), |monitor, _| {
            Some(if monitor == "deploys.get" {
                json!({"ok": false, "error": {"code": "DEPLOY_NOT_FOUND", "refused": true}})
            } else {
                json!({"ok": false, "error": {"code": "BACKEND_UNAVAILABLE", "refused": true, "message": "down"}})
            })
        });
        assert_eq!(
            lookup_error(&busy).expect("could not look")["code"],
            INTERNAL_ERROR
        );
        let nested = find_task(&monitors, &json!("d-8"), |_, _| None);
        assert_eq!(
            lookup_error(&nested).expect("could not look")["code"],
            INTERNAL_ERROR
        );
        let envelope = json!({"ok": true, "data": {}, "meta": {"work": work}});
        let result = task_result(&work, Some(&envelope), TaskSettings::default());
        assert_eq!(
            (result["status"].clone(), result["resultType"].clone()),
            (json!("completed"), json!("complete"))
        );
        assert!(result["result"].get("resultType").is_none());
        assert_eq!(result["ttlMs"], Value::Null);
        assert!(result.get("pollIntervalMs").is_none());
        let created = create_task_result(
            &envelope,
            TaskSettings {
                ttl_ms: Some(1),
                poll_interval_ms: Some(5),
            },
        )
        .expect("a task");
        assert_eq!(
            (created["resultType"].clone(), created["status"].clone()),
            (json!("task"), json!("working"))
        );
    }
}
