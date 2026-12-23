//! The MCP driver (ATIP-0039, ATIP-0040, ATIP-0012 2.4 and 3.1, ATIP-0013 3, ATIP-0022 1.1, ATIP-0025 2.1, ATIP-0046 1, ATIP-0053 to ATIP-0055; approaches/checker.md 3.5): the tool runs as an MCP server over stdio, started by
//! the fixture's `serve.mcp` entry in a copy of the fixture state, one server per sequence, or one that the requests which
//! change nothing share (`pool`), and stopped with its process group. The driver speaks MCP `2026-07-28` alone (ATIP-0012 1.1): there is no handshake, every
//! request carries the protocol version, the client's capabilities and its info in `_meta`, and a server is ready once
//! it answers `server/discover`.
//!
//! A request becomes a `tools/call` of the umbrella tool of its operation's effect with `{operation, arguments}` (ATIP-0040 Table T9); the answer is the envelope in `structuredContent` (or in the `data` of a JSON-RPC error), with the JSON-RPC
//! response, the notifications and any request the server sent while the call was open. A server-to-client request is
//! answered with a JSON-RPC error at once, so that a server waiting for it cannot hold the call. The checks of the MCP
//! binding alone send what the rendering never makes (another tool, a missing operation, `arguments` that is no object,
//! a `progressToken`, `tools/list`, `server/discover`, a request of another revision or without the protocol fields)
//! through [`McpDriver::send_raw`] and [`McpDriver::rpc`].

use std::collections::BTreeMap;
use std::io::{BufRead, BufReader, Read, Write};
use std::path::Path;
use std::process::{Child, ChildStdin, Stdio};
use std::rc::Rc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Condvar, Mutex, PoisonError};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use serde_json::{Map, Value, json};

use super::pool::{Host, Left, Lent, Pool, Secrets, note_evidence, tail};
use super::{Answer, Driver, Request, State, Transport};
use crate::exec::{Call, RunError, Runner, Setting};
use crate::fixture::{Fixture, McpServe};
use crate::platform;
use crate::progress;
use crate::report::Servers;
use crate::snapshot::changed;

/// The progress token the checker gives a call that asks for progress notifications.
pub const PROGRESS_TOKEN: &str = "atip-check-progress";

/// One JSON-RPC request and what came back while it was open.
#[derive(Debug, Clone)]
pub struct Exchange {
    /// The request as it was sent.
    pub request: Value,
    /// The response, when one arrived.
    pub response: Option<Value>,
    /// The notifications the server sent while the request was open.
    pub notifications: Vec<Value>,
    /// The requests the server sent while the request was open (an elicitation, a sampling request, ATIP-0039 2.4).
    pub server_requests: Vec<Value>,
    /// Lines of stdout that are no JSON-RPC message.
    pub stray: Vec<String>,
    /// Why no response arrived.
    pub error: Option<String>,
    /// Whether the time limit ended the waiting.
    pub timed_out: bool,
    /// Whether the request is the rendering of a request by ATIP-0040 Table T9 (`false` for the raw calls of the MCP checks).
    pub rendered: bool,
    pub elapsed: Duration,
}

impl Exchange {
    /// `method name {arguments} -> result|error`, for a finding.
    pub fn rendering(&self) -> String {
        let params = &self.request["params"];
        let mut out = self.request["method"]
            .as_str()
            .unwrap_or_default()
            .to_string();
        if let Some(name) = params["name"].as_str() {
            out.push(' ');
            out.push_str(name);
        }
        if let Some(arguments) = params.get("arguments") {
            out.push(' ');
            out.push_str(&arguments.to_string());
        }
        let outcome = match &self.response {
            None => "no response".to_string(),
            Some(response) => match response.get("error") {
                Some(error) => format!("error {}", error["code"]),
                None if response["result"]["isError"] == true => "isError".to_string(),
                None => "result".to_string(),
            },
        };
        format!("{out} -> {outcome}")
    }

    /// The `result` of the response.
    pub fn result(&self) -> Option<&Value> {
        self.response
            .as_ref()
            .and_then(|response| response.get("result"))
    }

    /// The `error` of the response.
    pub fn rpc_error(&self) -> Option<&Value> {
        self.response
            .as_ref()
            .and_then(|response| response.get("error"))
    }

    /// The text of the response's one text block: the envelope as compact JSON (ATIP-0013 1).
    pub fn text_block(&self) -> Option<&str> {
        match self.result()?.get("content")?.as_array()?.as_slice() {
            [block] if block["type"] == "text" => block["text"].as_str(),
            _ => None,
        }
    }

    /// The `notifications/progress` among the notifications.
    pub fn progress(&self) -> Vec<&Value> {
        self.notifications
            .iter()
            .filter(|note| note["method"] == "notifications/progress")
            .collect()
    }

    /// The `progressToken` the request gave.
    pub fn token(&self) -> Option<&Value> {
        self.request["params"]["_meta"].get("progressToken")
    }
}

