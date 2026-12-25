//! The drivers: how the checks talk to a tool (proposal atip-2 6.2).
//!
//! Every check of the core is written once against [`Driver`]: it sends a [`Request`] `{operation, arguments}` and
//! receives an [`Answer`]: the documents the tool answered (one envelope, or the lines of a stream) and the facts of the
//! transport they came over ([`Transport`]). A driver renders the request by its binding's rule, runs the tool on a
//! copy of the fixture state (or continues the copy an earlier answer left), and judges its binding's outcome signal
//! ([`Driver::outcome_problems`], ATIP-0011 Table T3, ATIP-0014 Table T3, ATIP-0013 Table T3).
//!
//! Three drivers exist. [`cli::CliDriver`]: argv by ATIP-0034 Table T9, then stdout, stderr and the exit status.
//! [`http::HttpDriver`]: the tool started as a server, a request per step on the route the catalog folds it
//! into (`{base}/{surface}/…`, ATIP-0037 4, Table T9),
//! then the status, the headers and the body (an event stream read event by event). [`mcp::McpDriver`]: the tool started
//! as an MCP server over stdio, a `tools/call` of the umbrella tool of the operation's effect per request by
//! ATIP-0040 Table T9, then `structuredContent`, the text block, `isError` and the notifications. A server answers one
//! sequence, or the requests that change nothing (`pool`). The checks of a binding alone
//! reach its driver through [`Driver::cli`], [`Driver::http`] or [`Driver::mcp`].

pub mod cli;
pub mod http;
pub mod mcp;
mod pool;

use std::rc::Rc;

use serde_json::{Map, Value, json};

use crate::exec::RunError;
use crate::report::{Detail, Servers};

pub use cli::CliDriver;
pub use http::HttpDriver;
pub use mcp::McpDriver;

/// Which copy of the fixture state a request runs in.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum State {
    /// A copy of its own, as the fixture's `setup` left it; over HTTP and MCP a request that changes nothing runs in the
    /// copy of a server it shares, which no request has changed (`pool`).
    Fresh,
    /// The one copy every shared request of the run uses (the interface mode, whose requests write nothing by contract).
    Shared,
    /// An empty directory and `HOME` and a minimal environment: no fixture state and no fixture variables
    /// (`schema` answers without state, ATIP-0022 2.1).
    Empty,
    /// An empty directory and `HOME` with the fixture's variables: the state before `setup` (the stateless checks of
    /// ATIP-0024 1.1 read no state).
    WithoutSetup,
}

/// One request: an operation id and its input document, and how it runs. An empty `operation` names no operation (a bare
/// request, ATIP-0018 1.2).
#[derive(Debug, Clone, PartialEq)]
pub struct Request {
    pub operation: String,
    pub arguments: Map<String, Value>,
    pub state: State,
    /// Variables added to the environment (a worker's outcome, ATIP-0044 1).
    pub env: Vec<(String, String)>,
    /// Measure what the request changed whatever its outcome; a refusal is always measured.
    pub measure: bool,
    /// The request of an operation that does not end on its own (`notRun`): its answer is read up to its first
    /// document, then the request is ended.
    pub served: bool,
    /// On MCP, the caller asks for the progress notifications of a stream (a `progressToken`, ATIP-0054 1.2); the other
    /// bindings stream as they are.
    pub progress: bool,
    /// Every binding must refuse the request before an effect (an input the contract refuses, ATIP-0024 1.1; a commit of
    /// a plan that is gone, ATIP-0041 1.3): over HTTP and MCP it may go to a server that answers other requests, as a
    /// request of a `read` operation does.
    pub must_refuse: bool,
}

impl Request {
    /// `operation` with `arguments`, in a fresh copy.
    pub fn new(operation: impl Into<String>, arguments: Map<String, Value>) -> Self {
        Self {
            operation: operation.into(),
            arguments,
            state: State::Fresh,
            env: Vec::new(),
            measure: false,
            served: false,
            progress: false,
            must_refuse: false,
        }
    }

