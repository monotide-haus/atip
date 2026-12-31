//! [`Table::project`]: the clap tree and the table, read into the documents of the CLI catalog and the [`Catalog`].

use std::collections::{BTreeMap, BTreeSet};

use clap::{Arg, Command};
use serde_json::{Map, Value, json};

use crate::catalog::{
    Catalog, implied_codes, is_required, name_of, name_of_ref, reserved_argument, schema_refs,
};
use crate::constraint::clap_constraints;
use crate::doc::{
    Argument, ArgumentItem, Binding, CollectionDoc, Constraint, Effect, InputDoc, Level, On,
    OperationDoc, Output, SchemasDoc, TreeDoc, TreeEntry, Validator, errors_doc, schema_ref,
    warnings_doc,
};
use crate::error::find_code;
use crate::id;
use crate::idempotency::reconciliation_problem;
use crate::input::{full_arguments, reserved_in};

use super::arg::{self, Rows};
use super::builtin::{schema_row, skills_get_row, skills_list_row};
use super::walk::{Tree, nodes};
use super::{BUILTIN, Collection, Op, Problem, Projection, Table};

fn table_problem(operation: &str, message: impl Into<String>) -> Problem {
    Problem::Table {
        operation: operation.to_string(),
        message: message.into(),
    }
}

fn unsupported(operation: &str, shape: impl Into<String>) -> Problem {
    Problem::Unsupported {
        operation: operation.to_string(),
        argument: None,
        shape: shape.into(),
    }
}

impl Table {
    /// Projects the clap tree `root` and this table onto the documents of the CLI catalog and the [`Catalog`] built from
    /// them. `root` is the tool's whole command, with [`schema_command`](super::schema_command) (and at L2
    /// [`skills_command`](super::skills_command)) among its subcommands; it is cloned and built once.
    ///
    /// # Errors
    /// A tree or table the catalog cannot say is a [`Problem`].
    pub fn project(&self, root: &Command) -> Result<Projection, Problem> {
        project(self, root)
    }
}

/// Where an operation stands in its collection (ATIP-0018 1.2, 1.5).
#[derive(Debug, Clone, Copy, Default)]
struct Scope {
    /// It acts on one item of a non-singleton collection.
    item: bool,
    /// Its collection has a `parent`.
    nested: bool,
    /// Its collection is a singleton.
    singleton: bool,
}

/// What the arguments of one operation came to.
struct Leaf {
    items: Vec<ArgumentItem>,
    /// The relations clap reports.
    constraints: Vec<Constraint>,
}

fn has_fields(row: &Op) -> bool {
    row.outputs.iter().any(|output| {
        matches!(
            output,
            Output::Report {
                fields: Some(_),
                ..
            }
        )
    })
}

/// Whether the projected argument has exactly the shape of the reserved argument of its name as the operation names it
/// (ATIP-0019 4.1, 5.1), help aside: without help of its own it is then named, not defined.
fn is_bare(argument: &Argument, item: bool) -> bool {
    let Some(reserved) = reserved_in(&argument.name, item, true) else {
        return false;
    };
    argument.value_type == reserved.value_type
        && argument.repeatable == reserved.repeatable
        && argument.required == reserved.required
        && argument.default.is_none()
        && argument.default_note.is_none()
        && argument.possible_values.is_empty()
        && argument.cli == reserved.cli
        && argument.extensions.is_empty()
        && argument.domain == reserved.domain
}

fn leaf(
    table: &Table,
    shared: &mut BTreeMap<String, Option<Argument>>,
    id: &str,
    cmd: &Command,
    row: &Op,
    item: bool,
) -> Result<Leaf, Problem> {
    let args: Vec<&Arg> = cmd
        .get_arguments()
        .filter(|arg| !arg::is_transport(arg))
        .collect();
    let mut positionals: Vec<&Arg> = args
        .iter()
        .copied()
        .filter(|arg| arg.is_positional())
        .collect();
    positionals.sort_by_key(|arg| arg.get_index().unwrap_or(usize::MAX));
    let fields_output = has_fields(row);
    let mut items = Vec::with_capacity(args.len());
    let mut seen: BTreeSet<String> = BTreeSet::new();
    let mut fields = false;
    for arg in &args {
        let name = arg::name_of(arg);
        let position = arg.is_positional().then(|| {
            let rank = positionals
                .iter()
                .position(|other| std::ptr::eq(*other, *arg))
                .unwrap_or_default();
            (
                u32::try_from(rank).unwrap_or(u32::MAX),
                rank + 1 == positionals.len(),
            )
        });
        let op = row.arguments.get(&name);
        // A row read from documents says all of its argument: a tool-wide row, another operation's shape, adds nothing.
        let tool = table
            .arguments
            .get(&name)
            .filter(|_| op.is_none() || !table.stated.contains(id));
        let rows = Rows { tool, op };
        if !seen.insert(name.clone()) {
            return Err(unsupported(id, format!("two arguments are named `{name}`")));
        }
        let projected = arg::project(id, arg, name, position, item, rows)?;
        let argument = projected.argument;
        if argument.name == "fields" && fields_output {
            fields = true;
            continue;
        }
        if projected.help_missing {
            if is_bare(&argument, item) {
                items.push(ArgumentItem::Named(argument.name));
                continue;
            }
            return Err(Problem::MissingText {
                operation: id.to_string(),
                what: format!("the help of `{}`", argument.name),
            });
        }
        match shared.get_mut(&argument.name) {
            Some(slot) => {
                if let Some(definition) = slot.as_ref() {
                    if *definition == argument {
                        items.push(ArgumentItem::Named(argument.name));
                    } else {
                        items.push(ArgumentItem::Defined(Box::new(argument)));
                    }
                } else {
                    items.push(ArgumentItem::Named(argument.name.clone()));
                    *slot = Some(argument);
                }
            }
            None => items.push(ArgumentItem::Defined(Box::new(argument))),
        }
    }
    if fields_output && !fields {
        return Err(table_problem(
            id,
            "an output declares `fields`, so the operation takes `--fields`, and its command has no such argument",
        ));
    }
    let constraints = clap_constraints(cmd, &|arg| {
        (!arg::is_transport(arg)).then(|| arg::name_of(arg))
    })
    .map_err(|shape| unsupported(id, shape))?;
    Ok(Leaf { items, constraints })
}