/// The envelope of a `tools/call` response: `structuredContent`, or the `data` of a JSON-RPC error.
pub fn documents(exchange: &Exchange) -> Vec<Value> {
    let Some(response) = &exchange.response else {
        return Vec::new();
    };
    let envelope = match response.get("error") {
        Some(error) => &error["data"],
        None => &response["result"]["structuredContent"],
    };
    if envelope.is_object() {
        vec![envelope.clone()]
    } else {
        Vec::new()
    }
}

/// A `tools/call` the rendering of ATIP-0040 Table T9 never makes, or another method, for the checks of the MCP binding alone.
#[derive(Debug, Clone, PartialEq)]
pub struct Raw {
    pub method: String,
    pub params: Map<String, Value>,
    /// The operation the call stands for, for its findings.
    pub operation: Option<String>,
    /// The params are sent as they are, without the protocol fields the driver adds to every other request.
    pub bare: bool,
    /// Variables the server of a fresh copy is started with besides the fixture's (the worker of an `async` entry).
    pub env: Vec<(String, String)>,
    /// Every binding must refuse the call before an effect: it may go to a server that answers other requests.
    pub must_refuse: bool,
}

impl Raw {
    /// A `tools/call` of `tool` with the tool arguments `arguments`.
    pub fn call(tool: &str, arguments: Value) -> Raw {
        let operation = arguments["operation"].as_str().map(str::to_string);
        let mut params = Map::new();
        params.insert("name".to_string(), json!(tool));
        params.insert("arguments".to_string(), arguments);
        Raw {
            method: "tools/call".to_string(),
            params,
            operation,
            bare: false,
            env: Vec::new(),
            must_refuse: false,
        }
    }

    /// A request of `method` with no params.
    pub fn method(method: &str) -> Raw {
        Raw {
            method: method.to_string(),
            params: Map::new(),
            operation: None,
            bare: false,
            env: Vec::new(),
            must_refuse: false,
        }
    }

    /// The same call, which every binding must refuse before an effect.
    #[must_use]
    pub fn must_refuse(mut self) -> Raw {
        self.must_refuse = true;
        self
    }

    /// The same request with `params` set to the members of `params`, the protocol fields added as for every request.
    #[must_use]
    pub fn with_params(mut self, params: Value) -> Raw {
        if let Value::Object(members) = params {
            self.params.extend(members);
        }
        self
    }

    /// The same request with `params` sent as they are: no protocol fields unless they hold them (an `initialize`).
    #[must_use]
    pub fn bare(mut self, params: Value) -> Raw {
        self.params = params.as_object().cloned().unwrap_or_default();
        self.bare = true;
        self
    }

    /// The same request in the protocol version `version`, the other protocol fields as the driver sends them.
    #[must_use]
    pub fn in_version(mut self, version: &str) -> Raw {
        let meta = self.params.entry("_meta").or_insert_with(|| json!({}));
        meta[atip::mcp::VERSION_KEY] = json!(version);
        self
    }

    /// The same call with `params._meta.progressToken` set to `token`.
    #[must_use]
    pub fn with_token(mut self, token: Value) -> Raw {
        let meta = self.params.entry("_meta").or_insert_with(|| json!({}));
        meta["progressToken"] = token;
        self
    }

    /// The same request from a client that declares the Tasks extension (ATIP-0055 2.1).
    #[must_use]
    pub fn with_tasks(mut self) -> Raw {
        let meta = self.params.entry("_meta").or_insert_with(|| json!({}));
        meta[atip::mcp::CAPABILITIES_KEY] = json!({"extensions": {atip::mcp::TASKS: {}}});
        self
    }

    /// The same request to a server started with the variable `name` set to `value`.
    #[must_use]
    pub fn with_env(mut self, name: &str, value: &str) -> Raw {
        self.env.push((name.to_string(), value.to_string()));
        self
    }
}

/// What the server printed so far: each line of stdout, in order, and whether stdout ended.
#[derive(Default)]
struct Inbox {
    lines: Vec<Line>,
    closed: bool,
}

/// One line of stdout: its JSON-RPC message, or the text that is none.
enum Line {
    Message(Value),
    Stray(String),
}

/// A server of one sequence: the process, its stdin, what it printed, and how it was met.
struct Server {
    child: Child,
    stdin: Arc<Mutex<Option<ChildStdin>>>,
    inbox: Arc<(Mutex<Inbox>, Condvar)>,
    errors: Arc<Mutex<Vec<u8>>>,
    secrets: Arc<Secrets>,
    readers: Vec<JoinHandle<()>>,
    ids: AtomicU64,
}

impl Drop for Server {
    /// Stdin closes, then the process group goes, with whatever the server started in it.
    fn drop(&mut self) {
        drop(
            self.stdin
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .take(),
        );
        platform::kill_group(&self.child);
        let _killed = self.child.kill();
        let _reaped = self.child.wait();
        for reader in self.readers.drain(..) {
            let _joined = reader.join();
        }
    }
}