    /// The request of a step.
    pub fn step(step: &atip::Step) -> Self {
        Self::new(step.operation.clone(), step.arguments.clone())
    }

    /// The same request in `state`.
    #[must_use]
    pub fn in_state(mut self, state: State) -> Self {
        self.state = state;
        self
    }

    /// The same request with the variable `name` set to `value`.
    #[must_use]
    pub fn with_env(mut self, name: &str, value: &str) -> Self {
        self.env.push((name.to_string(), value.to_string()));
        self
    }

    /// The same request, measured whatever its outcome.
    #[must_use]
    pub fn measured(mut self) -> Self {
        self.measure = true;
        self
    }

    /// The same request, which every binding must refuse before an effect.
    #[must_use]
    pub fn must_refuse(mut self) -> Self {
        self.must_refuse = true;
        self
    }

    /// The same request, read up to its first document and then ended (an operation under `notRun`).
    #[must_use]
    pub fn until_first_document(mut self) -> Self {
        self.served = true;
        self
    }

    /// The same request from a caller that wants each event of a stream.
    #[must_use]
    pub fn with_progress(mut self) -> Self {
        self.progress = true;
        self
    }

    /// The same request with the argument `name` set to `value`.
    #[must_use]
    pub fn with(mut self, name: &str, value: Value) -> Self {
        self.arguments.insert(name.to_string(), value);
        self
    }

    /// The same request without the argument `name`.
    #[must_use]
    pub fn without(mut self, name: &str) -> Self {
        self.arguments.remove(name);
        self
    }

    /// `{operation, arguments}` as JSON, for a finding.
    pub fn to_value(&self) -> Value {
        json!({"operation": self.operation, "arguments": self.arguments})
    }
}

/// The facts of the transport an answer came over.
#[derive(Debug, Clone)]
pub enum Transport {
    /// A process: argv, exit status, stdout and stderr ([`crate::exec::Outcome`]).
    Cli(Box<crate::exec::Outcome>),
    /// An HTTP exchange: the request as sent, the status, the headers and the body ([`http::Exchange`]).
    Http(Box<http::Exchange>),
    /// A JSON-RPC exchange with an MCP server: the request as sent, the response, and what the server sent while it was
    /// open ([`mcp::Exchange`]).
    Mcp(Box<mcp::Exchange>),
}

/// What the tool answered to one request.
#[derive(Debug, Clone)]
pub struct Answer {
    /// The operation the request named, `None` when nothing tells (an argv the catalog does not resolve).
    pub operation: Option<String>,
    /// The input document the request gave.
    pub arguments: Map<String, Value>,
    /// The documents of a CLI batch, instead of `arguments`.
    pub batch: Option<Vec<Value>>,
    /// The JSON documents of the answer, in order: one envelope, or the lines of a stream.
    pub documents: Vec<Value>,
    pub transport: Transport,
    /// The paths of the directory (`./…`) and `HOME` (`~/…`) the request changed, when it was measured.
    pub changes: Vec<String>,
    /// What the probe reported after a refusal, when the fixture has one.
    pub remote_after: Option<Value>,
    /// The copy of the fixture state the request ran in.
    pub sequence: usize,
    /// What a finding about the answer says besides: for an answer of a server that is no envelope, the start of what
    /// the server sent and the last lines of its stderr; for one a new server did not give, what that one gave. Empty
    /// otherwise, and on the CLI.
    pub evidence: String,
    /// The answer a new server gave to the same request, where this one is that of a server that had answered others
    /// and the two differ: the check is given this one, and the document rules judge both.
    pub later: Option<Box<Answer>>,
    /// The request the document rules judge the answer against, when the driver decides it: a raw MCP call is judged as
    /// far as it resolved, and with no request at all (`Some(None)`) when it named no operation. Else
    /// [`Answer::request`] makes it of the answer's operation and arguments.
    pub context: Option<Option<atip::check::Request>>,
}

