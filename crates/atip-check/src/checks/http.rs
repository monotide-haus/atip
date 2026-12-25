//! The checks of the HTTP binding alone (ATIP-0037, ATIP-0038, ATIP-0014 to ATIP-0017, ATIP-0022 1.1, ATIP-0025 2.1, ATIP-0046, ATIP-0049 to ATIP-0052): what a route, a method, a media type, a credential, a
//! status and an event stream add to the core. The requests the rendering of ATIP-0037 Table T9 never makes (another method,
//! another media type, a query string, a body that is not JSON or too long, a missing or invalid credential, two of
//! those at once) go through [`HttpDriver::send_raw`]; the statuses, the media types, the headers and the event streams
//! of every answer of the run are judged by [`judge`].
//!
//! [`HttpDriver::send_raw`]: crate::driver::HttpDriver::send_raw

use std::collections::BTreeSet;
use std::rc::Rc;
use std::time::Duration;

use serde_json::{Map, Value, json};

use atip::http::Target;

use super::{Ctx, Res};
use crate::driver::http::{Credential, PROBLEM_MEMBERS, Raw};
use crate::driver::{Answer, Request, State};
use crate::report::{CheckResult, Detail};
use crate::wire;

/// How long a request whose `Content-Length` is over `input.maxBytes` waits for its answer with no body sent.
const BEFORE_THE_BODY: Duration = Duration::from_secs(5);

/// A path under the surface that no catalog routes (ATIP-0018 1.1 grammar, so only the route decides).
const UNKNOWN: &str = "nosuch-xyz";

/// The routes every raw request starts from: the probe's own route, and a route that takes a JSON body (the probe's
/// `QUERY` when its route takes one, else `QUERY` of `schema`), each with a valid credential.
struct Probe {
    operation: String,
    /// The probe's route under the base, without a query string.
    target: String,
    /// The method, route and operation of the request with a body.
    body_method: String,
    body_target: String,
    body_operation: String,
}

impl Probe {
    /// `GET` of the probe's route.
    fn get(&self) -> Raw {
        Raw::new("GET", self.target.clone(), Some(&self.operation))
    }

    /// The request with a body, `body` as `application/json`.
    fn with_body(&self, body: impl Into<Vec<u8>>) -> Raw {
        Raw::new(
            &self.body_method,
            self.body_target.clone(),
            Some(&self.body_operation),
        )
        .json(body)
    }
}

/// Which single faults the server answered as ATIP-0038 Table T10 says: the order of two faults is judged only where each one
/// alone was (`L0.http-order` owns the order, not the steps).
#[derive(Debug, Default)]
struct Singles {
    method: bool,
    media: bool,
    query: bool,
    credential: bool,
    caller: bool,
    size: bool,
    not_json: bool,
}

/// The state the raw requests of a run use: the shared copy in interface mode, a fresh one in a deep run.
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
    let answer = ctx.http().send_raw(raw, state)?;
    ctx.seen(&answer);
    Ok(answer)
}

fn status(answer: &Answer) -> Option<u16> {
    answer
        .http()
        .and_then(crate::driver::http::Exchange::status)
}

fn header<'a>(answer: &'a Answer, name: &str) -> Option<&'a str> {
    answer
        .http()
        .and_then(|exchange| exchange.response.as_ref())
        .and_then(|response| response.header(name))
}

/// The methods of a comma-separated header value (`Allow`), as a set.
fn method_set(value: &str) -> BTreeSet<String> {
    value
        .split(',')
        .map(|method| method.trim().to_string())
        .filter(|method| !method.is_empty())
        .collect()
}

/// The methods the route of `target` takes (ATIP-0037 2), when the catalog holds the documents of its operations:
/// a route folded from tree entries alone does not know their arguments.
fn route_methods(ctx: &Ctx<'_>, target: &str) -> Option<BTreeSet<String>> {
    let catalog = ctx.catalog.as_ref()?;
    let path = target.split('?').next().unwrap_or(target);
    match atip::http::resolve(catalog, "", path) {
        Target::Route(route)
            if route
                .operations
                .iter()
                .all(|operation| operation.get("input").is_some()) =>
        {
            Some(
                route
                    .methods(catalog)
                    .into_iter()
                    .map(str::to_string)
                    .collect(),
            )
        }
        _ => None,
    }
}

/// What keeps `answer` from being the refusal of ATIP-0038 Table T10 with `want_status`, `code`, one of `reasons` (none: no
/// reason) and, for a framing failure, `field` `""`.
fn refusal_problems(
    answer: &Answer,
    want_status: u16,
    code: &str,
    reasons: &[&str],
) -> Vec<String> {
    let mut out = Vec::new();
    let got = status(answer);
    if got != Some(want_status) {
        out.push(format!(
            "{} answered {} with status {}, not {want_status}",
            answer.rendering(),
            answer.outcome_words(),
            got.map_or_else(|| "none".to_string(), |status| status.to_string())
        ));
        return out;
    }
    if answer.code() != Some(code) || !answer.refused() {
        out.push(format!(
            "{} answered {}, not a refusal with {code}",
            answer.rendering(),
            answer.outcome_words()
        ));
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
    if matches!(code, "INPUT_INVALID" | "INPUT_TOO_LARGE")
        && answer.reason() != Some("SYNTAX")
        && answer.field() != Some("")
    {
        out.push(format!(
            "{} names field {:?}, not \"\": a framing failure names the request as a whole",
            answer.rendering(),
            answer.field()
        ));
    }
    out
}

/// What `meta` of a refusal says wrong of how far ATIP-0038 Table T10 got (ATIP-0038 1.1): a refusal of steps 1 to 5 (the
/// credential, the route, the caller, the method) carries no operation and `meta.schemaVersion` `1.0`; from step 6 on
/// it carries the operation the route and method selected and the `schemaVersion` of its output.
fn meta_problems(ctx: &Ctx<'_>, answer: &Answer) -> Vec<String> {
    let (Some(envelope), Some(catalog)) = (answer.envelope(), ctx.catalog.as_ref()) else {
        return Vec::new();
    };
    if envelope["ok"] == true {
        return Vec::new();
    }
    let code = envelope["error"]["code"].as_str().unwrap_or_default();
    let before = matches!(status(answer), Some(401 | 405))
        || matches!(code, "OPERATION_NOT_FOUND" | "OPERATION_REQUIRED");
    let (operation, version) = if before {
        (None, "1.0")
    } else {
        match answer.operation.as_deref() {
            // the minor is what the tool declares (ATIP-0004 2.4), which its documents need not show
            Some(id @ "schema") => (Some(id), ctx.minor()),
            Some(id) => (Some(id), catalog.schema_version(id)),
            None => return Vec::new(),
        }
    };
    let meta = &envelope["meta"];
    let mut out = Vec::new();
    if meta["operation"].as_str() != operation {
        out.push(format!(
            "{} answered meta.operation {}, not {}",
            answer.rendering(),
            meta["operation"],
            operation.map_or_else(|| "absent".to_string(), |id| format!("{id:?}"))
        ));
    }
    if meta["schemaVersion"] != version {
        out.push(format!(
            "{} answered meta.schemaVersion {}, not {version:?}",
            answer.rendering(),
            meta["schemaVersion"]
        ));
    }
    out
}

/// Fails `id` for each of `problems` and of [`meta_problems`]; `true` when there are none.
fn expect(ctx: &mut Ctx<'_>, id: &'static str, answer: &Answer, mut problems: Vec<String>) -> bool {
    problems.extend(meta_problems(ctx, answer));
    let held = problems.is_empty();
    for problem in problems {
        ctx.fail_at(id, answer, problem);
    }
    ctx.judged(id);
    held
}

/// The probe's routes, or `unprovided` for each of `ids` without one (an L0 tool with no `schema` and a fixture with no
/// probe, or a probe that does not render).
fn probe(ctx: &mut Ctx<'_>, ids: &[&'static str]) -> Option<Probe> {
    let found = ctx.probe().map(|request| {
        let route = ctx.http().route(&request);
        (request, route)
    });
    let why = match found {
        Some((request, Ok((_, target)))) => {
            let target = target.split('?').next().unwrap_or(&target).to_string();
            let takes_query = route_methods(ctx, &target).is_none_or(|methods| methods.contains("QUERY"));
            let surface = ctx.http().surface().to_string();
            let (body_target, body_operation) = if takes_query || ctx.catalog.is_none() {
                (target.clone(), request.operation.clone())
            } else {
                (format!("/{surface}/schema"), "schema".to_string())
            };
            return Some(Probe {
                operation: request.operation,
                target,
                body_method: "QUERY".to_string(),
                body_target,
                body_operation,
            });
        }
        Some((_, Err(why))) => format!("the probe does not render to HTTP: {why}"),
        None => "the fixture names no probe and the tool answers no schema: no route to send the request to"
            .to_string(),
    };
    for id in ids {
        if ctx.runs(id) {
            ctx.unprovided(id, Detail::new("missing-fixture-entry", why.clone()));
        }
    }
    None
}

