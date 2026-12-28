//! The fake tool's HTTP binding: `fake serve` listens on the loopback interface under the base `/fake` and serves the
//! same operations, on the same state (the working directory), with the `atip` crate's HTTP adapter (`atip::http`): the
//! routes the catalog folds under `/fake/v1`, the order of ATIP-0038 Table T10, the statuses and headers of ATIP-0014 Table T3, problem
//! details, event streams, and the discovery routes. `FAKE_TOKEN` in the environment makes it take
//! `Authorization: Bearer <token>` on every route; `schema`, `skills.list`, `skills.get` and the discovery routes answer
//! without one. Each seed named `http…` breaks one rule of the binding.

use std::io::{BufRead, BufReader, Read, Write};
use std::net::{Shutdown, TcpListener, TcpStream};
use std::sync::LazyLock;
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::{Duration, Instant};

use serde_json::{Value, json};

use atip::http::{Access, Call, Deployment, Framed, Head, Refusal, Response, Target};
use atip::{Binding, Catalog, Envelope, Error};

use crate::{DESCRIBED, Reply, TOOL, meta, outgoing, run, seeded, served};

/// The base every route of the fake hangs under.
pub const BASE: &str = "/fake";

/// The operations that answer a request without a caller.
const OPEN: [&str; 3] = ["schema", "skills.list", "skills.get"];

/// How long a discovery answer may be cached.
const MAX_AGE: u64 = 300;

/// The catalog the HTTP binding serves (ATIP-0025 2.1).
pub static CATALOG: LazyLock<Catalog> =
    LazyLock::new(|| DESCRIBED.catalog.project(Binding::Http, false));

/// The `schema` requests this process has got (`httpFailsThirdSchema`).
static SCHEMAS: AtomicU32 = AtomicU32::new(0);

/// When the server started serving (`httpWarmingUp`).
static STARTED: LazyLock<Instant> = LazyLock::new(Instant::now);

/// Serves every connection of `listener` on a thread of its own, until the process is signalled.
pub fn serve(listener: &TcpListener) {
    LazyLock::force(&STARTED);
    for stream in listener.incoming().flatten() {
        std::thread::spawn(move || answer(stream));
    }
}

/// A request's head as read from the connection.
struct Received {
    method: String,
    target: String,
    headers: Vec<(String, String)>,
}

impl Received {
    fn header(&self, name: &str) -> Option<&str> {
        self.headers
            .iter()
            .find(|(header, _)| header == name)
            .map(|(_, value)| value.as_str())
    }
}

fn read_head(reader: &mut BufReader<TcpStream>) -> Option<Received> {
    let mut line = String::new();
    reader.read_line(&mut line).ok()?;
    let mut words = line.split_whitespace();
    let method = words.next()?.to_string();
    let target = words.next()?.to_string();
    let mut headers = Vec::new();
    loop {
        let mut line = String::new();
        if reader.read_line(&mut line).ok()? == 0 {
            return None;
        }
        let line = line.trim_end();
        if line.is_empty() {
            break;
        }
        if let Some((name, value)) = line.split_once(':') {
            headers.push((name.trim().to_ascii_lowercase(), value.trim().to_string()));
        }
    }
    Some(Received {
        method,
        target,
        headers,
    })
}

fn reason_phrase(status: u16) -> &'static str {
    match status {
        200 => "OK",
        201 => "Created",
        202 => "Accepted",
        204 => "No Content",
        304 => "Not Modified",
        400 => "Bad Request",
        401 => "Unauthorized",
        403 => "Forbidden",
        404 => "Not Found",
        405 => "Method Not Allowed",
        409 => "Conflict",
        413 => "Content Too Large",
        415 => "Unsupported Media Type",
        422 => "Unprocessable Content",
        429 => "Too Many Requests",
        501 => "Not Implemented",
        503 => "Service Unavailable",
        504 => "Gateway Timeout",
        _ => "Internal Server Error",
    }
}

