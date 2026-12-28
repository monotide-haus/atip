//! The rules of the `fields` of an output (ATIP-0029 and ATIP-0030), and the paths they name.

use std::collections::BTreeSet;

use serde_json::{Map, Value, json};

use crate::catalog::{Catalog, cut_node, name_of_ref, path_segments};
use crate::check::bad;
use crate::check::json::{is_identifier, list, omit, pointer_tokens, same, text, texts};

const FIELDS_DEFAULT: &str = "fields.default-not-in-paths";
const FIELDS_KEEP: &str = "fields.keep-also-path";
const FIELDS_RECORDS: &str = "fields.records-leave-declared";
const FIELDS_PATH: &str = "fields.path-undeclared";
const FIELDS_ARRAY: &str = "fields.path-array-brackets";
const FIELDS_SPELLING: &str = "fields.path-spelling";
const FIELDS_CUT: &str = "fields.cut-node-not-projectable";

const CUT_ANNOTATIONS: [&str; 8] = [
    "title",
    "description",
    "default",
    "examples",
    "deprecated",
    "readOnly",
    "writeOnly",
    "$comment",
];

/// The schema a field path leads to in a record schema (ATIP-0029 1, ATIP-0030 3), or `None`.
pub(crate) fn resolve_path<'s>(
    schemas: &'s Map<String, Value>,
    record: &'s Value,
    path: &str,
) -> Option<&'s Value> {
    static EMPTY: Value = Value::Null;
    let segments = path_segments(path)?;
    let mut at: &Value = record;
    for (index, segment) in segments.iter().enumerate() {
        let properties = at["properties"].as_object();
        let next: &Value =
            if let Some(next) = properties.and_then(|properties| properties.get(&segment.key)) {
                next
            } else if index > 0
                && properties.is_none_or(Map::is_empty)
                && (at["additionalProperties"].is_object() || at["additionalProperties"] == true)
            {
                if at["additionalProperties"].is_object() {
                    &at["additionalProperties"]
                } else {
                    &EMPTY
                }
            } else {
                return None;
            };
        at = cut_node(schemas, Some(next)).unwrap_or(next);
        if segment.array {
            if at["type"] != "array" {
                return None;
            }
            let items = &at["items"];
            at = cut_node(schemas, Some(items)).unwrap_or(items);
        }
    }
    Some(at)
}

/// Why `node` is not a projectable cut node (ATIP-0030 5), or `None` when it is.
fn projectable_reason(node: Option<&Value>) -> Option<String> {
    let Some(object) = node.and_then(Value::as_object) else {
        return Some("a cut node is never a boolean schema".to_string());
    };
    let keys: Vec<&str> = object
        .keys()
        .map(String::as_str)
        .filter(|key| !CUT_ANNOTATIONS.contains(key))
        .collect();
    if keys == ["$ref"] {
        return None;
    }
    if keys == ["anyOf"] {
        let branches = list(&object["anyOf"]);
        let nullable = branches.len() == 2
            && branches.iter().any(|branch| {
                branch.is_object()
                    && same(&omit(branch, &CUT_ANNOTATIONS), &json!({"type": "null"}))
            });
        return (!nullable).then(|| {
            "an anyOf cut node has exactly two branches, one of them {\"type\": \"null\"}"
                .to_string()
        });
    }
    let types: Vec<&Value> = match &object.get("type") {
        Some(Value::Array(types)) => types.iter().collect(),
        Some(other) => vec![other],
        None => vec![&Value::Null],
    };
    let kind = if types.len() == 2 && types.iter().any(|t| **t == "null") {
        types
            .iter()
            .find(|t| ***t != "null")
            .and_then(|t| t.as_str())
    } else if types.len() == 1 {
        types[0].as_str()
    } else {
        None
    };
    let allowed: &[&str] = match kind {
        Some("object") => &["type", "properties", "required", "additionalProperties"],
        Some("array") => &["type", "items", "minItems", "maxItems"],
        _ => {
            return Some(
                "a cut node is an object or array schema, a $ref or a nullable union".to_string(),
            );
        }
    };
    let extra: Vec<&str> = keys
        .into_iter()
        .filter(|key| !allowed.contains(key))
        .collect();
    (!extra.is_empty()).then(|| {
        format!(
            "{} cut nodes use only {}; this one has {}",
            kind.unwrap_or_default(),
            allowed.join(", "),
            extra.join(", ")
        )
    })
}

/// The projectability of every schema `node` reaches through `$ref`, the null-admitting union and `items` (ATIP-0030 5).
fn cut_problems(
    schemas: &Map<String, Value>,
    node: Option<&Value>,
    label: &str,
    out: &mut Vec<String>,
) {
    let mut seen: BTreeSet<&str> = BTreeSet::new();
    let mut current = node;
    for _ in 0..50 {
        let Some(node) = current else {
            return;
        };
        if let Some(why) = projectable_reason(Some(node)) {
            let problem = bad(
                FIELDS_CUT,
                format!("{label} is not a projectable cut node: {why} (ATIP-0030 5)"),
            );
            if !out.contains(&problem) {
                out.push(problem);
            }
            return;
        }
        let Some(object) = node.as_object() else {
            return;
        };
        if let Some(reference) = object.get("$ref").and_then(Value::as_str) {
            let name = name_of_ref(reference);
            if !seen.insert(name) {
                return;
            }
            current = schemas.get(name);
        } else if let Some(branches) = object.get("anyOf").and_then(Value::as_array) {
            current = branches
                .iter()
                .find(|branch| !(branch.is_object() && branch["type"] == "null"));
        } else if object.get("type") == Some(&json!("array"))
            || object
                .get("type")
                .and_then(Value::as_array)
                .is_some_and(|types| types.contains(&json!("array")))
        {
            current = object.get("items");
        } else {
            return;
        }
    }
}