/// The text of `cmd`'s `about`.
fn summary(id: &str, cmd: &Command) -> Result<String, Problem> {
    match cmd.get_about().map(ToString::to_string) {
        Some(text) if !text.trim().is_empty() => Ok(text),
        _ => Err(Problem::MissingText {
            operation: id.to_string(),
            what: "the summary (the command's `about`)".to_string(),
        }),
    }
}

/// Whether two constraints state one relation (ATIP-0023 1.1, 2 rule 5): the same rule over the same arguments.
fn same_relation(a: &Constraint, b: &Constraint) -> bool {
    fn set(names: &[String]) -> BTreeSet<&str> {
        names.iter().map(String::as_str).collect()
    }
    a.rule == b.rule
        && set(&a.names) == set(&b.names)
        && a.when == b.when
        && set(&a.targets) == set(&b.targets)
}

/// What is wrong with the input document `document` an `examples` or `rejects` entry holds, which must be complete, valid
/// and judged by no constraint broken: its keys are arguments, the required ones are there, no constraint is broken.
fn document_problem(
    document: &Value,
    names: &BTreeSet<&str>,
    required: &[&str],
    declared: &[Argument],
    constraints: &[Constraint],
) -> Option<String> {
    let Some(document) = document.as_object() else {
        return Some("is not a JSON object".to_string());
    };
    if let Some(key) = document.keys().find(|key| !names.contains(key.as_str())) {
        return Some(format!(
            "has the key `{key}`, which is no argument of the operation"
        ));
    }
    if let Some(name) = required.iter().find(|name| !document.contains_key(**name)) {
        return Some(format!("lacks the required argument `{name}`"));
    }
    constraints
        .iter()
        .find(|constraint| constraint.is_broken(declared, document))
        .map(|constraint| {
            format!(
                "breaks the constraint {}",
                serde_json::to_string(constraint).unwrap_or_default()
            )
        })
}

/// One operation's documents: the typed `operation` document, the same as JSON, and its `schemas` answer.
struct Projected {
    doc: OperationDoc,
    value: Value,
    schemas: SchemasDoc,
}

struct OperationContext<'a> {
    table: &'a Table,
    catalog: &'a Catalog,
    id: &'a str,
    summary: String,
    row: &'a Op,
    leaf: Leaf,
    shared: &'a [Argument],
    scope: Scope,
}

fn validate_operation_basics(id: &str, row: &Op) -> Result<InputDoc, Problem> {
    let problem = |message: String| table_problem(id, message);
    if row.idempotency.is_some() != (row.effect != Effect::Read) {
        return Err(problem(
            "`idempotency` is present exactly for a `write` or `destructive` operation (ATIP-0022 5.1)"
                .to_string(),
        ));
    }
    if row.outputs.is_empty() {
        return Err(problem(
            "an operation has an output (ATIP-0022 5.1)".to_string(),
        ));
    }
    let streams = row
        .outputs
        .iter()
        .filter(|output| matches!(output, Output::Stream { .. }))
        .count();
    if streams > 1 {
        return Err(problem(
            "an operation has at most one stream output (ATIP-0022 5.3)".to_string(),
        ));
    }
    let batch_output = row
        .outputs
        .iter()
        .any(|output| matches!(output, Output::Report { batch: true, .. }));
    if row.batch.is_some() != batch_output {
        return Err(problem(
            "an operation has a batch output exactly when it accepts a batch (ATIP-0047 3)"
                .to_string(),
        ));
    }
    if row.batch.is_some() && row.effect == Effect::Destructive {
        return Err(problem(
            "a destructive operation accepts no batch (ATIP-0047 2.1)".to_string(),
        ));
    }
    if row.max_bytes == 0 {
        return Err(problem("`input.maxBytes` is positive".to_string()));
    }
    Ok(InputDoc {
        max_bytes: row.max_bytes,
        batch: row.batch.is_some(),
        max_items: row.batch,
    })
}

