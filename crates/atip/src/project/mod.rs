//! The catalog of a clap 4 tree: the CLI binding's `schema` documents (ATIP-0022, ATIP-0033 3 and 5.2) projected from the
//! tree and the tool's table, and a [`Catalog`] built from them.
//!
//! clap parses argv, so clap stays the one description of syntax: the collections and operation ids from the subcommand
//! words (`members get` is `members.get`), each argument with its `valueType`, `required`, `repeatable`, typed `default`, `help`
//! and `cli` member, and the constraints clap states through its public getters. Everything clap cannot say lives in one
//! [`Table`] per tool, keyed by operation id: effect, idempotency, errors, outputs and their schemas, examples, validators,
//! domains, and the relations clap keeps private (`requires`). [`Table::project`] reads both and produces the typed
//! documents of [`crate::doc`] with every member at its default left out, and the [`Catalog`] a tool serves its `schema`
//! answers from ([`Catalog::schema_answer`]) and derives OpenAPI from.
//!
//! **Nothing is guessed.** A clap shape the catalog cannot express (an alias, a hidden argument, a parser of the tool's own
//! that no table entry types, a flag that sets `false`, an option that takes two words) is a [`Problem`] the tool sees when
//! it builds its catalog, and its test catches; so is a table that does not fit the tree (a row for no command, a command
//! with no row, an output with no schema, an example that breaks a constraint). The crate supplies the `schema` command
//! and the `skills` collection ([`schema_command`], [`skills_command`]) and their documents (ATIP-0022 1, ATIP-0046 1), so a tool
//! writes neither.
//!
//! A tool that serves what another program declared reads the table from that program's `schema` documents
//! ([`Table::from_documents`]) and writes only the clap tree.
//!
//! Shared data is held once: an argument several operations share is defined in `tree.arguments` and named by them
//! (ATIP-0022 3.1), and a schema several operations share is in the table once ([`Table::schema`]); an operation's `schemas`
//! answer carries a copy only of the schemas its outputs reach.

mod arg;
mod build;
mod builtin;
mod documents;
mod lift;
mod walk;

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;

use serde_json::{Map, Value};

use crate::catalog::Catalog;
use crate::doc::{
    Constraint, Effect, Fields, Group, Idempotency, Level, On, OperationDoc, Output, PlanMemory,
    Query, SchemasDoc, TreeDoc, Validator, ValueType, VerbDecl,
};
use crate::error::{CodeInfo, WarningInfo};

pub use builtin::{
    SKILL_NOT_FOUND, help_line, point_help_at_schema, schema_command, skills_command,
};
pub use documents::Documents;
pub use lift::add_schema;
pub use walk::subcommands;

/// The operations the crate supplies: a table has no row for them.
const BUILTIN: [&str; 3] = ["schema", "skills.get", "skills.list"];

/// Why a tree and its table cannot be projected: a defect of the tool's tree, table or declarations, found when its
/// catalog is built. `operation` is the id of the operation at fault, empty for the tree as a whole.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Problem {
    /// An argument's value parser is the tool's own (or a built-in one the projection does not read as text) and no table
    /// entry says its type (`parser` is how clap names it).
    UnknownParser {
        operation: String,
        argument: String,
        parser: String,
    },
    /// A default does not parse as the argument's type, or is not one of its possible values.
    BadDefault {
        operation: String,
        argument: String,
        default: String,
        reason: &'static str,
    },
    /// An operation has no summary, or an argument no help.
    MissingText { operation: String, what: String },
    /// A clap shape the catalog cannot express.
    Unsupported {
        operation: String,
        argument: Option<String>,
        shape: String,
    },
    /// The table is wrong, or does not fit the tree.
    Table { operation: String, message: String },
    /// A document [`Table::from_documents`] read breaks its schema. `kind` is its `data.kind`; `operation` the operation id,
    /// the collection's name for a collection, empty for the tree and the registries; `member` the JSON Pointer at fault,
    /// empty for the document itself.
    Document {
        kind: &'static str,
        operation: String,
        member: String,
        rule: &'static str,
    },
}