/// Writes one message as one line to `stdin`.
fn write_line(stdin: &Mutex<Option<ChildStdin>>, message: &Value) -> Result<(), String> {
    let mut guard = stdin.lock().unwrap_or_else(PoisonError::into_inner);
    let Some(pipe) = guard.as_mut() else {
        return Err("stdin is closed".to_string());
    };
    let mut line = message.to_string();
    line.push('\n');
    pipe.write_all(line.as_bytes())
        .and_then(|()| pipe.flush())
        .map_err(|error| format!("the server's stdin: {error}"))
}

/// Reads the server's stdout line by line into `inbox`; a request of the server is answered with a JSON-RPC error at
/// once (the checker grants no elicitation, sampling or roots, ATIP-0039 2.4) and kept for the checks.
fn read_stdout(
    stdout: impl Read + Send + 'static,
    inbox: Arc<(Mutex<Inbox>, Condvar)>,
    stdin: Arc<Mutex<Option<ChildStdin>>>,
) -> JoinHandle<()> {
    thread::spawn(move || {
        let mut reader = BufReader::new(stdout);
        loop {
            let mut bytes = Vec::new();
            match reader.read_until(b'\n', &mut bytes) {
                Ok(0) | Err(_) => break,
                Ok(_) => {}
            }
            let text = String::from_utf8_lossy(&bytes).trim_end().to_string();
            if text.is_empty() {
                continue;
            }
            let line = match serde_json::from_str::<Value>(&text) {
                Ok(message) if message.is_object() => {
                    if message.get("method").is_some() && message.get("id").is_some() {
                        let refusal = json!({"jsonrpc": "2.0", "id": message["id"], "error": {"code": -32601, "message": "the checker answers no server request"}});
                        let _written = write_line(&stdin, &refusal);
                    }
                    Line::Message(message)
                }
                _ => Line::Stray(text),
            };
            let (lock, ready) = &*inbox;
            lock.lock()
                .unwrap_or_else(PoisonError::into_inner)
                .lines
                .push(line);
            ready.notify_all();
        }
        let (lock, ready) = &*inbox;
        lock.lock().unwrap_or_else(PoisonError::into_inner).closed = true;
        ready.notify_all();
    })
}

/// Reads `source` into `sink` until it ends.
fn collect(mut source: impl Read + Send + 'static, sink: Arc<Mutex<Vec<u8>>>) -> JoinHandle<()> {
    thread::spawn(move || {
        let mut chunk = [0u8; 8192];
        while let Ok(read) = source.read(&mut chunk) {
            if read == 0 {
                break;
            }
            sink.lock()
                .unwrap_or_else(PoisonError::into_inner)
                .extend_from_slice(&chunk[..read]);
        }
    })
}

/// The protocol fields every request carries in `_meta` (ATIP-0012 2.1).
fn protocol_fields() -> Map<String, Value> {
    let mut meta = Map::new();
    meta.insert(
        atip::mcp::VERSION_KEY.to_string(),
        json!(atip::mcp::REVISION),
    );
    meta.insert(atip::mcp::CAPABILITIES_KEY.to_string(), json!({}));
    meta.insert(
        "io.modelcontextprotocol/clientInfo".to_string(),
        json!({"name": "atip-check", "version": env!("CARGO_PKG_VERSION")}),
    );
    meta
}

impl Server {
    /// Sends `method` with `params`, the protocol fields added to `_meta` where it does not hold them, and waits up to
    /// `limit` for its response, keeping what the server sent meanwhile.
    fn exchange(
        &self,
        method: &str,
        mut params: Map<String, Value>,
        limit: Duration,
        rendered: bool,
    ) -> Exchange {
        let meta = params.entry("_meta").or_insert_with(|| json!({}));
        if let Some(meta) = meta.as_object_mut() {
            for (name, value) in protocol_fields() {
                meta.entry(name).or_insert(value);
            }
        }
        self.raw_exchange(method, params, limit, rendered)
    }