fn validate_scope_and_constraints(
    table: &Table,
    id: &str,
    row: &Op,
    scope: Scope,
    names: &BTreeSet<&str>,
    clap_rules: Vec<Constraint>,
) -> Result<Vec<Constraint>, Problem> {
    let problem = |message: String| table_problem(id, message);
    if scope.item && !names.contains("id") {
        return Err(problem(
            "an operation on an item takes the reserved argument `id` (ATIP-0018 1.5)".to_string(),
        ));
    }
    if scope.singleton && names.contains("id") {
        return Err(problem(
            "an operation of a singleton takes no `id` (ATIP-0018 1.2)".to_string(),
        ));
    }
    if scope.nested && !names.contains("parent") {
        return Err(problem("every operation of a collection with a `parent` takes the reserved argument `parent` (ATIP-0018 1.2)".to_string()));
    }
    if !scope.nested && names.contains("parent") {
        return Err(problem(
            "only an operation of a collection with a `parent` takes `parent` (ATIP-0018 1.2)"
                .to_string(),
        ));
    }
    if let Some(name) = row
        .arguments
        .keys()
        .find(|name| !names.contains(name.as_str()))
    {
        return Err(problem(format!(
            "the table has a row for the argument `{name}`, which the command does not have"
        )));
    }
    // A row read from documents states every relation of its operation: one clap reports too is the row's, with its
    // `code` and `help`. Any other row states only what clap cannot report.
    let stated = table.stated.contains(id);
    let (mut constraints, added) = if stated {
        (row.constraints.clone(), clap_rules)
    } else {
        (clap_rules, row.constraints.clone())
    };
    for constraint in added {
        if !constraints
            .iter()
            .any(|held| same_relation(held, &constraint))
        {
            constraints.push(constraint);
        } else if !stated {
            return Err(problem(format!(
                "the relation {} is stated twice: clap reports it already, or the table repeats it (ATIP-0023 2 rule 5)",
                serde_json::to_string(&constraint).unwrap_or_default()
            )));
        }
    }
    for constraint in &constraints {
        let members = constraint.members();
        if let Some(name) = members.iter().find(|name| !names.contains(**name)) {
            return Err(problem(format!(
                "a constraint names `{name}`, which is no argument of the operation"
            )));
        }
        let enough = if constraint.when.is_some() {
            !constraint.targets.is_empty()
        } else {
            constraint.names.len() >= 2
        };
        if !enough {
            return Err(problem(format!(
                "the constraint {} names too few arguments",
                serde_json::to_string(constraint).unwrap_or_default()
            )));
        }
    }
    Ok(constraints)
}

struct ValidatedExamples {
    validators: Vec<Validator>,
    rejects: Vec<Vec<Map<String, Value>>>,
    examples: Vec<Map<String, Value>>,
}

fn validate_validators_and_examples(
    id: &str,
    row: &Op,
    names: &BTreeSet<&str>,
    required: &[&str],
    declared: &[Argument],
    constraints: &[Constraint],
) -> Result<ValidatedExamples, Problem> {
    let problem = |message: String| table_problem(id, message);
    let mut validators: Vec<Validator> = Vec::with_capacity(row.validators.len());
    let mut rejects: Vec<Vec<Map<String, Value>>> = Vec::with_capacity(row.validators.len());
    for (validator, documents) in &row.validators {
        if let Some(name) = validator
            .arguments
            .iter()
            .find(|name| !names.contains(name.as_str()))
        {
            return Err(problem(format!(
                "a validator names `{name}`, which is no argument of the operation"
            )));
        }
        if documents.is_empty() {
            return Err(problem(format!(
                "the validator on {:?} has no `rejects` (ATIP-0023 1.1)",
                validator.arguments
            )));
        }
        let mut list = Vec::with_capacity(documents.len());
        for document in documents {
            if let Some(why) = document_problem(document, names, required, declared, constraints) {
                return Err(problem(format!(
                    "a `rejects` document of the validator {:?} {why}",
                    validator.arguments
                )));
            }
            if row.examples.contains(document) {
                return Err(problem(format!(
                    "a `rejects` document of the validator {:?} is also an example",
                    validator.arguments
                )));
            }
            if let Value::Object(map) = document {
                list.push(map.clone());
            }
        }
        validators.push(validator.clone());
        rejects.push(list);
    }
    if row.examples.is_empty() {
        return Err(problem(
            "an operation has an example (ATIP-0022 5.1)".to_string(),
        ));
    }
    let mut examples = Vec::with_capacity(row.examples.len());
    for example in &row.examples {
        if let Some(why) = document_problem(example, names, required, declared, constraints) {
            return Err(problem(format!("the example {example} {why}")));
        }
        if let Value::Object(map) = example {
            examples.push(map.clone());
        }
    }
    Ok(ValidatedExamples {
        validators,
        rejects,
        examples,
    })
}

