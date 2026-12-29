//! The catalog each binding serves, and search over it.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::LazyLock;

use regex::Regex;
use serde_json::{Value, json};
use unicode_normalization::UnicodeNormalization;

use super::Catalog;
use super::arguments::list;
use super::schemas::{output_refs, project_operation, reach, schema_refs, without};
use crate::doc::Binding;
use crate::id;

/// What is between two words: everything but a letter, a mark or a number of any script.
static BETWEEN_WORDS: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"[^\p{L}\p{M}\p{N}]+").expect("the pattern compiles"));

/// The words of `text`, composed (NFC) and in lower case. A combining mark belongs to its letter.
fn words_of(text: &str) -> Vec<String> {
    let text = text.nfc().collect::<String>().to_lowercase();
    BETWEEN_WORDS
        .split(&text)
        .filter(|word| !word.is_empty())
        .map(str::to_owned)
        .collect()
}

/// The letters a word needs to be told from a particle: three in ASCII, two in another script (`메일`, `会議`).
fn letters_needed(word: &str) -> usize {
    if word.is_ascii() { 3 } else { 2 }
}

/// How many of the task's `words` the vocabulary of `text` holds: a word of `text` starts with it, or it starts with a
/// word of `text` longer than three ASCII letters or one of another script (a task's `notes` holds `note`, and
/// `메일에서` holds `메일`). A length is TypeScript's, in UTF-16 code units.
fn matches(words: &BTreeSet<String>, text: &str) -> usize {
    let vocabulary = words_of(text);
    words
        .iter()
        .filter(|word| {
            vocabulary.iter().any(|term| {
                let longer_than = if term.is_ascii() { 3 } else { 1 };
                term.starts_with(word.as_str())
                    || (word.starts_with(term.as_str())
                        && term.encode_utf16().count() > longer_than)
            })
        })
        .count()
}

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
            if let Some(Value::Array(groups)) = object.get_mut("groups") {
                groups.retain_mut(|group| {
                    group
                        .get_mut("collections")
                        .and_then(Value::as_array_mut)
                        .is_some_and(|names| {
                            names.retain(|name| {
                                collections.contains_key(name.as_str().unwrap_or_default())
                            });
                            !names.is_empty()
                        })
                });
                if groups.is_empty() {
                    object.remove("groups");
                }
            }
            // a declared word no operation of this binding uses is left out (ATIP-0022 3.1)
            if object.contains_key("verbs") {
                let used: BTreeSet<String> = list(object.get("operations").unwrap_or(&Value::Null))
                    .iter()
                    .filter_map(|entry| entry["operation"].as_str())
                    .filter_map(|id| {
                        let (collection, verb) = crate::id::split(id);
                        collection.map(|_| verb.to_string())
                    })
                    .collect();
                if let Some(Value::Array(verbs)) = object.get_mut("verbs") {
                    verbs.retain(|row| used.contains(row["verb"].as_str().unwrap_or_default()));
                    if verbs.is_empty() {
                        object.remove("verbs");
                    }
                }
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
            guides: self.guides.clone(),
            stdio,
            mcp_fills_keys: self.mcp_fills_keys,
            projected_from_2_1: self.needs_2_1(),
        }
    }

    /// The `search` answer of `task` (ATIP-0026 1.1): the tree with `query` and the entries whose words best cover the
    /// task's, in tree order. Each word of the task counts once for an entry's summary, once for its id and once for
    /// its collection's summary; the answer is the entries with the best score, none where no word matches. Every entry
    /// is the tree's, unchanged.
    pub fn search(&self, task: &str) -> Value {
        let words: BTreeSet<String> = words_of(task)
            .into_iter()
            .filter(|word| word.encode_utf16().count() >= letters_needed(word))
            .collect();
        let of_collection: BTreeMap<&str, usize> = list(&self.tree["collections"])
            .iter()
            .filter_map(|collection| {
                let summary = collection["summary"].as_str().unwrap_or_default();
                Some((collection["collection"].as_str()?, matches(&words, summary)))
            })
            .collect();
        let scored: Vec<(usize, &Value)> = self
            .entries()
            .iter()
            .map(|entry| {
                let operation = entry["operation"].as_str().unwrap_or_default();
                let score = matches(&words, entry["summary"].as_str().unwrap_or_default())
                    + matches(&words, operation)
                    + id::split(operation)
                        .0
                        .and_then(|name| of_collection.get(name))
                        .copied()
                        .unwrap_or(0);
                (score, entry)
            })
            .collect();
        let best = scored.iter().map(|(score, _)| *score).max().unwrap_or(0);
        let mut tree = self.tree.clone();
        tree["query"] = json!(task);
        tree["operations"] = Value::Array(
            scored
                .into_iter()
                .filter(|(score, _)| best > 0 && *score == best)
                .map(|(_, entry)| entry.clone())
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

    #[test]
    fn a_binding_drops_from_the_groups_the_collections_it_does_not_serve() {
        let operation = |id: &str, value_type: &str| {
            json!({"kind": "operation", "operation": id, "summary": "Run", "effect": "read",
                "arguments": [{"name": "file", "valueType": value_type}]})
        };
        let mut catalog = Catalog {
            tree: json!({"kind": "tree", "binding": "cli",
                "collections": [{"collection": "files", "summary": "Files"}, {"collection": "mail", "summary": "Mail"}],
                "groups": [{"group": "local", "summary": "Local", "collections": ["files"]},
                    {"group": "all", "summary": "All", "collections": ["files", "mail"]}],
                "operations": [{"operation": "files.run"}, {"operation": "mail.run"}]}),
            ..Catalog::default()
        };
        for (id, value_type) in [("files.run", "path"), ("mail.run", "string")] {
            let (collection, _) = id.split_once('.').expect("a collection");
            catalog.insert(operation(id, value_type));
            catalog.insert(json!({"kind": "collection", "collection": collection,
                "operations": [{"operation": id}]}));
        }
        assert_eq!(catalog.contract_version(), "2.1");
        assert_eq!(
            catalog.project(Binding::Cli, false).tree["groups"],
            catalog.tree["groups"]
        );
        // `files.run` takes a path, which HTTP does not serve.
        assert_eq!(
            catalog.project(Binding::Http, false).tree["groups"],
            json!([{"group": "all", "summary": "All", "collections": ["mail"]}])
        );
        // guides alone need the minor 2.1 too
        catalog
            .tree
            .as_object_mut()
            .expect("a tree")
            .remove("groups");
        assert_eq!(catalog.contract_version(), "2.0");
        catalog.collections.get_mut("mail").expect("mail")["guides"] = json!(["writing"]);
        assert_eq!(catalog.contract_version(), "2.1");
        // one minor on every binding (ATIP-0004 2.4): HTTP serves none of what needs 2.1 here
        let collections = &mut catalog.collections;
        collections
            .get_mut("mail")
            .and_then(Value::as_object_mut)
            .expect("mail")
            .remove("guides");
        collections.get_mut("files").expect("files")["guides"] = json!(["writing"]);
        let http = catalog.project(Binding::Http, false);
        assert!(!http.declares_members_of_2_1() && http.needs_2_1());
        assert_eq!(http.contract_version(), "2.1");
    }
}
