//! The rules of `meta.included` for cut `many: true` included relation arrays (ATIP-0032 2.2 and 2.3).

use std::collections::BTreeSet;

use serde_json::Value;

use super::errors::step_problems;
use crate::catalog::{Catalog, name_of_ref};
use crate::check::input::query_of;
use crate::check::json::{escape_pointer, has, list, pointer_get, text};
use crate::check::{Request, bad};
use crate::id;

const INCLUDED_ON_2_0: &str = "included.on-2-0";
const INCLUDED_PATH_DUPLICATE: &str = "included.path-duplicate";
const INCLUDED_PATH_INVALID: &str = "included.path-invalid";
const INCLUDED_ORDER: &str = "included.order";
const INCLUDED_TOTAL: &str = "included.total";
const INCLUDED_LIMIT: &str = "included.limit";
const INCLUDED_NEXT_OPERATION: &str = "included.next-operation";
const INCLUDED_NEXT_ARGUMENTS: &str = "included.next-arguments";

/// The output `data` follows: the one `meta.output` names, or the operation's only one.
fn output_of<'o>(operation: &'o Value, meta: &Value) -> Option<&'o Value> {
    let outputs: Vec<&Value> = list(&operation["outputs"])
        .iter()
        .filter(|output| output.is_object() && output["batch"] != true)
        .collect();
    match meta["output"].as_str() {
        Some(name) => outputs
            .into_iter()
            .find(|output| name_of_ref(&text(&output["schemaRef"])) == name),
        None if outputs.len() == 1 => outputs.into_iter().next(),
        None => None,
    }
}

struct Candidate<'a> {
    path: String,
    len: usize,
    relation: &'a Value,
}

/// Every embedded `many: true` relation array in `data`, in record order then `query.relations` order.
fn collect_candidates<'a>(
    catalog: &'a Catalog,
    operation: &'a Value,
    envelope: &'a Value,
) -> Vec<Candidate<'a>> {
    if envelope["ok"] != true {
        return Vec::new();
    }
    let Some(query) = query_of(catalog, operation) else {
        return Vec::new();
    };
    let many_relations: Vec<&Value> = list(&query["relations"])
        .iter()
        .filter(|relation| relation["many"] == true)
        .collect();
    if many_relations.is_empty() {
        return Vec::new();
    }
    let data = &envelope["data"];
    let meta = &envelope["meta"];
    let op_id = text(&operation["operation"]);
    let mut records: Vec<(String, &Value)> = Vec::new();
    if let Some(records_ptr) =
        output_of(operation, meta).and_then(|output| output["fields"]["records"].as_str())
    {
        if let Some(target) = pointer_get(data, records_ptr) {
            match target {
                Value::Array(items) => {
                    for (index, item) in items.iter().enumerate() {
                        if item.is_object() {
                            records.push((format!("{records_ptr}/{index}"), item));
                        }
                    }
                }
                Value::Object(_) => records.push((records_ptr.to_string(), target)),
                _ => {}
            }
        }
    } else if id::split(&op_id).1 == "list" && data["items"].is_array() {
        for (index, item) in list(&data["items"]).iter().enumerate() {
            if item.is_object() {
                records.push((format!("/items/{index}"), item));
            }
        }
    } else if data.is_object() {
        records.push((String::new(), data));
    }

    let mut out = Vec::new();
    for (prefix, record) in records {
        for relation in &many_relations {
            let name = text(&relation["name"]);
            if let Some(Value::Array(items)) = record.get(name.as_ref()) {
                let path = format!("{prefix}/{}", escape_pointer(&name));
                out.push(Candidate {
                    path,
                    len: items.len(),
                    relation,
                });
            }
        }
    }
    out
}

/// Effective limit of a `many: true` relation for `request`: `include.<rel>.limit`, else `defaultLimit`, else `maxLimit`.
fn effective_limit(relation: &Value, request: Option<&Request>) -> Option<u64> {
    let name = text(&relation["name"]);
    if let Some(request) = request {
        request
            .arguments
            .get("include")
            .and_then(|include| include.get(name.as_ref()))
            .and_then(|options| options["limit"].as_u64())
            .or_else(|| relation["defaultLimit"].as_u64())
            .or_else(|| relation["maxLimit"].as_u64())
    } else {
        relation["maxLimit"].as_u64()
    }
}

