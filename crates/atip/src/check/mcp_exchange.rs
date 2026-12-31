//! One JSON-RPC request and response of the MCP binding (ATIP-0039, ATIP-0040, ATIP-0012 2.4 and 3.1, ATIP-0013 3, ATIP-0022 1.1, ATIP-0025 2.1, ATIP-0046 1, ATIP-0053 to ATIP-0055): the protocol fields, discovery,
//! `tools/list`, the umbrella tools, tasks and the Skills extension.

use std::collections::BTreeSet;

use serde_json::{Map, Value, json};

use super::envelope_rules::{contract_problem, envelope_problems};
use super::exchange::{Reference, js_text, request_answer_problems, schema_answer_problems};
use super::json::{is_compact, list, omit, same, text};
use super::{Request, bad};
use crate::catalog::Catalog;
use crate::condition::{Condition, condition_of};
use crate::jcs::sha256_hex;
use crate::mcp::{
    CAPABILITIES_KEY, REVISION, SERVER_INFO_KEY, SKILLS, TASKS, TOOLS, VERSION_KEY, is_description,
    tool_effect, tool_name, tools_list,
};
use crate::schema::Shape;

const RPC: &str = "mcp.jsonrpc-id";
const PROTOCOL: &str = "mcp.protocol-fields";
const VERSION: &str = "mcp.other-revision";
const RESULT_TYPE: &str = "mcp.result-type";
const DISCOVER: &str = "mcp.discover";
const INSTRUCTIONS: &str = "mcp.discover-instructions";
const TOOLS_LIST: &str = "mcp.tools-list";
const TOOLS_LIST_ENUM: &str = "mcp.tools-list-operation-enum";
const TOOLS_LIST_NEXT: &str = "mcp.tools-list-next-cursor";
const TOOLS_LIST_CACHE: &str = "mcp.tools-list-cache";
const METHOD: &str = "mcp.method-not-found";
const UNKNOWN_TOOL: &str = "mcp.unknown-tool-name";
const UNKNOWN_TOOL_DATA: &str = "mcp.unknown-tool-data";
const CALL_RESULT: &str = "mcp.call-answers-a-result";
const CONTENT: &str = "mcp.content-block";
const MIRROR: &str = "mcp.text-mirrors-structured-content";
const COMPACT: &str = "mcp.text-compact";
const STRUCTURED: &str = "mcp.structured-content";
const IS_ERROR: &str = "mcp.is-error";
const OPERATION: &str = "mcp.operation-member";
const WRONG_TOOL: &str = "mcp.wrong-tool";
const SIZE: &str = "mcp.arguments-too-large";
const NOT_OBJECT: &str = "mcp.arguments-not-object";
const NOT_OBJECT_ECHO: &str = "mcp.not-object-echo";
const HINT: &str = "mcp.wrong-tool-hint";
const PROGRESS: &str = "mcp.progress";
const PROGRESS_TOKEN: &str = "mcp.progress-without-token";
const TASK_WITHOUT: &str = "mcp.task-without-extension";
const TASK_EXPECTED: &str = "mcp.task-expected";
const TASK_SHAPE: &str = "mcp.task-shape";
const TASK_RESULT_TYPE: &str = "mcp.task-result-type";
const TASK_UNKNOWN: &str = "mcp.task-unknown-id";
const TASK_LOOKUP: &str = "mcp.task-lookup-failed";
const SUBSCRIPTION_ACK: &str = "mcp.subscription-acknowledged";
const SUBSCRIPTION_RESULT: &str = "mcp.subscription-result";
const TASK_CAPABILITY: &str = "mcp.task-method-without-extension";
const TASK_STATUS: &str = "mcp.task-status";
const SKILLS_SURFACE: &str = "mcp.skills-surface";

/// What one MCP session has learned so far: the task ids a monitor answered, and the ids a monitor could not look at.
#[derive(Debug, Default)]
pub(crate) struct State {
    tasks: BTreeSet<String>,
    unlooked: BTreeSet<String>,
}

/// A guide of the reference tool: its id, description and text.
struct Guide {
    id: String,
    description: String,
    text: String,
}

impl Guide {
    /// The guide's `SKILL.md` (ATIP-0053 1).
    fn file(&self) -> String {
        format!(
            "---\nname: {}\ndescription: {}\n---\n\n{}",
            self.id, self.description, self.text
        )
    }

    fn uri(&self) -> String {
        format!("skill://{}/SKILL.md", self.id)
    }
}

/// The guides of the reference tool, from the `skills.get` answers of `examples/core`, by id.
fn guides_of(reference: &Reference) -> Vec<Guide> {
    let mut guides: Vec<Guide> = reference
        .envelopes
        .values()
        .filter(|envelope| {
            envelope["ok"] == true
                && envelope["meta"]["operation"] == "skills.get"
                && envelope["data"].is_object()
                && envelope["data"]["full"] != true
        })
        .map(|envelope| {
            let data = &envelope["data"];
            Guide {
                id: js_text(data.get("id")),
                description: js_text(data.get("description")),
                text: js_text(data.get("text")),
            }
        })
        .collect();
    guides.sort_by(|a, b| a.id.cmp(&b.id));
    guides
}

