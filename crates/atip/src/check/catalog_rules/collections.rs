//! The rules of the collections and R1–R5 (ATIP-0018 1), and of the query registries (ATIP-0031 and ATIP-0032).

use std::collections::BTreeSet;

use serde_json::{Map, Value};

use super::arguments::domain_problems;
use super::fields::resolve_path;
use super::{COLLECTION_UNDECLARED, SINGLETON_VERB};
use crate::catalog::{Catalog, cut_node, name_of_ref, path_segments, value_type_of};
use crate::check::bad;
use crate::check::json::{has, list, same, text, texts};
use crate::id;

const RELATION_MAX_MISSING: &str = "cat.query-relation-max-limit-missing";

const SKILLS_MISSING: &str = "cat.skills-missing";

const COLLECTION_NO_DOCUMENT: &str = "cat.collection-without-document";
const COLLECTION_DIFFERS: &str = "cat.collection-document-differs";
const COLLECTION_OPERATIONS: &str = "cat.collection-operations";
const COLLECTION_ORDER: &str = "cat.collection-order";
const R1: &str = "cat.r1-root-is-collection";

const R3: &str = "cat.r3-action-is-child";
const R4: &str = "cat.r4-collection-twice";
const R5: &str = "cat.r5-reserved-name";
const ATIP_PREFIX: &str = "cat.atip-prefix-reserved";
const R5_CHILD: &str = "cat.r5-skills-child-collection";
const PARENT_MISSING: &str = "cat.parent-missing";
const PARENT_NESTED: &str = "cat.parent-has-parent";
const PARENT_SINGLETON: &str = "cat.parent-singleton";

const VERB_EFFECT: &str = "cat.verb-effect";

const ACTION_ON: &str = "cat.action-on";

const QUERY_FIELD: &str = "cat.query-field";
const QUERY_OPERATORS: &str = "cat.query-operators";
const QUERY_SORTABLE: &str = "cat.query-sortable-repeatable";
const QUERY_DEFAULT_SORT: &str = "cat.query-default-sort";
const QUERY_RELATION: &str = "cat.query-relation";
const QUERY_RELATION_MAX: &str = "cat.query-relation-max-limit";
const QUERY_RELATION_DEFAULT_LIMIT: &str = "cat.query-relation-default-limit";
const QUERY_RELATION_TARGET_LIST: &str = "cat.query-relation-target-list";

const GROUP_UNKNOWN: &str = "tree.group-collection-unknown";
const GROUP_COLLECTION_TWICE: &str = "tree.group-collection-twice";
const GROUP_TWICE: &str = "tree.group-twice";
const GUIDE_UNKNOWN: &str = "collection.guide-unknown";

/// The operators ATIP-0031 2 allows for a field of its type.
fn allowed_operators(field: &Value) -> Vec<&'static str> {
    if field["repeatable"] == true {
        return vec!["$exists", "$contains"];
    }
    let eq = ["$eq", "$ne", "$in", "$nin", "$exists"];
    let order = ["$lt", "$lte", "$gt", "$gte"];
    match value_type_of(field) {
        "enum" => eq.to_vec(),
        "boolean" => vec!["$eq", "$ne", "$exists"],
        "integer" | "number" => eq.iter().chain(&order).copied().collect(),
        _ => {
            let date = matches!(
                field["domain"]["format"].as_str(),
                Some("date" | "date-time")
            );
            let mut out: Vec<&str> = eq.to_vec();
            out.extend(["$contains", "$startsWith"]);
            if date {
                out.extend(order);
            }
            out
        }
    }
}