fn collect_operation_schemas(
    table: &Table,
    catalog: &Catalog,
    id: &str,
    row: &Op,
    probe: &Value,
) -> Result<Map<String, Value>, Problem> {
    let problem = |message: String| table_problem(id, message);
    // The schemas the catalog derives (the query schemas and `Input`), then the ones the outputs reach: the operation's
    // own win over the tool's.
    let derived = catalog.operation_schemas(probe);
    let mut roots: Vec<String> = Vec::new();
    for output in &row.outputs {
        let (schema_ref, event_ref) = match output {
            Output::Report { schema_ref, .. } | Output::Artifact { schema_ref, .. } => {
                (schema_ref, None)
            }
            Output::Stream {
                schema_ref,
                event_ref,
                ..
            } => (schema_ref, Some(event_ref)),
        };
        for reference in std::iter::once(schema_ref).chain(event_ref) {
            if !reference.starts_with("#/schemas/") {
                return Err(problem(format!(
                    "the reference `{reference}` is not `#/schemas/<Name>` (ATIP-0022 5.3)"
                )));
            }
            roots.push(name_of_ref(reference).to_string());
        }
    }
    let lookup = |name: &str| row.schemas.get(name).or_else(|| table.schemas.get(name));
    let mut reached: BTreeSet<String> = BTreeSet::new();
    let mut todo = roots;
    while let Some(name) = todo.pop() {
        if name == "Input" || derived.contains_key(&name) {
            return Err(problem(format!(
                "`{name}` is a schema the catalog derives: no output or schema refers to it by name, and the table holds none of that name (ATIP-0022 7 rule 2)"
            )));
        }
        let Some(schema) = lookup(&name) else {
            return Err(problem(format!(
                "`#/schemas/{name}` is referred to and no schema of that name is in the table"
            )));
        };
        if !reached.contains(&name) {
            todo.extend(schema_refs(schema));
            reached.insert(name);
        }
    }
    if let Some(name) = row
        .schemas
        .keys()
        .find(|name| !reached.contains(name.as_str()))
    {
        return Err(problem(format!(
            "the schema `{name}` of the operation is reached by none of its outputs"
        )));
    }
    let mut schemas = derived;
    for name in &reached {
        if let Some(schema) = lookup(name) {
            schemas.insert(name.clone(), schema.clone());
        }
    }
    Ok(schemas)
}

fn operation(ctx: OperationContext<'_>) -> Result<Projected, Problem> {
    let OperationContext {
        table,
        catalog,
        id,
        summary,
        row,
        leaf,
        shared,
        scope,
    } = ctx;
    let problem = |message: String| table_problem(id, message);
    let input = validate_operation_basics(id, row)?;
    let Leaf {
        items,
        constraints: clap_rules,
    } = leaf;
    // The full argument set and the codes it implies, as the catalog derives them (ATIP-0022 7, 5.2).
    let mut probe = json!({
        "operation": id,
        "arguments": serde_json::to_value(&items).expect("arguments serialize"),
        "outputs": serde_json::to_value(&row.outputs).expect("outputs serialize"),
        "input": { "batch": input.batch },
    });
    if let Some(on) = row.on {
        probe["on"] = json!(on.as_str());
    }
    let full = catalog.full_arguments(&probe);
    let declared = full_arguments(&items, &row.outputs, shared, scope.item, true);
    let implied = implied_codes(&probe, &full);
    let names: BTreeSet<&str> = full.iter().map(name_of).collect();
    let required: Vec<&str> = full
        .iter()
        .filter(|argument| is_required(argument))
        .map(name_of)
        .collect();
    let constraints = validate_scope_and_constraints(table, id, row, scope, &names, clap_rules)?;
    let errors: Vec<String> = row
        .errors
        .iter()
        .filter(|code| !implied.contains(&code.as_str()))
        .cloned()
        .collect();
    for code in &errors {
        if find_code(&table.errors, code).is_none() {
            return Err(problem(format!(
                "the error `{code}` is in no row of the tool's error registry"
            )));
        }
    }
    let resolves = |code: &str| implied.contains(&code) || errors.iter().any(|held| held == code);
    for code in constraints
        .iter()
        .filter_map(|constraint| constraint.code.as_deref())
        .chain(
            row.validators
                .iter()
                .map(|(validator, _)| validator.code.as_str()),
        )
    {
        if !resolves(code) {
            return Err(problem(format!(
                "the code `{code}` of a constraint or validator is in the operation's `errors` and is not implied"
            )));
        }
    }
    let ValidatedExamples {
        validators,
        rejects,
        examples,
    } = validate_validators_and_examples(id, row, &names, &required, &declared, &constraints)?;
    let schemas = collect_operation_schemas(table, catalog, id, row, &probe)?;
    let doc = OperationDoc {
        operation: id.to_string(),
        summary,
        effect: row.effect,
        on: row.on,
        idempotency: row.idempotency,
        effect_note: row.effect_note.clone(),
        plan_memory: row.plan_memory.clone(),
        monitor: row.monitor.clone(),
        arguments: items,
        constraints,
        validators,
        errors,
        outputs: row.outputs.clone(),
        input,
        examples,
        extensions: row.extensions.clone(),
    };
    let value = serde_json::to_value(&doc).expect("an operation serializes");
    if let Some(message) = reconciliation_problem(&value, &full) {
        return Err(problem(message));
    }
    Ok(Projected {
        doc,
        value,
        schemas: SchemasDoc {
            operation: id.to_string(),
            schemas,
            rejects,
        },
    })
}

