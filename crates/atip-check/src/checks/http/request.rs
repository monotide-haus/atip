//! The checks of the request frame: route, method, media type, query, body, authentication, size and their order.

use std::collections::BTreeSet;
use std::rc::Rc;
use std::time::Duration;

use serde_json::{Map, Value};

use super::{
    Probe, Singles, expect, header, method_set, refusal_problems, route_methods, send, state,
    status,
};
use crate::checks::{Ctx, Res};
use crate::driver::http::{Credential, Raw};
use crate::driver::{Answer, Request};
use crate::report::{CheckResult, Detail};

/// How long a request whose `Content-Length` is over `input.maxBytes` waits for its answer with no body sent.
const BEFORE_THE_BODY: Duration = Duration::from_secs(5);

/// A path under the surface that no catalog routes (ATIP-0018 1.1 grammar, so only the route decides).
const UNKNOWN: &str = "nosuch-xyz";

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
pub(crate) fn method(ctx: &mut Ctx<'_>, probe: &Probe) -> Res<bool> {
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
pub(crate) fn media_type(ctx: &mut Ctx<'_>, probe: &Probe) -> Res<bool> {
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
pub(crate) fn query(ctx: &mut Ctx<'_>, probe: &Probe) -> Res<bool> {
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
pub(crate) fn body(ctx: &mut Ctx<'_>, probe: &Probe) -> Res<bool> {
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
pub(crate) fn query_links(ctx: &mut Ctx<'_>) -> Res<()> {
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
/// `401` too, and without one answers where `schema` does (ATIP-0052 1.2). Every `401` carries `WWW-Authenticate` ([`judge`](super::judge)). Without credentials in the fixture the deployment takes
/// none, which no catalog says: `unsupported`. The steps that held: the invalid credential, and the probe without one.
pub(crate) fn authentication(ctx: &mut Ctx<'_>, probe: &Probe) -> Res<(bool, bool)> {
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
pub(crate) fn too_large(ctx: &mut Ctx<'_>, probe: &Probe, max: Option<u64>) -> Res<bool> {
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
pub(crate) fn order(
    ctx: &mut Ctx<'_>,
    probe: &Probe,
    max: Option<u64>,
    singles: &Singles,
) -> Res<()> {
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
pub(crate) fn request(ctx: &mut Ctx<'_>) -> Res<()> {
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

#[cfg(test)]
mod tests {
    use super::padded;

    #[test]
    fn a_padded_body_has_the_length_asked_for() {
        assert_eq!(padded(4097, true).len(), 4097);
        serde_json::from_slice::<serde_json::Value>(&padded(100, true)).expect("JSON");
        assert_eq!(padded(100, false).len(), 100);
        serde_json::from_slice::<serde_json::Value>(&padded(100, false)).expect_err("not JSON");
    }
}
