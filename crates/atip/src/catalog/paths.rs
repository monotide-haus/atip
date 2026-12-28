//! Field paths over schemas, the cut nodes they reach and the schemas relaxed for projection.

use serde_json::{Map, Value, json};

use super::Catalog;
use super::arguments::{list, name_of};
use super::schemas::name_of_ref;
use crate::error::pointer_tokens;

impl Catalog {
    /// The selectable and kept paths of a collection's items: the `fields` its `list` (else `get`) output declares.
    pub fn target_fields(&self, collection: &str) -> Option<(Vec<String>, Vec<String>)> {
        ["list", "get"].into_iter().find_map(|verb| {
            let operation = self.operations.get(&format!("{collection}.{verb}"))?;
            list(&operation["outputs"]).iter().find_map(|output| {
                let fields = output["fields"].as_object()?;
                let strings = |key: &str| {
                    fields
                        .get(key)
                        .map_or_else(Default::default, list)
                        .iter()
                        .filter_map(Value::as_str)
                        .map(str::to_string)
                        .collect::<Vec<_>>()
                };
                Some((strings("paths"), strings("keep")))
            })
        })
    }

    /// The output schemas of an operation with `required` removed from every object cut node at and below the records
    /// of an output that declares `fields`, and below each relation of the collection (ATIP-0030 5, ATIP-0032 2 rule 5): the
    /// components of a derived surface.
    pub fn relaxed_schemas(&self, operation: &Value, answer: &Value) -> Map<String, Value> {
        let mut schemas = answer["schemas"].as_object().cloned().unwrap_or_default();
        let id = operation["operation"].as_str().unwrap_or_default();
        let relations = self
            .query_of(id)
            .map_or_else(Default::default, |query| list(&query["relations"]).to_vec());
        let mut targets: Vec<Location> = Vec::new();
        for output in list(&operation["outputs"]) {
            let Some(fields) = output["fields"].as_object() else {
                continue;
            };
            let declared = &schemas;
            let root = name_of_ref(output["schemaRef"].as_str().unwrap_or_default());
            let mut current = cut(declared, Location::named(root));
            for token in pointer_tokens(
                fields
                    .get("records")
                    .and_then(Value::as_str)
                    .unwrap_or_default(),
            )
            .unwrap_or_default()
            {
                current = current.and_then(|location| {
                    let node = location.resolve(declared)?;
                    node.get("properties")?.get(&token)?;
                    cut(declared, location.child(&["properties", &token]))
                });
            }
            current = current.and_then(|location| {
                let node = location.resolve(declared)?;
                if node["type"] == json!("array") {
                    cut(declared, location.child(&["items"]))
                } else {
                    Some(location)
                }
            });
            let Some(record) = current else {
                continue;
            };
            targets.push(record.clone());
            let paths: Vec<&str> = ["paths", "keep", "default"]
                .into_iter()
                .flat_map(|key| fields.get(key).map_or(&[][..], list))
                .filter_map(Value::as_str)
                .collect();
            walk_paths(declared, &record, &paths, &mut targets);
            for relation in &relations {
                let name = name_of(relation);
                let member = record.resolve(declared).and_then(|node| {
                    node.get("properties")?.get(name)?;
                    cut(declared, record.child(&["properties", name]))
                });
                let item = member.and_then(|location| {
                    let node = location.resolve(declared)?;
                    if node["type"] == json!("array") {
                        cut(declared, location.child(&["items"]))
                    } else {
                        Some(location)
                    }
                });
                let Some(item) = item else {
                    continue;
                };
                targets.push(item.clone());
                if let Some((paths, keep)) = relation["collection"]
                    .as_str()
                    .and_then(|collection| self.target_fields(collection))
                {
                    let all: Vec<&str> = paths.iter().chain(&keep).map(String::as_str).collect();
                    walk_paths(declared, &item, &all, &mut targets);
                }
            }
        }
        for target in targets {
            if let Some(node) = target.resolve_mut(&mut schemas)
                && node["type"] != json!("array")
                && let Some(object) = node.as_object_mut()
            {
                object.remove("required");
            }
        }
        schemas
    }
}

