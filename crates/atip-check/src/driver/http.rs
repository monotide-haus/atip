//! The HTTP driver (ATIP-0037, ATIP-0038, ATIP-0014 to ATIP-0017, ATIP-0022 1.1, ATIP-0025 2.1, ATIP-0046, ATIP-0049 to ATIP-0052; approaches/checker.md 3.4): the tool runs as a server, started by the fixture's
//! `serve` entry in a copy of the fixture state, one server per sequence, or one that the requests which change nothing
//! share (`pool`), and stopped with its process group; a request becomes the HTTP request ATIP-0037 Table T9 folds it into (its route under `/{surface}`, its
//! method, its query string, its `Idempotency-Key` and its JSON body), rendered from the catalog, with the credential
//! headers the fixture gives; the answer is the status, the headers and the body, an event stream read event by event,
//! with the paths the request changed as on the CLI.
//!
//! The fixture's `setup` requests are sent the same way to a server started in the template, so that every copy starts
//! from the state they built; their routes come from the tree that server answers. The checks of the HTTP binding alone
//! send requests the rendering never makes (another method, another media type, a query string, a body that is not
//! JSON, a `Content-Length` with no body, a missing or invalid credential) through [`HttpDriver::send_raw`].

use std::io::Read;
use std::net::TcpListener;
use std::path::Path;
use std::process::{Child, Stdio};
use std::rc::Rc;
use std::sync::{Arc, Mutex, PoisonError};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use serde_json::{Map, Value};

use atip::Catalog;

use super::pool::{Host, Left, Lent, Pool, Secrets, note_evidence, tail};
use super::{Answer, Driver, Request, State, Transport};
use crate::exec::{Call, RunError, Runner, Setting};
use crate::fixture::{Fixture, HttpServe};
use crate::platform;
use crate::progress;
use crate::report::Servers;
use crate::snapshot::changed;
use crate::wire::{self, Origin, Outgoing, Response, Until};

/// One request and what came back.
#[derive(Debug, Clone)]
pub struct Exchange {
    /// The request as it was sent.
    pub request: Outgoing,
    /// The response, as far as it was read; `None` when none arrived.
    pub response: Option<Response>,
    /// Why no response arrived.
    pub error: Option<String>,
    /// Whether the time limit ended the reading.
    pub timed_out: bool,
    /// Whether the request is the rendering of a request by ATIP-0037 Table T9 (`false` for the raw requests of the HTTP checks).
    pub rendered: bool,
    pub elapsed: Duration,
}

impl Exchange {
    /// `METHOD target -> status`, for a finding.
    pub fn rendering(&self) -> String {
        let status = self.response.as_ref().map_or_else(
            || "no response".to_string(),
            |response| response.status.to_string(),
        );
        format!(
            "{} {} -> {status}",
            self.request.method, self.request.target
        )
    }

    /// The status of the response.
    pub fn status(&self) -> Option<u16> {
        self.response.as_ref().map(|response| response.status)
    }
}

/// The four members an RFC 9457 problem body carries beside the envelope (ATIP-0015 1.1): the binding's framing,
/// not part of the envelope (ATIP-0025 1.1).
pub const PROBLEM_MEMBERS: [&str; 4] = ["type", "title", "status", "detail"];

/// The member RFC 9457 3.1.5 lets a server add to a problem body, framing as well.
const PROBLEM_INSTANCE: &str = "instance";

/// The JSON documents of a response: the body as one JSON value (a problem body without its [`PROBLEM_MEMBERS`] and
/// `instance`), or the `data` of each event of an event stream up to the first that is not JSON.
pub fn documents(response: &Response) -> Vec<Value> {
    if response.is_event_stream() {
        return wire::events(&response.body)
            .0
            .iter()
            .map_while(|event| {
                event
                    .data()
                    .and_then(|data| serde_json::from_str::<Value>(&data).ok())
            })
            .collect();
    }
    let Ok(mut body) = serde_json::from_slice::<Value>(&response.body) else {
        return Vec::new();
    };
    // a failure's body is problem details whatever its Content-Type says, which `L0.http-content-type` judges
    if (response.status >= 400
        || response.media_type().as_deref() == Some(atip::http::PROBLEM_JSON))
        && let Some(members) = body.as_object_mut()
    {
        for name in PROBLEM_MEMBERS.into_iter().chain([PROBLEM_INSTANCE]) {
            members.remove(name);
        }
    }
    vec![body]
}

