//! Walking JSON Schemas and their references, and the document of one operation as projected.

use std::collections::BTreeSet;

use serde_json::{Map, Value, json};

use super::arguments::list;

/// The keywords whose value is one schema.
pub(crate) const SCHEMA_KEYWORDS: [&str; 11] = [
    "items",
    "additionalProperties",
    "contains",
    "propertyNames",
    "not",
    "if",
    "then",
    "else",
    "unevaluatedProperties",
    "unevaluatedItems",
    "contentSchema",
];

/// The keywords whose value is a list of schemas.
pub(crate) const LIST_KEYWORDS: [&str; 4] = ["allOf", "anyOf", "oneOf", "prefixItems"];

/// The keywords whose value maps names to schemas.
pub(crate) const MAP_KEYWORDS: [&str; 4] = [
    "properties",
    "patternProperties",
    "$defs",
    "dependentSchemas",
];

/// Calls `visit` on every schema of `node` in a schema position (the node itself, and every keyword value that is a
/// schema), never on a property that merely has a keyword's name. The walk keeps its own stack, so a deeply nested
/// schema never overflows the thread's.
pub fn walk_schemas<'v>(node: &'v Value, visit: &mut impl FnMut(&'v Map<String, Value>)) {
    let mut todo = vec![node];
    while let Some(node) = todo.pop() {
        let Some(object) = node.as_object() else {
            continue;
        };
        visit(object);
        for key in SCHEMA_KEYWORDS {
            todo.extend(object.get(key));
        }
        for key in LIST_KEYWORDS {
            todo.extend(list(object.get(key).unwrap_or(&Value::Null)));
        }
        for key in MAP_KEYWORDS {
            if let Some(children) = object.get(key).and_then(Value::as_object) {
                todo.extend(children.values());
            }
        }
    }
}

/// [`walk_schemas`] with each schema mutable.
pub fn walk_schemas_mut(node: &mut Value, visit: &mut impl FnMut(&mut Map<String, Value>)) {
    let mut todo = vec![node];
    while let Some(node) = todo.pop() {
        let Some(object) = node.as_object_mut() else {
            continue;
        };
        visit(object);
        for (key, child) in object.iter_mut() {
            let key = key.as_str();
            if SCHEMA_KEYWORDS.contains(&key) {
                todo.push(child);
            } else if LIST_KEYWORDS.contains(&key) {
                if let Some(children) = child.as_array_mut() {
                    todo.extend(children.iter_mut());
                }
            } else if MAP_KEYWORDS.contains(&key)
                && let Some(children) = child.as_object_mut()
            {
                todo.extend(children.values_mut());
            }
        }
    }
}

/// The name a `#/schemas/<Name>` reference names.
pub fn name_of_ref(reference: &str) -> &str {
    reference.strip_prefix("#/schemas/").unwrap_or(reference)
}

/// Every `#/schemas/<Name>` a schema names in a schema position, by name.
pub fn schema_refs(schema: &Value) -> Vec<String> {
    let mut names = Vec::new();
    walk_schemas(schema, &mut |node| {
        if let Some(name) = node
            .get("$ref")
            .and_then(Value::as_str)
            .and_then(|reference| reference.strip_prefix("#/schemas/"))
            .filter(|name| !name.is_empty() && !name.contains('/'))
        {
            names.push(name.to_string());
        }
    });
    names
}

/// The schemas of `schemas` reached from `roots` through `#/schemas/` references, the roots included.
pub fn reach(schemas: &Map<String, Value>, roots: &[String]) -> BTreeSet<String> {
    let mut seen = BTreeSet::new();
    let mut todo: Vec<String> = roots.to_vec();
    while let Some(name) = todo.pop() {
        let Some(schema) = schemas.get(&name) else {
            continue;
        };
        if seen.insert(name) {
            todo.extend(schema_refs(schema));
        }
    }
    seen
}

/// The names an operation's outputs refer to: every `schemaRef` and `eventRef`.
pub fn output_refs(operation: &Value) -> Vec<String> {
    list(&operation["outputs"])
        .iter()
        .flat_map(|output| [&output["schemaRef"], &output["eventRef"]])
        .filter_map(Value::as_str)
        .map(|reference| name_of_ref(reference).to_string())
        .collect()
}

/// The schemas a success's `data` follows: every report output that is not a CLI batch or an artifact.
pub(crate) fn data_refs(operation: &Value) -> Vec<&str> {
    list(&operation["outputs"])
        .iter()
        .filter(|output| output["batch"] != json!(true) && output["kind"] != json!("artifact"))
        .filter_map(|output| output["schemaRef"].as_str())
        .map(name_of_ref)
        .collect()
}

pub(crate) fn without(object: &Value, keys: &[&str]) -> Value {
    match object {
        Value::Object(members) => Value::Object(
            members
                .iter()
                .filter(|(key, _)| !keys.contains(&key.as_str()))
                .map(|(key, value)| (key.clone(), value.clone()))
                .collect(),
        ),
        other => other.clone(),
    }
}

/// An operation document as a catalog served by HTTP or MCP holds it: no argument's `cli`, no `input.batch` or
/// `input.maxItems`, no batch or artifact output, no `planMemory.directory` (ATIP-0025 2.1).
pub fn project_operation(operation: &Value) -> Value {
    let mut out = operation.clone();
    if let Some(arguments) = out.get_mut("arguments").and_then(Value::as_array_mut) {
        for argument in arguments.iter_mut().filter(|argument| argument.is_object()) {
            *argument = without(argument, &["cli"]);
        }
    }
    if let Some(input) = out.get_mut("input") {
        *input = without(input, &["batch", "maxItems"]);
    }
    if let Some(memory) = out.get_mut("planMemory") {
        *memory = without(memory, &["directory"]);
    }
    if let Some(outputs) = out.get_mut("outputs").and_then(Value::as_array_mut) {
        outputs
            .retain(|output| output["batch"] != json!(true) && output["kind"] != json!("artifact"));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_deeply_nested_schema_is_walked_without_recursion() {
        let mut schema = json!({"type": "string"});
        // moved into each new object, never serialized: `json!` of a value clones it recursively
        for _ in 0..100_000 {
            schema = Value::Object(serde_json::Map::from_iter([("items".to_string(), schema)]));
        }
        let mut count = 0;
        walk_schemas(&schema, &mut |_| count += 1);
        assert_eq!(count, 100_001);
        walk_schemas_mut(&mut schema, &mut |node| {
            node.remove("type");
        });
        // dropping the value recurses inside serde_json; leak it so the test measures the walk alone
        std::mem::forget(schema);
    }
}
