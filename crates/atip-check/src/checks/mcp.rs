//! The checks of the MCP binding alone (ATIP-0039, ATIP-0040, ATIP-0012 2.4 and 3.1, ATIP-0013 3, ATIP-0022 1.1, ATIP-0025 2.1, ATIP-0046 1, ATIP-0053 to ATIP-0055): what the three umbrella tools, the tool result, the
//! JSON-RPC framing, `server/discover` and its instructions, progress notifications, the Skills and Tasks extensions and
//! MCP `2026-07-28` alone add to the core. The calls the rendering of ATIP-0040 Table T9 never makes (another tool, a missing
//! operation, an operation through the tool of another effect, `arguments` that is no object or too long, a
//! `progressToken`, `tools/list`, a request of another revision or without the protocol fields, the methods of the
//! extensions) go through [`McpDriver`]'s raw calls; the tool result, the requests the server sent and the
//! notifications of every answer of the run are judged by [`judge`].
//!
//! [`McpDriver`]: crate::driver::McpDriver

use std::borrow::Cow;
use std::collections::{BTreeMap, BTreeSet};
use std::rc::Rc;

use serde_json::{Map, Value, json};

use super::compare::{differences, show};
use super::{Ctx, Res};
use crate::driver::mcp::{Exchange, PROGRESS_TOKEN, Raw};
use crate::driver::{Answer, State};
use crate::report::{CheckResult, Detail};

/// The state the raw calls of a run use: the shared copy in interface mode, a fresh one in a deep run.
fn state(ctx: &Ctx<'_>) -> State {
    if ctx.deep {
        State::Fresh
    } else {
        State::Shared
    }
}

/// Sends `raw` and records its answer with the run's.
fn send(ctx: &mut Ctx<'_>, raw: &Raw) -> Res<Rc<Answer>> {
    let state = state(ctx);
    let answer = ctx.mcp().send_raw(raw, state)?;
    ctx.seen(&answer);
    Ok(answer)
}

/// The tool of the operation `id`'s effect.
fn tool_of(ctx: &Ctx<'_>, id: &str) -> String {
    ctx.effect(id)
}

/// The arguments a generated call of `id` gives: its fixture request or example, else none.
fn base_of(ctx: &Ctx<'_>, id: &str) -> Map<String, Value> {
    ctx.covered()
        .into_iter()
        .find(|(covered, _)| covered == id)
        .map_or_default(|(_, base)| base)
}

/// Runs the checks of the MCP binding that send calls of their own, before the core's input checks.
pub fn run(ctx: &mut Ctx<'_>) -> Res<()> {
    if ctx.begins("L1.mcp-tools-list") {
        tools_list(ctx)?;
    }
    if ctx.begins("L1.mcp-unknown-tool") {
        unknown_tool(ctx)?;
    }
    if ctx.begins("L0.mcp-revision") {
        revision(ctx)?;
    }
    if ctx.begins("L0.mcp-discover") || ctx.begins("L1.mcp-discover") {
        discover(ctx)?;
    }
    if ctx.begins("L1.mcp-resolution") {
        resolution(ctx)?;
    }
    Ok(())
}

/// Runs the checks of the MCP binding that judge what the core checks left, after them.
pub fn run_after(ctx: &mut Ctx<'_>) -> Res<()> {
    if ctx.begins("L2.mcp-progress") {
        progress(ctx)?;
    }
    if ctx.begins("L2.mcp-tasks") {
        tasks(ctx)?;
    }
    if ctx.begins("L2.mcp-skills") {
        skills(ctx)?;
    }
    if ctx.begins("L0.mcp-no-prompt") {
        ctx.judged("L0.mcp-no-prompt");
    }
    Ok(())
}

/// What one MCP answer of the run adds: the tool result (`L0.mcp-result`), no request of the server
/// (`L0.mcp-no-prompt`), no progress notification without a token (`L2.mcp-progress`).
pub fn judge(ctx: &mut Ctx<'_>, answer: &Answer) {
    let Some(exchange) = answer.mcp() else {
        return;
    };
    if ctx.runs("L0.mcp-result") {
        for problem in result_problems(exchange) {
            ctx.fail_at("L0.mcp-result", answer, problem);
        }
        ctx.judged("L0.mcp-result");
    }
    if ctx.runs("L0.mcp-no-prompt") && !exchange.server_requests.is_empty() {
        let methods: Vec<String> = exchange
            .server_requests
            .iter()
            .map(|request| request["method"].as_str().unwrap_or("?").to_string())
            .collect();
        ctx.fail_at(
            "L0.mcp-no-prompt",
            answer,
            format!(
                "the server sent {} during the call: an ATIP MCP server asks nothing mid-call (ATIP-0039 2.4)",
                methods.join(", ")
            ),
        );
    }
    if ctx.runs("L2.mcp-progress") && exchange.token().is_none() && !exchange.progress().is_empty()
    {
        ctx.fail_at(
            "L2.mcp-progress",
            answer,
            format!(
                "{} progress notifications without a progressToken (ATIP-0054 1.2)",
                exchange.progress().len()
            ),
        );
    }
}

/// What breaks the tool result of ATIP-0013 1 in `exchange`: a call of an umbrella tool answers a JSON-RPC result
/// (not an error) of `resultType` `"complete"` whose `structuredContent` is the envelope and whose `content` is one text
/// block holding the same JSON; no `nextCursor`; nothing but JSON-RPC messages on stdout. The JSON-RPC error of an unknown tool is
/// `L1.mcp-unknown-tool`'s; an unhandled crash's `-32603` leaves no envelope, which `L0.envelope` reports.
fn result_problems(exchange: &Exchange) -> Vec<String> {
    let mut out: Vec<String> = exchange
        .stray
        .iter()
        .take(1)
        .map(|line| format!("stdout carries a line that is no JSON-RPC message: {line:?}"))
        .collect();
    let umbrella = exchange.request["params"]["name"]
        .as_str()
        .and_then(atip::mcp::tool_effect)
        .is_some();
    if !umbrella || exchange.response.is_none() {
        return out;
    }
    if let Some(error) = exchange.rpc_error() {
        if error["code"] != -32603 {
            out.push(format!(
                "a call of an umbrella tool answered the JSON-RPC error {}: every outcome is a result (ATIP-0013 3)",
                error["code"]
            ));
        }
        return out;
    }
    let Some(result) = exchange.result() else {
        return out;
    };
    if result["resultType"] != "complete" {
        out.push(format!(
            "the result has resultType {}, not \"complete\" (ATIP-0013 1, ATIP-0039 2.4)",
            result
                .get("resultType")
                .map_or_else(|| "absent".to_string(), Value::to_string)
        ));
    }
    let envelope = &result["structuredContent"];
    if !envelope.is_object() {
        out.push("structuredContent is not the envelope object".to_string());
    }
    match result["content"].as_array().map(Vec::as_slice) {
        Some([block]) if block["type"] == "text" => {
            match block["text"].as_str().map(serde_json::from_str::<Value>) {
                Some(Ok(parsed)) => {
                    if let Some(at) = differences(&parsed, envelope).first() {
                        out.push(format!(
                            "the text block differs from structuredContent at {}",
                            show(&parsed, envelope, at)
                        ));
                    }
                }
                _ => out.push("the text block is not the envelope as JSON".to_string()),
            }
        }
        _ => out.push("content is not one text block".to_string()),
    }
    if result.get("nextCursor").is_some() {
        out.push(
            "a tools/call result carries nextCursor, which is tools/list's alone (ATIP-0013 2)"
                .to_string(),
        );
    }
    out
}

