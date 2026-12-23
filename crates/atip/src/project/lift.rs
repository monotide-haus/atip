//! Lifting a schema a derive (schemars) wrote into the form an operation's `schemas` answer carries it (ATIP-0022 6.1).

use std::collections::BTreeMap;

use serde_json::{Map, Value};

fn rewrite_refs(value: &mut Value, names: &BTreeMap<String, String>) {
    match value {
        Value::Object(map) => {
            if let Some(Value::String(target)) = map.get_mut("$ref")
                && let Some(def) = target.strip_prefix("#/$defs/")
            {
                let name = names.get(def).map_or(def, String::as_str);
                *target = format!("#/schemas/{name}");
            }
            for (key, child) in map.iter_mut() {
                if key != "$ref" {
                    rewrite_refs(child, names);
                }
            }
        }
        Value::Array(items) => {
            for item in items {
                rewrite_refs(item, names);
            }
        }
        _ => {}
    }
}

/// Whether `existing` equals `body` as [`rewrite_refs`] renames it with `names`, and, with `top`, without the `$id` and the
/// `$schema` of its outermost object.
fn same_renamed(
    existing: &Value,
    body: &Value,
    names: &BTreeMap<String, String>,
    top: bool,
) -> bool {
    match (existing, body) {
        (Value::Object(held), Value::Object(members)) => {
            let dropped = |key: &str| top && (key == "$id" || key == "$schema");
            let kept = members.keys().filter(|key| !dropped(key)).count();
            held.len() == kept
                && members
                    .iter()
                    .filter(|(key, _)| !dropped(key))
                    .all(|(key, member)| {
                        let Some(other) = held.get(key) else {
                            return false;
                        };
                        match member {
                            Value::String(target) if key == "$ref" => {
                                match target.strip_prefix("#/$defs/") {
                                    Some(def) => {
                                        let renamed = names.get(def).map_or(def, String::as_str);
                                        other
                                            .as_str()
                                            .and_then(|other| other.strip_prefix("#/schemas/"))
                                            == Some(renamed)
                                    }
                                    None => other == member,
                                }
                            }
                            // `rewrite_refs` leaves the value of a `$ref` that is not a string as it is.
                            _ if key == "$ref" => other == member,
                            _ => same_renamed(other, member, names, false),
                        }
                    })
        }
        (Value::Array(held), Value::Array(items)) => {
            held.len() == items.len()
                && held
                    .iter()
                    .zip(items)
                    .all(|(other, item)| same_renamed(other, item, names, false))
        }
        _ => existing == body,
    }
}

