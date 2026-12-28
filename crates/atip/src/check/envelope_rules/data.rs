//! The rules of an answer's `data`: its output schema and the projection of fields (ATIP-0029 and ATIP-0030).

use std::collections::BTreeSet;

use serde_json::{Map, Value, json};

use super::batch::batch_problems;
use super::deepest;
use crate::catalog::{Catalog, cut_node, name_of_ref};
use crate::check::input::query_of;
use crate::check::json::{has, list, pointer_get, pointer_tokens, text, texts};
use crate::check::projection::{Plan, key_path, present_in, projected_root, selection_plan};
use crate::check::validator::{describe, user_validator};
use crate::check::{Request, bad};

const DATA_OUTPUT: &str = "data.output-unknown";
const DATA_SCHEMA: &str = "data.schema";
const FIELDS_ORDER: &str = "fields.meta-order";
const FIELDS_NONE: &str = "fields.meta-without-declaration";
const FIELDS_META: &str = "fields.meta-differs";
const FIELDS_RELATION_ONLY: &str = "fields.meta-relation-only";
const FIELDS_LEAK: &str = "fields.record-holds-unselected";
const FIELDS_RELATION: &str = "fields.relation-unprojected";
const FIELDS_UNDECLARED: &str = "fields.meta-lists-undeclared";
const FIELDS_KEEP: &str = "fields.keep-missing-from-meta";
const FIELDS_ABSENT: &str = "fields.projection-without-meta";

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

/// The paths `meta.fields` may hold: selectable or kept in the output and the target of each relation.
fn declared_field_paths(catalog: &Catalog, operation: &Value, output: &Value) -> BTreeSet<String> {
    let mut set: BTreeSet<String> = texts(&output["fields"]["paths"])
        .into_iter()
        .chain(texts(&output["fields"]["keep"]))
        .collect();
    if let Some(query) = query_of(catalog, operation) {
        for relation in list(&query["relations"]) {
            let name = text(&relation["name"]).into_owned();
            let member = if relation["many"] == true {
                format!("{name}[]")
            } else {
                name.clone()
            };
            set.insert(name);
            if let Some((paths, keep)) = relation["collection"]
                .as_str()
                .and_then(|collection| catalog.target_fields(collection))
            {
                for path in paths.iter().chain(&keep) {
                    set.insert(format!("{member}.{path}"));
                }
            }
        }
    }
    set
}