/// The collections, their documents, R1–R5, nesting and singletons (ATIP-0018 1, 2).
pub(crate) fn collection_problems(catalog: &Catalog, out: &mut Vec<String>) {
    let entries = catalog.entries();
    let ids: Vec<String> = entries
        .iter()
        .map(|entry| text(&entry["operation"]).into_owned())
        .collect();
    let summaries = list(&catalog.tree["collections"]);
    let names: Vec<String> = summaries
        .iter()
        .map(|collection| text(&collection["collection"]).into_owned())
        .collect();
    let distinct: BTreeSet<&String> = names.iter().collect();
    if distinct.len() != names.len() {
        out.push(bad(
            R4,
            "a collection name appears twice in tree.collections (R4)",
        ));
    }
    for id in &ids {
        let (collection, verb) = id::split(id);
        match collection {
            None => {
                if names.iter().any(|name| name == verb) {
                    out.push(bad(
                        R1,
                        format!("the root operation {id} has the name of a collection (R1)"),
                    ));
                }
                if (verb == "skills" || verb == "schema") && id != "schema" {
                    out.push(bad(
                        R5,
                        format!(
                            "{id}: the root operation names schema and skills are reserved (R5)"
                        ),
                    ));
                }
                if verb == "atip" {
                    out.push(bad(
                        ATIP_PREFIX,
                        format!("{id}: a root operation is named atip: the components atip.* of the derived OpenAPI document are the contract's (ATIP-0052 1.1 item 5)"),
                    ));
                }
            }
            Some(collection) if !names.iter().any(|name| name == collection) => {
                out.push(bad(
                    COLLECTION_UNDECLARED,
                    format!(
                        "{id}: its collection {collection} is not in tree.collections (ATIP-0018 2)"
                    ),
                ));
            }
            Some(_) => {}
        }
        if collection == Some("schema") {
            out.push(bad(R5, format!("{id}: no collection is named schema (R5)")));
        }
    }
    for name in &names {
        if name == "schema" {
            out.push(bad(R5, "a collection is named schema (R5)"));
        }
        if name == "atip" {
            out.push(bad(
                ATIP_PREFIX,
                "a collection is named atip: the components atip.* of the derived OpenAPI document are the contract's (ATIP-0052 1.1 item 5)",
            ));
        }
    }
    for (index, summary) in summaries.iter().enumerate() {
        let name = text(&summary["collection"]);
        let own: Vec<&Value> = entries
            .iter()
            .filter(|entry| {
                entry["operation"]
                    .as_str()
                    .is_some_and(|id| id::split(id).0 == Some(name.as_ref()))
            })
            .collect();
        let Some(document) = catalog.collections.get(name.as_ref()) else {
            out.push(bad(
                COLLECTION_NO_DOCUMENT,
                format!("collection {name} is in the tree and has no collection document"),
            ));
            continue;
        };
        for key in [
            "summary",
            "parent",
            "singleton",
            "singular",
            "item",
            "query",
        ] {
            if !same(&summary[key], &document[key]) {
                out.push(bad(COLLECTION_DIFFERS, format!("collection {name}: {key} differs between the tree and the collection document")));
            }
        }
        let own_value = Value::Array(own.iter().map(|entry| (*entry).clone()).collect());
        if !same(&document["operations"], &own_value) {
            out.push(bad(
                COLLECTION_OPERATIONS,
                format!("collection {name}: its operations are not the tree entries of {name}.*"),
            ));
        }
        if own.is_empty() {
            out.push(bad(
                COLLECTION_OPERATIONS,
                format!("collection {name} has no operation"),
            ));
        }
        if let Some(parent) = summary["parent"].as_str() {
            if parent == "skills" {
                out.push(bad(R5_CHILD, format!("collection {name}: skills, the guide collection, has no child collection (R5)")));
            }
            match summaries.iter().find(|other| other["collection"] == parent) {
                None => out.push(bad(
                    PARENT_MISSING,
                    format!("collection {name}: its parent {parent} is not in tree.collections"),
                )),
                Some(found) => {
                    if has(found, "parent") {
                        out.push(bad(PARENT_NESTED, format!("collection {name}: its parent {parent} has a parent itself (one level of nesting)")));
                    }
                    if found["singleton"] == true {
                        out.push(bad(
                            PARENT_SINGLETON,
                            format!("collection {name}: its parent {parent} is a singleton"),
                        ));
                    }
                    if names
                        .iter()
                        .position(|other| other == parent)
                        .is_some_and(|at| at > index)
                    {
                        out.push(bad(
                            COLLECTION_ORDER,
                            format!("collection {name} comes before its parent {parent}"),
                        ));
                    }
                }
            }
        }
        if summary["singleton"] == true
            && summaries
                .iter()
                .any(|other| other["parent"] == name.as_ref())
        {
            out.push(bad(
                PARENT_SINGLETON,
                format!("singleton {name} is the parent of a collection"),
            ));
        }
        let children: Vec<String> = summaries
            .iter()
            .filter(|other| other["parent"] == name.as_ref())
            .map(|other| text(&other["collection"]).into_owned())
            .collect();
        for entry in &own {
            let id = text(&entry["operation"]);
            let verb = id::split(&id).1;
            if entry["on"] == "item" && children.iter().any(|child| child == verb) {
                out.push(bad(
                    R3,
                    format!("{id}: an action on an item has the name of a child collection (R3)"),
                ));
            }
        }
        for entry in &own {
            let id = text(&entry["operation"]);
            let verb = id::split(&id).1;
            let standard = id::is_standard_verb(verb);
            if standard && has(entry, "on") {
                out.push(bad(ACTION_ON, format!("{id}: a standard verb has no on")));
            }
            if !standard && entry["on"] != "collection" && entry["on"] != "item" {
                out.push(bad(
                    ACTION_ON,
                    format!("{id}: an action says on: collection or on: item"),
                ));
            }
            if summary["singleton"] == true
                && (matches!(verb, "list" | "create" | "delete") || entry["on"] == "item")
            {
                out.push(bad(
                    SINGLETON_VERB,
                    format!("{id}: a singleton offers get, update and actions on the collection"),
                ));
            }
            let effect = &entry["effect"];
            if matches!(verb, "list" | "get") && effect != "read" {
                out.push(bad(VERB_EFFECT, format!("{id}: {verb} is a read")));
            }
            if verb == "create" && effect != "write" {
                out.push(bad(VERB_EFFECT, format!("{id}: create is a write")));
            }
            if matches!(verb, "update" | "delete") && effect == "read" {
                out.push(bad(
                    VERB_EFFECT,
                    format!("{id}: {verb} is a write or destructive"),
                ));
            }
        }
    }
    let skills: Vec<&str> = ids
        .iter()
        .map(String::as_str)
        .filter(|id| id::split(id).0 == Some("skills"))
        .collect();
    if skills
        .iter()
        .any(|id| !matches!(*id, "skills.list" | "skills.get"))
    {
        out.push(bad(
            R5,
            "skills offers only skills.list and skills.get (R5)",
        ));
    }
    if catalog.level() == "L2"
        && !(skills.contains(&"skills.list") && skills.contains(&"skills.get"))
    {
        out.push(bad(
            SKILLS_MISSING,
            "an L2 tree lists skills.list and skills.get",
        ));
    }
    group_problems(catalog, &names, out);
    guide_problems(catalog, &names, &ids, out);
}

