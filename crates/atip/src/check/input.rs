//! Input documents (ATIP-0019 1, 3.1, ATIP-0024 1.1 step 2): the bounds and the profile of a query (ATIP-0031 and ATIP-0032), the rules on `id` and
//! `parent` (ATIP-0018 1.3, 1.4), the `Input` an operation's arguments derive, and the stateless relations
//! (`constraints`, the reserved pair `commit` and `planDigest`).

use std::collections::BTreeSet;

use serde_json::{Map, Value, json};

use super::bad;
use super::json::{escape_pointer, given, list, same, text, texts};
use super::validator::{Class, input_issue, named_rejection, rejection};
use crate::catalog::{Catalog, ID_PATTERN, derive_input, is_required, name_of, value_schema};
use crate::condition::is_finer_input_code;
use crate::id;

pub(crate) const CONSTRAINT: &str = "input.constraint";
pub(crate) const COMMIT_DIGEST: &str = "input.commit-digest";
pub(crate) const UNKNOWN: &str = "input.unknown-argument";
pub(crate) const MISSING: &str = "input.missing-argument";
pub(crate) const VALUE: &str = "input.invalid-value";

pub(crate) const Q_CONDITIONS: &str = "query.limit-conditions";
pub(crate) const Q_DEPTH: &str = "query.limit-depth";
pub(crate) const Q_LIST_ITEMS: &str = "query.limit-list-items";
pub(crate) const Q_MAX_LIMIT: &str = "query.max-limit";
pub(crate) const Q_UNKNOWN_FIELD: &str = "query.unknown-field";
pub(crate) const Q_OPERATOR: &str = "query.operator-not-allowed";
pub(crate) const Q_OPERAND: &str = "query.operand";
pub(crate) const Q_NULL: &str = "query.null";
pub(crate) const Q_EMPTY: &str = "query.empty";
pub(crate) const Q_BARE_ARRAY: &str = "query.bare-array";
pub(crate) const Q_SORT: &str = "query.sort-not-allowed";
pub(crate) const Q_SORT_TWICE: &str = "query.sort-duplicate";
pub(crate) const Q_RELATION: &str = "query.relation-not-allowed";
pub(crate) const Q_OPTION: &str = "query.include-option";
pub(crate) const Q_INCLUDE_FIELDS: &str = "query.include-fields";
pub(crate) const Q_LAYERS: &str = "query.layered-schema";

pub(crate) const ID_PATTERN_RULE: &str = "id.pattern";
pub(crate) const ID_DOT: &str = "id.dot-segment";
pub(crate) const ID_VERB: &str = "id.verb-collision";
pub(crate) const PARENT_PATTERN: &str = "parent.pattern";
pub(crate) const PARENT_DOT: &str = "parent.dot-segment";
pub(crate) const PARENT_VERB: &str = "parent.verb-collision";

const LOGICAL_OPERATORS: [&str; 3] = ["$and", "$or", "$not"];

/// The members of an object, none for any other value.
fn members(value: &Value) -> Option<&Map<String, Value>> {
    value.as_object()
}

