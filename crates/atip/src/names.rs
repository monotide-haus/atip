//! The names of collections and of the verbs of their operations (ATIP-0018 1.2 and 1.5 to 1.7): the closed table of
//! listed verbs, the words a tool declares in `tree.verbs` (ATIP-0022 3.1) and the plural names of collections
//! ([`problems`]), which a tool that declares contract `2.1` keeps to and one that declares `2.0` is advised of; and the
//! shapes of `search` and of a transition ([`shape_advice`]), which every tool SHOULD have. Root operations are not
//! judged.

use std::collections::BTreeSet;

use serde_json::{Map, Value};

use crate::catalog::{Catalog, cut_node, name_of_ref};
use crate::id;

const VERB: &str = "name.verb";
const DECLARED: &str = "name.declared";
const PLURAL: &str = "name.plural";
const TRANSITION: &str = "name.transition";
const SEARCH: &str = "name.search";

/// What a listed verb is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VerbKind {
    /// One of the six standard verbs (ATIP-0018 1.5).
    Standard,
    /// A common verb that changes the state of one item and answers it (ATIP-0018 1.6).
    Transition,
    /// Any other common verb: its meaning alone is fixed.
    Common,
}

/// A verb of the closed table.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ListedVerb {
    pub verb: &'static str,
    pub kind: VerbKind,
    /// The words the verb replaces: no tool declares them.
    pub replaces: &'static [&'static str],
}

