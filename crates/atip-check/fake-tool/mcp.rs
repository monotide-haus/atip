//! The fake tool's MCP binding: `fake serve` with `FAKE_MCP` in its environment serves the same operations, on the same
//! state (the working directory), as an MCP server over stdio, with the `atip` crate's MCP adapter (`atip::mcp`): the
//! three umbrella tools by effect, the order of ATIP-0039 1.1, the envelope in `structuredContent` and as text,
//! `isError`, one progress notification per stream event when the caller gives a token, the Skills extension over the
//! guide, and the Tasks extension over `jobs.create`, `backups.create` and their monitors. It speaks MCP `2026-07-28` alone: every
//! request carries the protocol fields in `_meta` ([`atip::mcp::protocol_error`] refuses the others), there is no
//! handshake, and `server/discover` describes the server. Each seed named `mcp…` breaks one rule of the binding; the
//! seeds named `parity…` make the MCP binding answer otherwise than the CLI.

use std::io::{BufRead, Write};
use std::sync::LazyLock;

use serde_json::{Map, Value, json};

use atip::mcp::{Lookup, Refusal, Skills, TaskSettings};
use atip::{Binding, Catalog, Error};

use crate::{DESCRIBED, Reply, TOOL, VERSION, failure, guides, outgoing, run, seeded, served};

/// The catalog the MCP binding serves over stdio, where the operations with a `path` argument stay (ATIP-0025 2.1).
pub static CATALOG: LazyLock<Catalog> = LazyLock::new(|| {
    let mut catalog = DESCRIBED.catalog.project(Binding::Mcp, true);
    if seeded("digestHidden") {
        hide_digest(&mut catalog);
    }
    catalog
});

/// `items.prune`, which remembers plans, as a connection that is a party is shown it (ATIP-0041 1.7).
fn hide_digest(catalog: &mut Catalog) {
    const DIGEST: &str = "planDigest";
    if let Some(operation) = catalog
        .operations
        .get_mut("items.prune")
        .and_then(Value::as_object_mut)
    {
        if let Some(arguments) = operation.get_mut("arguments").and_then(Value::as_array_mut) {
            // an entry is an argument object, or the name of a reserved one
            arguments.retain(|argument| {
                argument.as_str() != Some(DIGEST) && atip::catalog::name_of(argument) != DIGEST
            });
        }
        if let Some(constraints) = operation
            .get_mut("constraints")
            .and_then(Value::as_array_mut)
        {
            constraints.retain(|constraint| constraint["if"]["name"] != DIGEST);
            if constraints.is_empty() {
                operation.remove("constraints");
            }
        }
    }
    let Some(schemas) = catalog
        .schemas
        .get_mut("items.prune")
        .and_then(|answer| answer.get_mut("schemas"))
    else {
        return;
    };
    if let Some(properties) = schemas["Input"]["properties"].as_object_mut() {
        properties.remove(DIGEST);
    }
    if let Some(required) = schemas["Preview"]["required"].as_array_mut() {
        required.retain(|name| name != DIGEST);
    }
}

/// How long a client may keep `server/discover`, `tools/list` and the skill lists.
const TTL_MS: u64 = 300_000;

/// The tasks the server reports: kept for a day, polled every tenth of a second.
const TASKS: TaskSettings = TaskSettings {
    ttl_ms: Some(86_400_000),
    poll_interval_ms: Some(100),
};

/// The guide as the Skills extension serves it.
static SKILLS: LazyLock<Skills> = LazyLock::new(|| Skills::new(guides(), TTL_MS));

/// The server: reads one JSON-RPC message per line of stdin until it ends, and answers each in turn on stdout.
pub fn serve() {
    let stdin = std::io::stdin();
    for line in stdin.lock().lines() {
        let Ok(line) = line else {
            break;
        };
        if line.trim().is_empty() {
            continue;
        }
        handle(&line);
    }
}