/// The stateless relations of an operation (`constraints` and the reserved pair `commit` and `planDigest`) over one input
/// document. `arguments` is its full argument set.
pub(crate) fn constraint_problems(
    operation: &Value,
    arguments: &[Value],
    document: &Value,
) -> Vec<String> {
    let mut out = Vec::new();
    let has_name = |name: &str| arguments.iter().any(|argument| argument["name"] == name);
    for constraint in list(&operation["constraints"]) {
        if !constraint.is_object() {
            continue;
        }
        let names = texts(&constraint["names"]);
        let count = names
            .iter()
            .filter(|name| given(arguments, document, name))
            .count();
        let joined = names.join(", ");
        match constraint["rule"].as_str() {
            Some("atLeastOne") if count < 1 => out.push(bad(
                CONSTRAINT,
                format!("none of {joined} is given (atLeastOne)"),
            )),
            Some("exactlyOne") if count != 1 => out.push(bad(
                CONSTRAINT,
                format!("{count} of {joined} are given (exactlyOne)"),
            )),
            Some("atMostOne") if count > 1 => out.push(bad(
                CONSTRAINT,
                format!("{count} of {joined} are given (atMostOne)"),
            )),
            Some(rule @ ("requires" | "forbids")) if constraint["if"].is_object() => {
                let condition = &constraint["if"];
                if condition_holds(condition, document, arguments) {
                    let named = text(&condition["name"]);
                    if rule == "requires" {
                        for target in texts(&constraint["require"]) {
                            if !given(arguments, document, &target) {
                                out.push(bad(CONSTRAINT, format!("{named} requires {target}")));
                            }
                        }
                    } else {
                        for target in texts(&constraint["forbid"]) {
                            if given(arguments, document, &target) {
                                out.push(bad(CONSTRAINT, format!("{named} forbids {target}")));
                            }
                        }
                    }
                }
            }
            _ => {}
        }
    }
    if has_name("commit") && has_name("planDigest") {
        let commit = given(arguments, document, "commit");
        // where the plan is remembered, a commit may leave its digest out (ATIP-0041 1.6)
        if commit != given(arguments, document, "planDigest")
            && !(commit && operation["planMemory"].is_object())
        {
            out.push(bad(
                COMMIT_DIGEST,
                "commit and planDigest require each other",
            ));
        }
    }
    out
}

/// Whether the `if` of a `requires` or `forbids` constraint holds: its argument is given and, with `in`, has one of those
/// values (an array value when any item does).
pub(crate) fn condition_holds(condition: &Value, document: &Value, arguments: &[Value]) -> bool {
    let name = text(&condition["name"]);
    if !given(arguments, document, &name) {
        return false;
    }
    let Some(values) = condition.get("in") else {
        return true;
    };
    let allowed = list(values);
    let value = &document[name.as_ref()];
    match value {
        Value::Array(items) => items.iter().any(|item| allowed.contains(item)),
        other => allowed.contains(other),
    }
}

/// The arguments a caller can add to `document` to satisfy a constraint of `operation` that it breaks and that refuses
/// with `error`'s code (ATIP-0023 1.1), or, where a finer input code takes the place of `MISSING_ARGUMENT` (ATIP-0002
/// 4.2), the required arguments it lacks.
pub(crate) fn addable_arguments(
    operation: &Value,
    arguments: &[Value],
    document: &Value,
    error: &Value,
) -> Vec<String> {
    let names: Vec<&str> = arguments
        .iter()
        .filter_map(|argument| argument["name"].as_str())
        .collect();
    let unnamed = error["code"] == "INPUT_INVALID" && error["reason"] == "CONSTRAINT";
    let mut out = Vec::new();
    if unnamed
        && names.contains(&"commit")
        // a digest that a party is not shown is taken all the same, and is still for a commit (ATIP-0041 1.7)
        && (names.contains(&"planDigest") || operation["planMemory"].is_object())
        && given(arguments, document, "commit") != given(arguments, document, "planDigest")
    {
        out.push(
            if given(arguments, document, "commit") {
                "planDigest"
            } else {
                "commit"
            }
            .to_string(),
        );
    }
    for constraint in list(&operation["constraints"]) {
        if !constraint.is_object() {
            continue;
        }
        let applies = match constraint["code"].as_str() {
            Some(code) => error["code"] == code,
            None => unnamed,
        };
        if !applies {
            continue;
        }
        let listed = texts(&constraint["names"]);
        let rule = constraint["rule"].as_str();
        if matches!(rule, Some("atLeastOne" | "exactlyOne"))
            && !listed.iter().any(|name| given(arguments, document, name))
        {
            out.extend(listed);
        }
        if rule == Some("requires")
            && constraint["if"].is_object()
            && condition_holds(&constraint["if"], document, arguments)
        {
            out.extend(
                texts(&constraint["require"])
                    .into_iter()
                    .filter(|target| !given(arguments, document, target)),
            );
        }
    }
    if is_finer_input_code(&text(&error["code"])) {
        out.extend(
            arguments
                .iter()
                .filter(|argument| {
                    is_required(argument) && document.get(name_of(argument)).is_none()
                })
                .map(|argument| name_of(argument).to_string()),
        );
    }
    out
}

