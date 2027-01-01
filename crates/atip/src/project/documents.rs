//! [`Table::from_documents`]: the table of a tool that serves on the CLI what another program declared, read from the
//! documents that program's `schema` operation answers.
//!
//! The documents are read open (ATIP-0004 2.5): a member this reader does not know is left alone, and an `x-` member is
//! kept where the table has a place for it. A member it reads that breaks the schema of its document is a
//! [`Problem::Document`]. A listed string it does not know breaks it too: nothing is left out or guessed.

use std::collections::BTreeMap;
use std::sync::OnceLock;

use serde_json::{Map, Value};

use crate::catalog::{Catalog, output_refs, reach};
use crate::doc::{
    Constraint, Effect, Fields, Group, Idempotency, Level, Limits, On, Output, PlanMemory, Query,
    QueryField, Relation, Rule, Validator, ValueType, VerbDecl, When,
};
use crate::error::{CodeInfo, ReasonInfo, WarningInfo};
use crate::id;
use crate::input::reserved_in;

use super::{ArgRow, Collection, Op, Problem, Table};

/// The deepest `query.limits.depth` the reader takes. Neither the specification nor the schema gives one, and the layers
/// derived for a `where` are one for each level. A `where` nested deeper than this through `$not` alone is past the 128
/// nested values `serde_json` reads, so no request reaches it.
const MAX_QUERY_DEPTH: u64 = 127;

/// A member that breaks the schema of its document: its JSON Pointer and the rule it breaks. The pointer is built from
/// the member outwards, so a document that reads costs none.
struct Broken {
    member: String,
    rule: &'static str,
}

impl Broken {
    fn new(rule: &'static str) -> Broken {
        Broken {
            member: String::new(),
            rule,
        }
    }

    fn under(mut self, segment: impl std::fmt::Display) -> Broken {
        self.member = format!("/{segment}{}", self.member);
        self
    }

    fn of(self, kind: &'static str, operation: &str) -> Problem {
        Problem::Document {
            kind,
            operation: operation.to_string(),
            member: self.member,
            rule: self.rule,
        }
    }
}

type Read<T> = Result<T, Broken>;
type Object = Map<String, Value>;

fn object(value: &Value) -> Read<&Object> {
    value
        .as_object()
        .ok_or_else(|| Broken::new("is not an object"))
}

fn string(value: &Value) -> Read<&str> {
    value.as_str().ok_or_else(|| Broken::new("is not a string"))
}

fn owned(value: &Value) -> Read<String> {
    string(value).map(str::to_string)
}

fn boolean(value: &Value) -> Read<bool> {
    value
        .as_bool()
        .ok_or_else(|| Broken::new("is not a boolean"))
}

fn positive(value: &Value) -> Read<u64> {
    value
        .as_u64()
        .filter(|&number| number > 0)
        .ok_or_else(|| Broken::new("is not a positive integer"))
}

fn depth(value: &Value) -> Read<u64> {
    let depth = positive(value)?;
    if depth > MAX_QUERY_DEPTH {
        return Err(Broken::new("is deeper than 127 levels"));
    }
    Ok(depth)
}

/// A JSON object the table holds as it is: a domain, an input document.
fn kept(value: &Value) -> Read<Value> {
    object(value).map(|_| value.clone())
}

fn each<'v, T>(value: &'v Value, mut read: impl FnMut(&'v Value) -> Read<T>) -> Read<Vec<T>> {
    value
        .as_array()
        .ok_or_else(|| Broken::new("is not an array"))?
        .iter()
        .enumerate()
        .map(|(at, item)| read(item).map_err(|broken| broken.under(at)))
        .collect()
}

fn optional<'v, T>(
    of: &'v Object,
    name: &'static str,
    read: impl FnOnce(&'v Value) -> Read<T>,
) -> Read<Option<T>> {
    of.get(name)
        .map(|value| read(value).map_err(|broken| broken.under(name)))
        .transpose()
}

fn required<'v, T>(
    of: &'v Object,
    name: &'static str,
    read: impl FnOnce(&'v Value) -> Read<T>,
) -> Read<T> {
    optional(of, name, read)?.ok_or_else(|| Broken::new("is required").under(name))
}

/// The items of the array `name`, none when it is left out.
fn items<'v, T>(
    of: &'v Object,
    name: &'static str,
    read: impl FnMut(&'v Value) -> Read<T>,
) -> Read<Vec<T>> {
    Ok(optional(of, name, |value| each(value, read))?.unwrap_or_default())
}