/// Writes one message as one line of stdout.
fn send(message: &Value) {
    let mut stdout = std::io::stdout().lock();
    let _written = writeln!(stdout, "{}", atip::line(message)).and_then(|()| stdout.flush());
}

/// One message: a request is answered on stdout, a notification or an answer of the client is read and dropped.
fn handle(line: &str) {
    let Ok(message) = serde_json::from_str::<Value>(line) else {
        send(
            &json!({"jsonrpc": "2.0", "id": null, "error": atip::mcp::rpc_error(-32700, "Parse error", None)}),
        );
        return;
    };
    let (Some(method), Some(id)) = (message["method"].as_str(), message.get("id")) else {
        return;
    };
    served("request");
    let params = &message["params"];
    if method == "initialize"
        && let Some(requested) = params["protocolVersion"].as_str()
        && ((seeded("mcpLegacyInitialize") && requested == "2025-11-25")
            || (seeded("mcpCurrentInitialize") && requested == atip::mcp::REVISION))
    {
        send(&json!({
            "jsonrpc": "2.0",
            "id": id,
            "result": {
                "protocolVersion": requested,
                "capabilities": {"tools": {}},
                "serverInfo": {"name": TOOL, "version": VERSION},
            },
        }));
        return;
    }
    if !seeded("mcpAnyVersion")
        && let Some(refusal) = atip::mcp::protocol_error(params)
    {
        send(&json!({"jsonrpc": "2.0", "id": id, "error": refusal}));
        return;
    }
    if method == "subscriptions/listen" && atip::mcp::declares_tasks(params) {
        if seeded("mcpListenOld") {
            send(
                &json!({"jsonrpc": "2.0", "id": id, "result": {"resultType": "complete", "taskIds": []}}),
            );
            return;
        }
        send(&atip::mcp::subscription_acknowledged(id));
        send(&json!({"jsonrpc": "2.0", "id": id, "result": atip::mcp::subscription_closed(id)}));
        return;
    }
    let answered = match method {
        "server/discover" => Ok(discover()),
        "tools/list" => {
            let mut result = atip::mcp::tools_list_result(&CATALOG, TTL_MS);
            if seeded("mcpToolsListOrder")
                && let Some(tools) = result["tools"].as_array_mut()
            {
                tools.swap(1, 2);
            }
            if seeded("mcpToolsListNoEnum")
                && let Some(tools) = result["tools"].as_array_mut()
            {
                for tool in tools {
                    if let Some(operation) =
                        tool["inputSchema"]["properties"]["operation"].as_object_mut()
                    {
                        operation.remove("enum");
                    }
                }
            }
            Ok(result)
        }
        "tools/call" => call(params),
        "tasks/get" | "tasks/update" | "tasks/cancel" | "subscriptions/listen" => {
            tasks(method, params)
        }
        _ => SKILLS.answer(method, params).map_or_else(
            || {
                Err(atip::mcp::rpc_error(
                    atip::mcp::METHOD_NOT_FOUND,
                    &format!("Method not found: {method}"),
                    None,
                ))
            },
            |answered| {
                answered.map(|mut result| {
                    if method == "skills/list" && seeded("mcpSkillDigestStale") {
                        result["skills"][0]["resources"][0]["digest"] =
                            json!(format!("sha256:{}", "0".repeat(64)));
                    }
                    result
                })
            },
        ),
    };
    match answered {
        Ok(mut result) => {
            if result.get("resultType").is_none() {
                result["resultType"] = json!("complete");
            }
            result["_meta"] =
                json!({atip::mcp::SERVER_INFO_KEY: {"name": TOOL, "version": VERSION}});
            send(&json!({"jsonrpc": "2.0", "id": id, "result": result}));
        }
        Err(error) => send(&json!({"jsonrpc": "2.0", "id": id, "error": error})),
    }
}