impl fmt::Display for Problem {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Problem::UnknownParser {
                operation,
                argument,
                parser,
            } => write!(
                f,
                "`{operation}`: `--{argument}` has the value parser {parser}, which the projection cannot read: give its value type in the table (`ArgRow::value_type`)"
            ),
            Problem::BadDefault {
                operation,
                argument,
                default,
                reason,
            } => write!(
                f,
                "`{operation}`: the default `{default}` of `{argument}` {reason}"
            ),
            Problem::MissingText { operation, what } => {
                write!(f, "`{operation}`: {what} has no text")
            }
            Problem::Unsupported {
                operation,
                argument: Some(argument),
                shape,
            } => write!(f, "`{operation}`: `{argument}`: {shape}"),
            Problem::Unsupported {
                operation,
                argument: None,
                shape,
            } => write!(f, "`{operation}`: {shape}"),
            Problem::Table { operation, message } if operation.is_empty() => write!(f, "{message}"),
            Problem::Table { operation, message } => write!(f, "`{operation}`: {message}"),
            Problem::Document {
                kind,
                operation,
                member,
                rule,
            } => {
                write!(f, "the `{kind}` document")?;
                if !operation.is_empty() {
                    write!(f, " of `{operation}`")?;
                }
                if !member.is_empty() {
                    write!(f, ": `{member}`")?;
                }
                write!(f, " {rule}")
            }
        }
    }
}

impl std::error::Error for Problem {}

/// What the table says of one argument, by its argument name (ATIP-0018 1.4): the facts clap cannot give. A member left
/// `None` is read from clap. An operation's row of an argument overrides the tool-wide row of the same name member by
/// member.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct ArgRow {
    /// The value type of an argument whose parser the projection cannot read (a parser of the tool's own), or that clap
    /// reads as text and is a `json` or a `path`. It must agree with what clap says of an argument it can read.
    pub value_type: Option<ValueType>,
    /// The `domain` (ATIP-0020), merged with the bounds the Rust integer type and a reserved argument's shape carry: the
    /// tighter bound wins.
    pub domain: Option<Value>,
    /// `defaultNote`: how a default computed at run time is found.
    pub default_note: Option<String>,
    /// `required`, for an argument clap's own `required` cannot state (`required_unless_present`).
    pub required: Option<bool>,
    /// `x-<tool>` members of the argument.
    pub extensions: BTreeMap<String, Value>,
}

impl ArgRow {
    /// An empty row.
    pub fn new() -> ArgRow {
        ArgRow::default()
    }

    /// The value type of the argument.
    #[must_use]
    pub fn value_type(mut self, value_type: ValueType) -> ArgRow {
        self.value_type = Some(value_type);
        self
    }

    /// The domain of the argument (a JSON object).
    #[must_use]
    pub fn domain(mut self, domain: Value) -> ArgRow {
        self.domain = Some(domain);
        self
    }

    /// How a default computed at run time is found.
    #[must_use]
    pub fn default_note(mut self, note: impl Into<String>) -> ArgRow {
        self.default_note = Some(note.into());
        self
    }

    /// Whether the argument is required.
    #[must_use]
    pub fn required(mut self, required: bool) -> ArgRow {
        self.required = Some(required);
        self
    }

    /// An extension member `x-<tool>`.
    #[must_use]
    pub fn extension(mut self, name: impl Into<String>, value: Value) -> ArgRow {
        self.extensions.insert(name.into(), value);
        self
    }
}

/// What the table says of one operation: what clap does not know (ATIP-0008, ATIP-0022 5). Built with [`Op::read`], [`Op::write`]
/// or [`Op::destructive`] and the methods below, and given to [`Table::op`] under the operation's id.
#[derive(Debug, Clone, PartialEq)]
pub struct Op {
    pub effect: Effect,
    pub idempotency: Option<Idempotency>,
    pub effect_note: Option<String>,
    /// `planMemory`: the operation remembers the plan it showed (ATIP-0041 1.6).
    pub plan_memory: Option<PlanMemory>,
    /// The scope of a custom action on a collection (ATIP-0018 1.5); `None` for a standard verb and a root operation.
    pub on: Option<On>,
    pub monitor: Option<String>,
    /// The codes the operation can emit; the implied ones ([`crate::catalog::implied_codes`]) may be left out.
    pub errors: Vec<String>,
    pub outputs: Vec<Output>,
    /// The relations clap cannot report (`requires`, value-conditional ones), after the ones it reports.
    pub constraints: Vec<Constraint>,
    /// Each validator with its `rejects`: input documents that pass `Input` and the constraints and that it refuses.
    pub validators: Vec<(Validator, Vec<Value>)>,
    /// Complete valid input documents.
    pub examples: Vec<Value>,
    /// `input.maxBytes`.
    pub max_bytes: u64,
    /// `input.maxItems` of an operation that accepts a CLI batch (ATIP-0022 5.1, ATIP-0047 2).
    pub batch: Option<u64>,
    /// The rows of its arguments, by argument name.
    pub arguments: BTreeMap<String, ArgRow>,
    /// The schemas of its outputs and what they reach that are its own, by name; they win over the tool's.
    pub schemas: Map<String, Value>,
    pub extensions: BTreeMap<String, Value>,
}

