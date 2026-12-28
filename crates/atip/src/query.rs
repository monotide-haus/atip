//! The query profile of a request (ATIP-0031 and ATIP-0032) and the rules on `id` and `parent` (ATIP-0018 1.4), as the first four classes
//! of ATIP-0024 1.1 step 2 order them:
//!
//! - (a) [`limits`]: `query.limits` on `where` and every `include.<relation>.where` (ATIP-0031 4): `depth`, `listItems` and
//!   the `conditions` summed across them, each refused with `INPUT_TOO_LARGE`, reason `TOO_COMPLEX`;
//! - (b) [`identifiers`]: on `id` and then on `parent`, the pattern, then the dot-segment rule, then R2;
//! - (c) [`profile`]: the rules of ATIP-0031 2, 3, 5 and ATIP-0032 2 on `where`, then `sort`, then `include`;
//! - (d) [`max_limits`]: `maxLimit` on `limit`, then on each `include.<relation>.limit` in the order `query.relations`
//!   declares the relations.
//!
//! [`crate::input`] runs them before the `Input` schema (class (e)). Each function reads the collection's `query`
//! registry and the catalog as JSON ([`Catalog`]) and returns every failure of its class, in a fixed order.
//!
//! Every walk over request data keeps its own stack and records a parent link per visited member instead of a pointer
//! string, so a document nested as deep as the parser admits costs time and memory linear in its size, and a pointer is
//! spelled only for a member at fault.

use serde_json::{Map, Value};

use crate::catalog::{Catalog, SAFE_INTEGER, list, name_of, value_type_of};
use crate::domain;
use crate::error::{Error, pointer};
use crate::help::nearest;
use crate::id;
use crate::step::{is_identifier, matches_id_pattern};

/// The arguments of the query profile a request gives, each only when the operation declares it.
#[derive(Debug, Clone, Copy, Default)]
pub struct QueryArguments<'d> {
    pub r#where: Option<&'d Value>,
    pub sort: Option<&'d Value>,
    pub include: Option<&'d Value>,
    pub limit: Option<&'d Value>,
}

impl<'d> QueryArguments<'d> {
    /// The query arguments of `document` that `declared` names.
    pub fn of(
        document: &'d Map<String, Value>,
        declared: impl Fn(&str) -> bool,
    ) -> QueryArguments<'d> {
        let get = |name: &str| document.get(name).filter(|_| declared(name));
        QueryArguments {
            r#where: get("where"),
            sort: get("sort"),
            include: get("include"),
            limit: get("limit"),
        }
    }
}

/// The logical operators of a `where` object (ATIP-0031 3 rule 8).
const LOGICAL: [&str; 3] = ["$and", "$or", "$not"];

/// The options a relation in `include` takes (ATIP-0032 2 rule 8).
const RELATION_OPTIONS: [&str; 3] = ["fields", "where", "limit"];

fn invalid(reason: &'static str, message: impl Into<String>) -> Error {
    Error::core("INPUT_INVALID", message).reason(reason)
}

fn too_complex(message: impl Into<String>, field: String, bound: &Value) -> Error {
    Error::core("INPUT_TOO_LARGE", message)
        .reason("TOO_COMPLEX")
        .field(field)
        .expected([bound.to_string()])
}

/// One step from a member to its parent: a key of an object or an index of an array.
#[derive(Debug, Clone, Copy)]
enum Token<'d> {
    Key(&'d str),
    Index(usize),
}

/// The members a walk visited, each with the link to its parent: what spells a pointer once something is at fault.
#[derive(Debug)]
struct Trail<'d> {
    /// The pointer of the walk's root (`/where`, `/include/owners/where`).
    root: String,
    links: Vec<(Option<usize>, Token<'d>)>,
}

impl<'d> Trail<'d> {
    fn new(root: String) -> Trail<'d> {
        Trail {
            root,
            links: Vec::new(),
        }
    }

    /// The member `token` below `parent` (the root for `None`).
    fn push(&mut self, parent: Option<usize>, token: Token<'d>) -> Option<usize> {
        self.links.push((parent, token));
        Some(self.links.len() - 1)
    }

    /// The JSON Pointer of the member `at` (the root for `None`).
    fn pointer(&self, at: Option<usize>) -> String {
        let mut tokens: Vec<String> = Vec::new();
        let mut current = at;
        while let Some(index) = current {
            let (parent, token) = self.links[index];
            tokens.push(match token {
                Token::Key(key) => key.to_string(),
                Token::Index(index) => index.to_string(),
            });
            current = parent;
        }
        tokens.reverse();
        format!("{}{}", self.root, pointer(tokens))
    }
}