/// The checks that send raw requests, run before the core checks.
pub fn run(ctx: &mut Ctx<'_>) -> Res<()> {
    let Some(probe) = probe(
        ctx,
        &[
            "L0.http-method",
            "L1.http-method",
            "L0.http-media-type",
            "L0.http-query",
            "L0.http-body",
            "L0.http-authentication",
            "L1.http-authentication",
            "L0.http-too-large",
            "L0.http-order",
        ],
    ) else {
        return Ok(());
    };
    let mut singles = Singles::default();
    if ctx.begins_any(&["L0.http-method", "L1.http-method"]) {
        singles.method = method(ctx, &probe)?;
    }
    if ctx.begins("L0.http-media-type") {
        singles.media = media_type(ctx, &probe)?;
    }
    if ctx.begins("L0.http-query") {
        singles.query = query(ctx, &probe)?;
    }
    if ctx.begins("L0.http-body") {
        singles.not_json = body(ctx, &probe)?;
    }
    if ctx.begins_any(&["L0.http-authentication", "L1.http-authentication"]) {
        (singles.credential, singles.caller) = authentication(ctx, &probe)?;
    }
    let max = ctx
        .op(&probe.body_operation)
        .and_then(|op| op["input"]["maxBytes"].as_u64())
        .or_else(|| ctx.http().max_bytes());
    if ctx.begins("L0.http-too-large") {
        singles.size = too_large(ctx, &probe, max)?;
    }
    if ctx.begins("L0.http-order") {
        order(ctx, &probe, max, &singles)?;
    }
    if ctx.begins("L1.http-request") {
        request(ctx)?;
    }
    Ok(())
}