/// `input.maxBytes` of an operation that says nothing: 4 KiB, what an input document of a few arguments needs.
pub const DEFAULT_MAX_BYTES: u64 = 4096;

impl Op {
    fn of(effect: Effect, idempotency: Option<Idempotency>) -> Op {
        Op {
            effect,
            idempotency,
            effect_note: None,
            plan_memory: None,
            on: None,
            monitor: None,
            errors: Vec::new(),
            outputs: Vec::new(),
            constraints: Vec::new(),
            validators: Vec::new(),
            examples: Vec::new(),
            max_bytes: DEFAULT_MAX_BYTES,
            batch: None,
            arguments: BTreeMap::new(),
            schemas: Map::new(),
            extensions: BTreeMap::new(),
        }
    }

    /// An operation with effect `read`.
    pub fn read() -> Op {
        Op::of(Effect::Read, None)
    }

    /// An operation with effect `write` and its idempotency class.
    pub fn write(idempotency: Idempotency) -> Op {
        Op::of(Effect::Write, Some(idempotency))
    }

    /// An operation with effect `destructive` and its idempotency class.
    pub fn destructive(idempotency: Idempotency) -> Op {
        Op::of(Effect::Destructive, Some(idempotency))
    }

    /// `effectNote`: effects of a successful run `effect` does not state.
    #[must_use]
    pub fn note(mut self, note: impl Into<String>) -> Op {
        self.effect_note = Some(note.into());
        self
    }

    /// `planMemory` of a `destructive` operation: the tool keeps the digest of the plan it last showed a party, in
    /// `directory` on the CLI (ATIP-0041 1.6). The tool keeps the notes itself; the catalog then declares contract `2.1`.
    #[must_use]
    pub fn remembers(mut self, directory: impl Into<String>) -> Op {
        self.plan_memory = Some(PlanMemory {
            directory: Some(directory.into()),
        });
        self
    }

    /// `on`: the scope of a custom action on a collection, the collection or one item of it (ATIP-0018 1.5).
    #[must_use]
    pub fn on(mut self, on: On) -> Op {
        self.on = Some(on);
        self
    }

    /// `async.monitor`: the read operation that reports the work this operation accepts.
    #[must_use]
    pub fn monitor(mut self, operation: impl Into<String>) -> Op {
        self.monitor = Some(operation.into());
        self
    }

    /// The codes the operation can emit.
    #[must_use]
    pub fn errors<I, S>(mut self, codes: I) -> Op
    where
        I: IntoIterator<Item = S>,
        S: Into<String>,
    {
        self.errors.extend(codes.into_iter().map(Into::into));
        self
    }

    /// An output.
    #[must_use]
    pub fn output(mut self, output: Output) -> Op {
        self.outputs.push(output);
        self
    }

    /// A report output whose `data` follows the schema `name`.
    #[must_use]
    pub fn report(self, name: &str) -> Op {
        self.output(Output::report(name))
    }

    /// A report output with field selection (ATIP-0030 1.1).
    #[must_use]
    pub fn report_with_fields(self, name: &str, fields: Fields) -> Op {
        self.output(Output::Report {
            schema_ref: crate::doc::schema_ref(name),
            schema_version: "1.0".to_string(),
            batch: false,
            when: None,
            fields: Some(fields),
        })
    }

    /// The report of a CLI batch (ATIP-0047 2), chosen when `when`.
    #[must_use]
    pub fn batch_report(self, name: &str, when: &str) -> Op {
        self.output(Output::Report {
            schema_ref: crate::doc::schema_ref(name),
            schema_version: "1.0".to_string(),
            batch: true,
            when: Some(when.to_string()),
            fields: None,
        })
    }

