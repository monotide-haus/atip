//! The documents the `schema` operation answers (ATIP-0022, `schema/catalog.schema.json`), typed for a tool that
//! builds them: [`TreeDoc`] with its [`TreeEntry`]s and [`CollectionDoc`]s (and their [`Query`] registry),
//! [`OperationDoc`] with its [`Argument`]s (and their [`Cli`] member), [`Constraint`]s, [`Validator`]s and [`Output`]s,
//! and [`SchemasDoc`].
//!
//! Each serializes in the form ATIP-0022 5.2 asks for: a member that holds its default is left out (`required: false`,
//! `repeatable: false`, `singleton: false`, `many: false`, `sortable: false`, `valueType: "string"`, a `null` default,
//! `false` on a boolean, `0` on a count, an output's `kind: "report"` and `schemaVersion: "1.0"`, `input.batch: false`,
//! an empty array). [`crate::catalog::Catalog`] reads the serialized documents and derives what the bindings publish
//! from them.

use std::collections::BTreeMap;

use serde::ser::SerializeMap;
use serde::{Serialize, Serializer};
use serde_json::{Map, Value};

/// A binding (core 2.2).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Binding {
    Cli,
    Http,
    Mcp,
}

impl Binding {
    pub const fn as_str(self) -> &'static str {
        match self {
            Binding::Cli => "cli",
            Binding::Http => "http",
            Binding::Mcp => "mcp",
        }
    }

    /// The binding named `name`.
    pub fn parse(name: &str) -> Option<Binding> {
        [Binding::Cli, Binding::Http, Binding::Mcp]
            .into_iter()
            .find(|binding| binding.as_str() == name)
    }
}

/// The level a tree declares (ATIP-0009 1.2).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize)]
pub enum Level {
    L1,
    L2,
}

/// An operation's effect (ATIP-0008 1).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Effect {
    Read,
    Write,
    Destructive,
}

impl Effect {
    pub const fn as_str(self) -> &'static str {
        match self {
            Effect::Read => "read",
            Effect::Write => "write",
            Effect::Destructive => "destructive",
        }
    }
}

/// The idempotency class of a `write` or `destructive` operation (ATIP-0008 3).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum Idempotency {
    ReplaySafe,
    ContentKeyed,
    Appends,
    Once,
}

/// An argument's core value type (ATIP-0019 1.1).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum ValueType {
    Boolean,
    Integer,
    Number,
    String,
    Path,
    Enum,
    Json,
}

impl ValueType {
    pub const fn as_str(self) -> &'static str {
        match self {
            ValueType::Boolean => "boolean",
            ValueType::Integer => "integer",
            ValueType::Number => "number",
            ValueType::String => "string",
            ValueType::Path => "path",
            ValueType::Enum => "enum",
            ValueType::Json => "json",
        }
    }

    /// The value type named `name`.
    pub fn parse(name: &str) -> Option<ValueType> {
        [
            ValueType::Boolean,
            ValueType::Integer,
            ValueType::Number,
            ValueType::String,
            ValueType::Path,
            ValueType::Enum,
            ValueType::Json,
        ]
        .into_iter()
        .find(|value_type| value_type.as_str() == name)
    }
}

/// The CLI facts of an argument (ATIP-0033 3), in the CLI catalog only. A member at its default is left out, and
/// an empty `cli` is left out of the argument.
#[derive(Debug, Clone, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Cli {
    /// The zero-based operand index; absent for a flag option.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub position: Option<u32>,
    /// The last operand takes one or more words.
    #[serde(skip_serializing_if = "is_false")]
    pub variadic: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub short: Option<char>,
    /// The `--help` placeholder, when it is not the name in `UPPER_SNAKE_CASE`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub value_name: Option<String>,
    /// The environment variable read when the argument is given neither on argv nor in `--input`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub env: Option<String>,
    /// One value is split on `,`.
    #[serde(skip_serializing_if = "is_false")]
    pub comma_list: bool,
    /// Each `--name` adds one to an integer from `0`.
    #[serde(skip_serializing_if = "is_false")]
    pub count: bool,
    #[serde(flatten)]
    pub extensions: BTreeMap<String, Value>,
}

impl Cli {
    /// Whether every member is at its default, so the argument carries no `cli`.
    pub fn is_empty(&self) -> bool {
        *self == Cli::default()
    }
}

/// For `skip_serializing_if`, which passes a reference.
fn is_false(flag: &bool) -> bool {
    !*flag
}

/// One argument object (ATIP-0019 5.1).
#[derive(Debug, Clone, PartialEq)]
pub struct Argument {
    /// The lower camelCase key in the input document.
    pub name: String,
    pub value_type: ValueType,
    /// The values of an `enum` argument.
    pub possible_values: Vec<String>,
    pub required: bool,
    pub repeatable: bool,
    /// The typed default; `None` for none.
    pub default: Option<Value>,
    /// How a runtime-computed default is found, when `default` is absent.
    pub default_note: Option<String>,
    /// The value restriction (ATIP-0020).
    pub domain: Option<Value>,
    pub help: String,
    pub cli: Option<Cli>,
    pub extensions: BTreeMap<String, Value>,
}

impl Argument {
    /// Whether `value` is the default of the argument as a catalog states it (ATIP-0019 1.1): `false` for a boolean, the
    /// `default` it declares for any other.
    pub fn is_default(&self, value: &Value) -> bool {
        if self.value_type == ValueType::Boolean {
            return *value == Value::Bool(false);
        }
        self.default
            .as_ref()
            .filter(|default| !self.default_is_implied(default))
            .is_some_and(|default| match (default, value) {
                (Value::Number(default), Value::Number(value)) => {
                    default == value || default.as_f64() == value.as_f64()
                }
                (default, value) => default == value,
            })
    }

    /// A `string` argument named `name`, neither required nor repeatable, with no default.
    pub fn new(name: impl Into<String>, help: impl Into<String>) -> Argument {
        Argument {
            name: name.into(),
            value_type: ValueType::String,
            possible_values: Vec::new(),
            required: false,
            repeatable: false,
            default: None,
            default_note: None,
            domain: None,
            help: help.into(),
            cli: None,
            extensions: BTreeMap::new(),
        }
    }

    /// Whether `default` holds the value a document leaves out: `null`, `false` on a boolean, `0` on a count.
    fn default_is_implied(&self, default: &Value) -> bool {
        default.is_null()
            || (self.value_type == ValueType::Boolean && *default == Value::Bool(false))
            || (self.cli.as_ref().is_some_and(|cli| cli.count) && default.as_i64() == Some(0))
    }
}