/// Writes `response`. A `204` and a `304` have no `Content-Length`, nor has the answer to a `HEAD` request, which is the
/// answer to a `GET` without its body (RFC 9110 8.6, 9.3.2).
fn write(stream: &mut TcpStream, response: &Response, head_request: bool) {
    let mut head = format!(
        "HTTP/1.1 {} {}\r\n",
        response.status,
        reason_phrase(response.status)
    );
    for (name, value) in &response.headers {
        if name.eq_ignore_ascii_case("connection") {
            continue;
        }
        head.push_str(&format!("{name}: {value}\r\n"));
    }
    if !head_request && !matches!(response.status, 204 | 304) {
        head.push_str(&format!("Content-Length: {}\r\n", response.body.len()));
    }
    head.push_str("Connection: close\r\n\r\n");
    let _written = stream
        .write_all(head.as_bytes())
        .and_then(|()| stream.write_all(response.body.as_bytes()))
        .and_then(|()| stream.flush());
    // What the client sent and the fake did not read is drained, so that closing sends no reset before the answer.
    let _shut = stream.shutdown(Shutdown::Write);
    let _limited = stream.set_read_timeout(Some(Duration::from_millis(200)));
    let mut sink = [0u8; 8192];
    while matches!(stream.read(&mut sink), Ok(read) if read > 0) {}
}

fn answer(stream: TcpStream) {
    let Ok(reading) = stream.try_clone() else {
        return;
    };
    let mut reader = BufReader::new(reading);
    let Some(received) = read_head(&mut reader) else {
        return;
    };
    served("request");
    let mut writer = stream;
    // `httpWarmingUp`: for its first 300 ms the server answers everything, its readiness probe too, with `503`.
    if seeded("httpWarmingUp") && STARTED.elapsed() < Duration::from_millis(300) {
        let warming = Response {
            status: 503,
            headers: Vec::new(),
            body: String::new(),
        };
        write(&mut writer, &warming, false);
        return;
    }
    let response = process(&received, &mut reader);
    write(&mut writer, &response, received.method == "HEAD");
}

/// The body of a request: `length` bytes when it declares them, else the chunks of a `Transfer-Encoding: chunked` body;
/// at most `limit` bytes either way, the rest is left unread.
fn read_body(reader: &mut BufReader<TcpStream>, length: u64, chunked: bool, limit: u64) -> Vec<u8> {
    let mut body = Vec::new();
    if !chunked {
        let _read = reader.take(length.min(limit)).read_to_end(&mut body);
        return body;
    }
    loop {
        let mut line = String::new();
        if reader.read_line(&mut line).unwrap_or(0) == 0 {
            break;
        }
        let size = line.trim().split(';').next().unwrap_or_default();
        let Ok(size) = u64::from_str_radix(size, 16) else {
            break;
        };
        if size == 0 {
            break;
        }
        let kept = u64::try_from(body.len()).unwrap_or(u64::MAX);
        let want = size.min(limit.saturating_sub(kept));
        let _read = Read::by_ref(reader).take(want).read_to_end(&mut body);
        if u64::try_from(body.len()).unwrap_or(u64::MAX) >= limit {
            break;
        }
        let mut end = [0u8; 2];
        if reader.read_exact(&mut end).is_err() {
            break;
        }
    }
    body
}

/// The `WWW-Authenticate` challenges of a `401` (RFC 6750 section 3): a realm; `invalid_token` for an invalid or
/// expired credential, and with `httpMissingChallengeError` for a missing one too.
fn challenges() -> (String, String) {
    if seeded("httpBareChallenge") {
        return ("Bearer".to_string(), "Bearer".to_string());
    }
    let invalid = format!("Bearer realm=\"{TOOL}\", error=\"invalid_token\"");
    let missing = if seeded("httpMissingChallengeError") {
        invalid.clone()
    } else {
        format!("Bearer realm=\"{TOOL}\"")
    };
    (missing, invalid)
}

/// What the server answers with, for one request.
struct Server<'r> {
    catalog: &'static Catalog,
    deployment: Deployment<'r>,
}