    /// A stream output: events follow the schema `event`, the end's `data` the schema `result`.
    #[must_use]
    pub fn stream(self, result: &str, event: &str) -> Op {
        self.output(Output::stream(result, event))
    }

    /// A relation clap cannot report.
    #[must_use]
    pub fn constraint(mut self, constraint: Constraint) -> Op {
        self.constraints.push(constraint);
        self
    }

    /// A stateless check outside the domain and the constraints, with the input documents it refuses (`rejects`).
    #[must_use]
    pub fn validator(mut self, validator: Validator, rejects: Vec<Value>) -> Op {
        self.validators.push((validator, rejects));
        self
    }

    /// A complete valid input document.
    #[must_use]
    pub fn example(mut self, document: Value) -> Op {
        self.examples.push(document);
        self
    }

    /// `input.maxBytes`.
    #[must_use]
    pub fn max_bytes(mut self, bytes: u64) -> Op {
        self.max_bytes = bytes;
        self
    }

    /// The operation accepts a CLI batch of at most `max_items` documents (`input.batch`, `input.maxItems`).
    #[must_use]
    pub fn batch(mut self, max_items: u64) -> Op {
        self.batch = Some(max_items);
        self
    }

    /// What the table says of the argument `name`.
    #[must_use]
    pub fn argument(mut self, name: impl Into<String>, row: ArgRow) -> Op {
        self.arguments.insert(name.into(), row);
        self
    }

    /// A schema of this operation, by name.
    #[must_use]
    pub fn schema(mut self, name: impl Into<String>, schema: Value) -> Op {
        self.schemas.insert(name.into(), schema);
        self
    }

    /// Schemas of this operation, by name (see [`add_schema`] for the ones schemars writes).
    #[must_use]
    pub fn schemas(mut self, schemas: Map<String, Value>) -> Op {
        self.schemas.extend(schemas);
        self
    }

    /// An extension member `x-<tool>` of the operation document.
    #[must_use]
    pub fn extension(mut self, name: impl Into<String>, value: Value) -> Op {
        self.extensions.insert(name.into(), value);
        self
    }
}

/// What the table says of one collection (ATIP-0018 1.2, ATIP-0022 3.1): what clap does not know. Its summary is the `about` of its
/// command.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Collection {
    pub parent: Option<String>,
    pub singleton: bool,
    /// The singular of a plural name that does not end in `s`.
    pub singular: Option<String>,
    /// The name of the item's schema in the table.
    pub item: Option<String>,
    pub query: Option<Query>,
    /// The ids of the guides about the collection, each one of [`Table::guides`].
    pub guides: Vec<String>,
    pub extensions: BTreeMap<String, Value>,
}

impl Collection {
    /// A collection with nothing more to say than its summary.
    pub fn new() -> Collection {
        Collection::default()
    }

    /// `parent`: the collection whose items this one's items belong to.
    #[must_use]
    pub fn parent(mut self, collection: impl Into<String>) -> Collection {
        self.parent = Some(collection.into());
        self
    }

    /// `singular`: the name is a plural that does not end in `s` (`people`, of `person`).
    #[must_use]
    pub fn singular(mut self, singular: impl Into<String>) -> Collection {
        self.singular = Some(singular.into());
        self
    }

    /// `singleton: true`: the one instance of its kind.
    #[must_use]
    pub fn singleton(mut self) -> Collection {
        self.singleton = true;
        self
    }

    /// `item`: the schema of the table named `name` describes the collection's item.
    #[must_use]
    pub fn item(mut self, name: impl Into<String>) -> Collection {
        self.item = Some(name.into());
        self
    }

    /// The `query` registry (ATIP-0031 and ATIP-0032).
    #[must_use]
    pub fn query(mut self, query: Query) -> Collection {
        self.query = Some(query);
        self
    }

    /// `guides`, in the collection document only: the ids of guides about this collection, each one of
    /// [`Table::guides`], which `skills.list` lists.
    #[must_use]
    pub fn guides<I, S>(mut self, ids: I) -> Collection
    where
        I: IntoIterator<Item = S>,
        S: Into<String>,
    {
        self.guides.extend(ids.into_iter().map(Into::into));
        self
    }

