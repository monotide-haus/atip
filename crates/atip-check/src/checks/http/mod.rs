//! The checks of the HTTP binding alone (ATIP-0037, ATIP-0038, ATIP-0014 to ATIP-0017, ATIP-0022 1.1, ATIP-0025 2.1, ATIP-0046, ATIP-0049 to ATIP-0052): what a route, a method, a media type, a credential, a
//! status and an event stream add to the core. The requests the rendering of ATIP-0037 Table T9 never makes (another method,
//! another media type, a query string, a body that is not JSON or too long, a missing or invalid credential, two of
//! those at once) go through [`HttpDriver::send_raw`]; the statuses, the media types, the headers and the event streams
//! of every answer of the run are judged by [`judge`].
//!
//! [`HttpDriver::send_raw`]: crate::driver::HttpDriver::send_raw

mod request;
mod response;
mod surface;

use std::collections::BTreeSet;
use std::rc::Rc;

use atip::http::Target;
use request::{
    authentication, body, media_type, method, order, query, query_links, request, too_large,
};
use surface::{generator_schemas, openapi};

use super::{Ctx, Res};
use crate::driver::http::Raw;
use crate::driver::{Answer, State};
use crate::report::{CheckResult, Detail};

pub use response::judge;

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

#[cfg(test)]
mod tests {
    use super::method_set;

    #[test]
    fn allow_is_read_as_a_set_of_methods() {
        assert_eq!(
            method_set("GET, HEAD,QUERY ,OPTIONS"),
            ["GET", "HEAD", "OPTIONS", "QUERY"]
                .map(str::to_string)
                .into()
        );
    }
}