    /// [`Server::exchange`] with `params` as they are.
    fn raw_exchange(
        &self,
        method: &str,
        params: Map<String, Value>,
        limit: Duration,
        rendered: bool,
    ) -> Exchange {
        let id = self.ids.fetch_add(1, Ordering::Relaxed) + 1;
        let request = json!({"jsonrpc": "2.0", "id": id, "method": method, "params": params});
        // A `tools/call` is named by its operation, another request by its method.
        let call = &request["params"]["arguments"];
        let operation = call["operation"].as_str().unwrap_or(method);
        let none = Map::new();
        let arguments = call["arguments"].as_object().unwrap_or(&none);
        let _wait = progress::request(atip::Binding::Mcp, operation, arguments);
        let started = Instant::now();
        let (lock, ready) = &*self.inbox;
        let mark = lock
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .lines
            .len();
        let mut exchange = Exchange {
            request,
            response: None,
            notifications: Vec::new(),
            server_requests: Vec::new(),
            stray: Vec::new(),
            error: None,
            timed_out: false,
            rendered,
            elapsed: Duration::ZERO,
        };
        if let Err(error) = write_line(&self.stdin, &exchange.request) {
            exchange.error = Some(error);
            exchange.elapsed = started.elapsed();
            return exchange;
        }
        let mut inbox = lock.lock().unwrap_or_else(PoisonError::into_inner);
        let end = loop {
            let found = inbox.lines[mark..].iter().position(|line| {
                matches!(line, Line::Message(message)
                    if message.get("method").is_none() && message["id"] == json!(id))
            });
            if let Some(at) = found {
                break mark + at + 1;
            }
            if inbox.closed {
                exchange.error = Some(format!(
                    "the server's stdout ended before the response: {}",
                    tail(&self.errors, &self.secrets)
                ));
                break inbox.lines.len();
            }
            let left = limit.saturating_sub(started.elapsed());
            if left.is_zero() {
                exchange.timed_out = true;
                exchange.error = Some(format!("no response within {} s", limit.as_secs()));
                break inbox.lines.len();
            }
            inbox = ready
                .wait_timeout(inbox, left)
                .unwrap_or_else(PoisonError::into_inner)
                .0;
        };
        for line in &inbox.lines[mark..end] {
            match line {
                Line::Stray(text) => exchange.stray.push(text.clone()),
                Line::Message(message) if message.get("method").is_none() => {
                    if message["id"] == json!(id) {
                        exchange.response = Some(message.clone());
                    }
                }
                Line::Message(message) if message.get("id").is_some() => {
                    exchange.server_requests.push(message.clone());
                }
                Line::Message(message) => exchange.notifications.push(message.clone()),
            }
        }
        exchange.elapsed = started.elapsed();
        exchange
    }
}

/// Sends `raw` to `server`: with the protocol fields the driver adds, or as it is when `raw` is bare.
fn exchange_of(server: &Server, raw: &Raw, limit: Duration) -> Exchange {
    if raw.bare {
        server.raw_exchange(&raw.method, raw.params.clone(), limit, false)
    } else {
        server.exchange(&raw.method, raw.params.clone(), limit, false)
    }
}

/// Whether a server answered `exchange` without failing itself (`-32603`, an internal error), so that it may answer
/// another request.
fn answered(exchange: &Exchange) -> bool {
    exchange
        .response
        .as_ref()
        .is_some_and(|response| response["error"]["code"] != -32603)
}

/// What every request of a run shares: the runner, the `serve` entry, the probe, the catalog and its effects.
struct Context<'a> {
    runner: &'a Runner,
    serve: &'a McpServe,
    probe: Option<&'a Request>,
    effects: &'a BTreeMap<String, String>,
    catalog: Option<&'a atip::Catalog>,
    secrets: &'a Arc<Secrets>,
}

impl Context<'_> {
    /// The `tools/call` of `request` by ATIP-0040 Table T9: the tool of its operation's effect (`read` for an id the catalog does
    /// not hold), `{operation, arguments}`; a request that names no operation leaves `operation` out.
    fn params(&self, request: &Request) -> Map<String, Value> {
        let tool = self
            .effects
            .get(&request.operation)
            .map_or("read", String::as_str);
        let mut inner = Map::new();
        if !request.operation.is_empty() {
            inner.insert("operation".to_string(), json!(request.operation));
        }
        inner.insert(
            "arguments".to_string(),
            Value::Object(request.arguments.clone()),
        );
        let mut params = Map::new();
        params.insert("name".to_string(), json!(tool));
        params.insert("arguments".to_string(), Value::Object(inner));
        params
    }

    /// The answer of an exchange for the request `operation` with `arguments`.
    fn answer(
        operation: Option<String>,
        arguments: Map<String, Value>,
        exchange: Exchange,
        sequence: usize,
    ) -> Answer {
        let documents = documents(&exchange);
        Answer {
            operation,
            arguments,
            batch: None,
            documents,
            transport: Transport::Mcp(Box::new(exchange)),
            changes: Vec::new(),
            remote_after: None,
            evidence: String::new(),
            later: None,
            sequence,
            context: None,
        }
    }

    /// Sends `raw` to `server` of sequence `number`, as [`Host::send_in`] does a request: the call the rendering never
    /// makes, or another method.
    fn raw_in(
        &self,
        server: &Server,
        number: usize,
        raw: &Raw,
        measured: bool,
        lent: bool,
    ) -> Result<(Answer, Left), RunError> {
        let before = if measured {
            Some(self.runner.snapshot(number)?)
        } else {
            None
        };
        let exchange = exchange_of(server, raw, self.runner.timeout());
        let mut left = Left {
            answered: answered(&exchange),
            unchanged: true,
        };
        let arguments = raw
            .params
            .get("arguments")
            .and_then(|arguments| arguments.get("arguments"))
            .and_then(Value::as_object)
            .cloned()
            .unwrap_or_default();
        let mut answer = Self::answer(raw.operation.clone(), arguments, exchange, number);
        answer.context = Some(context_of(self.catalog, &raw.params));
        if let Some(before) = before
            && (answer.refused() || lent)
        {
            let changes = changed(&before, &self.runner.snapshot(number)?);
            left.unchanged = changes.is_empty();
            if answer.refused() {
                answer.changes = changes;
            }
        }
        note_evidence(&mut answer, left, &server.errors, self.secrets);
        Ok((answer, left))
    }
}