pub(crate) fn data_problems(
    catalog: &Catalog,
    operation: &Value,
    envelope: &Value,
    request: Option<&Request>,
) -> Vec<String> {
    let meta = &envelope["meta"];
    let mut out = Vec::new();
    if envelope["ok"] == true && operation["operation"] == "schema" {
        return out;
    }
    let data = &envelope["data"];
    let is_batch = data["items"].is_array()
        && list(&operation["outputs"])
            .iter()
            .any(|output| output["batch"] == true);
    if is_batch {
        return batch_problems(catalog, operation, envelope, request);
    }
    if envelope["ok"] == false && !has(envelope, "data") {
        return out;
    }
    let Some(output) = output_of(operation, meta) else {
        if list(&operation["outputs"])
            .iter()
            .filter(|output| output.is_object() && output["batch"] != true)
            .count()
            > 1
        {
            out.push(bad(
                DATA_OUTPUT,
                "meta.output names none of the operation's outputs (more than one is declared)",
            ));
        } else if has(meta, "output") {
            out.push(bad(
                DATA_OUTPUT,
                format!(
                    "meta.output {} names none of the operation's outputs",
                    text(&meta["output"])
                ),
            ));
        }
        return out;
    };
    let empty = Map::new();
    let schemas = catalog
        .schemas
        .get(text(&meta["operation"]).as_ref())
        .and_then(|answer| answer["schemas"].as_object())
        .unwrap_or(&empty);
    let fields = output["fields"].as_object();
    let mut plan: Option<Plan> = None;
    if let Some(fields) = fields {
        let arguments = match request {
            Some(request) => Value::Object(request.arguments.clone()),
            None => infer_arguments(catalog, operation, fields, meta),
        };
        plan = Some(selection_plan(catalog, operation, output, &arguments));
        if request.is_none()
            && meta["fields"].is_array()
            && plan.as_ref().is_some_and(|plan| plan.meta.is_none())
        {
            plan = None;
        }
    }
    let planned = plan.as_ref().filter(|plan| plan.meta.is_some());
    let root = match planned {
        Some(planned) => projected_root(schemas, output, planned),
        None => json!({"$ref": text(&output["schemaRef"])}),
    };
    if let Some((at, text_of)) = rooted_rejection(schemas, &root, data) {
        let bare: Vec<&str> = planned.map_or_else(Default::default, |planned| {
            planned
                .relations
                .iter()
                .filter(|relation| relation.kept.is_none())
                .map(|relation| relation.name.as_str())
                .collect()
        });
        let unprojected = bare.iter().any(|name| {
            let token = format!("/{name}");
            at.match_indices(&token).any(|(start, _)| {
                let after = &at[start + token.len()..];
                after.is_empty() || after.starts_with('/')
            })
        });
        let rule = if unprojected {
            FIELDS_RELATION
        } else {
            DATA_SCHEMA
        };
        let tolerated = envelope["ok"] == false && envelope["error"]["refused"] == false;
        if envelope["ok"] == true || !tolerated {
            out.push(bad(
                rule,
                format!(
                    "data does not follow {}{}: {text_of}",
                    text(&output["schemaRef"]),
                    if planned.is_some() {
                        " as projected"
                    } else {
                        ""
                    }
                ),
            ));
        }
    }
    if let Some(listed) = meta["fields"].as_array() {
        match (fields, &plan) {
            (None, _) => out.push(bad(
                FIELDS_NONE,
                "meta.fields on an operation whose output declares no fields",
            )),
            (Some(_), plan) => {
                let listed: Vec<String> =
                    listed.iter().map(|path| text(path).into_owned()).collect();
                out.extend(projection_problems(
                    catalog,
                    operation,
                    output,
                    plan.as_ref(),
                    data,
                    &listed,
                    request.is_some(),
                ));
            }
        }
    } else if plan.as_ref().is_some_and(|plan| plan.meta.is_some()) && request.is_some() {
        out.push(bad(
            FIELDS_ABSENT,
            "a projection ran, so meta.fields lists the kept paths (ATIP-0030 1.1)",
        ));
    }
    out
}

/// Why `root` (a schema whose `#/schemas/X` references resolve in `schemas`) rejects `value`: the deepest issue's pointer
/// and the text. `None` when it accepts it.
fn rooted_rejection(
    schemas: &Map<String, Value>,
    root: &Value,
    value: &Value,
) -> Option<(String, String)> {
    let mut with_root = schemas.clone();
    let name = "__Root";
    with_root.insert(name.to_string(), root.clone());
    match user_validator(&with_root, name) {
        Ok(validator) => {
            let lines: Vec<String> = validator
                .iter_errors(value)
                .map(|error| {
                    let at = error.instance_path().to_string();
                    format!("{} {error}", if at.is_empty() { "/" } else { &at })
                })
                .collect();
            let at = deepest(&lines).map(|(at, _)| at.to_string())?;
            Some((at, describe(lines).unwrap_or_default()))
        }
        Err(error) => Some((String::new(), error)),
    }
}