/// `tree.groups`: each group once, naming collections of the tree, each in one group at most (ATIP-0022 3.1).
fn group_problems(catalog: &Catalog, names: &[String], out: &mut Vec<String>) {
    let mut groups = BTreeSet::new();
    let mut grouped = BTreeSet::new();
    for entry in list(&catalog.tree["groups"]) {
        let group = text(&entry["group"]);
        if !groups.insert(group.clone()) {
            out.push(bad(
                GROUP_TWICE,
                format!("group {group} appears twice in tree.groups"),
            ));
        }
        for name in texts(&entry["collections"]) {
            if !names.contains(&name) {
                out.push(bad(
                    GROUP_UNKNOWN,
                    format!("group {group}: its collection {name} is not in tree.collections"),
                ));
            }
            if !grouped.insert(name.clone()) {
                out.push(bad(
                    GROUP_COLLECTION_TWICE,
                    format!("group {group}: collection {name} is in a group already"),
                ));
            }
        }
    }
}

/// Each guide of a collection document is one `skills.list` lists: none where the tree has no `skills.list`, and judged
/// where the listed ids are known ([`Catalog::guides`]).
fn guide_problems(catalog: &Catalog, names: &[String], ids: &[String], out: &mut Vec<String>) {
    let listing = ids.iter().any(|id| id == "skills.list");
    for name in names {
        let Some(document) = catalog.collections.get(name) else {
            continue;
        };
        for guide in texts(&document["guides"]) {
            if !listing || !(catalog.guides.is_empty() || catalog.guides.contains(&guide)) {
                out.push(bad(
                    GUIDE_UNKNOWN,
                    format!("collection {name}: its guide {guide} is none skills.list lists"),
                ));
            }
        }
    }
}