/// The Skills extension's view of the guides (ATIP-0053 1).
fn skill_entries(guides: &[Guide]) -> Vec<Value> {
    guides
        .iter()
        .map(|guide| {
            let file = guide.file();
            json!({
                "uri": format!("skill://{}", guide.id),
                "frontmatter": {"name": guide.id, "description": guide.description},
                "resources": [{"uri": guide.uri(), "digest": format!("sha256:{}", sha256_hex(file.as_bytes())), "size": file.len()}],
            })
        })
        .collect()
}

/// A `tools/list` entry without the `enum` of its `operation`, to compare what the enum rule does not judge.
/// A tool without what `tools/list` is judged for on its own: the `enum` and the `description`.
fn without_enum(tool: &Value) -> Value {
    let mut tool = tool.clone();
    if let Some(members) = tool.as_object_mut() {
        members.remove("description");
    }
    if let Some(operation) = tool["inputSchema"]["properties"]["operation"].as_object_mut() {
        operation.remove("enum");
    }
    tool
}

fn tool_names() -> [&'static str; 3] {
    TOOLS.map(tool_name)
}

/// `"private"` when the answer depends on the caller (ATIP-0012 3.1, ATIP-0040 4.1, ATIP-0053 1.1).
fn is_cache_scope(value: &Value) -> bool {
    value == "public" || value == "private"
}

fn is_integer(value: &Value) -> bool {
    value.as_f64().is_some_and(|number| number.fract() == 0.0)
}

fn positive_integer_or_absent(value: Option<&Value>) -> bool {
    value.is_none_or(|value| is_integer(value) && value.as_f64().is_some_and(|number| number > 0.0))
}

fn has_async(operation: &Value) -> bool {
    operation["async"].is_object()
}

/// The `meta.work` of the core scenario an exchange names.
fn scenario_work<'r>(
    exchange: &Value,
    reference: &'r Reference,
) -> (Option<&'r Value>, Option<&'r Value>) {
    let scenario = exchange["scenario"]
        .as_str()
        .and_then(|name| reference.envelopes.get(name));
    let work = scenario
        .map(|scenario| &scenario["meta"]["work"])
        .filter(|work| work.is_object());
    (scenario, work)
}

/// The answer to `subscriptions/listen` (ATIP-0055 2.4): the acknowledgement that lists no task id, then the graceful
/// closure.
fn subscription_problems(exchange: &Value) -> Vec<String> {
    let id = &exchange["request"]["id"];
    let notes = list(&exchange["notifications"]);
    let mut out = Vec::new();
    let ack = crate::mcp::subscription_acknowledged(id);
    if notes.len() != 1 || !same(&notes[0], &ack) {
        out.push(bad(
            SUBSCRIPTION_ACK,
            format!("subscriptions/listen is acknowledged first by {ack}, and nothing else precedes the response (ATIP-0055 2.4)"),
        ));
    }
    if !same(
        &exchange["response"]["result"],
        &crate::mcp::subscription_closed(id),
    ) {
        out.push(bad(
            SUBSCRIPTION_RESULT,
            format!(
                "the response to subscriptions/listen is the graceful closure {} (ATIP-0055 2.4)",
                crate::mcp::subscription_closed(id)
            ),
        ));
    }
    out
}

struct McpContext<'a> {
    exchange: &'a Value,
    catalog: &'a Catalog,
    reference: &'a Reference,
    params: &'a Value,
    result: &'a Value,
    rpc_error: Option<&'a Map<String, Value>>,
    rpc_code: Option<i64>,
    has_result: bool,
    tasks_on: bool,
    is_task: bool,
    notes: &'a [Value],
    empty: &'a Value,
}

fn check_mcp_discover(ctx: &McpContext<'_>, out: &mut Vec<String>) {
    if !ctx.result.is_object() {
        out.push(bad(
            DISCOVER,
            "server/discover answers a result (ATIP-0012 3.1)",
        ));
        return;
    }
    if !same(&ctx.result["supportedVersions"], &json!([REVISION])) {
        out.push(bad(
            DISCOVER,
            format!("server/discover names the one supported version {REVISION}"),
        ));
    }
    let capabilities = if ctx.result["capabilities"].is_object() {
        &ctx.result["capabilities"]
    } else {
        ctx.empty
    };
    let mut wanted = json!({"tools": {}});
    if ctx.catalog.level() == "L2" {
        wanted["resources"] = json!({});
        let mut extensions = Map::new();
        extensions.insert(SKILLS.into(), json!({}));
        if ctx.catalog.operations.values().any(has_async) {
            extensions.insert(TASKS.into(), json!({}));
        }
        wanted["extensions"] = Value::Object(extensions);
    }
    if !same(capabilities, &wanted) {
        out.push(bad(
            DISCOVER,
            format!("server/discover declares the capabilities {wanted} (ATIP-0012 3.1, ATIP-0053 2.1, ATIP-0055 3.1)"),
        ));
    }
    if !is_cache_scope(&ctx.result["cacheScope"])
        || !is_integer(&ctx.result["ttlMs"])
        || ctx.result["ttlMs"].as_f64().is_some_and(|ttl| ttl < 0.0)
    {
        out.push(bad(
            DISCOVER,
            "server/discover has cacheScope public or private and an integer ttlMs of at least 0",
        ));
    }
    if !ctx.result["_meta"][SERVER_INFO_KEY].is_object() {
        out.push(bad(
            DISCOVER,
            "server/discover carries the server's name and version in _meta",
        ));
    }
    let instructions = ctx
        .result
        .get("instructions")
        .filter(|value| !value.is_null())
        .map_or_else(Default::default, text);
    let first = instructions.split('\n').next().unwrap_or_default();
    if !first.contains("`read`")
        || !first.contains("{\"operation\":\"schema\"}")
        || (ctx.catalog.level() == "L2"
            && !(first.contains("skills.list") && first.contains("skills.get")))
    {
        out.push(bad(
            INSTRUCTIONS,
            "the first line of the server instructions points at read {\"operation\":\"schema\"} (and names skills.list and skills.get at L2)",
        ));
    }
}