fn flag(of: &Object, name: &'static str) -> Read<bool> {
    Ok(optional(of, name, boolean)?.unwrap_or(false))
}

fn extensions(of: &Object) -> BTreeMap<String, Value> {
    of.iter()
        .filter(|(name, _)| name.starts_with("x-"))
        .map(|(name, value)| (name.clone(), value.clone()))
        .collect()
}

fn level(value: &Value) -> Read<Level> {
    match string(value)? {
        "L1" => Ok(Level::L1),
        "L2" => Ok(Level::L2),
        _ => Err(Broken::new("is not `L1` or `L2`")),
    }
}

fn effect(value: &Value) -> Read<Effect> {
    match string(value)? {
        "read" => Ok(Effect::Read),
        "write" => Ok(Effect::Write),
        "destructive" => Ok(Effect::Destructive),
        _ => Err(Broken::new("is not `read`, `write` or `destructive`")),
    }
}

fn idempotency(value: &Value) -> Read<Idempotency> {
    match string(value)? {
        "replay-safe" => Ok(Idempotency::ReplaySafe),
        "content-keyed" => Ok(Idempotency::ContentKeyed),
        "appends" => Ok(Idempotency::Appends),
        "once" => Ok(Idempotency::Once),
        _ => Err(Broken::new("is no idempotency class")),
    }
}

fn on(value: &Value) -> Read<On> {
    match string(value)? {
        "collection" => Ok(On::Collection),
        "item" => Ok(On::Item),
        _ => Err(Broken::new("is not `collection` or `item`")),
    }
}

fn value_type(value: &Value) -> Read<ValueType> {
    ValueType::parse(string(value)?).ok_or_else(|| Broken::new("is no value type"))
}

/// A queryable field is no `path` and no `json` (`$defs/queryField`).
fn query_value_type(value: &Value) -> Read<ValueType> {
    match value_type(value)? {
        ValueType::Path | ValueType::Json => {
            Err(Broken::new("is no value type of a queryable field"))
        }
        queryable => Ok(queryable),
    }
}

fn operator(value: &Value) -> Read<String> {
    match string(value)? {
        operator @ ("$eq" | "$ne" | "$lt" | "$lte" | "$gt" | "$gte" | "$in" | "$nin"
        | "$exists" | "$contains" | "$startsWith") => Ok(operator.to_string()),
        _ => Err(Broken::new("is no query operator")),
    }
}

/// An element of `if.in`.
fn listed(value: &Value) -> Read<Value> {
    if value.is_string() || value.is_number() {
        Ok(value.clone())
    } else {
        Err(Broken::new("is not a string or a number"))
    }
}

/// The name of the schema `#/schemas/<Name>`.
fn schema_name(value: &Value) -> Read<String> {
    string(value)?
        .strip_prefix("#/schemas/")
        .map(str::to_string)
        .ok_or_else(|| Broken::new("is not `#/schemas/<Name>`"))
}

/// What the table says of an argument document, by its name. The rest of the document is what clap says.
fn argument(value: &Value) -> Read<(&str, ArgRow)> {
    let argument = object(value)?;
    let name = required(argument, "name", string)?;
    required(argument, "help", string)?;
    let row = ArgRow {
        value_type: Some(optional(argument, "valueType", value_type)?.unwrap_or(ValueType::String)),
        domain: optional(argument, "domain", kept)?,
        default_note: optional(argument, "defaultNote", owned)?,
        required: Some(flag(argument, "required")?),
        extensions: extensions(argument),
    };
    Ok((name, row))
}

/// An argument an operation names: a shared one of the tree, else a reserved one in its fixed shape.
fn named<'v>(
    name: &'v str,
    shared: &BTreeMap<&str, ArgRow>,
    item: bool,
) -> Read<(&'v str, ArgRow)> {
    if let Some(row) = shared.get(name) {
        return Ok((name, row.clone()));
    }
    let shape = reserved_in(name, item, true)
        .ok_or_else(|| Broken::new("names no shared and no reserved argument"))?;
    let row = ArgRow {
        value_type: Some(shape.value_type),
        domain: shape.domain,
        required: Some(shape.required),
        ..ArgRow::default()
    };
    Ok((name, row))
}