/// The input arguments a projected answer implies when the request is unknown: `fields` from the paths outside the
/// relations, `include` from the relation paths.
fn infer_arguments(
    catalog: &Catalog,
    operation: &Value,
    fields: &Map<String, Value>,
    meta: &Value,
) -> Value {
    let listed = texts(&meta["fields"]);
    let mut out = Map::new();
    let relations: Vec<&Value> = query_of(catalog, operation)
        .map_or_else(Default::default, |query| {
            list(&query["relations"]).iter().collect()
        });
    let names: Vec<String> = relations
        .iter()
        .map(|relation| text(&relation["name"]).into_owned())
        .collect();
    let under = |path: &str| -> Option<&String> {
        names.iter().find(|name| {
            path == name.as_str()
                || path.starts_with(&format!("{name}["))
                || path.starts_with(&format!("{name}."))
        })
    };
    let keep = texts(fields.get("keep").unwrap_or(&Value::Null));
    let top: Vec<&String> = listed.iter().filter(|path| under(path).is_none()).collect();
    if !top.is_empty() {
        out.insert(
            "fields".into(),
            json!(
                top.into_iter()
                    .filter(|path| !keep.contains(path))
                    .collect::<Vec<_>>()
            ),
        );
    }
    let mut include = Map::new();
    for (name, relation) in names.iter().zip(&relations) {
        let mine: Vec<&String> = listed
            .iter()
            .filter(|path| under(path) == Some(name))
            .collect();
        if mine.is_empty() {
            continue;
        }
        let target_keep = relation["collection"]
            .as_str()
            .and_then(|collection| catalog.target_fields(collection))
            .map_or_else(Default::default, |(_, keep)| keep);
        let selected: Vec<String> = mine
            .iter()
            .filter(|path| **path != name)
            .map(|path| {
                let rest = &path[name.len()..];
                let rest = rest.strip_prefix("[]").unwrap_or(rest);
                rest.strip_prefix('.').unwrap_or(rest).to_string()
            })
            .filter(|path| !path.is_empty() && !target_keep.contains(path))
            .collect();
        let options = if mine.contains(&name) {
            json!({})
        } else {
            json!({ "fields": selected })
        };
        include.insert(name.clone(), options);
    }
    if !include.is_empty() {
        out.insert("include".into(), Value::Object(include));
    }
    Value::Object(out)
}

/// Whether `path` is a key of a declared map: it extends a declared entry whose schema is a map (ATIP-0030 3).
fn is_map_key(
    catalog: &Catalog,
    operation: &Value,
    output: &Value,
    declared: &BTreeSet<String>,
    path: &str,
) -> bool {
    let Some(schemas) = catalog
        .schemas
        .get(text(&operation["operation"]).as_ref())
        .and_then(|answer| answer["schemas"].as_object())
    else {
        return false;
    };
    let mut record = cut_node(
        schemas,
        schemas.get(name_of_ref(&text(&output["schemaRef"]))),
    );
    for token in pointer_tokens(&text(&output["fields"]["records"])) {
        record = record.and_then(|node| cut_node(schemas, node["properties"].get(&token)));
    }
    if record.is_some_and(|node| node["type"] == "array") {
        record = record.and_then(|node| cut_node(schemas, node.get("items")));
    }
    let Some(record) = record else {
        return false;
    };
    let is_map = |node: &Value| {
        (node["additionalProperties"].is_object() || node["additionalProperties"] == true)
            && node["properties"].as_object().is_none_or(Map::is_empty)
    };
    declared.iter().any(|entry| {
        (path.starts_with(&format!("{entry}.")) || path.starts_with(&format!("{entry}[")))
            && crate::check::catalog_rules::resolve_path(schemas, record, entry).is_some_and(is_map)
    })
}

