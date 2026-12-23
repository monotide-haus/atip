//! Field selection (ATIP-0030, ATIP-0029 1): the path grammar, the projection of a record, the selection the `fields` control
//! argument makes against a declaration (`outputs[].fields`, ATIP-0022 5.3), and the rules a declaration must keep (ATIP-0030 7 rule 10,
//! ATIP-0029 2 rule 14).
//!
//! One parser reads a path: [`catalog::path_segments`] (ATIP-0029 1), which a [`FieldPath`] wraps for a `fields` item and
//! a declared path alike, and one writer ([`FieldPath`]'s `Display`) spells it, so a path in `meta.fields` compares as
//! text: a member whose name is an identifier is written with a dot, never in brackets; any other name is a bracketed
//! JSON-style key (`attributes["http.status-code"]`). [`split_list`] splits a CLI `--fields` value at the commas outside
//! a bracketed key; the `fields` control argument itself is an array of paths (ATIP-0019 4.1).
//!
//! [`Declared::select`] reads the argument against a declaration: an item that is not a selectable path is refused with
//! `INPUT_INVALID` (reason `INVALID_VALUE`), `field` `/fields/<index>` and `expected` the selectable paths (ATIP-0030 4 rule
//! 6). A [`Plan`] holds the two scopes of projection (ATIP-0030 4 rule 1, ATIP-0032 2 rule 3): the top level, projected when
//! the request gives `fields` or the output declares `fields.default`, and each relation `include` names with an
//! effective selection; it orders `meta.fields` by ATIP-0030 4 rule 5 ([`declaration_order`]) and projects each record
//! ([`project`]: the kept paths and what covers or leads to them, rules 2–4). [`declaration_problems`] holds a
//! declaration and the schemas it points at to the contract: every cut node is projectable (ATIP-0030 5), every path names a
//! member of the record schema and goes through arrays only with `[]`, and a member is written in brackets exactly when
//! its name is not an identifier. A tool's tests run it for each output that declares `fields`.
//!
//! A schema is looked up by `#/schemas/<Name>` in the `schemas` of the operation's `schemas` answer (ATIP-0022 6.1). The
//! walk through `$ref` and a null-admitting union is [`catalog::cut_node`], and the derived surfaces' relaxation of a
//! projected schema is [`catalog::relaxed_schemas`]: a tool checks a projected answer against that.

use std::collections::BTreeSet;
use std::fmt;

use serde_json::{Map, Value};

use crate::catalog::{self, Catalog, PathSegment, name_of_ref, path_segments};
use crate::doc::Fields;
use crate::error::{Error, pointer, pointer_tokens};
use crate::help::nearest;

/// Whether `name` is an identifier (`[A-Za-z_][A-Za-z0-9_]*`), which a path writes with a dot and never in brackets.
pub fn is_identifier(name: &str) -> bool {
    let mut chars = name.chars();
    chars
        .next()
        .is_some_and(|first| first.is_ascii_alphabetic() || first == '_')
        && chars.all(|c| c.is_ascii_alphanumeric() || c == '_')
}

/// Why a string is not a field path.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PathError {
    pub path: String,
    pub why: String,
}

impl fmt::Display for PathError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "`{}` is not a field path: {}", self.path, self.why)
    }
}

impl std::error::Error for PathError {}

/// A field path in its one spelling: the members to go through, from the record down.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FieldPath(Vec<PathSegment>);

/// The spelling of `segments`: an identifier after a dot, any other name as a bracketed JSON-style key, `[]` after an
/// array.
fn render(segments: &[PathSegment]) -> String {
    let mut out = String::new();
    for (at, segment) in segments.iter().enumerate() {
        if is_identifier(&segment.key) {
            if at > 0 {
                out.push('.');
            }
            out.push_str(&segment.key);
        } else {
            out.push_str("[\"");
            for c in segment.key.chars() {
                if c == '"' || c == '\\' {
                    out.push('\\');
                }
                out.push(c);
            }
            out.push_str("\"]");
        }
        if segment.array {
            out.push_str("[]");
        }
    }
    out
}

impl FieldPath {
    /// The segments, from the record down.
    pub fn segments(&self) -> &[PathSegment] {
        &self.0
    }

    /// The member names only: `owners[].email` is `owners`, `email`.
    pub fn names(&self) -> Vec<&str> {
        self.0.iter().map(|segment| segment.key.as_str()).collect()
    }

    /// Whether `other` goes through the same members as `self` and then possibly further (`self` equals or is an
    /// ancestor of `other`).
    pub fn covers(&self, other: &FieldPath) -> bool {
        self.0.len() <= other.0.len() && self.0.iter().zip(&other.0).all(|(a, b)| a.key == b.key)
    }

    /// Parses a path in its one spelling (ATIP-0029 1, `schema/envelope.schema.json#/$defs/fieldPath`).
    ///
    /// # Errors
    /// When the text is not a path, or spells a member some other way than the one spelling: an identifier in brackets,
    /// or a name that is not an identifier written after a dot.
    pub fn parse(text: &str) -> Result<FieldPath, PathError> {
        let fail = |why: String| PathError {
            path: text.to_string(),
            why,
        };
        let segments = path_segments(text)
            .filter(|segments| !segments.is_empty())
            .ok_or_else(|| {
                fail("a path is `name`, `name.name`, `name[]`, or a bracketed key `[\"a.b\"]` (ATIP-0029 1)".to_string())
            })?;
        for segment in &segments {
            if segment.bracket == is_identifier(&segment.key) {
                return Err(fail(if segment.bracket {
                    format!(
                        "`{}` is an identifier: write it without brackets",
                        segment.key
                    )
                } else {
                    format!(
                        "`{}` is not an identifier: write it as a bracketed key",
                        segment.key
                    )
                }));
            }
        }
        Ok(FieldPath(segments))
    }
}

impl fmt::Display for FieldPath {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&render(&self.0))
    }
}

/// Splits a CLI `--fields` value at the commas outside a bracketed key (ATIP-0029 1). Nothing is trimmed and an empty item
/// stays (`a,` has two), so a caller refuses what is not a path.
pub fn split_list(value: &str) -> Vec<String> {
    let chars: Vec<char> = value.chars().collect();
    let mut items = Vec::new();
    let mut current = String::new();
    let mut i = 0;
    while i < chars.len() {
        match chars[i] {
            ',' => {
                items.push(std::mem::take(&mut current));
                i += 1;
            }
            '[' if chars.get(i + 1) == Some(&'"') => {
                // A quoted key: up to its closing quote, where `\"` and `\\` do not close it. An unclosed one runs to the end.
                current.push_str("[\"");
                i += 2;
                while i < chars.len() && chars[i] != '"' {
                    if chars[i] == '\\' && i + 1 < chars.len() {
                        current.push(chars[i]);
                        i += 1;
                    }
                    current.push(chars[i]);
                    i += 1;
                }
            }
            other => {
                current.push(other);
                i += 1;
            }
        }
    }
    items.push(current);
    items
}