/// The checks that need the whole catalog, run after the core checks.
pub fn run_after(ctx: &mut Ctx<'_>) -> Res<()> {
    if ctx.begins("L1.http-method") {
        query_links(ctx)?;
    }
    if ctx.begins("L1.http-openapi") {
        openapi(ctx)?;
    }
    if ctx.begins("L1.generator-schemas") {
        generator_schemas(ctx);
    }
    if ctx.begins("L2.http-accepted")
        && !ctx
            .operation_ids()
            .iter()
            .any(|id| ctx.op(id).is_some_and(|op| op["async"].is_object()))
    {
        ctx.set("L2.http-accepted", CheckResult::Unsupported);
    }
    if ctx.begins("L2.http-sse") {
        let streams = ctx.operation_ids().iter().any(|id| {
            ctx.op(id).is_some_and(|op| {
                op["outputs"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .any(|output| output["kind"] == "stream")
            })
        });
        if !streams {
            ctx.set("L2.http-sse", CheckResult::Unsupported);
        }
    }
    Ok(())
}

/// What is wrong with the `Allow` of `answer` when the route takes `want` (none: the documents are not known, so only
/// that `Allow` is there and lacks `refused`).
fn allow_problems(answer: &Answer, want: Option<&BTreeSet<String>>, refused: &str) -> Vec<String> {
    let Some(allowed) = header(answer, "allow").map(method_set) else {
        return vec![format!("{} answered without Allow", answer.rendering())];
    };
    match want {
        Some(want) if allowed != *want => vec![format!(
            "{} answered Allow {allowed:?}, not the methods the route takes {want:?}",
            answer.rendering()
        )],
        None if allowed.contains(refused) => vec![format!(
            "{} answered Allow {allowed:?}, which names the method it refused",
            answer.rendering()
        )],
        _ => Vec::new(),
    }
}

/// `L0.http-method`: a method no operation of the route takes is `405` with `Allow` the methods it takes,
/// `INPUT_INVALID` reason `SYNTAX` at `""` (ATIP-0038 Table T10 step 4); `OPTIONS` is `204` with `Allow` and `Accept-Query`
/// when the route takes `QUERY`. `L1.http-method`: the `OPTIONS` answer carries the `Link` of the OpenAPI document
/// (ATIP-0037 2.3), a `POST` to `openapi.json` is `405` with `Allow: GET, HEAD, OPTIONS`, and every response of a route that
/// takes `QUERY` carries `Accept-Query` (ATIP-0052 1.2).
fn method(ctx: &mut Ctx<'_>, probe: &Probe) -> Res<bool> {
    const ID: &str = "L0.http-method";
    const TREE: &str = "L1.http-method";
    let want = route_methods(ctx, &probe.target);
    let mut raw = probe.get();
    raw.method = "PUT".to_string();
    let answer = send(ctx, &raw)?;
    let mut problems = refusal_problems(&answer, 405, "INPUT_INVALID", &["SYNTAX"]);
    if status(&answer) == Some(405) {
        problems.extend(allow_problems(&answer, want.as_ref(), "PUT"));
    }
    let held = expect(ctx, ID, &answer, problems);
    let mut options = probe.get();
    options.method = "OPTIONS".to_string();
    let answer = send(ctx, &options)?;
    let mut problems = Vec::new();
    let mut link_problems = Vec::new();
    if status(&answer) == Some(204) {
        problems.extend(allow_problems(&answer, want.as_ref(), "PUT"));
        let link = header(&answer, "link").unwrap_or_default();
        if !(link.contains("openapi.json") && link.contains("rel=\"service-desc\"")) {
            link_problems.push(format!(
                "{} answered Link {link:?}, not <{{base}}/{{surface}}/openapi.json>; rel=\"service-desc\"",
                answer.rendering()
            ));
        }
        let query = want
            .as_ref()
            .is_some_and(|methods| methods.contains("QUERY"));
        if query && header(&answer, "accept-query").is_none() {
            problems.push(format!(
                "{} answered without Accept-Query though the route takes QUERY",
                answer.rendering()
            ));
        }
    } else {
        problems.push(format!(
            "{} answered {} with status {:?}, not 204",
            answer.rendering(),
            answer.outcome_words(),
            status(&answer)
        ));
    }
    expect(ctx, ID, &answer, problems);
    if ctx.runs(TREE) {
        expect(ctx, TREE, &answer, link_problems);
    }
    if ctx.runs(TREE) {
        let surface = ctx.http().surface().to_string();
        let openapi = Raw::new("POST", format!("/{surface}/openapi.json"), None).json(&b"{}"[..]);
        let answer = send(ctx, &openapi)?;
        let want: BTreeSet<String> = ["GET", "HEAD", "OPTIONS"].map(str::to_string).into();
        let mut problems = refusal_problems(&answer, 405, "INPUT_INVALID", &["SYNTAX"]);
        if status(&answer) == Some(405) {
            problems.extend(allow_problems(&answer, Some(&want), "POST"));
        }
        expect(ctx, TREE, &answer, problems);
    }
    Ok(held)
}

/// `L0.http-media-type`: on the route that takes a body, a body that is not `application/json` is `415` with
/// `Accept-Query` (or `Accept`), one without `Content-Type` is `400`, and a `GET` with a body is `400`, each
/// `INPUT_INVALID` reason `SYNTAX` (ATIP-0038 Table T10 step 6, ATIP-0037 3.3).
fn media_type(ctx: &mut Ctx<'_>, probe: &Probe) -> Res<bool> {
    const ID: &str = "L0.http-media-type";
    let mut raw = probe.with_body(&b"{}"[..]);
    raw.content_type = Some("text/plain".to_string());
    let answer = send(ctx, &raw)?;
    let mut problems = refusal_problems(&answer, 415, "INPUT_INVALID", &["SYNTAX"]);
    let accepted = if probe.body_method == "QUERY" {
        "accept-query"
    } else {
        "accept"
    };
    if status(&answer) == Some(415) && header(&answer, accepted) != Some(atip::http::JSON) {
        problems.push(format!(
            "{} answered 415 with {accepted} {:?}, not application/json",
            answer.rendering(),
            header(&answer, accepted)
        ));
    }
    let held = expect(ctx, ID, &answer, problems);
    let mut bare = probe.with_body(&b"{}"[..]);
    bare.content_type = None;
    let answer = send(ctx, &bare)?;
    let problems = refusal_problems(&answer, 400, "INPUT_INVALID", &["SYNTAX"])
        .into_iter()
        .map(|problem| format!("a body without Content-Type: {problem}"))
        .collect();
    expect(ctx, ID, &answer, problems);
    let mut get = probe.get();
    get.content_type = Some(atip::http::JSON.to_string());
    get.body = b"{}".to_vec();
    let answer = send(ctx, &get)?;
    let problems = refusal_problems(&answer, 400, "INPUT_INVALID", &["SYNTAX"])
        .into_iter()
        .map(|problem| format!("a GET with a body: {problem}"))
        .collect();
    expect(ctx, ID, &answer, problems);
    Ok(held)
}

/// `L0.http-query`: a query parameter that is no control argument is `400`, `INPUT_INVALID` reason `SYNTAX` at `""`
/// (ATIP-0038 Table T10 step 7, ATIP-0037 3.1).
fn query(ctx: &mut Ctx<'_>, probe: &Probe) -> Res<bool> {
    const ID: &str = "L0.http-query";
    let mut raw = probe.get();
    raw.target.push_str("?atipCheck=1");
    let answer = send(ctx, &raw)?;
    let mut problems = refusal_problems(&answer, 400, "INPUT_INVALID", &["SYNTAX"]);
    if status(&answer) == Some(400) && answer.field() != Some("") {
        problems.push(format!(
            "{} names field {:?}, not \"\": the parameter is no control argument",
            answer.rendering(),
            answer.field()
        ));
    }
    Ok(expect(ctx, ID, &answer, problems))
}

/// `L0.http-body`: a body that is not JSON is `NOT_JSON`, one that is JSON and not an object `NOT_OBJECT`, both `400`
/// at `""` (ATIP-0038 Table T10 step 10). `true` when the first held.
fn body(ctx: &mut Ctx<'_>, probe: &Probe) -> Res<bool> {
    const ID: &str = "L0.http-body";
    let not_json = send(ctx, &probe.with_body(&b"{\"atipCheck\":"[..]))?;
    let problems = refusal_problems(&not_json, 400, "INPUT_INVALID", &["NOT_JSON"]);
    let held = expect(ctx, ID, &not_json, problems);
    let not_object = send(ctx, &probe.with_body(&b"[1]"[..]))?;
    let problems = refusal_problems(&not_object, 400, "INPUT_INVALID", &["NOT_OBJECT"]);
    expect(ctx, ID, &not_object, problems);
    Ok(held)
}

/// The envelope of `answer` without the `x-` members of its `meta`, which are the deployment's to vary.
fn without_extensions(answer: &Answer) -> Option<Value> {
    let mut envelope = answer.envelope()?.clone();
    if let Some(meta) = envelope.get_mut("meta").and_then(Value::as_object_mut) {
        meta.retain(|name, _| !name.starts_with("x-"));
    }
    Some(envelope)
}

/// What differs between the `401` of a closed operation `id` and the `401` of an unknown route, both without a
/// credential: status, `Content-Type`, `Cache-Control`, `WWW-Authenticate`, any `Accept-Query`, and the envelope apart
/// from the `x-` members of `meta` (ATIP-0017 2.1).
fn alike_problems(closed: &Answer, unknown: &Answer, id: &str) -> Vec<String> {
    let (Some(closed_response), Some(unknown_response)) = (
        closed
            .http()
            .and_then(|exchange| exchange.response.as_ref()),
        unknown
            .http()
            .and_then(|exchange| exchange.response.as_ref()),
    ) else {
        return Vec::new();
    };
    if closed_response.status != 401 || unknown_response.status != 401 {
        return Vec::new();
    }
    let mut out = Vec::new();
    for header in [
        "content-type",
        "cache-control",
        "www-authenticate",
        "accept-query",
    ] {
        if closed_response.header(header) != unknown_response.header(header) {
            out.push(format!(
                "the 401 of {id} without a credential has {header} {:?}, the 401 of an unknown route {:?}: they answer alike",
                closed_response.header(header),
                unknown_response.header(header)
            ));
        }
    }
    if closed_response.header("accept-query").is_some() {
        out.push(format!(
            "the 401 of {id} without a credential carries Accept-Query, which tells that the route exists"
        ));
    }
    if without_extensions(closed) != without_extensions(unknown) {
        out.push(format!(
            "the 401 of {id} without a credential differs from the 401 of an unknown route in its envelope (apart from x- members of meta): they answer alike, naming no operation"
        ));
    }
    out
}

/// What is wrong with the `WWW-Authenticate` `challenge` of a `401` (ATIP-0017 2.2, RFC 6750 section 3): none at
/// all; a Bearer challenge with no auth-param, with an `error` for a request that presented no credential (`MISSING`),
/// or without `error="invalid_token"` for one that presented an invalid, expired or replayed credential. Another scheme is not
/// judged.
fn challenge_problems(answer: &Answer, challenge: Option<&str>) -> Vec<String> {
    let Some(challenge) = challenge else {
        return vec![format!(
            "{} answered 401 without WWW-Authenticate",
            answer.rendering()
        )];
    };
    let (scheme, params) = challenge
        .trim()
        .split_once(char::is_whitespace)
        .unwrap_or((challenge.trim(), ""));
    if !scheme.eq_ignore_ascii_case("bearer") {
        return Vec::new();
    }
    let error = params.split(',').find_map(|param| {
        let (name, value) = param.split_once('=')?;
        name.trim()
            .eq_ignore_ascii_case("error")
            .then(|| value.trim().trim_matches('"'))
    });
    let rendering = answer.rendering();
    if params.trim().is_empty() {
        return vec![format!(
            "{rendering} answered the bare challenge {challenge:?}: a Bearer challenge carries at least a realm (RFC 6750 section 3)"
        )];
    }
    match (answer.reason(), error) {
        (Some("MISSING"), Some(error)) => vec![format!(
            "{rendering} answered {challenge:?} with error={error:?} for a request with no credential: no error attribute then (RFC 6750 section 3.1)"
        )],
        (Some("INVALID" | "EXPIRED" | "REPLAYED"), error) if error != Some("invalid_token") => {
            vec![format!(
                "{rendering} answered {challenge:?} for an invalid credential: error=\"invalid_token\" (RFC 6750 section 3.1)"
            )]
        }
        _ => Vec::new(),
    }
}

/// The raw request of operation `id`, as ATIP-0037 Table T9 renders it: a `read` with its first example (or no
/// arguments), a write as the fixture lists it ([`Ctx::listed`]). `None` for a write with no listed request, and for a
/// request that does not render.
fn rendered_raw(ctx: &mut Ctx<'_>, id: &str) -> Option<Raw> {
    let arguments = if ctx.effect(id) == "read" {
        ctx.read_example(id).cloned().unwrap_or_default()
    } else {
        ctx.listed(id)?
    };
    let request = Request::new(id, arguments.clone());
    let (method, target) = ctx.http().route(&request).ok()?;
    let raw = Raw::new(&method, target, Some(id));
    Some(if matches!(method.as_str(), "GET" | "DELETE") {
        raw
    } else {
        raw.json(body_of(arguments))
    })
}

/// The body of a request with `arguments`: what travels neither in the path, the query string nor a header
/// (ATIP-0037 Table T9).
fn body_of(mut arguments: Map<String, Value>) -> Vec<u8> {
    arguments.retain(|name, _| {
        !atip::step::is_control(name)
            && name != "id"
            && name != "parent"
            && name != "idempotencyKey"
    });
    Value::Object(arguments).to_string().into_bytes()
}

/// Whether a `Link` header of `answer` has the relation `next` (RFC 8288).
fn links_next(answer: &Answer) -> bool {
    answer
        .http()
        .and_then(|exchange| exchange.response.as_ref())
        .is_some_and(|response| {
            response
                .headers
                .iter()
                .filter(|(name, _)| name == "link")
                .flat_map(|(_, value)| value.split([';', ',']))
                .filter_map(|parameter| parameter.trim().strip_prefix("rel="))
                .any(|relations| {
                    relations
                        .trim_matches('"')
                        .split_whitespace()
                        .any(|relation| relation == "next")
                })
        })
}

/// `L1.http-method`: the answer to a `QUERY` of a paged list carries no `Link` with `rel="next"`, which followed by
/// `GET` would drop the body (ATIP-0014 2). Each `paged` request of the fixture whose route takes `QUERY` is sent by it.
fn query_links(ctx: &mut Ctx<'_>) -> Res<()> {
    const ID: &str = "L1.http-method";
    let fixture = ctx.fixture;
    let probed = ctx.operation_ids();
    for (id, entries) in &fixture.operations {
        if fixture.is_not_run(id) || !probed.contains(id) {
            continue;
        }
        for invocation in &entries.paged {
            let request = Request::new(id.clone(), invocation.arguments.clone());
            let Ok((_, target)) = ctx.http().route(&request) else {
                continue;
            };
            if !route_methods(ctx, &target).is_some_and(|methods| methods.contains("QUERY")) {
                continue;
            }
            let raw = Raw::new("QUERY", target, Some(id)).json(body_of(request.arguments.clone()));
            let state = state(ctx);
            let mut answer = Rc::unwrap_or_clone(ctx.http().send_raw(&raw, state)?);
            // the document rules judge the answer against the request it stands for, controls included
            answer.context = Some(Some(atip::check::Request {
                operation: Some(id.clone()),
                attempted: Some(id.clone()),
                arguments: request.arguments.clone(),
                batch: None,
            }));
            answer.arguments = request.arguments;
            let answer = Rc::new(answer);
            ctx.seen(&answer);
            if answer.meta()["page"]["nextCursor"].is_string() && links_next(&answer) {
                ctx.fail_at(
                    ID,
                    &answer,
                    format!(
                        "{} answered with Link rel=\"next\", which a GET would follow without the body",
                        answer.rendering()
                    ),
                );
            }
        }
    }
    Ok(())
}

/// `L0.http-authentication`: with the fixture's credential made invalid, the probe is `401` with
/// `AUTHENTICATION_REQUIRED`, reason `INVALID`, `EXPIRED` or `REPLAYED` (ATIP-0038 Table T10 step 1); without a credential an operation the
/// fixture does not list as open is `401`, reason `MISSING`, an open one is not refused for want of one, and an unknown
/// route is `401` where any operation requires a caller, each closed `401` the same answer (steps 3 and 5, ATIP-0017 2.1, ATIP-0038 1.3). `L1.http-authentication`: `GET openapi.json` with the invalid credential is
/// `401` too, and without one answers where `schema` does (ATIP-0052 1.2). Every `401` carries `WWW-Authenticate` ([`judge`]). Without credentials in the fixture the deployment takes
/// none, which no catalog says: `unsupported`. The steps that held: the invalid credential, and the probe without one.
fn authentication(ctx: &mut Ctx<'_>, probe: &Probe) -> Res<(bool, bool)> {
    const ID: &str = "L0.http-authentication";
    const TREE: &str = "L1.http-authentication";
    if !ctx.http().has_credentials() {
        for id in [ID, TREE] {
            ctx.set(id, CheckResult::Unsupported);
            ctx.note(
                id,
                "the fixture's serve entry gives no credentials: the deployment takes none",
            );
        }
        return Ok((false, false));
    }
    let open: Vec<String> = ctx.http().open().to_vec();
    let surface = ctx.http().surface().to_string();
    let mut invalid = probe.get();
    invalid.credential = Credential::Invalid;
    let answer = send(ctx, &invalid)?;
    let problems = refusal_problems(
        &answer,
        401,
        "AUTHENTICATION_REQUIRED",
        &["INVALID", "EXPIRED", "REPLAYED"],
    );
    let credential = expect(ctx, ID, &answer, problems);
    let mut anonymous = probe.get();
    anonymous.credential = Credential::Absent;
    let answer = send(ctx, &anonymous)?;
    let probe_open = open.contains(&probe.operation);
    let caller = if probe_open {
        let problems = if answer.code() == Some("AUTHENTICATION_REQUIRED") {
            vec![format!(
                "{} is open as the fixture says and answered {} without a credential",
                probe.operation,
                answer.outcome_words()
            )]
        } else {
            Vec::new()
        };
        expect(ctx, ID, &answer, problems)
    } else {
        let problems = refusal_problems(&answer, 401, "AUTHENTICATION_REQUIRED", &["MISSING"]);
        expect(ctx, ID, &answer, problems)
    };
    for id in &open {
        if *id == probe.operation {
            continue;
        }
        let Some(mut raw) = rendered_raw(ctx, id) else {
            if ctx.effect(id) != "read" && ctx.listed(id).is_none() {
                ctx.skip(
                    ID,
                    format!("{id}: open: the fixture lists no request of this write"),
                );
            }
            continue;
        };
        raw.credential = Credential::Absent;
        let answer = send(ctx, &raw)?;
        if answer.code() == Some("AUTHENTICATION_REQUIRED") {
            ctx.fail_at(
                ID,
                &answer,
                format!(
                    "{id} is open as the fixture says and answered {} without a credential",
                    answer.outcome_words()
                ),
            );
        }
    }
    let closed = !probe_open || ctx.catalog_ids().iter().any(|id| !open.contains(id));
    let mut unknown = Raw::new("GET", format!("/{surface}/{UNKNOWN}"), None);
    unknown.credential = Credential::Absent;
    let answer = send(ctx, &unknown)?;
    let problems = if closed {
        refusal_problems(&answer, 401, "AUTHENTICATION_REQUIRED", &["MISSING"])
    } else {
        refusal_problems(&answer, 404, "OPERATION_NOT_FOUND", &[])
    };
    expect(ctx, ID, &answer, problems);
    // A closed operation answers a request without a credential as an unknown route does, so that the answer tells
    // nothing of which routes exist (ATIP-0017 2.1).
    let closed_raw = if probe_open {
        ctx.catalog_ids()
            .into_iter()
            .filter(|id| !open.contains(id))
            .find_map(|id| rendered_raw(ctx, &id).map(|raw| (id, raw)))
    } else {
        Some((probe.operation.clone(), probe.get()))
    };
    if closed && closed_raw.is_none() {
        ctx.skip(
            ID,
            "the 401 of a closed operation: no closed read and no listed write renders to a request",
        );
    }
    if let Some((id, mut raw)) = closed_raw.filter(|_| closed) {
        raw.credential = Credential::Absent;
        let refused = send(ctx, &raw)?;
        let problems = alike_problems(&refused, &answer, &id);
        expect(ctx, ID, &refused, problems);
    }
    // The discovery routes, an L1 matter (ATIP-0052 1.2): an invalid credential is refused there too, and a request
    // without one answers where `schema` does.
    if !ctx.runs(TREE) {
        return Ok((credential, caller && !probe_open));
    }
    let discovery = |credential: Credential| {
        let mut raw = Raw::new("GET", format!("/{surface}/openapi.json"), None);
        raw.credential = credential;
        raw
    };
    let state = state(ctx);
    let answer = ctx
        .http()
        .send_raw(&discovery(Credential::Invalid), state)?;
    if status(&answer) != Some(200) {
        ctx.seen(&answer);
    }
    let problems = refusal_problems(
        &answer,
        401,
        "AUTHENTICATION_REQUIRED",
        &["INVALID", "EXPIRED", "REPLAYED"],
    );
    expect(ctx, TREE, &answer, problems);
    let answer = ctx.http().send_raw(&discovery(Credential::Absent), state)?;
    let problems = if open.iter().any(|id| id == "schema") {
        if status(&answer) == Some(200) {
            Vec::new()
        } else {
            ctx.seen(&answer);
            vec![format!(
                "GET openapi.json without a credential answered {} although schema is open: discovery is open where schema is",
                answer.outcome_words()
            )]
        }
    } else {
        ctx.seen(&answer);
        refusal_problems(&answer, 401, "AUTHENTICATION_REQUIRED", &["MISSING"])
    };
    expect(ctx, TREE, &answer, problems);
    Ok((credential, caller && !probe_open))
}

/// A JSON object of exactly `length` bytes (at least 18), or the same bytes after `{` when `json` is false.
fn padded(length: u64, json: bool) -> Vec<u8> {
    let length = usize::try_from(length).unwrap_or(usize::MAX);
    let frame = r#"{"atipCheck":""}"#.len();
    let mut text = format!(
        r#"{{"atipCheck":"{}"}}"#,
        "x".repeat(length.saturating_sub(frame))
    );
    if !json {
        text.replace_range(text.len() - 1.., "x");
    }
    text.into_bytes()
}

/// `L0.http-too-large`: a body of the bound (`input.maxBytes`, or the fixture's `serve.http.maxBytes` where the tool
/// answers no operation document) + 1 bytes is `413` with `INPUT_TOO_LARGE`, reason `TOO_MANY_BYTES`,
/// at `""`, and so is a request whose `Content-Length` says so before any of the body is sent, and one whose body has no
/// length (chunked) and is longer than the bound (ATIP-0019 6.1, ATIP-0038 Table T10 step 9, ATIP-0038 2); each carries
/// `Connection: close`. `true` when the first held.
fn too_large(ctx: &mut Ctx<'_>, probe: &Probe, max: Option<u64>) -> Res<bool> {
    const ID: &str = "L0.http-too-large";
    let Some(max) = max else {
        ctx.unprovided(
            ID,
            Detail::new(
                "missing-fixture-entry",
                format!(
                    "{} has no operation document with input.maxBytes, and the fixture's serve.http.maxBytes gives no bound",
                    probe.body_operation
                ),
            ),
        );
        return Ok(false);
    };
    let mut chunked = probe.with_body(padded(max + 1, true));
    chunked.chunked = true;
    let mut declared = probe.with_body(Vec::new());
    declared.declared = Some(max + 1);
    declared.limit = Some(BEFORE_THE_BODY.min(ctx.http().timeout()));
    let mut held = true;
    for (what, raw) in [
        (
            "a body of input.maxBytes + 1 bytes",
            probe.with_body(padded(max + 1, true)),
        ),
        ("a chunked body of input.maxBytes + 1 bytes", chunked),
        ("a Content-Length over input.maxBytes", declared),
    ] {
        let answer = send(ctx, &raw)?;
        let mut problems = refusal_problems(&answer, 413, "INPUT_TOO_LARGE", &["TOO_MANY_BYTES"]);
        if status(&answer).is_none() && raw.declared.is_some() {
            problems = vec![format!(
                "a Content-Length of {} over input.maxBytes {max} got no answer within {} s with no body sent: the server waits for a body it must refuse before reading",
                max + 1,
                BEFORE_THE_BODY.as_secs()
            )];
        } else if status(&answer) == Some(413)
            && !header(&answer, "connection")
                .is_some_and(|value| value.eq_ignore_ascii_case("close"))
        {
            problems.push(format!(
                "{} answered 413 without Connection: close, the body is not read to its end",
                answer.rendering()
            ));
        }
        let ok = expect(
            ctx,
            ID,
            &answer,
            problems
                .into_iter()
                .map(|problem| format!("{what}: {problem}"))
                .collect(),
        );
        if what.starts_with("a body") {
            held = ok;
        }
    }
    Ok(held)
}

/// `L0.http-order`: a request with two faults is answered for the earlier step of ATIP-0038 Table T10: an invalid credential before
/// the route, a missing caller before the method, the method before the media type, the media type before the query
/// string, the query string before the size, the size before the body. A pair is judged where each fault alone was
/// answered as the table says.
fn order(ctx: &mut Ctx<'_>, probe: &Probe, max: Option<u64>, singles: &Singles) -> Res<()> {
    const ID: &str = "L0.http-order";
    let credentials = ctx.http().has_credentials();
    let surface = ctx.http().surface().to_string();
    let probe_open = ctx.http().open().contains(&probe.operation);
    let mut pairs: Vec<(&str, Raw, u16, &str, &[&str])> = Vec::new();
    if credentials && singles.credential {
        let mut raw = Raw::new("GET", format!("/{surface}/{UNKNOWN}"), None);
        raw.credential = Credential::Invalid;
        pairs.push((
            "an invalid credential before the route",
            raw,
            401,
            "AUTHENTICATION_REQUIRED",
            &["INVALID", "EXPIRED", "REPLAYED"],
        ));
    }
    if credentials && !probe_open && singles.caller && singles.method {
        let mut raw = probe.get();
        raw.method = "PUT".to_string();
        raw.credential = Credential::Absent;
        pairs.push((
            "a missing caller before the method",
            raw,
            401,
            "AUTHENTICATION_REQUIRED",
            &["MISSING"],
        ));
    }
    if singles.method && singles.media {
        let mut raw = probe.with_body(&b"{}"[..]);
        raw.target.clone_from(&probe.target);
        raw.method = "PUT".to_string();
        raw.content_type = Some("text/plain".to_string());
        pairs.push((
            "the method before the media type",
            raw,
            405,
            "INPUT_INVALID",
            &["SYNTAX"],
        ));
    }
    if singles.media && singles.query {
        let mut raw = probe.with_body(&b"{}"[..]);
        raw.content_type = Some("text/plain".to_string());
        raw.target.push_str("?atipCheck=1");
        pairs.push((
            "the media type before the query string",
            raw,
            415,
            "INPUT_INVALID",
            &["SYNTAX"],
        ));
    }
    if let Some(max) = max {
        if singles.query && singles.size {
            let mut raw = probe.with_body(padded(max + 1, true));
            raw.target.push_str("?atipCheck=1");
            pairs.push((
                "the query string before the size",
                raw,
                400,
                "INPUT_INVALID",
                &["SYNTAX"],
            ));
        }
        if singles.size && singles.not_json {
            pairs.push((
                "the size before the body",
                probe.with_body(padded(max + 1, false)),
                413,
                "INPUT_TOO_LARGE",
                &["TOO_MANY_BYTES"],
            ));
        }
    }
    if pairs.is_empty() {
        ctx.note(ID, "no pair of faults whose single steps both held");
    }
    for (what, raw, want, code, reasons) in pairs {
        let answer = send(ctx, &raw)?;
        let problems: Vec<String> = refusal_problems(&answer, want, code, reasons)
            .into_iter()
            .map(|problem| format!("{what}: {problem}"))
            .collect();
        expect(ctx, ID, &answer, problems);
    }
    Ok(())
}

/// `L1.http-request`: a `QUERY` whose body is zero bytes of `application/json` is the empty input document, so is an
/// empty chunked body, and a `charset` parameter of `application/json` is accepted: `schema` answers each one the tree
/// its `GET` answers (ATIP-0037 2.1, 3.3).
fn request(ctx: &mut Ctx<'_>) -> Res<()> {
    const ID: &str = "L1.http-request";
    let tree = ctx
        .schema_answers
        .first()
        .and_then(|(_, answer)| answer.newest().data().cloned());
    let surface = ctx.http().surface().to_string();
    let schema = || Raw::new("QUERY", format!("/{surface}/schema"), Some("schema"));
    let empty = schema().json(Vec::new());
    let mut empty_chunked = schema().json(Vec::new());
    empty_chunked.chunked = true;
    let mut charset = schema().json(&b"{}"[..]);
    charset.content_type = Some("application/json; charset=utf-8".to_string());
    for (what, raw) in [
        ("an empty body of application/json", empty),
        ("an empty chunked body of application/json", empty_chunked),
        ("a body of application/json; charset=utf-8", charset),
    ] {
        let answer = send(ctx, &raw)?;
        let held =
            answer.succeeded() && tree.as_ref().is_none_or(|tree| answer.data() == Some(tree));
        let problems = if held {
            Vec::new()
        } else {
            vec![format!(
                "QUERY schema with {what} answered {}, not the tree its GET answers",
                answer.outcome_words()
            )]
        };
        expect(ctx, ID, &answer, problems);
    }
    Ok(())
}

/// `L1.generator-schemas` (a SHOULD): the schemas of the operations the catalog holds keep to the keywords a generator can
/// type, so that a client generated from the derived OpenAPI document is typed; each occurrence of one it cannot is an
/// advisory with the operation and the pointer of the keyword (ATIP-0052 1.1 item 5, `atip::check::generator_advisories`).
fn generator_schemas(ctx: &mut Ctx<'_>) {
    const ID: &str = "L1.generator-schemas";
    let Some(catalog) = ctx.catalog.clone() else {
        return;
    };
    for advisory in atip::check::generator_advisories(&catalog) {
        ctx.fail(ID, Detail::new("catalog", advisory));
    }
    ctx.judged(ID);
}

/// `L1.http-openapi`: `GET {base}/{surface}/openapi.json` answers `200`, `application/json`, the document derived from
/// the catalog the `schema` answers make (ATIP-0052 1, `atip::Catalog::openapi`), whatever its query string, and
/// `HEAD` the same status and headers without a body.
fn openapi(ctx: &mut Ctx<'_>) -> Res<()> {
    const ID: &str = "L1.http-openapi";
    let Some(catalog) = ctx.catalog.clone() else {
        return Ok(());
    };
    let surface = ctx.http().surface().to_string();
    let raw = Raw::new("GET", format!("/{surface}/openapi.json"), None);
    let state = state(ctx);
    // The derived document is no envelope: the answer is judged here and joins no other check.
    let answer = ctx.http().send_raw(&raw, state)?;
    let Some(response) = answer
        .http()
        .and_then(|exchange| exchange.response.as_ref())
    else {
        ctx.fail_at(
            ID,
            &answer,
            format!("GET openapi.json answered {}", answer.outcome_words()),
        );
        return Ok(());
    };
    if response.status != 200 {
        ctx.fail_at(
            ID,
            &answer,
            format!("GET openapi.json answered status {}", response.status),
        );
        return Ok(());
    }
    if response.media_type().as_deref() != Some(atip::http::JSON) {
        ctx.fail_at(
            ID,
            &answer,
            format!(
                "openapi.json has Content-Type {:?}, not application/json",
                response.header("content-type")
            ),
        );
    }
    let mut derived = catalog.openapi();
    // the minor is the tool's to declare: one that uses nothing the catalog shows, such as keys an MCP server gives, may
    // declare a later one
    derived["info"]["x-atip"]["contractVersion"] = Value::from(ctx.minor());
    match serde_json::from_slice::<Value>(&response.body) {
        Ok(served) if served == derived => {}
        Ok(served) => {
            let mut differences = BTreeSet::new();
            super::cli::differences(&served, &derived, "", &mut differences);
            let shown: Vec<String> = differences.into_iter().take(5).collect();
            ctx.fail_at(
                ID,
                &answer,
                format!(
                    "openapi.json differs from the document the catalog derives at {}",
                    shown.join(", ")
                ),
            );
        }
        Err(error) => ctx.fail_at(ID, &answer, format!("openapi.json is not JSON: {error}")),
    }
    for (what, method, target) in [
        (
            "GET with a query string",
            "GET",
            format!("/{surface}/openapi.json?atipCheck=1"),
        ),
        ("HEAD", "HEAD", format!("/{surface}/openapi.json")),
    ] {
        let variant = Raw::new(method, target, None);
        let answer = ctx.http().send_raw(&variant, state)?;
        let Some(response) = answer
            .http()
            .and_then(|exchange| exchange.response.as_ref())
        else {
            ctx.fail_at(
                ID,
                &answer,
                format!("{what} of openapi.json answered {}", answer.outcome_words()),
            );
            continue;
        };
        let mut problems = Vec::new();
        if response.status != 200 {
            problems.push(format!("answered status {}, not 200", response.status));
        }
        if response.media_type().as_deref() != Some(atip::http::JSON) {
            problems.push(format!(
                "has Content-Type {:?}, not application/json",
                response.header("content-type")
            ));
        }
        if method == "HEAD" {
            if !response.body.is_empty() {
                problems
                    .push("sent a body: HEAD answers the headers of GET and no body".to_string());
            }
        } else if serde_json::from_slice::<Value>(&response.body)
            .ok()
            .as_ref()
            != Some(&derived)
        {
            problems.push("differs from the document the catalog derives".to_string());
        }
        for problem in problems {
            ctx.fail_at(ID, &answer, format!("{what} of openapi.json {problem}"));
        }
    }
    ctx.judged(ID);
    Ok(())
}

/// The statuses ATIP-0014 Table T3 allows a failure envelope's `error` (ATIP-0014 3, 4): `400` or `422` for
/// `INPUT_INVALID` by its reason, `410` or `409` for an `EXPIRED` code by its field, `422` for a registered `verdict`,
/// else the status of the code's condition.
fn failure_statuses(ctx: &Ctx<'_>, error: &Value) -> Vec<u16> {
    let code = error["code"].as_str().unwrap_or_default();
    if code == "INPUT_INVALID" {
        let framing = matches!(
            error["reason"].as_str(),
            Some("SYNTAX" | "NOT_JSON" | "NOT_OBJECT")
        );
        return vec![if framing { 400 } else { 422 }];
    }
    if atip::condition_of(code) == Some(atip::Condition::Expired) {
        return vec![if error["field"] == "/id" { 410 } else { 409 }];
    }
    let verdict = ctx
        .known
        .row(code)
        .is_some_and(|row| row["verdict"] == true);
    atip::outcome::code_statuses(code, verdict, false)
}

/// What is wrong with the RFC 9457 members of a problem body (ATIP-0015 1.1): `status` the response's status,
/// `type` the error's registry URI `{base}/{surface}/schema/errors/<CODE>`, `title` and `detail` strings.
fn problem_members(answer: &Answer, response: &wire::Response, surface: &str) -> Vec<String> {
    let Ok(body) = serde_json::from_slice::<Value>(&response.body) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    let missing: Vec<&str> = PROBLEM_MEMBERS
        .iter()
        .copied()
        .filter(|name| body.get(*name).is_none())
        .collect();
    if !missing.is_empty() {
        out.push(format!(
            "{} answered a problem body without {}",
            answer.rendering(),
            missing.join(", ")
        ));
        return out;
    }
    if body["status"] != json!(response.status) {
        out.push(format!(
            "{} answered a problem body with status {}, not the response's {}",
            answer.rendering(),
            body["status"],
            response.status
        ));
    }
    let code = body["error"]["code"].as_str().unwrap_or_default();
    let suffix = format!("/{surface}/schema/errors/{code}");
    if !body["type"]
        .as_str()
        .is_some_and(|kind| kind.ends_with(&suffix))
    {
        out.push(format!(
            "{} answered a problem body of type {}, not {{base}}{suffix}",
            answer.rendering(),
            body["type"]
        ));
    }
    for name in ["title", "detail"] {
        if !body[name].is_string() {
            out.push(format!(
                "{} answered a problem body whose {name} is no string",
                answer.rendering()
            ));
        }
    }
    out
}

/// Whether `operation` is a discovery operation, whose answers are cached (ATIP-0016 1).
fn is_discovery(operation: &str) -> bool {
    matches!(operation, "schema" | "skills.list" | "skills.get")
}

/// The checks of the HTTP binding over every answer of the run: the status of ATIP-0014 Table T3 and the `201` with `Location`
/// of ATIP-0014 2 (`L0.http-status`, a success of accepted work `L2.http-accepted`), the media type (ATIP-0014 1.1, ATIP-0015 1.1),
/// the problem body (ATIP-0015 1.1) and `Cache-Control` (ATIP-0016 1) (`L0.http-content-type`), `Accept-Query` on a route that
/// takes `QUERY` (ATIP-0014 3, ATIP-0052 1.2, `L1.http-method`), `WWW-Authenticate` on a `401` (ATIP-0017 2, `L0.http-authentication`), and the
/// framing of an event stream (`L2.http-sse`).
pub fn judge(ctx: &mut Ctx<'_>, answer: &Answer) {
    let Some(exchange) = answer.http() else {
        return;
    };
    let Some(response) = &exchange.response else {
        return;
    };
    if response.is_event_stream() {
        if ctx.runs("L2.http-sse") {
            sse(ctx, answer, response);
        }
        return;
    }
    let Some(envelope) = answer.envelope() else {
        return;
    };
    let ok = envelope["ok"] == true;
    let surface = ctx.http().surface().to_string();
    if ctx.runs("L0.http-content-type") {
        const ID: &str = "L0.http-content-type";
        let want = if ok {
            atip::http::JSON
        } else {
            atip::http::PROBLEM_JSON
        };
        if response.media_type().as_deref() != Some(want) {
            ctx.fail_at(
                ID,
                answer,
                format!(
                    "{} answered {} with Content-Type {:?}, not {want}",
                    answer.rendering(),
                    answer.outcome_words(),
                    response.header("content-type")
                ),
            );
        } else if !ok {
            for problem in problem_members(answer, response, &surface) {
                ctx.fail_at(ID, answer, problem);
            }
        }
        let cache = response.header("cache-control").unwrap_or_default();
        let operation = answer.operation.as_deref().unwrap_or_default();
        if exchange.rendered && ok && is_discovery(operation) {
            if !cache.contains("max-age") || response.header("etag").is_none() {
                ctx.fail_at(
                    ID,
                    answer,
                    format!(
                        "{} answered {operation} with Cache-Control {cache:?} and ETag {:?}: a discovery answer is cached with max-age and an ETag",
                        answer.rendering(),
                        response.header("etag")
                    ),
                );
            }
        } else if (!ok || (exchange.rendered && !is_discovery(operation))) && cache != "no-store" {
            ctx.fail_at(
                ID,
                answer,
                format!(
                    "{} answered {} with Cache-Control {cache:?}, not no-store",
                    answer.rendering(),
                    answer.outcome_words()
                ),
            );
        }
        ctx.judged(ID);
    }
    if answer.code() == Some("AUTHENTICATION_REQUIRED")
        && response.status == 401
        && ctx.runs("L0.http-authentication")
    {
        for problem in challenge_problems(answer, response.header("www-authenticate")) {
            ctx.fail_at("L0.http-authentication", answer, problem);
        }
    }
    if ctx.runs("L1.http-method") && !is_unauthenticated(response.status, answer.code()) {
        let path = exchange.request.target.clone();
        let base_len = path.find(&format!("/{surface}")).unwrap_or(0);
        let takes_query =
            route_methods(ctx, &path[base_len..]).is_some_and(|methods| methods.contains("QUERY"));
        if takes_query && response.header("accept-query") != Some(atip::http::JSON) {
            ctx.fail_at(
                "L1.http-method",
                answer,
                format!(
                    "{} answered without Accept-Query: application/json, though its route takes QUERY",
                    answer.rendering()
                ),
            );
        }
    }
    if !exchange.rendered {
        return;
    }
    let status = response.status;
    if ok {
        success_status(ctx, answer, envelope, status);
    } else if ctx.runs("L0.http-status") && !(200..300).contains(&status) {
        // a failure answered with a 2xx contradicts the outcome signal itself, which is `L0.outcome`'s
        let want = failure_statuses(ctx, &envelope["error"]);
        if !want.contains(&status) {
            ctx.fail_at(
                "L0.http-status",
                answer,
                format!(
                    "{} answered {} with status {status}: ATIP-0014 Table T3 makes it {want:?}",
                    answer.rendering(),
                    answer.outcome_words()
                ),
            );
        }
        ctx.judged("L0.http-status");
    }
}

/// The status of a success (ATIP-0014 Table T3): `202` with the `Location` of the monitor for accepted work (`L2.http-accepted`),
/// `201` with the `Location` of the item for a `create` that created one, `200` for the rest (`L0.http-status`).
fn success_status(ctx: &mut Ctx<'_>, answer: &Answer, envelope: &Value, status: u16) {
    let operation = answer.operation.as_deref().unwrap_or_default();
    let accepted = ctx.op(operation).is_some_and(|op| op["async"].is_object())
        && envelope["meta"]["work"].is_object();
    if accepted {
        if !ctx.runs("L2.http-accepted") {
            return;
        }
        let mut problems = Vec::new();
        if status != 202 {
            problems.push(format!(
                "{} accepted work and answered {status}, not 202",
                answer.rendering()
            ));
        }
        let monitor = answer.next(0).map(|step| {
            let mut arguments = step.arguments.clone();
            arguments.remove("wait");
            arguments.remove("timeout");
            Request::new(step.operation, arguments)
        });
        let route = monitor.and_then(|request| ctx.http().route(&request).ok());
        let location = header(answer, "location");
        match route {
            Some((method, target)) if method == "GET" => {
                if !location.is_some_and(|location| location.ends_with(&target)) {
                    problems.push(format!(
                        "{} accepted work with Location {location:?}, not the GET of its monitor {target}",
                        answer.rendering()
                    ));
                }
            }
            _ => {
                if location.is_some() {
                    problems.push(format!(
                        "{} accepted work with Location {location:?}, though its monitor step renders to no GET",
                        answer.rendering()
                    ));
                }
            }
        }
        expect(ctx, "L2.http-accepted", answer, problems);
        return;
    }
    if !ctx.runs("L0.http-status") {
        return;
    }
    let created = atip::id::split(operation).1 == "create"
        && answer.arguments.get("dryRun") != Some(&Value::Bool(true));
    if created {
        let collection = atip::id::split(operation).0.unwrap_or_default();
        let item = answer.data().and_then(|data| data["id"].as_str());
        let suffix = item.map(|id| format!("/{collection}/{}", atip::step::encode_segment(id)));
        let location = header(answer, "location");
        if status != 201 {
            ctx.fail_at(
                "L0.http-status",
                answer,
                format!(
                    "{} created an item and answered {status}, not 201",
                    answer.rendering()
                ),
            );
        } else if !location
            .zip(suffix.as_deref())
            .is_some_and(|(location, suffix)| location.ends_with(suffix))
        {
            ctx.fail_at(
                "L0.http-status",
                answer,
                format!(
                    "{} answered 201 with Location {location:?}, not the route of the item it created",
                    answer.rendering()
                ),
            );
        }
    } else if status != 200 {
        ctx.fail_at(
            "L0.http-status",
            answer,
            format!(
                "{} succeeded with status {status}, not 200",
                answer.rendering()
            ),
        );
    }
    ctx.judged("L0.http-status");
}

/// `L2.http-sse`, for one event-stream response: status `200`, the answer of an operation with a stream output and no
/// refusal before the stream; each event one `event:` line naming the line's `type`, one `data:` line of JSON, and an
/// `id:` line if and only if `<type>` is `event` and the JSON item carries `id`, no other field, ended by a blank line
/// (ATIP-0050 1.1). That the JSON is compact is `L0.compact`'s.
fn sse(ctx: &mut Ctx<'_>, answer: &Answer, response: &wire::Response) {
    const ID: &str = "L2.http-sse";
    let mut problems = Vec::new();
    if response.status != 200 {
        problems.push(format!(
            "an event stream answered status {}, not 200",
            response.status
        ));
    }
    let streams = answer
        .operation
        .as_deref()
        .and_then(|id| ctx.op(id))
        .is_some_and(|op| {
            op["outputs"]
                .as_array()
                .into_iter()
                .flatten()
                .any(|output| output["kind"] == "stream")
        });
    if answer.operation.is_some() && !streams {
        problems.push("an operation without a stream output answered an event stream".to_string());
    }
    if !answer.is_stream() && answer.refused() {
        problems.push(format!(
            "a refusal before the stream ({}) came as an event stream, not as a problem body with its status",
            answer.outcome_words()
        ));
    }
    let (events, ended) = wire::events(&response.body);
    if response.complete && !ended {
        problems.push("the event stream does not end with a blank line".to_string());
    }
    problems.extend(sse_event_problems(&events));
    expect(ctx, ID, answer, problems);
}

/// Checks the per-event SSE framing rules of ATIP-0050 1.1 across parsed event blocks, delegating `id:` validation to
/// `atip::http::sse_event_id_problem`.
fn sse_event_problems(events: &[wire::Event]) -> Vec<String> {
    let mut problems = Vec::new();
    for (at, event) in events.iter().enumerate() {
        let ids = event.field("id");
        let names = event.field("event");
        let data = event.field("data");
        let others: Vec<&String> = event
            .lines
            .iter()
            .filter(|line| {
                !line.starts_with("id:")
                    && !line.starts_with("event:")
                    && !line.starts_with("data:")
            })
            .collect();
        if !others.is_empty() {
            problems.push(format!(
                "event {at} has lines other than id:, event: and data: {others:?}"
            ));
        }
        if names.len() != 1 || data.len() != 1 {
            problems.push(format!(
                "event {at} has {} event: and {} data: lines, not one of each",
                names.len(),
                data.len()
            ));
            continue;
        }
        match serde_json::from_str::<Value>(data[0]) {
            Ok(line) => {
                if line["type"] != json!(names[0]) {
                    problems.push(format!(
                        "event {at} is named {} and its line's type is {}",
                        names[0], line["type"]
                    ));
                }
                if let Some(problem) = atip::http::sse_event_id_problem(&line, &ids) {
                    problems.push(format!("event {at}: {problem}"));
                }
            }
            Err(error) => problems.push(format!("event {at}'s data is not JSON: {error}")),
        }
    }
    problems
}

/// Whether an answer is the `401 AUTHENTICATION_REQUIRED` of any reason: ATIP-0038 1 gives it at step 1, 3 or 5 before the
/// route is resolved, and ATIP-0037 2.2 exempts it from `Accept-Query`, which would leak the shape of a route.
fn is_unauthenticated(status: u16, code: Option<&str>) -> bool {
    status == 401 && code == Some("AUTHENTICATION_REQUIRED")
}

#[cfg(test)]
mod tests {
    use super::{is_unauthenticated, method_set, padded, sse_event_problems};
    use crate::wire;

    #[test]
    fn a_401_of_any_reason_is_exempt_from_accept_query() {
        // the reasons MISSING, INVALID, EXPIRED and REPLAYED share the code and the status, so none of them is judged for the header
        assert!(is_unauthenticated(401, Some("AUTHENTICATION_REQUIRED")));
        assert!(!is_unauthenticated(403, Some("AUTHENTICATION_REQUIRED")));
        assert!(!is_unauthenticated(401, Some("INPUT_INVALID")));
        assert!(!is_unauthenticated(422, None));
    }

    #[test]
    fn a_padded_body_has_the_length_asked_for() {
        assert_eq!(padded(4097, true).len(), 4097);
        serde_json::from_slice::<serde_json::Value>(&padded(100, true)).expect("JSON");
        assert_eq!(padded(100, false).len(), 100);
        serde_json::from_slice::<serde_json::Value>(&padded(100, false)).expect_err("not JSON");
    }

    #[test]
    fn allow_is_read_as_a_set_of_methods() {
        assert_eq!(
            method_set("GET, HEAD,QUERY ,OPTIONS"),
            ["GET", "HEAD", "OPTIONS", "QUERY"]
                .map(str::to_string)
                .into()
        );
    }

    #[test]
    fn sse_event_problems_matches_shared_http_example_vectors() {
        let examples = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/http");
        let read_body = |rel: &str| -> String {
            let raw = std::fs::read_to_string(examples.join(rel)).expect(rel);
            let doc: serde_json::Value = serde_json::from_str(&raw).expect(rel);
            doc["exchanges"][0]["response"]["body"]
                .as_str()
                .expect("SSE body")
                .to_string()
        };

        let valid = read_body("stream-resumable.json");
        let (events, ended) = wire::events(valid.as_bytes());
        assert!(ended);
        assert!(
            sse_event_problems(&events).is_empty(),
            "{:?}",
            sse_event_problems(&events)
        );

        for invalid in [
            "invalid/sse-event-with-id.json",
            "invalid/sse-event-id-empty.json",
            "invalid/sse-event-id-missing.json",
            "invalid/sse-event-id-mismatch.json",
            "invalid/sse-event-id-nul.json",
            "invalid/sse-event-id-spurious.json",
            "invalid/sse-event-id-duplicate.json",
            "invalid/sse-event-id-on-end.json",
        ] {
            let body = read_body(invalid);
            let (events, _) = wire::events(body.as_bytes());
            assert!(
                !sse_event_problems(&events).is_empty(),
                "{invalid}: expected L2.http-sse failure"
            );
        }

        let (retry_events, _) =
            wire::events(b"retry: 1000\nevent: start\ndata: {\"type\":\"start\"}\n\n");
        assert!(!sse_event_problems(&retry_events).is_empty());
    }
}