fn check_mcp_tools_list(ctx: &McpContext<'_>, out: &mut Vec<String>) {
    if !ctx.result.is_object() {
        out.push(bad(
            TOOLS_LIST,
            "tools/list answers a result: the server takes no initialize first (ATIP-0012 2)",
        ));
        return;
    }
    let wanted = tools_list(ctx.catalog);
    let listed: Vec<Value> = list(&ctx.result["tools"])
        .iter()
        .map(without_enum)
        .collect();
    let expected: Vec<Value> = wanted.iter().map(without_enum).collect();
    if !same(&Value::Array(listed), &Value::Array(expected)) {
        out.push(bad(TOOLS_LIST, "tools/list holds the tools of the effects the catalog has an operation of, in the order read, write, destructive, each as ATIP-0040 4.1 says, whose operation is an enum and no other member differs"));
    }
    // `catalog` is the one of the session, the one `schema` answers to its caller: the enum is judged against what that caller sees
    for tool in &wanted {
        let name = &tool["name"];
        let Some(actual) = list(&ctx.result["tools"])
            .iter()
            .find(|actual| actual["name"] == *name)
        else {
            continue;
        };
        let given = &actual["inputSchema"]["properties"]["operation"]["enum"];
        let ids: Vec<&str> = list(given).iter().filter_map(Value::as_str).collect();
        if !tool_effect(text(name).as_ref()).is_some_and(|effect| {
            actual["description"]
                .as_str()
                .is_some_and(|text| is_description(ctx.catalog, effect, &ids, text))
        }) {
            out.push(bad(
                TOOLS_LIST,
                format!("the description of the tool {} is the text of ATIP-0040 4.1, alone or with the line of every operation of its enum", text(name)),
            ));
        }
        if !same(
            given,
            &tool["inputSchema"]["properties"]["operation"]["enum"],
        ) {
            out.push(bad(
                TOOLS_LIST_ENUM,
                format!("the operation of the tool {} is an enum of exactly its operations of the catalog, in the order of tree.operations (ATIP-0040 4.1)", text(name)),
            ));
        }
    }
    if ctx.result.get("nextCursor").is_some() {
        out.push(bad(TOOLS_LIST_NEXT, "tools/list has no nextCursor"));
    }
    if !is_cache_scope(&ctx.result["cacheScope"])
        || !is_integer(&ctx.result["ttlMs"])
        || ctx.result["ttlMs"].as_f64().is_some_and(|ttl| ttl < 0.0)
    {
        out.push(bad(TOOLS_LIST_CACHE, "tools/list has cacheScope public or private and an integer ttlMs of at least 0 (ATIP-0040 4.1)"));
    }
}

fn check_mcp_task_get(ctx: &McpContext<'_>, task_id: &str, out: &mut Vec<String>) {
    let (scenario, work) = scenario_work(ctx.exchange, ctx.reference);
    if !ctx.notes.is_empty() {
        out.push(bad(
            PROGRESS,
            "progress notifications are not sent on tasks (ATIP-0055 2.3)",
        ));
    }
    let Some(work) = work else {
        out.push(bad(
            TASK_SHAPE,
            "tasks/get names the monitor answer it reports as its scenario",
        ));
        return;
    };
    let status = match work["state"].as_str() {
        Some("working") => "working",
        Some("cancelled") => "cancelled",
        _ => "completed",
    };
    if ctx.result["taskId"] != work["id"] || ctx.result["taskId"] != task_id {
        out.push(bad(TASK_SHAPE, "taskId is meta.work.id"));
    }
    if ctx.result["status"] != status {
        out.push(bad(
            TASK_STATUS,
            format!(
                "a work in state {} is a task with status {status}, not {} (ATIP-0055 2.3)",
                js_text(work.get("state")),
                js_text(ctx.result.get("status"))
            ),
        ));
    }
    if ctx.result.get("createdAt") != work.get("createdAt")
        || ctx.result.get("lastUpdatedAt") != work.get("updatedAt")
    {
        out.push(bad(
            TASK_SHAPE,
            "createdAt and lastUpdatedAt are meta.work.createdAt and updatedAt",
        ));
    }
    if !(ctx.result["ttlMs"].is_null() && ctx.result.get("ttlMs").is_some()
        || is_integer(&ctx.result["ttlMs"]))
    {
        out.push(bad(TASK_SHAPE, "ttlMs is an integer or null"));
    }
    if !positive_integer_or_absent(ctx.result.get("pollIntervalMs")) {
        out.push(bad(
            TASK_SHAPE,
            "pollIntervalMs is a positive integer when present",
        ));
    }
    let scenario = scenario.unwrap_or(&Value::Null);
    if status == "completed" {
        let inner = ctx.result["result"].as_object();
        if inner.is_some_and(|inner| inner.contains_key("resultType")) {
            out.push(bad(
                TASK_RESULT_TYPE,
                "the nested result of a completed task carries no resultType: resultType is a member of the tasks/get result itself (ATIP-0055 2.3)",
            ));
        }
        match inner {
            Some(inner)
                if inner.get("structuredContent").is_some_and(|content| same(content, scenario))
                    && inner.get("isError") == Some(&Value::Bool(scenario["ok"] == false)) =>
            {
                let mirrored = inner
                    .get("content")
                    .and_then(Value::as_array)
                    .and_then(|content| content.first())
                    .and_then(|block| serde_json::from_str::<Value>(&text(&block["text"])).ok())
                    .is_some_and(|parsed| same(&parsed, scenario));
                if !mirrored {
                    out.push(bad(MIRROR, "the task result's text block mirrors its structuredContent"));
                }
            }
            _ => out.push(bad(TASK_SHAPE, "a completed task's result is the monitor's CallToolResult, isError true exactly when ok is false")),
        }
    } else if ctx.result.get("result").is_some() || ctx.result.get("error").is_some() {
        out.push(bad(
            TASK_SHAPE,
            "a task that is not completed has neither result nor error",
        ));
    }
    out.extend(envelope_problems(ctx.catalog, scenario, None));
}