// -------------------------------------------------------------------------------------------------- projection

/// Projects one record to the kept paths (ATIP-0030 4 rules 2–4): a member a kept path covers stays whole, a member that
/// leads to a kept path keeps only what leads on, an array on the way keeps every element, and a `null` stays `null`. A
/// kept member the record does not have is not made. The walk keeps its own stack, so a record of any depth (arrays in
/// arrays keep one prefix) cannot overflow the thread's.
pub fn project(record: &Value, kept: &[FieldPath]) -> Value {
    let kept: Vec<Vec<&str>> = kept.iter().map(FieldPath::names).collect();
    let on = |path: &[&str], prefix: &[&str]| path.iter().zip(prefix).all(|(a, b)| a == b);
    let covered = |prefix: &[&str]| {
        kept.iter()
            .any(|path| path.len() <= prefix.len() && on(path, prefix))
    };
    let leads = |prefix: &[&str]| {
        kept.iter()
            .any(|path| path.len() > prefix.len() && on(path, prefix))
    };
    let mut prefix: Vec<&str> = Vec::new();
    let mut stack: Vec<Frame<'_>> = Vec::new();
    let mut root = Value::Null;
    let mut finished = enter(record, &mut stack);
    loop {
        if let Some(value) = finished.take() {
            match stack.last_mut() {
                None => root = value,
                Some(Frame::Array(_, out)) => out.push(value),
                Some(Frame::Object(_, out, member)) => {
                    if let Some(name) = member.take() {
                        out.insert(name.clone(), value);
                    }
                    prefix.pop();
                }
            }
        }
        let Some(top) = stack.last_mut() else {
            return root;
        };
        let mut next = None;
        match top {
            Frame::Array(items, out) => match items.next() {
                Some(item) => next = Some(item),
                None => finished = Some(Value::Array(std::mem::take(out))),
            },
            Frame::Object(members, out, member) => loop {
                let Some((name, value)) = members.next() else {
                    finished = Some(Value::Object(std::mem::take(out)));
                    break;
                };
                prefix.push(name);
                if covered(&prefix) {
                    out.insert(name.clone(), value.clone());
                } else if leads(&prefix) {
                    *member = Some(name);
                    next = Some(value);
                    break;
                }
                prefix.pop();
            },
        }
        if finished.is_some() {
            stack.pop();
        }
        if let Some(value) = next {
            finished = enter(value, &mut stack);
        }
    }
}

/// A container [`project`] is inside: what is left of it, what it has kept so far, and for an object the member being
/// projected.
enum Frame<'a> {
    Array(std::slice::Iter<'a, Value>, Vec<Value>),
    Object(
        serde_json::map::Iter<'a>,
        Map<String, Value>,
        Option<&'a String>,
    ),
}

/// Opens `value` on `stack`; a scalar is projected at once (itself).
fn enter<'a>(value: &'a Value, stack: &mut Vec<Frame<'a>>) -> Option<Value> {
    match value {
        Value::Array(items) => {
            stack.push(Frame::Array(items.iter(), Vec::with_capacity(items.len())));
            None
        }
        Value::Object(members) => {
            stack.push(Frame::Object(members.iter(), Map::new(), None));
            None
        }
        other => Some(other.clone()),
    }
}

/// One relation `include` names, as its scope of projection runs (ATIP-0032 2 rule 3, ATIP-0030 4 rule 1).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Included {
    /// The member of the item that holds the related item(s).
    pub name: String,
    /// The member is an array of related items.
    pub many: bool,
    /// The kept paths below one related item, ordered by ATIP-0030 4 rule 5 against the target collection's `keep` and
    /// `paths`; `None` when the relation has no effective selection and each related item is kept whole.
    pub kept: Option<Vec<FieldPath>>,
}

impl Included {
    /// The relation's path in the record: `owners` (the member itself).
    fn member(&self) -> PathSegment {
        PathSegment {
            key: self.name.clone(),
            array: false,
            bracket: !is_identifier(&self.name),
        }
    }

    /// The kept paths under the relation's path: `owners[].id` for a relation with `many`, `owner.id` without.
    fn prefixed(&self) -> Option<Vec<FieldPath>> {
        let kept = self.kept.as_ref()?;
        let mut member = self.member();
        member.array = self.many;
        Some(
            kept.iter()
                .map(|path| {
                    let mut segments = vec![member.clone()];
                    segments.extend(path.0.iter().cloned());
                    FieldPath(segments)
                })
                .collect(),
        )
    }
}

/// The projection a request asks of one output (ATIP-0030 4 rule 1, ATIP-0032 2 rules 1 and 3): the top-level scope when the
/// request gives `fields` or the output declares `fields.default`, one scope per relation `include` names that has an
/// effective selection, and the relations `include` does not name, whose members are absent.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Plan {
    /// RFC 6901 pointer of the record or the array of records in `data` (`""` when `data` is the record).
    pub records: String,
    /// The top-level kept paths, the included relations' kept paths among them; `None` when the top level is not
    /// projected.
    pub top: Option<Vec<FieldPath>>,
    /// The relations `include` names, in `query.relations` order.
    pub included: Vec<Included>,
    /// The relations of the collection `include` does not name.
    pub excluded: Vec<String>,
}