/// `L1.mcp-tools-list`: `tools/list` is the list of ATIP-0040 4: `read`, `write`, `destructive` in that order, those
/// with an operation in the catalog, each with its description (alone or with the line of every operation), its `inputSchema` whose `operation` is an `enum` of the
/// ids of its effect in the order of the catalog, the shared `outputSchema` and the annotations of ATIP-0040 Table T3b, nothing
/// else (no `title`, no `execution`, no `openWorldHint`); the result of `resultType` `"complete"`, with no
/// `nextCursor`, an integer `ttlMs` of at least 0 and `cacheScope` `"public"` or `"private"`. The catalog it compares
/// with is the one `catalog::discover` read through `schema`: the driver starts every server of a run with the fixture's
/// environment (the credential over stdio) and neither `tools/list` nor `schema` adds any, so both are answered to the
/// same caller.
fn tools_list(ctx: &mut Ctx<'_>) -> Res<()> {
    const ID: &str = "L1.mcp-tools-list";
    let state = state(ctx);
    let exchange = ctx.mcp().rpc(&Raw::method("tools/list"), state)?;
    let detail =
        |message: String| Detail::new("mcp-tools-list", message).with_mcp(exchange.rendering());
    let Some(result) = exchange.result() else {
        ctx.fail(
            ID,
            detail(format!(
                "tools/list answered no result: {}",
                exchange
                    .error
                    .clone()
                    .unwrap_or_else(|| exchange.rendering())
            )),
        );
        return Ok(());
    };
    let mut problems = Vec::new();
    let tools: &[Value] = result["tools"].as_array().map_or(&[], Vec::as_slice);
    let names: Vec<&str> = tools
        .iter()
        .map(|tool| tool["name"].as_str().unwrap_or("?"))
        .collect();
    let wanted = ctx.catalog.as_ref().map_or_default(atip::mcp::tools_list);
    if ctx.catalog.is_none() {
        problems.push(
            "tools/list cannot be compared with the catalog: `schema` served none".to_string(),
        );
    }
    let wanted_names: Vec<&str> = wanted
        .iter()
        .map(|tool| tool["name"].as_str().unwrap_or("?"))
        .collect();
    if names != wanted_names {
        problems.push(format!(
            "tools/list names {names:?}, not {wanted_names:?}: the tools of the effects the catalog has an operation of, in the order read, write, destructive"
        ));
    }
    for expected in wanted {
        let name = expected["name"].as_str().unwrap_or_default();
        let Some(tool) = tools.iter().find(|tool| tool["name"] == name) else {
            continue;
        };
        let described = atip::mcp::tool_effect(name).is_some_and(|effect| {
            ctx.catalog.as_ref().is_some_and(|catalog| {
                tool["description"].as_str().is_some_and(|given| {
                    let ids: Vec<&str> = tool["inputSchema"]["properties"]["operation"]["enum"]
                        .as_array()
                        .map_or(&[][..], Vec::as_slice)
                        .iter()
                        .filter_map(Value::as_str)
                        .collect();
                    atip::mcp::is_description(catalog, effect, &ids, given)
                })
            })
        });
        if !described {
            problems.push(format!(
                "{name}.description is not one ATIP-0040 4.1 gives: the text of the tool, alone or with the line of every operation of its enum ({})",
                show(&tool["description"], &expected["description"], "")
            ));
        }
        for member in ["inputSchema", "outputSchema", "annotations"] {
            let (given, wanted) = if member == "inputSchema" && ctx.completed_tree {
                (
                    Cow::Owned(by_collection(tool[member].clone())),
                    Cow::Owned(by_collection(expected[member].clone())),
                )
            } else {
                (
                    Cow::Borrowed(&tool[member]),
                    Cow::Borrowed(&expected[member]),
                )
            };
            if let Some(at) = differences(&given, &wanted).first() {
                problems.push(format!(
                    "{name}.{member} is not the one ATIP-0040 4.1 gives ({})",
                    show(&given, &wanted, at)
                ));
            }
        }
        if let Some(extra) = tool.as_object().and_then(|tool| {
            tool.keys()
                .find(|key| expected.get(key.as_str()).is_none())
                .cloned()
        }) {
            problems.push(format!(
                "{name} has the member {extra}, which ATIP-0040 4.1 does not give a tool"
            ));
        }
    }
    if result.get("nextCursor").is_some() {
        problems.push("tools/list carries nextCursor: the tools are one page".to_string());
    }
    if result["resultType"] != "complete" {
        problems.push(format!(
            "tools/list has resultType {}, not \"complete\"",
            result["resultType"]
        ));
    }
    if !result["ttlMs"].is_u64()
        || !["public", "private"].contains(&result["cacheScope"].as_str().unwrap_or_default())
    {
        problems.push(format!(
            "tools/list has ttlMs {} and cacheScope {}, not an integer of at least 0 and \"public\" or \"private\" (ATIP-0040 4.1)",
            result["ttlMs"], result["cacheScope"]
        ));
    }
    for problem in problems {
        ctx.fail(ID, detail(problem));
    }
    ctx.judged(ID);
    Ok(())
}

/// `inputSchema` with the `enum` of `operation` grouped by collection, the order within each group kept. A short tree and
/// its collection documents (ATIP-0022 3.1) give the order of the root operations and of each collection's, but not how
/// they interleave in the tool's declared order, so with such a tree that order across them is not judged.
fn by_collection(mut schema: Value) -> Value {
    fn collection(id: &Value) -> Option<&str> {
        id.as_str().and_then(|id| atip::id::split(id).0)
    }
    if let Some(ids) = schema
        .pointer_mut("/properties/operation/enum")
        .and_then(Value::as_array_mut)
    {
        ids.sort_by(|a, b| collection(a).cmp(&collection(b)));
    }
    schema
}

/// `L1.mcp-unknown-tool`: a `tools/call` of a name that is none of the three tools, an operation id among them, is the
/// JSON-RPC error `-32602` whose `data` is the failure envelope `OPERATION_NOT_FOUND`, refused, `expected` the three
/// names, and no result (ATIP-0040 1.2, ATIP-0013 Table T3).
fn unknown_tool(ctx: &mut Ctx<'_>) -> Res<()> {
    const ID: &str = "L1.mcp-unknown-tool";
    for name in ["nosuch_tool", "schema"] {
        let answer = send(ctx, &Raw::call(name, json!({"operation": "schema"})))?;
        for problem in unknown_tool_problems(&answer) {
            ctx.fail_at(ID, &answer, format!("tools/call {name}: {problem}"));
        }
    }
    ctx.judged(ID);
    Ok(())
}