/// The collections in declared order, the crate's `skills` placed: where the table names it, else last at L2.
fn declared_collections(table: &Table) -> Result<Vec<(&str, &Collection)>, Problem> {
    static SKILLS: Collection = Collection {
        parent: None,
        singleton: false,
        singular: None,
        item: None,
        query: None,
        guides: Vec::new(),
        extensions: BTreeMap::new(),
    };
    let mut order: Vec<(&str, &Collection)> = Vec::with_capacity(table.collections.len() + 1);
    for (name, collection) in &table.collections {
        if name == "skills" {
            if table.level == Level::L1 {
                return Err(table_problem(
                    name,
                    "`skills` is the guide collection of an L2 tool (ATIP-0018 1.3 R5, ATIP-0046 1)",
                ));
            }
            if *collection != SKILLS {
                return Err(table_problem(
                    name,
                    "the crate supplies the collection `skills`: the table only places it, with `Collection::new()` (ATIP-0018 1.3 R5)",
                ));
            }
            order.push((name, &SKILLS));
            continue;
        }
        if let Some(parent_name) = &collection.parent {
            let Some((_, parent)) = order.iter().find(|(held, _)| *held == parent_name.as_str())
            else {
                return Err(table_problem(
                    name,
                    format!("its parent `{parent_name}` is declared before it (ATIP-0022 3.1)"),
                ));
            };
            if parent.parent.is_some() || parent.singleton || parent_name == "skills" {
                return Err(table_problem(
                    name,
                    format!(
                        "its parent `{parent_name}` has no parent, is no singleton and is not `skills` (ATIP-0018 1.2)"
                    ),
                ));
            }
        }
        if let Some(item) = &collection.item
            && !table.schemas.contains_key(item)
            && !table.operations.iter().any(|(id, row)| {
                id::split(id).0 == Some(name.as_str()) && row.schemas.contains_key(item)
            })
        {
            return Err(table_problem(
                name,
                format!(
                    "the item schema `{item}` is in no schema of the table or of the collection's operations (ATIP-0022 4.1)"
                ),
            ));
        }
        order.push((name, collection));
    }
    if table.level == Level::L2 && !order.iter().any(|(name, _)| *name == "skills") {
        order.push(("skills", &SKILLS));
    }
    for (name, collection) in &order {
        for relation in collection.query.iter().flat_map(|query| &query.relations) {
            if !order.iter().any(|(held, _)| *held == relation.collection) {
                return Err(table_problem(
                    name,
                    format!(
                        "the relation `{}` names `{}`, which is no collection of the tool (ATIP-0032 2)",
                        relation.name, relation.collection
                    ),
                ));
            }
        }
    }
    Ok(order)
}

/// The groups name collections of the tool, each collection in one group at most, and each group once (ATIP-0022 3.1).
fn declared_groups(table: &Table, order: &[(&str, &Collection)]) -> Result<(), Problem> {
    let mut names = BTreeSet::new();
    let mut grouped = BTreeSet::new();
    for group in &table.groups {
        let name = group.group.as_str();
        if !id::is_word(name) || group.summary.is_empty() || group.collections.is_empty() {
            return Err(table_problem(
                name,
                "a group is a kebab-case word with a summary and at least one collection (ATIP-0022 3.1)",
            ));
        }
        if !names.insert(name) {
            return Err(table_problem(name, "the table declares the group twice"));
        }
        for collection in &group.collections {
            if !order.iter().any(|(held, _)| held == collection) {
                return Err(table_problem(
                    name,
                    format!("the group names `{collection}`, which is no collection of the tool"),
                ));
            }
            if !grouped.insert(collection) {
                return Err(table_problem(
                    name,
                    format!("the collection `{collection}` is in a group already"),
                ));
            }
        }
    }
    Ok(())
}

/// Each guide of a collection is one `skills.list` lists (`Table::guides`, at L2), named once.
fn declared_guides(table: &Table, order: &[(&str, &Collection)]) -> Result<(), Problem> {
    for (name, collection) in order {
        for (at, guide) in collection.guides.iter().enumerate() {
            if table.level == Level::L1 || !table.guides.contains(guide) {
                return Err(table_problem(
                    name,
                    format!("the guide `{guide}` is none `skills.list` lists (`Table::guides`)"),
                ));
            }
            if collection.guides[..at].contains(guide) {
                return Err(table_problem(
                    name,
                    format!("the collection names the guide `{guide}` twice"),
                ));
            }
        }
    }
    Ok(())
}

