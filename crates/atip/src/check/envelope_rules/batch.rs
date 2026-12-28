//! The rules of a batch report.

use serde_json::{Map, Value};

use super::contract_problem;
use super::errors::code_entry;
use crate::catalog::{Catalog, name_of_ref};
use crate::check::json::{list, text};
use crate::check::validator::named_rejection;
use crate::check::{Request, bad};
use crate::condition::is_refusal;
use crate::schema::Shape;

const BATCH_INDEX: &str = "batch.index";
const BATCH_ORDER: &str = "batch.order";
const BATCH_TWO_FAILED: &str = "batch.two-failed";
const BATCH_COUNT: &str = "batch.count";
const BATCH_ITEM_ERROR: &str = "batch.item-error";
const BATCH_ITEM_DATA: &str = "batch.item-data";
const BATCH_INCOMPLETE: &str = "batch.incomplete-code";
const BATCH_NO_FAILURE: &str = "batch.success-with-failure";
const BATCH_SKIPPED: &str = "batch.skipped-without-failure";

/// CLI batches: the report's shape, order and its relation to the error.
pub(crate) fn batch_problems(
    catalog: &Catalog,
    operation: &Value,
    envelope: &Value,
    request: Option<&Request>,
) -> Vec<String> {
    let mut out = Vec::new();
    let data = &envelope["data"];
    if let Some(problem) = contract_problem(Shape::BatchReport, data) {
        return vec![problem];
    }
    let items = list(&data["items"]);
    for (index, item) in items.iter().enumerate() {
        if item["index"].as_f64() != Some(index as f64) {
            out.push(bad(
                BATCH_INDEX,
                format!("item {index} has index {}", text(&item["index"])),
            ));
        }
    }
    let rank = |status: &Value| match status.as_str() {
        Some("written" | "unchanged") => 0,
        Some("failed") => 1,
        _ => 2,
    };
    for pair in items.windows(2) {
        if rank(&pair[1]["status"]) < rank(&pair[0]["status"]) {
            out.push(bad(
                BATCH_ORDER,
                "items are written or unchanged, then at most one failed, then skipped",
            ));
        }
    }
    let failed: Vec<&Value> = items
        .iter()
        .filter(|item| item["status"] == "failed")
        .collect();
    if failed.len() > 1 {
        out.push(bad(BATCH_TWO_FAILED, "at most one item failed"));
    }
    if let Some(batch) = request.and_then(|request| request.batch.as_ref())
        && items.len() != batch.len()
    {
        out.push(bad(
            BATCH_COUNT,
            format!(
                "the report has {} items for {} submitted",
                items.len(),
                batch.len()
            ),
        ));
    }
    // An item's data follows one of the operation's single outputs: an operation may answer a written item and a dry
    // run with different reports (ATIP-0047 2.2 names no one output).
    let singles: Vec<&Value> = list(&operation["outputs"])
        .iter()
        .filter(|output| output.is_object() && output["batch"] != true)
        .collect();
    let empty = Map::new();
    let schemas = catalog
        .schemas
        .get(text(&operation["operation"]).as_ref())
        .and_then(|answer| answer["schemas"].as_object())
        .unwrap_or(&empty);
    for item in items {
        let error = &item["error"];
        if error.is_object() {
            match code_entry(catalog, &text(&error["code"])) {
                None => out.push(bad(
                    BATCH_ITEM_ERROR,
                    format!(
                        "item {}: {} is not in the registry",
                        text(&item["index"]),
                        text(&error["code"])
                    ),
                )),
                Some(entry) => {
                    if entry["refused"] != error["refused"]
                        || entry["retryable"] != error["retryable"]
                    {
                        out.push(bad(
                            BATCH_ITEM_ERROR,
                            format!(
                                "item {}: refused or retryable differs from the registry",
                                text(&item["index"])
                            ),
                        ));
                    }
                }
            }
            if error["refused"] == true
                && error["code"]
                    .as_str()
                    .is_some_and(|code| is_refusal(code) == Some(false))
            {
                out.push(bad(
                    BATCH_ITEM_ERROR,
                    format!(
                        "item {}: refused contradicts the condition",
                        text(&item["index"])
                    ),
                ));
            }
        }
        if let (Some(value), false) = (item.get("data"), singles.is_empty()) {
            let rejections: Vec<String> = singles
                .iter()
                .map_while(|single| {
                    let reference = text(&single["schemaRef"]);
                    named_rejection(schemas, name_of_ref(&reference), value)
                        .map(|why| format!("{reference}: {why}"))
                })
                .collect();
            if rejections.len() == singles.len() {
                out.push(bad(
                    BATCH_ITEM_DATA,
                    format!(
                        "item {}: data follows none of the operation's outputs ({})",
                        text(&item["index"]),
                        rejections.join("; ")
                    ),
                ));
            }
        }
    }
    let error = &envelope["error"];
    if failed.len() == 1 {
        let wanted = format!("/{}", text(&failed[0]["index"]));
        if !(error["code"] == "BATCH_INCOMPLETE"
            && error["field"] == wanted.as_str()
            && error["refused"] == false)
        {
            out.push(bad(
                BATCH_INCOMPLETE,
                "a failed item means BATCH_INCOMPLETE, refused false, field /<index>",
            ));
        }
    }
    if failed.is_empty() && envelope["ok"] == false {
        out.push(bad(
            BATCH_NO_FAILURE,
            "a batch with no failed item is a success",
        ));
    }
    if failed.is_empty()
        && envelope["ok"] == true
        && items.iter().any(|item| item["status"] == "skipped")
    {
        out.push(bad(BATCH_SKIPPED, "a skipped item follows a failed one"));
    }
    out
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::{BATCH_ITEM_DATA, batch_problems};
    use crate::Catalog;

    #[test]
    fn a_batch_item_follows_any_single_output_of_its_operation() {
        let mut catalog = Catalog::new("fake", "1.0.0");
        let operation = json!({"kind": "operation", "operation": "items.export", "effect": "write",
            "outputs": [{"schemaRef": "#/schemas/Written"}, {"schemaRef": "#/schemas/Preview"},
                {"batch": true, "schemaRef": "#/schemas/Batch"}]});
        catalog.insert(operation.clone());
        catalog.insert(json!({"kind": "schemas", "operation": "items.export", "schemas": {
            "Written": {"type": "object", "required": ["path"], "properties": {"path": {"type": "string"}}},
            "Preview": {"type": "object", "required": ["dryRun"], "properties": {"dryRun": {"const": true}}}}}));
        let report = |data: serde_json::Value| json!({"ok": true, "data": {"items": [{"index": 0, "status": "written", "data": data}]}});
        let item_data = |data| {
            batch_problems(&catalog, &operation, &report(data), None)
                .into_iter()
                .filter(|problem| problem.contains(BATCH_ITEM_DATA))
                .count()
        };
        assert_eq!(item_data(json!({"path": "out.parquet"})), 0);
        assert_eq!(item_data(json!({"dryRun": true})), 0);
        assert_eq!(item_data(json!({"other": 1})), 1);
    }
}