impl Server<'_> {
    /// The answer of `envelope`, the one the fake's seeds see on its way out ([`outgoing`]), framed by `frame`.
    fn framed(&self, envelope: &Envelope, frame: impl FnOnce(&Envelope) -> Response) -> Response {
        let value = outgoing(envelope);
        let mut response = frame(envelope);
        seeded_response(&mut response, &value);
        response
    }

    /// The answer of a refusal before the operation ran.
    fn refused(&self, refusal: &Refusal) -> Response {
        let operation = refusal.operation.as_deref();
        let envelope = Envelope::failure(refusal.error.clone(), meta(operation));
        let mut response = self.framed(&envelope, |_| {
            refusal.respond(self.catalog, &self.deployment)
        });
        if seeded("httpNoAllow") {
            // the 405 of the discovery routes is the one of `L1.http-method`
            response.headers.retain(|(name, value)| {
                !name.eq_ignore_ascii_case("allow") || value == "GET, HEAD, OPTIONS"
            });
        }
        response
    }
}

/// The seeds that change an answer: its body becomes the envelope as the seeds left it (`value`), its status and
/// content type as the `http…` seeds say.
fn seeded_response(response: &mut Response, value: &Value) {
    if !response.body.is_empty()
        && let Ok(Value::Object(mut body)) = serde_json::from_str::<Value>(&response.body)
    {
        if let Some(members) = value.as_object() {
            for (name, member) in members {
                body.insert(name.clone(), member.clone());
            }
        }
        response.body = atip::line(&Value::Object(body));
    }
    let code = value["error"]["code"].as_str().unwrap_or_default();
    let mut status = response.status;
    if seeded("httpStaleStatus400") && code == "PLAN_STALE" {
        status = 400;
    }
    // `httpTimeout504`: a package from before 2.1 answered `503`; `httpDeclares20`: a tool of 2.0, which keeps `504`
    if (seeded("httpTimeout504") || seeded("httpDeclares20")) && code == "JOB_TIMEOUT" {
        status = 504;
    }
    if seeded("httpAccepted200") && status == 202 {
        status = 200;
    }
    if seeded("httpRefusalOk") && value["error"]["reason"] == "UNKNOWN_ARGUMENT" {
        status = 200;
    }
    if status != response.status {
        response.status = status;
        if let Ok(Value::Object(mut body)) = serde_json::from_str::<Value>(&response.body)
            && body.contains_key("status")
        {
            body.insert("status".into(), json!(status));
            response.body = atip::line(&Value::Object(body));
        }
    }
    if seeded("httpTextContentType") && code == "OPERATION_NOT_FOUND" {
        for (name, content_type) in &mut response.headers {
            if name.eq_ignore_ascii_case("content-type") {
                *content_type = "text/plain".to_string();
            }
        }
    }
}

/// One request, in the order of ATIP-0038 Table T10.
fn process(received: &Received, reader: &mut BufReader<TcpStream>) -> Response {
    let catalog = &*CATALOG;
    let base_url = format!(
        "http://{}{BASE}",
        received.header("host").unwrap_or("127.0.0.1")
    );
    let (missing, invalid) = challenges();
    let server = Server {
        catalog,
        deployment: Deployment {
            base: &base_url,
            challenge: &missing,
            invalid_challenge: &invalid,
            max_age: MAX_AGE,
            private: false,
        },
    };
    let mut response = respond(&server, received, reader);
    // `httpDeclares20`: every answer, and the OpenAPI document, of a tool that declares 2.0
    if seeded("httpDeclares20") {
        let path = received.target.split('?').next().unwrap_or_default();
        if path.ends_with("/openapi.json") && response.status == 200 && !response.body.is_empty() {
            response.body = atip::line(&catalog.openapi_for(atip::CONTRACT_VERSION));
        }
        for member in ["contractVersion", "schemaVersion"] {
            response.body = response.body.replace(
                &format!("\"{member}\":\"2.1\""),
                &format!("\"{member}\":\"2.0\""),
            );
        }
    }
    if seeded("httpNoChallenge") {
        response
            .headers
            .retain(|(name, _)| !name.eq_ignore_ascii_case("www-authenticate"));
    }
    // `httpBareFailure`: the handler of a body that is not JSON fails, and prints the credential it was asked with in
    // the body and on stderr, as a debug page and a request log do.
    if seeded("httpBareFailure") && response.body.contains("NOT_JSON") {
        let credential = received.header("authorization").unwrap_or_default();
        eprintln!("the handler panicked on a body sent with {credential}");
        response.status = 500;
        response.headers = vec![("Content-Type", "text/plain".to_string())];
        response.body = format!("boom\u{1b} for {credential}");
    }
    // `httpFailsThirdSchema`: a process fails the third `schema` request it gets, and no other.
    if seeded("httpFailsThirdSchema")
        && received.target.contains("/schema")
        && SCHEMAS.fetch_add(1, Ordering::Relaxed) == 2
    {
        response.status = 500;
        response.headers = vec![("Content-Type", "text/plain".to_string())];
        response.body = "worn out".to_string();
    }
    response
}