/// The scope of the operation `id`, which must be a root operation, a standard verb, or an action with `on`.
fn scope_of(
    id: &str,
    row: &Op,
    collection: Option<&Collection>,
    children: &[&str],
) -> Result<Scope, Problem> {
    let (named, verb) = id::split(id);
    let Some(collection) = collection else {
        if row.on.is_some() {
            return Err(table_problem(
                id,
                "a root operation has no `on` (ATIP-0018 1.5)",
            ));
        }
        return Ok(Scope::default());
    };
    let standard = id::is_standard_verb(verb);
    if standard == row.on.is_some() {
        return Err(table_problem(
            id,
            "an action on a collection declares `on`, and a standard verb does not (ATIP-0018 1.5)",
        ));
    }
    if collection.singleton
        && (matches!(verb, "list" | "create" | "delete") || row.on == Some(On::Item))
    {
        return Err(table_problem(
            id,
            "a singleton offers `get`, `update` and actions on the collection (ATIP-0018 1.2)",
        ));
    }
    if row.on == Some(On::Item) && children.contains(&verb) {
        return Err(table_problem(
            id,
            format!(
                "an action on an item has the name of a child collection of `{}` (ATIP-0018 1.3 R3)",
                named.unwrap_or_default()
            ),
        ));
    }
    Ok(Scope {
        item: !collection.singleton
            && (matches!(verb, "get" | "update" | "delete") || row.on == Some(On::Item)),
        nested: collection.parent.is_some(),
        singleton: collection.singleton,
    })
}

fn validate_reserved_names(
    table: &Table,
    tree: &Tree<'_>,
    ids: &BTreeSet<&str>,
) -> Result<(), Problem> {
    // The reserved names (ATIP-0018 1.3 R5) and the crate's operations.
    if let Some((name, _)) = tree.collections.iter().find(|(name, _)| name == "schema") {
        return Err(unsupported(
            name,
            "`schema` is the root self-description operation, never a collection (ATIP-0018 1.3 R5)",
        ));
    }
    if tree.collections.iter().any(|(name, _)| name == "atip") || ids.contains("atip") {
        return Err(unsupported(
            "atip",
            "`atip` is no collection and no root operation: the components `atip.*` of the derived OpenAPI document are the contract's (ATIP-0052 1.1 item 5)",
        ));
    }
    if ids.contains("skills") {
        return Err(unsupported(
            "skills",
            "`skills` is the guide collection, never a root operation (ATIP-0018 1.3 R5)",
        ));
    }
    let skills_ops: Vec<&str> = ids
        .iter()
        .copied()
        .filter(|id| id::split(id).0 == Some("skills"))
        .collect();
    match table.level {
        Level::L1 if !skills_ops.is_empty() => {
            return Err(unsupported(
                "skills",
                "`skills` is the guide collection of an L2 tool (ATIP-0018 1.3 R5, ATIP-0046 1)",
            ));
        }
        Level::L2 if skills_ops != ["skills.get", "skills.list"] => {
            return Err(table_problem(
                "skills",
                "an L2 tree has the collection `skills` with `get` and `list` and nothing else: add `project::skills_command()` (ATIP-0018 1.3 R5, ATIP-0046 1)",
            ));
        }
        _ => {}
    }
    for reserved in BUILTIN {
        if table.operations.contains_key(reserved) {
            return Err(table_problem(
                reserved,
                "the crate supplies this operation: the table has no row for it (ATIP-0022 1, ATIP-0046 1)",
            ));
        }
    }
    if !ids.contains("schema") {
        return Err(table_problem(
            "schema",
            "the tree has no `schema` command: add `project::schema_command()` (ATIP-0022 1)",
        ));
    }
    Ok(())
}

struct ValidatedCollections<'a> {
    order: Vec<(&'a str, &'a Collection)>,
    command_of: BTreeMap<&'a str, &'a Command>,
}

fn validate_collections<'a>(
    table: &'a Table,
    tree: &'a Tree<'a>,
) -> Result<ValidatedCollections<'a>, Problem> {
    let order = declared_collections(table)?;
    declared_groups(table, &order)?;
    declared_guides(table, &order)?;
    let command_of: BTreeMap<&str, &Command> = tree
        .collections
        .iter()
        .map(|(name, cmd)| (name.as_str(), *cmd))
        .collect();
    if let Some((name, _)) = tree
        .collections
        .iter()
        .find(|(name, _)| !order.iter().any(|(held, _)| held == name))
    {
        return Err(table_problem(
            name,
            "the collection has no row in the table (`Table::collection`)",
        ));
    }
    if let Some((name, _)) = order
        .iter()
        .find(|(name, _)| !command_of.contains_key(name))
    {
        return Err(table_problem(
            name,
            "the table has a row for a collection the command tree does not have",
        ));
    }
    for (name, cmd) in &tree.collections {
        if let Some(arg) = cmd
            .get_arguments()
            .find(|arg| !arg::is_transport(arg) && !arg.is_global_set())
        {
            return Err(unsupported(
                name,
                format!(
                    "a collection takes no argument of its own, and has `{}` (ATIP-0018 1.2)",
                    arg::name_of(arg)
                ),
            ));
        }
    }
    Ok(ValidatedCollections { order, command_of })
}