/// The verbs of the actions with `on: "collection"` of a collection.
pub(crate) fn collection_action_verbs<'c>(
    catalog: &'c Catalog,
    collection: Option<&str>,
) -> Vec<&'c str> {
    collection
        .and_then(|name| catalog.collections.get(name))
        .map_or_else(Default::default, |document| {
            list(&document["operations"])
                .iter()
                .filter(|entry| entry["on"] == "collection")
                .filter_map(|entry| entry["operation"].as_str())
                .map(|id| id::split(id).1)
                .collect()
        })
}

/// The pattern, dot-segment and R2 rules on `id` and `parent` (ATIP-0018 1.4, 1.3), for a value that is a string.
pub(crate) fn identifier_problems(
    catalog: &Catalog,
    operation: &Value,
    document: &Value,
) -> Vec<String> {
    let mut out = Vec::new();
    let own = operation["operation"]
        .as_str()
        .and_then(|id| id::split(id).0);
    let parent = own
        .and_then(|name| catalog.collections.get(name))
        .and_then(|collection| collection["parent"].as_str());
    for (name, pattern_rule, dot_rule, verb_rule, scope) in [
        ("id", ID_PATTERN_RULE, ID_DOT, ID_VERB, own),
        ("parent", PARENT_PATTERN, PARENT_DOT, PARENT_VERB, parent),
    ] {
        let Some(value) = document[name].as_str() else {
            continue;
        };
        if !crate::step::matches_id_pattern(value) {
            out.push(bad(
                pattern_rule,
                format!("/{name} {} does not match {ID_PATTERN}", json!(value)),
            ));
        } else if value == "." || value == ".." {
            out.push(bad(
                dot_rule,
                format!("/{name} is {}, a dot-segment", json!(value)),
            ));
        } else if collection_action_verbs(catalog, scope).contains(&value) {
            out.push(bad(
                verb_rule,
                format!(
                    "/{name} {value} is the verb of an action on {} (R2)",
                    scope.unwrap_or("undefined")
                ),
            ));
        }
    }
    out
}

/// The relation of a registry named `name`.
pub(crate) fn relation_of<'q>(query: &'q Value, name: &str) -> Option<&'q Value> {
    list(&query["relations"])
        .iter()
        .find(|relation| relation.is_object() && relation["name"] == name)
}

/// A limit of a registry as a number (`Number(x)` of a value that is absent compares false).
fn limit(limits: &Value, name: &str) -> f64 {
    limits[name].as_f64().unwrap_or(f64::NAN)
}