impl Serialize for Argument {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let mut map = serializer.serialize_map(None)?;
        map.serialize_entry("name", &self.name)?;
        if self.value_type != ValueType::String {
            map.serialize_entry("valueType", &self.value_type)?;
        }
        if !self.possible_values.is_empty() {
            map.serialize_entry("possibleValues", &self.possible_values)?;
        }
        if self.required {
            map.serialize_entry("required", &true)?;
        }
        if self.repeatable {
            map.serialize_entry("repeatable", &true)?;
        }
        if let Some(default) = self
            .default
            .as_ref()
            .filter(|default| !self.default_is_implied(default))
        {
            map.serialize_entry("default", default)?;
        }
        if let Some(note) = &self.default_note {
            map.serialize_entry("defaultNote", note)?;
        }
        if let Some(domain) = &self.domain {
            map.serialize_entry("domain", domain)?;
        }
        map.serialize_entry("help", &self.help)?;
        if let Some(cli) = self.cli.as_ref().filter(|cli| !cli.is_empty()) {
            map.serialize_entry("cli", cli)?;
        }
        for (name, value) in &self.extensions {
            map.serialize_entry(name, value)?;
        }
        map.end()
    }
}

/// One entry of an operation's `arguments`: an argument defined here, or the name of a shared argument of the tree or
/// of a reserved argument (ATIP-0019 5.1).
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(untagged)]
pub enum ArgumentItem {
    Defined(Box<Argument>),
    Named(String),
}

/// The scope of a custom action on a collection (ATIP-0018 1.5): the collection, or one item of it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum On {
    Collection,
    Item,
}

impl On {
    pub const fn as_str(self) -> &'static str {
        match self {
            On::Collection => "collection",
            On::Item => "item",
        }
    }
}

/// One entry of `tree.operations` or `collection.operations` (ATIP-0022 3.1): `{operation, summary, effect, on?}`, `on`
/// only on a custom action of a collection.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct TreeEntry {
    pub operation: String,
    pub summary: String,
    pub effect: Effect,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub on: Option<On>,
}

/// One queryable field of a collection (ATIP-0031 2): members at their default (`valueType: "string"`, `repeatable:
/// false`, `sortable: false`) are left out.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct QueryField {
    /// An ATIP-0029 1 field path into the collection's item.
    pub name: String,
    #[serde(skip_serializing_if = "is_string_type")]
    pub value_type: ValueType,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub possible_values: Vec<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub domain: Option<Value>,
    #[serde(skip_serializing_if = "is_false")]
    pub repeatable: bool,
    /// A non-empty subset of the operators of the field's row of ATIP-0031 2.
    pub operators: Vec<String>,
    #[serde(skip_serializing_if = "is_false")]
    pub sortable: bool,
    pub help: String,
}

/// For `skip_serializing_if`.
fn is_string_type(value_type: &ValueType) -> bool {
    *value_type == ValueType::String
}

/// One includable relation of a collection (ATIP-0032 2): `maxLimit` exactly when `many`.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Relation {
    /// The member of the item that holds the related item(s).
    pub name: String,
    /// The target collection.
    pub collection: String,
    #[serde(skip_serializing_if = "is_false")]
    pub many: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub max_limit: Option<u64>,
    /// Optional on `2.1` when `many` is true (at most `max_limit`): limit applied when `include.<relation>.limit` is omitted.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub default_limit: Option<u64>,
    /// ATIP-0029 1 paths into the target's item: the selectable paths and the default selection of the relation.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub fields: Option<Vec<String>>,
}

/// The four bounds of a query (ATIP-0031 4), each a positive integer.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Limits {
    pub depth: u64,
    pub conditions: u64,
    pub list_items: u64,
    pub max_limit: u64,
}

/// The `query` registry of a collection (ATIP-0022 4.1, ATIP-0031 and ATIP-0032).
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Query {
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub default_sort: Vec<String>,
    pub fields: Vec<QueryField>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub relations: Vec<Relation>,
    pub limits: Limits,
}

/// One group of `tree.groups` (ATIP-0022 3.1): collections of the tree that belong together.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Group {
    /// A kebab-case word, unique in the tree.
    pub group: String,
    pub summary: String,
    /// Names of collections of the tree, each in no other group.
    pub collections: Vec<String>,
}

/// A word of `tree.verbs` (ATIP-0022 3.1): a verb of the tool's own, which no listed verb names.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct VerbDecl {
    /// A kebab-case word, declared once.
    pub verb: String,
    /// The listed verb whose handling is nearest (ATIP-0018 1.5, 1.6).
    pub like: String,
    pub meaning: String,
    /// What a listed verb would lose.
    pub why: String,
}

/// A collection (ATIP-0018 1.2, ATIP-0022 3.1, 4.1): its summary in the tree and its own document, which adds the entries of its
/// operations.
#[derive(Debug, Clone, PartialEq)]
pub struct CollectionDoc {
    pub collection: String,
    pub summary: String,
    pub parent: Option<String>,
    pub singleton: bool,
    /// The singular of a plural name that does not end in `s` (ATIP-0018 1.2).
    pub singular: Option<String>,
    /// `#/schemas/<Name>`: the item's schema in the `schemas` answers of the collection's operations.
    pub item: Option<String>,
    pub query: Option<Query>,
    /// The ids of the guides about this collection, each one `skills.list` lists. In the collection document only, not
    /// in the tree's summary.
    pub guides: Vec<String>,
    /// The entries of its operations, in tree order.
    pub operations: Vec<TreeEntry>,
    pub extensions: BTreeMap<String, Value>,
}

impl CollectionDoc {
    fn serialize_members<S: SerializeMap>(&self, map: &mut S) -> Result<(), S::Error> {
        map.serialize_entry("collection", &self.collection)?;
        map.serialize_entry("summary", &self.summary)?;
        if let Some(parent) = &self.parent {
            map.serialize_entry("parent", parent)?;
        }
        if self.singleton {
            map.serialize_entry("singleton", &true)?;
        }
        if let Some(singular) = &self.singular {
            map.serialize_entry("singular", singular)?;
        }
        if let Some(item) = &self.item {
            map.serialize_entry("item", item)?;
        }
        if let Some(query) = &self.query {
            map.serialize_entry("query", query)?;
        }
        Ok(())
    }

    /// The summary `tree.collections` holds: the document without `kind`, `guides` and `operations`.
    pub fn summary_value(&self) -> CollectionSummary<'_> {
        CollectionSummary(self)
    }
}

/// A collection as `tree.collections` lists it.
#[derive(Debug, Clone, Copy)]
pub struct CollectionSummary<'c>(&'c CollectionDoc);