impl Answer {
    /// The one envelope of the answer: the only document, or the `end` line's `result` of a stream.
    pub fn envelope(&self) -> Option<&Value> {
        if self.is_stream() {
            return self
                .documents
                .last()
                .filter(|line| line["type"] == "end")
                .map(|line| &line["result"]);
        }
        match self.documents.as_slice() {
            [single] if single.get("ok").is_some() => Some(single),
            _ => None,
        }
    }

    /// Whether the answer is a stream: its first document is a `start` line.
    pub fn is_stream(&self) -> bool {
        self.documents
            .first()
            .is_some_and(|first| first["type"] == "start")
    }

    /// `ok` of the envelope.
    pub fn ok(&self) -> Option<bool> {
        self.envelope()
            .and_then(|envelope| envelope["ok"].as_bool())
    }

    /// Whether the envelope is a success.
    pub fn succeeded(&self) -> bool {
        self.ok() == Some(true)
    }

    /// `error.code` of the envelope.
    pub fn code(&self) -> Option<&str> {
        self.envelope()
            .and_then(|envelope| envelope["error"]["code"].as_str())
    }

    /// `error.field` of the envelope.
    pub fn field(&self) -> Option<&str> {
        self.envelope()
            .and_then(|envelope| envelope["error"]["field"].as_str())
    }

    /// `error.reason` of the envelope.
    pub fn reason(&self) -> Option<&str> {
        self.envelope()
            .and_then(|envelope| envelope["error"]["reason"].as_str())
    }

    /// Whether the envelope is a refusal (`error.refused: true`).
    pub fn refused(&self) -> bool {
        self.envelope()
            .is_some_and(|envelope| envelope["error"]["refused"] == true)
    }

    /// `data` of the envelope.
    pub fn data(&self) -> Option<&Value> {
        self.envelope().and_then(|envelope| envelope.get("data"))
    }

    /// `meta` of the envelope.
    pub fn meta(&self) -> &Value {
        static NULL: Value = Value::Null;
        self.envelope().map_or(&NULL, |envelope| &envelope["meta"])
    }

    /// The `n`-th step of `meta.next`.
    pub fn next(&self, n: usize) -> Option<atip::Step> {
        self.meta()["next"]
            .get(n)
            .and_then(|step| serde_json::from_value(step.clone()).ok())
    }

    /// The CLI facts of the answer.
    ///
    /// # Panics
    /// When the answer came over another binding: only the checks of the CLI binding read them.
    pub fn cli(&self) -> &crate::exec::Outcome {
        match &self.transport {
            Transport::Cli(outcome) => outcome,
            Transport::Http(_) | Transport::Mcp(_) => {
                panic!("an answer over another binding has no CLI facts")
            }
        }
    }

    /// The HTTP facts of the answer, when it came over HTTP.
    pub fn http(&self) -> Option<&http::Exchange> {
        match &self.transport {
            Transport::Http(exchange) => Some(exchange),
            Transport::Cli(_) | Transport::Mcp(_) => None,
        }
    }

    /// The MCP facts of the answer, when it came over MCP.
    pub fn mcp(&self) -> Option<&mcp::Exchange> {
        match &self.transport {
            Transport::Mcp(exchange) => Some(exchange),
            Transport::Cli(_) | Transport::Http(_) => None,
        }
    }

    /// Whether the request asked for a JSON document: on the CLI `--json`, on HTTP and MCP always.
    pub fn json_mode(&self) -> bool {
        match &self.transport {
            Transport::Cli(outcome) => outcome.call.json_mode(),
            Transport::Http(_) | Transport::Mcp(_) => true,
        }
    }