/// Counts `where` against the limits (ATIP-0031 4): conditions, depth, list lengths. The walk keeps its own stack.
fn where_limits(root: &Value, limits: &Value, at: &str) -> (u64, Vec<String>) {
    let mut problems = Vec::new();
    let mut conditions: u64 = 0;
    let mut deepest: u64 = 0;
    let list_items = limit(limits, "listItems");
    let shown = |name: &str| text(&limits[name]).into_owned();
    let mut stack: Vec<(&Value, u64, String)> = vec![(root, 0, at.to_string())];
    while let Some((node, depth, pointer)) = stack.pop() {
        let Some(object) = node.as_object() else {
            continue;
        };
        deepest = deepest.max(depth);
        let mut later: Vec<(&Value, u64, String)> = Vec::new();
        for (key, value) in object {
            let here = format!("{pointer}/{}", escape_pointer(key));
            if key == "$and" || key == "$or" {
                if let Some(items) = value.as_array() {
                    if items.len() as f64 > list_items {
                        problems.push(bad(
                            Q_LIST_ITEMS,
                            format!(
                                "{here} has {} items, over listItems {}",
                                items.len(),
                                shown("listItems")
                            ),
                        ));
                    }
                    for (index, item) in items.iter().enumerate() {
                        later.push((item, depth + 1, format!("{here}/{index}")));
                    }
                }
            } else if key == "$not" {
                later.push((value, depth + 1, here));
            } else if let Some(operators) = value.as_object() {
                for (operator, operand) in operators {
                    conditions += 1;
                    if let (true, Some(items)) =
                        (operator == "$in" || operator == "$nin", operand.as_array())
                        && items.len() as f64 > list_items
                    {
                        problems.push(bad(
                            Q_LIST_ITEMS,
                            format!(
                                "{here}/{operator} has {} items, over listItems {}",
                                items.len(),
                                shown("listItems")
                            ),
                        ));
                    }
                }
            } else {
                conditions += 1;
            }
        }
        // Visited in document order, as the recursive walk of check.ts does.
        stack.extend(later.into_iter().rev());
    }
    if deepest as f64 > limit(limits, "depth") {
        problems.push(bad(
            Q_DEPTH,
            format!(
                "{at} is {deepest} logical operators deep, over depth {}",
                shown("depth")
            ),
        ));
    }
    (conditions, problems)
}

/// The limit violations of a request's `where` and `include.<relation>.where` (ATIP-0024 1.1 step 2 (a)).
pub(crate) fn limit_problems(
    catalog: &Catalog,
    operation: &Value,
    document: &Value,
) -> Vec<String> {
    let Some(query) = query_of(catalog, operation) else {
        return Vec::new();
    };
    let limits = &query["limits"];
    if !limits.is_object() {
        return Vec::new();
    }
    let mut out = Vec::new();
    let mut conditions = 0;
    if let Some(filter) = document.get("where") {
        let (count, problems) = where_limits(filter, limits, "/where");
        conditions += count;
        out.extend(problems);
    }
    if let Some(include) = members(&document["include"]) {
        for (name, options) in include {
            let target = relation_of(query, name)
                .and_then(|relation| relation["collection"].as_str())
                .and_then(|collection| catalog.collections.get(collection))
                .map(|collection| &collection["query"]);
            let (Some(filter), Some(target)) = (options.get("where"), target) else {
                continue;
            };
            if !options.is_object() || !target.is_object() || !target["limits"].is_object() {
                continue;
            }
            let (count, problems) =
                where_limits(filter, &target["limits"], &format!("/include/{name}/where"));
            conditions += count;
            out.extend(problems);
        }
    }
    if conditions as f64 > limit(limits, "conditions") {
        out.push(bad(
            Q_CONDITIONS,
            format!(
                "{conditions} conditions, over conditions {}",
                text(&limits["conditions"])
            ),
        ));
    }
    out
}

/// The registry of an operation's collection.
pub(crate) fn query_of<'c>(catalog: &'c Catalog, operation: &Value) -> Option<&'c Value> {
    operation["operation"]
        .as_str()
        .and_then(|id| catalog.query_of(id))
}

/// The value schema of a query field's scalar: its type, `possibleValues` and `domain`.
fn scalar_schema(field: &Value) -> Value {
    let mut scalar = field.clone();
    if let Some(object) = scalar.as_object_mut() {
        object.insert("repeatable".into(), Value::Bool(false));
        object.insert("required".into(), Value::Bool(false));
    }
    value_schema(&scalar)
}

/// Whether `value` is a valid scalar operand of the field.
fn scalar_fits(field: &Value, value: &Value) -> bool {
    !value.is_null()
        && !value.is_object()
        && !value.is_array()
        && rejection(&scalar_schema(field), value).is_none()
}