/// The result of `server/discover`; with `mcpInstructionsOld`, instructions that point at a tool named `schema`.
fn discover() -> Value {
    let mut result = atip::mcp::discover_result(&CATALOG, TTL_MS);
    if seeded("mcpDiscoverNoHints")
        && let Some(members) = result.as_object_mut()
    {
        members.remove("ttlMs");
    }
    if seeded("mcpInstructionsOld") {
        result["instructions"] = json!(format!(
            "{TOOL}: call the tool `schema` to discover the operations; skills.list and skills.get give the guides."
        ));
    }
    result
}

/// A `tools/call`, resolved in the order of ATIP-0039 1.1: its result, or the JSON-RPC error of an unknown tool.
fn call(params: &Value) -> Result<Value, Value> {
    let name = params["name"].as_str().unwrap_or_default();
    let tool_arguments = params["arguments"].as_object().cloned().unwrap_or_default();
    let token = params["_meta"].get("progressToken").cloned();
    let (operation, arguments) = match atip::mcp::resolve(&CATALOG, name, &tool_arguments) {
        Ok(resolved) => resolved,
        Err(Refusal::UnknownTool(refusal)) => {
            let envelope = envelope_of(failure(None, refusal));
            if seeded("mcpUnknownToolResult") {
                return Ok(result(&envelope));
            }
            return Err(atip::mcp::rpc_error(
                atip::mcp::INVALID_PARAMS,
                &format!("Unknown tool: {name}"),
                Some(envelope),
            ));
        }
        Err(Refusal::Refused { operation, error }) => {
            let runs = seeded("mcpWrongToolRuns") && error.reason_name() == Some("WRONG_TOOL");
            match (runs, operation) {
                (true, Some(operation)) => {
                    let given = tool_arguments
                        .get("arguments")
                        .and_then(Value::as_object)
                        .cloned()
                        .unwrap_or_default();
                    (operation, given)
                }
                (_, operation) => {
                    return Ok(result(&envelope_of(failure(operation.as_deref(), error))));
                }
            }
        }
    };
    if seeded("mcpElicits") && operation == "items.get" {
        send(
            &json!({"jsonrpc": "2.0", "id": "elicit-1", "method": "elicitation/create", "params": {
                "message": "Which item?",
                "requestedSchema": {"type": "object", "properties": {"id": {"type": "string"}}},
            }}),
        );
    }
    // `mcpBareFailure`: the handler of `items.get` fails without an envelope, and prints on stderr the `SHOWN_…`
    // variables it was started with, and the password of one that is a URL.
    if seeded("mcpBareFailure") && operation == "items.get" {
        for (name, value) in std::env::vars() {
            if !name.starts_with("SHOWN_") {
                continue;
            }
            eprintln!("{name} is {value}");
            if let Some((user, _)) = value.split_once('@') {
                let password = user.rsplit(':').next().unwrap_or_default();
                eprintln!("its password is {password}");
            }
        }
        return Err(atip::mcp::rpc_error(-32603, "the handler failed", None));
    }
    match operate(&operation, &arguments) {
        Reply::One(envelope) => {
            let mut value = outgoing(&envelope);
            change(&operation, &mut value);
            let accepting = CATALOG
                .operation(&operation)
                .is_some_and(|document| document["async"].is_object());
            if accepting
                && atip::mcp::declares_tasks(params)
                && let Some(task) = atip::mcp::create_task_result(&value, TASKS)
            {
                return Ok(task);
            }
            Ok(result(&value))
        }
        Reply::Stream(lines, _) => {
            let mut count = 0;
            for line in lines.iter().filter(|line| line["type"] == "event") {
                count += 1;
                let token = match (&token, seeded("mcpProgressWithoutToken")) {
                    (Some(token), _) => token.clone(),
                    (None, true) => json!("unasked"),
                    (None, false) => continue,
                };
                send(&atip::mcp::progress(&token, count, &line["data"]));
            }
            match lines.last().filter(|line| line["type"] == "end") {
                Some(end) => Ok(result(&end["result"])),
                None => Err(atip::mcp::rpc_error(
                    atip::mcp::INTERNAL_ERROR,
                    "Internal error: the stream has no end",
                    None,
                )),
            }
        }
        Reply::Text(text) => Err(atip::mcp::rpc_error(
            atip::mcp::INTERNAL_ERROR,
            &format!("Internal error: {text}"),
            None,
        )),
    }
}