fn check_mcp_tasks(ctx: &McpContext<'_>, method: &str, state: &State, out: &mut Vec<String>) {
    if !ctx.tasks_on {
        let data = ctx
            .rpc_error
            .and_then(|error| error.get("data"))
            .filter(|data| data.is_object());
        if ctx.rpc_code != Some(-32021)
            || !data.is_some_and(|data| {
                same(
                    &data["requiredCapabilities"],
                    &json!({"extensions": {TASKS: {}}}),
                )
            })
        {
            out.push(bad(TASK_CAPABILITY, format!("{method} without the Tasks extension is the JSON-RPC error -32021 with requiredCapabilities (ATIP-0055 2.4)")));
        }
        return;
    }
    let task_id = js_text(ctx.params.get("taskId"));
    if method != "subscriptions/listen" && !state.tasks.contains(&task_id) {
        // the id is no work a monitor answered: unknown (-32602), unless a monitor could not look at it (-32603)
        let lookup_failed = state.unlooked.contains(&task_id);
        let due = if lookup_failed { -32603 } else { -32602 };
        if ctx.rpc_code != Some(due) || ctx.has_result {
            out.push(if lookup_failed {
                bad(
                    TASK_LOOKUP,
                    "a monitor could not look at the id (it answered UNAVAILABLE or the like): the task is not unknown but the lookup failed, the JSON-RPC error -32603 (ATIP-0055 2.4)",
                )
            } else {
                bad(TASK_UNKNOWN, "an unknown, lapsed or foreign taskId is the JSON-RPC error -32602 (ATIP-0055 2.4)")
            });
        }
        return;
    }
    if !ctx.result.is_object() {
        out.push(bad(TASK_SHAPE, format!("{method} answers a result")));
        return;
    }
    if method == "tasks/update" || method == "tasks/cancel" {
        if !same(ctx.result, &json!({"resultType": "complete"})) {
            out.push(bad(
                TASK_SHAPE,
                format!(
                    "{method} answers the empty acknowledgement {{\"resultType\":\"complete\"}}"
                ),
            ));
        }
        return;
    }
    if method == "subscriptions/listen" {
        out.extend(subscription_problems(ctx.exchange));
        return;
    }
    check_mcp_task_get(ctx, &task_id, out);
}

fn check_mcp_skills_surface(ctx: &McpContext<'_>, method: &str, out: &mut Vec<String>) {
    let guides = guides_of(ctx.reference);
    let entries = skill_entries(&guides);
    let uri = js_text(ctx.params.get("uri"));
    let fail = |why: &str| bad(SKILLS_SURFACE, format!("{method}: {why}"));
    if method == "skills/get" || method == "resources/read" {
        let known = if method == "skills/get" {
            entries.iter().any(|entry| entry["uri"] == uri.as_str())
        } else {
            guides.iter().any(|guide| guide.uri() == uri)
        };
        if !known {
            if ctx.rpc_code != Some(-32602) || ctx.has_result {
                out.push(fail("an unknown URI is the JSON-RPC error -32602"));
            }
            return;
        }
    }
    if !ctx.result.is_object() {
        out.push(bad(SKILLS_SURFACE, format!("{method} answers a result")));
        return;
    }
    match method {
        "skills/list" => {
            if !same(&ctx.result["skills"], &Value::Array(entries))
                || !is_cache_scope(&ctx.result["cacheScope"])
                || !is_integer(&ctx.result["ttlMs"])
                || ctx.result.get("nextCursor").is_some()
            {
                out.push(fail(
                    "the skills are the guides of skills.list, each with its static SKILL.md manifest (uri, sha256 digest, byte size), in one page with ttlMs and cacheScope public or private",
                ));
            }
        }
        "skills/get" => {
            let wanted = entries
                .iter()
                .find(|entry| entry["uri"] == uri.as_str())
                .cloned()
                .unwrap_or(Value::Null);
            if !same(
                &omit(ctx.result, &["resultType", "ttlMs", "cacheScope"]),
                &wanted,
            ) {
                out.push(fail("the skill entry is the guide's"));
            }
        }
        "resources/list" => {
            let wanted: Vec<Value> = guides
                .iter()
                .map(|guide| json!({"uri": guide.uri(), "name": guide.id, "description": guide.description, "mimeType": "text/markdown"}))
                .collect();
            if !same(&ctx.result["resources"], &Value::Array(wanted))
                || !is_cache_scope(&ctx.result["cacheScope"])
                || !is_integer(&ctx.result["ttlMs"])
            {
                out.push(fail("the resources are the files of the guides"));
            }
        }
        "resources/templates/list" => {
            if !same(&ctx.result["resourceTemplates"], &json!([])) {
                out.push(fail("resourceTemplates is empty"));
            }
        }
        _ => {
            let guide = guides.iter().find(|guide| guide.uri() == uri);
            let wanted = json!([{"uri": guide.map(Guide::uri), "mimeType": "text/markdown", "text": guide.map(Guide::file)}]);
            if !same(&ctx.result["contents"], &wanted) {
                out.push(fail("the contents are the file's text"));
            }
        }
    }
}