impl Plan {
    /// Plans the projection of an output whose records sit at `records` (the declaration's `records` when there is
    /// one): `declared` its `fields` declaration, `selection` what [`Declared::select`] made of the request, `include`
    /// the request's `include`, `catalog` and `operation` where the relations and their targets' `keep` and `paths` are
    /// read. The request is valid: `include` names declared relations with selectable paths.
    pub fn new(
        catalog: &Catalog,
        operation: &str,
        records: &str,
        declared: Option<&Declared>,
        selection: Option<&Selection>,
        include: Option<&Value>,
    ) -> Plan {
        let include = include.and_then(Value::as_object);
        let relations = catalog
            .query_of(operation)
            .map_or_else(Default::default, |query| {
                catalog::list(&query["relations"]).to_vec()
            });
        let parse = |texts: &[Value]| -> Vec<FieldPath> {
            texts
                .iter()
                .filter_map(Value::as_str)
                .filter_map(|text| FieldPath::parse(text).ok())
                .collect()
        };
        let (mut included, mut excluded) = (Vec::new(), Vec::new());
        for relation in &relations {
            let name = catalog::name_of(relation).to_string();
            let Some(options) = include.and_then(|include| include.get(&name)) else {
                excluded.push(name);
                continue;
            };
            let effective = options
                .get("fields")
                .and_then(Value::as_array)
                .or_else(|| relation["fields"].as_array())
                .map(|texts| parse(texts));
            let (keep, paths) = relation["collection"]
                .as_str()
                .and_then(|collection| catalog.target_fields(collection))
                .map_or_else(Default::default, |(paths, keep)| {
                    let parse = |texts: Vec<String>| -> Vec<FieldPath> {
                        texts
                            .iter()
                            .filter_map(|text| FieldPath::parse(text).ok())
                            .collect()
                    };
                    (parse(keep), parse(paths))
                });
            let kept = effective.map(|selected| {
                let mut all = keep.clone();
                all.extend(selected);
                declaration_order(all, &keep, &paths)
            });
            included.push(Included {
                name,
                many: relation["many"] == true,
                kept,
            });
        }
        let top = declared.zip(selection).map(|(declared, selection)| {
            let mut all = declared.keep.clone();
            all.extend(selection.selected.iter().cloned());
            let mut kept = declaration_order(all, &declared.keep, &declared.paths);
            kept.retain(|path| {
                !excluded
                    .iter()
                    .any(|name| path.0.first().is_some_and(|first| first.key == *name))
            });
            for relation in &included {
                let paths = relation
                    .prefixed()
                    .unwrap_or_else(|| vec![FieldPath(vec![relation.member()])]);
                for path in paths {
                    if !kept.contains(&path) {
                        kept.push(path);
                    }
                }
            }
            kept
        });
        Plan {
            records: declared
                .map_or_else(|| records.to_string(), |declared| declared.records.clone()),
            top,
            included,
            excluded,
        }
    }

    /// `meta.fields` (ATIP-0030 4 rule 5): the top-level kept paths when the top level is projected, else the kept paths
    /// of the projected relations in `query.relations` order (ATIP-0032 2 rule 6); `None` when no projection runs.
    pub fn meta_fields(&self) -> Option<Vec<String>> {
        if let Some(top) = &self.top {
            return Some(top.iter().map(ToString::to_string).collect());
        }
        let relations: Vec<String> = self
            .included
            .iter()
            .filter_map(Included::prefixed)
            .flatten()
            .map(|path| path.to_string())
            .collect();
        (!relations.is_empty()).then_some(relations)
    }

    /// Projects every record of `data`: a relation `include` does not name is removed; then the top-level kept paths
    /// when the top level is projected, else each included relation's items by its kept paths. A pointer that leads
    /// nowhere changes nothing.
    pub fn apply(&self, data: &mut Value) {
        let Some(target) = pointer_mut(data, &self.records) else {
            return;
        };
        match target {
            Value::Array(records) => {
                for record in records {
                    self.apply_record(record);
                }
            }
            record => self.apply_record(record),
        }
    }

    fn apply_record(&self, record: &mut Value) {
        let Some(members) = record.as_object_mut() else {
            return;
        };
        for name in &self.excluded {
            members.remove(name);
        }
        if let Some(top) = &self.top {
            *record = project(record, top);
            return;
        }
        for relation in &self.included {
            if let (Some(kept), Some(related)) = (&relation.kept, members.get_mut(&relation.name)) {
                *related = project(related, kept);
            }
        }
    }
}

/// `paths` in the order of ATIP-0030 4 rule 5, each once: the `keep` paths first, in `keep` order; each other path at the
/// position in `declared` of the longest declared entry it equals or extends (a map key takes the place of its map);
/// paths under one entry in their given order; a path no entry matches last.
pub fn declaration_order(
    paths: Vec<FieldPath>,
    keep: &[FieldPath],
    declared: &[FieldPath],
) -> Vec<FieldPath> {
    let entry = |path: &FieldPath| -> usize {
        if let Some(at) = keep.iter().position(|kept| kept == path) {
            return at;
        }
        let best = declared
            .iter()
            .enumerate()
            .filter(|(_, entry)| entry.covers(path))
            .max_by_key(|(at, entry)| (entry.0.len(), std::cmp::Reverse(*at)))
            .map_or(declared.len(), |(at, _)| at);
        keep.len() + best
    };
    let mut unique: Vec<FieldPath> = Vec::with_capacity(paths.len());
    for path in paths {
        if !unique.contains(&path) {
            unique.push(path);
        }
    }
    let mut ranked: Vec<(usize, FieldPath)> = unique
        .into_iter()
        .map(|path| (entry(&path), path))
        .collect();
    ranked.sort_by_key(|(rank, _)| *rank);
    ranked.into_iter().map(|(_, path)| path).collect()
}

/// The value at the RFC 6901 `pointer`, going through object members only (ATIP-0030 2).
fn pointer_mut<'a>(data: &'a mut Value, pointer: &str) -> Option<&'a mut Value> {
    let mut at = data;
    for token in pointer_tokens(pointer)? {
        at = at.as_object_mut()?.get_mut(&token)?;
    }
    Some(at)
}

// -------------------------------------------------------------------------------------------------- selection

/// What an output declares (`outputs[].fields`, ATIP-0022 5.3): the paths a caller may select, in parsed form.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Declared {
    records: String,
    paths: Vec<FieldPath>,
    keep: Vec<FieldPath>,
    default: Vec<FieldPath>,
    /// The declared paths whose schema is a map: their keys are selectable too (ATIP-0030 3).
    maps: Vec<FieldPath>,
}

/// What the `fields` argument (or the declared default) selected.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Selection {
    /// The selected paths, in the order of the request (or of `default`), each once; the always-kept ones are the
    /// declaration's.
    pub selected: Vec<FieldPath>,
}

impl Declared {
    /// The declaration `fields` with the declared paths whose keys are selectable (`maps`, found by
    /// [`Declared::of_output`] from the schemas).
    ///
    /// # Errors
    /// The first path of the declaration that is not a path in its one spelling.
    pub fn new(fields: &Fields, maps: Vec<FieldPath>) -> Result<Declared, PathError> {
        let parse = |list: &[String]| -> Result<Vec<FieldPath>, PathError> {
            list.iter().map(|text| FieldPath::parse(text)).collect()
        };
        Ok(Declared {
            records: fields.records.clone(),
            paths: parse(&fields.paths)?,
            keep: parse(&fields.keep)?,
            default: parse(&fields.default)?,
            maps,
        })
    }