const fn standard(verb: &'static str, replaces: &'static [&'static str]) -> ListedVerb {
    ListedVerb {
        verb,
        kind: VerbKind::Standard,
        replaces,
    }
}

const fn transition(verb: &'static str, replaces: &'static [&'static str]) -> ListedVerb {
    ListedVerb {
        verb,
        kind: VerbKind::Transition,
        replaces,
    }
}

const fn common(verb: &'static str, replaces: &'static [&'static str]) -> ListedVerb {
    ListedVerb {
        verb,
        kind: VerbKind::Common,
        replaces,
    }
}

/// The standard verbs, then the common verbs, in the order of the tables of ATIP-0018 1.5 and 1.6.
pub const LISTED_VERBS: [ListedVerb; 52] = [
    standard("list", &[]),
    standard("get", &["show"]),
    standard("create", &[]),
    standard("update", &[]),
    standard("delete", &["rm", "remove"]),
    standard("search", &[]),
    transition("cancel", &["withdraw", "drop", "abandon", "dismiss"]),
    transition("revoke", &["yank", "unpublish", "overturn", "retract"]),
    transition("restore", &["unarchive", "undelete"]),
    transition("undo", &["revert"]),
    transition("defer", &["postpone", "hold", "snooze"]),
    transition("complete", &["done", "finish"]),
    transition("approve", &["ratify", "confirm"]),
    transition("reject", &["deny", "refuse", "decline", "dismiss"]),
    transition("start", &["wake", "boot", "launch"]),
    transition(
        "stop",
        &["end", "halt", "kill", "terminate", "sleep", "disconnect"],
    ),
    transition("pause", &["suspend"]),
    transition("resume", &["unpause", "unhold", "continue"]),
    transition("enable", &["activate"]),
    transition("disable", &["deactivate", "withhold"]),
    transition("retry", &["requeue", "rerun"]),
    transition("answer", &["reply"]),
    transition("acknowledge", &["ack"]),
    transition("close", &["resolve", "settle"]),
    transition("release", &["lift", "unlock"]),
    transition("move", &["transfer"]),
    common("accept", &[]),
    common("apply", &["commit"]),
    common("archive", &[]),
    common("assign", &["hand", "hand-over"]),
    common("build", &["compile"]),
    common("check", &["verify", "validate", "audit", "doctor"]),
    common("claim", &["take", "take-over", "fetch"]),
    common("clear", &["delete-all"]),
    common("connect", &["reconnect"]),
    common("download", &["listen", "watch"]),
    common("erase", &["forget", "expunge", "cut"]),
    common("export", &[]),
    common("import", &["ingest"]),
    common("install", &[]),
    common("keep", &["pin", "extend"]),
    common("lock", &[]),
    common("preview", &["plan", "inspect", "dry"]),
    common("promote", &[]),
    common("prune", &["purge", "compact", "gc"]),
    common("publish", &[]),
    common("reopen", &[]),
    common("reset", &["unpick", "wipe"]),
    common("restart", &["reboot"]),
    common("retire", &["decommission", "supersede"]),
    common("rotate", &["reissue", "renew"]),
    common("sync", &["refresh", "index"]),
];

fn listed(word: &str) -> Option<&'static ListedVerb> {
    LISTED_VERBS.iter().find(|listed| listed.verb == word)
}

/// The listed verbs that replace `word`, as "`cancel` or `reject`".
fn replacements(word: &str) -> Option<String> {
    let verbs: Vec<String> = LISTED_VERBS
        .iter()
        .filter(|listed| listed.replaces.contains(&word))
        .map(|listed| format!("`{}`", listed.verb))
        .collect();
    (!verbs.is_empty()).then(|| verbs.join(" or "))
}

/// The standard verb a word begins with and puts a noun on (`list-changes`).
fn noun_on_standard(word: &str) -> Option<&str> {
    let (head, _) = word.split_once('-')?;
    listed(head)
        .filter(|listed| listed.kind == VerbKind::Standard)
        .map(|listed| listed.verb)
}

/// Whether `word` is a word of ATIP-0018 1.1: lowercase kebab, at most 64 characters.
fn is_name(word: &str) -> bool {
    id::is_word(word) && word.len() <= id::MAX_OPERATION_ID
}

/// Why `verb`, which is no listed verb, is not the verb of an operation of a collection (ATIP-0018 1.7): none for
/// `<common verb>-<noun>` and for a declared word. A replaced word is named as that first (`delete-all` is `clear`), and
/// one that is declared is its declaration's problem alone.
fn verb_problem(verb: &str, declared: &BTreeSet<&str>) -> Option<String> {
    if let Some(use_instead) = replacements(verb) {
        return (!declared.contains(verb))
            .then(|| format!("`{verb}` is replaced: use {use_instead}"));
    }
    if let Some(standard) = noun_on_standard(verb) {
        return Some(format!(
            "`{verb}` puts a noun on the standard verb `{standard}`: make the noun a collection, or an argument of `{standard}`"
        ));
    }
    let head = verb.split_once('-').map(|(head, _)| head);
    if head.and_then(listed).is_some() || declared.contains(verb) {
        return None;
    }
    if let Some((head, use_instead)) = head.and_then(|head| Some((head, replacements(head)?))) {
        return Some(format!(
            "`{verb}` begins with `{head}`, which is replaced: use {use_instead}"
        ));
    }
    Some(format!(
        "`{verb}` is no listed verb: use one, `<common verb>-<noun>`, or declare it in tree.verbs with like, meaning and why"
    ))
}

/// The operations of collections: each tree entry with its id, collection and verb.
fn collection_operations(catalog: &Catalog) -> impl Iterator<Item = (&Value, &str, &str, &str)> {
    catalog.entries().iter().filter_map(|entry| {
        let id = entry["operation"].as_str()?;
        let (collection, verb) = id::split(id);
        Some((entry, id, collection?, verb))
    })
}

/// Every rule of words the catalog breaks, one line each, `<rule>: <what>`; empty when the names are right. The rules
/// read the tree alone.
pub fn problems(catalog: &Catalog) -> Vec<String> {
    let mut out = declaration_problems(catalog);
    for summary in rows(&catalog.tree["collections"]) {
        let name = word(&summary["collection"]);
        if summary["singular"].is_null() && summary["singleton"] != true && !name.ends_with('s') {
            out.push(format!(
                "{PLURAL}: collection {name} is not plural: use the plural, or declare `singular` when the plural is irregular; for a noun with no plural, name the item that is counted"
            ));
        }
    }
    let declared = rows(&catalog.tree["verbs"])
        .iter()
        .map(|entry| word(&entry["verb"]))
        .collect();
    for (_, id, _, verb) in collection_operations(catalog) {
        if listed(verb).is_none()
            && let Some(problem) = verb_problem(verb, &declared)
        {
            out.push(format!("{VERB}: {id}: {problem}"));
        }
    }
    out
}

/// What is wrong with the words the tool declares, `singular` and `tree.verbs`, one line each: all of [`problems`] that
/// the build of a tool refuses. The names of operations and collections are judged by `atip check` alone, so that a tool
/// that moves its names over several releases still starts.
pub(crate) fn declaration_problems(catalog: &Catalog) -> Vec<String> {
    let mut out = Vec::new();
    singulars(catalog, &mut out);
    let declared = declarations(catalog, &mut out);
    let used = collection_operations(catalog)
        .map(|(_, _, _, verb)| verb)
        .collect();
    for word in declared.difference(&used) {
        out.push(format!(
            "{DECLARED}: `{word}` is declared in tree.verbs and is the verb of no operation of a collection"
        ));
    }
    out
}

/// Where a `search` or a transition has another shape than ATIP-0018 1.5 and 1.6 give it, one line each, `<rule>:
/// <what>`: advice, never a failure. It reads the tree, and, of the operation documents and `schemas` answers, those the
/// catalog holds: the arguments and the answers are judged where they are held.
pub fn shape_advice(catalog: &Catalog) -> Vec<String> {
    let mut out = Vec::new();
    for (entry, id, collection, verb) in collection_operations(catalog) {
        match listed(verb) {
            Some(listed) if listed.kind == VerbKind::Transition => {
                transition_shape(catalog, collection, id, entry, &mut out);
            }
            Some(_) if verb == "search" => search_shape(catalog, collection, id, entry, &mut out),
            Some(_) | None => {}
        }
    }
    out
}

fn rows(value: &Value) -> &[Value] {
    value.as_array().map_or(&[], Vec::as_slice)
}

fn word(value: &Value) -> &str {
    value.as_str().unwrap_or_default()
}

fn summary_of<'c>(catalog: &'c Catalog, collection: &str) -> Option<&'c Value> {
    rows(&catalog.tree["collections"])
        .iter()
        .find(|summary| summary["collection"] == collection)
}

