//! The advisory of ATIP-0052 1.1 item 5: what a generator cannot type in a tool's own operation schemas.
//!
//! The derived OpenAPI document copies the schemas of a tool's operations (outputs, events and the derived `Input`) as the
//! catalog holds them, so a client generated from it meets whatever keywords they use. [`generator_advisories`] names
//! each occurrence of those a generator refuses or cannot map to a type: `not`, `patternProperties`, `propertyNames`
//! inside an `anyOf` or a `oneOf`, a `type` array of several types, and an `enum` with an object or an array among its
//! values. It is advice (a SHOULD): no line of it is a failure. `if`, `then`, `else`, `unevaluatedProperties` and
//! `dependentSchemas` are not here: ATIP-0022 7 rule 17 refuses them in every schema.

use serde_json::Value;

use super::bad;
use super::json::escape_pointer;
use crate::catalog::{Catalog, LIST_KEYWORDS, MAP_KEYWORDS, SCHEMA_KEYWORDS};

const GENERATOR_KEYWORD: &str = "oas.generator-keyword";

/// One line per keyword of an operation's `schemas` answer that a generator cannot type, sorted: `<rule>: <operation>
/// <JSON Pointer of the keyword in the `schemas` member of its schemas answer>: <what it is>`.
pub fn generator_advisories(catalog: &Catalog) -> Vec<String> {
    let mut out = Vec::new();
    for id in catalog.operation_ids() {
        let Some(schemas) = catalog
            .schemas
            .get(id)
            .and_then(|answer| answer["schemas"].as_object())
        else {
            continue;
        };
        for (name, schema) in schemas {
            let mut todo = vec![(schema, format!("/{}", escape_pointer(name)), false)];
            while let Some((node, at, in_union)) = todo.pop() {
                let Some(object) = node.as_object() else {
                    continue;
                };
                let mut found = |keyword: &str, what: &str| {
                    out.push(bad(
                        GENERATOR_KEYWORD,
                        format!("{id} {at}/{keyword}: {what}"),
                    ));
                };
                if object.contains_key("not") {
                    found("not", "not");
                }
                if object.contains_key("patternProperties") {
                    found("patternProperties", "patternProperties");
                }
                if in_union && object.contains_key("propertyNames") {
                    found("propertyNames", "propertyNames in a union");
                }
                if object
                    .get("type")
                    .and_then(Value::as_array)
                    .is_some_and(|types| types.iter().filter(|kind| *kind != "null").count() > 1)
                {
                    found("type", "a type of several types");
                }
                if object
                    .get("enum")
                    .and_then(Value::as_array)
                    .is_some_and(|values| {
                        values
                            .iter()
                            .any(|value| value.is_object() || value.is_array())
                    })
                {
                    found("enum", "an enum of objects or arrays");
                }
                for key in SCHEMA_KEYWORDS {
                    if let Some(child) = object.get(key) {
                        todo.push((child, format!("{at}/{key}"), in_union));
                    }
                }
                for key in LIST_KEYWORDS {
                    let union = in_union || key == "anyOf" || key == "oneOf";
                    if let Some(Value::Array(children)) = object.get(key) {
                        for (index, child) in children.iter().enumerate() {
                            todo.push((child, format!("{at}/{key}/{index}"), union));
                        }
                    }
                }
                for key in MAP_KEYWORDS {
                    if let Some(Value::Object(children)) = object.get(key) {
                        for (name, child) in children {
                            todo.push((
                                child,
                                format!("{at}/{key}/{}", escape_pointer(name)),
                                in_union,
                            ));
                        }
                    }
                }
            }
        }
    }
    out.sort();
    out
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    /// The advisories of a one-operation catalog whose `schemas` answer holds `schemas`.
    fn advisories(schemas: &Value) -> Vec<String> {
        let catalog = Catalog {
            tree: json!({"operations": [{"operation": "things.get"}]}),
            schemas: [("things.get".to_string(), json!({"schemas": schemas}))].into(),
            ..Catalog::default()
        };
        generator_advisories(&catalog)
    }

    #[test]
    fn a_keyword_a_generator_cannot_type_is_named_by_its_pointer_and_a_property_with_its_name_is_not()
     {
        let found = advisories(&json!({
            "Thing": {"type": "object", "properties": {
                "not": {"type": "string"},
                "patternProperties": {"type": "string"},
                "enum": {"type": "string"},
                "a": {"not": {"type": "null"}},
                "b/c": {"patternProperties": {"^x-": true}},
                "kind": {"enum": [{"k": 1}, "plain"]},
                "scalar": {"enum": ["a", 1, null, true]},
                "either": {"type": ["string", "number"]},
                "nullable": {"type": ["string", "null"]},
            }},
        }));
        assert_eq!(
            found,
            [
                "oas.generator-keyword: things.get /Thing/properties/a/not: not",
                "oas.generator-keyword: things.get /Thing/properties/b~1c/patternProperties: patternProperties",
                "oas.generator-keyword: things.get /Thing/properties/either/type: a type of several types",
                "oas.generator-keyword: things.get /Thing/properties/kind/enum: an enum of objects or arrays",
            ]
        );
    }

    #[test]
    fn propertynames_is_named_only_inside_a_union() {
        let found = advisories(&json!({
            "Map": {"propertyNames": {"pattern": "^a"}, "oneOf": [
                {"type": "object", "propertyNames": {"pattern": "^b"}},
                {"type": "null"}
            ]},
        }));
        assert_eq!(
            found,
            [
                "oas.generator-keyword: things.get /Map/oneOf/0/propertyNames: propertyNames in a union"
            ]
        );
    }
}