impl Serialize for CollectionSummary<'_> {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let mut map = serializer.serialize_map(None)?;
        self.0.serialize_members(&mut map)?;
        for (name, value) in &self.0.extensions {
            map.serialize_entry(name, value)?;
        }
        map.end()
    }
}

impl Serialize for CollectionDoc {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let mut map = serializer.serialize_map(None)?;
        map.serialize_entry("kind", "collection")?;
        self.serialize_members(&mut map)?;
        if !self.guides.is_empty() {
            map.serialize_entry("guides", &self.guides)?;
        }
        map.serialize_entry("operations", &self.operations)?;
        for (name, value) in &self.extensions {
            map.serialize_entry(name, value)?;
        }
        map.end()
    }
}

/// The `tree` document (ATIP-0022 3.1).
#[derive(Debug, Clone, PartialEq)]
pub struct TreeDoc {
    pub binding: Binding,
    pub level: Level,
    /// The surface version segment (`v1`), the first path segment on HTTP.
    pub surface: String,
    /// The arguments operations share by name.
    pub arguments: Vec<Argument>,
    /// Every collection, a parent before its children.
    pub collections: Vec<CollectionDoc>,
    /// The groups of the collections, in the order declared.
    pub groups: Vec<Group>,
    /// The verbs of the tool's own, in the order declared.
    pub verbs: Vec<VerbDecl>,
    /// The task of a `search` answer.
    pub query: Option<String>,
    pub operations: Vec<TreeEntry>,
    pub extensions: BTreeMap<String, Value>,
}

impl Serialize for TreeDoc {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let mut map = serializer.serialize_map(None)?;
        map.serialize_entry("kind", "tree")?;
        map.serialize_entry("binding", &self.binding)?;
        map.serialize_entry("level", &self.level)?;
        map.serialize_entry("surface", &self.surface)?;
        if !self.arguments.is_empty() {
            map.serialize_entry("arguments", &self.arguments)?;
        }
        if !self.collections.is_empty() {
            let summaries: Vec<CollectionSummary<'_>> = self
                .collections
                .iter()
                .map(CollectionDoc::summary_value)
                .collect();
            map.serialize_entry("collections", &summaries)?;
        }
        if !self.groups.is_empty() {
            map.serialize_entry("groups", &self.groups)?;
        }
        if !self.verbs.is_empty() {
            map.serialize_entry("verbs", &self.verbs)?;
        }
        if let Some(query) = &self.query {
            map.serialize_entry("query", query)?;
        }
        map.serialize_entry("operations", &self.operations)?;
        for (name, value) in &self.extensions {
            map.serialize_entry(name, value)?;
        }
        map.end()
    }
}

/// A rule of `constraints` (ATIP-0023 1.1).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Rule {
    AtLeastOne,
    ExactlyOne,
    AtMostOne,
    Requires,
    Forbids,
}

/// The condition of a `requires` or `forbids` rule: the argument `name` is given, with a value in `in` when `in` is
/// not empty.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct When {
    pub name: String,
    #[serde(rename = "in", skip_serializing_if = "Vec::is_empty")]
    pub values: Vec<Value>,
}

/// One stateless relation between arguments (ATIP-0023 1.1).
#[derive(Debug, Clone, PartialEq)]
pub struct Constraint {
    pub rule: Rule,
    /// The arguments of `atLeastOne`, `exactlyOne` and `atMostOne`.
    pub names: Vec<String>,
    /// The condition of `requires` and `forbids`.
    pub when: Option<When>,
    /// The arguments `requires` asks for (`require`) or `forbids` refuses (`forbid`).
    pub targets: Vec<String>,
    /// The registered refusal code; `INPUT_INVALID` with reason `CONSTRAINT` when absent.
    pub code: Option<String>,
    pub help: Option<String>,
    pub extensions: BTreeMap<String, Value>,
}

/// Whether `document` gives the argument `name`: present, with a value other than its default (ATIP-0023 1.1). `arguments`
/// declares the defaults; an argument it does not declare has none.
pub fn is_given(arguments: &[Argument], document: &Map<String, Value>, name: &str) -> bool {
    document.get(name).is_some_and(|value| {
        !arguments
            .iter()
            .find(|argument| argument.name == name)
            .is_some_and(|argument| argument.is_default(value))
    })
}

impl Constraint {
    fn of_names<I, S>(rule: Rule, names: I) -> Constraint
    where
        I: IntoIterator<Item = S>,
        S: Into<String>,
    {
        Constraint {
            rule,
            names: names.into_iter().map(Into::into).collect(),
            when: None,
            targets: Vec::new(),
            code: None,
            help: None,
            extensions: BTreeMap::new(),
        }
    }

    fn of_if<I, S>(
        rule: Rule,
        name: impl Into<String>,
        values: Vec<Value>,
        targets: I,
    ) -> Constraint
    where
        I: IntoIterator<Item = S>,
        S: Into<String>,
    {
        Constraint {
            rule,
            names: Vec::new(),
            when: Some(When {
                name: name.into(),
                values,
            }),
            targets: targets.into_iter().map(Into::into).collect(),
            code: None,
            help: None,
            extensions: BTreeMap::new(),
        }
    }

    /// At least one of `names` is given.
    pub fn at_least_one<I: IntoIterator<Item = S>, S: Into<String>>(names: I) -> Constraint {
        Constraint::of_names(Rule::AtLeastOne, names)
    }

    /// Exactly one of `names` is given.
    pub fn exactly_one<I: IntoIterator<Item = S>, S: Into<String>>(names: I) -> Constraint {
        Constraint::of_names(Rule::ExactlyOne, names)
    }

    /// At most one of `names` is given.
    pub fn at_most_one<I: IntoIterator<Item = S>, S: Into<String>>(names: I) -> Constraint {
        Constraint::of_names(Rule::AtMostOne, names)
    }

    /// When `name` is given (with a value in `values`, when it is not empty), every argument of `require` is.
    pub fn requires<I: IntoIterator<Item = S>, S: Into<String>>(
        name: impl Into<String>,
        values: Vec<Value>,
        require: I,
    ) -> Constraint {
        Constraint::of_if(Rule::Requires, name, values, require)
    }

    /// When `name` is given (with a value in `values`, when it is not empty), no argument of `forbid` is.
    pub fn forbids<I: IntoIterator<Item = S>, S: Into<String>>(
        name: impl Into<String>,
        values: Vec<Value>,
        forbid: I,
    ) -> Constraint {
        Constraint::of_if(Rule::Forbids, name, values, forbid)
    }

    /// The same constraint refused with the registered code `code`.
    pub fn code(mut self, code: impl Into<String>) -> Constraint {
        self.code = Some(code.into());
        self
    }