/// One field's condition (ATIP-0031 2, 3).
fn condition_problems(field: &Value, value: &Value, pointer: &str) -> Vec<String> {
    let name = text(&field["name"]);
    let operators = texts(&field["operators"]);
    if value.is_array() {
        return vec![bad(
            Q_BARE_ARRAY,
            format!("{pointer} is an array; use $in or $contains"),
        )];
    }
    let Some(object) = value.as_object() else {
        if !operators.iter().any(|operator| operator == "$eq") {
            return vec![bad(
                Q_OPERATOR,
                format!(
                    "{pointer}: {name} takes no bare value; its operators are {}",
                    operators.join(" ")
                ),
            )];
        }
        return if scalar_fits(field, value) {
            Vec::new()
        } else {
            vec![bad(
                Q_OPERAND,
                format!("{pointer} is not a value of {name}"),
            )]
        };
    };
    if object.is_empty() {
        return vec![bad(Q_EMPTY, format!("{pointer} is an empty condition"))];
    }
    let mut out = Vec::new();
    for (operator, operand) in object {
        let here = format!("{pointer}/{operator}");
        if !operators.contains(operator) {
            out.push(bad(
                Q_OPERATOR,
                format!(
                    "{here}: {operator} is not an operator of {name} ({})",
                    operators.join(" ")
                ),
            ));
            continue;
        }
        match operator.as_str() {
            "$exists" => {
                if !operand.is_boolean() {
                    out.push(bad(Q_OPERAND, format!("{here} is true or false")));
                }
            }
            "$in" | "$nin" => match operand.as_array() {
                Some(items) if !items.is_empty() => {
                    let distinct = items
                        .iter()
                        .enumerate()
                        .all(|(at, item)| !items[..at].iter().any(|seen| same(seen, item)));
                    if !distinct || !items.iter().all(|item| scalar_fits(field, item)) {
                        out.push(bad(
                            Q_OPERAND,
                            format!("{here} holds unique values of {name}"),
                        ));
                    }
                }
                Some(_) => out.push(bad(Q_EMPTY, format!("{here} is a non-empty array"))),
                None => out.push(bad(Q_OPERAND, format!("{here} is a non-empty array"))),
            },
            "$contains" => {
                let fits = if field["repeatable"] == true {
                    scalar_fits(field, operand)
                } else {
                    operand.as_str().is_some_and(|text| !text.is_empty())
                };
                if !fits {
                    out.push(bad(
                        Q_OPERAND,
                        format!("{here} is not a valid operand of $contains on {name}"),
                    ));
                }
            }
            "$startsWith" => {
                if operand.as_str().is_none_or(str::is_empty) {
                    out.push(bad(Q_OPERAND, format!("{here} is a non-empty string")));
                }
            }
            _ => {
                if !scalar_fits(field, operand) {
                    out.push(bad(Q_OPERAND, format!("{here} is not a value of {name}")));
                }
            }
        }
    }
    out
}

/// The pointer of the first `null` inside `value`, in document order.
fn null_at(value: &Value, pointer: &str) -> Option<String> {
    let mut stack: Vec<(&Value, String)> = vec![(value, pointer.to_string())];
    while let Some((node, at)) = stack.pop() {
        match node {
            Value::Null => return Some(at),
            Value::Array(items) => {
                stack.extend(
                    items
                        .iter()
                        .enumerate()
                        .rev()
                        .map(|(index, item)| (item, format!("{at}/{index}"))),
                );
            }
            Value::Object(object) => {
                let children: Vec<(&Value, String)> = object
                    .iter()
                    .map(|(key, child)| (child, format!("{at}/{}", escape_pointer(key))))
                    .collect();
                stack.extend(children.into_iter().rev());
            }
            _ => {}
        }
    }
    None
}