/// ATIP-0030 7 rule 10: the declared `fields` of an output are consistent.
pub(crate) fn fields_problems(
    catalog: &Catalog,
    operation: &Value,
    output: &Value,
    schemas: &Map<String, Value>,
    at: &str,
    out: &mut Vec<String>,
) {
    let fields = &output["fields"];
    let paths = texts(&fields["paths"]);
    let keep = texts(&fields["keep"]);
    for path in texts(&fields["default"]) {
        if !paths.contains(&path) {
            out.push(bad(
                FIELDS_DEFAULT,
                format!("{at}: default path {path} is not in paths (ATIP-0030 7 rule 10)"),
            ));
        }
    }
    for path in &keep {
        if paths.contains(path) {
            out.push(bad(
                FIELDS_KEEP,
                format!("{at}: {path} is both kept and selectable (ATIP-0030 7 rule 10)"),
            ));
        }
    }
    let Some(root) = schemas.get(name_of_ref(&text(&output["schemaRef"]))) else {
        return;
    };
    cut_problems(schemas, Some(root), &format!("{at}: the root schema"), out);
    let mut current = cut_node(schemas, Some(root));
    for token in pointer_tokens(&text(&fields["records"])) {
        let next = current.and_then(|node| node["properties"].get(&token));
        if let Some(next) = next {
            cut_problems(
                schemas,
                Some(next),
                &format!("{at}: the schema at {token}"),
                out,
            );
        }
        current = next.and_then(|next| cut_node(schemas, Some(next)));
        if current.is_none() {
            out.push(bad(
                FIELDS_RECORDS,
                format!(
                    "{at}: records {} leaves the declared members at {token} (ATIP-0030 7 rule 10)",
                    text(&fields["records"])
                ),
            ));
            return;
        }
    }
    if current.is_some_and(|node| node["type"] == "array") {
        current = current.and_then(|node| cut_node(schemas, node.get("items")));
    }
    for path in paths.iter().chain(&keep) {
        let Some(segments) = path_segments(path) else {
            continue;
        };
        let mut at_node = current;
        for (index, segment) in segments.iter().enumerate() {
            let Some(node) = at_node else {
                break;
            };
            let properties = node["properties"].as_object();
            let declared =
                properties.is_some_and(|properties| properties.contains_key(&segment.key));
            let identifier = is_identifier(&segment.key);
            if segment.bracket == identifier {
                out.push(bad(
                    FIELDS_SPELLING,
                    format!(
                        "{at}: {path} writes {} {} (ATIP-0029 2 rule 14)",
                        segment.key,
                        if segment.bracket {
                            "in brackets although it is an identifier"
                        } else {
                            "without brackets although it is not an identifier"
                        }
                    ),
                ));
            }
            if !declared {
                let map_node = node["additionalProperties"].is_object()
                    || node["additionalProperties"] == true;
                if map_node && index > 0 && properties.is_none_or(Map::is_empty) {
                    at_node = node
                        .get("additionalProperties")
                        .filter(|value| value.is_object())
                        .and_then(|value| cut_node(schemas, Some(value)));
                    if segment.array {
                        at_node = at_node.and_then(|value| cut_node(schemas, value.get("items")));
                    }
                    continue;
                }
                out.push(bad(
                    FIELDS_PATH,
                    format!(
                        "{at}: path {path} names {}, which is not declared (ATIP-0030 7 rule 10)",
                        segment.key
                    ),
                ));
                break;
            }
            let member = properties.and_then(|properties| properties.get(&segment.key));
            at_node = cut_node(schemas, member);
            if segment.array {
                if !at_node.is_some_and(|value| value["type"] == "array") {
                    out.push(bad(
                        FIELDS_ARRAY,
                        format!(
                            "{at}: path {path} goes through {}[] but it is not an array (ATIP-0029 1)",
                            segment.key
                        ),
                    ));
                    break;
                }
                at_node = at_node.and_then(|value| cut_node(schemas, value.get("items")));
            } else if at_node.is_some_and(|value| value["type"] == "array")
                && index < segments.len() - 1
            {
                out.push(bad(
                    FIELDS_ARRAY,
                    format!(
                        "{at}: path {path} goes through the array {} without [] (ATIP-0029 1)",
                        segment.key
                    ),
                ));
                break;
            }
            if index < segments.len() - 1 {
                cut_problems(
                    schemas,
                    member,
                    &format!("{at}: {}, an ancestor of {path}", segment.key),
                    out,
                );
            }
        }
    }
    // The cut nodes of the relations are projectable too (ATIP-0032 2 rule 5).
    if let Some(query) = crate::check::input::query_of(catalog, operation) {
        for relation in list(&query["relations"]) {
            let name = text(&relation["name"]);
            if let Some(member) = current.and_then(|node| node["properties"].get(name.as_ref())) {
                cut_problems(
                    schemas,
                    Some(member),
                    &format!("{at}: relation {name}"),
                    out,
                );
            }
        }
    }
}