/// The `singular` a collection declares, judged (ATIP-0018 1.2).
fn singulars(catalog: &Catalog, out: &mut Vec<String>) {
    for summary in rows(&catalog.tree["collections"]) {
        let name = word(&summary["collection"]);
        let singleton = summary["singleton"] == true;
        let problem = match summary["singular"].as_str() {
            Some(_) if singleton => format!("the singleton {name} takes no `singular`"),
            Some(_) if name.ends_with('s') => {
                format!("collection {name} ends in `s` and takes no `singular`")
            }
            Some(singular) if singular == name => format!(
                "collection {name} is its own singular, a noun with no plural: name the item that is counted"
            ),
            Some(singular) if !is_name(singular) => format!(
                "collection {name}: the singular `{singular}` is no word of ATIP-0018 1.1: lowercase kebab, at most 64 characters"
            ),
            Some(_) | None => continue,
        };
        out.push(format!("{PLURAL}: {problem}"));
    }
}

/// The words `tree.verbs` declares, each judged (ATIP-0022 3.1).
fn declarations<'c>(catalog: &'c Catalog, out: &mut Vec<String>) -> BTreeSet<&'c str> {
    let mut declared = BTreeSet::new();
    for entry in rows(&catalog.tree["verbs"]) {
        let verb = word(&entry["verb"]);
        let like = word(&entry["like"]);
        if !is_name(verb) {
            out.push(format!(
                "{DECLARED}: `{verb}` is no word of ATIP-0018 1.1: lowercase kebab, at most 64 characters"
            ));
            continue;
        }
        if !declared.insert(verb) {
            out.push(format!("{DECLARED}: `{verb}` is declared twice"));
            continue;
        }
        for member in ["meaning", "why"] {
            if word(&entry[member]).trim().is_empty() {
                out.push(format!("{DECLARED}: the `{member}` of `{verb}` is empty"));
            }
        }
        if listed(verb).is_some() {
            out.push(format!(
                "{DECLARED}: `{verb}` is a listed verb already: drop the declaration"
            ));
        } else if let Some(use_instead) = replacements(verb) {
            out.push(format!(
                "{DECLARED}: `{verb}` is replaced: name the operation {use_instead}"
            ));
        } else if let Some(standard) = noun_on_standard(verb) {
            out.push(format!(
                "{DECLARED}: `{verb}` puts a noun on the standard verb `{standard}`, which no declaration allows"
            ));
        }
        if listed(like).is_none() {
            out.push(format!(
                "{DECLARED}: `like` of `{verb}` is `{like}`, which is no listed verb"
            ));
        }
    }
    declared
}