/// A `where` object against a registry (ATIP-0031 2, 3). The walk keeps its own stack and reports in document order.
fn where_problems(query: &Value, root: &Value, pointer: &str) -> Vec<String> {
    let fields = list(&query["fields"]);
    let mut out = Vec::new();
    // A node to judge (`where`, its pointer, whether it is the root) or a problem already found, kept in document order.
    enum Item<'v> {
        Node(&'v Value, String, bool),
        Problem(String),
    }
    let mut stack: Vec<Item<'_>> = vec![Item::Node(root, pointer.to_string(), true)];
    while let Some(item) = stack.pop() {
        let (filter, at, is_root) = match item {
            Item::Problem(problem) => {
                out.push(problem);
                continue;
            }
            Item::Node(filter, at, is_root) => (filter, at, is_root),
        };
        let Some(object) = filter.as_object() else {
            out.push(bad(VALUE, format!("{at} is an object")));
            continue;
        };
        if !is_root && object.is_empty() {
            out.push(bad(
                Q_EMPTY,
                format!("{at} is an empty where object below the root (ATIP-0031 3 rule 5)"),
            ));
            continue;
        }
        let mut items: Vec<Item<'_>> = Vec::new();
        for (key, value) in object {
            let here = format!("{at}/{}", escape_pointer(key));
            if key.starts_with('$') {
                if !LOGICAL_OPERATORS.contains(&key.as_str()) {
                    items.push(Item::Problem(bad(
                        Q_OPERATOR,
                        format!("{here}: {key} is none of $and, $or, $not"),
                    )));
                    continue;
                }
                if key == "$not" {
                    if value.as_object().is_some_and(Map::is_empty) {
                        items.push(Item::Problem(bad(Q_EMPTY, format!("{here} is empty"))));
                    } else {
                        items.push(Item::Node(value, here, false));
                    }
                } else {
                    match value.as_array() {
                        Some(entries) if !entries.is_empty() => {
                            for (index, entry) in entries.iter().enumerate() {
                                items.push(Item::Node(entry, format!("{here}/{index}"), false));
                            }
                        }
                        _ => items.push(Item::Problem(bad(
                            Q_EMPTY,
                            format!("{here} is a non-empty array of where objects"),
                        ))),
                    }
                }
                continue;
            }
            match fields.iter().find(|field| field["name"] == key.as_str()) {
                None => {
                    let names: Vec<String> = fields
                        .iter()
                        .map(|field| text(&field["name"]).into_owned())
                        .collect();
                    items.push(Item::Problem(bad(
                        Q_UNKNOWN_FIELD,
                        format!("{here}: {key} is no queryable field ({})", names.join(" ")),
                    )));
                }
                Some(field) => items.extend(
                    condition_problems(field, value, &here)
                        .into_iter()
                        .map(Item::Problem),
                ),
            }
        }
        stack.extend(items.into_iter().rev());
    }
    out
}

/// The selectable paths of a relation's target for `include.<relation>.fields`.
pub(crate) fn relation_selectable(catalog: &Catalog, relation: &Value) -> Vec<String> {
    if relation["fields"].is_array() {
        return texts(&relation["fields"]);
    }
    let target = relation["collection"]
        .as_str()
        .and_then(|collection| catalog.target_fields(collection));
    target.map_or_else(Default::default, |(paths, keep)| {
        paths.into_iter().chain(keep).collect()
    })
}

/// Whether `value` is an integer of at least 1 (`Number.isInteger` and the bound).
fn is_positive_integer(value: &Value) -> bool {
    value
        .as_f64()
        .is_some_and(|number| number.fract() == 0.0 && number >= 1.0)
}