fn build_builtin_rows(
    table: &Table,
    ids: &BTreeSet<&str>,
    order: &[(&str, &Collection)],
) -> Result<(Op, Option<(Op, Op)>), Problem> {
    let Some(example) = table
        .schema_example
        .as_deref()
        .filter(|id| ids.contains(id))
    else {
        return Err(table_problem(
            "schema",
            "`Table::schema_example` names an operation of the tool, for the examples of `schema`",
        ));
    };
    let example_collection = id::split(example)
        .0
        .or_else(|| order.first().map(|(name, _)| *name));
    let schema_op = schema_row(example, example_collection);
    let skills_ops = if table.level == Level::L2 {
        let Some(first) = table.guides.first() else {
            return Err(table_problem(
                "skills.get",
                "`Table::guides` names the tool's guides, for the examples of `skills.get` (ATIP-0046 1)",
            ));
        };
        if let Some(bad) = table
            .guides
            .iter()
            .find(|guide| !id::is_word(guide) || guide.len() > 64)
        {
            return Err(table_problem(
                "skills.get",
                format!(
                    "the guide id `{bad}` is not kebab-case of at most 64 characters (ATIP-0046 1.1)"
                ),
            ));
        }
        let second = table.guides.get(1).unwrap_or(first);
        Some((skills_get_row(first, second), skills_list_row()))
    } else {
        None
    };
    Ok((schema_op, skills_ops))
}

struct SharedArguments {
    order: Vec<String>,
    map: BTreeMap<String, Option<Argument>>,
}

fn collect_shared_arguments(table: &Table, root: &Command) -> Result<SharedArguments, Problem> {
    let mut shared: BTreeMap<String, Option<Argument>> = BTreeMap::new();
    let mut shared_order: Vec<String> = Vec::new();
    for arg in root.get_arguments().filter(|arg| !arg::is_transport(arg)) {
        if !arg.is_global_set() {
            return Err(unsupported(
                "",
                format!(
                    "the root command has the argument `{}`, which is not global: an argument is an operation's, or global to every one",
                    arg::name_of(arg)
                ),
            ));
        }
        shared_order.push(arg::name_of(arg));
    }
    for name in &table.share {
        if !shared_order.contains(name) {
            shared_order.push(name.clone());
        }
    }
    for name in &shared_order {
        if reserved_argument(name).is_some() {
            return Err(table_problem(
                "",
                format!("`{name}` is a reserved argument: it is not shared (ATIP-0019 4.1)"),
            ));
        }
        shared.insert(name.clone(), None);
    }
    Ok(SharedArguments {
        order: shared_order,
        map: shared,
    })
}

fn build_tree_doc(
    table: &Table,
    tree: &Tree<'_>,
    rows: &BTreeMap<&str, &Op>,
    order: &[(&str, &Collection)],
    command_of: &BTreeMap<&str, &Command>,
    tree_arguments: Vec<Argument>,
) -> Result<TreeDoc, Problem> {
    let mut entries: Vec<TreeEntry> = Vec::with_capacity(tree.operations.len());
    for node in &tree.operations {
        let row = rows[node.id.as_str()];
        entries.push(TreeEntry {
            operation: node.id.clone(),
            summary: summary(&node.id, node.cmd)?,
            effect: row.effect,
            on: row.on,
        });
    }
    let mut collections: Vec<CollectionDoc> = Vec::with_capacity(order.len());
    for (name, collection) in order {
        collections.push(CollectionDoc {
            collection: (*name).to_string(),
            summary: summary(name, command_of[name])?,
            parent: collection.parent.clone(),
            singleton: collection.singleton,
            singular: collection.singular.clone(),
            item: collection.item.as_deref().map(schema_ref),
            query: collection.query.clone(),
            guides: collection.guides.clone(),
            operations: entries
                .iter()
                .filter(|entry| id::split(&entry.operation).0 == Some(*name))
                .cloned()
                .collect(),
            extensions: collection.extensions.clone(),
        });
    }
    Ok(TreeDoc {
        binding: Binding::Cli,
        level: table.level,
        surface: table.surface.clone(),
        arguments: tree_arguments,
        collections,
        groups: table.groups.clone(),
        verbs: table.verbs.clone(),
        query: None,
        operations: entries,
        extensions: table.extensions.clone(),
    })
}

fn collect_scopes<'a>(
    tree: &'a Tree<'a>,
    rows: &BTreeMap<&str, &Op>,
    order: &[(&str, &Collection)],
) -> Result<BTreeMap<&'a str, Scope>, Problem> {
    let collection_of = |id: &str| -> Option<&Collection> {
        let name = id::split(id).0?;
        order
            .iter()
            .find(|(held, _)| *held == name)
            .map(|(_, collection)| *collection)
    };
    let mut scopes: BTreeMap<&str, Scope> = BTreeMap::new();
    for node in &tree.operations {
        let collection = collection_of(&node.id);
        let named = id::split(&node.id).0;
        let children: Vec<&str> = order
            .iter()
            .filter(|(_, child)| {
                child
                    .parent
                    .as_deref()
                    .is_some_and(|parent| Some(parent) == named)
            })
            .map(|(name, _)| *name)
            .collect();
        scopes.insert(
            &node.id,
            scope_of(&node.id, rows[node.id.as_str()], collection, &children)?,
        );
    }
    Ok(scopes)
}