    /// An extension member `x-<tool>` of the collection document.
    #[must_use]
    pub fn extension(mut self, name: impl Into<String>, value: Value) -> Collection {
        self.extensions.insert(name.into(), value);
        self
    }
}

/// The tool's table: everything the catalog says that clap does not, keyed by operation id (approaches/rust.md 1).
#[derive(Debug, Clone)]
pub struct Table {
    tool: String,
    tool_version: String,
    level: Level,
    surface: String,
    share: Vec<String>,
    arguments: BTreeMap<String, ArgRow>,
    schemas: Map<String, Value>,
    errors: Vec<CodeInfo>,
    warnings: Vec<WarningInfo>,
    extensions: BTreeMap<String, Value>,
    /// In declared order: a parent before its children.
    collections: Vec<(String, Collection)>,
    /// The groups of the collections, in declared order.
    groups: Vec<Group>,
    /// The verbs of the tool's own, in declared order.
    verbs: Vec<VerbDecl>,
    schema_example: Option<String>,
    guides: Vec<String>,
    operations: BTreeMap<String, Op>,
    /// The operations read from documents, whose rows state every constraint ([`Table::from_documents`]).
    stated: BTreeSet<String>,
    /// What the builders were given wrongly (a name twice); the projection reports the first.
    defects: Vec<String>,
}

impl Table {
    /// The table of `tool` at `tool_version`, claiming `level`, on the surface `v1`.
    pub fn new(tool: impl Into<String>, tool_version: impl Into<String>, level: Level) -> Table {
        Table {
            tool: tool.into(),
            tool_version: tool_version.into(),
            level,
            surface: "v1".to_string(),
            share: Vec::new(),
            arguments: BTreeMap::new(),
            schemas: Map::new(),
            errors: Vec::new(),
            warnings: Vec::new(),
            extensions: BTreeMap::new(),
            collections: Vec::new(),
            groups: Vec::new(),
            verbs: Vec::new(),
            schema_example: None,
            guides: Vec::new(),
            operations: BTreeMap::new(),
            stated: BTreeSet::new(),
            defects: Vec::new(),
        }
    }

    /// `tree.surface` (ATIP-0022 3.1): `v1`, `v2`, …
    #[must_use]
    pub fn surface(mut self, surface: impl Into<String>) -> Table {
        self.surface = surface.into();
        self
    }

    /// The collection `name`, in declared order: a parent before its children (ATIP-0022 3.1). Every collection of the tree
    /// has one; at L2 the crate's `skills` may be named with [`Collection::new`] to place it, and is last otherwise.
    #[must_use]
    pub fn collection(mut self, name: impl Into<String>, collection: Collection) -> Table {
        let name = name.into();
        if self.collections.iter().any(|(held, _)| *held == name) {
            self.defects.push(format!(
                "the table declares the collection `{name}` twice (ATIP-0018 1.3 R4)"
            ));
        }
        self.collections.push((name, collection));
        self
    }

    /// The group `name` of `tree.groups`, in declared order: the collections named, each in no other group. A collection
    /// may be in none.
    #[must_use]
    pub fn group<I, S>(
        mut self,
        name: impl Into<String>,
        summary: impl Into<String>,
        collections: I,
    ) -> Table
    where
        I: IntoIterator<Item = S>,
        S: Into<String>,
    {
        self.groups.push(Group {
            group: name.into(),
            summary: summary.into(),
            collections: collections.into_iter().map(Into::into).collect(),
        });
        self
    }

    /// The word `verb` of `tree.verbs`: a verb of the tool's own, nearest to the listed verb `like`, with what it means
    /// and what a listed verb would lose (ATIP-0022 3.1). The projection refuses a word that is listed or replaced, and one
    /// no operation of a collection uses.
    #[must_use]
    pub fn verb(
        mut self,
        verb: impl Into<String>,
        like: impl Into<String>,
        meaning: impl Into<String>,
        why: impl Into<String>,
    ) -> Table {
        self.verbs.push(VerbDecl {
            verb: verb.into(),
            like: like.into(),
            meaning: meaning.into(),
            why: why.into(),
        });
        self
    }