/// `where`, `sort` and `include` of a request against the collection's `query` (ATIP-0031 2 to 5 and ATIP-0032 2).
pub(crate) fn query_problems(
    catalog: &Catalog,
    operation: &Value,
    document: &Value,
) -> Vec<String> {
    let Some(query) = query_of(catalog, operation) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    let fields = list(&query["fields"]);
    if let Some(filter) = document.get("where") {
        match null_at(filter, "/where") {
            Some(at) => out.push(bad(Q_NULL, format!("{at} is null"))),
            None => out.extend(where_problems(query, filter, "/where")),
        }
    }
    if let Some(sort) = document["sort"].as_array() {
        let mut sortable: Vec<String> = vec!["id".to_string()];
        sortable.extend(
            fields
                .iter()
                .filter(|field| field["sortable"] == true)
                .map(|field| text(&field["name"]).into_owned()),
        );
        let mut seen: BTreeSet<&str> = BTreeSet::new();
        for (index, entry) in sort.iter().enumerate() {
            let Some(entry) = entry.as_str() else {
                continue;
            };
            let path = entry.strip_prefix('-').unwrap_or(entry);
            if !sortable.iter().any(|name| name == path) {
                out.push(bad(
                    Q_SORT,
                    format!(
                        "/sort/{index}: {path} is not sortable ({})",
                        sortable.join(" ")
                    ),
                ));
            } else if seen.contains(path) {
                out.push(bad(
                    Q_SORT_TWICE,
                    format!("/sort/{index}: {path} appears twice"),
                ));
            }
            seen.insert(path);
        }
    }
    if let Some(include) = members(&document["include"]) {
        for (name, options) in include {
            let Some(relation) = relation_of(query, name) else {
                let names: Vec<String> = list(&query["relations"])
                    .iter()
                    .map(|relation| text(&relation["name"]).into_owned())
                    .collect();
                out.push(bad(
                    Q_RELATION,
                    format!("/include/{name}: no such relation ({})", names.join(" ")),
                ));
                continue;
            };
            let Some(option_map) = options.as_object() else {
                out.push(bad(VALUE, format!("/include/{name} is an object")));
                continue;
            };
            for key in option_map.keys() {
                if !matches!(key.as_str(), "fields" | "where" | "limit") {
                    out.push(bad(
                        Q_OPTION,
                        format!("/include/{name}/{key}: a relation takes fields, where and limit"),
                    ));
                }
            }
            let many = relation["many"] == true;
            let target = relation["collection"]
                .as_str()
                .and_then(|collection| catalog.collections.get(collection));
            let target_query = target
                .map(|collection| &collection["query"])
                .filter(|query| query.is_object());
            if let Some(filter) = option_map.get("where") {
                match (many, target_query) {
                    (true, Some(target_query)) => {
                        let at = format!("/include/{name}/where");
                        match null_at(filter, &at) {
                            Some(null) => out.push(bad(Q_NULL, format!("{null} is null"))),
                            None => out.extend(where_problems(target_query, filter, &at)),
                        }
                    }
                    _ => out.push(bad(Q_OPTION, format!("/include/{name}/where: only on a relation with many whose target has a query"))),
                }
            }
            if let Some(bound) = option_map.get("limit") {
                if !many {
                    out.push(bad(
                        Q_OPTION,
                        format!("/include/{name}/limit: only on a relation with many"),
                    ));
                } else if !is_positive_integer(bound) {
                    out.push(bad(
                        VALUE,
                        format!("/include/{name}/limit is an integer of at least 1"),
                    ));
                }
            }
            match option_map.get("fields") {
                Some(Value::Array(paths)) => {
                    let selectable = relation_selectable(catalog, relation);
                    for (index, path) in paths.iter().enumerate() {
                        match path.as_str() {
                            None => out.push(bad(VALUE, format!("/include/{name}/fields/{index} is a field path"))),
                            Some(path) if !selectable.iter().any(|held| held == path) => out.push(bad(
                                Q_INCLUDE_FIELDS,
                                format!("/include/{name}/fields/{index}: {path} is not selectable ({})", selectable.join(" ")),
                            )),
                            Some(_) => {}
                        }
                    }
                }
                Some(_) => out.push(bad(
                    VALUE,
                    format!("/include/{name}/fields is a list of field paths"),
                )),
                None => {}
            }
        }
    }
    out
}