fn check_mcp_create_task(
    ctx: &McpContext<'_>,
    operation_name: &Value,
    operation: Option<&Value>,
    inner: &Map<String, Value>,
    state: &mut State,
    out: &mut Vec<String>,
) {
    let (scenario, work) = scenario_work(ctx.exchange, ctx.reference);
    if let Some(work) = work {
        state.tasks.insert(js_text(work.get("id")));
    }
    if !ctx.notes.is_empty() {
        out.push(bad(
            PROGRESS,
            "progress notifications are not sent on tasks (ATIP-0055 2.3)",
        ));
    }
    if !ctx.tasks_on {
        out.push(bad(TASK_WITHOUT, "a task is returned only to a client that declared io.modelcontextprotocol/tasks on the request (ATIP-0055 2.1)"));
    } else if let (Some(work), Some(_)) = (work, operation.filter(|operation| has_async(operation)))
    {
        if ctx.result["taskId"] != work["id"]
            || ctx.result["status"] != "working"
            || ctx.result.get("createdAt") != work.get("createdAt")
            || ctx.result.get("lastUpdatedAt") != work.get("updatedAt")
        {
            out.push(bad(
                TASK_SHAPE,
                "the task carries taskId, createdAt and lastUpdatedAt of meta.work, status working",
            ));
        }
        if !(ctx.result["ttlMs"].is_null() && ctx.result.get("ttlMs").is_some()
            || is_integer(&ctx.result["ttlMs"]))
        {
            out.push(bad(TASK_SHAPE, "ttlMs is an integer or null"));
        }
        if !positive_integer_or_absent(ctx.result.get("pollIntervalMs")) {
            out.push(bad(
                TASK_SHAPE,
                "pollIntervalMs is a positive integer when present",
            ));
        }
        if ctx.result.get("content").is_some() || ctx.result.get("structuredContent").is_some() {
            out.push(bad(TASK_SHAPE, "a CreateTaskResult carries no content"));
        }
        let id = js_text(Some(operation_name));
        let call = Request {
            operation: Some(id.clone()),
            attempted: Some(id),
            arguments: inner.clone(),
            batch: None,
        };
        out.extend(envelope_problems(
            ctx.catalog,
            scenario.unwrap_or(&Value::Null),
            Some(&call),
        ));
    } else {
        out.push(bad(
            TASK_SHAPE,
            "a CreateTaskResult answers an async operation that accepted work",
        ));
    }
}

fn check_mcp_progress(
    ctx: &McpContext<'_>,
    operation_id: &str,
    operation: &Value,
    inner: &Map<String, Value>,
    token: Option<&Value>,
    out: &mut Vec<String>,
) {
    let streams = list(&operation["outputs"])
        .iter()
        .any(|output| output["kind"] == "stream");
    if !ctx.notes.is_empty() && token.is_none() {
        out.push(bad(
            PROGRESS_TOKEN,
            "progress notifications without a progressToken",
        ));
    }
    if let (Some(token), true) = (token, streams) {
        for (at, note) in ctx.notes.iter().enumerate() {
            let note_params = &note["params"];
            if note["method"] != "notifications/progress"
                || note_params.get("progressToken") != Some(token)
            {
                out.push(bad(
                    PROGRESS,
                    format!("notification {at} is notifications/progress for the caller's token"),
                ));
            }
            if note_params["progress"].as_f64()
                != Some(f64::from(u32::try_from(at + 1).unwrap_or(u32::MAX)))
            {
                out.push(bad(
                    PROGRESS,
                    format!("notification {at}: progress is the event count, {}", at + 1),
                ));
            }
            if !note_params["message"].as_str().is_some_and(is_compact) {
                out.push(bad(
                    PROGRESS,
                    format!("notification {at}: message is the event's data as compact JSON"),
                ));
            }
        }
    }
    let waits = inner.get("wait") == Some(&Value::Bool(true))
        && ctx
            .catalog
            .operations
            .values()
            .any(|other| has_async(other) && other["async"]["monitor"] == operation_id);
    match token {
        Some(token) if waits => {
            let mut last = 0.0;
            for (at, note) in ctx.notes.iter().enumerate() {
                let note_params = &note["params"];
                let progress = note_params["progress"].as_f64().unwrap_or(-1.0);
                if note_params.get("progressToken") != Some(token) || progress < last {
                    out.push(bad(PROGRESS, format!("notification {at} of a wait carries the caller's token and a progress that does not go back")));
                }
                last = progress;
            }
        }
        Some(_) if !streams && !ctx.notes.is_empty() => out.push(bad(
            PROGRESS,
            "progress notifications on an operation that neither streams nor waits",
        )),
        _ => {}
    }
}