/// The relation declaration `name` of a registry.
fn relation<'q>(query: &'q Value, name: &str) -> Option<&'q Value> {
    list(&query["relations"])
        .iter()
        .find(|relation| name_of(relation) == name)
}

/// The `query` registry of a relation's target collection.
fn target_query<'c>(catalog: &'c Catalog, relation: &Value) -> Option<&'c Value> {
    catalog
        .collections
        .get(relation["collection"].as_str()?)?
        .get("query")
        .filter(|query| query.is_object())
}

/// The bound `name` of `limits` as a number, `u64::MAX` when the registry lacks it.
fn bound(limits: &Value, name: &str) -> u64 {
    limits[name].as_u64().unwrap_or(u64::MAX)
}

fn exceeds(length: usize, limit: u64) -> bool {
    u64::try_from(length).map_or(true, |length| length > limit)
}

/// Counts one `where` against `limits` (ATIP-0031 4): the depth and every `$in`, `$nin`, `$and` and `$or` list are refused
/// into `out`; the number of conditions is returned for the caller to sum.
fn where_limits(filter: &Value, limits: &Value, root: String, out: &mut Vec<Error>) -> u64 {
    let list_items = bound(limits, "listItems");
    let mut trail = Trail::new(root);
    let mut conditions: u64 = 0;
    let mut deepest: u64 = 0;
    let mut todo: Vec<(&Value, u64, Option<usize>)> = vec![(filter, 0, None)];
    while let Some((node, depth, at)) = todo.pop() {
        let Some(members) = node.as_object() else {
            continue;
        };
        deepest = deepest.max(depth);
        let mut below = Vec::new();
        for (key, value) in members {
            let here = trail.push(at, Token::Key(key));
            match (key.as_str(), value) {
                ("$and" | "$or", Value::Array(items)) => {
                    if exceeds(items.len(), list_items) {
                        out.push(too_complex(
                            format!("{key} has {} items; listItems is {list_items}", items.len()),
                            trail.pointer(here),
                            &limits["listItems"],
                        ));
                    }
                    for (index, item) in items.iter().enumerate() {
                        below.push((item, depth + 1, trail.push(here, Token::Index(index))));
                    }
                }
                ("$and" | "$or", _) => {}
                ("$not", value) => below.push((value, depth + 1, here)),
                (_, Value::Object(operators)) => {
                    for (operator, operand) in operators {
                        conditions += 1;
                        if let ("$in" | "$nin", Value::Array(items)) = (operator.as_str(), operand)
                            && exceeds(items.len(), list_items)
                        {
                            let at = trail.push(here, Token::Key(operator));
                            out.push(too_complex(
                                format!(
                                    "{operator} has {} items; listItems is {list_items}",
                                    items.len()
                                ),
                                trail.pointer(at),
                                &limits["listItems"],
                            ));
                        }
                    }
                }
                _ => conditions += 1,
            }
        }
        todo.extend(below.into_iter().rev());
    }
    if deepest > bound(limits, "depth") {
        out.insert(
            0,
            too_complex(
                format!(
                    "the filter is {deepest} logical operators deep; depth is {}",
                    limits["depth"]
                ),
                trail.pointer(None),
                &limits["depth"],
            ),
        );
    }
    conditions
}

/// Class (a): `query.limits` on `where` and on every `include.<relation>.where` (ATIP-0031 4), `INPUT_TOO_LARGE` with
/// reason `TOO_COMPLEX`: the depth and lists of each filter, in request order, and the conditions summed across them
/// against the collection's `conditions`, refused at the filter whose count passed the bound.
pub fn limits(catalog: &Catalog, query: &Value, arguments: QueryArguments<'_>) -> Vec<Error> {
    let mut out = Vec::new();
    let conditions_bound = bound(&query["limits"], "conditions");
    let mut conditions: u64 = 0;
    let mut passed = false;
    let mut count = |out: &mut Vec<Error>, added: u64, at: String| {
        conditions = conditions.saturating_add(added);
        if !passed && conditions > conditions_bound {
            passed = true;
            out.push(too_complex(
                format!(
                    "the request has {conditions} conditions; conditions is {conditions_bound}"
                ),
                at,
                &query["limits"]["conditions"],
            ));
        }
    };
    if let Some(filter) = arguments.r#where {
        let added = where_limits(filter, &query["limits"], "/where".into(), &mut out);
        count(&mut out, added, "/where".into());
    }
    if let Some(Value::Object(include)) = arguments.include {
        for (name, options) in include {
            let (Some(filter), Some(target)) = (
                options.get("where"),
                relation(query, name).and_then(|relation| target_query(catalog, relation)),
            ) else {
                continue;
            };
            let at = pointer(["include", name.as_str(), "where"]);
            let added = where_limits(filter, &target["limits"], at.clone(), &mut out);
            count(&mut out, added, at);
        }
    }
    out
}