/// Which credential a raw request presents.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Credential {
    /// The fixture's credential headers.
    Valid,
    /// None at all.
    Absent,
    /// The fixture's credential headers with `-invalid` added to each value: a credential the deployment never issued.
    Invalid,
}

/// A request the rendering of ATIP-0037 Table T9 never makes, for the checks of the HTTP binding alone.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Raw {
    pub method: String,
    /// The path under the base (`/v1/items`, `/v1/openapi.json`), with a query string when the check wants one.
    pub target: String,
    pub content_type: Option<String>,
    pub body: Vec<u8>,
    /// A `Content-Length` sent with no body behind it.
    pub declared: Option<u64>,
    /// The body goes chunked, with no `Content-Length`.
    pub chunked: bool,
    pub credential: Credential,
    /// A time limit shorter than the fixture's.
    pub limit: Option<Duration>,
    /// The operation the request stands for, for its findings.
    pub operation: Option<String>,
    /// Other headers (`Idempotency-Key`, `If-None-Match`).
    pub headers: Vec<(String, String)>,
}

impl Raw {
    /// `method` of `target` with no body, the valid credential, for `operation`.
    pub fn new(method: &str, target: impl Into<String>, operation: Option<&str>) -> Raw {
        Raw {
            method: method.to_string(),
            target: target.into(),
            content_type: None,
            body: Vec::new(),
            declared: None,
            chunked: false,
            credential: Credential::Valid,
            limit: None,
            operation: operation.map(str::to_string),
            headers: Vec::new(),
        }
    }

    /// The same request with `body` as `application/json`.
    #[must_use]
    pub fn json(mut self, body: impl Into<Vec<u8>>) -> Raw {
        self.content_type = Some(atip::http::JSON.to_string());
        self.body = body.into();
        self
    }
}

/// How the driver renders a request: the surface every route starts with, and the catalog that folds an operation into
/// its route (ATIP-0037 Table T9), once discovery has one.
#[derive(Debug, Clone, Default)]
struct Routes {
    surface: String,
    catalog: Option<Catalog>,
}

impl Routes {
    /// The catalog that routes requests, from what discovery read of `catalog`: an operation or collection whose own
    /// document was not read is routed by its entry in the tree, which holds every member a route folds from (`effect`,
    /// `on`, `parent`, `singleton`, and the actions of a collection).
    fn of(catalog: &Catalog) -> Catalog {
        let mut routing = catalog.clone();
        let documented = catalog
            .collections
            .values()
            .filter_map(|document| document["operations"].as_array())
            .flatten();
        for entry in catalog.entries().iter().chain(documented) {
            let id = entry["operation"].as_str().unwrap_or_default();
            if routing.operation(id).is_none() {
                let mut document = entry.clone();
                document["kind"] = Value::from("operation");
                routing.insert(document);
            }
        }
        for collection in catalog.tree["collections"].as_array().into_iter().flatten() {
            let name = collection["collection"].as_str().unwrap_or_default();
            if !routing.collections.contains_key(name) {
                let mut document = collection.clone();
                document["kind"] = Value::from("collection");
                document["operations"] = catalog
                    .entries()
                    .iter()
                    .filter(|entry| {
                        atip::id::split(entry["operation"].as_str().unwrap_or_default()).0
                            == Some(name)
                    })
                    .cloned()
                    .collect();
                routing.insert(document);
            }
        }
        routing
    }