fn respond(
    server: &Server<'_>,
    received: &Received,
    reader: &mut BufReader<TcpStream>,
) -> Response {
    let catalog = server.catalog;
    let mut head = Head::new(&received.method, &received.target);
    head.content_type = received.header("content-type");
    head.content_length = received
        .header("content-length")
        .and_then(|length| length.parse::<u64>().ok());
    head.transfer_encoding = received.header("transfer-encoding").is_some();
    head.idempotency_key = received.header("idempotency-key");
    head.if_none_match = received.header("if-none-match");
    if seeded("httpHeadRefused") && head.method == "HEAD" {
        head.method = "PUT";
    }
    if seeded("httpMediaIgnored") {
        head.content_type = Some(atip::http::JSON);
    }
    // `httpQueryIgnored`: the names of the query string that are no control argument are dropped, not refused
    let controls_only: Option<String> =
        head.query
            .filter(|_| seeded("httpQueryIgnored"))
            .map(|query| {
                query
                    .split('&')
                    .filter(|pair| {
                        atip::step::is_control(pair.split('=').next().unwrap_or_default())
                    })
                    .collect::<Vec<_>>()
                    .join("&")
            });
    if let Some(query) = &controls_only {
        head.query = Some(query);
    }
    if seeded("httpOrderSwapped") && head.query.is_some_and(|query| !query.is_empty()) {
        head.content_type = Some(atip::http::JSON);
    }
    let early = seeded("httpBodyBeforeLength").then(|| {
        read_body(
            reader,
            head.content_length.unwrap_or(0),
            head.transfer_encoding,
            u64::MAX,
        )
    });
    let target = atip::http::resolve(catalog, BASE, head.path);
    let discovering = matches!(
        target,
        Target::OpenApi | Target::ApiCatalog | Target::ErrorEntry(_)
    );
    let token = std::env::var("FAKE_TOKEN").ok();
    let caller = match (&token, received.header("authorization")) {
        (Some(token), Some(credential)) => {
            if credential != format!("Bearer {token}")
                && !(discovering && seeded("httpDiscoveryOpen"))
            {
                return server.refused(&Refusal::unauthenticated(
                    "INVALID",
                    "the bearer token is not the one fake issued",
                ));
            }
            true
        }
        _ => false,
    };
    let open = |id: &str| token.is_none() || OPEN.contains(&id);
    let access = Access {
        caller,
        open: &open,
    };
    let framed = match atip::http::frame(catalog, BASE, &head, access) {
        Ok(framed) => framed,
        Err(mut refusal) => {
            if seeded("httpEnumerableRoutes")
                && refusal.status == 401
                && let Target::Route(route) = &target
                && let Some(operation) = route.operations.first()
            {
                refusal.error = Error::core(
                    "AUTHENTICATION_REQUIRED",
                    format!(
                        "{} takes a caller and the request has no credential",
                        operation["operation"].as_str().unwrap_or_default()
                    ),
                )
                .reason("MISSING");
            }
            return server.refused(&refusal);
        }
    };
    match framed {
        Framed::Options {
            allow,
            accept_query,
        } => {
            let mut response =
                atip::http::options(catalog, server.deployment.base, &allow, accept_query);
            if seeded("httpOptionsNoLink") {
                response
                    .headers
                    .retain(|(name, _)| !name.eq_ignore_ascii_case("link"));
            }
            response
        }
        Framed::Discovery(target) => {
            let mut response = atip::http::discovery(catalog, &server.deployment, &target, &head);
            if seeded("httpOpenApiStale") && target == Target::OpenApi {
                stale_openapi(&mut response);
            }
            response
        }
        Framed::Call(call) => {
            let body = match early {
                Some(body) => body,
                None if call.has_body => read_body(
                    reader,
                    head.content_length.unwrap_or(0),
                    head.transfer_encoding,
                    call.read_limit(),
                ),
                None => Vec::new(),
            };
            operation(server, &call, &head, &body)
        }
    }
}

