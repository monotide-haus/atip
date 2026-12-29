//! The answers of the `schema` operation and its refusals.

use serde_json::{Map, Value, json};

use super::Catalog;
use super::arguments::list;
use crate::doc::Binding;
use crate::error::Error;
use crate::id;
use crate::step::Step;

/// Why `schema` refuses its arguments (ATIP-0022 1.2, 1.3, 1.4): the code and the argument at fault.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SchemaRefusal {
    pub code: &'static str,
    pub field: &'static str,
}

impl SchemaRefusal {
    /// The error `schema` answers for this refusal of `arguments`: `OPERATION_NOT_FOUND` with `expected` the valid ids
    /// (the root operations and the collections, or the collections), `INPUT_INVALID` (reason `INVALID_VALUE`) with
    /// `expected` the registry's codes for `/error` and `/warning`, and alone for `/schemas`.
    pub fn error(&self, catalog: &Catalog) -> Error {
        if self.code == "OPERATION_NOT_FOUND" {
            let expected = if self.field == "/collection" {
                catalog.collection_names()
            } else {
                catalog.expected_at(None)
            };
            return Error::core(
                "OPERATION_NOT_FOUND",
                "no operation or collection has this id",
            )
            .field(self.field)
            .expected(expected);
        }
        let error = Error::core(
            "INPUT_INVALID",
            "the schema operation refuses this selector",
        )
        .reason("INVALID_VALUE")
        .field(self.field);
        let registry = match self.field {
            "/error" => &catalog.errors,
            "/warning" => &catalog.warnings,
            _ => return error,
        };
        error.expected(
            registry
                .iter()
                .filter_map(|entry| entry["code"].as_str())
                .collect::<Vec<_>>(),
        )
    }
}

impl Catalog {
    /// What the `schema` operation answers for `arguments` (ATIP-0022 1): the `data` of its answer, or the refusal when
    /// they name nothing the catalog has (`INPUT_INVALID` on `/error`, `/warning` or `/schemas`; `OPERATION_NOT_FOUND` on
    /// `/operation` or `/collection`). A selector at its default (`false`) is not given. No arguments answer the tree,
    /// without the entries of collections' operations in an MCP catalog, whose `tools/list` names them already, and in
    /// one that declares `groups` (ATIP-0022 3.1); [`Catalog::schema_step`] is the step that goes with it.
    ///
    /// # Errors
    /// The refusal, as above.
    pub fn schema_answer(&self, arguments: &Map<String, Value>) -> Result<Value, SchemaRefusal> {
        let has = |name: &str| {
            arguments
                .get(name)
                .is_some_and(|value| *value != Value::Bool(false))
        };
        let refuse = |code, field| Err(SchemaRefusal { code, field });
        if has("errors") {
            return Ok(json!({"kind": "errors", "errors": self.errors}));
        }
        if has("warnings") {
            return Ok(json!({"kind": "warnings", "warnings": self.warnings}));
        }
        if has("error") {
            return match self
                .errors
                .iter()
                .find(|entry| entry["code"] == arguments["error"])
            {
                Some(entry) => Ok(json!({"kind": "error", "error": entry})),
                None => refuse("INPUT_INVALID", "/error"),
            };
        }
        if has("warning") {
            return match self
                .warnings
                .iter()
                .find(|entry| entry["code"] == arguments["warning"])
            {
                Some(entry) => Ok(json!({"kind": "warning", "warning": entry})),
                None => refuse("INPUT_INVALID", "/warning"),
            };
        }
        if has("search") {
            return Ok(self.search(arguments["search"].as_str().unwrap_or_default()));
        }
        if has("collection") {
            let name = arguments["collection"].as_str().unwrap_or_default();
            return match self.collections.get(name) {
                Some(collection) => Ok(collection.clone()),
                None => refuse("OPERATION_NOT_FOUND", "/collection"),
            };
        }
        if has("operation") {
            let id = arguments["operation"].as_str().unwrap_or_default();
            if arguments.get("schemas") == Some(&json!(true)) {
                return match self.schemas.get(id) {
                    Some(answer) => Ok(answer.clone()),
                    None if self.collections.contains_key(id) => {
                        refuse("INPUT_INVALID", "/schemas")
                    }
                    None => refuse("OPERATION_NOT_FOUND", "/operation"),
                };
            }
            return match self.operations.get(id).or_else(|| self.collections.get(id)) {
                Some(document) => Ok(document.clone()),
                None => refuse("OPERATION_NOT_FOUND", "/operation"),
            };
        }
        let mut tree = self.tree.clone();
        if (self.binding() == Binding::Mcp.as_str() || tree.get("groups").is_some())
            && let Some(entries) = tree.get_mut("operations").and_then(Value::as_array_mut)
        {
            entries.retain(|entry| {
                id::split(entry["operation"].as_str().unwrap_or_default())
                    .0
                    .is_none()
            });
        }
        Ok(tree)
    }

    /// The step `meta.next` of the answer holding `data`, a `data` of [`Catalog::schema_answer`], SHOULD hold
    /// (ATIP-0022 3.1): when `data` is a tree that leaves entries out, the one that lists the first collection's
    /// operations. `None` for every other answer.
    pub fn schema_step(&self, data: &Value) -> Option<Step> {
        if data["kind"] != "tree"
            || data.get("query").is_some()
            || list(&data["operations"]).len() == self.entries().len()
        {
            return None;
        }
        let first = *self.collection_names().first()?;
        let mut arguments = Map::new();
        arguments.insert("collection".to_string(), json!(first));
        Some(
            Step::new("schema", arguments)
                .reason("a collection's operations are listed by its name"),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A tree with a root operation and one of the collection `items`, for `binding`, with or without groups.
    fn answered(binding: &str, grouped: bool) -> (Value, Option<Step>) {
        let mut catalog = Catalog {
            tree: json!({"kind": "tree", "binding": binding,
                "collections": [{"collection": "items", "summary": "Items"}],
                "operations": [{"operation": "status"}, {"operation": "items.list"}]}),
            ..Catalog::default()
        };
        if grouped {
            catalog.tree["groups"] =
                json!([{"group": "things", "summary": "Things", "collections": ["items"]}]);
        }
        let tree = catalog
            .schema_answer(&Map::new())
            .unwrap_or_else(|refusal| panic!("the tree: {refusal:?}"));
        let step = catalog.schema_step(&tree);
        (tree["operations"].clone(), step)
    }

    #[test]
    fn the_bare_answer_is_short_on_mcp_and_wherever_the_tree_carries_groups() {
        for (binding, grouped, short) in [
            ("cli", true, true),
            ("http", true, true),
            ("mcp", true, true),
            ("mcp", false, true),
            ("cli", false, false),
            ("http", false, false),
        ] {
            let (operations, step) = answered(binding, grouped);
            let count = operations.as_array().map_or(0, Vec::len);
            assert_eq!(count, if short { 1 } else { 2 }, "{binding} {grouped}");
            assert_eq!(step.is_some(), short, "{binding} {grouped}");
        }
    }
}