/// How deep a cut node may sit behind `$ref`s and null-admitting unions before the walk gives up: a schema that refers
/// to itself in a loop resolves to nothing.
const CUT_DEPTH: usize = 50;

/// The schema of a cut node's resolution (ATIP-0030 5): through `$ref` (`#/schemas/<Name>`) and a `null`-admitting
/// two-branch `anyOf` to the object or array schema; `None` when it resolves to nothing.
pub fn cut_node<'s>(schemas: &'s Map<String, Value>, node: Option<&'s Value>) -> Option<&'s Value> {
    let mut current = node?;
    for _ in 0..CUT_DEPTH {
        let object = current.as_object()?;
        if let Some(reference) = object.get("$ref").and_then(Value::as_str) {
            current = schemas.get(name_of_ref(reference))?;
        } else if let Some((_, branch)) = nullable_branch(object) {
            current = branch;
        } else {
            return Some(current);
        }
    }
    None
}

/// The branch that is not `{"type": "null"}` of a two-branch `anyOf` that admits `null`, with its index.
fn nullable_branch(object: &Map<String, Value>) -> Option<(usize, &Value)> {
    object
        .get("anyOf")
        .and_then(Value::as_array)
        .filter(|branches| {
            branches.len() == 2
                && branches
                    .iter()
                    .any(|branch| branch["type"] == json!("null"))
        })?
        .iter()
        .enumerate()
        .find(|(_, branch)| branch["type"] != json!("null"))
}

/// One segment of a field path (ATIP-0029 1): the member, and whether `[]` follows it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PathSegment {
    pub key: String,
    /// `[]` follows: the member is an array whose elements the path goes into.
    pub array: bool,
    /// The member is written in brackets (`["display-name"]`).
    pub bracket: bool,
}

/// The segments of a field path (ATIP-0029 1), or `None` when it is not one.
pub fn path_segments(path: &str) -> Option<Vec<PathSegment>> {
    let mut out = Vec::new();
    let mut rest = path;
    while !rest.is_empty() {
        let (key, bracket, after) = if let Some(inner) = rest.strip_prefix("[\"") {
            let mut key = String::new();
            let mut chars = inner.char_indices();
            let end = loop {
                let (at, c) = chars.next()?;
                match c {
                    '"' => break at,
                    '\\' => {
                        let (_, escaped) = chars.next()?;
                        if escaped != '"' && escaped != '\\' {
                            return None;
                        }
                        key.push(escaped);
                    }
                    '\0' => return None,
                    c => key.push(c),
                }
            };
            let after = inner[end + 1..].strip_prefix(']')?;
            (key, true, after)
        } else {
            let dotted = rest.strip_prefix('.');
            if dotted.is_some() == out.is_empty() {
                return None;
            }
            let body = dotted.unwrap_or(rest);
            let end = body
                .char_indices()
                .find(|&(at, c)| {
                    !(c.is_ascii_alphabetic() || c == '_' || (at > 0 && c.is_ascii_digit()))
                })
                .map_or(body.len(), |(at, _)| at);
            if end == 0 {
                return None;
            }
            (body[..end].to_string(), false, &body[end..])
        };
        let (array, after) = match after.strip_prefix("[]") {
            Some(after) => (true, after),
            None => (false, after),
        };
        out.push(PathSegment {
            key,
            array,
            bracket,
        });
        rest = after;
    }
    Some(out)
}

/// A path as text (ATIP-0029 1): the inverse of [`path_segments`]; a member is bracketed exactly when it is not an
/// identifier.
pub fn spell_path(segments: &[PathSegment]) -> String {
    let mut out = String::new();
    for (at, segment) in segments.iter().enumerate() {
        out.push_str(&key_path_segment(at == 0, &segment.key));
        if segment.array {
            out.push_str("[]");
        }
    }
    out
}

/// One member of a path in its one spelling: `.name` (or `name` first), or `["key"]` for a name that is not an
/// identifier.
pub fn key_path_segment(first: bool, key: &str) -> String {
    let identifier = key
        .chars()
        .next()
        .is_some_and(|c| c.is_ascii_alphabetic() || c == '_')
        && key.chars().all(|c| c.is_ascii_alphanumeric() || c == '_');
    if identifier {
        if first {
            key.to_string()
        } else {
            format!(".{key}")
        }
    } else {
        let escaped: String = key
            .chars()
            .flat_map(|c| match c {
                '"' | '\\' => vec!['\\', c],
                c => vec![c],
            })
            .collect();
        format!("[\"{escaped}\"]")
    }
}