/// Class (b): on `id` and then on `parent` (ATIP-0018 1.4, 1.3 R2), each a string, the pattern `^[A-Za-z0-9._~:@-]+$`, then
/// neither `.` nor `..`, then not the verb of an action with `on: "collection"` on its collection (for `parent`, the
/// parent collection). A value that is no string is left to the `Input` schema.
pub fn identifiers(
    catalog: &Catalog,
    operation: &str,
    id: Option<&Value>,
    parent: Option<&Value>,
) -> Vec<Error> {
    let own = id::split(operation).0;
    let parent_collection = own
        .and_then(|name| catalog.collections.get(name))
        .and_then(|collection| collection["parent"].as_str());
    let mut out = Vec::new();
    for (name, value, scope) in [("id", id, own), ("parent", parent, parent_collection)] {
        let Some(Value::String(text)) = value else {
            continue;
        };
        let refuse = |why: String| invalid("INVALID_VALUE", why).argument(name);
        if !matches_id_pattern(text) {
            out.push(refuse(format!("{name} matches ^[A-Za-z0-9._~:@-]+$")));
        } else if !is_identifier(text) {
            out.push(refuse(format!("{name} is neither . nor ..")));
        } else if let Some(scope) = scope.filter(|scope| {
            catalog
                .collection_action_verbs(scope)
                .contains(&text.as_str())
        }) {
            out.push(refuse(format!(
                "{name} is the verb of an action on {scope}"
            )));
        }
    }
    out
}

/// A JSON number that is a whole number within ±(2^53−1).
fn is_integer(value: &Value) -> bool {
    match value {
        Value::Number(number) => number.as_i64().map_or_else(
            || {
                number.as_f64().is_some_and(|float| {
                    float.fract() == 0.0 && float.abs() <= 9_007_199_254_740_991.0
                })
            },
            |integer| (-SAFE_INTEGER..=SAFE_INTEGER).contains(&integer),
        ),
        _ => false,
    }
}

/// Whether `value` is one scalar value of the queryable field `field`: its `valueType` (repetition aside), its
/// `possibleValues` and its `domain` (ATIP-0031 2 rule 3).
fn fits(field: &Value, value: &Value) -> bool {
    let typed = match value_type_of(field) {
        "boolean" => value.is_boolean(),
        "integer" => is_integer(value),
        "number" => value.is_number(),
        "enum" => value.as_str().is_some_and(|text| {
            list(&field["possibleValues"])
                .iter()
                .any(|possible| possible == text)
        }),
        _ => value.is_string(),
    };
    typed
        && field
            .get("domain")
            .is_none_or(|domain| domain::admits(domain, value).unwrap_or(false))
}

/// The key that tells two scalars apart as JSON values: `1` and `1.0` are one number.
fn scalar_key(value: &Value) -> String {
    match value {
        Value::Number(number) => number
            .as_f64()
            .map_or_else(|| number.to_string(), |float| format!("n{float}")),
        Value::String(text) => format!("s{text}"),
        other => other.to_string(),
    }
}

/// The operators a field declares.
fn operators(field: &Value) -> Vec<String> {
    list(&field["operators"])
        .iter()
        .filter_map(Value::as_str)
        .map(str::to_string)
        .collect()
}

/// The declared operators nearest to `operator`, found without the `$` every operator begins with, which `eq` lacks.
fn nearest_operators(operator: &str, declared: &[String]) -> Vec<String> {
    let bare = |name: &str| name.strip_prefix('$').unwrap_or(name).to_string();
    let known: Vec<String> = declared.iter().map(|name| bare(name)).collect();
    nearest(&bare(operator), &known)
        .into_iter()
        .map(|name| format!("${name}"))
        .collect()
}