fn group(value: &Value) -> Read<Group> {
    let group = object(value)?;
    Ok(Group {
        group: required(group, "group", owned)?,
        summary: required(group, "summary", owned)?,
        collections: required(group, "collections", |value| each(value, owned))?,
    })
}

fn verb(value: &Value) -> Read<VerbDecl> {
    let verb = object(value)?;
    Ok(VerbDecl {
        verb: required(verb, "verb", owned)?,
        like: required(verb, "like", owned)?,
        meaning: required(verb, "meaning", owned)?,
        why: required(verb, "why", owned)?,
    })
}

fn query_field(value: &Value) -> Read<QueryField> {
    let field = object(value)?;
    Ok(QueryField {
        name: required(field, "name", owned)?,
        value_type: optional(field, "valueType", query_value_type)?.unwrap_or(ValueType::String),
        possible_values: items(field, "possibleValues", owned)?,
        domain: optional(field, "domain", kept)?,
        repeatable: flag(field, "repeatable")?,
        operators: required(field, "operators", |value| each(value, operator))?,
        sortable: flag(field, "sortable")?,
        help: required(field, "help", owned)?,
    })
}

fn relation(value: &Value) -> Read<Relation> {
    let relation = object(value)?;
    Ok(Relation {
        name: required(relation, "name", owned)?,
        collection: required(relation, "collection", owned)?,
        many: flag(relation, "many")?,
        max_limit: optional(relation, "maxLimit", positive)?,
        default_limit: optional(relation, "defaultLimit", positive)?,
        fields: optional(relation, "fields", |value| each(value, owned))?,
    })
}

fn limits(value: &Value) -> Read<Limits> {
    let limits = object(value)?;
    Ok(Limits {
        depth: required(limits, "depth", depth)?,
        conditions: required(limits, "conditions", positive)?,
        list_items: required(limits, "listItems", positive)?,
        max_limit: required(limits, "maxLimit", positive)?,
    })
}

fn query(value: &Value) -> Read<Query> {
    let query = object(value)?;
    Ok(Query {
        default_sort: items(query, "defaultSort", owned)?,
        fields: required(query, "fields", |value| each(value, query_field))?,
        relations: items(query, "relations", relation)?,
        limits: required(query, "limits", limits)?,
    })
}

fn collection(value: &Object) -> Read<Collection> {
    required(value, "summary", string)?;
    Ok(Collection {
        parent: optional(value, "parent", owned)?,
        singleton: flag(value, "singleton")?,
        singular: optional(value, "singular", owned)?,
        item: optional(value, "item", schema_name)?,
        query: optional(value, "query", query)?,
        guides: items(value, "guides", owned)?,
        extensions: extensions(value),
    })
}

fn output(value: &Value) -> Read<Output> {
    let output = object(value)?;
    let schema_ref = required(output, "schemaRef", owned)?;
    let schema_version =
        optional(output, "schemaVersion", owned)?.unwrap_or_else(|| "1.0".to_string());
    let when = optional(output, "when", owned)?;
    match optional(output, "kind", string)? {
        None | Some("report") => Ok(Output::Report {
            schema_ref,
            schema_version,
            batch: flag(output, "batch")?,
            when,
            fields: optional(output, "fields", |value| {
                let fields = object(value)?;
                Ok(Fields {
                    records: required(fields, "records", owned)?,
                    paths: required(fields, "paths", |value| each(value, owned))?,
                    keep: items(fields, "keep", owned)?,
                    default: items(fields, "default", owned)?,
                })
            })?,
        }),
        Some("stream") => Ok(Output::Stream {
            schema_ref,
            event_ref: required(output, "eventRef", owned)?,
            schema_version,
            when,
        }),
        Some("artifact") => Ok(Output::Artifact {
            schema_ref,
            media_type: required(output, "mediaType", owned)?,
            schema_version,
            when,
        }),
        Some(_) => Err(Broken::new("is not `report`, `stream` or `artifact`").under("kind")),
    }
}