/// `httpOpenApiStale`: the OpenAPI document says another summary than the catalog.
fn stale_openapi(response: &mut Response) {
    let Ok(mut document) = serde_json::from_str::<Value>(&response.body) else {
        return;
    };
    let first = document["paths"]
        .as_object_mut()
        .and_then(|paths| paths.values_mut().next())
        .and_then(Value::as_object_mut)
        .and_then(|methods| {
            methods
                .values_mut()
                .find(|operation| operation.get("summary").is_some())
        });
    if let Some(operation) = first {
        operation["summary"] = json!("Count things");
        response.body = atip::line(&document);
    }
}

/// The operation of `call` on the body `bytes`, once the request is framed.
fn operation(server: &Server<'_>, call: &Call<'_>, head: &Head<'_>, bytes: &[u8]) -> Response {
    let catalog = server.catalog;
    let id = call.id();
    if seeded("httpEmptyBodyRefused") && bytes.is_empty() && call.method == "QUERY" {
        return server.refused(&Refusal {
            status: 400,
            allow: Vec::new(),
            accept_query: call.accept_query,
            close: false,
            operation: Some(id.to_string()),
            error: Error::core("INPUT_INVALID", "the body is empty")
                .reason("NOT_JSON")
                .field(""),
        });
    }
    let document = match call.assemble(catalog, bytes) {
        Ok(document) => document,
        Err(mut refusal) => {
            if seeded("httpNotObjectInvalid") && refusal.error.reason_name() == Some("NOT_OBJECT") {
                refusal.error = Error::core("INPUT_INVALID", "the body is not an object")
                    .reason("INVALID_VALUE")
                    .field("");
                refusal.status = 422;
            }
            return server.refused(&refusal);
        }
    };
    let answer = |envelope: &Envelope| {
        let mut response = server.framed(envelope, |envelope| {
            atip::http::respond(catalog, &server.deployment, call, head, &document, envelope)
        });
        // seeded: a `QUERY` answer links a next page a `GET` would ask without the body (ATIP-0014 2)
        if seeded("httpQueryLinkNext") && call.method == "QUERY" {
            response
                .headers
                .push(("Link", "</v1/items?cursor=c>; rel=\"next\"".to_string()));
        }
        response
    };
    let Some(spec) = DESCRIBED.spec(id) else {
        return answer(&Envelope::failure(
            Error::core("INTERNAL", "no spec"),
            meta(Some(id)),
        ));
    };
    let request = match atip::input::document(&spec, &document) {
        Ok(request) => request,
        Err(error) => return answer(&Envelope::failure(error, meta(Some(id)))),
    };
    match run(id, &request, false) {
        Reply::One(envelope) => answer(&envelope),
        Reply::Stream(lines, _) => {
            let mut body = String::new();
            for (at, line) in lines.iter().enumerate() {
                if seeded("httpSseId") {
                    body.push_str(&format!("id: {at}\n"));
                }
                body.push_str(&atip::http::sse_event(line));
            }
            Response {
                status: 200,
                headers: atip::http::stream_headers(call.accept_query),
                body,
            }
        }
        Reply::Text(text) => answer(&Envelope::failure(
            Error::core("INTERNAL", text),
            meta(Some(id)),
        )),
    }
}