impl Host for Context<'_> {
    type Server = Server;

    fn runner(&self) -> &Runner {
        self.runner
    }

    /// Starts the server in the sequence at `root`. There is no handshake; the server is ready once it answers
    /// `server/discover`, which MCP requires of every server, with a result or an error (what it answers is
    /// `L1.mcp-discover`'s), so that what it writes while it starts is not taken for an effect of the first request.
    fn start(
        &self,
        root: &Path,
        env: &[(String, String)],
        empty: bool,
    ) -> Result<Server, RunError> {
        let mut call = Call::new(self.serve.argv.iter().cloned());
        call.env = self
            .serve
            .env
            .iter()
            .map(|(name, value)| (name.clone(), value.clone()))
            .chain(env.iter().cloned())
            .collect();
        call.empty = empty;
        let mut command = self.runner.command(&call, root);
        command.stdin(Stdio::piped()).stdout(Stdio::piped());
        let mut child = crate::exec::spawn(&mut command)
            .map_err(|error| RunError::Spawn(format!("the MCP server: {error}")))?;
        let stdin = Arc::new(Mutex::new(child.stdin.take()));
        let inbox = Arc::new((Mutex::new(Inbox::default()), Condvar::new()));
        let errors = Arc::new(Mutex::new(Vec::new()));
        let mut readers = Vec::new();
        if let Some(stdout) = child.stdout.take() {
            readers.push(read_stdout(stdout, Arc::clone(&inbox), Arc::clone(&stdin)));
        }
        if let Some(stderr) = child.stderr.take() {
            readers.push(collect(stderr, Arc::clone(&errors)));
        }
        let server = Server {
            child,
            stdin,
            inbox,
            errors,
            secrets: Arc::clone(self.secrets),
            readers,
            ids: AtomicU64::new(0),
        };
        let ready = server.exchange("server/discover", Map::new(), self.runner.timeout(), false);
        if ready.response.is_none() {
            return Err(RunError::Spawn(format!(
                "the MCP server did not answer server/discover: {}",
                ready.error.unwrap_or_default()
            )));
        }
        Ok(server)
    }

    fn running(server: &mut Server) -> bool {
        matches!(server.child.try_wait(), Ok(None))
    }

    fn effect(&self, operation: &str) -> Option<&str> {
        self.effects.get(operation).map(String::as_str)
    }

    /// With `measured`, what the request changed in the copy is measured when it was refused or asks for it, and the
    /// probe reads the remote state after a refusal.
    fn send_in(
        &self,
        server: &Server,
        number: usize,
        request: &Request,
        measured: bool,
        lent: bool,
    ) -> Result<(Answer, Left), RunError> {
        let before = if measured {
            Some(self.runner.snapshot(number)?)
        } else {
            None
        };
        let mut params = self.params(request);
        if request.progress {
            params.insert(
                "_meta".to_string(),
                json!({"progressToken": PROGRESS_TOKEN}),
            );
        }
        let exchange = server.exchange("tools/call", params, self.runner.timeout(), true);
        let mut left = Left {
            answered: answered(&exchange),
            unchanged: true,
        };
        let operation = (!request.operation.is_empty()).then(|| request.operation.clone());
        let mut answer = Self::answer(operation, request.arguments.clone(), exchange, number);
        if let Some(before) = before {
            let judged = answer.refused() || request.measure || request.state == State::Empty;
            if judged || lent {
                let changes = changed(&before, &self.runner.snapshot(number)?);
                left.unchanged = changes.is_empty();
                if judged {
                    answer.changes = changes;
                }
            }
            if answer.refused()
                && let Some(probe) = self.probe
            {
                let probed = server.exchange(
                    "tools/call",
                    self.params(probe),
                    self.runner.timeout(),
                    true,
                );
                answer.remote_after = documents(&probed)
                    .first()
                    .and_then(|probe| probe.get("data").cloned());
                // What the probe wrote is in the copy the next request would find.
                if lent && left.unchanged {
                    left.unchanged = changed(&before, &self.runner.snapshot(number)?).is_empty();
                }
            }
        }
        note_evidence(&mut answer, left, &server.errors, self.secrets);
        Ok((answer, left))
    }
}