    /// The declaration `fields` of the output whose schema is `schema_ref` (`#/schemas/<Name>`) in `schemas`, with the
    /// declared paths whose schema is a map (ATIP-0030 3) found there.
    ///
    /// # Errors
    /// As [`Declared::new`].
    pub fn of_output(
        fields: &Fields,
        schemas: &Map<String, Value>,
        schema_ref: &str,
    ) -> Result<Declared, PathError> {
        let declared = Declared::new(fields, Vec::new())?;
        let maps = match record_schema(schemas, schema_ref, &fields.records) {
            Some(record) => declared
                .paths
                .iter()
                .filter(|path| schema_at(schemas, record, &path.0).is_some_and(is_map))
                .cloned()
                .collect(),
            None => Vec::new(),
        };
        Ok(Declared { maps, ..declared })
    }

    /// The selectable paths, each in its one spelling: what a refusal's `expected` lists.
    pub fn expected(&self) -> Vec<String> {
        self.paths.iter().map(ToString::to_string).collect()
    }

    fn is_selectable(&self, path: &FieldPath) -> bool {
        self.paths.contains(path)
            || self.maps.iter().any(|map| {
                path.0.len() == map.0.len() + 1
                    && path.0[..map.0.len()] == map.0[..]
                    && !path.0[map.0.len()].array
            })
    }

    /// The paths the `fields` argument names (ATIP-0030 4 rule 6): `requested` is its array of paths, `None` when it was
    /// not given.
    ///
    /// `None` with a declared `default`: the answer is projected to it. `None` without one: no selection is made and the
    /// answer is the whole record, without `meta.fields`.
    ///
    /// # Errors
    /// `INPUT_INVALID` (reason `INVALID_VALUE`), `field` `/fields/<index>`, no `received`, `expected` the selectable
    /// paths and `suggestions` the nearest, for an item that is not a path in its one spelling, not declared (nor a key of
    /// a declared map), or one of the always-kept paths.
    pub fn select(&self, requested: Option<&[String]>) -> Result<Option<Selection>, Error> {
        let Some(requested) = requested else {
            return Ok((!self.default.is_empty()).then(|| Selection {
                selected: self.default.clone(),
            }));
        };
        let mut selected: Vec<FieldPath> = Vec::new();
        for (index, item) in requested.iter().enumerate() {
            let refuse = |why: String| {
                let expected = self.expected();
                let suggestions = nearest(item, &expected);
                Error::core("INPUT_INVALID", why)
                    .reason("INVALID_VALUE")
                    .field(pointer(["fields", &index.to_string()]))
                    .expected(expected)
                    .suggestions(suggestions)
            };
            let path = FieldPath::parse(item).map_err(|_unspelled| {
                refuse(
                    "an item of fields is not a path in its one spelling: a path is `name`, `name.name`, `name[]`, or a bracketed key (ATIP-0029 1)"
                        .to_string(),
                )
            })?;
            if self.keep.contains(&path) {
                return Err(refuse(
                    "this path is always kept: it cannot be selected".to_string(),
                ));
            }
            if !self.is_selectable(&path) {
                let why = if self
                    .paths
                    .iter()
                    .any(|declared| declared.0.len() > path.0.len() && path.covers(declared))
                {
                    "this path is not a path of its own: select one of the paths below it"
                        .to_string()
                } else {
                    "there is no field of this path to select".to_string()
                };
                return Err(refuse(why));
            }
            if !selected.contains(&path) {
                selected.push(path);
            }
        }
        Ok(Some(Selection { selected }))
    }

    /// Where the records are in `data`: the declaration's `records`.
    pub fn records(&self) -> &str {
        &self.records
    }
}

/// The `fields` argument of a request, as the array of paths [`Declared::select`] reads; `None` when it is absent or
/// not an array of strings.
pub fn requested(arguments: &Map<String, Value>) -> Option<Vec<String>> {
    arguments
        .get("fields")?
        .as_array()?
        .iter()
        .map(|item| item.as_str().map(str::to_string))
        .collect()
}

// -------------------------------------------------------------------------------------------------- schemas

const ANNOTATIONS: [&str; 8] = [
    "title",
    "description",
    "default",
    "examples",
    "deprecated",
    "readOnly",
    "writeOnly",
    "$comment",
];

/// The keywords that can reject a projection of a valid value (ATIP-0030 5): a cut node has none of them.
const FORBIDDEN: [&str; 17] = [
    "const",
    "enum",
    "minProperties",
    "maxProperties",
    "dependentRequired",
    "dependentSchemas",
    "patternProperties",
    "propertyNames",
    "unevaluatedProperties",
    "if",
    "then",
    "else",
    "oneOf",
    "allOf",
    "not",
    "contains",
    "uniqueItems",
];

fn is_null_schema(node: &Value) -> bool {
    node.as_object().is_some_and(|object| {
        object.get("type").and_then(Value::as_str) == Some("null")
            && object
                .keys()
                .all(|key| key == "type" || ANNOTATIONS.contains(&key.as_str()))
    })
}

/// The `type`s a schema declares.
fn types_of(node: &Value) -> Vec<&str> {
    match node.get("type") {
        Some(Value::String(one)) => vec![one.as_str()],
        Some(Value::Array(many)) => many.iter().filter_map(Value::as_str).collect(),
        _ => Vec::new(),
    }
}

fn is_array_node(node: &Value) -> bool {
    types_of(node).contains(&"array")
        || (node.get("items").is_some() && !types_of(node).contains(&"object"))
}

/// An object schema whose `additionalProperties` is a schema (`true` included) and whose `properties` is absent or empty
/// (ATIP-0030 3).
fn is_map(node: &Value) -> bool {
    types_of(node).contains(&"object")
        && node
            .get("additionalProperties")
            .is_some_and(|extra| extra.is_object() || *extra == Value::Bool(true))
        && node
            .get("properties")
            .and_then(Value::as_object)
            .is_none_or(Map::is_empty)
}