/// The query registry of one collection (ATIP-0031 2, 5, ATIP-0032 2, ATIP-0031 7 rule 4 and ATIP-0020 4.1).
pub(crate) fn query_registry_problems(
    catalog: &Catalog,
    name: &str,
    collection: &Value,
    out: &mut Vec<String>,
) {
    let query = &collection["query"];
    if !query.is_object() {
        return;
    }
    let at = format!("collection {name} query");
    let item_name = collection["item"].as_str().map(name_of_ref);
    let mut item_schemas: Option<&Map<String, Value>> = None;
    for id in catalog.operations.keys() {
        if id::split(id).0 != Some(name) {
            continue;
        }
        let schemas = catalog
            .schemas
            .get(id)
            .and_then(|answer| answer["schemas"].as_object());
        if let (Some(schemas), Some(item_name)) = (schemas, item_name)
            && schemas.contains_key(item_name)
        {
            item_schemas = Some(schemas);
        }
    }
    let item = match (item_schemas, item_name) {
        (Some(schemas), Some(item_name)) => cut_node(schemas, schemas.get(item_name)),
        _ => None,
    };
    let fields = list(&query["fields"]);
    for field in fields {
        let label = format!("{at} field {}", text(&field["name"]));
        let field_name = text(&field["name"]);
        if let (Some(item), Some(schemas)) = (item, item_schemas)
            && resolve_path(schemas, item, &field_name).is_none()
        {
            out.push(bad(
                QUERY_FIELD,
                format!("{label} is no path into the item schema (ATIP-0029 1)"),
            ));
        }
        if path_segments(&field_name).is_none() {
            out.push(bad(QUERY_FIELD, format!("{label} is not a field path")));
        }
        let allowed = allowed_operators(field);
        for operator in texts(&field["operators"]) {
            if !allowed.contains(&operator.as_str()) {
                out.push(bad(
                    QUERY_OPERATORS,
                    format!("{label}: {operator} is not an operator of its type (ATIP-0031 2)"),
                ));
            }
        }
        if field["repeatable"] == true && field["sortable"] == true {
            out.push(bad(
                QUERY_SORTABLE,
                format!("{label}: a repeatable field is not sortable"),
            ));
        }
        if let Some(domain) = field["domain"].as_object() {
            domain_problems(value_type_of(field), domain, &label, out);
        }
    }
    let mut sortable: Vec<String> = vec!["id".to_string()];
    sortable.extend(
        fields
            .iter()
            .filter(|field| field["sortable"] == true)
            .map(|field| text(&field["name"]).into_owned()),
    );
    let mut seen: BTreeSet<String> = BTreeSet::new();
    for entry in texts(&query["defaultSort"]) {
        let path = entry.strip_prefix('-').unwrap_or(&entry).to_string();
        if !sortable.contains(&path) || seen.contains(&path) {
            out.push(bad(
                QUERY_DEFAULT_SORT,
                format!("{at}: defaultSort {entry} is not a sortable field named once"),
            ));
        }
        seen.insert(path);
    }
    for relation in list(&query["relations"]) {
        let label = format!("{at} relation {}", text(&relation["name"]));
        let target = text(&relation["collection"]);
        if !catalog.collections.contains_key(target.as_ref()) {
            out.push(bad(
                QUERY_RELATION,
                format!("{label}: its collection {target} is not in the catalog"),
            ));
        }
        let member = text(&relation["name"]);
        if let Some(item) = item {
            if !item["properties"]
                .as_object()
                .is_some_and(|properties| properties.contains_key(member.as_ref()))
            {
                out.push(bad(
                    QUERY_RELATION,
                    format!("{label} is no member of the item schema"),
                ));
            }
            if list(&item["required"])
                .iter()
                .any(|required| *required == member.as_ref())
            {
                out.push(bad(
                    QUERY_RELATION,
                    format!("{label}: a relation member is optional in the item schema"),
                ));
            }
        }
        if relation["many"] == true && !has(relation, "maxLimit") {
            out.push(bad(
                RELATION_MAX_MISSING,
                format!("{label}: a relation with many declares maxLimit (ATIP-0032 2)"),
            ));
        }
        if relation["many"] != true && has(relation, "maxLimit") {
            out.push(bad(
                QUERY_RELATION_MAX,
                format!("{label}: maxLimit only with many"),
            ));
        }
        if has(relation, "defaultLimit") {
            if relation["many"] != true {
                out.push(bad(
                    QUERY_RELATION_DEFAULT_LIMIT,
                    format!("{label}: defaultLimit only with many (ATIP-0032 2)"),
                ));
            } else if let (Some(default_limit), Some(max_limit)) = (
                relation["defaultLimit"].as_u64(),
                relation["maxLimit"].as_u64(),
            ) && default_limit > max_limit
            {
                out.push(bad(
                    QUERY_RELATION_DEFAULT_LIMIT,
                    format!(
                        "{label}: defaultLimit ({default_limit}) exceeds maxLimit ({max_limit}) (ATIP-0032 2)"
                    ),
                ));
            }
        }
        if relation["many"] == true
            && catalog.contract_version() == "2.1"
            && catalog.collections.contains_key(target.as_ref())
            && !catalog.operations.contains_key(&format!("{target}.list"))
        {
            out.push(bad(
                QUERY_RELATION_TARGET_LIST,
                format!(
                    "{label}: target collection {target} offers no {target}.list (ATIP-0032 2.1)"
                ),
            ));
        }
        if relation["fields"].is_array()
            && let Some((paths, keep)) = catalog.target_fields(&target)
        {
            for path in texts(&relation["fields"]) {
                if !paths.contains(&path) && !keep.contains(&path) {
                    out.push(bad(
                        QUERY_RELATION,
                        format!("{label}: field {path} is not selectable on {target}"),
                    ));
                }
            }
        }
    }
}