/// The request the document rules judge a raw `tools/call` with `params` against, by the resolution order of ATIP-0039 1.1: none before an operation is named; the id written, to judge `expected` at, for one the catalog does not
/// hold; the operation and its input document once it resolved, the operation alone when `arguments` is no object.
fn context_of(
    catalog: Option<&atip::Catalog>,
    params: &Map<String, Value>,
) -> Option<atip::check::Request> {
    let none = atip::check::Request::default();
    let tool_arguments = &params.get("arguments").cloned().unwrap_or(Value::Null);
    let named = params
        .get("name")
        .and_then(Value::as_str)
        .and_then(atip::mcp::tool_effect);
    let (Some(_), Some(operation)) = (named, tool_arguments["operation"].as_str()) else {
        return None;
    };
    let Some(document) = catalog.and_then(|catalog| catalog.operation(operation)) else {
        return Some(atip::check::Request {
            attempted: Some(operation.to_string()),
            ..none
        });
    };
    let given = tool_arguments.get("arguments");
    let same_tool = document["effect"].as_str() == params.get("name").and_then(Value::as_str);
    if same_tool && given.is_some_and(|given| !given.is_object()) {
        return Some(atip::check::Request {
            operation: Some(operation.to_string()),
            ..none
        });
    }
    Some(atip::check::Request {
        operation: Some(operation.to_string()),
        attempted: Some(operation.to_string()),
        arguments: given
            .and_then(Value::as_object)
            .cloned()
            .unwrap_or_default(),
        batch: None,
    })
}

/// The MCP driver over one binary and one fixture.
pub struct McpDriver {
    runner: Runner,
    serve: McpServe,
    probe: Option<Request>,
    /// The effect of each operation of the catalog: the tool a request goes through.
    effects: BTreeMap<String, String>,
    catalog: Option<atip::Catalog>,
    secrets: Arc<Secrets>,
    pool: Pool<Server>,
}

impl std::fmt::Debug for McpDriver {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("McpDriver")
            .field("servers", &self.pool)
            .finish_non_exhaustive()
    }
}

impl Drop for McpDriver {
    /// Every server is stopped before the runner removes the copies they run in.
    fn drop(&mut self) {
        self.pool.clear();
    }
}

impl McpDriver {
    /// The driver of `bin`: runs the fixture's `prepare` programs into the template, then its `setup` requests through a
    /// server started there, with up to `jobs` sequences at once.
    ///
    /// # Errors
    /// When the fixture has no `serve.mcp` entry, a `prepare` program or a `setup` request fails, the server cannot be
    /// started or met, or the scratch space cannot be made.
    pub fn new(bin: &Path, fixture: &Fixture, jobs: usize) -> Result<Self, RunError> {
        let serve = fixture.serve.mcp.clone().ok_or_else(|| {
            RunError::Fixture(
                "the MCP binding starts the tool as an MCP server over stdio: the fixture needs a serve.mcp entry"
                    .to_string(),
            )
        })?;
        let setting = Setting {
            env: fixture.env.clone(),
            timeout: fixture.timeout,
            prepare: fixture.prepare.clone(),
            setup: Vec::new(),
            probe: None,
        };
        let mut runner = Runner::new(bin, &setting)?.with_jobs(jobs);
        let effects = BTreeMap::new();
        let pool = Pool::new(false);
        let env = fixture.env.iter().map(|entry| &entry.1);
        let secrets = Arc::new(Secrets::of([], env.chain(serve.env.values())));
        if !fixture.setup.is_empty() {
            let template = runner.template_root().to_path_buf();
            let context = Context {
                runner: &runner,
                serve: &serve,
                probe: None,
                effects: &effects,
                catalog: None,
                secrets: &secrets,
            };
            let server = pool.start(&context, &template, &[], false)?;
            // Before discovery the effects are unknown: each setup request goes through the tool its answer names.
            for invocation in &fixture.setup {
                let request = Request::step(&invocation.step());
                let mut answer = None;
                for tool in atip::mcp::TOOLS.map(atip::mcp::tool_name) {
                    let mut params = context.params(&request);
                    params.insert("name".to_string(), json!(tool));
                    let exchange = server.exchange("tools/call", params, runner.timeout(), true);
                    let found = Context::answer(
                        Some(request.operation.clone()),
                        request.arguments.clone(),
                        exchange,
                        0,
                    );
                    let wrong = found.reason() == Some("WRONG_TOOL");
                    answer = Some(found);
                    if !wrong {
                        break;
                    }
                }
                let answer = answer.expect("three tools");
                if !answer.succeeded() {
                    return Err(RunError::Setup(format!(
                        "the setup request {} answered {}",
                        answer.describe(),
                        answer.outcome_words()
                    )));
                }
            }
            drop(server);
            runner.retake_template()?;
        }
        Ok(Self {
            runner,
            serve,
            probe: fixture
                .probe
                .as_ref()
                .map(|probe| Request::step(&probe.step())),
            effects,
            catalog: None,
            secrets,
            pool,
        })
    }