/// Strips `$ref` and a null-admitting union from `node` and checks each wrapper as a cut node's wrapper must be (`$ref`
/// alone, or `anyOf` of exactly two with one `{"type": "null"}`, each with annotations at most). Returns the schema
/// underneath; `None` when the wrappers lead nowhere.
fn unwrap<'s>(
    schemas: &'s Map<String, Value>,
    node: &'s Value,
    label: &str,
    problems: &mut Vec<String>,
) -> Option<&'s Value> {
    let mut node = node;
    for _ in 0..32 {
        let Some(object) = node.as_object() else {
            problems.push(format!(
                "{label} is a boolean schema: a cut node is an object schema with a type"
            ));
            return None;
        };
        if let Some(reference) = object.get("$ref") {
            if let Some(extra) = object
                .keys()
                .find(|key| *key != "$ref" && !ANNOTATIONS.contains(&key.as_str()))
            {
                problems.push(format!("{label} has `{extra}` beside its `$ref`: a cut node that is a reference has annotations only"));
            }
            let Some(target) = reference
                .as_str()
                .and_then(|reference| schemas.get(name_of_ref(reference)))
            else {
                problems.push(format!(
                    "{label} refers to {reference}, which is not in `schemas`"
                ));
                return None;
            };
            node = target;
        } else if let Some(branches) = object.get("anyOf") {
            if let Some(extra) = object
                .keys()
                .find(|key| *key != "anyOf" && !ANNOTATIONS.contains(&key.as_str()))
            {
                problems.push(format!("{label} has `{extra}` beside its `anyOf`: a null-admitting union has annotations only"));
            }
            let Some([first, second]) = branches.as_array().map(Vec::as_slice) else {
                problems.push(format!("{label} has an `anyOf` that is not exactly two branches, one of them {{\"type\": \"null\"}}"));
                return None;
            };
            node = match (is_null_schema(first), is_null_schema(second)) {
                (true, false) => second,
                (false, true) => first,
                _ => {
                    problems.push(format!("{label} has an `anyOf` that is not exactly two branches, one of them {{\"type\": \"null\"}}"));
                    return None;
                }
            };
        } else {
            return Some(node);
        }
    }
    problems.push(format!("{label} refers to itself"));
    None
}

/// Checks the object or array schema a cut node is, once its wrappers are off.
fn check_cut(node: &Value, label: &str, problems: &mut Vec<String>) {
    let Some(object) = node.as_object() else {
        return;
    };
    let types = types_of(node);
    let nullable =
        |main: &str| types.iter().all(|t| *t == main || *t == "null") && types.contains(&main);
    let allowed: &[&str] = if nullable("object") {
        &["type", "properties", "required", "additionalProperties"]
    } else if nullable("array") {
        &["type", "items", "minItems", "maxItems"]
    } else {
        problems.push(format!("{label} declares no `type` of \"object\" or \"array\" (or that with \"null\"): a cut node is typed"));
        return;
    };
    for key in object.keys() {
        if ANNOTATIONS.contains(&key.as_str()) || allowed.contains(&key.as_str()) {
            continue;
        }
        if FORBIDDEN.contains(&key.as_str()) {
            problems.push(format!("{label} uses `{key}`, which can reject a projection of a valid value: a cut node is never projected through it"));
        } else {
            problems.push(format!(
                "{label} uses `{key}`: besides annotations a cut node uses only {}",
                allowed[1..]
                    .iter()
                    .map(|k| format!("`{k}`"))
                    .collect::<Vec<_>>()
                    .join(", ")
            ));
        }
    }
}

/// The schema of one record of the output `schema_ref`: the schema at `records` (the root when it is `""`), or its items
/// when that is an array, resolved through `$ref` and a null-admitting union (leniently, as [`catalog::cut_node`]).
fn record_schema<'s>(
    schemas: &'s Map<String, Value>,
    schema_ref: &str,
    records: &str,
) -> Option<&'s Value> {
    let mut at = catalog::cut_node(schemas, schemas.get(name_of_ref(schema_ref)))?;
    for token in pointer_tokens(records)? {
        at = catalog::cut_node(schemas, at.get("properties")?.get(&token))?;
    }
    if is_array_node(at) {
        at = catalog::cut_node(schemas, at.get("items"))?;
    }
    Some(at)
}

/// The schema `path` names below `record`, resolved leniently: a member, then for `[]` the items of its array.
fn schema_at<'s>(
    schemas: &'s Map<String, Value>,
    record: &'s Value,
    path: &[PathSegment],
) -> Option<&'s Value> {
    let mut at = record;
    for segment in path {
        at = catalog::cut_node(schemas, at.get("properties")?.get(&segment.key))?;
        if segment.array {
            at = catalog::cut_node(schemas, at.get("items"))?;
        }
    }
    Some(at)
}

/// The problems of one `fields` declaration of the output `schema_ref` and the `schemas` it points at (ATIP-0030 7 rule 10
/// and ATIP-0029 2 rule 14, ATIP-0030 5); empty when it keeps the contract: every path is a path, written as its one spelling, declared once
/// and naming a member of the record schema through arrays only with `[]` (or a key of a declared map), `default` is
/// among `paths`, `keep` and `paths` are disjoint, `records` is `""` or leads through declared object members, and every
/// cut node is projectable.
pub fn declaration_problems(
    schemas: &Map<String, Value>,
    schema_ref: &str,
    fields: &Fields,
) -> Vec<String> {
    let mut problems = Vec::new();
    let paths = declared("paths", &fields.paths, &mut problems);
    let keep = declared("keep", &fields.keep, &mut problems);
    declared("default", &fields.default, &mut problems);
    if fields.paths.is_empty() {
        problems.push(
            "`paths` is empty: an output with `fields` has at least one selectable path"
                .to_string(),
        );
    }
    for path in &fields.default {
        if !fields.paths.contains(path) {
            problems.push(format!("`default` has `{path}`, which is not in `paths`"));
        }
    }
    for path in &fields.keep {
        if fields.paths.contains(path) {
            problems.push(format!(
                "`{path}` is in both `keep` and `paths`: a kept path is not selectable"
            ));
        }
    }
    let Some(tokens) = pointer_tokens(&fields.records) else {
        problems.push(format!(
            "`records` is `{}`, which is not an RFC 6901 pointer",
            fields.records
        ));
        return dedup(problems);
    };
    let Some(root) = schemas.get(name_of_ref(schema_ref)) else {
        problems.push(format!("`{schema_ref}` is not in `schemas`"));
        return dedup(problems);
    };
    let Some(record) = record_cut(schemas, root, &tokens, &mut problems) else {
        return dedup(problems);
    };
    let texts: Vec<&str> = fields.paths.iter().map(String::as_str).collect();
    for (text, segments) in fields
        .paths
        .iter()
        .zip(&paths)
        .chain(fields.keep.iter().zip(&keep))
    {
        let Some(segments) = segments else {
            continue;
        };
        path_problems(schemas, record, text, segments, &texts, &mut problems);
    }
    dedup(problems)
}

