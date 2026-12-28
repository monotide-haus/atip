//! The checks of the surface documents a tool derives: the generator schemas and OpenAPI.

use std::collections::BTreeSet;

use serde_json::Value;

use super::state;
use crate::checks::{Ctx, Res};
use crate::driver::http::Raw;
use crate::report::Detail;

/// `L1.generator-schemas` (a SHOULD): the schemas of the operations the catalog holds keep to the keywords a generator can
/// type, so that a client generated from the derived OpenAPI document is typed; each occurrence of one it cannot is an
/// advisory with the operation and the pointer of the keyword (ATIP-0052 1.1 item 5, `atip::check::generator_advisories`).
pub(crate) fn generator_schemas(ctx: &mut Ctx<'_>) {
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
pub(crate) fn openapi(ctx: &mut Ctx<'_>) -> Res<()> {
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
    // the minor is the tool's to declare: one that uses nothing the catalog shows, such as keys an MCP server gives, may
    // declare a later one, and it says how a TIMEOUT is answered
    let derived = catalog.openapi_for(ctx.minor());
    match serde_json::from_slice::<Value>(&response.body) {
        Ok(served) if served == derived => {}
        Ok(served) => {
            let mut differences = BTreeSet::new();
            crate::checks::cli::differences(&served, &derived, "", &mut differences);
            let shown: Vec<String> = differences.into_iter().take(5).collect();
            let fix = if ctx.minor() != atip::CONTRACT_VERSION && lists_504(&served) {
                format!("; {}", atip::check::TIMEOUT_504_FIX)
            } else {
                String::new()
            };
            ctx.fail_at(
                ID,
                &answer,
                format!(
                    "openapi.json differs from the document the catalog derives at {}{fix}",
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

/// Whether an OpenAPI document lists a `504` response, as a package from before `TIMEOUT` was answered `503` derives it.
fn lists_504(document: &Value) -> bool {
    document["paths"].as_object().is_some_and(|paths| {
        paths
            .values()
            .filter_map(Value::as_object)
            .flat_map(serde_json::Map::values)
            .any(|method| method["responses"].get("504").is_some())
    })
}