    fn context(&self) -> Context<'_> {
        Context {
            runner: &self.runner,
            serve: &self.serve,
            probe: self.probe.as_ref(),
            effects: &self.effects,
            catalog: self.catalog.as_ref(),
            secrets: &self.secrets,
        }
    }

    /// The server of the interface mode's shared sequence, started at the first request that needs it.
    fn shared_server(&mut self) -> Result<usize, RunError> {
        let (number, root, _) = self.runner.shared_sequence()?;
        self.pool.share(&self.context(), number, &root)?;
        Ok(number)
    }

    /// Sends the request `raw` of another method than `tools/call` (`tools/list`, `server/discover`, `initialize`) in
    /// `state` and returns the exchange.
    ///
    /// # Errors
    /// As [`Driver::send`].
    pub fn rpc(&mut self, raw: &Raw, state: State) -> Result<Exchange, RunError> {
        match Rc::unwrap_or_clone(self.send_raw(raw, state)?).transport {
            Transport::Mcp(exchange) => Ok(*exchange),
            Transport::Cli(_) | Transport::Http(_) => {
                unreachable!("the MCP driver answers MCP exchanges")
            }
        }
    }

    /// Sends `raw` to a server in a fresh copy started with `raw.env`, and keeps that server for the requests that
    /// continue its sequence ([`McpDriver::rpc_in`]): the sequence number and the exchange.
    ///
    /// # Errors
    /// As [`Driver::send`].
    pub fn rpc_kept(&mut self, raw: &Raw) -> Result<(usize, Exchange), RunError> {
        let (number, server) = self.pool.open(&self.context(), &raw.env, false, false)?;
        self.pool.hold(number, server);
        self.pool.keep(number);
        self.runner.keep(number);
        Ok((number, self.rpc_in(number, raw)))
    }

    /// Sends `raw` to the server of the kept sequence `number`.
    ///
    /// # Panics
    /// When `number` is not a sequence [`McpDriver::rpc_kept`] kept.
    pub fn rpc_in(&self, number: usize, raw: &Raw) -> Exchange {
        assert!(
            self.pool.kept(number),
            "sequence {number} was not kept: a request that continues a sequence needs `McpDriver::rpc_kept`"
        );
        let limit = self.runner.timeout();
        self.pool
            .on(number, |server| exchange_of(server, raw, limit))
    }

    /// Sends `raw` in `state` (a copy of its own or one no request changed, or the shared one): the call the rendering
    /// never makes, as it is. A refusal in a copy that is not the shared one is measured.
    ///
    /// # Errors
    /// As [`Driver::send`].
    pub fn send_raw(&mut self, raw: &Raw, state: State) -> Result<Rc<Answer>, RunError> {
        if state == State::Shared {
            let number = self.shared_server()?;
            let context = self.context();
            let (answer, _) = self.pool.on(number, |server| {
                context.raw_in(server, number, raw, false, false)
            })?;
            return Ok(Rc::new(answer));
        }
        self.pool.settle();
        let context = self.context();
        // Another method than `tools/call` changes no state. A request without the protocol fields (`initialize`) may
        // leave the server speaking another protocol, and a subscription may go on writing: each has one to itself.
        let call = raw.method == "tools/call";
        let reads = !call
            || raw
                .operation
                .as_deref()
                .is_none_or(|operation| context.reads(operation));
        let alone = raw.bare || !raw.env.is_empty() || raw.method == "subscriptions/listen";
        if !alone && (reads || raw.must_refuse) {
            return self
                .pool
                .lend(&context, false, false, |server, number| {
                    let (answer, left) = context.raw_in(server, number, raw, true, true)?;
                    let lent = Lent::after(&answer, left, reads);
                    Ok((answer, lent))
                })
                .map(Rc::new);
        }
        let (number, server) = self.pool.open(&context, &raw.env, false, false)?;
        let (answer, _) = context.raw_in(&server, number, raw, true, false)?;
        self.pool.hold(number, server);
        Ok(Rc::new(answer))
    }
}

impl Driver for McpDriver {
    fn binding(&self) -> atip::Binding {
        atip::Binding::Mcp
    }

    fn send(&mut self, request: &Request) -> Result<Rc<Answer>, RunError> {
        if request.state == State::Shared {
            let number = self.shared_server()?;
            let context = self.context();
            let (answer, _) = self.pool.on(number, |server| {
                context.send_in(server, number, request, false, false)
            })?;
            return Ok(Rc::new(answer));
        }
        self.pool.send(&self.context(), request).map(Rc::new)
    }

    fn send_many(&mut self, requests: &[Request]) -> Result<Vec<Rc<Answer>>, RunError> {
        self.pool.send_many(&self.context(), requests)
    }

    fn send_after(&mut self, earlier: &Answer, request: &Request) -> Result<Rc<Answer>, RunError> {
        self.pool
            .send_after(&self.context(), earlier.sequence, request)
            .map(Rc::new)
    }

    fn send_together(
        &mut self,
        after: Option<&Answer>,
        requests: &[Request],
    ) -> Result<Vec<Rc<Answer>>, RunError> {
        let after = after.map(|answer| answer.sequence);
        self.pool.send_together(&self.context(), after, requests)
    }

    fn keep(&mut self, answer: &Answer) {
        self.pool.keep(answer.sequence);
        self.runner.keep(answer.sequence);
    }