fn unknown_tool_problems(answer: &Answer) -> Vec<String> {
    let Some(exchange) = answer.mcp() else {
        return Vec::new();
    };
    let Some(error) = exchange.rpc_error() else {
        return vec![match exchange.result() {
            Some(_) => "answered a tool result, not the JSON-RPC error -32602".to_string(),
            None => format!("answered nothing: {}", answer.outcome_words()),
        }];
    };
    let mut out = Vec::new();
    if error["code"] != atip::mcp::INVALID_PARAMS {
        out.push(format!(
            "the JSON-RPC error is {}, not -32602",
            error["code"]
        ));
    }
    let envelope = &error["data"];
    if !envelope.is_object() {
        out.push("the error carries no failure envelope as data".to_string());
        return out;
    }
    if envelope["error"]["code"] != "OPERATION_NOT_FOUND" || envelope["error"]["refused"] != true {
        out.push(format!(
            "the envelope's error is {}, not a refusal OPERATION_NOT_FOUND",
            envelope["error"]["code"]
        ));
    }
    if envelope["error"]["expected"] != json!(["read", "write", "destructive"]) {
        out.push(format!(
            "expected is {}, not the three tool names",
            envelope["error"]["expected"]
        ));
    }
    out
}

/// `L0.mcp-revision`: the server speaks MCP `2026-07-28` alone (ATIP-0012 2): a request of another revision is the
/// JSON-RPC error `-32022` with `data` `{supported: ["2026-07-28"], requested}`, and a request without the protocol
/// fields, an `initialize` handshake naming `2026-07-28` or one that names no client capabilities, is the JSON-RPC
/// error `-32602`; none of them answers a result. An `initialize` naming an older revision is not probed because a
/// deployment may translate older revisions in front of the server (ATIP-0012 1.1, 2.1).
fn revision(ctx: &mut Ctx<'_>) -> Res<()> {
    const ID: &str = "L0.mcp-revision";
    let state = state(ctx);
    let other = "2025-11-25";
    let mut problems = Vec::new();
    let older = ctx
        .mcp()
        .rpc(&Raw::method("tools/list").in_version(other), state)?;
    match (older.rpc_error(), older.result()) {
        (Some(error), None) if error["code"] == atip::mcp::UNSUPPORTED_PROTOCOL_VERSION => {
            let want = json!({"supported": [atip::mcp::REVISION], "requested": other});
            if error["data"] != want {
                problems.push((
                    older.rendering(),
                    format!("the -32022 error carries data {}, not {want}", error["data"]),
                ));
            }
        }
        _ => problems.push((
            older.rendering(),
            format!(
                "a request of revision {other} is not refused with the JSON-RPC error -32022 (ATIP-0012 2.2)"
            ),
        )),
    }
    let bare = [
        (
            "initialize",
            json!({"protocolVersion": atip::mcp::REVISION, "capabilities": {}, "clientInfo": {"name": "atip-check", "version": env!("CARGO_PKG_VERSION")}}),
        ),
        (
            "tools/list",
            json!({"_meta": {atip::mcp::VERSION_KEY: atip::mcp::REVISION}}),
        ),
    ];
    for (method, params) in bare {
        let exchange = ctx.mcp().rpc(&Raw::method(method).bare(params), state)?;
        let refused = exchange.result().is_none()
            && exchange
                .rpc_error()
                .is_some_and(|error| error["code"] == atip::mcp::INVALID_PARAMS);
        if !refused {
            problems.push((
                exchange.rendering(),
                format!(
                    "{method} without the protocol fields of MCP 2026-07-28 is not the JSON-RPC error -32602 (ATIP-0012 2.1)"
                ),
            ));
        }
    }
    for (rendering, problem) in problems {
        ctx.fail(ID, Detail::new("mcp-revision", problem).with_mcp(rendering));
    }
    ctx.judged(ID);
    Ok(())
}

/// `L0.mcp-discover`: `server/discover` answers a result of `resultType` `"complete"` naming `2026-07-28` alone in
/// `supportedVersions`, with `capabilities` and the caching hints (`cacheScope` `"public"` or `"private"`, an integer `ttlMs`)
/// (ATIP-0012 3.1). `L1.mcp-discover`: the `tools` capability, and the first line of its `instructions` points at `read`
/// with `{"operation":"schema"}` (ATIP-0040 3.1, ATIP-0012 3.1). What the discovery of an L2 server adds is
/// `L2.mcp-skills`' and `L2.mcp-tasks`'.
fn discover(ctx: &mut Ctx<'_>) -> Res<()> {
    const BASE: &str = "L0.mcp-discover";
    const TOOLS: &str = "L1.mcp-discover";
    let state = state(ctx);
    let exchange = ctx.mcp().rpc(&Raw::method("server/discover"), state)?;
    let mut base = Vec::new();
    let mut tools = Vec::new();
    match exchange.result() {
        None => base.push(format!(
            "server/discover answered no result: {}",
            exchange
                .error
                .clone()
                .unwrap_or_else(|| exchange.rendering())
        )),
        Some(result) => {
            if result["resultType"] != "complete" {
                base.push(format!(
                    "resultType is {}, not \"complete\"",
                    result["resultType"]
                ));
            }
            if result["supportedVersions"] != json!([atip::mcp::REVISION]) {
                base.push(format!(
                    "supportedVersions is {}, not [\"{}\"]",
                    result["supportedVersions"],
                    atip::mcp::REVISION
                ));
            }
            if !result["capabilities"].is_object() {
                base.push("the result has no capabilities".to_string());
            } else if !result["capabilities"]["tools"].is_object() {
                tools.push("capabilities declares no tools".to_string());
            }
            if !["public", "private"].contains(&result["cacheScope"].as_str().unwrap_or_default())
                || result["ttlMs"].as_u64().is_none()
            {
                base.push(format!(
                    "the caching hints are ttlMs {} and cacheScope {}, not an integer of at least 0 and \"public\" or \"private\"",
                    result["ttlMs"], result["cacheScope"]
                ));
            }
            match result["instructions"].as_str() {
                None => tools.push("the result has no instructions".to_string()),
                Some(text) => {
                    tools.extend(atip::mcp::instructions_problem(text));
                }
            }
        }
    }
    for (id, problems) in [(BASE, base), (TOOLS, tools)] {
        for problem in problems {
            ctx.fail(
                id,
                Detail::new("mcp-discover", format!("server/discover: {problem}"))
                    .with_mcp(exchange.rendering()),
            );
        }
        ctx.judged(id);
    }
    Ok(())
}

/// What keeps `answer` from the refusal `code` with one of `reasons` (none: no reason) at `field`.
fn refusal_problems(
    answer: &Answer,
    code: &str,
    reasons: &[&str],
    field: Option<&str>,
) -> Vec<String> {
    let mut out = Vec::new();
    if answer.code() != Some(code) || !answer.refused() {
        out.push(format!(
            "{} answered {}, not a refusal with {code}",
            answer.rendering(),
            answer.outcome_words()
        ));
        return out;
    }
    let reason_ok = match answer.reason() {
        Some(reason) => reasons.contains(&reason),
        None => reasons.is_empty(),
    };
    if !reason_ok {
        out.push(format!(
            "{} answered reason {}, not {}",
            answer.rendering(),
            answer.reason().unwrap_or("none"),
            reasons.join(" or ")
        ));
    }
    if field.is_some() && answer.field() != field {
        out.push(format!(
            "{} names field {:?}, not {:?}",
            answer.rendering(),
            answer.field(),
            field.unwrap_or_default()
        ));
    }
    out
}