/// A method of the Tasks extension (ATIP-0055 2.4): `-32021` for a client that did not declare it, the task found
/// among the monitors' answers, `-32602` for an id no monitor knows as the caller's and `-32603` when one could not
/// look.
fn tasks(method: &str, params: &Value) -> Result<Value, Value> {
    if !atip::mcp::declares_tasks(params) {
        return Err(atip::mcp::tasks_required());
    }
    let monitors = atip::mcp::monitors(&CATALOG);
    let lookup = atip::mcp::find_task(&monitors, &params["taskId"], |monitor, arguments| {
        Some(envelope_of(operate(monitor, &arguments)))
    });
    if seeded("mcpTaskUnknownInternal") && lookup == Lookup::Unknown {
        return Err(atip::mcp::rpc_error(
            atip::mcp::INTERNAL_ERROR,
            "Internal error",
            None,
        ));
    }
    if let Some(error) = atip::mcp::lookup_error(&lookup) {
        return Err(error);
    }
    let Lookup::Task { monitor, work } = lookup else {
        return Err(atip::mcp::rpc_error(
            atip::mcp::INTERNAL_ERROR,
            "Internal error",
            None,
        ));
    };
    let task_id = work["id"].as_str().unwrap_or_default();
    match method {
        "tasks/get" => {
            let ended = !matches!(work["state"].as_str(), Some("working" | "cancelled"));
            let waited = ended.then(|| {
                let mut arguments = Map::new();
                arguments.insert("id".into(), json!(task_id));
                arguments.insert("wait".into(), json!(true));
                envelope_of(operate(monitor, &arguments))
            });
            Ok(atip::mcp::task_result(&work, waited.as_ref(), TASKS))
        }
        "tasks/cancel" => {
            crate::cancel(task_id);
            Ok(json!({}))
        }
        _ => Ok(json!({})),
    }
}

/// The seeds that make the MCP binding answer otherwise than the CLI.
fn change(operation: &str, value: &mut Value) {
    if value["ok"] != true {
        return;
    }
    if seeded("parityAnswerDiffers") && operation == "items.get" {
        value["data"]["size"] = json!(value["data"]["size"].as_u64().unwrap_or(0) + 1);
    }
}

/// The tool result of `envelope` (ATIP-0013 1), and the seeds that change it.
fn result(envelope: &Value) -> Value {
    let mut result = atip::mcp::call_result(envelope);
    if seeded("mcpTextDiffers") && envelope["meta"]["operation"] == "status" {
        let mut other = envelope.clone();
        if let Some(meta) = other["meta"].as_object_mut() {
            meta.remove("operation");
        }
        result["content"][0]["text"] = json!(atip::line(&other));
    }
    if seeded("mcpIsErrorFalse") && envelope["error"]["reason"] == "UNKNOWN_ARGUMENT" {
        result["isError"] = json!(false);
    }
    result
}

fn envelope_of(reply: Reply) -> Value {
    match reply {
        Reply::One(envelope) => outgoing(&envelope),
        Reply::Stream(lines, _) => lines.last().map_or_default(|end| end["result"].clone()),
        Reply::Text(text) => envelope_of(failure(None, Error::core("INTERNAL", text))),
    }
}

/// The operation `operation` on the input document `arguments`, once the call resolved (its size and shape included,
/// [`atip::mcp::resolve`]): its input, then the operation itself.
fn operate(operation: &str, arguments: &Map<String, Value>) -> Reply {
    let Some(spec) = DESCRIBED.spec(operation) else {
        return failure(Some(operation), Error::core("INTERNAL", "no spec"));
    };
    match atip::input::document(&spec, arguments) {
        Ok(request) => run(operation, &request, false),
        Err(error) => failure(Some(operation), error),
    }
}