    /// The rendering of `request` by ATIP-0037 Table T9 under `base`: its method, its target, its body and the
    /// `Idempotency-Key` header. An operation the catalog does not have (an unknown id, or one asked before discovery)
    /// goes to its words under `/{surface}`, by `GET` without arguments and `QUERY` with them; a request that names no
    /// operation goes to `/{surface}`.
    ///
    /// # Errors
    /// A step whose `id` or `parent` cannot be a path segment, which no client renders (ATIP-0037 4 step 1).
    fn render(&self, base: &str, request: &Request) -> Result<Rendered, String> {
        let surface = &self.surface;
        if request.operation.is_empty() {
            return Ok(Rendered::new("GET", format!("{base}/{surface}"), None));
        }
        let known = self
            .catalog
            .as_ref()
            .filter(|catalog| catalog.operation(&request.operation).is_some());
        let Some(catalog) = known else {
            let words: Vec<String> = atip::id::words(&request.operation)
                .map(atip::step::encode_component)
                .collect();
            let target = format!("{base}/{surface}/{}", words.join("/"));
            return Ok(if request.arguments.is_empty() {
                Rendered::new("GET", target, None)
            } else {
                Rendered::new(
                    "QUERY",
                    target,
                    Some(Value::Object(request.arguments.clone())),
                )
            });
        };
        let step = atip::Step::new(request.operation.clone(), request.arguments.clone());
        let rendered = step.to_http(catalog, base).map_err(|error| {
            format!("the request does not render to HTTP (ATIP-0037 4 step 1): {error}")
        })?;
        Ok(Rendered {
            method: rendered.method,
            target: rendered.path,
            body: rendered.body,
            idempotency_key: rendered.idempotency_key,
        })
    }

    /// Whether HTTP can carry `request` to its operation: it renders (ATIP-0037 4 step 1), its route takes the
    /// method it renders to (ATIP-0037 2.2: a route whose operation has no body argument takes no `QUERY`), and its
    /// `idempotencyKey`, which travels in a header, is a string (ATIP-0049 1.1).
    ///
    /// # Errors
    /// Why the binding cannot carry it.
    fn carries(&self, request: &Request) -> Result<(), String> {
        if request
            .arguments
            .get("idempotencyKey")
            .is_some_and(|key| !key.is_string())
        {
            return Err(
                "idempotencyKey travels in the Idempotency-Key header, which carries a string (ATIP-0049 1)"
                    .to_string(),
            );
        }
        let rendered = self.render("", request)?;
        let Some(catalog) = &self.catalog else {
            return Ok(());
        };
        let path = rendered.target.split('?').next().unwrap_or_default();
        if let atip::http::Target::Route(route) = atip::http::resolve(catalog, "", path) {
            let methods = route.methods(catalog);
            if !methods.contains(&rendered.method) {
                return Err(format!(
                    "it renders to {} {path}, whose route takes {} (ATIP-0037 2.2)",
                    rendered.method,
                    methods.join(", ")
                ));
            }
        }
        Ok(())
    }
}

/// A request as ATIP-0037 Table T9 renders it.
#[derive(Debug, Clone)]
struct Rendered {
    method: &'static str,
    target: String,
    body: Option<Value>,
    idempotency_key: Option<String>,
}

impl Rendered {
    fn new(method: &'static str, target: String, body: Option<Value>) -> Rendered {
        Rendered {
            method,
            target,
            body,
            idempotency_key: None,
        }
    }
}

/// A server of one sequence: the process, where it listens, what it wrote to stderr, and the readers of its output.
struct Server {
    child: Child,
    origin: Origin,
    errors: Arc<Mutex<Vec<u8>>>,
    readers: Vec<JoinHandle<()>>,
}

impl Drop for Server {
    /// The process group goes, with whatever the server started in it.
    fn drop(&mut self) {
        platform::kill_group(&self.child);
        let _killed = self.child.kill();
        let _reaped = self.child.wait();
        for reader in self.readers.drain(..) {
            let _joined = reader.join();
        }
    }
}

/// Whether a server answered `exchange` whole, without saying it failed (`5xx`) or has been asked too much (`429`).
fn answered(exchange: &Exchange) -> bool {
    let Some(response) = &exchange.response else {
        return false;
    };
    response.complete && response.status < 500 && response.status != 429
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

/// What every request of a run shares: the runner, the `serve` entry, the routes and the credential.
struct Context<'a> {
    runner: &'a Runner,
    serve: &'a HttpServe,
    routes: &'a Routes,
    probe: Option<&'a Request>,
    secrets: &'a Secrets,
}