    /// Whether the answer ended without a document to expect: on the CLI a signal, the time limit or the checker's own
    /// signal, or a terminal run whose wait for input the checker ended with end of file (what the tool did then answers
    /// that end of file, not the request, whether it printed or exited first); on HTTP no response, or a body read only
    /// in part; on MCP no response.
    pub fn ended_early(&self) -> bool {
        match &self.transport {
            Transport::Cli(outcome) => {
                outcome.served
                    || outcome.at_deadline.is_some()
                    || matches!(
                        outcome.exit,
                        crate::exec::Exit::Signal(_) | crate::exec::Exit::TimedOut
                    )
                    || matches!(outcome.exit, crate::exec::Exit::Code(code) if code > 128 && code < 160)
            }
            Transport::Http(exchange) => exchange
                .response
                .as_ref()
                .is_none_or(|response| !response.complete),
            Transport::Mcp(exchange) => exchange.response.is_none(),
        }
    }

    /// Whether the request ran over the time limit before its first document.
    pub fn timed_out(&self) -> bool {
        match &self.transport {
            Transport::Cli(outcome) => outcome.exit == crate::exec::Exit::TimedOut,
            Transport::Http(exchange) => exchange.timed_out,
            Transport::Mcp(exchange) => exchange.timed_out,
        }
    }

    /// Whether a request of an operation that does not end ended on its own (CLI); a response always ends on HTTP and
    /// MCP.
    pub fn ended_alone(&self) -> bool {
        match &self.transport {
            Transport::Cli(outcome) => outcome.ended_alone,
            Transport::Http(_) | Transport::Mcp(_) => false,
        }
    }

    /// The bytes the documents came in: stdout on the CLI, the body on HTTP, the text block on MCP (ATIP-0013 1).
    pub fn raw(&self) -> &[u8] {
        match &self.transport {
            Transport::Cli(outcome) => &outcome.stdout,
            Transport::Http(exchange) => exchange
                .response
                .as_ref()
                .map_or(&[][..], |response| &response.body),
            Transport::Mcp(exchange) => exchange.text_block().map_or(&[][..], str::as_bytes),
        }
    }

    /// The text the documents were read from, one document per line where the binding frames them so: stdout on the
    /// CLI, the body on HTTP, the `data` of each event of an event stream.
    pub fn document_text(&self) -> String {
        match self.http().and_then(|exchange| exchange.response.as_ref()) {
            Some(response) if response.is_event_stream() => crate::wire::events(&response.body)
                .0
                .iter()
                .filter_map(crate::wire::Event::data)
                .collect::<Vec<_>>()
                .join("\n"),
            _ => String::from_utf8_lossy(self.raw()).into_owned(),
        }
    }

    /// Whether the binding's own signal says the request was refused, whatever the envelope says: exit 2 on the CLI.
    /// HTTP has none (a refusal's status can be 5xx, ATIP-0014 4), nor MCP (`isError` is every failure).
    pub fn signals_refusal(&self) -> bool {
        match &self.transport {
            Transport::Cli(outcome) => outcome.exit == crate::exec::Exit::Code(2),
            Transport::Http(_) | Transport::Mcp(_) => false,
        }
    }

    /// The transport's rendering of the request: the argv words on the CLI, `METHOD target` on HTTP, `tools/call name
    /// {arguments}` on MCP.
    pub fn rendering(&self) -> String {
        match &self.transport {
            Transport::Cli(outcome) => outcome.call.argv.join(" "),
            Transport::Http(exchange) => {
                format!("{} {}", exchange.request.method, exchange.request.target)
            }
            Transport::Mcp(exchange) => exchange.rendering(),
        }
    }

    /// The request the document rules of `atip::check` judge the answer against. A raw HTTP request stands for a fault
    /// of the frame: whether its route resolved is that step's (judged by the HTTP checks), so it names no operation. A
    /// raw MCP call is judged as far as it resolved, and with none when it named no operation ([`Answer::context`]).
    pub fn request(&self) -> Option<atip::check::Request> {
        if let Some(context) = &self.context {
            return context.clone();
        }
        let raw = matches!(&self.transport, Transport::Http(exchange) if !exchange.rendered);
        Some(atip::check::Request {
            operation: self.operation.clone().filter(|_| !raw),
            attempted: Some(self.operation.clone().unwrap_or_default()),
            arguments: self.arguments.clone(),
            batch: self.batch.clone(),
        })
    }