fn constraint(value: &Value) -> Read<Constraint> {
    let constraint = object(value)?;
    let rule = required(constraint, "rule", |value| match string(value)? {
        "atLeastOne" => Ok(Rule::AtLeastOne),
        "exactlyOne" => Ok(Rule::ExactlyOne),
        "atMostOne" => Ok(Rule::AtMostOne),
        "requires" => Ok(Rule::Requires),
        "forbids" => Ok(Rule::Forbids),
        _ => Err(Broken::new("is no constraint rule")),
    })?;
    let (names, when, targets) = match rule {
        Rule::AtLeastOne | Rule::ExactlyOne | Rule::AtMostOne => (
            required(constraint, "names", |value| each(value, owned))?,
            None,
            Vec::new(),
        ),
        Rule::Requires | Rule::Forbids => {
            let when = required(constraint, "if", |value| {
                let when = object(value)?;
                Ok(When {
                    name: required(when, "name", owned)?,
                    values: items(when, "in", listed)?,
                })
            })?;
            let key = if rule == Rule::Requires {
                "require"
            } else {
                "forbid"
            };
            let targets = required(constraint, key, |value| each(value, owned))?;
            (Vec::new(), Some(when), targets)
        }
    };
    Ok(Constraint {
        rule,
        names,
        when,
        targets,
        code: optional(constraint, "code", owned)?,
        help: optional(constraint, "help", owned)?,
        extensions: extensions(constraint),
    })
}

fn validator(value: &Value) -> Read<Validator> {
    let validator = object(value)?;
    Ok(Validator {
        arguments: required(validator, "arguments", |value| each(value, owned))?,
        code: required(validator, "code", owned)?,
        description: required(validator, "description", owned)?,
        extensions: extensions(validator),
    })
}

/// The row of an `operation` document, and its validators, whose `rejects` the `schemas` document holds. `singleton` is
/// its collection's, `None` for a root operation.
fn operation(
    value: &Value,
    id: &str,
    singleton: Option<bool>,
    shared: &BTreeMap<&str, ArgRow>,
) -> Read<(Op, Vec<Validator>)> {
    let operation = object(value)?;
    required(operation, "operation", string)?;
    required(operation, "summary", string)?;
    let effect = required(operation, "effect", effect)?;
    let idempotency = optional(operation, "idempotency", idempotency)?;
    if effect != Effect::Read && idempotency.is_none() {
        return Err(Broken::new("is required").under("idempotency"));
    }
    let mut row = Op::of(effect, idempotency);
    row.effect_note = optional(operation, "effectNote", owned)?;
    row.plan_memory = optional(operation, "planMemory", |value| {
        Ok(PlanMemory {
            directory: optional(object(value)?, "directory", owned)?,
        })
    })?;
    row.on = optional(operation, "on", on)?;
    row.monitor = optional(operation, "async", |value| {
        required(object(value)?, "monitor", owned)
    })?;
    row.errors = items(operation, "errors", owned)?;
    row.outputs = required(operation, "outputs", |value| each(value, output))?;
    row.constraints = items(operation, "constraints", constraint)?;
    row.examples = required(operation, "examples", |value| each(value, kept))?;
    (row.max_bytes, row.batch) = required(operation, "input", |value| {
        let input = object(value)?;
        let max_bytes = required(input, "maxBytes", positive)?;
        let batch = if flag(input, "batch")? {
            Some(required(input, "maxItems", positive)?)
        } else {
            None
        };
        Ok((max_bytes, batch))
    })?;
    row.extensions = extensions(operation);
    let item = singleton == Some(false)
        && (matches!(id::split(id).1, "get" | "update" | "delete") || row.on == Some(On::Item));
    let arguments = items(operation, "arguments", |value| match value {
        Value::String(name) => named(name, shared, item),
        _ => argument(value),
    })?;
    row.arguments = arguments
        .into_iter()
        .map(|(name, argument)| (name.to_string(), argument))
        .collect();
    Ok((row, items(operation, "validators", validator)?))
}

/// What the `schemas` document of an operation adds to its row: the schemas its outputs reach, held once in the table
/// where they read alike, and the `rejects` of its validators. The derived ones (`Input`, `Where*`, `Include`) are
/// reached by no output.
fn answered(
    table: &mut Table,
    row: &mut Op,
    operation: &Value,
    validators: Vec<Validator>,
    answer: &Value,
) -> Read<()> {
    let answer = object(answer)?;
    let schemas = required(answer, "schemas", object)?;
    if let Some((name, _)) = schemas
        .iter()
        .find(|(_, schema)| !(schema.is_object() || schema.is_boolean()))
    {
        return Err(Broken::new("is not an object or a boolean")
            .under(name)
            .under("schemas"));
    }
    for name in reach(schemas, &output_refs(operation)) {
        let schema = &schemas[&name];
        match table.schemas.get(&name) {
            None => {
                table.schemas.insert(name, schema.clone());
            }
            Some(held) if held == schema => {}
            Some(_) => {
                row.schemas.insert(name, schema.clone());
            }
        }
    }
    let rejects = items(answer, "rejects", |value| each(value, kept))?;
    if rejects.len() != validators.len() {
        return Err(Broken::new("does not hold one list for each validator").under("rejects"));
    }
    row.validators = validators.into_iter().zip(rejects).collect();
    Ok(())
}