fn project_operations(
    table: &Table,
    tree: &Tree<'_>,
    tree_doc: &TreeDoc,
    rows: &BTreeMap<&str, &Op>,
    scopes: &BTreeMap<&str, Scope>,
    leaf_of: &mut BTreeMap<&str, Leaf>,
    catalog: &mut Catalog,
) -> Result<(Vec<OperationDoc>, Vec<SchemasDoc>), Problem> {
    let mut operations = Vec::with_capacity(tree.operations.len());
    let mut schemas = Vec::with_capacity(tree.operations.len());
    for (node, entry) in tree.operations.iter().zip(&tree_doc.operations) {
        let Some(leaf) = leaf_of.remove(node.id.as_str()) else {
            continue;
        };
        let Projected {
            doc,
            value,
            schemas: answer,
        } = operation(OperationContext {
            table,
            catalog,
            id: &node.id,
            summary: entry.summary.clone(),
            row: rows[node.id.as_str()],
            leaf,
            shared: &tree_doc.arguments,
            scope: scopes[node.id.as_str()],
        })?;
        catalog.insert(value);
        catalog.insert(serde_json::to_value(&answer).expect("schemas serialize"));
        operations.push(doc);
        schemas.push(answer);
    }
    for doc in &operations {
        if let Some(monitor) = &doc.monitor
            && rows.get(monitor.as_str()).map(|row| row.effect) != Some(Effect::Read)
        {
            return Err(table_problem(
                &doc.operation,
                format!(
                    "`async.monitor` names `{monitor}`, which is no `read` operation of the tool (ATIP-0008 4 rule 6)"
                ),
            ));
        }
    }
    Ok((operations, schemas))
}

fn project(table: &Table, root: &Command) -> Result<Projection, Problem> {
    if let Some(defect) = table.defects.first() {
        return Err(table_problem("", defect.clone()));
    }
    let mut root = root.clone();
    root.build();
    let tree = nodes(&root)?;
    let ids: BTreeSet<&str> = tree
        .operations
        .iter()
        .map(|node| node.id.as_str())
        .collect();
    validate_reserved_names(table, &tree, &ids)?;
    let ValidatedCollections { order, command_of } = validate_collections(table, &tree)?;
    let (schema_op, skills_ops) = build_builtin_rows(table, &ids, &order)?;
    let mut rows: BTreeMap<&str, &Op> = table
        .operations
        .iter()
        .map(|(id, row)| (id.as_str(), row))
        .collect();
    rows.insert("schema", &schema_op);
    if let Some((get, list)) = &skills_ops {
        rows.insert("skills.get", get);
        rows.insert("skills.list", list);
    }
    if let Some(id) = ids.iter().find(|id| !rows.contains_key(**id)) {
        return Err(table_problem(id, "the command has no row in the table"));
    }
    if let Some(id) = rows.keys().find(|id| !ids.contains(**id)) {
        return Err(table_problem(
            id,
            "the table has a row for an operation the command tree does not have",
        ));
    }
    let scopes = collect_scopes(&tree, &rows, &order)?;
    let SharedArguments {
        order: shared_order,
        map: mut shared,
    } = collect_shared_arguments(table, &root)?;
    // Pass 1: each operation's arguments and relations.
    let mut leaf_of: BTreeMap<&str, Leaf> = BTreeMap::new();
    for node in &tree.operations {
        let row = rows[node.id.as_str()];
        let item = scopes[node.id.as_str()].item;
        leaf_of.insert(
            &node.id,
            leaf(table, &mut shared, &node.id, node.cmd, row, item)?,
        );
    }
    let mut tree_arguments = Vec::with_capacity(shared_order.len());
    for name in &shared_order {
        match shared.remove(name).flatten() {
            Some(argument) => tree_arguments.push(argument),
            None => {
                return Err(table_problem(
                    "",
                    format!(
                        "the shared argument `{name}` is named by no operation (ATIP-0022 7 rule 15)"
                    ),
                ));
            }
        }
    }
    let tree_doc = build_tree_doc(table, &tree, &rows, &order, &command_of, tree_arguments)?;
    let mut catalog = Catalog::new(table.tool.clone(), table.tool_version.clone());
    catalog.insert(serde_json::to_value(&tree_doc).expect("the tree serializes"));
    for collection in &tree_doc.collections {
        catalog.insert(serde_json::to_value(collection).expect("a collection serializes"));
    }
    // Pass 2: each operation's documents.
    let (operations, schemas) = project_operations(
        table,
        &tree,
        &tree_doc,
        &rows,
        &scopes,
        &mut leaf_of,
        &mut catalog,
    )?;
    catalog.insert(errors_doc(&table.errors));
    catalog.insert(warnings_doc(&table.warnings));
    if let Some(problem) = crate::names::declaration_problems(&catalog).first() {
        return Err(table_problem("", problem.clone()));
    }
    Ok(Projection {
        tree: tree_doc,
        operations,
        schemas,
        catalog,
    })
}