    /// How the answer reads in a finding: the request, and what the transport sent.
    pub fn detail(&self, kind: &'static str, message: impl Into<String>) -> Detail {
        let mut message = message.into();
        message.push_str(&self.evidence);
        let mut detail = Detail::new(kind, message);
        detail = match &self.transport {
            Transport::Cli(outcome) => detail.with_argv(&outcome.call.argv),
            Transport::Http(exchange) => detail.with_http(exchange.rendering()),
            Transport::Mcp(exchange) => detail.with_mcp(exchange.rendering()),
        };
        if let Some(operation) = &self.operation {
            detail =
                detail.with_request(json!({"operation": operation, "arguments": self.arguments}));
        }
        detail
    }

    /// What the catalog and the registries are read from: the new server's answer where the two differ.
    pub(crate) fn newest(&self) -> &Answer {
        self.later.as_deref().unwrap_or(self)
    }

    /// Whether the server said it has been asked too much.
    pub(crate) fn limited(&self) -> bool {
        self.code().and_then(atip::condition_of) == Some(atip::Condition::Limited)
            || self.http().and_then(http::Exchange::status) == Some(429)
    }

    /// What the answer said, to compare with what another server answers the same request: the outcome, how the
    /// transport ended it, and whether it changed the copy.
    pub(crate) fn told(&self) -> String {
        let mut words = self.outcome_words();
        match &self.transport {
            Transport::Http(exchange) => {
                if let Some(response) = &exchange.response {
                    if self.envelope().is_some() {
                        words.push_str(&format!(", status {}", response.status));
                    }
                    if !response.complete {
                        words.push_str(", cut off");
                    }
                }
            }
            Transport::Mcp(exchange) => {
                if let Some(error) = exchange.rpc_error().filter(|_| self.envelope().is_some()) {
                    words.push_str(&format!(", JSON-RPC error {}", error["code"]));
                }
            }
            Transport::Cli(_) => {}
        }
        if !self.changes.is_empty() {
            words.push_str(", changing the copy");
        }
        words
    }

    /// The request in a few words, for a finding's message: the operation and its arguments, or the argv.
    pub fn describe(&self) -> String {
        match &self.operation {
            Some(operation) => format!("{operation} {}", Value::Object(self.arguments.clone())),
            None => self.rendering(),
        }
    }

    /// The envelope's error in a few words: `CODE` (`field`), or `ok`, or what came instead of an envelope.
    pub fn outcome_words(&self) -> String {
        match self.envelope() {
            Some(envelope) if envelope["ok"] == true => "ok".to_string(),
            Some(envelope) => {
                let error = &envelope["error"];
                let mut words = error["code"].as_str().unwrap_or("no code").to_string();
                if let Some(reason) = error["reason"].as_str() {
                    words.push_str(&format!(" ({reason})"));
                }
                if let Some(field) = error["field"].as_str() {
                    words.push_str(&format!(" at {field:?}"));
                }
                words
            }
            None => match &self.transport {
                Transport::Cli(outcome) => match outcome.exit {
                    crate::exec::Exit::TimedOut => {
                        "no envelope: ran over the time limit".to_string()
                    }
                    exit => format!("no envelope (exit {exit:?})"),
                },
                Transport::Http(exchange) => match &exchange.response {
                    Some(response) => format!("no envelope (status {})", response.status),
                    None => format!(
                        "no response: {}",
                        exchange.error.as_deref().unwrap_or("none arrived")
                    ),
                },
                Transport::Mcp(exchange) => match (&exchange.response, exchange.rpc_error()) {
                    (None, _) => format!(
                        "no response: {}",
                        exchange.error.as_deref().unwrap_or("none arrived")
                    ),
                    (Some(_), Some(error)) => {
                        format!("no envelope (JSON-RPC error {})", error["code"])
                    }
                    (Some(_), None) => "no envelope in structuredContent".to_string(),
                },
            },
        }
    }
}