/// ATIP-0030 4: `meta.fields` and the records follow the plan.
fn projection_problems(
    catalog: &Catalog,
    operation: &Value,
    output: &Value,
    plan: Option<&Plan>,
    data: &Value,
    listed: &[String],
    known: bool,
) -> Vec<String> {
    let fields = &output["fields"];
    let mut problems = Vec::new();
    let declared = declared_field_paths(catalog, operation, output);
    for path in listed {
        if !declared.contains(path) && !is_map_key(catalog, operation, output, &declared, path) {
            problems.push(bad(
                FIELDS_UNDECLARED,
                format!("meta.fields lists {path}, which the output does not declare"),
            ));
        }
    }
    if !problems.is_empty() {
        return problems;
    }
    let distinct: BTreeSet<&String> = listed.iter().collect();
    if distinct.len() != listed.len() {
        problems.push(bad(FIELDS_META, "meta.fields lists a path twice"));
    }
    let Some(plan) = plan else {
        problems.push(bad(
            FIELDS_META,
            "meta.fields on an answer that no projection ran for",
        ));
        return problems;
    };
    let Some(expected) = &plan.meta else {
        problems.push(bad(
            FIELDS_META,
            "meta.fields on an answer that no projection ran for",
        ));
        return problems;
    };
    let in_relation = |path: &str| {
        plan.relations.iter().any(|relation| {
            path == relation.name
                || path.starts_with(&format!("{}[", relation.name))
                || path.starts_with(&format!("{}.", relation.name))
        })
    };
    let keep = texts(&fields["keep"]);
    let sorted = |paths: &[String]| -> Vec<String> {
        let set: BTreeSet<&String> = paths.iter().collect();
        set.into_iter().cloned().collect()
    };
    let as_json = |paths: &[String]| {
        Value::Array(
            paths
                .iter()
                .map(|path| Value::from(path.as_str()))
                .collect(),
        )
    };
    if !plan.top && listed.iter().any(|path| !in_relation(path)) {
        problems.push(bad(FIELDS_RELATION_ONLY, "a relation-only selection lists only the relation's kept paths in meta.fields, nothing for the top level (ATIP-0032 2 rule 6)"));
    } else if let (true, Some(missing)) =
        (plan.top, keep.iter().find(|held| !listed.contains(held)))
    {
        problems.push(bad(
            FIELDS_KEEP,
            format!("the kept path {missing} is missing from meta.fields"),
        ));
    } else if sorted(listed) != sorted(expected) {
        problems.push(bad(
            FIELDS_META,
            format!(
                "meta.fields {} is not the kept paths {}{}",
                as_json(listed),
                as_json(expected),
                if known {
                    ""
                } else {
                    " (as implied by the answer)"
                }
            ),
        ));
    } else if listed != expected.as_slice() {
        problems.push(bad(
            FIELDS_ORDER,
            format!("meta.fields {} lists the kept paths in another order than the declarations give: {} (ATIP-0030 4 rule 5)", as_json(listed), as_json(expected)),
        ));
    }
    if !problems.is_empty() {
        return problems;
    }
    let Some(there) = pointer_get(data, &text(&fields["records"])) else {
        return problems;
    };
    let records: Vec<&Value> = match there {
        Value::Array(items) => items.iter().collect(),
        other => vec![other],
    };
    for (index, record) in records.into_iter().enumerate() {
        let mut stack: Vec<(&Value, String)> = vec![(record, String::new())];
        while let Some((value, path)) = stack.pop() {
            match value {
                Value::Array(items) => {
                    stack.extend(items.iter().rev().map(|item| (item, path.clone())));
                }
                Value::Object(object) => {
                    let mut children = Vec::new();
                    for (key, child) in object {
                        let at = key_path(&path, key, false);
                        if path.is_empty() && plan.relations.is_empty() && !plan.top {
                            continue;
                        }
                        if !present_in(plan, &at) && !(path.is_empty() && !plan.top) {
                            problems.push(bad(FIELDS_LEAK, format!("record {index} holds {at}, which no selected path covers (ATIP-0030 4)")));
                        } else if child.is_object() || child.is_array() {
                            let next = if child.is_array() {
                                format!("{at}[]")
                            } else {
                                at
                            };
                            children.push((child, next));
                        }
                    }
                    stack.extend(children.into_iter().rev());
                }
                _ => {}
            }
        }
    }
    problems
}