struct ToolCall<'a> {
    tool: &'a str,
    operation_id: &'a str,
    operation: &'a Value,
    tool_arguments: &'a Value,
    inner: &'a Map<String, Value>,
    envelope: &'a Value,
}

fn check_mcp_tool_call_refusal(
    ctx: &McpContext<'_>,
    tc: &ToolCall<'_>,
    error: Option<&Map<String, Value>>,
    out: &mut Vec<String>,
) -> bool {
    let call = |arguments: Map<String, Value>| Request {
        operation: Some(tc.operation_id.to_string()),
        attempted: Some(tc.operation_id.to_string()),
        arguments,
        batch: None,
    };
    if tc.operation["effect"] != tc.tool {
        let wrong_tool = error.is_some_and(|error| {
            error.get("code") == Some(&json!("INPUT_INVALID"))
                && error.get("reason") == Some(&json!("WRONG_TOOL"))
        });
        if !wrong_tool || error.and_then(|error| error.get("refused")) != Some(&Value::Bool(true)) {
            out.push(bad(
                WRONG_TOOL,
                format!(
                    "{} has effect {}: through {} it is INPUT_INVALID, reason WRONG_TOOL, refused",
                    tc.operation_id,
                    js_text(tc.operation.get("effect")),
                    tc.tool
                ),
            ));
        }
        if wrong_tool {
            let hint = error
                .and_then(|error| error.get("hint"))
                .filter(|hint| hint.is_object());
            let right = hint.is_some_and(|hint| {
                hint["operation"] == tc.operation_id
                    && same(hint.get("arguments").unwrap_or(ctx.empty), ctx.empty)
                    && hint.get("missing").is_none()
            });
            if !right {
                out.push(bad(
                    HINT,
                    "the WRONG_TOOL hint is the step of the operation alone: it repeats none of the arguments, which the tool never read, and has no missing (ATIP-0040 1.4)",
                ));
            }
        }
        let judged = Request {
            attempted: None,
            ..call(tc.inner.clone())
        };
        out.extend(envelope_problems(ctx.catalog, tc.envelope, Some(&judged)));
        return true;
    }
    if error.is_some_and(|error| error.get("reason") == Some(&json!("WRONG_TOOL"))) {
        out.push(bad(
            WRONG_TOOL,
            "WRONG_TOOL for an operation called through the tool of its effect",
        ));
    }
    let bytes = tc
        .tool_arguments
        .get("arguments")
        .unwrap_or(ctx.empty)
        .to_string()
        .len();
    let max_bytes = tc.operation["input"]["maxBytes"]
        .as_f64()
        .unwrap_or(f64::INFINITY);
    if crate::judge::exceeds_limit(bytes, max_bytes) {
        let too_large = error.is_some_and(|error| {
            error.get("code") == Some(&json!("INPUT_TOO_LARGE"))
                && error.get("reason") == Some(&json!("TOO_MANY_BYTES"))
                && error.get("field") == Some(&json!(""))
        });
        if !too_large {
            out.push(bad(SIZE, format!("arguments of {bytes} bytes, over input.maxBytes {max_bytes}, is INPUT_TOO_LARGE, reason TOO_MANY_BYTES, field \"\"")));
        }
        let judged = Request {
            attempted: None,
            ..call(Map::new())
        };
        out.extend(envelope_problems(ctx.catalog, tc.envelope, Some(&judged)));
        return true;
    }
    let not_object = tc
        .tool_arguments
        .get("arguments")
        .is_some_and(|given| !given.is_object());
    if not_object {
        let refused = error.is_some_and(|error| {
            error.get("code") == Some(&json!("INPUT_INVALID"))
                && error.get("reason") == Some(&json!("NOT_OBJECT"))
                && error.get("refused") == Some(&Value::Bool(true))
        });
        if !refused {
            out.push(bad(
                NOT_OBJECT,
                "an `arguments` that is not an object is INPUT_INVALID, reason NOT_OBJECT, refused",
            ));
        } else if error.is_some_and(|error| error.get("received").is_some()) {
            out.push(bad(
                NOT_OBJECT_ECHO,
                "NOT_OBJECT carries no received: the value given is not repeated (ATIP-0006 1.1)",
            ));
        }
        let judged = Request {
            attempted: None,
            ..call(Map::new())
        };
        out.extend(envelope_problems(ctx.catalog, tc.envelope, Some(&judged)));
        return true;
    }
    false
}

