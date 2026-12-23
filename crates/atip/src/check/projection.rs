//! The projection a request asks for, as the checker reads it (ATIP-0030 4, 5, ATIP-0032 2): which paths a record keeps, the
//! `meta.fields` it lists, and the schema the projected `data` follows. Paths are field path texts (ATIP-0029 1).

use std::collections::BTreeSet;

use serde_json::{Map, Value};

use super::json::{is_identifier, list, pointer_tokens, text, texts};
use crate::catalog::{Catalog, name_of_ref};

/// How deep the projected schema follows nested members before it leaves a node as it is: a schema that refers to itself
/// would never end.
const MAX_DEPTH: usize = 64;

/// One included relation.
#[derive(Debug, Clone)]
pub(crate) struct Relation {
    pub(crate) name: String,
    /// The member path: the name, with `[]` for a relation with `many`.
    pub(crate) member: String,
    /// The kept paths under the member; `None` keeps the related items whole.
    pub(crate) kept: Option<Vec<String>>,
}

/// The projection a request asks for.
#[derive(Debug, Clone)]
pub(crate) struct Plan {
    /// The top level of the output is projected (`fields` given or `fields.default` declared).
    pub(crate) top: bool,
    /// The top-level kept paths when projected.
    pub(crate) top_kept: Vec<String>,
    pub(crate) relations: Vec<Relation>,
    /// `meta.fields`, or `None` when no projection runs.
    pub(crate) meta: Option<Vec<String>>,
}

/// `parent` extended by the member `key` (and `[]`), spelled as ATIP-0029 1 writes it.
pub(crate) fn key_path(parent: &str, key: &str, array: bool) -> String {
    let spelled = if is_identifier(key) {
        if parent.is_empty() {
            key.to_string()
        } else {
            format!(".{key}")
        }
    } else {
        format!("[\"{}\"]", key.replace('\\', "\\\\").replace('"', "\\\""))
    };
    format!("{parent}{spelled}{}", if array { "[]" } else { "" })
}

/// Whether `path` equals or extends `prefix` (`prefix.x`, `prefix[…`).
fn extends(path: &str, prefix: &str) -> bool {
    path == prefix
        || path
            .strip_prefix(prefix)
            .is_some_and(|rest| rest.starts_with('.') || rest.starts_with('['))
}

/// Whether `kept` covers `path`: the path equals or extends a kept path.
fn covers(kept: &[String], path: &str) -> bool {
    kept.iter().any(|held| extends(path, held))
}

/// Whether `path` is a proper ancestor of a kept path.
fn ancestor_of_kept(kept: &[String], path: &str) -> bool {
    kept.iter().any(|held| held != path && extends(held, path))
}

/// `paths` in the order of ATIP-0030 4 rule 5: the `keep` paths first, in `keep` order; each other path at the position of
/// the longest declared entry it equals or extends; ties keep the given order; a path no entry matches goes last.
pub(crate) fn declaration_order(
    paths: &[String],
    declared: Option<(&[String], &[String])>,
) -> Vec<String> {
    let entry_of = |path: &str| -> usize {
        let Some((keep, entries)) = declared else {
            return 0;
        };
        if let Some(at) = keep.iter().position(|held| held == path) {
            return at;
        }
        let mut best: Option<usize> = None;
        for (index, entry) in entries.iter().enumerate() {
            if extends(path, entry) && best.is_none_or(|at| entry.len() > entries[at].len()) {
                best = Some(index);
            }
        }
        keep.len() + best.unwrap_or(entries.len())
    };
    let mut seen: BTreeSet<&str> = BTreeSet::new();
    let mut unique: Vec<(usize, &String)> = Vec::new();
    for path in paths {
        if seen.insert(path) {
            unique.push((entry_of(path), path));
        }
    }
    unique.sort_by_key(|(entry, _)| *entry);
    unique.into_iter().map(|(_, path)| path.clone()).collect()
}