/// `L1.mcp-resolution`: a `tools/call` is resolved in the order of ATIP-0039 1.1. A missing `operation` is
/// `MISSING_ARGUMENT` and one that is no string `INVALID_VALUE`, at `/operation`; every operation called through either
/// tool of another effect is refused with `WRONG_TOOL` at `/operation`, `meta.operation` the operation and the hint the
/// step of the operation alone, repeating none of the arguments (ATIP-0040 1.4); `arguments` that is present and no object
/// is `NOT_OBJECT` at `/arguments` without `received`, and an omitted one is `{}` (ATIP-0039 2.1); `arguments` longer than `input.maxBytes` is `INPUT_TOO_LARGE` at
/// `""`, also when it is no object (ATIP-0039 1.1 step 5). Two faults at once are answered for the earlier step. The unknown
/// operation and the collection are `L0.unknown-operation`'s and `L1.collections`'.
fn resolution(ctx: &mut Ctx<'_>) -> Res<()> {
    const ID: &str = "L1.mcp-resolution";
    let fail = |ctx: &mut Ctx<'_>, answer: &Answer, problems: Vec<String>| {
        for problem in problems {
            ctx.fail_at(ID, answer, problem);
        }
    };
    let missing = send(ctx, &Raw::call("read", json!({"arguments": {}})))?;
    let problems = refusal_problems(
        &missing,
        "INPUT_INVALID",
        &["MISSING_ARGUMENT"],
        Some("/operation"),
    );
    fail(ctx, &missing, problems);
    let number = send(ctx, &Raw::call("read", json!({"operation": 42})))?;
    let problems = refusal_problems(
        &number,
        "INPUT_INVALID",
        &["INVALID_VALUE"],
        Some("/operation"),
    );
    fail(ctx, &number, problems);
    let omitted = send(ctx, &Raw::call("read", json!({"operation": "schema"})))?;
    if !omitted.succeeded() {
        fail(
            ctx,
            &omitted,
            vec![format!(
                "schema with arguments omitted answered {}: an omitted arguments is the empty input document",
                omitted.outcome_words()
            )],
        );
    }
    for given in [json!([]), json!("x"), Value::Null] {
        let answer = send(
            ctx,
            &Raw::call("read", json!({"operation": "schema", "arguments": given})),
        )?;
        let mut problems = refusal_problems(
            &answer,
            "INPUT_INVALID",
            &["NOT_OBJECT"],
            Some("/arguments"),
        );
        let got = answer
            .envelope()
            .and_then(|envelope| envelope["error"].get("received"));
        if problems.is_empty() && got.is_some() {
            problems.push(format!(
                "NOT_OBJECT for arguments {given} carries received {}: the value given is not repeated (ATIP-0006 1.1)",
                got.map_or_else(|| "absent".to_string(), Value::to_string)
            ));
        }
        fail(ctx, &answer, problems);
    }
    let ids = ctx.operation_ids();
    for id in &ids {
        let effect = tool_of(ctx, id);
        let base = base_of(ctx, id);
        for tool in atip::mcp::TOOLS.map(atip::mcp::tool_name) {
            if tool == effect {
                continue;
            }
            let call = Raw::call(tool, json!({"operation": id, "arguments": base}));
            let answer = send(ctx, &call.must_refuse())?;
            let mut problems = refusal_problems(
                &answer,
                "INPUT_INVALID",
                &["WRONG_TOOL"],
                Some("/operation"),
            );
            if problems.is_empty() {
                problems.extend(wrong_tool_problems(&answer, id, &effect));
            }
            fail(ctx, &answer, problems);
        }
    }
    // The order: each pair answered for its earlier step.
    let other = ctx
        .asked_ids()
        .into_iter()
        .find(|id| tool_of(ctx, id) != "read")
        .unwrap_or_else(|| "schema".to_string());
    let through = if tool_of(ctx, &other) == "read" {
        "write"
    } else {
        "read"
    };
    // the unknown tool alone is `L1.mcp-unknown-tool`'s: the pair is judged only where the server answers it right
    let single = send(
        ctx,
        &Raw::call("nosuch_tool", json!({"operation": "schema"})),
    )?;
    let unknown = send(ctx, &Raw::call("nosuch_tool", json!({})))?;
    if unknown_tool_problems(&single).is_empty()
        && !unknown.mcp().is_some_and(|exchange| {
            exchange
                .rpc_error()
                .is_some_and(|error| error["code"] == atip::mcp::INVALID_PARAMS)
        })
    {
        fail(
            ctx,
            &unknown,
            vec![format!(
                "an unknown tool with no operation answered {}: the tool name is resolved first (-32602)",
                unknown.outcome_words()
            )],
        );
    }
    // the size before the input document is read: a long string is too large before it is no object
    let max = ctx
        .op("schema")
        .and_then(|op| op["input"]["maxBytes"].as_u64())
        .unwrap_or(4096);
    let long = "x".repeat(usize::try_from(max).unwrap_or(4096) + 1);
    for given in [json!(long), json!({ "atipCheck": long })] {
        let answer = send(
            ctx,
            &Raw::call("read", json!({"operation": "schema", "arguments": given})),
        )?;
        let problems = refusal_problems(&answer, "INPUT_TOO_LARGE", &["TOO_MANY_BYTES"], Some(""));
        fail(ctx, &answer, problems);
    }
    let pairs = [
        (
            Raw::call("read", json!({"operation": "nosuch_xyz", "arguments": []})),
            "OPERATION_NOT_FOUND",
            None,
            "an unknown operation with arguments that is no object",
        ),
        (
            Raw::call(through, json!({"operation": other, "arguments": []})),
            "INPUT_INVALID",
            Some("WRONG_TOOL"),
            "an operation through another tool with arguments that is no object",
        ),
        (
            Raw::call(
                through,
                json!({"operation": other, "arguments": {"bogusXyz": 1}}),
            ),
            "INPUT_INVALID",
            Some("WRONG_TOOL"),
            "an operation through another tool with an unknown argument",
        ),
    ];
    for (raw, code, reason, what) in pairs {
        let answer = send(ctx, &raw.must_refuse())?;
        if answer.code() != Some(code) || answer.reason() != reason {
            fail(
                ctx,
                &answer,
                vec![format!(
                    "{what} answered {}, not {code}{}: the earlier step of ATIP-0039 1.1 answers",
                    answer.outcome_words(),
                    reason.map_or_else(String::new, |reason| format!(" ({reason})"))
                )],
            );
        }
    }
    ctx.judged(ID);
    Ok(())
}