    /// The same constraint with its description.
    pub fn help(mut self, help: impl Into<String>) -> Constraint {
        self.help = Some(help.into());
        self
    }

    /// Every argument the constraint names.
    pub fn members(&self) -> Vec<&str> {
        self.names
            .iter()
            .chain(self.when.iter().map(|when| &when.name))
            .chain(&self.targets)
            .map(String::as_str)
            .collect()
    }

    /// Whether `document` breaks the constraint. An argument filled from a default or an environment variable is not
    /// given: `document` holds only what the caller gave, and `arguments` declares the defaults that make a value
    /// not given.
    pub fn is_broken(&self, arguments: &[Argument], document: &Map<String, Value>) -> bool {
        let given = |name: &String| is_given(arguments, document, name);
        let count = self.names.iter().filter(|name| given(name)).count();
        match self.rule {
            Rule::AtLeastOne => count < 1,
            Rule::ExactlyOne => count != 1,
            Rule::AtMostOne => count > 1,
            Rule::Requires | Rule::Forbids => {
                let Some(when) = &self.when else {
                    return false;
                };
                let holds = given(&when.name)
                    && (when.values.is_empty()
                        || document.get(&when.name).is_some_and(|value| match value {
                            Value::Array(items) => {
                                items.iter().any(|item| when.values.contains(item))
                            }
                            value => when.values.contains(value),
                        }));
                holds
                    && self
                        .targets
                        .iter()
                        .any(|name| given(name) == (self.rule == Rule::Forbids))
            }
        }
    }
}

impl Serialize for Constraint {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let mut map = serializer.serialize_map(None)?;
        map.serialize_entry("rule", &self.rule)?;
        if let Some(when) = &self.when {
            map.serialize_entry("if", when)?;
            let key = if self.rule == Rule::Requires {
                "require"
            } else {
                "forbid"
            };
            map.serialize_entry(key, &self.targets)?;
        } else {
            map.serialize_entry("names", &self.names)?;
        }
        if let Some(code) = &self.code {
            map.serialize_entry("code", code)?;
        }
        if let Some(help) = &self.help {
            map.serialize_entry("help", help)?;
        }
        for (name, value) in &self.extensions {
            map.serialize_entry(name, value)?;
        }
        map.end()
    }
}

/// A stateless check outside the domain profile and the constraints (ATIP-0023 1.1).
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Validator {
    /// The arguments it inspects.
    pub arguments: Vec<String>,
    /// A registered refusal code.
    pub code: String,
    /// The rule, clearly enough for a caller to build a valid value.
    pub description: String,
    #[serde(flatten)]
    pub extensions: BTreeMap<String, Value>,
}

/// The field selection an output offers (ATIP-0030, ATIP-0029 1).
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Fields {
    /// The JSON Pointer into `data` of the record or the array of records.
    pub records: String,
    /// The selectable paths.
    pub paths: Vec<String>,
    /// The paths every projection keeps.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub keep: Vec<String>,
    /// The paths kept when the caller selects none.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub default: Vec<String>,
}

/// One output of an operation (ATIP-0022 5.3).
#[derive(Debug, Clone, PartialEq)]
pub enum Output {
    /// A report: `data` follows `schemaRef`.
    Report {
        schema_ref: String,
        schema_version: String,
        /// A CLI batch report (CLI catalog only).
        batch: bool,
        when: Option<String>,
        fields: Option<Fields>,
    },
    /// A stream: events follow `eventRef`, the end's `data` follows `schemaRef`.
    Stream {
        schema_ref: String,
        event_ref: String,
        schema_version: String,
        when: Option<String>,
    },
    /// Raw bytes of `mediaType` in CLI text mode; `data` follows `schemaRef` in JSON mode (CLI catalog only).
    Artifact {
        schema_ref: String,
        media_type: String,
        schema_version: String,
        when: Option<String>,
    },
}

/// `#/schemas/<name>`: the reference of the schema `name` in the operation's `schemas` answer.
pub fn schema_ref(name: &str) -> String {
    format!("#/schemas/{name}")
}

impl Output {
    /// A report output whose `data` follows the schema `name`, at schema version `1.0`.
    pub fn report(name: &str) -> Output {
        Output::Report {
            schema_ref: schema_ref(name),
            schema_version: "1.0".to_string(),
            batch: false,
            when: None,
            fields: None,
        }
    }

    /// A stream output: events follow the schema `event`, the end's `data` the schema `result`.
    pub fn stream(result: &str, event: &str) -> Output {
        Output::Stream {
            schema_ref: schema_ref(result),
            event_ref: schema_ref(event),
            schema_version: "1.0".to_string(),
            when: None,
        }
    }
}

impl Serialize for Output {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let mut map = serializer.serialize_map(None)?;
        let (schema_version, when) = match self {
            Output::Report {
                schema_ref,
                schema_version,
                batch,
                when,
                fields,
            } => {
                map.serialize_entry("schemaRef", schema_ref)?;
                if *batch {
                    map.serialize_entry("batch", &true)?;
                }
                if let Some(fields) = fields {
                    map.serialize_entry("fields", fields)?;
                }
                (schema_version, when)
            }
            Output::Stream {
                schema_ref,
                event_ref,
                schema_version,
                when,
            } => {
                map.serialize_entry("kind", "stream")?;
                map.serialize_entry("schemaRef", schema_ref)?;
                map.serialize_entry("eventRef", event_ref)?;
                (schema_version, when)
            }
            Output::Artifact {
                schema_ref,
                media_type,
                schema_version,
                when,
            } => {
                map.serialize_entry("kind", "artifact")?;
                map.serialize_entry("schemaRef", schema_ref)?;
                map.serialize_entry("mediaType", media_type)?;
                (schema_version, when)
            }
        };
        if schema_version != "1.0" {
            map.serialize_entry("schemaVersion", schema_version)?;
        }
        if let Some(when) = when {
            map.serialize_entry("when", when)?;
        }
        map.end()
    }
}

/// `input` of an operation (ATIP-0022 5.1): the size bound, and the CLI batch where offered.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct InputDoc {
    pub max_bytes: u64,
    #[serde(skip_serializing_if = "is_false")]
    pub batch: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub max_items: Option<u64>,
}

/// `planMemory` of a `destructive` operation (ATIP-0041 1.6, ATIP-0022 5.1): the tool keeps the digest of the plan it
/// last showed a party, which may then commit without `planDigest`. Contract `2.1`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct PlanMemory {
    /// CLI only, and required there: where the tool keeps what it remembers.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub directory: Option<String>,
}