fn check_mcp_tool_call_operation(
    ctx: &McpContext<'_>,
    tc: &ToolCall<'_>,
    state: &mut State,
    out: &mut Vec<String>,
) {
    let error = tc.envelope["error"].as_object();
    let watched = tc.inner.get("id").is_some_and(Value::is_string)
        && ctx
            .catalog
            .operations
            .values()
            .any(|other| has_async(other) && other["async"]["monitor"] == tc.operation_id);
    // the monitor's answer says the id is no work of the caller's with NOT_FOUND, EXPIRED or DENIED, or INVALID on
    // /id; any other answer without meta.work is "could not look" (ATIP-0055 2.4)
    if let Some(error) = error.filter(|_| watched && !tc.envelope["meta"]["work"].is_object()) {
        let condition = condition_of(&js_text(error.get("code")));
        let not_mine = matches!(
            condition,
            Some(Condition::NotFound | Condition::Expired | Condition::Denied)
        ) || (condition == Some(Condition::Invalid)
            && error.get("field") == Some(&json!("/id")));
        let id = js_text(tc.inner.get("id"));
        if not_mine {
            state.unlooked.remove(&id);
        } else {
            state.unlooked.insert(id);
        }
    }
    if check_mcp_tool_call_refusal(ctx, tc, error, out) {
        return;
    }
    let judged = Request {
        operation: Some(tc.operation_id.to_string()),
        attempted: Some(tc.operation_id.to_string()),
        arguments: tc.inner.clone(),
        batch: None,
    };
    if tc.operation_id == "schema" {
        if tc.envelope["ok"] == true {
            out.extend(contract_problem(Shape::Catalog, tc.envelope));
        } else {
            out.extend(envelope_problems(ctx.catalog, tc.envelope, Some(&judged)));
        }
        out.extend(schema_answer_problems(ctx.catalog, tc.envelope, tc.inner));
    } else {
        out.extend(envelope_problems(ctx.catalog, tc.envelope, Some(&judged)));
        out.extend(request_answer_problems(
            ctx.catalog,
            tc.operation,
            tc.inner,
            tc.envelope,
        ));
    }
    // a client that declared the Tasks extension gets a task for accepted work, never the plain envelope (ATIP-0055 2.1)
    if ctx.tasks_on
        && has_async(tc.operation)
        && tc.envelope["ok"] == true
        && tc.envelope["meta"]["work"].is_object()
    {
        out.push(bad(
            TASK_EXPECTED,
            "an async operation that accepted work answers a client that declared the Tasks extension with a CreateTaskResult (ATIP-0055 2.1)",
        ));
    }
    let token = ctx.params["_meta"].get("progressToken");
    check_mcp_progress(ctx, tc.operation_id, tc.operation, tc.inner, token, out);
}

fn check_mcp_tools_call(ctx: &McpContext<'_>, state: &mut State, out: &mut Vec<String>) {
    let tool = js_text(ctx.params.get("name"));
    let names = tool_names();
    if !names.contains(&tool.as_str()) {
        if ctx.rpc_code != Some(-32602) {
            out.push(bad(
                UNKNOWN_TOOL,
                "an unknown MCP tool name is the JSON-RPC error -32602 (T1)",
            ));
            return;
        }
        let Some(envelope) = ctx
            .rpc_error
            .and_then(|error| error.get("data"))
            .filter(|data| data.is_object())
        else {
            out.push(bad(
                UNKNOWN_TOOL_DATA,
                "the -32602 error carries the failure envelope as data",
            ));
            return;
        };
        if !envelope["error"].is_object() || envelope["error"]["code"] != "OPERATION_NOT_FOUND" {
            out.push(bad(
                UNKNOWN_TOOL_DATA,
                "an unknown MCP tool name is OPERATION_NOT_FOUND",
            ));
        } else if !same(&envelope["error"]["expected"], &json!(names)) {
            out.push(bad(
                UNKNOWN_TOOL_DATA,
                "expected lists the three tool names",
            ));
        }
        out.extend(envelope_problems(ctx.catalog, envelope, None));
        if ctx.result.is_object() {
            out.push(bad(UNKNOWN_TOOL, "an unknown MCP tool name has no result"));
        }
        return;
    }
    if !ctx.result.is_object() {
        out.push(bad(
            CALL_RESULT,
            "a call of an umbrella tool answers a result",
        ));
        return;
    }
    let tool_arguments = if ctx.params["arguments"].is_object() {
        &ctx.params["arguments"]
    } else {
        ctx.empty
    };
    let operation_name = &tool_arguments["operation"];
    let operation = operation_name
        .as_str()
        .and_then(|id| ctx.catalog.operations.get(id));
    let empty_map = Map::new();
    let inner = tool_arguments["arguments"]
        .as_object()
        .unwrap_or(&empty_map);
    if ctx.is_task {
        check_mcp_create_task(ctx, operation_name, operation, inner, state, out);
        return;
    }
    let envelope = &ctx.result["structuredContent"];
    if !envelope.is_object() {
        out.push(bad(STRUCTURED, "structuredContent is the envelope"));
        return;
    }
    let content = list(&ctx.result["content"]);
    match content {
        [block] if block.is_object() && block["type"] == "text" => {
            let block_text = js_text(block.get("text"));
            if !serde_json::from_str::<Value>(&block_text)
                .is_ok_and(|parsed| same(&parsed, envelope))
            {
                out.push(bad(MIRROR, "the text block mirrors structuredContent"));
            }
            if !is_compact(&block_text) {
                out.push(bad(COMPACT, "the text block holds compact JSON"));
            }
        }
        _ => out.push(bad(CONTENT, "content is one text block")),
    }
    if ctx.result.get("isError") != Some(&Value::Bool(envelope["ok"] == false)) {
        out.push(bad(
            IS_ERROR,
            "isError is true exactly when ok is false (T3)",
        ));
    }
    let error = envelope["error"].as_object();
    let refuse =
        |out: &mut Vec<String>, code: &str, reason: Option<&str>, call: Option<Request>| {
            let matches = error.is_some_and(|error| {
                error.get("code") == Some(&json!(code))
                    && error.get("reason").and_then(Value::as_str) == reason
            });
            if !matches {
                let reason =
                    reason.map_or_else(Default::default, |reason| format!(" reason {reason}"));
                out.push(bad(
                    OPERATION,
                    format!("the call is refused with {code}{reason}"),
                ));
            }
            out.extend(envelope_problems(ctx.catalog, envelope, call.as_ref()));
        };
    let Some(operation_id) = operation_name.as_str() else {
        let reason = if tool_arguments.get("operation").is_none() {
            "MISSING_ARGUMENT"
        } else {
            "INVALID_VALUE"
        };
        refuse(out, "INPUT_INVALID", Some(reason), None);
        return;
    };
    let Some(operation) = operation else {
        let code = if ctx.catalog.collections.contains_key(operation_id) {
            "OPERATION_REQUIRED"
        } else {
            "OPERATION_NOT_FOUND"
        };
        let attempted = Request {
            operation: None,
            attempted: Some(operation_id.to_string()),
            arguments: Map::new(),
            batch: None,
        };
        refuse(out, code, None, Some(attempted));
        return;
    };
    check_mcp_tool_call_operation(
        ctx,
        &ToolCall {
            tool: &tool,
            operation_id,
            operation,
            tool_arguments,
            inner,
            envelope,
        },
        state,
        out,
    );
}