/// A driver: the one way the checks reach the tool on a binding.
pub trait Driver {
    /// The binding the driver speaks.
    fn binding(&self) -> atip::Binding;

    /// Sends `request` in the copy of the state it asks for.
    ///
    /// # Errors
    /// When the tool cannot be started or the scratch space fails.
    fn send(&mut self, request: &Request) -> Result<Rc<Answer>, RunError>;

    /// Sends each of `requests` as [`Driver::send`] does, as many at once as the run allows; the answers in order.
    ///
    /// # Errors
    /// As [`Driver::send`].
    fn send_many(&mut self, requests: &[Request]) -> Result<Vec<Rc<Answer>>, RunError>;

    /// Sends `request` in the copy `earlier` ran in, as that request left it. `earlier` must have been kept
    /// ([`Driver::keep`]) before the next request started.
    ///
    /// # Errors
    /// As [`Driver::send`].
    fn send_after(&mut self, earlier: &Answer, request: &Request) -> Result<Rc<Answer>, RunError>;

    /// Sends `requests` at the same moment in one copy: the one `after` ran in, as that request left it (kept, as for
    /// [`Driver::send_after`]), or else a fresh one; the answers in order, none measured.
    ///
    /// # Errors
    /// As [`Driver::send`].
    fn send_together(
        &mut self,
        after: Option<&Answer>,
        requests: &[Request],
    ) -> Result<Vec<Rc<Answer>>, RunError>;

    /// Keeps the copy `answer` ran in for the requests that continue it, until another copy is kept: over HTTP and MCP the
    /// server in it stops then.
    fn keep(&mut self, answer: &Answer);

    /// The state of the copy `answer` ran in, as text: two copies with the same files give the same text.
    ///
    /// # Errors
    /// When the copy cannot be read.
    fn state_of(&self, answer: &Answer) -> Result<String, RunError>;

    /// What breaks the binding's outcome rule (ATIP-0011 Table T3, ATIP-0014 Table T3, ATIP-0013 Table T3) in `answer`: one line per problem.
    fn outcome_problems(&self, answer: &Answer) -> Vec<String>;

    /// Reads the tool's catalog once discovery has it (the CLI driver reads raw argv with it).
    fn set_catalog(&mut self, _catalog: &atip::Catalog) {}

    /// Stops the servers requests share, so that the next request that may share one goes to a server that has answered
    /// none: for a check that compares what two processes answer. The CLI starts a process per request.
    fn restart(&mut self) {}

    /// The servers the driver started, for the report; none on the CLI.
    fn servers(&self) -> Option<Servers> {
        None
    }

    /// Whether the binding can carry `request` to its operation at all; a request it cannot (an `id` that is no path
    /// segment on HTTP, a method the route does not take) probes nothing of the operation's input.
    ///
    /// # Errors
    /// Why the binding cannot carry it.
    fn carries(&self, _request: &Request) -> Result<(), String> {
        Ok(())
    }
    /// What a server that had answered others and a new one answered differently since the last call, a sentence each.
    fn take_differences(&mut self) -> Vec<String> {
        Vec::new()
    }

    /// The CLI driver, for the checks of the CLI binding alone.
    fn cli(&mut self) -> Option<&mut CliDriver> {
        None
    }

    /// The HTTP driver, for the checks of the HTTP binding alone.
    fn http(&mut self) -> Option<&mut HttpDriver> {
        None
    }

    /// The MCP driver, for the checks of the MCP binding alone.
    fn mcp(&mut self) -> Option<&mut McpDriver> {
        None
    }
}