/// One field's condition (ATIP-0031 2, 3 rules 5 and 7).
fn condition<'d>(
    field: &Value,
    value: &'d Value,
    trail: &mut Trail<'d>,
    at: Option<usize>,
    out: &mut Vec<Error>,
) {
    let name = name_of(field);
    let declared = operators(field);
    let invalid_at = |trail: &Trail<'_>, at: Option<usize>, why: String| {
        invalid("INVALID_VALUE", why).field(trail.pointer(at))
    };
    // a refused value of a field whose values are a list is answered with the list; none lists nothing
    let values = || {
        list(&field["possibleValues"])
            .iter()
            .filter_map(Value::as_str)
    };
    let members = match value {
        Value::Array(_) => {
            out.push(invalid_at(
                trail,
                at,
                format!("{name} takes a value or a condition, never a list: use $in or $contains"),
            ));
            return;
        }
        Value::Object(members) => members,
        scalar => {
            if !declared.iter().any(|operator| operator == "$eq") {
                out.push(
                    invalid(
                        "OPERATOR_NOT_ALLOWED",
                        format!("{name} takes no bare value"),
                    )
                    .field(trail.pointer(at))
                    .expected(declared),
                );
            } else if !fits(field, scalar) {
                let why = format!("the value is no value of {name}");
                out.push(invalid_at(trail, at, why).expected(values()));
            }
            return;
        }
    };
    if members.is_empty() {
        out.push(invalid_at(
            trail,
            at,
            format!("the condition on {name} is empty"),
        ));
        return;
    }
    for (operator, operand) in members {
        let here = trail.push(at, Token::Key(operator));
        if !declared.iter().any(|declared| declared == operator) {
            let suggestions = nearest_operators(operator, &declared);
            out.push(
                invalid(
                    "OPERATOR_NOT_ALLOWED",
                    format!("an operator that is none of those of {name}"),
                )
                .field(trail.pointer(here))
                .expected(declared.iter().cloned())
                .suggestions(suggestions),
            );
            continue;
        }
        let why = match operator.as_str() {
            "$exists" => (!operand.is_boolean()).then(|| "$exists takes true or false".to_string()),
            "$in" | "$nin" => match operand {
                Value::Array(items) if items.is_empty() => {
                    Some(format!("{operator} takes a non-empty list"))
                }
                Value::Array(items) => {
                    let mut seen = std::collections::BTreeSet::new();
                    (!items
                        .iter()
                        .all(|item| fits(field, item) && seen.insert(scalar_key(item))))
                    .then(|| format!("{operator} takes a list of unique values of {name}"))
                }
                _ => Some(format!("{operator} takes a non-empty list")),
            },
            "$contains" if field["repeatable"] == true => {
                (!fits(field, operand)).then(|| format!("$contains takes one value of {name}"))
            }
            "$contains" | "$startsWith" => (!operand.as_str().is_some_and(|text| !text.is_empty()))
                .then(|| format!("{operator} takes a non-empty string")),
            _ => (!fits(field, operand)).then(|| format!("{operator} takes one value of {name}")),
        };
        if let Some(why) = why {
            // the operand of `$exists`, `$startsWith` and a substring `$contains` is no value of the field
            let takes_values = match operator.as_str() {
                "$exists" | "$startsWith" => false,
                "$contains" => field["repeatable"] == true,
                _ => true,
            };
            let error = invalid_at(trail, here, why);
            out.push(if takes_values {
                error.expected(values())
            } else {
                error
            });
        }
    }
}

/// The first `null` inside `value`, in document order, as its pointer.
fn first_null(value: &Value, root: &str) -> Option<String> {
    let mut trail = Trail::new(root.to_string());
    let mut todo: Vec<(&Value, Option<usize>)> = vec![(value, None)];
    while let Some((node, at)) = todo.pop() {
        match node {
            Value::Null => return Some(trail.pointer(at)),
            Value::Array(items) => {
                let below: Vec<_> = items
                    .iter()
                    .enumerate()
                    .map(|(index, item)| (item, trail.push(at, Token::Index(index))))
                    .collect();
                todo.extend(below.into_iter().rev());
            }
            Value::Object(members) => {
                let below: Vec<_> = members
                    .iter()
                    .map(|(key, item)| (item, trail.push(at, Token::Key(key))))
                    .collect();
                todo.extend(below.into_iter().rev());
            }
            _ => {}
        }
    }
    None
}