/// One JSON-RPC exchange of the MCP binding: one line per problem.
pub(crate) fn mcp_exchange(
    exchange: &Value,
    catalog: &Catalog,
    reference: &Reference,
    state: &mut State,
) -> Vec<String> {
    let mut out = Vec::new();
    let request = &exchange["request"];
    let response = &exchange["response"];
    let notes = list(&exchange["notifications"]);
    if request["jsonrpc"] != "2.0"
        || response["jsonrpc"] != "2.0"
        || request.get("id") != response.get("id")
    {
        out.push(bad(RPC, "a JSON-RPC request and its response share the id"));
    }
    let empty = json!({});
    let params = if request["params"].is_object() {
        &request["params"]
    } else {
        &empty
    };
    let protocol = if params["_meta"].is_object() {
        &params["_meta"]
    } else {
        &empty
    };
    let version = &protocol[VERSION_KEY];
    let rpc_error = response["error"].as_object();
    let rpc_code = rpc_error
        .and_then(|error| error.get("code"))
        .and_then(Value::as_i64);
    let has_result = response.get("result").is_some();
    if !version.is_string() || !protocol[CAPABILITIES_KEY].is_object() {
        if rpc_code != Some(-32602) || has_result {
            out.push(bad(
                PROTOCOL,
                "a request without the protocol fields of MCP 2026-07-28 in _meta (an initialize among them) is the JSON-RPC error -32602, never a result (ATIP-0012 2.1)",
            ));
        }
        return out;
    }
    let version = text(version).into_owned();
    if version != REVISION {
        if rpc_code != Some(-32022) || has_result {
            out.push(bad(VERSION, format!("a request of revision {version} is the JSON-RPC error -32022, never a result (ATIP-0012 2.2)")));
        } else {
            let data = rpc_error
                .and_then(|error| error.get("data"))
                .unwrap_or(&Value::Null);
            if !data.is_object()
                || !same(&data["supported"], &json!([REVISION]))
                || data["requested"] != version.as_str()
            {
                out.push(bad(VERSION, format!("the -32022 error carries data {{supported: [\"{REVISION}\"], requested: \"{version}\"}}")));
            }
        }
        return out;
    }
    let tasks_on = protocol[CAPABILITIES_KEY]["extensions"][TASKS].is_object();
    let result = &response["result"];
    let is_task = result.is_object() && result["resultType"] == "task";
    let method = js_text(request.get("method"));
    if result.is_object()
        && result["resultType"] != "complete"
        && !is_task
        && !["tasks/update", "tasks/cancel"].contains(&method.as_str())
    {
        out.push(bad(
            RESULT_TYPE,
            "every result has resultType \"complete\" (ATIP-0013 1, ATIP-0039 2.4)",
        ));
    }
    let ctx = McpContext {
        exchange,
        catalog,
        reference,
        params,
        result,
        rpc_error,
        rpc_code,
        has_result,
        tasks_on,
        is_task,
        notes,
        empty: &empty,
    };
    if method == "server/discover" {
        check_mcp_discover(&ctx, &mut out);
        return out;
    }
    if method == "tools/list" {
        check_mcp_tools_list(&ctx, &mut out);
        return out;
    }
    if [
        "tasks/get",
        "tasks/update",
        "tasks/cancel",
        "subscriptions/listen",
    ]
    .contains(&method.as_str())
    {
        check_mcp_tasks(&ctx, &method, state, &mut out);
        return out;
    }
    if [
        "skills/list",
        "skills/get",
        "resources/list",
        "resources/templates/list",
        "resources/read",
    ]
    .contains(&method.as_str())
    {
        check_mcp_skills_surface(&ctx, &method, &mut out);
        return out;
    }
    if method != "tools/call" {
        if rpc_code != Some(-32601) {
            out.push(bad(
                METHOD,
                format!("method {method} is none of server/discover, tools/list, tools/call or the extension methods: the JSON-RPC error -32601 (ATIP-0012 2.3)"),
            ));
        }
        return out;
    }
    check_mcp_tools_call(&ctx, state, &mut out);
    out
}
