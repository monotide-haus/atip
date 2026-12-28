//! The rules of a stream (ATIP-0008).

use serde_json::{Map, Value};

use super::{STREAM_START, contract_problem, envelope_problems, rest_of};
use crate::catalog::{Catalog, name_of_ref};
use crate::check::json::{has, list, text};
use crate::check::validator::named_rejection;
use crate::check::{Request, bad, rule_of};
use crate::schema::Shape;

const STREAM_END: &str = "stream.cut-off";
const STREAM_AFTER: &str = "stream.line-after-end";
const STREAM_TWICE: &str = "stream.start-or-end-twice";
const STREAM_OPERATION: &str = "stream.operation-unknown";
const STREAM_NO_OUTPUT: &str = "stream.operation-declares-no-stream";
const STREAM_AGREE: &str = "stream.start-end-differ";
const STREAM_OUTPUT: &str = "stream.output";
const STREAM_EVENT: &str = "stream.event-schema";

/// A stream (ATIP-0045 1): `start`, events that follow `eventRef`, `end` with an envelope that agrees with the start line.
pub fn stream_problems(
    catalog: &Catalog,
    lines: &[Value],
    request: Option<&Request>,
) -> Vec<String> {
    for (index, line) in lines.iter().enumerate() {
        if let Some(why) = contract_problem(Shape::StreamLine, line) {
            return vec![bad(
                rule_of(&why),
                format!("line {index}: {}", rest_of(&why)),
            )];
        }
    }
    if lines.first().is_none_or(|line| line["type"] != "start") {
        return vec![bad(STREAM_START, "a stream begins with a start line")];
    }
    let Some(end_at) = lines.iter().position(|line| line["type"] == "end") else {
        return vec![bad(STREAM_END, "a stream without an end line was cut off")];
    };
    if end_at != lines.len() - 1 {
        return vec![bad(STREAM_AFTER, "no line follows the end line")];
    }
    let count = |kind: &str| lines.iter().filter(|line| line["type"] == kind).count();
    if count("start") != 1 || count("end") != 1 {
        return vec![bad(STREAM_TWICE, "a stream has one start and one end line")];
    }
    let mut out = Vec::new();
    let start = &lines[0];
    let result = &lines[end_at]["result"];
    let meta = &result["meta"];
    let id = text(&start["operation"]);
    let Some(operation) = catalog.operations.get(id.as_ref()) else {
        return vec![bad(
            STREAM_OPERATION,
            format!("start.operation {id} is not an operation of the catalog"),
        )];
    };
    let streams: Vec<&Value> = list(&operation["outputs"])
        .iter()
        .filter(|output| output["kind"] == "stream")
        .collect();
    if streams.is_empty() {
        out.push(bad(
            STREAM_NO_OUTPUT,
            format!("{id} declares no stream output"),
        ));
    }
    for key in [
        "tool",
        "toolVersion",
        "contract",
        "contractVersion",
        "schemaVersion",
    ] {
        if start[key] != meta[key] {
            out.push(bad(
                STREAM_AGREE,
                format!(
                    "the start line's {key} {} differs from the end result's {}",
                    text(&start[key]),
                    text(&meta[key])
                ),
            ));
        }
    }
    if start["operation"] != meta["operation"] {
        out.push(bad(
            STREAM_AGREE,
            "the start line's operation differs from the end result's",
        ));
    }
    if start["output"] != meta["output"] {
        out.push(bad(
            STREAM_AGREE,
            "the start line's output differs from the end result's",
        ));
    }
    if streams.len() > 1 && !has(start, "output") {
        out.push(bad(
            STREAM_OUTPUT,
            "start.output names the stream output when the operation declares more than one output",
        ));
    }
    let output = match start["output"].as_str() {
        None if has(start, "output") => None,
        None => (streams.len() == 1).then(|| streams[0]),
        Some(name) => streams
            .iter()
            .copied()
            .find(|output| name_of_ref(&text(&output["schemaRef"])) == name),
    };
    let Some(output) = output else {
        out.push(bad(
            STREAM_OUTPUT,
            format!(
                "start.output {} names none of the stream outputs",
                text(&start["output"])
            ),
        ));
        return out;
    };
    let empty = Map::new();
    let schemas = catalog
        .schemas
        .get(id.as_ref())
        .and_then(|answer| answer["schemas"].as_object())
        .unwrap_or(&empty);
    let events = name_of_ref(&text(&output["eventRef"])).to_string();
    for (index, line) in lines.iter().enumerate() {
        if line["type"] == "event"
            && let Some(why) = named_rejection(schemas, &events, &line["data"])
        {
            out.push(bad(
                STREAM_EVENT,
                format!(
                    "line {index}: event data does not follow {}: {why}",
                    text(&output["eventRef"])
                ),
            ));
        }
    }
    out.extend(envelope_problems(catalog, result, request));
    out
}