/// A transition acts on one item (of a singleton, on the collection), changes state and answers the item
/// (ATIP-0018 1.6). A `destructive` one answers its preview and commit reports (ATIP-0041 1).
fn transition_shape(
    catalog: &Catalog,
    collection: &str,
    id: &str,
    entry: &Value,
    out: &mut Vec<String>,
) {
    let summary = summary_of(catalog, collection);
    let on = if summary.is_some_and(|summary| summary["singleton"] == true) {
        "collection"
    } else {
        "item"
    };
    if entry["on"] != on {
        out.push(format!("{TRANSITION}: {id}: a transition acts on the {on}"));
    }
    if entry["effect"] == "read" {
        out.push(format!(
            "{TRANSITION}: {id}: a transition is a write or destructive"
        ));
    }
    let Some(item) = summary.and_then(|summary| summary["item"].as_str()) else {
        return;
    };
    if entry["effect"] == "write"
        && let Some(document) = catalog.operations.get(id)
        && !rows(&document["outputs"])
            .iter()
            .any(|output| output["batch"] != true && output["schemaRef"] == item)
    {
        out.push(format!(
            "{TRANSITION}: {id}: a transition answers the item {item}"
        ));
    }
}

/// Whether the `data` of `root`, a schema of `schemas`, is an object requiring `items`, an array of `item`: what `list`
/// and `search` answer (ATIP-0018 1.5).
pub(crate) fn answers_items(schemas: &Map<String, Value>, root: &str, item: &str) -> bool {
    let Some(root) = cut_node(schemas, schemas.get(root)) else {
        return false;
    };
    let items = &root["properties"]["items"];
    rows(&root["required"]).iter().any(|name| name == "items")
        && items["type"] == "array"
        && items["items"]["$ref"] == item
}

/// `search` is a read on a collection that takes `query`, pages, and answers the items (ATIP-0018 1.5).
fn search_shape(
    catalog: &Catalog,
    collection: &str,
    id: &str,
    entry: &Value,
    out: &mut Vec<String>,
) {
    let summary = summary_of(catalog, collection);
    if entry["on"] != "collection"
        || entry["effect"] != "read"
        || summary.is_some_and(|summary| summary["singleton"] == true)
    {
        out.push(format!(
            "{SEARCH}: {id}: search is a read on the collection, of a collection that is no singleton"
        ));
    }
    let Some(document) = catalog.operations.get(id) else {
        return;
    };
    let arguments = catalog.full_arguments(document);
    let missing: Vec<&str> = ["query", "limit", "cursor"]
        .into_iter()
        .filter(|name| !arguments.iter().any(|argument| argument["name"] == *name))
        .collect();
    if !missing.is_empty() {
        out.push(format!(
            "{SEARCH}: {id}: search takes query, limit and cursor, and lacks {}",
            missing.join(", ")
        ));
    }
    let item = summary.and_then(|summary| summary["item"].as_str());
    if let Some(item) = item
        && let Some(schemas) = catalog
            .schemas
            .get(id)
            .and_then(|answer| answer["schemas"].as_object())
        && !rows(&document["outputs"])
            .iter()
            .filter(|output| output["batch"] != true)
            .any(|output| answers_items(schemas, name_of_ref(word(&output["schemaRef"])), item))
    {
        out.push(format!(
            "{SEARCH}: {id}: search answers an object requiring items, an array of {item}"
        ));
    }
}