/// An error registry row without its reasons, and the reasons.
fn code_info(value: &'static Value) -> Read<(CodeInfo, Vec<ReasonInfo>)> {
    let row = object(value)?;
    let reasons = items(row, "reasons", |value| {
        let reason = object(value)?;
        Ok(ReasonInfo {
            reason: required(reason, "reason", string)?,
            meaning: required(reason, "meaning", string)?,
            fix: required(reason, "fix", string)?,
        })
    })?;
    let row = CodeInfo {
        code: required(row, "code", string)?,
        refused: required(row, "refused", boolean)?,
        retryable: required(row, "retryable", boolean)?,
        verdict: flag(row, "verdict")?,
        meaning: required(row, "meaning", string)?,
        fix: required(row, "fix", string)?,
        reasons: &[],
    };
    Ok((row, reasons))
}

fn warning_info(value: &'static Value) -> Read<WarningInfo> {
    let row = object(value)?;
    Ok(WarningInfo {
        code: required(row, "code", string)?,
        meaning: required(row, "meaning", string)?,
        fix: required(row, "fix", string)?,
    })
}

/// The table of the tree document, the rows of its shared arguments and its collection summaries.
type Tree<'v> = (Table, BTreeMap<&'v str, ArgRow>, Vec<&'v Object>);

fn tree(catalog: &Catalog) -> Read<Tree<'_>> {
    if catalog.tree.is_null() {
        return Err(Broken::new("is missing"));
    }
    let tree = object(&catalog.tree)?;
    let mut table = Table::new(
        &catalog.tool,
        &catalog.tool_version,
        required(tree, "level", level)?,
    )
    .surface(required(tree, "surface", string)?);
    let mut shared = BTreeMap::new();
    for (name, row) in items(tree, "arguments", argument)? {
        table = table.share(name);
        shared.insert(name, row);
    }
    table.groups = items(tree, "groups", group)?;
    table.verbs = items(tree, "verbs", verb)?;
    table.extensions = extensions(tree);
    Ok((table, shared, items(tree, "collections", object)?))
}

/// The guide ids of an L2 table: the ones the examples of `skills.get` show, in their order (the projection writes the
/// first two back), then every other one a collection names.
fn guides(catalog: &Catalog, table: &mut Table) {
    let shown = catalog
        .operations
        .get("skills.get")
        .and_then(|document| document["examples"].as_array())
        .into_iter()
        .flatten()
        .filter_map(|example| example["id"].as_str());
    let named = table
        .collections
        .iter()
        .flat_map(|(_, collection)| &collection.guides)
        .map(String::as_str);
    let mut ids: Vec<String> = Vec::new();
    for id in shown.chain(named) {
        if !ids.iter().any(|held| held == id) {
            ids.push(id.to_string());
        }
    }
    table.guides = ids;
}

/// The documents another program's `schema` operation answers, as [`Table::from_documents`] reads them. A tool keeps them
/// for as long as it runs (in a `LazyLock`): the registry rows of the table borrow from them.
#[derive(Debug)]
pub struct Documents {
    catalog: Catalog,
    /// The reasons of each error row, in the rows' order: a row borrows its list.
    reasons: OnceLock<Vec<Vec<ReasonInfo>>>,
}

impl Documents {
    /// The documents `catalog` holds ([`Catalog::from_answers`], [`Catalog::insert`]).
    pub fn new(catalog: Catalog) -> Documents {
        Documents {
            catalog,
            reasons: OnceLock::new(),
        }
    }
}