    fn restart(&mut self) {
        self.pool.restart(&self.runner);
    }

    fn servers(&self) -> Option<Servers> {
        Some(self.pool.tally())
    }

    fn take_differences(&mut self) -> Vec<String> {
        self.pool.take_differences()
    }

    fn state_of(&self, answer: &Answer) -> Result<String, RunError> {
        self.runner.fingerprint(answer.sequence)
    }

    /// ATIP-0013 Table T3 on MCP (ATIP-0013 3): a call of an umbrella tool answers a result, `isError: true` exactly when `ok`
    /// is `false` (`isError` omitted is `false`); only an unknown tool name answers a JSON-RPC error, `-32602`, which
    /// `L1.mcp-unknown-tool` owns.
    fn outcome_problems(&self, answer: &Answer) -> Vec<String> {
        let Some(exchange) = answer.mcp() else {
            return Vec::new();
        };
        let Some(ok) = answer.ok() else {
            return Vec::new();
        };
        let Some(result) = exchange.result() else {
            return Vec::new();
        };
        let is_error = result["isError"] == true;
        if result.get("isError").is_some_and(|flag| !flag.is_boolean()) {
            return vec![format!("isError is {}, not a boolean", result["isError"])];
        }
        if ok && is_error {
            vec![
                "isError: true with ok: ATIP-0013 Table T3 makes a success isError false or omitted"
                    .to_string(),
            ]
        } else if !ok && !is_error {
            vec![format!(
                "isError is not true with {}: ATIP-0013 Table T3 makes every failure isError: true",
                answer.outcome_words()
            )]
        } else {
            Vec::new()
        }
    }

    fn set_catalog(&mut self, catalog: &atip::Catalog) {
        self.effects = catalog
            .operation_ids()
            .into_iter()
            .filter_map(|id| {
                catalog
                    .operation(id)
                    .and_then(|op| op["effect"].as_str())
                    .map(|effect| (id.to_string(), effect.to_string()))
            })
            .collect();
        self.catalog = Some(catalog.clone());
    }

    fn mcp(&mut self) -> Option<&mut McpDriver> {
        Some(self)
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::{Exchange, context_of, documents};

    fn exchange(response: serde_json::Value) -> Exchange {
        Exchange {
            request: json!({"jsonrpc": "2.0", "id": 1, "method": "tools/call", "params": {"name": "read"}}),
            response: Some(response),
            notifications: Vec::new(),
            server_requests: Vec::new(),
            stray: Vec::new(),
            error: None,
            timed_out: false,
            rendered: true,
            elapsed: std::time::Duration::ZERO,
        }
    }

    #[test]
    fn the_envelope_is_structured_content_or_the_data_of_an_error() {
        let ok = exchange(
            json!({"jsonrpc": "2.0", "id": 1, "result": {"structuredContent": {"ok": true}, "content": [{"type": "text", "text": "{\"ok\":true}"}]}}),
        );
        assert_eq!(documents(&ok), [json!({"ok": true})]);
        assert_eq!(ok.text_block(), Some("{\"ok\":true}"));
        let unknown = exchange(
            json!({"jsonrpc": "2.0", "id": 1, "error": {"code": -32602, "message": "x", "data": {"ok": false}}}),
        );
        assert_eq!(documents(&unknown), [json!({"ok": false})]);
        assert!(documents(&exchange(json!({"jsonrpc": "2.0", "id": 1, "result": {}}))).is_empty());
    }

    #[test]
    fn a_raw_call_is_judged_as_far_as_it_resolved() {
        let mut catalog = atip::Catalog::new("fake", "1.0.0");
        catalog.insert(
            json!({"kind": "tree", "binding": "mcp", "level": "L1",
            "collections": [{"collection": "items", "summary": "Items"}],
            "operations": [{"operation": "items.purge", "summary": "Purge", "effect": "destructive", "on": "collection"}]}),
        );
        catalog.insert(json!({"kind": "operation", "operation": "items.purge", "summary": "Purge", "effect": "destructive", "on": "collection"}));
        let params = |value: serde_json::Value| value.as_object().cloned().expect("an object");
        let context = |value| context_of(Some(&catalog), &params(value));
        assert_eq!(context(json!({"name": "read", "arguments": {}})), None);
        let unknown = context(json!({"name": "read", "arguments": {"operation": "nosuch"}}))
            .expect("a request");
        assert_eq!(unknown.attempted.as_deref(), Some("nosuch"));
        let wrong = context(
            json!({"name": "read", "arguments": {"operation": "items.purge", "arguments": []}}),
        )
        .expect("a request");
        assert_eq!(wrong.operation.as_deref(), Some("items.purge"));
        assert_eq!(wrong.attempted.as_deref(), Some("items.purge"));
        let not_object = context(json!({"name": "destructive", "arguments": {"operation": "items.purge", "arguments": []}})).expect("a request");
        assert_eq!(
            (not_object.operation.as_deref(), not_object.attempted),
            (Some("items.purge"), None)
        );
    }
}