/// One filter against a registry (ATIP-0031 2, 3): the first `null` alone when it holds one, else every unknown field,
/// operator not allowed, empty object or list and operand that is no value of its field.
fn filter_errors(query: &Value, filter: &Value, root: &str, out: &mut Vec<Error>) {
    if let Some(at) = first_null(filter, root) {
        out.push(
            invalid(
                "INVALID_VALUE",
                "a filter holds no null; test absence with $exists",
            )
            .field(at),
        );
        return;
    }
    let fields = list(&query["fields"]);
    let names: Vec<String> = fields
        .iter()
        .map(|field| name_of(field).to_string())
        .collect();
    let mut trail = Trail::new(root.to_string());
    let mut todo: Vec<(&Value, Option<usize>, bool)> = vec![(filter, None, true)];
    while let Some((node, at, top)) = todo.pop() {
        let Some(members) = node.as_object() else {
            out.push(
                invalid("INVALID_VALUE", "a filter is a JSON object").field(trail.pointer(at)),
            );
            continue;
        };
        if !top && members.is_empty() {
            out.push(
                invalid("INVALID_VALUE", "a filter below the root is never empty")
                    .field(trail.pointer(at)),
            );
            continue;
        }
        let mut below = Vec::new();
        for (key, value) in members {
            let here = trail.push(at, Token::Key(key));
            if key.starts_with('$') {
                match (key.as_str(), value) {
                    ("$not", value) => below.push((value, here, false)),
                    ("$and" | "$or", Value::Array(items)) if !items.is_empty() => {
                        for (index, item) in items.iter().enumerate() {
                            below.push((item, trail.push(here, Token::Index(index)), false));
                        }
                    }
                    ("$and" | "$or", _) => out.push(
                        invalid(
                            "INVALID_VALUE",
                            format!("{key} takes a non-empty list of filters"),
                        )
                        .field(trail.pointer(here)),
                    ),
                    _ => out.push(
                        invalid("OPERATOR_NOT_ALLOWED", "a $ key is none of $and, $or, $not")
                            .field(trail.pointer(here))
                            .expected(LOGICAL)
                            .suggestions(nearest_operators(key, &LOGICAL.map(String::from))),
                    ),
                }
                continue;
            }
            match fields.iter().find(|field| name_of(field) == key) {
                Some(field) => condition(field, value, &mut trail, here, out),
                None => {
                    let suggestions = nearest(key, &names);
                    out.push(
                        invalid("UNKNOWN_FIELD", "a key is no queryable field")
                            .field(trail.pointer(here))
                            .expected(names.iter().cloned())
                            .suggestions(suggestions),
                    );
                }
            }
        }
        todo.extend(below.into_iter().rev());
    }
}

/// Class (c): the rules of the query profile on `where`, then `sort`, then `include` (ATIP-0031 2, 3, 5, ATIP-0032 2), everything
/// about a relation's options but the upper bound of its `limit`. A value of the wrong JSON type at the top (`sort` that
/// is no list, `include` that is no object) is left to the `Input` schema.
pub fn profile(catalog: &Catalog, query: &Value, arguments: QueryArguments<'_>) -> Vec<Error> {
    let mut out = Vec::new();
    if let Some(filter) = arguments.r#where {
        filter_errors(query, filter, "/where", &mut out);
    }
    if let Some(Value::Array(entries)) = arguments.sort {
        let mut sortable = vec!["id".to_string()];
        sortable.extend(
            list(&query["fields"])
                .iter()
                .filter(|field| field["sortable"] == true)
                .map(|field| name_of(field).to_string()),
        );
        let mut seen = std::collections::BTreeSet::new();
        for (index, entry) in entries.iter().enumerate() {
            let Some(entry) = entry.as_str() else {
                continue;
            };
            let path = entry.strip_prefix('-').unwrap_or(entry);
            let at = pointer(["sort".to_string(), index.to_string()]);
            if !sortable.iter().any(|name| name == path) {
                let suggestions = nearest(path, &sortable);
                out.push(
                    invalid("SORT_NOT_ALLOWED", "a path of sort is not sortable")
                        .field(at)
                        .expected(sortable.iter().cloned())
                        .suggestions(suggestions),
                );
            } else if !seen.insert(path) {
                out.push(invalid("INVALID_VALUE", "a path appears twice in sort").field(at));
            }
        }
    }
    if let Some(Value::Object(include)) = arguments.include {
        let relations: Vec<String> = list(&query["relations"])
            .iter()
            .map(|relation| name_of(relation).to_string())
            .collect();
        for (name, options) in include {
            include_errors(catalog, query, &relations, name, options, &mut out);
        }
    }
    out
}