/// Adds the JSON Schema `schema` to `schemas` under `name` the way an operation's `schemas` answer carries it (ATIP-0022 6.1,
/// approaches/rust.md 5): its `$defs` become sibling members, every `#/$defs/<X>` becomes `#/schemas/<X>`, and no
/// member keeps its own `$id` or `$schema`, which would make `#/schemas/..` resolve against that URN. A definition
/// that another schema of the document already holds under the same name and content is shared; one with other content
/// is kept under the schema's name in front of its own (`BriefApproveManyReportSubject`).
pub fn add_schema(
    schemas: &mut Map<String, Value>,
    name: &str,
    mut schema: Value,
) -> Result<(), String> {
    let defs: Map<String, Value> = match schema.as_object_mut().and_then(|map| map.remove("$defs"))
    {
        Some(Value::Object(defs)) => defs,
        _ => Map::new(),
    };
    if let Some(map) = schema.as_object_mut() {
        map.remove("$id");
        map.remove("$schema");
    }
    let mut names: BTreeMap<String, String> =
        defs.keys().map(|def| (def.clone(), def.clone())).collect();
    // A definition is shared only when it is equal to the one already there once its own references are renamed; a
    // rename changes what other definitions refer to, so the decision repeats until nothing changes. The comparison reads
    // each definition as renamed without writing the renamed copy.
    for _ in 0..=defs.len() {
        let mut changed = false;
        for (def, body) in &defs {
            if names[def] != *def {
                continue;
            }
            let clash = def == name
                || schemas
                    .get(def)
                    .is_some_and(|existing| !same_renamed(existing, body, &names, true));
            if clash {
                names.insert(def.clone(), format!("{name}{def}"));
                changed = true;
            }
        }
        if !changed {
            break;
        }
    }
    for (def, body) in defs {
        let mut renamed = body;
        rewrite_refs(&mut renamed, &names);
        let target = names[&def].clone();
        match schemas.get(&target) {
            Some(existing) if *existing == renamed => {}
            Some(_) => {
                return Err(format!(
                    "the definition `{def}` of `{name}` clashes with a schema of the same name in the document"
                ));
            }
            None => {
                schemas.insert(target, renamed);
            }
        }
    }
    rewrite_refs(&mut schema, &names);
    if schemas.insert(name.to_string(), schema).is_some() {
        return Err(format!("the schema `{name}` is added twice"));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn lifting_a_schema_raises_its_defs_to_siblings_and_drops_its_own_id() {
        let mut schemas = Map::new();
        let report = json!({ "$schema": "x", "$id": "urn:x", "type": "object", "properties": { "a": { "$ref": "#/$defs/Item" } }, "$defs": { "Item": { "type": "string" } } });
        add_schema(&mut schemas, "ARep", report).expect("added");
        assert_eq!(
            schemas["ARep"]["properties"]["a"]["$ref"],
            json!("#/schemas/Item")
        );
        assert!(
            schemas["ARep"].get("$id").is_none()
                && schemas["ARep"].get("$schema").is_none()
                && schemas["ARep"].get("$defs").is_none()
        );
        assert_eq!(schemas["Item"], json!({ "type": "string" }));
        // The same definition is shared; another one under the same name keeps the schema's name in front of its own.
        add_schema(&mut schemas, "BRep", json!({ "properties": { "b": { "$ref": "#/$defs/Item" } }, "$defs": { "Item": { "type": "string" } } })).expect("shared");
        assert_eq!(
            schemas["BRep"]["properties"]["b"]["$ref"],
            json!("#/schemas/Item")
        );
        add_schema(&mut schemas, "CRep", json!({ "properties": { "c": { "$ref": "#/$defs/Item" } }, "$defs": { "Item": { "type": "integer" } } })).expect("kept apart");
        assert_eq!(
            schemas["CRep"]["properties"]["c"]["$ref"],
            json!("#/schemas/CRepItem")
        );
        assert_eq!(schemas["CRepItem"], json!({ "type": "integer" }));
        assert_eq!(
            schemas["Item"],
            json!({ "type": "string" }),
            "the first definition is untouched"
        );
        assert!(
            add_schema(&mut schemas, "ARep", json!({})).is_err(),
            "a schema is added once"
        );
    }

    #[test]
    fn a_definition_that_refers_to_a_renamed_one_is_renamed_too() {
        let mut schemas = Map::new();
        add_schema(&mut schemas, "ARep", json!({ "properties": { "a": { "$ref": "#/$defs/Item" } }, "$defs": { "Item": { "$ref": "#/$defs/Leaf" }, "Leaf": { "type": "string" } } })).expect("added");
        // `Item` reads the same as the one held until `Leaf`, which differs, is renamed: the second pass renames `Item` too.
        add_schema(&mut schemas, "DRep", json!({ "$id": "urn:d", "properties": { "d": { "$ref": "#/$defs/Item" } }, "$defs": { "Item": { "$ref": "#/$defs/Leaf" }, "Leaf": { "type": "integer" } } })).expect("kept apart");
        assert_eq!(
            schemas["DRep"]["properties"]["d"]["$ref"],
            json!("#/schemas/DRepItem")
        );
        assert_eq!(schemas["DRepItem"], json!({ "$ref": "#/schemas/DRepLeaf" }));
        assert_eq!(schemas["DRepLeaf"], json!({ "type": "integer" }));
        assert_eq!(schemas["Item"], json!({ "$ref": "#/schemas/Leaf" }));
        // The definitions equal to the ones held, once renamed, are shared.
        add_schema(&mut schemas, "ERep", json!({ "properties": { "e": { "$ref": "#/$defs/Item" } }, "$defs": { "Item": { "$ref": "#/$defs/Leaf" }, "Leaf": { "type": "string" } } })).expect("shared");
        assert_eq!(
            schemas["ERep"]["properties"]["e"]["$ref"],
            json!("#/schemas/Item")
        );
        assert!(!schemas.contains_key("ERepItem") && !schemas.contains_key("ERepLeaf"));
    }
}