/// `maxLimit` on `limit`, then on `include.<relation>.limit` in the order `query.relations` declares the relations (ATIP-0024 1.1 step 2 (d)).
pub(crate) fn max_limit_problems(
    catalog: &Catalog,
    operation: &Value,
    document: &Value,
) -> Vec<String> {
    let Some(query) = query_of(catalog, operation) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    let max_limit = &query["limits"]["maxLimit"];
    if let (Some(asked), Some(bound)) = (document["limit"].as_f64(), max_limit.as_f64())
        && asked > bound
    {
        out.push(bad(
            Q_MAX_LIMIT,
            format!(
                "/limit {} is over maxLimit {}",
                document["limit"], max_limit
            ),
        ));
    }
    if let Some(include) = members(&document["include"]) {
        for relation in list(&query["relations"])
            .iter()
            .filter(|relation| relation.is_object())
        {
            let name = text(&relation["name"]);
            let options = include.get(name.as_ref());
            let asked = options
                .filter(|options| options.is_object())
                .map(|options| &options["limit"]);
            if let (Some(asked), Some(bound)) =
                (asked.and_then(Value::as_f64), relation["maxLimit"].as_f64())
                && asked > bound
            {
                out.push(bad(
                    Q_MAX_LIMIT,
                    format!(
                        "/include/{name}/limit {} is over maxLimit {}",
                        options.map_or(&Value::Null, |options| &options["limit"]),
                        relation["maxLimit"]
                    ),
                ));
            }
        }
    }
    out
}

/// Why `document` is not a complete input document of `operation`: limits, identifiers, the query profile, `Input`, the
/// constraints, the layered query schemas. `missing` names the required arguments a hint leaves to the caller: they are
/// not required, and the constraints are not judged.
pub fn input_problems(
    catalog: &Catalog,
    operation: &Value,
    document: &Value,
    missing: &[String],
) -> Vec<String> {
    let arguments = catalog.full_arguments(operation);
    for class in [
        limit_problems,
        identifier_problems,
        query_problems,
        max_limit_problems,
    ] {
        let problems = class(catalog, operation, document);
        if !problems.is_empty() {
            return problems;
        }
    }
    let mut input = derive_input(&arguments, query_of(catalog, operation));
    if let Some(properties) = input["properties"].as_object_mut() {
        for name in ["where", "include"] {
            if let Some(property) = properties.get_mut(name) {
                *property = json!({"type": "object"});
            }
        }
    }
    if !missing.is_empty()
        && let Some(required) = input.get_mut("required").and_then(Value::as_array_mut)
    {
        required.retain(|name| !missing.iter().any(|left| *name == left.as_str()));
    }
    if let Some((class, at, message)) = input_issue(&input, document) {
        let first = at.split('/').nth(1).unwrap_or_default();
        let rule = match (first, class) {
            (_, Class::Unknown) => UNKNOWN,
            (_, Class::Missing) => MISSING,
            (_, Class::Value) => VALUE,
        };
        return vec![bad(
            rule,
            format!(
                "{} {message} (Input)",
                if at.is_empty() { "/" } else { &at }
            ),
        )];
    }
    if !missing.is_empty() {
        return Vec::new();
    }
    let constraints = constraint_problems(operation, &arguments, document);
    if !constraints.is_empty() {
        return constraints;
    }
    let schemas = catalog.operation_schemas(operation);
    for (name, layer) in [("where", "Where"), ("include", "Include")] {
        let Some(value) = document.get(name) else {
            continue;
        };
        if let Some(why) = named_rejection(&schemas, layer, value) {
            return vec![bad(
                Q_LAYERS,
                format!("/{name} breaks the layered schema the registry derives: {why}"),
            )];
        }
    }
    Vec::new()
}