/// The segments of each declared path of `list` (`None` for one that is not a path), with the problems of how it is
/// written: not a path, listed twice, a member in brackets that is an identifier or the other way round (rule 14).
fn declared(
    what: &str,
    list: &[String],
    problems: &mut Vec<String>,
) -> Vec<Option<Vec<PathSegment>>> {
    let mut seen = BTreeSet::new();
    list.iter()
        .map(|text| {
            let Some(segments) = path_segments(text).filter(|segments| !segments.is_empty()) else {
                problems.push(format!(
                    "`{what}` holds `{text}`, which is not a field path (ATIP-0029 1)"
                ));
                return None;
            };
            if !seen.insert(text.as_str()) {
                problems.push(format!("`{what}` lists `{text}` twice"));
            }
            for segment in &segments {
                if segment.bracket == is_identifier(&segment.key) {
                    problems.push(format!(
                        "`{what}`: `{text}` writes {} {} (ATIP-0029 2 rule 14)",
                        segment.key,
                        if segment.bracket {
                            "in brackets although it is an identifier"
                        } else {
                            "without brackets although it is not an identifier"
                        }
                    ));
                }
            }
            Some(segments)
        })
        .collect()
}

fn dedup(problems: Vec<String>) -> Vec<String> {
    let mut seen = BTreeSet::new();
    problems
        .into_iter()
        .filter(|problem| seen.insert(problem.clone()))
        .collect()
}

/// `node` as a cut node: its wrappers off and checked, then the schema underneath checked.
fn cut<'s>(
    schemas: &'s Map<String, Value>,
    node: &'s Value,
    label: &str,
    problems: &mut Vec<String>,
) -> Option<&'s Value> {
    let target = unwrap(schemas, node, label, problems)?;
    check_cut(target, label, problems);
    Some(target)
}

/// The record schema of the output whose root schema is `root`, walking `records` (`tokens`) through declared object
/// members, each a cut node; `None` with the problem when the walk leaves the declared members.
fn record_cut<'s>(
    schemas: &'s Map<String, Value>,
    root: &'s Value,
    tokens: &[String],
    problems: &mut Vec<String>,
) -> Option<&'s Value> {
    let mut at = cut(schemas, root, "the root schema", problems)?;
    for (index, token) in tokens.iter().enumerate() {
        let label = format!("the schema of `{token}` on the way to the records");
        let Some(member) = at.get("properties").and_then(|members| members.get(token)) else {
            problems.push(format!(
                "`records` goes through `{token}`, which the schema does not declare as a member"
            ));
            return None;
        };
        at = cut(schemas, member, &label, problems)?;
        if index + 1 == tokens.len() && is_array_node(at) {
            let Some(items) = at.get("items") else {
                problems.push("the schema at `records` is an array without `items`".to_string());
                return None;
            };
            at = cut(schemas, items, "the record schema", problems)?;
        } else if index + 1 < tokens.len() && is_array_node(at) {
            problems.push(format!("`records` goes through `{token}`, an array: the pointer goes through object members only"));
            return None;
        }
    }
    if tokens.is_empty() && is_array_node(at) {
        problems.push(
            "`records` is \"\" but the root schema is an array: the root is the record".to_string(),
        );
        return None;
    }
    if is_array_node(at) {
        problems.push("the record schema is an array".to_string());
        return None;
    }
    Some(at)
}