/// Where a schema node lives in an operation's `schemas`: a named schema and the path of member names inside it.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Location {
    name: String,
    path: Vec<String>,
}

impl Location {
    fn named(name: &str) -> Location {
        Location {
            name: name.to_string(),
            path: Vec::new(),
        }
    }

    fn child(&self, keys: &[&str]) -> Location {
        let mut path = self.path.clone();
        path.extend(keys.iter().map(|key| (*key).to_string()));
        Location {
            name: self.name.clone(),
            path,
        }
    }

    fn resolve<'s>(&self, schemas: &'s Map<String, Value>) -> Option<&'s Value> {
        self.path
            .iter()
            .try_fold(schemas.get(&self.name)?, |node, key| {
                if node.is_array() {
                    node.get(key.parse::<usize>().ok()?)
                } else {
                    node.get(key.as_str())
                }
            })
    }

    fn resolve_mut<'s>(&self, schemas: &'s mut Map<String, Value>) -> Option<&'s mut Value> {
        let mut node = schemas.get_mut(&self.name)?;
        for key in &self.path {
            node = if node.is_array() {
                node.get_mut(key.parse::<usize>().ok()?)?
            } else {
                node.get_mut(key.as_str())?
            };
        }
        Some(node)
    }
}

/// [`cut_node`] that says where the node `location` resolves to lives.
fn cut(schemas: &Map<String, Value>, location: Location) -> Option<Location> {
    let mut location = location;
    for _ in 0..CUT_DEPTH {
        let object = location.resolve(schemas)?.as_object()?;
        if let Some(reference) = object.get("$ref").and_then(Value::as_str) {
            location = Location::named(name_of_ref(reference));
        } else if let Some((index, _)) = nullable_branch(object) {
            location = location.child(&["anyOf", &index.to_string()]);
        } else {
            return Some(location);
        }
    }
    None
}

/// The cut nodes along each of `paths` below `record` (ATIP-0030 5): each member's schema (a declared member, else a map's
/// `additionalProperties`) and, after `[]`, its `items`.
fn walk_paths(
    schemas: &Map<String, Value>,
    record: &Location,
    paths: &[&str],
    targets: &mut Vec<Location>,
) {
    for path in paths {
        let mut at = Some(record.clone());
        for segment in path_segments(path).unwrap_or_default() {
            let Some(location) = at.take() else {
                break;
            };
            let Some(node) = location.resolve(schemas) else {
                break;
            };
            let declared = node
                .get("properties")
                .and_then(Value::as_object)
                .is_some_and(|properties| properties.contains_key(&segment.key));
            let next = if declared {
                cut(schemas, location.child(&["properties", &segment.key]))
            } else if node
                .get("additionalProperties")
                .is_some_and(Value::is_object)
            {
                cut(schemas, location.child(&["additionalProperties"]))
            } else {
                None
            };
            let Some(next) = next else {
                break;
            };
            targets.push(next.clone());
            at = if segment.array {
                let items = cut(schemas, next.child(&["items"]));
                targets.extend(items.clone());
                items
            } else {
                Some(next)
            };
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_field_path_reads_as_segments_and_spells_back() {
        let segments = path_segments(r"owners[].email").expect("a path");
        assert_eq!(segments.len(), 2);
        assert!(segments[0].array && segments[0].key == "owners");
        let bracketed = path_segments(r#"["display-name"]"#).expect("a path");
        assert!(bracketed[0].bracket && bracketed[0].key == "display-name");
        assert!(path_segments(".name").is_none());
        assert!(path_segments("a..b").is_none());
        assert!(path_segments("1a").is_none());
        assert_eq!(
            path_segments(r#"a["b\"c"]"#).expect("a path")[1].key,
            "b\"c"
        );
        for path in [
            r"owners[].email",
            r#"attributes["http.status-code"]"#,
            r#"["x.y"].value"#,
        ] {
            assert_eq!(spell_path(&path_segments(path).expect("a path")), path);
        }
    }
}