impl Context<'_> {
    /// The credential headers `credential` asks for.
    fn credential(&self, credential: Credential) -> Vec<(String, String)> {
        match credential {
            Credential::Absent => Vec::new(),
            Credential::Valid => self
                .serve
                .credentials
                .iter()
                .map(|(name, value)| (name.clone(), value.clone()))
                .collect(),
            Credential::Invalid => self
                .serve
                .credentials
                .iter()
                .map(|(name, value)| (name.clone(), format!("{value}-invalid")))
                .collect(),
        }
    }

    /// The rendering of `request` by ATIP-0037 Table T9 under `origin`, with the valid credential.
    ///
    /// # Errors
    /// Why the request does not render ([`Routes::render`]).
    fn outgoing(&self, origin: &Origin, request: &Request) -> Result<Outgoing, String> {
        let rendered = self.routes.render(&origin.base, request)?;
        let mut headers = Vec::new();
        if rendered.body.is_some() {
            headers.push(("Content-Type".to_string(), atip::http::JSON.to_string()));
        }
        if let Some(key) = rendered.idempotency_key {
            headers.push(("Idempotency-Key".to_string(), key));
        }
        headers.extend(self.credential(Credential::Valid));
        Ok(Outgoing {
            method: rendered.method.to_string(),
            target: rendered.target,
            headers,
            body: rendered
                .body
                .map_or_default(|body| body.to_string().into_bytes()),
            declared: None,
            chunked: false,
        })
    }

    /// Sends `request` to `server` within `limit`, or says why it was not sent.
    fn send_request(&self, server: &Server, request: &Request, until: Until) -> Exchange {
        let _wait = progress::request(atip::Binding::Http, &request.operation, &request.arguments);
        match self.outgoing(&server.origin, request) {
            Ok(outgoing) => self.exchange(server, outgoing, self.runner.timeout(), until, true),
            Err(why) => Exchange {
                request: Outgoing {
                    method: String::new(),
                    target: String::new(),
                    headers: Vec::new(),
                    body: Vec::new(),
                    declared: None,
                    chunked: false,
                },
                response: None,
                error: Some(why),
                timed_out: false,
                rendered: true,
                elapsed: Duration::ZERO,
            },
        }
    }

    /// Sends `outgoing` to `server` within `limit`.
    fn exchange(
        &self,
        server: &Server,
        outgoing: Outgoing,
        limit: Duration,
        until: Until,
        rendered: bool,
    ) -> Exchange {
        let started = Instant::now();
        let sent = wire::send(&server.origin, &outgoing, limit, until);
        let elapsed = started.elapsed();
        let (response, error) = match sent {
            Ok(response) => (Some(response), None),
            Err(error) => (None, Some(error)),
        };
        let timed_out =
            elapsed >= limit && response.as_ref().is_none_or(|response| !response.complete);
        Exchange {
            request: outgoing,
            response,
            error,
            timed_out,
            rendered,
            elapsed,
        }
    }

    /// The answer of an exchange for the request `operation` with `arguments`.
    fn answer(
        operation: Option<String>,
        arguments: Map<String, Value>,
        exchange: Exchange,
        sequence: usize,
    ) -> Answer {
        let documents = exchange.response.as_ref().map_or_default(documents);
        Answer {
            operation,
            arguments,
            batch: None,
            documents,
            transport: Transport::Http(Box::new(exchange)),
            changes: Vec::new(),
            remote_after: None,
            evidence: String::new(),
            later: None,
            sequence,
            context: None,
        }
    }

    /// Sends `raw` to `server` of sequence `number`, as [`Host::send_in`] does a request.
    fn raw_in(
        &self,
        server: &Server,
        number: usize,
        raw: &Raw,
        measured: bool,
        lent: bool,
    ) -> Result<(Answer, Left), RunError> {
        let mut headers: Vec<(String, String)> = raw
            .content_type
            .iter()
            .map(|media| ("Content-Type".to_string(), media.clone()))
            .collect();
        headers.extend(raw.headers.iter().cloned());
        headers.extend(self.credential(raw.credential));
        let outgoing = Outgoing {
            method: raw.method.clone(),
            target: format!("{}{}", server.origin.base, raw.target),
            headers,
            body: raw.body.clone(),
            declared: raw.declared,
            chunked: raw.chunked,
        };
        let before = if measured {
            Some(self.runner.snapshot(number)?)
        } else {
            None
        };
        let limit = raw.limit.unwrap_or_else(|| self.runner.timeout());
        let arguments = serde_json::from_slice::<Value>(&raw.body)
            .ok()
            .and_then(|body| body.as_object().cloned())
            .unwrap_or_default();
        let operation = raw.operation.as_deref().unwrap_or_default();
        let wait = progress::request(atip::Binding::Http, operation, &arguments);
        let exchange = self.exchange(server, outgoing, limit, Until::End, false);
        drop(wait);
        let mut left = Left {
            answered: answered(&exchange),
            unchanged: true,
        };
        let mut answer = Self::answer(raw.operation.clone(), arguments, exchange, number);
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

    /// Starts the server in the sequence at `root`: the binary with `serve.argv`, the fixture's variables (not in the
    /// empty state), `serve.env` and `env`; ready once its base URL is known and a `GET` of `serve.ready` answers with a
    /// status below `500`.
    fn start(
        &self,
        root: &Path,
        env: &[(String, String)],
        empty: bool,
    ) -> Result<Server, RunError> {
        let _wait = progress::server(atip::Binding::Http);
        let serve = self.serve;
        let wants_port = serve
            .url
            .as_deref()
            .is_some_and(|url| url.contains("{port}"))
            || serve.argv.iter().any(|arg| arg.contains("{port}"))
            || serve.env.values().any(|value| value.contains("{port}"));
        let port = if wants_port {
            TcpListener::bind("127.0.0.1:0")
                .and_then(|listener| listener.local_addr())
                .map(|address| address.port().to_string())
                .map_err(|error| RunError::Scratch(format!("no free port: {error}")))?
        } else {
            String::new()
        };
        let fill = |text: &str| text.replace("{port}", &port);
        let mut call = Call::new(serve.argv.iter().map(|arg| fill(arg)));
        call.env = serve
            .env
            .iter()
            .map(|(name, value)| (name.clone(), fill(value)))
            .chain(env.iter().cloned())
            .collect();
        call.empty = empty;
        let mut command = self.runner.command(&call, root);
        command.stdout(Stdio::piped());
        let mut child = crate::exec::spawn(&mut command)
            .map_err(|error| RunError::Spawn(format!("the server: {error}")))?;
        let printed = Arc::new(Mutex::new(Vec::new()));
        let errors = Arc::new(Mutex::new(Vec::new()));
        let mut readers = Vec::new();
        if let Some(stdout) = child.stdout.take() {
            readers.push(collect(stdout, Arc::clone(&printed)));
        }
        if let Some(stderr) = child.stderr.take() {
            readers.push(collect(stderr, Arc::clone(&errors)));
        }
        let mut server = Server {
            child,
            origin: Origin {
                authority: String::new(),
                base: String::new(),
            },
            errors: Arc::clone(&errors),
            readers,
        };
        let started = Instant::now();
        let limit = self.runner.timeout();
        let mut origin = serve
            .url
            .as_deref()
            .and_then(|url| Origin::parse(&fill(url)));
        let mut failing = None;
        loop {
            if origin.is_none() {
                let text = String::from_utf8_lossy(
                    &printed.lock().unwrap_or_else(PoisonError::into_inner),
                )
                .into_owned();
                origin = Origin::find(&text);
            }
            if let Some(found) = &origin {
                let probe = Outgoing {
                    method: "GET".to_string(),
                    target: format!("{}{}", found.base, serve.ready_path()),
                    headers: Vec::new(),
                    body: Vec::new(),
                    declared: None,
                    chunked: false,
                };
                let left = limit
                    .saturating_sub(started.elapsed())
                    .min(Duration::from_secs(2));
                match wire::send(
                    found,
                    &probe,
                    left.max(Duration::from_millis(50)),
                    Until::End,
                ) {
                    // A server that answers this with a failure of its own is not ready yet.
                    Ok(response) if response.status >= 500 => failing = Some(response.status),
                    Ok(_) => {
                        server.origin = found.clone();
                        return Ok(server);
                    }
                    Err(_) => {}
                }
            }
            if let Ok(Some(status)) = server.child.try_wait() {
                return Err(RunError::Spawn(format!(
                    "the server ended ({status}) before it was ready: {}",
                    tail(&errors, self.secrets)
                )));
            }
            if started.elapsed() >= limit {
                let waited = match failing {
                    Some(status) => {
                        format!("its GET {} still answered {status}", serve.ready_path())
                    }
                    None if origin.is_some() => {
                        format!("its GET {} answered nothing", serve.ready_path())
                    }
                    None => "it printed no http:// URL".to_string(),
                };
                return Err(RunError::Spawn(format!(
                    "the server was not ready within {} s: {waited}: {}",
                    limit.as_secs(),
                    tail(&errors, self.secrets)
                )));
            }
            thread::sleep(Duration::from_millis(25));
        }
    }

    fn running(server: &mut Server) -> bool {
        matches!(server.child.try_wait(), Ok(None))
    }

    fn effect(&self, operation: &str) -> Option<&str> {
        self.routes
            .catalog
            .as_ref()
            .and_then(|catalog| catalog.operation(operation))
            .and_then(|document| document["effect"].as_str())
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
        let until = if request.served {
            Until::FirstEvent
        } else {
            Until::End
        };
        let exchange = self.send_request(server, request, until);
        let mut left = Left {
            answered: answered(&exchange),
            unchanged: true,
        };
        let operation = (!request.operation.is_empty()).then(|| request.operation.clone());
        let mut answer = Self::answer(operation, request.arguments.clone(), exchange, number);
        if let Some(before) = before {
            // The empty state is measured whatever the answer, as on the CLI: `schema` writes nothing (ATIP-0022 2.1).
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
                let probed = self.send_request(server, probe, Until::End);
                answer.remote_after = probed
                    .response
                    .as_ref()
                    .and_then(|response| serde_json::from_slice::<Value>(&response.body).ok())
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

/// The HTTP driver over one binary and one fixture.
pub struct HttpDriver {
    runner: Runner,
    serve: HttpServe,
    routes: Routes,
    probe: Option<Request>,
    secrets: Secrets,
    pool: Pool<Server>,
}

impl std::fmt::Debug for HttpDriver {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("HttpDriver")
            .field("servers", &self.pool)
            .finish_non_exhaustive()
    }
}

impl Drop for HttpDriver {
    /// Every server is stopped before the runner removes the copies they run in.
    fn drop(&mut self) {
        self.pool.clear();
    }
}

impl HttpDriver {
    /// The driver of `bin`: runs the fixture's `prepare` programs into the template, then its `setup` requests through a
    /// server started there, with up to `jobs` sequences at once.
    ///
    /// # Errors
    /// When the fixture has no `serve` entry, a `prepare` program or a `setup` request fails, the server cannot be
    /// started, or the scratch space cannot be made.
    pub fn new(bin: &Path, fixture: &Fixture, jobs: usize) -> Result<Self, RunError> {
        let serve = fixture.serve.http.clone().ok_or_else(|| {
            RunError::Fixture(
                "the HTTP binding starts the tool as a server: the fixture needs a serve.http entry"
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
        // A URL with no `{port}` is one address for every server: one runs at a time.
        let lone = serve
            .url
            .as_deref()
            .is_some_and(|url| !url.contains("{port}"));
        let jobs = if lone { 1 } else { jobs };
        let mut runner = Runner::new(bin, &setting)?.with_jobs(jobs);
        let mut routes = Routes {
            surface: serve.surface.clone(),
            catalog: None,
        };
        let pool = Pool::new(lone);
        let env = fixture.env.iter().map(|entry| &entry.1);
        let secrets = Secrets::of(serve.credentials.values(), env.chain(serve.env.values()));
        if !fixture.setup.is_empty() {
            let template = runner.template_root().to_path_buf();
            let mut context = Context {
                runner: &runner,
                serve: &serve,
                routes: &routes,
                probe: None,
                secrets: &secrets,
            };
            let server = pool.start(&context, &template, &[], false)?;
            // The routes of the setup requests fold from the tree the server answers (ATIP-0037 4).
            let schema = |arguments: Map<String, Value>| {
                let request = Request::new("schema", arguments);
                let exchange = context.send_request(&server, &request, Until::End);
                Context::answer(None, Map::new(), exchange, 0)
            };
            let tree = schema(Map::new());
            let found = tree
                .envelope()
                .filter(|envelope| envelope["ok"] == true)
                .map(|envelope| {
                    let mut catalog = Catalog::from_answers([envelope]);
                    // A tree that leaves a collection's operations out breaks ATIP-0022 3.1 over HTTP, which is the
                    // check's to find: the setup requests are then routed from the collection documents.
                    let left_out: Vec<String> = catalog
                        .collection_names()
                        .into_iter()
                        .filter(|name| {
                            !catalog
                                .operation_ids()
                                .iter()
                                .any(|id| atip::id::split(id).0 == Some(name))
                        })
                        .map(str::to_string)
                        .collect();
                    for name in left_out {
                        let arguments = Map::from_iter([("collection".to_string(), name.into())]);
                        if let Some(document) = schema(arguments).envelope() {
                            catalog.insert(document["data"].clone());
                        }
                    }
                    Routes::of(&catalog)
                });
            let setup_routes = Routes {
                surface: serve.surface.clone(),
                catalog: found,
            };
            context.routes = &setup_routes;
            for invocation in &fixture.setup {
                let request = Request::step(&invocation.step());
                let exchange = context.send_request(&server, &request, Until::End);
                let answer =
                    Context::answer(Some(request.operation), request.arguments, exchange, 0);
                if !answer.succeeded() {
                    return Err(RunError::Setup(format!(
                        "the setup request {} answered {}",
                        answer.describe(),
                        answer.outcome_words()
                    )));
                }
            }
            drop(server);
            routes = setup_routes;
            runner.retake_template()?;
        }
        Ok(Self {
            runner,
            serve,
            routes,
            probe: fixture
                .probe
                .as_ref()
                .map(|probe| Request::step(&probe.step())),
            secrets,
            pool,
        })
    }

    fn context(&self) -> Context<'_> {
        Context {
            runner: &self.runner,
            serve: &self.serve,
            routes: &self.routes,
            probe: self.probe.as_ref(),
            secrets: &self.secrets,
        }
    }

    /// The surface every route starts with.
    pub fn surface(&self) -> &str {
        &self.routes.surface
    }

    /// The method and the path under the base (with its query string) `request` renders to by ATIP-0037 Table T9.
    ///
    /// # Errors
    /// Why the request does not render.
    pub fn route(&self, request: &Request) -> Result<(String, String), String> {
        self.routes
            .render("", request)
            .map(|rendered| (rendered.method.to_string(), rendered.target))
    }

    /// The fixture's time limit of one request.
    pub fn timeout(&self) -> Duration {
        self.runner.timeout()
    }

    /// Whether the fixture gives the headers of a credential.
    pub fn has_credentials(&self) -> bool {
        !self.serve.credentials.is_empty()
    }

    /// The operations that answer a request without a caller, as the fixture says.
    pub fn open(&self) -> &[String] {
        &self.serve.open
    }

    /// The bound on a request body the fixture gives for a tool that answers no operation document.
    pub fn max_bytes(&self) -> Option<u64> {
        self.serve.max_bytes
    }

    /// The server of the interface mode's shared sequence, started at the first request that needs it.
    fn shared_server(&mut self) -> Result<usize, RunError> {
        let (number, root, _) = self.runner.shared_sequence()?;
        self.pool.share(&self.context(), number, &root)?;
        Ok(number)
    }

    /// Sends `raw` in `state` (a copy of its own or one no request changed, or the shared one): the request the rendering
    /// never makes, as it is.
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
        // A `Content-Length` with no body behind it may leave the server waiting for the body: it has one to itself.
        if raw.declared.is_none()
            && raw
                .operation
                .as_deref()
                .is_none_or(|operation| context.reads(operation))
        {
            let safe = matches!(raw.method.as_str(), "GET" | "HEAD" | "OPTIONS" | "QUERY");
            return self
                .pool
                .lend(&context, false, false, |server, number| {
                    let (answer, left) = context.raw_in(server, number, raw, true, true)?;
                    let lent = Lent::after(&answer, left, safe);
                    Ok((answer, lent))
                })
                .map(Rc::new);
        }
        let (number, server) = self.pool.open(&context, &[], false, false)?;
        let (answer, _) = context.raw_in(&server, number, raw, true, false)?;
        self.pool.hold(number, server);
        Ok(Rc::new(answer))
    }
}

impl Driver for HttpDriver {
    fn binding(&self) -> atip::Binding {
        atip::Binding::Http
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

    /// ATIP-0014 Table T3 on HTTP (ATIP-0014 3): a success is `200` or `202`, a failure `4xx` or `5xx`. Which status within
    /// the class is `L0.http-status`'s and `L2.http-accepted`'s; an event stream's `200` is `L2.http-sse`'s.
    fn outcome_problems(&self, answer: &Answer) -> Vec<String> {
        let Some(response) = answer
            .http()
            .and_then(|exchange| exchange.response.as_ref())
        else {
            return Vec::new();
        };
        if response.is_event_stream() {
            return Vec::new();
        }
        let Some(ok) = answer.ok() else {
            return Vec::new();
        };
        let status = response.status;
        let success = matches!(status, 200..=202);
        let failure = (400..600).contains(&status);
        if ok && !success {
            vec![format!(
                "status {status} with ok: ATIP-0014 Table T3 makes a success 200, 201 for a create, or 202 for accepted work"
            )]
        } else if !ok && !failure {
            vec![format!(
                "status {status} with {}: ATIP-0014 Table T3 makes a failure a 4xx or 5xx status",
                answer.outcome_words()
            )]
        } else {
            Vec::new()
        }
    }

    fn set_catalog(&mut self, catalog: &Catalog) {
        self.routes.catalog = Some(Routes::of(catalog));
    }

    fn carries(&self, request: &Request) -> Result<(), String> {
        self.routes.carries(request)
    }

    fn http(&mut self) -> Option<&mut HttpDriver> {
        Some(self)
    }
}

#[cfg(test)]
mod tests {
    use super::documents;
    use crate::wire::Response;

    fn response(content_type: &str, body: &str) -> Response {
        Response {
            status: 200,
            headers: vec![("content-type".into(), content_type.into())],
            body: body.as_bytes().to_vec(),
            complete: true,
        }
    }

    #[test]
    fn a_body_is_one_document_and_an_event_stream_one_per_event() {
        assert_eq!(
            documents(&response("application/json", r#"{"ok":true}"#)).len(),
            1
        );
        assert!(documents(&response("application/json", "{} {}")).is_empty());
        let stream =
            "event: start\ndata: {\"type\":\"start\"}\n\nevent: end\ndata: {\"type\":\"end\"}\n\n";
        assert_eq!(documents(&response("text/event-stream", stream)).len(), 2);
    }

    #[test]
    fn a_problem_body_is_read_without_its_problem_members() {
        let mut refused = response(
            "application/problem+json",
            r#"{"type":"/v1/schema/errors/X","title":"X","status":404,"detail":"d","instance":"/v1/items/a","ok":false,"error":{"code":"X"}}"#,
        );
        refused.status = 404;
        assert_eq!(
            documents(&refused),
            [serde_json::json!({"ok": false, "error": {"code": "X"}})]
        );
    }
}