/// The projection a request asks for (ATIP-0030 4 rule 1, ATIP-0032 2 rule 3). `arguments` is the request's input document.
pub(crate) fn selection_plan(
    catalog: &Catalog,
    operation: &Value,
    output: &Value,
    arguments: &Value,
) -> Plan {
    let fields = output["fields"].as_object();
    let requested = arguments["fields"].as_array().map(|items| {
        items
            .iter()
            .map(|item| text(item).into_owned())
            .collect::<Vec<_>>()
    });
    let default = fields
        .and_then(|fields| fields.get("default"))
        .filter(|value| value.is_array())
        .map(texts);
    let selected = requested.or(default);
    let top = selected.is_some();
    let keep = fields.map_or_else(Default::default, |fields| {
        texts(fields.get("keep").unwrap_or(&Value::Null))
    });
    let paths = fields.map_or_else(Default::default, |fields| {
        texts(fields.get("paths").unwrap_or(&Value::Null))
    });
    let mut relations = Vec::new();
    let query = operation["operation"]
        .as_str()
        .and_then(|id| catalog.query_of(id));
    let empty = Map::new();
    let include = arguments["include"].as_object().unwrap_or(&empty);
    for relation in query.map_or_else(Default::default, |query| list(&query["relations"])) {
        let name = text(&relation["name"]).into_owned();
        if !include.contains_key(&name) {
            continue;
        }
        let many = relation["many"] == true;
        let member = if many {
            format!("{name}[]")
        } else {
            name.clone()
        };
        let options = &include[&name];
        let effective = if options["fields"].is_array() {
            Some(texts(&options["fields"]))
        } else if relation["fields"].is_array() {
            Some(texts(&relation["fields"]))
        } else {
            None
        };
        let target = relation["collection"]
            .as_str()
            .and_then(|collection| catalog.target_fields(collection));
        let kept = effective.map(|effective| {
            let mut all = effective;
            if let Some((_, target_keep)) = &target {
                all.extend(target_keep.iter().cloned());
            }
            let declared = target
                .as_ref()
                .map(|(paths, keep)| (keep.as_slice(), paths.as_slice()));
            declaration_order(&all, declared)
                .into_iter()
                .map(|path| {
                    format!(
                        "{member}{}{path}",
                        if path.starts_with('[') { "" } else { "." }
                    )
                })
                .collect::<Vec<_>>()
        });
        relations.push(Relation { name, member, kept });
    }
    let top_kept = match &selected {
        Some(selected) => {
            let mut all = keep.clone();
            all.extend(selected.iter().cloned());
            let mut kept =
                declaration_order(&all, fields.map(|_| (keep.as_slice(), paths.as_slice())));
            for relation in &relations {
                match &relation.kept {
                    Some(paths) => kept.extend(paths.iter().cloned()),
                    None => kept.push(relation.name.clone()),
                }
            }
            let mut seen: BTreeSet<String> = BTreeSet::new();
            kept.retain(|path| seen.insert(path.clone()));
            kept
        }
        None => Vec::new(),
    };
    let projected: Vec<&Relation> = relations
        .iter()
        .filter(|relation| relation.kept.is_some())
        .collect();
    let meta = if top {
        Some(top_kept.clone())
    } else if projected.is_empty() {
        None
    } else {
        Some(
            projected
                .iter()
                .flat_map(|relation| relation.kept.clone().unwrap_or_default())
                .collect(),
        )
    };
    Plan {
        top,
        top_kept,
        relations,
        meta,
    }
}

/// Whether the member at `path` is present in a projected record (ATIP-0030 4 rule 2), by the scope the path is in.
pub(crate) fn present_in(plan: &Plan, path: &str) -> bool {
    for relation in &plan.relations {
        if !extends(path, &relation.name) {
            continue;
        }
        let Some(kept) = &relation.kept else {
            return true;
        };
        if path == relation.name || path == relation.member {
            return true;
        }
        return covers(kept, path) || ancestor_of_kept(kept, path);
    }
    if !plan.top {
        return true;
    }
    covers(&plan.top_kept, path) || ancestor_of_kept(&plan.top_kept, path)
}

/// `node` resolved through `$ref` and the null-admitting union, with the number of nullable wrappers around it.
fn unwrap<'s>(
    schemas: &'s Map<String, Value>,
    node: &'s Value,
) -> Option<(&'s Map<String, Value>, usize)> {
    let mut current = node;
    let mut wrappers = 0;
    for _ in 0..MAX_DEPTH {
        let object = current.as_object()?;
        if let Some(reference) = object.get("$ref").and_then(Value::as_str) {
            current = schemas.get(name_of_ref(reference))?;
            continue;
        }
        let branches = list(&current["anyOf"]);
        if branches.len() == 2
            && branches
                .iter()
                .any(|branch| branch.is_object() && branch["type"] == "null")
        {
            wrappers += 1;
            current = branches
                .iter()
                .find(|branch| !(branch.is_object() && branch["type"] == "null"))?;
            continue;
        }
        return Some((object, wrappers));
    }
    None
}