    /// An argument several operations share, by argument name (ATIP-0022 3.1): it is defined once in `tree.arguments` by the
    /// first operation (in tree order) that has it, and an operation whose own differs defines it in full. The arguments
    /// that are `global` on the root command are shared without being named here.
    #[must_use]
    pub fn share(mut self, name: impl Into<String>) -> Table {
        self.share.push(name.into());
        self
    }

    /// What the table says of the argument `name` wherever an operation has it.
    #[must_use]
    pub fn argument(mut self, name: impl Into<String>, row: ArgRow) -> Table {
        self.arguments.insert(name.into(), row);
        self
    }

    /// A schema several operations share, by name. An operation's `schemas` answer carries the ones its outputs reach.
    #[must_use]
    pub fn schema(mut self, name: impl Into<String>, schema: Value) -> Table {
        let name = name.into();
        if self.schemas.contains_key(&name) {
            self.defects
                .push(format!("the table holds the schema `{name}` twice"));
        }
        self.schemas.insert(name, schema);
        self
    }

    /// Shared schemas, by name (see [`add_schema`] for the ones schemars writes).
    #[must_use]
    pub fn schemas(mut self, schemas: Map<String, Value>) -> Table {
        for (name, schema) in schemas {
            self = self.schema(name, schema);
        }
        self
    }

    /// The error registry's rows (ATIP-0002 5): every code the tool has, its core codes included. Rows are kept in code order,
    /// one for each code: a row replaces the one of its code the table holds.
    #[must_use]
    pub fn errors<I: IntoIterator<Item = CodeInfo>>(mut self, rows: I) -> Table {
        for row in rows {
            match self.errors.binary_search_by(|held| held.code.cmp(row.code)) {
                Ok(at) => self.errors[at] = row,
                Err(at) => self.errors.insert(at, row),
            }
        }
        self
    }

    /// The error registry's rows the table holds, in code order: what [`crate::Spec::errors`] takes. With
    /// [`Table::from_documents`] they are the served rows and the ones given since.
    pub fn error_registry(&self) -> &[CodeInfo] {
        &self.errors
    }

    /// The warning registry's rows (ATIP-0003 1), kept as [`Table::errors`] keeps its own.
    #[must_use]
    pub fn warnings<I: IntoIterator<Item = WarningInfo>>(mut self, rows: I) -> Table {
        for row in rows {
            match self
                .warnings
                .binary_search_by(|held| held.code.cmp(row.code))
            {
                Ok(at) => self.warnings[at] = row,
                Err(at) => self.warnings.insert(at, row),
            }
        }
        self
    }

    /// An extension member `x-<tool>` of the `tree` document.
    #[must_use]
    pub fn extension(mut self, name: impl Into<String>, value: Value) -> Table {
        self.extensions.insert(name.into(), value);
        self
    }

    /// The operation the examples of `schema` name (`{"operation": <id>}`, and `{"collection": <its collection>}`): any
    /// operation of the tool.
    #[must_use]
    pub fn schema_example(mut self, operation: impl Into<String>) -> Table {
        self.schema_example = Some(operation.into());
        self
    }

    /// The ids of the tool's guides (ATIP-0046 1, required at L2): the examples of `skills.get` name the first two.
    #[must_use]
    pub fn guides<I, S>(mut self, ids: I) -> Table
    where
        I: IntoIterator<Item = S>,
        S: Into<String>,
    {
        self.guides.extend(ids.into_iter().map(Into::into));
        self
    }

    /// The row of the operation `id`.
    #[must_use]
    pub fn op(mut self, id: impl Into<String>, row: Op) -> Table {
        let id = id.into();
        if self.operations.contains_key(&id) {
            self.defects
                .push(format!("the table has two rows for `{id}`"));
        }
        self.operations.insert(id, row);
        self
    }
}

/// The catalog of a tool, as typed documents and as the [`Catalog`] built from them.
#[derive(Debug, Clone)]
pub struct Projection {
    /// The `tree` document, with the collection documents in declared order (a parent before its children).
    pub tree: TreeDoc,
    /// The `operation` documents, sorted by id.
    pub operations: Vec<OperationDoc>,
    /// The `schemas` documents, one per operation in the same order.
    pub schemas: Vec<SchemasDoc>,
    /// The documents as the `data` of the `schema` answers, with the registries: serves every `schema` answer
    /// ([`Catalog::schema_answer`]) and derives OpenAPI.
    pub catalog: Catalog,
}