/// ATIP-0032 2.2 & 2.3: `meta.included` and embedded `many: true` relation limits.
pub(crate) fn included_problems(
    catalog: &Catalog,
    operation: Option<&Value>,
    envelope: &Value,
    request: Option<&Request>,
) -> Vec<String> {
    let meta = &envelope["meta"];
    let mut out = Vec::new();
    if has(meta, "included") && meta["contractVersion"] == "2.0" {
        out.push(bad(
            INCLUDED_ON_2_0,
            "meta.included is not allowed on contract 2.0 (ATIP-0032 2.2)",
        ));
        return out;
    }

    let Some(operation) = operation else {
        return out;
    };
    let candidates = collect_candidates(catalog, operation, envelope);

    for candidate in &candidates {
        let name = text(&candidate.relation["name"]);
        let requested_include = request.and_then(|req| {
            req.arguments
                .get("include")
                .and_then(|include| include.get(name.as_ref()))
        });
        if request.is_some() && requested_include.is_none() {
            continue;
        }
        if let Some(limit) = effective_limit(candidate.relation, request)
            && candidate.len as u64 > limit
        {
            out.push(bad(
                INCLUDED_LIMIT,
                format!(
                    "{}: embedded many-relation array has {} items, over effective limit {limit} (ATIP-0032 2.2)",
                    candidate.path, candidate.len
                ),
            ));
        }
    }

    let included = list(&meta["included"]);
    if included.is_empty() {
        return out;
    }

    let mut seen = BTreeSet::new();
    let mut last_index: Option<usize> = None;
    for (index, entry) in included.iter().enumerate() {
        let path = text(&entry["path"]);
        if !seen.insert(path.as_ref().to_string()) {
            out.push(bad(
                INCLUDED_PATH_DUPLICATE,
                format!("meta.included[{index}]: path {path} appears twice (ATIP-0032 2.2)"),
            ));
            continue;
        }
        let Some((cand_idx, candidate)) = candidates
            .iter()
            .enumerate()
            .find(|(_, candidate)| candidate.path == path.as_ref())
        else {
            out.push(bad(
                INCLUDED_PATH_INVALID,
                format!(
                    "meta.included[{index}]: path {path} does not resolve to an included many-relation array in data (ATIP-0032 2.2)"
                ),
            ));
            continue;
        };
        let rel_name = text(&candidate.relation["name"]);
        if let Some(req) = request
            && !req
                .arguments
                .get("include")
                .and_then(Value::as_object)
                .is_some_and(|include| include.contains_key(rel_name.as_ref()))
        {
            out.push(bad(
                INCLUDED_PATH_INVALID,
                format!(
                    "meta.included[{index}]: relation {rel_name} was not requested in include (ATIP-0032 2.2)"
                ),
            ));
            continue;
        }
        if last_index.is_some_and(|previous| cand_idx < previous) {
            out.push(bad(
                INCLUDED_ORDER,
                format!(
                    "meta.included[{index}]: path {path} is out of record and query.relations order (ATIP-0032 2.2)"
                ),
            ));
        }
        last_index = Some(cand_idx);

        if let Some(total) = entry["total"].as_u64()
            && total <= candidate.len as u64
        {
            out.push(bad(
                INCLUDED_TOTAL,
                format!(
                    "meta.included[{index}]: total {total} must be strictly greater than embedded array length {} (ATIP-0032 2.2)",
                    candidate.len
                ),
            ));
        }
        if request.is_some() {
            if let Some(limit) = effective_limit(candidate.relation, request)
                && candidate.len as u64 != limit
            {
                out.push(bad(
                    INCLUDED_LIMIT,
                    format!(
                        "meta.included[{index}]: cut array at {path} has {} items, expected effective limit {limit} (ATIP-0032 2.2)",
                        candidate.len
                    ),
                ));
            }
        } else if candidate.len == 0 {
            out.push(bad(
                INCLUDED_LIMIT,
                format!("meta.included[{index}]: cut array at {path} is empty (ATIP-0032 2.2)"),
            ));
        }

        let next = &entry["next"];
        out.extend(step_problems(
            catalog,
            next,
            &format!("meta.included[{index}].next"),
        ));
        let target = text(&candidate.relation["collection"]);
        let expected_op = format!("{target}.list");
        let next_op = text(&next["operation"]);
        if catalog.operations.contains_key(next_op.as_ref()) && next_op != expected_op {
            out.push(bad(
                INCLUDED_NEXT_OPERATION,
                format!(
                    "meta.included[{index}].next: operation is {next_op}, expected {expected_op} (ATIP-0032 2.3)"
                ),
            ));
        }
        if has(&next["arguments"], "cursor") || has(&next["arguments"], "limit") {
            out.push(bad(
                INCLUDED_NEXT_ARGUMENTS,
                format!(
                    "meta.included[{index}].next: arguments must not carry cursor or limit (ATIP-0032 2.3)"
                ),
            ));
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use serde_json::{Map, json};

    use super::*;
    use crate::check::rule_of;

    fn catalog_with_default_limit(default_limit: Option<u64>) -> Catalog {
        let mut relation = json!({
            "name": "owners",
            "collection": "users",
            "many": true,
            "maxLimit": 20
        });
        if let Some(limit) = default_limit {
            relation["defaultLimit"] = json!(limit);
        }
        let mut catalog = Catalog {
            tree: json!({
                "kind": "tree",
                "binding": "cli",
                "level": "L1",
                "surface": "v1",
                "collections": [
                    {"collection": "members", "summary": "Members"},
                    {"collection": "users", "summary": "Users"}
                ],
                "operations": [
                    {"operation": "members.get", "summary": "Get", "effect": "read"},
                    {"operation": "users.list", "summary": "List", "effect": "read"}
                ]
            }),
            ..Catalog::default()
        };
        catalog.collections.insert(
            "members".into(),
            json!({
                "kind": "collection",
                "collection": "members",
                "summary": "Members",
                "query": {
                    "fields": [],
                    "relations": [relation],
                    "limits": {"depth": 1, "conditions": 4, "listItems": 10, "maxLimit": 50}
                },
                "operations": [{"operation": "members.get", "summary": "Get", "effect": "read"}]
            }),
        );
        catalog.collections.insert(
            "users".into(),
            json!({
                "kind": "collection",
                "collection": "users",
                "summary": "Users",
                "operations": [{"operation": "users.list", "summary": "List", "effect": "read"}]
            }),
        );
        catalog.operations.insert(
            "members.get".into(),
            json!({
                "kind": "operation",
                "operation": "members.get",
                "summary": "Get",
                "effect": "read",
                "arguments": ["id", "include"],
                "outputs": [{"schemaRef": "#/schemas/Member"}],
                "input": {"maxBytes": 4096},
                "examples": [{"id": "m1"}]
            }),
        );
        catalog.operations.insert(
            "users.list".into(),
            json!({
                "kind": "operation",
                "operation": "users.list",
                "summary": "List",
                "effect": "read",
                "arguments": ["limit", "cursor"],
                "outputs": [{"schemaRef": "#/schemas/UserList"}],
                "input": {"maxBytes": 4096},
                "examples": [{}]
            }),
        );
        catalog
    }

    fn req(args: Value) -> Request {
        Request {
            operation: Some("members.get".into()),
            arguments: args.as_object().cloned().unwrap_or_else(Map::new),
            batch: None,
            attempted: None,
        }
    }

    #[test]
    fn default_limit_bounds_embedded_array_and_valid_meta_included_passes() {
        let catalog = catalog_with_default_limit(Some(1));
        let op = catalog.operations.get("members.get");
        let request = req(json!({"id": "m1", "include": {"owners": {}}}));
        let ok_envelope = json!({
            "ok": true,
            "data": {"id": "m1", "owners": [{"id": "u1"}]},
            "meta": {
                "operation": "members.get",
                "contract": "atip/2",
                "contractVersion": "2.1",
                "schemaVersion": "1.0",
                "tool": "acme",
                "toolVersion": "1.0.0",
                "included": [{"path": "/owners", "next": {"operation": "users.list", "arguments": {}}}]
            }
        });
        assert!(included_problems(&catalog, op, &ok_envelope, Some(&request)).is_empty());

        let too_many = json!({
            "ok": true,
            "data": {"id": "m1", "owners": [{"id": "u1"}, {"id": "u2"}]},
            "meta": {
                "operation": "members.get",
                "contract": "atip/2",
                "contractVersion": "2.1",
                "schemaVersion": "1.0",
                "tool": "acme",
                "toolVersion": "1.0.0"
            }
        });
        let problems = included_problems(&catalog, op, &too_many, Some(&request));
        assert_eq!(problems.len(), 1);
        assert_eq!(rule_of(&problems[0]), INCLUDED_LIMIT);
    }

    #[test]
    fn cut_array_below_effective_limit_and_unrequested_relation_are_flagged() {
        let catalog = catalog_with_default_limit(Some(2));
        let op = catalog.operations.get("members.get");

        let short_cut = json!({
            "ok": true,
            "data": {"id": "m1", "owners": [{"id": "u1"}]},
            "meta": {
                "operation": "members.get",
                "contract": "atip/2",
                "contractVersion": "2.1",
                "schemaVersion": "1.0",
                "tool": "acme",
                "toolVersion": "1.0.0",
                "included": [{"path": "/owners", "total": 5, "next": {"operation": "users.list", "arguments": {}}}]
            }
        });
        let req_with = req(json!({"id": "m1", "include": {"owners": {}}}));
        let problems = included_problems(&catalog, op, &short_cut, Some(&req_with));
        assert_eq!(problems.len(), 1);
        assert_eq!(rule_of(&problems[0]), INCLUDED_LIMIT);

        let req_without = req(json!({"id": "m1"}));
        let problems = included_problems(&catalog, op, &short_cut, Some(&req_without));
        assert_eq!(problems.len(), 1);
        assert_eq!(rule_of(&problems[0]), INCLUDED_PATH_INVALID);
    }

    #[test]
    fn missing_operation_skips_path_resolution_on_2_1_but_flags_2_0() {
        let catalog = catalog_with_default_limit(Some(1));
        let on_2_1 = json!({
            "ok": true,
            "data": {"id": "m1", "owners": [{"id": "u1"}]},
            "meta": {
                "contract": "atip/2",
                "contractVersion": "2.1",
                "schemaVersion": "1.0",
                "tool": "acme",
                "toolVersion": "1.0.0",
                "included": [{"path": "/owners", "next": {"operation": "users.list", "arguments": {}}}]
            }
        });
        assert!(included_problems(&catalog, None, &on_2_1, None).is_empty());

        let mut on_2_0 = on_2_1;
        on_2_0["meta"]["contractVersion"] = json!("2.0");
        let problems = included_problems(&catalog, None, &on_2_0, None);
        assert_eq!(problems.len(), 1);
        assert_eq!(rule_of(&problems[0]), INCLUDED_ON_2_0);
    }
}