/// `schema` inside `wrappers` null-admitting unions.
fn wrap(schema: Value, wrappers: usize) -> Value {
    let mut out = schema;
    for _ in 0..wrappers {
        out = Value::Object(Map::from_iter([(
            "anyOf".to_string(),
            Value::Array(vec![out, serde_json::json!({"type": "null"})]),
        )]));
    }
    out
}

/// The record schema projected by the plan: `required` reduced to the present members in every object cut node, per
/// occurrence (ATIP-0030 5).
fn project_record(
    schemas: &Map<String, Value>,
    node: &Value,
    plan: &Plan,
    path: &str,
    depth: usize,
) -> Option<Value> {
    let Some((object, wrappers)) = unwrap(schemas, node) else {
        return node.is_object().then(|| node.clone());
    };
    if depth >= MAX_DEPTH {
        return Some(wrap(Value::Object(object.clone()), wrappers));
    }
    let is_array = object.get("type") == Some(&Value::from("array"))
        || (object
            .get("type")
            .and_then(Value::as_array)
            .is_some_and(|types| types.iter().any(|t| t == "array"))
            && object.contains_key("items"));
    if is_array {
        let mut out = object.clone();
        if let Some(items) = object.get("items") {
            let projected = project_record(schemas, items, plan, &format!("{path}[]"), depth + 1)
                .unwrap_or_else(|| items.clone());
            out.insert("items".into(), projected);
        }
        return Some(wrap(Value::Object(out), wrappers));
    }
    let Some(properties) = object.get("properties").and_then(Value::as_object) else {
        return Some(wrap(Value::Object(object.clone()), wrappers));
    };
    let mut projected = Map::new();
    for (key, child) in properties {
        let at = key_path(path, key, false);
        let value = if present_in(plan, &at) {
            project_record(schemas, child, plan, &at, depth + 1).unwrap_or_else(|| child.clone())
        } else {
            child.clone()
        };
        projected.insert(key.clone(), value);
    }
    let mut out = object.clone();
    out.insert("properties".into(), Value::Object(projected));
    if let Some(required) = object.get("required").and_then(Value::as_array) {
        let kept: Vec<Value> = required
            .iter()
            .filter(|member| present_in(plan, &key_path(path, &text(member), false)))
            .cloned()
            .collect();
        out.insert("required".into(), Value::Array(kept));
    }
    Some(wrap(Value::Object(out), wrappers))
}

/// The root schema of `output` with its record projected by the plan; the rest of `data` keeps its schema.
pub(crate) fn projected_root(schemas: &Map<String, Value>, output: &Value, plan: &Plan) -> Value {
    let tokens = pointer_tokens(&text(&output["fields"]["records"]));
    let root = serde_json::json!({"$ref": text(&output["schemaRef"])});
    walk(schemas, &root, &tokens, plan)
}

fn walk(schemas: &Map<String, Value>, node: &Value, rest: &[String], plan: &Plan) -> Value {
    let Some((object, wrappers)) = unwrap(schemas, node) else {
        return Value::Object(Map::new());
    };
    let Some((token, tail)) = rest.split_first() else {
        if object.get("type") == Some(&Value::from("array")) {
            let mut out = object.clone();
            if let Some(items) = object.get("items") {
                let projected =
                    project_record(schemas, items, plan, "", 0).unwrap_or_else(|| items.clone());
                out.insert("items".into(), projected);
            }
            return wrap(Value::Object(out), wrappers);
        }
        return project_record(schemas, node, plan, "", 0)
            .unwrap_or_else(|| Value::Object(object.clone()));
    };
    let mut properties = object
        .get("properties")
        .and_then(Value::as_object)
        .cloned()
        .unwrap_or_default();
    let child = properties.get(token).cloned().unwrap_or(Value::Null);
    properties.insert(token.clone(), walk(schemas, &child, tail, plan));
    let mut out = object.clone();
    out.insert("properties".into(), Value::Object(properties));
    wrap(Value::Object(out), wrappers)
}