impl Table {
    /// The table of `documents` ([`Catalog::from_answers`], [`Catalog::insert`]): the `tree`, its
    /// `collection` documents, the `operation` documents with their `schemas` documents, and the `errors` and
    /// `warnings` registries. The tool's name and version are the catalog's.
    ///
    /// The table holds what clap does not say. [`Table::project`] reads it with the tool's own clap tree, which says the
    /// rest: the command words, the summaries, each argument's help, possible values, default and `cli` member. An
    /// argument the documents give and the tree does not have is a [`Problem`]. The documents state every constraint of
    /// their operations, so a relation the tree declares as well is the documents', with its `code` and `help`. They state
    /// each argument of their operations in full too, so a tool-wide [`Table::argument`] row says nothing of one.
    ///
    /// The rows of `schema` and `skills` are the crate's: their documents give only the examples' operation and guides.
    /// A `schemas` document may be left out where an operation has no validator; [`Table::schema`] then gives the
    /// schemas of its outputs. The caller adds its own operations with the table's methods, and a later
    /// [`Table::errors`] row replaces the served one of its code.
    ///
    /// # Errors
    /// [`Problem::Document`] for a document that breaks its schema.
    pub fn from_documents(documents: &'static Documents) -> Result<Table, Problem> {
        let catalog = &documents.catalog;
        let (mut table, shared, summaries) =
            tree(catalog).map_err(|broken| broken.of("tree", ""))?;
        for (at, summary) in summaries.into_iter().enumerate() {
            let in_tree =
                |broken: Broken, name: &str| broken.under(at).under("collections").of("tree", name);
            let name =
                required(summary, "collection", string).map_err(|broken| in_tree(broken, ""))?;
            let row = match catalog.collections.get(name) {
                // The crate supplies `skills`: the table only places it.
                _ if name == "skills" => Collection::new(),
                Some(document) => object(document)
                    .and_then(collection)
                    .map_err(|broken| broken.of("collection", name))?,
                None => collection(summary).map_err(|broken| in_tree(broken, name))?,
            };
            table = table.collection(name, row);
        }
        for (id, document) in &catalog.operations {
            if super::BUILTIN.contains(&id.as_str()) {
                // The crate writes this row, and takes a shared argument it names as the tool's.
                let arguments = document["arguments"].as_array().into_iter().flatten();
                for name in arguments.filter_map(Value::as_str) {
                    if let Some(row) = shared.get(name) {
                        table = table.argument(name, row.clone());
                    }
                }
                continue;
            }
            let singleton = id::split(id).0.and_then(|name| {
                table
                    .collections
                    .iter()
                    .find(|(held, _)| held == name)
                    .map(|(_, collection)| collection.singleton)
            });
            let (mut row, validators) = operation(document, id, singleton, &shared)
                .map_err(|broken| broken.of("operation", id))?;
            match catalog.schemas.get(id) {
                Some(answer) => answered(&mut table, &mut row, document, validators, answer),
                None if validators.is_empty() => Ok(()),
                None => Err(Broken::new(
                    "is missing, and it holds the `rejects` of the validators",
                )),
            }
            .map_err(|broken| broken.of("schemas", id))?;
            table.stated.insert(id.clone());
            table = table.op(id.as_str(), row);
        }
        let (mut errors, reasons): (Vec<CodeInfo>, Vec<Vec<ReasonInfo>>) = catalog
            .errors
            .iter()
            .enumerate()
            .map(|(at, row)| code_info(row).map_err(|broken| broken.under(at).under("errors")))
            .collect::<Read<Vec<_>>>()
            .map_err(|broken| broken.of("errors", ""))?
            .into_iter()
            .unzip();
        // The documents do not change, so the lists an earlier call kept are these.
        for (row, reasons) in errors
            .iter_mut()
            .zip(documents.reasons.get_or_init(|| reasons))
        {
            row.reasons = reasons;
        }
        let warnings = catalog
            .warnings
            .iter()
            .enumerate()
            .map(|(at, row)| warning_info(row).map_err(|broken| broken.under(at).under("warnings")))
            .collect::<Read<Vec<_>>>()
            .map_err(|broken| broken.of("warnings", ""))?;
        table.schema_example = catalog
            .operations
            .get("schema")
            .and_then(|document| document["examples"].as_array())
            .into_iter()
            .flatten()
            .filter(|example| example.get("schemas").is_none())
            .find_map(|example| example["operation"].as_str())
            .map(str::to_string);
        if table.level == Level::L2 {
            guides(catalog, &mut table);
        }
        Ok(table.errors(errors).warnings(warnings))
    }
}