/// An `operation` document (ATIP-0022 5.1).
#[derive(Debug, Clone, PartialEq)]
pub struct OperationDoc {
    pub operation: String,
    pub summary: String,
    pub effect: Effect,
    /// The scope of a custom action on a collection; `None` for the standard verbs and root operations.
    pub on: Option<On>,
    /// Required for `write` and `destructive`, absent for `read`.
    pub idempotency: Option<Idempotency>,
    pub effect_note: Option<String>,
    /// Present on a `destructive` operation that remembers the plan it showed.
    pub plan_memory: Option<PlanMemory>,
    /// `async.monitor`: the read operation that reports the work this operation accepts.
    pub monitor: Option<String>,
    pub arguments: Vec<ArgumentItem>,
    pub constraints: Vec<Constraint>,
    pub validators: Vec<Validator>,
    /// The codes it can emit besides the implied ones.
    pub errors: Vec<String>,
    pub outputs: Vec<Output>,
    pub input: InputDoc,
    /// Complete valid input documents.
    pub examples: Vec<Map<String, Value>>,
    pub extensions: BTreeMap<String, Value>,
}

impl Serialize for OperationDoc {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let mut map = serializer.serialize_map(None)?;
        map.serialize_entry("kind", "operation")?;
        map.serialize_entry("operation", &self.operation)?;
        map.serialize_entry("summary", &self.summary)?;
        map.serialize_entry("effect", &self.effect)?;
        if let Some(on) = &self.on {
            map.serialize_entry("on", on)?;
        }
        if let Some(idempotency) = &self.idempotency {
            map.serialize_entry("idempotency", idempotency)?;
        }
        if let Some(note) = &self.effect_note {
            map.serialize_entry("effectNote", note)?;
        }
        if let Some(memory) = &self.plan_memory {
            map.serialize_entry("planMemory", memory)?;
        }
        if let Some(monitor) = &self.monitor {
            let mut asynchronous = Map::new();
            asynchronous.insert("monitor".to_string(), Value::String(monitor.clone()));
            map.serialize_entry("async", &asynchronous)?;
        }
        if !self.arguments.is_empty() {
            map.serialize_entry("arguments", &self.arguments)?;
        }
        if !self.constraints.is_empty() {
            map.serialize_entry("constraints", &self.constraints)?;
        }
        if !self.validators.is_empty() {
            map.serialize_entry("validators", &self.validators)?;
        }
        if !self.errors.is_empty() {
            map.serialize_entry("errors", &self.errors)?;
        }
        map.serialize_entry("outputs", &self.outputs)?;
        map.serialize_entry("input", &self.input)?;
        map.serialize_entry("examples", &self.examples)?;
        for (name, value) in &self.extensions {
            map.serialize_entry(name, value)?;
        }
        map.end()
    }
}

/// A `schemas` document (ATIP-0022 6.1): the output schemas, everything they reach, the derived `Input`, and one `rejects`
/// list per validator.
#[derive(Debug, Clone, PartialEq)]
pub struct SchemasDoc {
    pub operation: String,
    /// By name; `Input` is the derived input schema.
    pub schemas: Map<String, Value>,
    /// Per validator, in order: input documents that pass `Input` and the constraints and that validator refuses.
    pub rejects: Vec<Vec<Map<String, Value>>>,
}

impl Serialize for SchemasDoc {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let mut map = serializer.serialize_map(None)?;
        map.serialize_entry("kind", "schemas")?;
        map.serialize_entry("operation", &self.operation)?;
        map.serialize_entry("schemas", &self.schemas)?;
        if !self.rejects.is_empty() {
            map.serialize_entry("rejects", &self.rejects)?;
        }
        map.end()
    }
}

/// The `data` of the `errors` answer: `{kind: "errors", errors}` (ATIP-0022 1.3).
pub fn errors_doc(rows: &[crate::error::CodeInfo]) -> Value {
    let mut map = Map::new();
    map.insert("kind".to_string(), Value::String("errors".to_string()));
    map.insert(
        "errors".to_string(),
        serde_json::to_value(rows).expect("registry rows serialize"),
    );
    Value::Object(map)
}