/// What keeps a `WRONG_TOOL` refusal of `id` (effect `effect`) from ATIP-0040 1.4: `meta.operation` the operation, the
/// hint the step of the operation alone (the arguments were not read, and none is repeated), its text naming the tool of
/// the effect.
fn wrong_tool_problems(answer: &Answer, id: &str, effect: &str) -> Vec<String> {
    let mut out = Vec::new();
    if answer.meta()["operation"] != id {
        out.push(format!(
            "WRONG_TOOL of {id} has meta.operation {}, not the operation",
            answer.meta()["operation"]
        ));
    }
    let hint = answer
        .envelope()
        .map_or(&Value::Null, |envelope| &envelope["error"]["hint"]);
    let arguments = hint.get("arguments").cloned().unwrap_or_else(|| json!({}));
    if hint["operation"] != id || arguments != json!({}) || hint.get("missing").is_some() {
        out.push(format!(
            "WRONG_TOOL of {id} hints {hint}, not the step of the operation alone: it repeats none of the arguments"
        ));
    } else if !hint["text"]
        .as_str()
        .is_some_and(|text| text.contains(effect))
    {
        out.push(format!(
            "WRONG_TOOL of {id}: the hint's text does not name the tool {effect}"
        ));
    }
    out
}

/// `L2.mcp-progress`: a call of a stream operation with a `progressToken` is preceded by one `notifications/progress`
/// per stream event, each with the caller's token, `progress` counting 1, 2, … and `message` the event's data as compact
/// JSON; without a token no progress notification comes, on any call of the run ([`judge`]) (ATIP-0054 1.2).
fn progress(ctx: &mut Ctx<'_>) -> Res<()> {
    const ID: &str = "L2.mcp-progress";
    let streams: Vec<String> = ctx
        .operation_ids()
        .into_iter()
        .filter(|id| {
            ctx.op(id).is_some_and(|op| {
                op["outputs"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .any(|output| output["kind"] == "stream")
            }) && !ctx.fixture.is_not_run(id)
        })
        .collect();
    let covered = ctx.covered();
    let mut ran = false;
    for id in streams {
        let Some((_, base)) = covered.iter().find(|(covered, _)| *covered == id).cloned() else {
            continue;
        };
        let tool = tool_of(ctx, &id);
        let raw = Raw::call(&tool, json!({"operation": id, "arguments": base}))
            .with_token(json!(PROGRESS_TOKEN));
        let answer = send(ctx, &raw)?;
        ran = true;
        if !ctx.listed_ok(ID, &answer) {
            continue;
        }
        let Some(exchange) = answer.mcp() else {
            continue;
        };
        let mut problems = Vec::new();
        for (at, note) in exchange.progress().into_iter().enumerate() {
            let params = &note["params"];
            if params["progressToken"] != PROGRESS_TOKEN {
                problems.push(format!(
                    "notification {at} carries the token {}, not the caller's",
                    params["progressToken"]
                ));
            }
            if params["progress"] != json!(at + 1) {
                problems.push(format!(
                    "notification {at} has progress {}, not the event count {}",
                    params["progress"],
                    at + 1
                ));
            }
            let message = params["message"].as_str();
            if !message.is_some_and(|text| {
                serde_json::from_str::<Value>(text).is_ok() && super::documents::is_compact(text)
            }) {
                problems.push(format!(
                    "notification {at}: message {} is not the event's data as compact JSON",
                    params["message"]
                ));
            }
        }
        for problem in problems {
            ctx.fail_at(ID, &answer, problem);
        }
    }
    if !ran {
        ctx.set(ID, CheckResult::Unsupported);
    } else {
        ctx.judged(ID);
    }
    Ok(())
}

/// Fails `id` with `problem` about `exchange`.
fn fail_rpc(ctx: &mut Ctx<'_>, id: &'static str, exchange: &Exchange, problem: String) {
    ctx.fail(
        id,
        Detail::new("mcp-extension", problem).with_mcp(exchange.rendering()),
    );
}

/// What keeps `exchange` from the JSON-RPC error `code`.
fn rpc_error_problem(exchange: &Exchange, code: i64, what: &str) -> Option<String> {
    let got = exchange
        .rpc_error()
        .and_then(|error| error["code"].as_i64());
    (got != Some(code)).then(|| {
        format!(
            "{what} answered {}, not the JSON-RPC error {code}",
            got.map_or_else(|| "a result".to_string(), |got| format!("the error {got}"))
        )
    })
}

/// What keeps `task` from a task object of ATIP-0055 2.2 in `status`.
fn task_problems(task: &Value, status: &str, what: &str) -> Vec<String> {
    let mut out = Vec::new();
    if task["status"] != status {
        out.push(format!(
            "{what}: status is {}, not \"{status}\"",
            task["status"]
        ));
    }
    if !task["taskId"].is_string()
        || !task["createdAt"].is_string()
        || !task["lastUpdatedAt"].is_string()
        || !(task["ttlMs"].is_u64() || task["ttlMs"].is_null())
        || task.get("ttlMs").is_none()
    {
        out.push(format!(
            "{what}: the task object lacks taskId, createdAt, lastUpdatedAt or ttlMs (an integer or null)"
        ));
    }
    out
}

/// What keeps `exchange`, a `subscriptions/listen` that names a task id, from the answer of ATIP-0055 2.4: the
/// first message is `notifications/subscriptions/acknowledged` with the request's id in
/// `io.modelcontextprotocol/subscriptionId` and no task id listed, and the response is the graceful closure
/// `{resultType: "complete", _meta: {io.modelcontextprotocol/subscriptionId: <id>}}`.
fn subscription_problems(exchange: &Exchange) -> Vec<String> {
    let id = &exchange.request["id"];
    let mut out = Vec::new();
    let acknowledged = atip::mcp::subscription_acknowledged(id);
    match exchange.notifications.first() {
        Some(first) if *first == acknowledged => {}
        Some(first) => out.push(format!(
            "subscriptions/listen: the first message is {first}, not the acknowledgement {acknowledged}"
        )),
        None => out.push(format!(
            "subscriptions/listen: no acknowledgement {acknowledged} came before the response"
        )),
    }
    // a server that sends no task notification sends nothing between the acknowledgement and the closure (ATIP-0055 2.4)
    if let Some(extra) = exchange.notifications.get(1) {
        out.push(format!(
            "subscriptions/listen: {extra} follows the acknowledgement; only the closure does"
        ));
    }
    match exchange.result() {
        Some(result) if *result == atip::mcp::subscription_closed(id) => {}
        Some(result) => out.push(format!(
            "subscriptions/listen answered {result}, not the graceful closure {}",
            atip::mcp::subscription_closed(id)
        )),
        None => out.push(format!(
            "subscriptions/listen answered {}, not the graceful closure",
            exchange.rpc_error().map_or_else(
                || "no response".to_string(),
                |error| format!("the error {}", error["code"])
            )
        )),
    }
    out
}

/// The params of a task method for `task_id`, from a client that declares the Tasks extension.
fn task_method(method: &str, task_id: &str) -> Raw {
    Raw::method(method)
        .with_params(json!({"taskId": task_id}))
        .with_tasks()
}

/// `L2.mcp-tasks`: for an `async` operation, `server/discover` declares the Tasks extension; a client that declares it
/// gets a `CreateTaskResult` (`resultType` `"task"`, `status` `"working"`) for accepted work and an ordinary failure
/// result for a refusal before it; `tasks/get` drives the task to `"completed"` with the monitor's result (`isError`
/// false for done work, true for failed work) or leaves it `"working"`, and `tasks/cancel` acknowledges; an unknown
/// `taskId` is `-32602`, and a task method from a client that does not declare the extension `-32021` (ATIP-0055 2).
/// The answers to a client that does not declare it are `L2.work`'s (ATIP-0055 1.1). One work id is under one monitor
/// ([`unique_work`]).
fn tasks(ctx: &mut Ctx<'_>) -> Res<()> {
    const ID: &str = "L2.mcp-tasks";
    let ops: Vec<String> = ctx
        .operation_ids()
        .into_iter()
        .filter(|id| {
            ctx.op(id)
                .is_some_and(|op| op["async"]["monitor"].is_string())
        })
        .collect();
    if ops.is_empty() {
        ctx.set(ID, CheckResult::Unsupported);
        return Ok(());
    }
    let state = state(ctx);
    let discover = ctx.mcp().rpc(&Raw::method("server/discover"), state)?;
    let declared = discover
        .result()
        .is_some_and(|result| result["capabilities"]["extensions"][atip::mcp::TASKS].is_object());
    if !declared {
        fail_rpc(
            ctx,
            ID,
            &discover,
            format!(
                "server/discover does not declare {} under capabilities.extensions, though an operation accepts work",
                atip::mcp::TASKS
            ),
        );
    }
    let undeclared = ctx.mcp().rpc(
        &Raw::method("tasks/get").with_params(json!({"taskId": "nosuch-xyz"})),
        state,
    )?;
    let required = undeclared.rpc_error().is_some_and(|error| {
        error["data"]["requiredCapabilities"]["extensions"][atip::mcp::TASKS].is_object()
    });
    if let Some(problem) = rpc_error_problem(
        &undeclared,
        atip::mcp::MISSING_REQUIRED_CLIENT_CAPABILITY,
        "tasks/get from a client that does not declare the Tasks extension",
    )
    .or_else(|| {
        (!required).then(|| {
            "the -32021 error does not name the Tasks extension in data.requiredCapabilities"
                .to_string()
        })
    }) {
        fail_rpc(ctx, ID, &undeclared, problem);
    }
    let unknown = ctx
        .mcp()
        .rpc(&task_method("tasks/get", "nosuch-xyz"), state)?;
    if let Some(problem) = rpc_error_problem(
        &unknown,
        atip::mcp::INVALID_PARAMS,
        "tasks/get of an unknown taskId",
    ) {
        fail_rpc(ctx, ID, &unknown, problem);
    }
    let listened = ctx.mcp().rpc(
        &Raw::method("subscriptions/listen")
            .with_params(json!({"notifications": {"taskIds": ["nosuch-xyz"]}}))
            .with_tasks(),
        state,
    )?;
    for problem in subscription_problems(&listened) {
        fail_rpc(ctx, ID, &listened, problem);
    }
    // the task ids accepted here, each with its operation
    let mut created_tasks = Vec::new();
    for op in ops {
        let Some(asynchronous) = ctx.fixture.entries(&op).asynchronous.clone() else {
            ctx.unprovided(
                ID,
                Detail::new(
                    "missing-fixture-entry",
                    format!("{op} accepts work and the fixture lists no async entry of it"),
                ),
            );
            continue;
        };
        let tool = tool_of(ctx, &op);
        let mut refused_arguments = asynchronous.start.arguments.clone();
        refused_arguments.insert("bogusXyz".to_string(), json!(1));
        let call = Raw::call(
            &tool,
            json!({"operation": op, "arguments": refused_arguments}),
        );
        let refused = ctx
            .mcp()
            .rpc(&call.with_tasks().must_refuse(), State::Fresh)?;
        // whether the failure result says isError is `L0.outcome`'s; here only that no task was made
        let plain = refused
            .result()
            .is_some_and(|result| result["resultType"] == "complete");
        if !plain {
            fail_rpc(
                ctx,
                ID,
                &refused,
                format!(
                    "{op} refused before it started work, to a client that declares the Tasks extension, with no ordinary result of resultType complete"
                ),
            );
        }
        for outcome in ["done", "failed", "timeout"] {
            if !asynchronous.outcomes.iter().any(|listed| listed == outcome) {
                continue;
            }
            let start = Raw::call(
                &tool,
                json!({"operation": op, "arguments": asynchronous.start.arguments}),
            )
            .with_tasks()
            .with_env(&asynchronous.worker, outcome);
            let (sequence, started) = ctx.mcp().rpc_kept(&start)?;
            let created = started.result().cloned().unwrap_or_default();
            let mut problems = Vec::new();
            if created["resultType"] != "task" {
                problems.push(format!(
                    "{op} accepted work for a client that declares the Tasks extension with resultType {}, not \"task\"",
                    created["resultType"]
                ));
            }
            problems.extend(task_problems(&created, "working", "the CreateTaskResult"));
            for problem in problems {
                fail_rpc(ctx, ID, &started, problem);
            }
            let Some(task_id) = created["taskId"].as_str().map(str::to_string) else {
                continue;
            };
            created_tasks.push((task_id.clone(), op.clone()));
            let got = ctx
                .mcp()
                .rpc_in(sequence, &task_method("tasks/get", &task_id));
            let task = got.result().cloned().unwrap_or_default();
            let what = format!("tasks/get of {outcome} work");
            let mut problems = Vec::new();
            if task["resultType"] != "complete" {
                problems.push(format!(
                    "{what}: resultType is {}, not \"complete\"",
                    task["resultType"]
                ));
            }
            match outcome {
                "timeout" => {
                    problems.extend(task_problems(&task, "working", &what));
                    if task.get("result").is_some() || task.get("error").is_some() {
                        problems.push(format!("{what}: a working task carries result or error"));
                    }
                }
                _ => {
                    problems.extend(task_problems(&task, "completed", &what));
                    let result = &task["result"];
                    let failed = outcome == "failed";
                    let envelope = &result["structuredContent"];
                    if result["isError"] != failed
                        || envelope["ok"] != !failed
                        || envelope["meta"]["work"]["state"] != outcome
                    {
                        problems.push(format!(
                            "{what}: result is not the monitor's {} result (isError {failed}, meta.work.state {outcome})",
                            if failed { "failure" } else { "success" }
                        ));
                    }
                }
            }
            for problem in problems {
                fail_rpc(ctx, ID, &got, problem);
            }
            if outcome != "timeout" {
                continue;
            }
            let cancel = ctx
                .mcp()
                .rpc_in(sequence, &task_method("tasks/cancel", &task_id));
            if cancel
                .result()
                .is_none_or(|result| result["resultType"] != "complete")
            {
                fail_rpc(
                    ctx,
                    ID,
                    &cancel,
                    "tasks/cancel of a working task answered no acknowledgement of resultType \"complete\"".to_string(),
                );
                continue;
            }
            let after = ctx
                .mcp()
                .rpc_in(sequence, &task_method("tasks/get", &task_id));
            let task = after.result().cloned().unwrap_or_default();
            match task["status"].as_str() {
                Some("cancelled") => {
                    if task.get("result").is_some() || task.get("error").is_some() {
                        fail_rpc(
                            ctx,
                            ID,
                            &after,
                            "a cancelled task carries result or error".to_string(),
                        );
                    }
                }
                Some("working") => ctx.note(
                    ID,
                    format!("{op}: the tool does not cancel working work, so the cancelled task was not seen"),
                ),
                _ => fail_rpc(
                    ctx,
                    ID,
                    &after,
                    format!(
                        "tasks/get after tasks/cancel answered status {}, not \"cancelled\" or \"working\"",
                        task["status"]
                    ),
                ),
            }
        }
    }
    unique_work(ctx, &created_tasks);
    ctx.judged(ID);
    Ok(())
}

/// The monitor that follows the work `operation` accepts.
fn monitor_of<'c>(ctx: &'c Ctx<'_>, operation: &str) -> Option<&'c str> {
    ctx.op(operation)?["async"]["monitor"].as_str()
}

/// `L2.mcp-tasks`: a `taskId` names no operation, so one work id that two monitors report, in any answer of the run or
/// task of it, is a task the server cannot find (ATIP-0055 2.2). `tasks` holds the task ids and their operations.
fn unique_work(ctx: &mut Ctx<'_>, tasks: &[(String, String)]) {
    let shared: Vec<Detail> = {
        let ids = ctx.operation_ids();
        let monitors: BTreeSet<&str> = ids.iter().filter_map(|id| monitor_of(ctx, id)).collect();
        if monitors.len() < 2 {
            return;
        }
        // the work an answer of a monitor, or of an operation that accepts work, reports
        let reported = ctx.answers.iter().filter_map(|answer| {
            let operation = answer.operation.as_deref()?;
            let monitor =
                monitor_of(ctx, operation).or_else(|| monitors.get(operation).copied())?;
            Some((answer.meta()["work"]["id"].as_str()?, monitor))
        });
        let created = tasks
            .iter()
            .filter_map(|(id, operation)| Some((id.as_str(), monitor_of(ctx, operation)?)));
        let mut seen = BTreeMap::new();
        let mut shared = BTreeMap::new();
        for (id, monitor) in reported.chain(created) {
            let first = *seen.entry(id).or_insert(monitor);
            if first != monitor {
                shared.entry(id).or_insert((first, monitor));
            }
        }
        shared
            .into_iter()
            .map(|(id, (first, second))| {
                Detail::new(
                    "mcp-extension",
                    format!("the work id {id} is reported under the monitors {first} and {second}: a taskId names no operation, so work ids are unique across monitors (ATIP-0055 2.2)"),
                )
            })
            .collect()
    };
    for detail in shared {
        ctx.fail("L2.mcp-tasks", detail);
    }
}

/// The lower-case hexadecimal SHA-256 of `text`.
fn sha256_hex(text: &str) -> String {
    use sha2::{Digest, Sha256};
    Sha256::digest(text.as_bytes())
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

/// What keeps `file` from the `SKILL.md` of the guide `id`: its frontmatter `name` and `description` alone, then a blank
/// line and the guide's text (ATIP-0053 1.1 item 2). A description may be written as a YAML double-quoted scalar.
fn skill_file_problems(file: &str, id: &str, description: &str, text: &str) -> Vec<String> {
    let Some((head, body)) = file
        .strip_prefix("---\n")
        .and_then(|rest| rest.split_once("\n---\n\n"))
    else {
        return vec![format!(
            "skill://{id}/SKILL.md does not open with a --- frontmatter and a blank line after it"
        )];
    };
    let mut out = Vec::new();
    let lines: Vec<&str> = head.lines().collect();
    let scalar =
        |value: &str| serde_json::from_str::<String>(value).unwrap_or_else(|_| value.to_string());
    let name = lines.iter().find_map(|line| line.strip_prefix("name: "));
    let said = lines
        .iter()
        .find_map(|line| line.strip_prefix("description: "));
    if lines.len() != 2
        || name.map(scalar).as_deref() != Some(id)
        || said.map(scalar).as_deref() != Some(description)
    {
        out.push(format!(
            "skill://{id}/SKILL.md has the frontmatter {head:?}, not name {id:?} and the description of skills.list alone"
        ));
    }
    if body != text {
        out.push(format!(
            "the body of skill://{id}/SKILL.md is not the text skills.get answers"
        ));
    }
    out
}

/// `L2.mcp-skills`: the guides of `skills.list` and `skills.get` through `read` are served by the Skills extension and
/// `resources` (ATIP-0053 1, 2.1): `server/discover` declares both and the first line of its `instructions` names
/// `skills.list` and `skills.get` (ATIP-0040 3.1); `skills/list` holds one entry per guide in order, its
/// frontmatter and a static manifest whose `digest` and `size` are those of the file `resources/read` serves, the
/// `SKILL.md` of the guide's text; `skills/get` answers the same entry; `resources/list` lists each file and
/// `resources/templates/list` none; an unknown skill or resource is `-32602`.
fn skills(ctx: &mut Ctx<'_>) -> Res<()> {
    const ID: &str = "L2.mcp-skills";
    if ctx.op("skills.list").is_none() {
        ctx.set(ID, CheckResult::Unsupported);
        return Ok(());
    }
    let state = state(ctx);
    let discover = ctx.mcp().rpc(&Raw::method("server/discover"), state)?;
    let capabilities = discover
        .result()
        .map_or_default(|result| result["capabilities"].clone());
    if !capabilities["resources"].is_object()
        || !capabilities["extensions"][atip::mcp::SKILLS].is_object()
    {
        fail_rpc(
            ctx,
            ID,
            &discover,
            format!(
                "server/discover does not declare resources and {} under capabilities.extensions",
                atip::mcp::SKILLS
            ),
        );
    }
    if let Some(problem) = discover
        .result()
        .and_then(|result| result["instructions"].as_str())
        .and_then(atip::mcp::instructions_guides_problem)
    {
        fail_rpc(ctx, ID, &discover, format!("server/discover: {problem}"));
    }
    let listed = send(
        ctx,
        &Raw::call(
            "read",
            json!({"operation": "skills.list", "arguments": {"all": true}}),
        ),
    )?;
    let guides: Vec<(String, String)> = listed
        .data()
        .and_then(|data| data["items"].as_array())
        .into_iter()
        .flatten()
        .filter_map(|guide| {
            Some((
                guide["id"].as_str()?.to_string(),
                guide["description"].as_str()?.to_string(),
            ))
        })
        .collect();
    let list = ctx.mcp().rpc(&Raw::method("skills/list"), state)?;
    let result = list.result().cloned().unwrap_or_default();
    let mut problems = Vec::new();
    if result["resultType"] != "complete"
        || !result["ttlMs"].is_u64()
        || !result["cacheScope"].is_string()
        || result.get("nextCursor").is_some()
    {
        problems.push(
            "skills/list is not one page of resultType \"complete\" with ttlMs and cacheScope"
                .to_string(),
        );
    }
    let entries: Vec<Value> = result["skills"].as_array().cloned().unwrap_or_default();
    let names: Vec<&str> = entries
        .iter()
        .filter_map(|entry| entry["frontmatter"]["name"].as_str())
        .collect();
    let ids: Vec<&str> = guides.iter().map(|(id, _)| id.as_str()).collect();
    if names != ids {
        problems.push(format!(
            "skills/list names {names:?}, not the guides skills.list lists, {ids:?}"
        ));
    }
    for problem in problems {
        fail_rpc(ctx, ID, &list, problem);
    }
    for ((id, description), entry) in guides.iter().zip(&entries) {
        let got = send(
            ctx,
            &Raw::call(
                "read",
                json!({"operation": "skills.get", "arguments": {"id": id}}),
            ),
        )?;
        let text = got
            .data()
            .and_then(|data| data["text"].as_str())
            .unwrap_or_default()
            .to_string();
        let mut problems = Vec::new();
        if entry["uri"] != format!("skill://{id}")
            || entry["frontmatter"] != json!({"name": id, "description": description})
        {
            problems.push(format!(
                "the skill {id} has the uri {} and the frontmatter {}, not skill://{id} and the guide's name and description",
                entry["uri"], entry["frontmatter"]
            ));
        }
        let primary = format!("skill://{id}/SKILL.md");
        let manifest = entry["resources"]
            .as_array()
            .and_then(|files| files.iter().find(|file| file["uri"] == primary.as_str()))
            .cloned();
        let read = ctx.mcp().rpc(
            &Raw::method("resources/read").with_params(json!({"uri": primary})),
            state,
        )?;
        let content = read
            .result()
            .map_or_default(|result| result["contents"][0].clone());
        match (manifest, content["text"].as_str()) {
            (None, _) => problems.push(format!(
                "the manifest of the skill {id} does not list {primary}"
            )),
            (_, None) => problems.push(format!("resources/read of {primary} answered no text")),
            (Some(manifest), Some(file)) => {
                let digest = format!("sha256:{}", sha256_hex(file));
                if manifest["digest"] != digest.as_str() || manifest["size"] != json!(file.len()) {
                    problems.push(format!(
                        "the manifest of {primary} says digest {} and size {}, not the served file's {digest} and {}",
                        manifest["digest"],
                        manifest["size"],
                        file.len()
                    ));
                }
                if content["mimeType"] != "text/markdown" {
                    problems.push(format!(
                        "{primary} is served as {}, not text/markdown",
                        content["mimeType"]
                    ));
                }
                problems.extend(skill_file_problems(file, id, description, &text));
            }
        }
        let one = ctx.mcp().rpc(
            &Raw::method("skills/get").with_params(json!({"uri": format!("skill://{id}")})),
            state,
        )?;
        let same = one.result().is_some_and(|got| {
            got["uri"] == entry["uri"]
                && got["frontmatter"] == entry["frontmatter"]
                && got["resources"] == entry["resources"]
        });
        if !same {
            problems.push(format!(
                "skills/get of skill://{id} is not the entry skills/list holds"
            ));
        }
        for problem in problems {
            fail_rpc(ctx, ID, &read, problem);
        }
    }
    let resources = ctx.mcp().rpc(&Raw::method("resources/list"), state)?;
    let files: Vec<Value> = resources
        .result()
        .and_then(|result| result["resources"].as_array().cloned())
        .unwrap_or_default();
    for (id, description) in &guides {
        let primary = json!({"uri": format!("skill://{id}/SKILL.md"), "name": id, "description": description, "mimeType": "text/markdown"});
        if !files.contains(&primary) {
            fail_rpc(
                ctx,
                ID,
                &resources,
                format!("resources/list does not list {primary}"),
            );
        }
    }
    if files.iter().any(|file| {
        !file["uri"]
            .as_str()
            .is_some_and(|uri| uri.starts_with("skill://"))
    }) {
        fail_rpc(
            ctx,
            ID,
            &resources,
            "resources/list lists a resource that is no file of a guide".to_string(),
        );
    }
    let templates = ctx
        .mcp()
        .rpc(&Raw::method("resources/templates/list"), state)?;
    if templates
        .result()
        .is_none_or(|result| result["resourceTemplates"] != json!([]))
    {
        fail_rpc(
            ctx,
            ID,
            &templates,
            "resources/templates/list answered no empty resourceTemplates".to_string(),
        );
    }
    for (method, params) in [
        ("skills/get", json!({"uri": "skill://nosuch-xyz"})),
        (
            "resources/read",
            json!({"uri": "skill://nosuch-xyz/SKILL.md"}),
        ),
    ] {
        let unknown = ctx
            .mcp()
            .rpc(&Raw::method(method).with_params(params), state)?;
        if let Some(problem) = rpc_error_problem(
            &unknown,
            atip::mcp::INVALID_PARAMS,
            &format!("{method} of an unknown uri"),
        ) {
            fail_rpc(ctx, ID, &unknown, problem);
        }
    }
    ctx.judged(ID);
    Ok(())
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use serde_json::{Value, json};

    use super::{result_problems, subscription_problems};
    use crate::driver::mcp::Exchange;

    fn exchange(mut result: Value) -> Exchange {
        if result.get("resultType").is_none() {
            result["resultType"] = json!("complete");
        }
        Exchange {
            request: json!({"jsonrpc": "2.0", "id": 1, "method": "tools/call", "params": {"name": "read", "arguments": {"operation": "status"}}}),
            response: Some(json!({"jsonrpc": "2.0", "id": 1, "result": result})),
            notifications: Vec::new(),
            server_requests: Vec::new(),
            stray: Vec::new(),
            error: None,
            timed_out: false,
            rendered: true,
            elapsed: Duration::ZERO,
        }
    }

    #[test]
    fn the_text_block_mirrors_structured_content() {
        let envelope = json!({"ok": true, "data": {"n": 1}});
        let good = exchange(
            json!({"structuredContent": envelope, "content": [{"type": "text", "text": "{\"ok\":true,\"data\":{\"n\":1}}"}]}),
        );
        assert!(result_problems(&good).is_empty());
        let other = exchange(
            json!({"structuredContent": envelope, "content": [{"type": "text", "text": "{\"ok\":true,\"data\":{\"n\":2}}"}]}),
        );
        assert_eq!(result_problems(&other).len(), 1);
        let two = exchange(json!({"structuredContent": envelope, "content": []}));
        assert_eq!(result_problems(&two), ["content is not one text block"]);
        let input_required = exchange(
            json!({"resultType": "input_required", "structuredContent": envelope, "content": [{"type": "text", "text": "{\"ok\":true,\"data\":{\"n\":1}}"}]}),
        );
        assert_eq!(result_problems(&input_required).len(), 1);
    }

    #[test]
    fn a_listen_is_acknowledged_first_and_closed_with_the_completion_result() {
        let mut listen = exchange(json!({}));
        listen.request = json!({"jsonrpc": "2.0", "id": 7, "method": "subscriptions/listen", "params": {"notifications": {"taskIds": ["t"]}}});
        listen.notifications = vec![atip::mcp::subscription_acknowledged(&json!(7))];
        listen.response = Some(
            json!({"jsonrpc": "2.0", "id": 7, "result": atip::mcp::subscription_closed(&json!(7))}),
        );
        assert!(subscription_problems(&listen).is_empty());
        listen
            .notifications
            .push(json!({"jsonrpc": "2.0", "method": "notifications/tasks/status", "params": {}}));
        assert_eq!(subscription_problems(&listen).len(), 1);
        listen.notifications.truncate(1);
        listen.response = Some(
            json!({"jsonrpc": "2.0", "id": 7, "result": {"resultType": "complete", "taskIds": []}}),
        );
        assert_eq!(subscription_problems(&listen).len(), 1);
        listen.notifications.clear();
        assert_eq!(subscription_problems(&listen).len(), 2);
    }
}