/// The rules on one entry of `include` (ATIP-0032 2 rules 2, 7 and 8).
fn include_errors(
    catalog: &Catalog,
    query: &Value,
    relations: &[String],
    name: &str,
    options: &Value,
    out: &mut Vec<Error>,
) {
    let at = |rest: &[&str]| {
        let mut tokens = vec!["include", name];
        tokens.extend_from_slice(rest);
        pointer(tokens)
    };
    let Some(declared) = relation(query, name) else {
        let suggestions = nearest(name, relations);
        out.push(
            invalid(
                "RELATION_NOT_ALLOWED",
                "a key of include is no relation of the collection",
            )
            .field(at(&[]))
            .expected(relations.iter().cloned())
            .suggestions(suggestions),
        );
        return;
    };
    let Some(members) = options.as_object() else {
        out.push(invalid("INVALID_VALUE", "a relation's options are a JSON object").field(at(&[])));
        return;
    };
    for key in members.keys() {
        if !RELATION_OPTIONS.contains(&key.as_str()) {
            out.push(
                invalid("INVALID_VALUE", "a key is no option of a relation")
                    .field(at(&[key]))
                    .expected(RELATION_OPTIONS),
            );
        }
    }
    let many = declared["many"] == true;
    let target = target_query(catalog, declared);
    if let Some(filter) = members.get("where") {
        match target.filter(|_| many) {
            Some(target) => filter_errors(target, filter, &at(&["where"]), out),
            None => out.push(
                invalid(
                    "INVALID_VALUE",
                    format!(
                        "{name} takes where only when it relates many items of a queried collection"
                    ),
                )
                .field(at(&["where"]))
                .expected(["fields"]),
            ),
        }
    }
    if let Some(limit) = members.get("limit") {
        if !many {
            out.push(
                invalid(
                    "INVALID_VALUE",
                    format!("{name} takes limit only when it relates many items"),
                )
                .field(at(&["limit"]))
                .expected(["fields"]),
            );
        } else if !is_integer(limit) || limit.as_f64().is_some_and(|limit| limit < 1.0) {
            out.push(
                invalid("INVALID_VALUE", "limit is an integer of at least 1").field(at(&["limit"])),
            );
        }
    }
    match members.get("fields") {
        None => {}
        Some(Value::Array(paths)) => {
            let selectable = selectable(catalog, declared);
            for (index, path) in paths.iter().enumerate() {
                let field = at(&["fields", &index.to_string()]);
                match path.as_str() {
                    None => {
                        out.push(invalid("INVALID_VALUE", "a field path is a string").field(field));
                    }
                    Some(path) if !selectable.iter().any(|selectable| selectable == path) => {
                        let suggestions = nearest(path, &selectable);
                        out.push(
                            invalid(
                                "INVALID_VALUE",
                                format!("a path is not selectable on {name}"),
                            )
                            .field(field)
                            .expected(selectable.iter().cloned())
                            .suggestions(suggestions),
                        );
                    }
                    Some(_) => {}
                }
            }
        }
        Some(_) => out.push(
            invalid("INVALID_VALUE", "fields is a list of field paths").field(at(&["fields"])),
        ),
    }
}

/// The paths `include.<relation>.fields` may name (ATIP-0032 2 rule 2): the relation's declared `fields`, else the target
/// collection's selectable and kept paths.
pub fn selectable(catalog: &Catalog, relation: &Value) -> Vec<String> {
    if let Some(fields) = relation["fields"].as_array() {
        return fields
            .iter()
            .filter_map(Value::as_str)
            .map(str::to_string)
            .collect();
    }
    relation["collection"]
        .as_str()
        .and_then(|collection| catalog.target_fields(collection))
        .map_or_else(Default::default, |(mut paths, keep)| {
            paths.extend(keep);
            paths
        })
}