/// The `data` of the `warnings` answer: `{kind: "warnings", warnings}` (ATIP-0022 1.4).
pub fn warnings_doc(rows: &[crate::error::WarningInfo]) -> Value {
    let mut map = Map::new();
    map.insert("kind".to_string(), Value::String("warnings".to_string()));
    map.insert(
        "warnings".to_string(),
        serde_json::to_value(rows).expect("warning rows serialize"),
    );
    Value::Object(map)
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;
    #[cfg(feature = "validate")]
    use crate::schema::Shape;
    #[cfg(feature = "validate")]
    use crate::schema::drift::{chooses, holds, lists, validates, variants};

    #[test]
    fn an_argument_leaves_out_every_member_at_its_default() {
        let mut verbose = Argument::new("verbose", "More detail");
        verbose.value_type = ValueType::Integer;
        verbose.default = Some(json!(0));
        verbose.domain = Some(json!({"minimum": 0, "maximum": 2}));
        verbose.cli = Some(Cli {
            short: Some('v'),
            count: true,
            ..Cli::default()
        });
        assert_eq!(
            serde_json::to_value(&verbose).expect("JSON"),
            json!({"name": "verbose", "valueType": "integer", "domain": {"minimum": 0, "maximum": 2},
                "help": "More detail", "cli": {"short": "v", "count": true}})
        );
        let mut quiet = Argument::new("quiet", "Quiet");
        quiet.value_type = ValueType::Boolean;
        quiet.default = Some(json!(false));
        quiet.cli = Some(Cli::default());
        assert_eq!(
            serde_json::to_value(&quiet).expect("JSON"),
            json!({"name": "quiet", "valueType": "boolean", "help": "Quiet"})
        );
    }

    #[test]
    fn a_constraint_serializes_by_its_rule_and_judges_a_document() {
        let at_most = Constraint::at_most_one(["limit", "all"]);
        assert_eq!(
            serde_json::to_value(&at_most).expect("JSON"),
            json!({"rule": "atMostOne", "names": ["limit", "all"]})
        );
        let doc = |value: Value| value.as_object().cloned().expect("an object");
        let mut limit = Argument::new("limit", "Limit");
        limit.value_type = ValueType::Integer;
        limit.default = Some(json!(20));
        let mut all = Argument::new("all", "All");
        all.value_type = ValueType::Boolean;
        let arguments = [limit, all];
        assert!(at_most.is_broken(&arguments, &doc(json!({"limit": 2, "all": true}))));
        assert!(!at_most.is_broken(&arguments, &doc(json!({"limit": 2, "all": false}))));
        // A value equal to the declared default gives nothing.
        assert!(!at_most.is_broken(&arguments, &doc(json!({"limit": 20, "all": true}))));
        let requires = Constraint::requires("format", vec![json!("csv")], ["delimiter"])
            .code("FORMAT_INVALID");
        assert_eq!(
            serde_json::to_value(&requires).expect("JSON"),
            json!({"rule": "requires", "if": {"name": "format", "in": ["csv"]}, "require": ["delimiter"], "code": "FORMAT_INVALID"})
        );
        assert!(requires.is_broken(&[], &doc(json!({"format": "csv"}))));
        assert!(!requires.is_broken(&[], &doc(json!({"format": "json"}))));
        assert!(!requires.is_broken(&[], &doc(json!({"format": "csv", "delimiter": ";"}))));
        assert_eq!(requires.members(), ["format", "delimiter"]);
        let forbids = Constraint::forbids("format", Vec::new(), ["delimiter"]);
        assert_eq!(
            serde_json::to_value(&forbids).expect("JSON"),
            json!({"rule": "forbids", "if": {"name": "format"}, "forbid": ["delimiter"]})
        );
    }

    #[test]
    fn documents_carry_their_kind_and_omit_defaults() {
        let tag = TreeEntry {
            operation: "members.tag".into(),
            summary: "Tag".into(),
            effect: Effect::Write,
            on: Some(On::Item),
        };
        let members = CollectionDoc {
            collection: "members".into(),
            summary: "Members".into(),
            parent: None,
            singleton: false,
            singular: None,
            item: Some(schema_ref("Member")),
            query: Some(Query {
                default_sort: Vec::new(),
                fields: vec![QueryField {
                    name: "role".into(),
                    value_type: ValueType::Enum,
                    possible_values: vec!["lead".into(), "member".into()],
                    domain: None,
                    repeatable: false,
                    operators: vec!["$eq".into(), "$in".into()],
                    sortable: false,
                    help: "The role".into(),
                }],
                relations: Vec::new(),
                limits: Limits {
                    depth: 1,
                    conditions: 4,
                    list_items: 10,
                    max_limit: 100,
                },
            }),
            guides: vec!["members".into()],
            operations: vec![tag.clone()],
            extensions: BTreeMap::new(),
        };
        let tree = TreeDoc {
            binding: Binding::Cli,
            level: Level::L2,
            surface: "v1".into(),
            arguments: Vec::new(),
            collections: vec![members.clone()],
            groups: vec![Group {
                group: "people".into(),
                summary: "People".into(),
                collections: vec!["members".into()],
            }],
            verbs: Vec::new(),
            query: None,
            operations: vec![tag],
            extensions: BTreeMap::new(),
        };
        let query = json!({"fields": [{"name": "role", "valueType": "enum", "possibleValues": ["lead", "member"],
            "operators": ["$eq", "$in"], "help": "The role"}],
            "limits": {"depth": 1, "conditions": 4, "listItems": 10, "maxLimit": 100}});
        assert_eq!(
            serde_json::to_value(&tree).expect("JSON"),
            json!({"kind": "tree", "binding": "cli", "level": "L2", "surface": "v1",
                "collections": [{"collection": "members", "summary": "Members", "item": "#/schemas/Member", "query": query}],
                "groups": [{"group": "people", "summary": "People", "collections": ["members"]}],
                "operations": [{"operation": "members.tag", "summary": "Tag", "effect": "write", "on": "item"}]})
        );
        let document = serde_json::to_value(&members).expect("JSON");
        assert_eq!(document["guides"], json!(["members"]));
        assert_eq!(
            document["operations"],
            json!([{"operation": "members.tag", "summary": "Tag", "effect": "write", "on": "item"}])
        );
        let op = OperationDoc {
            operation: "members.get".into(),
            summary: "Show".into(),
            effect: Effect::Read,
            on: None,
            idempotency: None,
            effect_note: None,
            plan_memory: None,
            monitor: None,
            arguments: vec![ArgumentItem::Named("id".into())],
            constraints: Vec::new(),
            validators: Vec::new(),
            errors: Vec::new(),
            outputs: vec![Output::report("Member")],
            input: InputDoc {
                max_bytes: 4096,
                batch: false,
                max_items: None,
            },
            examples: vec![Map::new()],
            extensions: BTreeMap::new(),
        };
        assert_eq!(
            serde_json::to_value(&op).expect("JSON"),
            json!({"kind": "operation", "operation": "members.get", "summary": "Show", "effect": "read",
                "arguments": ["id"], "outputs": [{"schemaRef": "#/schemas/Member"}], "input": {"maxBytes": 4096},
                "examples": [{}]})
        );
    }

    fn extensions() -> BTreeMap<String, Value> {
        BTreeMap::from([("x-acme".to_string(), json!(1))])
    }

    fn full_argument() -> Argument {
        Argument {
            name: "format".to_string(),
            value_type: ValueType::Enum,
            possible_values: vec!["csv".to_string()],
            required: true,
            repeatable: true,
            default: Some(json!("csv")),
            default_note: Some("From the file name.".to_string()),
            domain: Some(json!({"minLength": 1})),
            help: "The format".to_string(),
            cli: Some(full_cli()),
            extensions: extensions(),
        }
    }

    fn full_cli() -> Cli {
        Cli {
            position: Some(0),
            variadic: true,
            short: Some('f'),
            value_name: Some("FORMAT".to_string()),
            env: Some("ACME_FORMAT".to_string()),
            comma_list: true,
            count: true,
            extensions: extensions(),
        }
    }

    fn full_query() -> Query {
        Query {
            default_sort: vec!["-name".to_string()],
            fields: vec![QueryField {
                name: "name".to_string(),
                value_type: ValueType::Enum,
                possible_values: vec!["a".to_string()],
                domain: Some(json!({"minLength": 1})),
                repeatable: true,
                operators: vec!["$eq".to_string()],
                sortable: true,
                help: "The name".to_string(),
            }],
            relations: vec![Relation {
                name: "owner".to_string(),
                collection: "members".to_string(),
                many: true,
                max_limit: Some(10),
                default_limit: Some(5),
                fields: Some(vec!["name".to_string()]),
            }],
            limits: Limits {
                depth: 1,
                conditions: 1,
                list_items: 1,
                max_limit: 1,
            },
        }
    }

    fn full_collection() -> CollectionDoc {
        CollectionDoc {
            collection: "pages".to_string(),
            summary: "Pages".to_string(),
            parent: Some("sites".to_string()),
            singleton: true,
            singular: Some("page".to_string()),
            item: Some(schema_ref("Page")),
            query: Some(full_query()),
            guides: vec!["pages".to_string()],
            operations: vec![TreeEntry {
                operation: "pages.get".to_string(),
                summary: "Read a page".to_string(),
                effect: Effect::Read,
                on: Some(On::Item),
            }],
            extensions: extensions(),
        }
    }

    fn empty_collection() -> CollectionDoc {
        CollectionDoc {
            collection: String::new(),
            summary: String::new(),
            parent: None,
            singleton: false,
            singular: None,
            item: None,
            query: None,
            guides: Vec::new(),
            operations: Vec::new(),
            extensions: BTreeMap::new(),
        }
    }

    #[cfg(feature = "validate")]
    #[test]
    fn every_value_of_an_enum_is_one_the_catalog_schema_lists() {
        lists(
            "Binding",
            Shape::Catalog,
            &["/$defs/binding"],
            &variants!(Binding: Cli Http Mcp),
        );
        lists(
            "Level",
            Shape::Catalog,
            &["/$defs/level"],
            &variants!(Level: L1 L2),
        );
        lists(
            "Effect",
            Shape::Catalog,
            &["/$defs/effect"],
            &variants!(Effect: Read Write Destructive),
        );
        lists(
            "Idempotency",
            Shape::Catalog,
            &["/$defs/idempotency"],
            &variants!(Idempotency: ReplaySafe ContentKeyed Appends Once),
        );
        lists(
            "ValueType",
            Shape::Catalog,
            &["/$defs/argument/properties/valueType"],
            &variants!(ValueType: Boolean Integer Number String Path Enum Json),
        );
        lists(
            "On",
            Shape::Catalog,
            &["/$defs/on"],
            &variants!(On: Collection Item),
        );
        lists(
            "Rule",
            Shape::Catalog,
            &[
                "/$defs/constraintNames/properties/rule",
                "/$defs/constraintRequires/properties/rule",
                "/$defs/constraintForbids/properties/rule",
            ],
            &variants!(Rule: AtLeastOne ExactlyOne AtMostOne Requires Forbids),
        );
    }

    #[cfg(feature = "validate")]
    #[test]
    fn the_arguments_of_an_operation_write_the_members_of_their_schemas() {
        holds(
            "Argument",
            (Shape::Catalog, "/$defs/argument"),
            &full_argument(),
            &Argument {
                name: String::new(),
                value_type: ValueType::String,
                possible_values: Vec::new(),
                required: false,
                repeatable: false,
                default: None,
                default_note: None,
                domain: None,
                help: String::new(),
                cli: None,
                extensions: BTreeMap::new(),
            },
            &[],
        );
        holds(
            "Cli",
            (Shape::Catalog, "/$defs/cli"),
            &full_cli(),
            &Cli {
                position: None,
                variadic: false,
                short: None,
                value_name: None,
                env: None,
                comma_list: false,
                count: false,
                extensions: BTreeMap::new(),
            },
            &[],
        );
        let items = [
            ArgumentItem::Defined(Box::new(full_argument())),
            ArgumentItem::Named("limit".to_string()),
        ];
        for item in &items {
            let def = match item {
                ArgumentItem::Defined(_) => "/$defs/argument",
                ArgumentItem::Named(_) => "/$defs/argumentName",
            };
            validates(Shape::Catalog, def, item);
        }
        chooses(
            "ArgumentItem",
            Shape::Catalog,
            "/$defs/operation/properties/arguments/items",
            &["#/$defs/argument", "#/$defs/argumentName"],
        );
    }

    #[cfg(feature = "validate")]
    #[test]
    fn a_collection_and_its_query_write_the_members_of_their_schemas() {
        let full = full_collection();
        holds(
            "CollectionDoc",
            (Shape::Catalog, "/$defs/collection"),
            &full,
            &empty_collection(),
            &[],
        );
        holds(
            "CollectionSummary",
            (Shape::Catalog, "/$defs/collectionSummary"),
            &full.summary_value(),
            &empty_collection().summary_value(),
            &[],
        );
        holds(
            "TreeEntry",
            (Shape::Catalog, "/$defs/treeEntry"),
            &full.operations[0],
            &TreeEntry {
                operation: String::new(),
                summary: String::new(),
                effect: Effect::Read,
                on: None,
            },
            &[],
        );
        let query = full_query();
        holds(
            "Query",
            (Shape::Catalog, "/$defs/query"),
            &query,
            &Query {
                default_sort: Vec::new(),
                fields: Vec::new(),
                relations: Vec::new(),
                limits: query.limits,
            },
            &[],
        );
        holds(
            "QueryField",
            (Shape::Catalog, "/$defs/queryField"),
            &query.fields[0],
            &QueryField {
                name: String::new(),
                value_type: ValueType::String,
                possible_values: Vec::new(),
                domain: None,
                repeatable: false,
                operators: Vec::new(),
                sortable: false,
                help: String::new(),
            },
            &[],
        );
        holds(
            "Relation",
            (Shape::Catalog, "/$defs/queryRelation"),
            &query.relations[0],
            &Relation {
                name: String::new(),
                collection: String::new(),
                many: false,
                max_limit: None,
                default_limit: None,
                fields: None,
            },
            &[],
        );
        holds(
            "Limits",
            (Shape::Catalog, "/$defs/queryLimits"),
            &query.limits,
            &Limits {
                depth: 0,
                conditions: 0,
                list_items: 0,
                max_limit: 0,
            },
            &[],
        );
    }

    #[cfg(feature = "validate")]
    #[test]
    fn the_tree_and_the_schemas_documents_write_the_members_of_their_schemas() {
        holds(
            "TreeDoc",
            (Shape::Catalog, "/$defs/tree"),
            &TreeDoc {
                binding: Binding::Cli,
                level: Level::L2,
                surface: "v1".to_string(),
                arguments: vec![full_argument()],
                collections: vec![full_collection()],
                groups: vec![Group {
                    group: "content".to_string(),
                    summary: "Content".to_string(),
                    collections: vec!["pages".to_string()],
                }],
                verbs: vec![VerbDecl {
                    verb: "tag".to_string(),
                    like: "update".to_string(),
                    meaning: "Add a tag".to_string(),
                    why: "update replaces the tags".to_string(),
                }],
                query: Some("read a page".to_string()),
                operations: full_collection().operations,
                extensions: extensions(),
            },
            &TreeDoc {
                binding: Binding::Cli,
                level: Level::L1,
                surface: String::new(),
                arguments: Vec::new(),
                collections: Vec::new(),
                groups: Vec::new(),
                verbs: Vec::new(),
                query: None,
                operations: Vec::new(),
                extensions: BTreeMap::new(),
            },
            &[],
        );
        let input = Map::from_iter([("format".to_string(), json!("csv"))]);
        holds(
            "SchemasDoc",
            (Shape::Catalog, "/$defs/schemas"),
            &SchemasDoc {
                operation: "pages.get".to_string(),
                schemas: Map::from_iter([("Input".to_string(), json!({"type": "object"}))]),
                rejects: vec![vec![input]],
            },
            &SchemasDoc {
                operation: String::new(),
                schemas: Map::new(),
                rejects: Vec::new(),
            },
            &[],
        );
    }

    #[cfg(feature = "validate")]
    #[test]
    fn an_operation_and_its_parts_write_the_members_of_their_schemas() {
        let fields = Fields {
            records: "/items".to_string(),
            paths: vec!["name".to_string()],
            keep: vec!["id".to_string()],
            default: vec!["name".to_string()],
        };
        holds(
            "Fields",
            (Shape::Catalog, "/$defs/fields"),
            &fields,
            &Fields {
                records: String::new(),
                paths: Vec::new(),
                keep: Vec::new(),
                default: Vec::new(),
            },
            &[],
        );

        let report = Output::Report {
            schema_ref: schema_ref("Page"),
            schema_version: "1.1".to_string(),
            batch: true,
            when: Some("quiet is true".to_string()),
            fields: Some(fields),
        };
        let stream = Output::Stream {
            schema_ref: schema_ref("Page"),
            event_ref: schema_ref("Line"),
            schema_version: "1.1".to_string(),
            when: Some("follow is true".to_string()),
        };
        let artifact = Output::Artifact {
            schema_ref: schema_ref("Page"),
            media_type: "text/csv".to_string(),
            schema_version: "1.1".to_string(),
            when: Some("raw is true".to_string()),
        };
        holds(
            "Output::Report",
            (Shape::Catalog, "/$defs/outputReport"),
            &report,
            &Output::Report {
                schema_ref: String::new(),
                schema_version: "1.0".to_string(),
                batch: false,
                when: None,
                fields: None,
            },
            // `report` is the default kind
            &["kind"],
        );
        holds(
            "Output::Stream",
            (Shape::Catalog, "/$defs/outputStream"),
            &stream,
            &Output::Stream {
                schema_ref: String::new(),
                event_ref: String::new(),
                schema_version: "1.0".to_string(),
                when: None,
            },
            &[],
        );
        holds(
            "Output::Artifact",
            (Shape::Catalog, "/$defs/outputArtifact"),
            &artifact,
            &Output::Artifact {
                schema_ref: String::new(),
                media_type: String::new(),
                schema_version: "1.0".to_string(),
                when: None,
            },
            &[],
        );
        let outputs = [report, stream, artifact];
        let defs: Vec<&str> = outputs
            .iter()
            .map(|output| match output {
                Output::Report { .. } => "#/$defs/outputReport",
                Output::Stream { .. } => "#/$defs/outputStream",
                Output::Artifact { .. } => "#/$defs/outputArtifact",
            })
            .collect();
        chooses("Output", Shape::Catalog, "/$defs/output", &defs);

        let when = When {
            name: "format".to_string(),
            values: vec![json!("csv")],
        };
        holds(
            "When",
            (Shape::Catalog, "/$defs/constraintCondition"),
            &when,
            &When {
                name: String::new(),
                values: Vec::new(),
            },
            &[],
        );
        let constraint = |rule, when: Option<When>, full: bool| Constraint {
            rule,
            names: if full && when.is_none() {
                vec!["from".to_string(), "to".to_string()]
            } else {
                Vec::new()
            },
            targets: if full && when.is_some() {
                vec!["delimiter".to_string()]
            } else {
                Vec::new()
            },
            when,
            code: full.then(|| "INPUT_CONFLICT".to_string()),
            help: full.then(|| "Give one.".to_string()),
            extensions: if full { extensions() } else { BTreeMap::new() },
        };
        for (def, rule, condition) in [
            ("/$defs/constraintNames", Rule::AtMostOne, None),
            (
                "/$defs/constraintRequires",
                Rule::Requires,
                Some(when.clone()),
            ),
            ("/$defs/constraintForbids", Rule::Forbids, Some(when)),
        ] {
            holds(
                "Constraint",
                (Shape::Catalog, def),
                &constraint(rule, condition.clone(), true),
                &constraint(rule, condition, false),
                &[],
            );
        }

        let validator = Validator {
            arguments: vec!["from".to_string()],
            code: "RANGE_INVALID".to_string(),
            description: "from is before to".to_string(),
            extensions: extensions(),
        };
        holds(
            "Validator",
            (Shape::Catalog, "/$defs/validator"),
            &validator,
            &Validator {
                arguments: Vec::new(),
                code: String::new(),
                description: String::new(),
                extensions: BTreeMap::new(),
            },
            &[],
        );
        let input = InputDoc {
            max_bytes: 1024,
            batch: true,
            max_items: Some(10),
        };
        let empty_input = InputDoc {
            max_bytes: 0,
            batch: false,
            max_items: None,
        };
        holds(
            "InputDoc",
            (Shape::Catalog, "/$defs/input"),
            &input,
            &empty_input,
            &[],
        );
        holds(
            "OperationDoc",
            (Shape::Catalog, "/$defs/operation"),
            &OperationDoc {
                operation: "pages.delete".to_string(),
                summary: "Delete a page".to_string(),
                effect: Effect::Destructive,
                on: Some(On::Item),
                idempotency: Some(Idempotency::Once),
                effect_note: Some("Its history goes too.".to_string()),
                plan_memory: Some(PlanMemory {
                    directory: Some(".tool/plans".to_string()),
                }),
                monitor: Some("jobs.get".to_string()),
                arguments: vec![ArgumentItem::Named("id".to_string())],
                constraints: vec![constraint(Rule::AtMostOne, None, true)],
                validators: vec![validator],
                errors: vec!["PAGE_NOT_FOUND".to_string()],
                outputs: outputs.to_vec(),
                input,
                examples: vec![Map::new()],
                extensions: extensions(),
            },
            &OperationDoc {
                operation: String::new(),
                summary: String::new(),
                effect: Effect::Read,
                on: None,
                idempotency: None,
                effect_note: None,
                plan_memory: None,
                monitor: None,
                arguments: Vec::new(),
                constraints: Vec::new(),
                validators: Vec::new(),
                errors: Vec::new(),
                outputs: Vec::new(),
                input: empty_input,
                examples: Vec::new(),
                extensions: BTreeMap::new(),
            },
            &[],
        );
    }
}
