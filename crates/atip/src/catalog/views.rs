//! The catalog each binding serves, and search over it.

use std::collections::BTreeMap;

use serde_json::{Value, json};

use super::Catalog;
use super::arguments::list;
use super::schemas::{output_refs, project_operation, reach, schema_refs, without};
use crate::doc::Binding;

impl Catalog {
    /// The catalog `binding` serves, from this CLI catalog (ATIP-0025 2.1 and 4 rule 16): on HTTP, and on MCP unless
    /// it runs over `stdio`, no operation with a `path` argument; off the CLI, no argument's `cli`, no `input.batch` or
    /// `input.maxItems`, and no batch or artifact output, with the `schemas` each answer holds cut to what the outputs
    /// left and `Input` reach. A collection with no operation left is left out. Nothing else filters a catalog.
    pub fn project(&self, binding: Binding, stdio: bool) -> Catalog {
        let keep_path = binding == Binding::Cli || (binding == Binding::Mcp && stdio);
        let mut operations = BTreeMap::new();
        let mut schemas = BTreeMap::new();
        for id in self.operation_ids() {
            let Some(operation) = self.operations.get(id) else {
                continue;
            };
            if !keep_path && self.has_path_argument(operation) {
                continue;
            }
            let projected = if binding == Binding::Cli {
                operation.clone()
            } else {
                project_operation(operation)
            };
            if let Some(answer) = self.schemas.get(id) {
                let mut answer = answer.clone();
                if let Some(all) = answer.get_mut("schemas").and_then(Value::as_object_mut) {
                    let mut roots = output_refs(&projected);
                    roots.extend(schema_refs(all.get("Input").unwrap_or(&Value::Null)));
                    let keep = reach(all, &roots);
                    all.retain(|name, _| name == "Input" || keep.contains(name));
                }
                schemas.insert(id.to_string(), answer);
            }
            operations.insert(id.to_string(), projected);
        }
        let mut tree = self.tree.clone();
        tree["binding"] = json!(binding.as_str());
        if let Some(entries) = tree.get_mut("operations").and_then(Value::as_array_mut) {
            entries.retain(|entry| {
                operations.contains_key(entry["operation"].as_str().unwrap_or_default())
            });
        }
        if binding != Binding::Cli
            && let Some(arguments) = tree.get_mut("arguments").and_then(Value::as_array_mut)
        {
            for argument in arguments.iter_mut() {
                *argument = without(argument, &["cli"]);
            }
        }
        let mut collections = BTreeMap::new();
        for (name, collection) in &self.collections {
            let mut collection = collection.clone();
            if let Some(entries) = collection
                .get_mut("operations")
                .and_then(Value::as_array_mut)
            {
                entries.retain(|entry| {
                    operations.contains_key(entry["operation"].as_str().unwrap_or_default())
                });
                if entries.is_empty() {
                    continue;
                }
            }
            collections.insert(name.clone(), collection);
        }
        if let Some(object) = tree.as_object_mut() {
            let kept: Vec<Value> = list(object.get("collections").unwrap_or(&Value::Null))
                .iter()
                .filter(|summary| {
                    collections.contains_key(summary["collection"].as_str().unwrap_or_default())
                })
                .cloned()
                .collect();
            if kept.is_empty() {
                object.remove("collections");
            } else {
                object.insert("collections".into(), Value::Array(kept));
            }
        }
        Catalog {
            tool: self.tool.clone(),
            tool_version: self.tool_version.clone(),
            tree,
            collections,
            operations,
            schemas,
            errors: self.errors.clone(),
            warnings: self.warnings.clone(),
            stdio,
            mcp_fills_keys: self.mcp_fills_keys,
        }
    }

    /// The `search` answer of `task` (ATIP-0026 1.1): the tree with `query` and the entries whose id or summary holds a
    /// word of the task, ranked by the number of words they hold, ties in tree order. Every entry is the tree's,
    /// unchanged; which ones and in what order is the tool's choice.
    pub fn search(&self, task: &str) -> Value {
        let words: Vec<String> = task
            .split(|c: char| !c.is_alphanumeric())
            // Three ASCII letters tell a word from a particle; in another script two do.
            .filter(|word| word.chars().count() > if word.is_ascii() { 2 } else { 1 })
            .map(str::to_lowercase)
            .collect();
        let mut ranked: Vec<(usize, usize, &Value)> = self
            .entries()
            .iter()
            .enumerate()
            .filter_map(|(at, entry)| {
                let text = format!(
                    "{} {}",
                    entry["operation"].as_str().unwrap_or_default(),
                    entry["summary"].as_str().unwrap_or_default()
                )
                .to_lowercase();
                let score = words
                    .iter()
                    .filter(|word| text.contains(word.as_str()))
                    .count();
                (score > 0).then_some((score, at, entry))
            })
            .collect();
        ranked.sort_by(|a, b| b.0.cmp(&a.0).then(a.1.cmp(&b.1)));
        let mut tree = self.tree.clone();
        tree["query"] = json!(task);
        tree["operations"] = Value::Array(
            ranked
                .into_iter()
                .map(|(_, _, entry)| entry.clone())
                .collect(),
        );
        tree
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_search_meets_a_summary_in_its_own_language_whatever_the_script() {
        let catalog = Catalog {
            tree: json!({"kind": "tree", "operations": [
                {"operation": "mail.search", "summary": "메일에서 답장을 찾는다"},
                {"operation": "mail.list", "summary": "Lire les messages reçus"}]}),
            ..Catalog::default()
        };
        let found = |task: &str| -> Vec<String> {
            catalog.search(task)["operations"]
                .as_array()
                .expect("a list")
                .iter()
                .map(|entry| entry["operation"].as_str().expect("an id").to_owned())
                .collect()
        };
        assert_eq!(found("답장"), ["mail.search"]);
        assert_eq!(found("reçus"), ["mail.list"]);
        assert!(found("달력").is_empty());
        // Two ASCII letters are no word to look for.
        assert!(found("re").is_empty());
    }

    #[test]
    fn a_search_answers_only_the_operations_with_the_best_score() {
        let catalog = Catalog {
            tree: json!({"kind": "tree",
                "collections": [{"collection": "drive", "summary": "드라이브"}, {"collection": "mail", "summary": "메일"}],
                "operations": [
                    {"operation": "drive.list", "summary": "List files"},
                    {"operation": "mail.list", "summary": "List messages"},
                    {"operation": "mail.send", "summary": "Send a message"},
                    {"operation": "drive.note", "summary": "Write a note on the re\u{e7}u"}]}),
            ..Catalog::default()
        };
        let found = |task: &str| -> Vec<String> {
            catalog.search(task)["operations"]
                .as_array()
                .expect("a list")
                .iter()
                .map(|entry| entry["operation"].as_str().expect("an id").to_owned())
                .collect()
        };
        // `mail.list` shares the word `message` and no other, so it is not answered with `mail.send`.
        assert_eq!(found("send a message"), ["mail.send"]);
        // Operations that tie are answered in declared order.
        assert_eq!(found("list"), ["drive.list", "mail.list"]);
        // The collection's summary counts, and `메일에서` holds the vocabulary word `메일`.
        assert_eq!(found("메일에서 list"), ["mail.list"]);
        // A task's word holds a vocabulary word longer than three ASCII letters, and no shorter one.
        assert_eq!(found("sender"), ["mail.send"]);
        assert!(found("theory").is_empty());
        // A word typed decomposed meets the composed one.
        assert_eq!(found("rec\u{327}u"), ["drive.note"]);
    }
}