/// One declared path below `record`: a member of the record schema, through arrays only with `[]`; the ancestors, and a
/// declared map, are cut nodes. `selectable` are the texts of `paths`, whose maps give their keys.
fn path_problems<'s>(
    schemas: &'s Map<String, Value>,
    record: &'s Value,
    text: &str,
    segments: &[PathSegment],
    selectable: &[&str],
    problems: &mut Vec<String>,
) {
    let mut at = record;
    for (index, segment) in segments.iter().enumerate() {
        let last = index + 1 == segments.len();
        let so_far = render(&segments[..=index]);
        let label = format!("the schema of `{so_far}`");
        let Some(member) = at
            .get("properties")
            .and_then(|members| members.get(&segment.key))
        else {
            // A key of a declared map.
            let prefix = render(&segments[..index]);
            let is_key = last
                && !segment.array
                && selectable.contains(&prefix.as_str())
                && schema_at(schemas, record, &segments[..index]).is_some_and(is_map);
            if !is_key {
                problems.push(format!(
                    "`{text}` names `{}`, which the record schema does not declare",
                    segment.key
                ));
            }
            return;
        };
        let mut ignore = Vec::new();
        let Some(target) = unwrap(schemas, member, &label, &mut ignore) else {
            problems.push(format!("`{text}`: {}", ignore.join("; ")));
            return;
        };
        if segment.array {
            if !is_array_node(target) {
                problems.push(format!(
                    "`{text}` goes into `{}[]`, which is not an array",
                    segment.key
                ));
                return;
            }
        } else if !last && is_array_node(target) {
            problems.push(format!(
                "`{text}` goes through the array `{}` without `[]`",
                segment.key
            ));
            return;
        }
        if last {
            // The last member is a cut node when it is a declared map, or an array of them.
            if segment.array {
                let items = target
                    .get("items")
                    .and_then(|items| catalog::cut_node(schemas, Some(items)));
                if items.is_some_and(is_map) {
                    cut(schemas, member, &label, problems);
                }
            } else if is_map(target) {
                cut(schemas, member, &label, problems);
            }
            return;
        }
        // The path goes on below this member: it is a cut node, and so are the items of an array.
        let Some(inner) = cut(schemas, member, &label, problems) else {
            return;
        };
        at = inner;
        if segment.array {
            let Some(items) = at.get("items") else {
                problems.push(format!("`{so_far}` is an array without `items`"));
                return;
            };
            let Some(item) = cut(
                schemas,
                items,
                &format!("the items of `{so_far}`"),
                problems,
            ) else {
                return;
            };
            at = item;
        }
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn path(text: &str) -> FieldPath {
        FieldPath::parse(text).unwrap_or_else(|error| panic!("{error}"))
    }

    /// Selects `requested` and projects `data` as a tool does for an output without relations: the `meta.fields` it
    /// reports.
    fn apply(
        declared: &Declared,
        requested: Option<&[String]>,
        data: &mut Value,
    ) -> Result<Option<Vec<String>>, Error> {
        let selection = declared.select(requested)?;
        let plan = Plan::new(
            &Catalog::default(),
            "members.list",
            "",
            Some(declared),
            selection.as_ref(),
            None,
        );
        plan.apply(data);
        Ok(plan.meta_fields())
    }

    /// The schemas of a member listing: records under `/members`, a nested object, an array of objects, a map.
    fn schemas() -> Map<String, Value> {
        json!({
            "MemberList": {"type": "object", "required": ["team", "members"], "properties": {
                "team": {"type": "string"},
                "members": {"type": "array", "items": {"$ref": "#/schemas/Member"}}}},
            "Member": {"type": "object", "required": ["id", "profile", "owners"], "properties": {
                "id": {"type": "integer"},
                "profile": {"$ref": "#/schemas/Profile"},
                "owners": {"type": "array", "items": {"type": "object", "required": ["email"],
                    "properties": {"email": {"type": "string"}, "name": {"type": "string"}}}},
                "attributes": {"type": "object", "additionalProperties": {"type": "string"}},
                "notes": {"anyOf": [{"type": "null"}, {"type": "string"}]}}},
            "Profile": {"type": "object", "required": ["name"], "properties": {
                "name": {"type": "string"}, "bio": {"type": "string"}}}
        })
        .as_object()
        .cloned()
        .expect("an object")
    }

    fn fields(paths: &[&str], keep: &[&str], default: &[&str]) -> Fields {
        let own = |list: &[&str]| list.iter().map(|text| (*text).to_string()).collect();
        Fields {
            records: "/members".to_string(),
            paths: own(paths),
            keep: own(keep),
            default: own(default),
        }
    }

    fn declared() -> Declared {
        let fields = fields(
            &[
                "profile.name",
                "profile.bio",
                "owners[].email",
                "owners",
                "attributes",
                "notes",
            ],
            &["id"],
            &[],
        );
        Declared::of_output(&fields, &schemas(), "#/schemas/MemberList").expect("a declaration")
    }

    #[test]
    fn a_path_has_one_spelling_and_a_comma_inside_a_bracketed_key_does_not_split() {
        for text in [
            "id",
            "profile.name",
            "owners[].email",
            "attributes[\"http.status-code\"]",
            "[\"x.y\"].value",
            "attributes[\"\"]",
        ] {
            assert_eq!(path(text).to_string(), text);
        }
        for text in [
            "",
            ".a",
            "a.",
            "a..b",
            "[]",
            "a[][]",
            "[\"abc\"]",
            "a.[\"b c\"]",
            "a.b c",
            "a[\"b\\n\"]",
            "a-b",
        ] {
            assert!(FieldPath::parse(text).is_err(), "{text}");
        }
        assert_eq!(
            split_list("profile.name,owners[].email,attributes[\"a,b\"],id"),
            [
                "profile.name",
                "owners[].email",
                "attributes[\"a,b\"]",
                "id"
            ]
        );
        assert_eq!(split_list("a,"), ["a", ""]);
        assert_eq!(
            split_list("attributes[\"a\\\",b\"],x"),
            ["attributes[\"a\\\",b\"]", "x"]
        );
    }

    #[test]
    fn selecting_projects_to_the_kept_paths_and_lists_them_in_meta() {
        let declared = declared();
        let mut data = json!({"team": "core", "members": [
            {"id": 1, "profile": {"name": "Ada", "bio": "x"}, "owners": [{"email": "a@x", "name": "A"}], "attributes": {"k": "v"}, "notes": null},
            {"id": 2, "profile": null, "owners": []}]});
        let requested = ["profile.name".to_string(), "owners[].email".to_string()];
        let meta = apply(&declared, Some(&requested), &mut data).expect("selects");
        assert_eq!(
            data,
            json!({"team": "core", "members": [
                {"id": 1, "profile": {"name": "Ada"}, "owners": [{"email": "a@x"}]},
                {"id": 2, "profile": null, "owners": []}]}),
            "the records are projected, the rest of data is untouched, an array on the way keeps every element, null stays null"
        );
        assert_eq!(
            meta,
            Some(vec![
                "id".to_string(),
                "profile.name".to_string(),
                "owners[].email".to_string()
            ])
        );
        let mut whole = json!({"team": "core", "members": [{"id": 1, "owners": []}]});
        assert_eq!(
            apply(&declared, None, &mut whole),
            Ok(None),
            "no default: the whole record, no meta.fields"
        );
        assert_eq!(whole["members"][0], json!({"id": 1, "owners": []}));
    }

    #[test]
    fn a_default_is_what_an_unspecified_selection_projects_to() {
        let fields = fields(&["profile.name", "profile.bio"], &["id"], &["profile.name"]);
        let declared =
            Declared::of_output(&fields, &schemas(), "#/schemas/MemberList").expect("declared");
        let mut data =
            json!({"members": [{"id": 1, "profile": {"name": "Ada", "bio": "x"}, "owners": []}]});
        let meta = apply(&declared, None, &mut data).expect("default");
        assert_eq!(
            meta,
            Some(vec!["id".to_string(), "profile.name".to_string()])
        );
        assert_eq!(
            data["members"][0],
            json!({"id": 1, "profile": {"name": "Ada"}})
        );
    }

    #[test]
    fn an_unknown_path_is_refused_by_its_index_with_the_selectable_paths() {
        let declared = declared();
        let requested = ["profile.name".to_string(), "profile.nam".to_string()];
        let error = declared.select(Some(&requested)).expect_err("unknown");
        assert_eq!(
            (error.code(), error.reason_name(), error.refused()),
            ("INPUT_INVALID", Some("INVALID_VALUE"), true)
        );
        assert_eq!(error.field_pointer(), Some("/fields/1"));
        assert_eq!(error.received_value(), None);
        assert_eq!(
            error.expected_values(),
            [
                "profile.name",
                "profile.bio",
                "owners[].email",
                "owners",
                "attributes",
                "notes"
            ]
        );
        assert_eq!(
            error.suggested().first().map(String::as_str),
            Some("profile.name"),
            "the nearest first"
        );
        for (text, why) in [
            ("id", "always kept"),
            ("profile", "not a path of its own"),
            ("owners.email", "there is no field"),
            ("[\"profile\"].name", "one spelling"),
            ("", "one spelling"),
        ] {
            let error = declared.select(Some(&[text.to_string()])).expect_err(text);
            assert_eq!(error.field_pointer(), Some("/fields/0"), "{text}");
            assert!(error.message().contains(why), "{text}: {}", error.message());
        }
    }

    #[test]
    fn the_keys_of_a_declared_map_are_selectable_one_deep() {
        let declared = declared();
        let mut data =
            json!({"members": [{"id": 1, "attributes": {"region": "eu", "tier": "x"}}, {"id": 2}]});
        let requested = ["attributes.region".to_string()];
        let meta = apply(&declared, Some(&requested), &mut data).expect("a key of the map");
        assert_eq!(
            meta,
            Some(vec!["id".to_string(), "attributes.region".to_string()])
        );
        assert_eq!(
            data["members"],
            json!([{"id": 1, "attributes": {"region": "eu"}}, {"id": 2}]),
            "a key the record does not have is absent"
        );
        for deeper in ["attributes.region.x", "attributes[]"] {
            assert!(
                declared.select(Some(&[deeper.to_string()])).is_err(),
                "{deeper}"
            );
        }
    }

    #[test]
    fn a_sound_declaration_has_no_problem_and_each_broken_rule_is_named() {
        let schemas = schemas();
        let check =
            |fields: Fields| declaration_problems(&schemas, "#/schemas/MemberList", &fields);
        let sound = fields(
            &[
                "profile.name",
                "profile.bio",
                "owners[].email",
                "owners",
                "attributes",
                "attributes.region",
                "notes",
            ],
            &["id"],
            &["profile.name"],
        );
        assert_eq!(check(sound), Vec::<String>::new());
        let cases: Vec<(Fields, &str)> = vec![
            (
                fields(&["profile.nam"], &[], &[]),
                "which the record schema does not declare",
            ),
            (fields(&["owners.email"], &[], &[]), "without `[]`"),
            (
                fields(&["profile[].name"], &[], &[]),
                "which is not an array",
            ),
            (fields(&["id", "id"], &[], &[]), "twice"),
            (fields(&["id"], &["id"], &[]), "both `keep` and `paths`"),
            (fields(&["id"], &[], &["profile.name"]), "not in `paths`"),
            (fields(&["[\"id\"]"], &[], &[]), "ATIP-0029 2 rule 14"),
            (
                fields(&["attributes[\"region\"]"], &[], &[]),
                "in brackets although it is an identifier",
            ),
            (fields(&[], &[], &[]), "`paths` is empty"),
            (fields(&["a..b"], &[], &[]), "not a field path"),
        ];
        for (declaration, expected) in cases {
            let problems = check(declaration);
            assert!(
                problems.iter().any(|problem| problem.contains(expected)),
                "{expected}: {problems:?}"
            );
        }
        let mut wrong_records = fields(&["id"], &[], &[]);
        wrong_records.records = "/team".to_string();
        assert!(
            check(wrong_records)
                .iter()
                .any(|p| p.contains("a record") || p.contains("records") || p.contains("cut node"))
        );
        let mut missing_member = fields(&["id"], &[], &[]);
        missing_member.records = "/nosuch".to_string();
        assert!(
            check(missing_member)
                .iter()
                .any(|p| p.contains("does not declare as a member"))
        );
    }

    #[test]
    fn a_cut_node_that_could_reject_a_projection_is_named() {
        let mut broken = schemas();
        broken.insert(
            "Profile".to_string(),
            json!({"type": "object", "required": ["name"], "minProperties": 1, "properties": {"name": {"type": "string"}, "bio": {"type": "string"}}}),
        );
        let problems = declaration_problems(
            &broken,
            "#/schemas/MemberList",
            &fields(&["profile.name"], &[], &[]),
        );
        assert!(
            problems
                .iter()
                .any(|problem| problem.contains("`minProperties`")),
            "{problems:?}"
        );
        let mut union = schemas();
        union.insert(
            "Member".to_string(),
            json!({"oneOf": [{"type": "object"}, {"type": "object"}]}),
        );
        let problems =
            declaration_problems(&union, "#/schemas/MemberList", &fields(&["id"], &[], &[]));
        assert!(!problems.is_empty());
    }

    #[test]
    fn the_fields_argument_is_read_from_a_request() {
        let arguments = json!({"team": "core", "fields": ["a", "b[].c"]});
        assert_eq!(
            requested(arguments.as_object().expect("object")),
            Some(vec!["a".to_string(), "b[].c".to_string()])
        );
        assert_eq!(
            requested(json!({"team": "core"}).as_object().expect("object")),
            None
        );
    }

    #[cfg(feature = "validate")]
    #[test]
    fn the_error_of_a_refused_path_is_a_valid_error_object() {
        let requested = ["nosuch".to_string()];
        let error = declared().select(Some(&requested)).expect_err("unknown");
        let value = serde_json::to_value(&error).expect("JSON");
        assert_eq!(
            crate::schema::problems(crate::schema::Shape::Error, &value),
            Vec::<String>::new(),
            "{value}"
        );
    }

    #[test]
    fn a_record_of_any_depth_projects_without_overflowing_the_stack() {
        // arrays in arrays keep one prefix, so their depth is the record's, not the kept paths'
        const DEPTH: usize = 200_000;
        let mut nested = json!({"b": 1, "c": 2});
        for _ in 0..DEPTH {
            nested = Value::Array(vec![nested]);
        }
        // not `json!`, which serializes an interpolated value recursively
        let record = Value::Object(Map::from_iter([
            ("a".to_string(), nested),
            ("z".to_string(), json!(3)),
        ]));
        let mut projected = project(&record, &[path("a[].b")]);
        assert_eq!(
            projected.as_object().map(Map::len),
            Some(1),
            "z is not kept"
        );
        // taken apart level by level: the drop of a value this deep recurses too
        let (mut levels, mut value) = (0, projected["a"].take());
        for whole in [record, projected] {
            dismantle(whole);
        }
        while let Value::Array(mut items) = value {
            value = items.pop().unwrap_or_default();
            levels += 1;
        }
        assert_eq!((levels, value), (DEPTH, json!({"b": 1})));
    }

    /// Drops `value`, nested arrays and objects of any depth, one level at a time.
    fn dismantle(value: Value) {
        let mut open = vec![value];
        while let Some(value) = open.pop() {
            match value {
                Value::Array(items) => open.extend(items),
                Value::Object(members) => {
                    open.extend(members.into_iter().map(|(_, member)| member));
                }
                _ => {}
            }
        }
    }
}