/// Class (d): `maxLimit` on `limit` (`query.limits.maxLimit`), then on `include.<relation>.limit` (the relation's
/// `maxLimit`) in the order `query.relations` declares the relations; `INPUT_INVALID`, reason `INVALID_VALUE`, `expected`
/// the bound.
pub fn max_limits(query: &Value, arguments: QueryArguments<'_>) -> Vec<Error> {
    let over =
        |value: Option<&Value>, max: &Value| match (value.and_then(Value::as_f64), max.as_f64()) {
            (Some(value), Some(max)) => value > max,
            _ => false,
        };
    let refuse = |field: String, max: &Value| {
        invalid("INVALID_VALUE", format!("limit is at most {max}"))
            .field(field)
            .expected([max.to_string()])
    };
    let mut out = Vec::new();
    let max = &query["limits"]["maxLimit"];
    if arguments.limit.is_some_and(|limit| over(Some(limit), max)) {
        out.push(refuse("/limit".into(), max));
    }
    if let Some(Value::Object(include)) = arguments.include {
        for declared in list(&query["relations"]) {
            let name = name_of(declared);
            let limit = include.get(name).and_then(|options| options.get("limit"));
            if limit.is_some_and(|limit| over(Some(limit), &declared["maxLimit"])) {
                out.push(refuse(
                    pointer(["include", name, "limit"]),
                    &declared["maxLimit"],
                ));
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    /// `members` with a registry of two fields and a relation `owners` to `users`, which is queried too.
    fn catalog() -> Catalog {
        let mut catalog = Catalog::new("acme", "1.0.0");
        catalog.insert(json!({"kind": "collection", "collection": "members", "summary": "m",
            "operations": [{"operation": "members.list", "summary": "s", "effect": "read"},
                {"operation": "members.select", "summary": "s", "effect": "read", "on": "collection"}],
            "query": {"fields": [
                    {"name": "role", "valueType": "enum", "possibleValues": ["lead", "member"], "operators": ["$eq", "$in"], "sortable": true, "help": "h"},
                    {"name": "joinedAt", "domain": {"format": "date"}, "operators": ["$gte", "$lt", "$exists"], "sortable": true, "help": "h"},
                    {"name": "tags", "repeatable": true, "operators": ["$contains"], "help": "h"}],
                "relations": [{"name": "owners", "collection": "users", "many": true, "maxLimit": 5},
                    {"name": "team", "collection": "teams"}],
                "limits": {"depth": 2, "conditions": 3, "listItems": 3, "maxLimit": 100}}}));
        catalog.insert(
            json!({"kind": "collection", "collection": "users", "summary": "u", "operations": [],
            "query": {"fields": [{"name": "name", "operators": ["$eq"], "help": "h"}],
                "limits": {"depth": 0, "conditions": 1, "listItems": 2, "maxLimit": 10}}}),
        );
        catalog.insert(json!({"kind": "collection", "collection": "pages", "summary": "p",
            "operations": [{"operation": "pages.recent", "summary": "s", "effect": "read", "on": "collection"}]}));
        catalog.insert(json!({"kind": "collection", "collection": "comments", "summary": "c", "parent": "pages",
            "operations": []}));
        catalog
    }

    fn query(catalog: &Catalog) -> &Value {
        catalog.query_of("members.list").expect("a registry")
    }

    fn with<'d>(document: &'d Map<String, Value>) -> QueryArguments<'d> {
        QueryArguments::of(document, |_| true)
    }

    fn summary(errors: &[Error]) -> Vec<(&str, Option<&str>, Option<&str>)> {
        errors
            .iter()
            .map(|error| (error.code(), error.reason_name(), error.field_pointer()))
            .collect()
    }

    fn object(value: Value) -> Map<String, Value> {
        match value {
            Value::Object(members) => members,
            _ => Map::new(),
        }
    }

    #[test]
    fn the_limits_count_depth_lists_and_conditions_summed_across_include() {
        let catalog = catalog();
        let document = object(
            json!({"where": {"$or": [{"$not": {"$and": [{"role": "lead"}]}}],
            "role": {"$in": ["lead", "member", "lead", "x"]}}}),
        );
        let errors = limits(&catalog, query(&catalog), with(&document));
        assert_eq!(
            summary(&errors),
            [
                ("INPUT_TOO_LARGE", Some("TOO_COMPLEX"), Some("/where")),
                (
                    "INPUT_TOO_LARGE",
                    Some("TOO_COMPLEX"),
                    Some("/where/role/$in")
                ),
            ]
        );
        assert_eq!(errors[0].expected_values(), ["2"]);
        let document = object(
            json!({"where": {"role": "lead", "joinedAt": {"$gte": "2020-01-01", "$lt": "2021-01-01"}},
            "include": {"owners": {"where": {"name": "a"}}, "team": {}}}),
        );
        let errors = limits(&catalog, query(&catalog), with(&document));
        assert_eq!(
            summary(&errors),
            [(
                "INPUT_TOO_LARGE",
                Some("TOO_COMPLEX"),
                Some("/include/owners/where")
            )]
        );
        assert_eq!(errors[0].expected_values(), ["3"]);
    }

    #[test]
    fn a_filter_nested_as_deep_as_the_parser_admits_is_counted_without_recursion() {
        let catalog = catalog();
        let mut filter = json!({"role": "lead"});
        // moved into each new object, never serialized: `json!` of a value clones it recursively
        for _ in 0..100_000 {
            let mut not = Map::new();
            not.insert("$not".to_string(), filter);
            filter = Value::Object(not);
        }
        let mut document = Map::new();
        document.insert("where".to_string(), filter);
        let errors = limits(&catalog, query(&catalog), with(&document));
        assert_eq!(
            summary(&errors),
            [("INPUT_TOO_LARGE", Some("TOO_COMPLEX"), Some("/where"))]
        );
        let errors = profile(&catalog, query(&catalog), with(&document));
        assert!(errors.is_empty());
        // dropping the value recurses inside serde_json; leak it so the test measures the walks alone
        std::mem::forget(document);
    }

    #[test]
    fn identifiers_are_checked_pattern_then_dot_segment_then_r2() {
        let catalog = catalog();
        let check = |operation: &str, id: Value, parent: Value| {
            identifiers(&catalog, operation, Some(&id), Some(&parent))
                .iter()
                .map(|error| error.field_pointer().unwrap_or_default().to_string())
                .collect::<Vec<_>>()
        };
        assert_eq!(check("members.get", json!("a/b"), json!(7)), ["/id"]);
        assert_eq!(check("members.get", json!(".."), json!(7)), ["/id"]);
        assert_eq!(check("members.get", json!("select"), json!(7)), ["/id"]);
        assert!(check("members.get", json!("recent"), json!(7)).is_empty());
        assert_eq!(
            check("comments.list", json!("7"), json!("recent")),
            ["/parent"]
        );
        assert_eq!(
            check("comments.list", json!("."), json!(".")),
            ["/id", "/parent"]
        );
    }

    #[test]
    fn the_profile_refuses_where_then_sort_then_include() {
        let catalog = catalog();
        let document = object(json!({
            "where": {"rol": "lead", "role": {"$lt": "lead"}, "$xor": [], "tags": ["a"], "joinedAt": {"$gte": 5},
                "$and": [{}]},
            "sort": ["-role", "name", "role"],
            "include": {"owners": {"limit": 0, "fields": ["nope"], "deep": true}, "team": {"limit": 2}, "boss": {}}}));
        let errors = profile(&catalog, query(&catalog), with(&document));
        let fields: Vec<_> = errors
            .iter()
            .map(|error| (error.reason_name(), error.field_pointer()))
            .collect();
        // the members of a JSON object are visited in key order; a nested filter after its siblings
        assert_eq!(
            fields,
            [
                (Some("OPERATOR_NOT_ALLOWED"), Some("/where/$xor")),
                (Some("INVALID_VALUE"), Some("/where/joinedAt/$gte")),
                (Some("UNKNOWN_FIELD"), Some("/where/rol")),
                (Some("OPERATOR_NOT_ALLOWED"), Some("/where/role/$lt")),
                (Some("INVALID_VALUE"), Some("/where/tags")),
                (Some("INVALID_VALUE"), Some("/where/$and/0")),
                (Some("SORT_NOT_ALLOWED"), Some("/sort/1")),
                (Some("INVALID_VALUE"), Some("/sort/2")),
                (Some("RELATION_NOT_ALLOWED"), Some("/include/boss")),
                (Some("INVALID_VALUE"), Some("/include/owners/deep")),
                (Some("INVALID_VALUE"), Some("/include/owners/limit")),
                (Some("INVALID_VALUE"), Some("/include/owners/fields/0")),
                (Some("INVALID_VALUE"), Some("/include/team/limit")),
            ]
        );
        assert_eq!(errors[0].suggested(), ["$or", "$not"]);
        assert_eq!(errors[2].suggested(), ["role"]);
        // `$lt` shares the `$` of every operator with those of `role`, and no more
        assert!(errors[3].suggested().is_empty());
        assert_eq!(errors[12].expected_values(), ["fields"]);
    }

    #[test]
    fn a_value_a_field_with_a_list_of_values_does_not_take_is_answered_with_the_list() {
        let catalog = catalog();
        let expected = |filter: Value| {
            let document = object(json!({ "where": filter }));
            profile(&catalog, query(&catalog), with(&document))[0]
                .expected_values()
                .to_vec()
        };
        assert_eq!(expected(json!({"role": "boss"})), ["lead", "member"]);
        assert_eq!(
            expected(json!({"role": {"$in": ["lead", "boss"]}})),
            ["lead", "member"]
        );
        assert!(expected(json!({"joinedAt": {"$exists": "yes"}})).is_empty());
        assert!(expected(json!({"joinedAt": {"$gte": 5}})).is_empty());
    }

    #[test]
    fn a_null_in_a_filter_is_the_one_error_of_that_filter() {
        let catalog = catalog();
        let document = object(json!({"where": {"nope": 1, "role": {"$in": ["lead", null]}}}));
        let errors = profile(&catalog, query(&catalog), with(&document));
        assert_eq!(
            summary(&errors),
            [(
                "INPUT_INVALID",
                Some("INVALID_VALUE"),
                Some("/where/role/$in/1")
            )]
        );
    }

    #[test]
    fn max_limit_is_checked_on_limit_then_on_each_relation_in_declared_order() {
        let catalog = catalog();
        let document = object(json!({"limit": 101, "include": {"owners": {"limit": 6}}}));
        let errors = max_limits(query(&catalog), with(&document));
        assert_eq!(
            summary(&errors),
            [
                ("INPUT_INVALID", Some("INVALID_VALUE"), Some("/limit")),
                (
                    "INPUT_INVALID",
                    Some("INVALID_VALUE"),
                    Some("/include/owners/limit")
                ),
            ]
        );
        assert_eq!(errors[1].expected_values(), ["5"]);
    }

    #[test]
    fn a_long_unknown_name_costs_no_quadratic_suggestion_work() {
        let catalog = catalog();
        let long = "r".repeat(1 << 20);
        let mut filter = Map::new();
        filter.insert(long.clone(), json!(1));
        let document = object(json!({ "where": filter, "sort": [long] }));
        let started = std::time::Instant::now();
        let errors = profile(&catalog, query(&catalog), with(&document));
        assert_eq!(errors.len(), 2);
        assert!(started.elapsed() < std::time::Duration::from_secs(2));
    }
}
