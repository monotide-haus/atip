//! A tool's catalog as its `schema` answers hold it, and every surface derived from it (ATIP-0019 3.1, ATIP-0025 2.1, ATIP-0022 6.1;
//! ATIP-0031 6 and ATIP-0032 3; ATIP-0037 1, ATIP-0052 1).
//!
//! [`Catalog`] holds the `data` of the tree, collection, operation, `schemas`, `errors` and `warnings` answers as JSON,
//! the form every binding serves them in, so one value serves a tool that builds its documents ([`crate::doc`]) and a
//! checker that reads them. From it:
//!
//! - [`Catalog::full_arguments`], [`derive_input`] and [`Catalog::operation_schemas`]: an operation's full argument
//!   set, its `Input` schema and the layered `Where*` and `Include` schemas of its collection's `query` registry;
//! - [`Catalog::project`]: the catalog a binding serves, from the CLI catalog (no `cli`, no batch, no artifact, no
//!   operation with a `path` argument where tool and caller share no file system);
//! - [`Catalog::schema_answer`]: what the `schema` operation answers for its arguments, `search` included;
//! - [`Catalog::route`], [`Catalog::methods`]: the HTTP route and methods an operation folds into;
//! - [`Catalog::openapi`]: the OpenAPI 3.2.1 document of `GET {base}/{surface}/openapi.json`.
//!
//! Each derivation is a pure function of the catalog, in catalog order, and agrees with `scripts/check.ts`.

use std::collections::{BTreeMap, BTreeSet};

use serde_json::{Map, Value, json};

use crate::bundle;
use crate::doc::{Binding, ValueType};
use crate::error::{Error, pointer_tokens};
use crate::id;
use crate::outcome::{code_statuses, status_description};
use crate::schema::{CONTRACT, CONTRACT_VERSION, MINORS};
use crate::step::{CONTROL_ARGUMENTS, Step};

/// The largest integer every JSON parser reads exactly, `2^53 − 1` (ATIP-0019 2).
pub const SAFE_INTEGER: i64 = 9_007_199_254_740_991;

/// The domain of `id` and `parent` (ATIP-0018 1.4): non-empty, of the RFC 3986 unreserved characters and `:` and `@`.
pub const ID_PATTERN: &str = "^[A-Za-z0-9._~:@-]+$";

/// The domain of `idempotencyKey` (ATIP-0019 4.1): 1 to 255 printable ASCII characters, no space, no control character.
pub const IDEMPOTENCY_KEY_PATTERN: &str = "^[!-~]{1,255}$";

/// One reserved argument (ATIP-0019 4.1): its fixed shape, whether it is a control argument, and the core code an operation
/// that declares it can emit.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ReservedArgument {
    pub name: &'static str,
    pub value_type: ValueType,
    pub repeatable: bool,
    /// The `domain.minimum` the shape fixes (`limit`).
    pub minimum: Option<i64>,
    /// The `domain.pattern` the shape fixes (`id`, `parent`, `idempotencyKey`).
    pub pattern: Option<&'static str>,
    /// One of the six control arguments (ATIP-0019 4.2).
    pub control: bool,
    /// The core code the feature implies (ATIP-0022 5.2).
    pub code: Option<&'static str>,
}

const fn reserved(
    name: &'static str,
    value_type: ValueType,
    control: bool,
    code: Option<&'static str>,
) -> ReservedArgument {
    ReservedArgument {
        name,
        value_type,
        repeatable: false,
        minimum: None,
        pattern: None,
        control,
        code,
    }
}

/// The reserved arguments of ATIP-0019 4.1, in the spec's order.
pub const RESERVED_ARGUMENTS: [ReservedArgument; 15] = [
    ReservedArgument {
        pattern: Some(ID_PATTERN),
        ..reserved("id", ValueType::String, false, None)
    },
    ReservedArgument {
        pattern: Some(ID_PATTERN),
        ..reserved("parent", ValueType::String, false, None)
    },
    reserved("where", ValueType::Json, false, None),
    ReservedArgument {
        repeatable: true,
        ..reserved("sort", ValueType::String, false, None)
    },
    reserved("include", ValueType::Json, false, None),
    reserved("commit", ValueType::Boolean, true, Some("PLAN_STALE")),
    reserved("planDigest", ValueType::String, true, Some("PLAN_STALE")),
    ReservedArgument {
        minimum: Some(1),
        ..reserved("limit", ValueType::Integer, true, None)
    },
    reserved("cursor", ValueType::String, true, Some("CURSOR_INVALID")),
    reserved("all", ValueType::Boolean, true, None),
    ReservedArgument {
        repeatable: true,
        ..reserved("fields", ValueType::String, true, None)
    },
    reserved("dryRun", ValueType::Boolean, false, None),
    ReservedArgument {
        pattern: Some(IDEMPOTENCY_KEY_PATTERN),
        ..reserved(
            "idempotencyKey",
            ValueType::String,
            false,
            Some("IDEMPOTENCY_KEY_CONFLICT"),
        )
    },
    reserved("wait", ValueType::Boolean, false, None),
    reserved("timeout", ValueType::String, false, None),
];

/// The reserved argument named `name`.
pub fn reserved_argument(name: &str) -> Option<&'static ReservedArgument> {
    RESERVED_ARGUMENTS
        .iter()
        .find(|reserved| reserved.name == name)
}

impl ReservedArgument {
    /// The `domain` the shape fixes, `None` when it fixes none.
    pub fn domain(&self) -> Option<Value> {
        let mut domain = Map::new();
        if let Some(minimum) = self.minimum {
            domain.insert("minimum".into(), json!(minimum));
        }
        if let Some(pattern) = self.pattern {
            domain.insert("pattern".into(), json!(pattern));
        }
        (!domain.is_empty()).then_some(Value::Object(domain))
    }

    /// The argument object of the bare shape: `{name, valueType, repeatable?, domain?}`.
    pub fn to_value(&self) -> Value {
        let mut argument = Map::new();
        argument.insert("name".into(), json!(self.name));
        argument.insert("valueType".into(), json!(self.value_type.as_str()));
        if self.repeatable {
            argument.insert("repeatable".into(), json!(true));
        }
        if let Some(domain) = self.domain() {
            argument.insert("domain".into(), domain);
        }
        Value::Object(argument)
    }
}

/// The core codes an operation leaves implied (ATIP-0022 5.2): the ones every operation has, the code of each reserved
/// argument it declares, and `BATCH_INCOMPLETE` for a CLI batch. `arguments` is its full argument set.
pub fn implied_codes(operation: &Value, arguments: &[Value]) -> Vec<&'static str> {
    let mut codes = vec![
        "INPUT_INVALID",
        "INPUT_CONFLICT",
        "INPUT_TOO_LARGE",
        "OPERATION_NOT_FOUND",
        "OPERATION_REQUIRED",
        "AUTHENTICATION_REQUIRED",
        "INTERNAL",
    ];
    for argument in arguments {
        if let Some(code) = reserved_argument(name_of(argument)).and_then(|reserved| reserved.code)
            && !codes.contains(&code)
        {
            codes.push(code);
        }
    }
    if operation["input"]["batch"] == json!(true) {
        codes.push("BATCH_INCOMPLETE");
    }
    codes
}

/// The `name` of an argument object.
pub fn name_of(argument: &Value) -> &str {
    argument["name"].as_str().unwrap_or_default()
}

/// The `valueType` of an argument object, `string` when absent.
pub fn value_type_of(argument: &Value) -> &str {
    argument["valueType"].as_str().unwrap_or("string")
}

/// Whether an argument object is repeatable.
pub fn is_repeatable(argument: &Value) -> bool {
    argument["repeatable"] == json!(true)
}

/// Whether an argument object is required.
pub fn is_required(argument: &Value) -> bool {
    argument["required"] == json!(true)
}

/// Whether `value` is the default of an argument object (ATIP-0019 1.1, ATIP-0023 1.1): `false` for a boolean, the `default` it
/// states for any other argument, none for one without.
pub fn is_default(argument: &Value, value: &Value) -> bool {
    if value_type_of(argument) == "boolean" {
        return *value == Value::Bool(false);
    }
    match (argument.get("default"), value) {
        (Some(Value::Number(default)), Value::Number(value)) => {
            default == value || default.as_f64() == value.as_f64()
        }
        (Some(default), value) => default == value,
        (None, _) => false,
    }
}

/// The items of a JSON array, none for anything else.
pub fn list(value: &Value) -> &[Value] {
    value.as_array().map_or(&[], Vec::as_slice)
}

/// The schema of one value of an argument or queryable field (ATIP-0019 3.1): its value type (an `integer` within
/// ±(2^53−1) unless its domain bounds it), `possibleValues`, and the keywords of its domain.
pub fn value_schema(argument: &Value) -> Value {
    let mut schema = Map::new();
    let domain = argument["domain"].as_object();
    let has = |key: &str| domain.is_some_and(|domain| domain.contains_key(key));
    match value_type_of(argument) {
        "boolean" => {
            schema.insert("type".into(), json!("boolean"));
        }
        "integer" => {
            schema.insert("type".into(), json!("integer"));
            if !has("minimum") && !has("exclusiveMinimum") {
                schema.insert("minimum".into(), json!(-SAFE_INTEGER));
            }
            if !has("maximum") && !has("exclusiveMaximum") {
                schema.insert("maximum".into(), json!(SAFE_INTEGER));
            }
        }
        "number" => {
            schema.insert("type".into(), json!("number"));
        }
        "enum" => {
            schema.insert("type".into(), json!("string"));
            schema.insert(
                "enum".into(),
                argument
                    .get("possibleValues")
                    .cloned()
                    .unwrap_or_else(|| json!([])),
            );
        }
        "json" => {
            schema.insert(
                "type".into(),
                json!(["string", "number", "boolean", "object", "array"]),
            );
        }
        _ => {
            schema.insert("type".into(), json!("string"));
        }
    }
    for (key, value) in domain.into_iter().flatten() {
        schema.insert(key.clone(), value.clone());
    }
    Value::Object(schema)
}

/// The `Input` schema an operation's full argument set derives (ATIP-0019 3.1): an object with one property per argument
/// (`where` and `include` as `$ref`s to the layered schemas of ATIP-0031 6 and ATIP-0032 3; an array of the value schema for a repeatable
/// argument, `minItems: 1` when it is also required; `limit.maximum` the collection's `query.limits.maxLimit`; `help` as
/// `description`; `default`), closed, `required` the required arguments in order. `query` is the registry of the
/// operation's collection.
pub fn derive_input(arguments: &[Value], query: Option<&Value>) -> Value {
    let mut properties = Map::new();
    let mut required = Vec::new();
    for argument in arguments {
        let name = name_of(argument);
        let property = match name {
            "where" => json!({"$ref": "#/schemas/Where"}),
            "include" => json!({"$ref": "#/schemas/Include"}),
            _ => {
                let mut element = value_schema(argument);
                if let (Some(object), Some(max)) = (
                    element.as_object_mut().filter(|_| name == "limit"),
                    query.and_then(|query| query["limits"].get("maxLimit")),
                ) {
                    object.insert("maximum".into(), max.clone());
                }
                let mut property = if is_repeatable(argument) {
                    let mut array = Map::new();
                    array.insert("type".into(), json!("array"));
                    array.insert("items".into(), element);
                    if is_required(argument) {
                        array.insert("minItems".into(), json!(1));
                    }
                    array
                } else {
                    match element {
                        Value::Object(element) => element,
                        _ => Map::new(),
                    }
                };
                if let Some(help) = argument.get("help").filter(|help| help.is_string()) {
                    property.insert("description".into(), help.clone());
                }
                if let Some(default) = argument.get("default") {
                    property.insert("default".into(), default.clone());
                }
                Value::Object(property)
            }
        };
        properties.insert(name.to_string(), property);
        if is_required(argument) {
            required.push(json!(name));
        }
    }
    let mut input = Map::new();
    input.insert("type".into(), json!("object"));
    input.insert("additionalProperties".into(), json!(false));
    input.insert("properties".into(), Value::Object(properties));
    if !required.is_empty() {
        input.insert("required".into(), Value::Array(required));
    }
    Value::Object(input)
}

/// The operand of one comparison operator on a field (ATIP-0031 2 rule 3, 6 rule 1).
fn operand_schema(operator: &str, field: &Value, scalar: &Value, limits: &Value) -> Value {
    match operator {
        "$in" | "$nin" => json!({"type": "array", "items": scalar, "minItems": 1,
            "maxItems": limits["listItems"], "uniqueItems": true}),
        "$exists" => json!({"type": "boolean"}),
        "$contains" if !is_repeatable(field) => json!({"type": "string", "minLength": 1}),
        "$startsWith" => json!({"type": "string", "minLength": 1}),
        _ => scalar.clone(),
    }
}

/// `WhereField<k>`: the condition of one queryable field, an `anyOf` of the bare scalar (when `$eq` is allowed) and a
/// closed object of its operators (ATIP-0031 6 rule 1).
fn field_condition(field: &Value, limits: &Value) -> Value {
    let mut scalar_field = field.clone();
    if let Some(object) = scalar_field.as_object_mut() {
        object.remove("repeatable");
    }
    let scalar = value_schema(&scalar_field);
    let operators: Vec<&str> = list(&field["operators"])
        .iter()
        .filter_map(Value::as_str)
        .collect();
    let properties: Map<String, Value> = operators
        .iter()
        .map(|operator| {
            (
                (*operator).to_string(),
                operand_schema(operator, field, &scalar, limits),
            )
        })
        .collect();
    let object = json!({"type": "object", "minProperties": 1, "additionalProperties": false,
        "properties": properties});
    if operators.contains(&"$eq") {
        json!({"anyOf": [scalar, object]})
    } else {
        object
    }
}

/// The field conditions and the levels `0..=depth` of one registry, under the names `field(k)` and `level(d)` (ATIP-0031 6
/// rule 1): every level below the root refuses an empty object; the root level, the only one `Where` refers to, takes
/// `{}`.
fn where_layers(
    query: &Value,
    field: &dyn Fn(usize) -> String,
    level: &dyn Fn(u64) -> String,
    out: &mut Map<String, Value>,
) {
    let limits = &query["limits"];
    let mut base = Map::new();
    for (k, queryable) in list(&query["fields"]).iter().enumerate() {
        out.insert(field(k), field_condition(queryable, limits));
        base.insert(
            name_of(queryable).to_string(),
            json!({"$ref": format!("#/schemas/{}", field(k))}),
        );
    }
    let depth = limits["depth"].as_u64().unwrap_or_default();
    let closed = |d: u64, properties: Map<String, Value>| {
        if d < depth {
            json!({"type": "object", "minProperties": 1, "additionalProperties": false, "properties": properties})
        } else {
            json!({"type": "object", "additionalProperties": false, "properties": properties})
        }
    };
    out.insert(level(0), closed(0, base.clone()));
    for d in 1..=depth {
        let below = json!({"$ref": format!("#/schemas/{}", level(d - 1))});
        let mut properties = base.clone();
        let array = json!({"type": "array", "minItems": 1, "maxItems": limits["listItems"], "items": below});
        properties.insert("$and".into(), array.clone());
        properties.insert("$or".into(), array);
        properties.insert("$not".into(), below);
        out.insert(level(d), closed(d, properties));
    }
}

/// The keywords whose value is one schema.
pub(crate) const SCHEMA_KEYWORDS: [&str; 11] = [
    "items",
    "additionalProperties",
    "contains",
    "propertyNames",
    "not",
    "if",
    "then",
    "else",
    "unevaluatedProperties",
    "unevaluatedItems",
    "contentSchema",
];
/// The keywords whose value is a list of schemas.
pub(crate) const LIST_KEYWORDS: [&str; 4] = ["allOf", "anyOf", "oneOf", "prefixItems"];
/// The keywords whose value maps names to schemas.
pub(crate) const MAP_KEYWORDS: [&str; 4] = [
    "properties",
    "patternProperties",
    "$defs",
    "dependentSchemas",
];

/// Calls `visit` on every schema of `node` in a schema position (the node itself, and every keyword value that is a
/// schema), never on a property that merely has a keyword's name. The walk keeps its own stack, so a deeply nested
/// schema never overflows the thread's.
pub fn walk_schemas<'v>(node: &'v Value, visit: &mut impl FnMut(&'v Map<String, Value>)) {
    let mut todo = vec![node];
    while let Some(node) = todo.pop() {
        let Some(object) = node.as_object() else {
            continue;
        };
        visit(object);
        for key in SCHEMA_KEYWORDS {
            todo.extend(object.get(key));
        }
        for key in LIST_KEYWORDS {
            todo.extend(list(object.get(key).unwrap_or(&Value::Null)));
        }
        for key in MAP_KEYWORDS {
            if let Some(children) = object.get(key).and_then(Value::as_object) {
                todo.extend(children.values());
            }
        }
    }
}

/// [`walk_schemas`] with each schema mutable.
pub fn walk_schemas_mut(node: &mut Value, visit: &mut impl FnMut(&mut Map<String, Value>)) {
    let mut todo = vec![node];
    while let Some(node) = todo.pop() {
        let Some(object) = node.as_object_mut() else {
            continue;
        };
        visit(object);
        for (key, child) in object.iter_mut() {
            let key = key.as_str();
            if SCHEMA_KEYWORDS.contains(&key) {
                todo.push(child);
            } else if LIST_KEYWORDS.contains(&key) {
                if let Some(children) = child.as_array_mut() {
                    todo.extend(children.iter_mut());
                }
            } else if MAP_KEYWORDS.contains(&key)
                && let Some(children) = child.as_object_mut()
            {
                todo.extend(children.values_mut());
            }
        }
    }
}

/// The name a `#/schemas/<Name>` reference names.
pub fn name_of_ref(reference: &str) -> &str {
    reference.strip_prefix("#/schemas/").unwrap_or(reference)
}

/// Every `#/schemas/<Name>` a schema names in a schema position, by name.
pub fn schema_refs(schema: &Value) -> Vec<String> {
    let mut names = Vec::new();
    walk_schemas(schema, &mut |node| {
        if let Some(name) = node
            .get("$ref")
            .and_then(Value::as_str)
            .and_then(|reference| reference.strip_prefix("#/schemas/"))
            .filter(|name| !name.is_empty() && !name.contains('/'))
        {
            names.push(name.to_string());
        }
    });
    names
}

/// The schemas of `schemas` reached from `roots` through `#/schemas/` references, the roots included.
pub fn reach(schemas: &Map<String, Value>, roots: &[String]) -> BTreeSet<String> {
    let mut seen = BTreeSet::new();
    let mut todo: Vec<String> = roots.to_vec();
    while let Some(name) = todo.pop() {
        let Some(schema) = schemas.get(&name) else {
            continue;
        };
        if seen.insert(name) {
            todo.extend(schema_refs(schema));
        }
    }
    seen
}

/// The names an operation's outputs refer to: every `schemaRef` and `eventRef`.
pub fn output_refs(operation: &Value) -> Vec<String> {
    list(&operation["outputs"])
        .iter()
        .flat_map(|output| [&output["schemaRef"], &output["eventRef"]])
        .filter_map(Value::as_str)
        .map(|reference| name_of_ref(reference).to_string())
        .collect()
}

/// The schemas a success's `data` follows: every report output that is not a CLI batch or an artifact.
fn data_refs(operation: &Value) -> Vec<&str> {
    list(&operation["outputs"])
        .iter()
        .filter(|output| output["batch"] != json!(true) && output["kind"] != json!("artifact"))
        .filter_map(|output| output["schemaRef"].as_str())
        .map(name_of_ref)
        .collect()
}

fn without(object: &Value, keys: &[&str]) -> Value {
    match object {
        Value::Object(members) => Value::Object(
            members
                .iter()
                .filter(|(key, _)| !keys.contains(&key.as_str()))
                .map(|(key, value)| (key.clone(), value.clone()))
                .collect(),
        ),
        other => other.clone(),
    }
}

/// An operation document as a catalog served by HTTP or MCP holds it: no argument's `cli`, no `input.batch` or
/// `input.maxItems`, no batch or artifact output, no `planMemory.directory` (ATIP-0025 2.1).
pub fn project_operation(operation: &Value) -> Value {
    let mut out = operation.clone();
    if let Some(arguments) = out.get_mut("arguments").and_then(Value::as_array_mut) {
        for argument in arguments.iter_mut().filter(|argument| argument.is_object()) {
            *argument = without(argument, &["cli"]);
        }
    }
    if let Some(input) = out.get_mut("input") {
        *input = without(input, &["batch", "maxItems"]);
    }
    if let Some(memory) = out.get_mut("planMemory") {
        *memory = without(memory, &["directory"]);
    }
    if let Some(outputs) = out.get_mut("outputs").and_then(Value::as_array_mut) {
        outputs
            .retain(|output| output["batch"] != json!(true) && output["kind"] != json!("artifact"));
    }
    out
}

/// The arguments that never travel in an HTTP body (ATIP-0037 Table T2): the six control arguments, `id`, `parent`
/// and `idempotencyKey`. On `create` and a collection action `id` is a body argument ([`Catalog::body_arguments`]).
pub const BODYLESS: [&str; 9] = [
    "commit",
    "planDigest",
    "limit",
    "cursor",
    "all",
    "fields",
    "id",
    "parent",
    "idempotencyKey",
];

/// One segment of an HTTP route (ATIP-0037 1.2): a literal word, or the place of `id` or `parent`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RouteSegment<'c> {
    Literal(&'c str),
    Id,
    Parent,
}

impl RouteSegment<'_> {
    /// The segment in a path template: the word, or `{id}`, `{parent}`.
    pub fn template(&self) -> &str {
        match self {
            RouteSegment::Literal(word) => word,
            RouteSegment::Id => "{id}",
            RouteSegment::Parent => "{parent}",
        }
    }
}

/// The HTTP methods in the order of `Allow`.
pub const METHOD_ORDER: [&str; 7] = ["GET", "HEAD", "QUERY", "POST", "PATCH", "DELETE", "OPTIONS"];

/// A tool's catalog: the `data` of each of its `schema` answers, as JSON.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Catalog {
    pub tool: String,
    pub tool_version: String,
    /// The `tree` document.
    pub tree: Value,
    /// The `collection` documents, by name.
    pub collections: BTreeMap<String, Value>,
    /// The `operation` documents, by id.
    pub operations: BTreeMap<String, Value>,
    /// The `schemas` documents, by operation id.
    pub schemas: BTreeMap<String, Value>,
    /// The error registry's rows.
    pub errors: Vec<Value>,
    /// The warning registry's rows.
    pub warnings: Vec<Value>,
    /// Whether an MCP catalog is served over stdio, sharing a file system with its caller (ATIP-0025 2.1).
    pub stdio: bool,
    /// Whether the tool's MCP server gives idempotency keys itself (ATIP-0043 1 step 9), which makes the tool declare
    /// `2.1` on every binding. It declares only: the server is what leaves `idempotencyKey` out on MCP and gives the key.
    pub mcp_fills_keys: bool,
}

/// Why `schema` refuses its arguments (ATIP-0022 1.2, 1.3, 1.4): the code and the argument at fault.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SchemaRefusal {
    pub code: &'static str,
    pub field: &'static str,
}

impl SchemaRefusal {
    /// The error `schema` answers for this refusal of `arguments`: `OPERATION_NOT_FOUND` with `expected` the valid ids
    /// (the root operations and the collections, or the collections), `INPUT_INVALID` (reason `INVALID_VALUE`) with
    /// `expected` the registry's codes for `/error` and `/warning`, and alone for `/schemas`.
    pub fn error(&self, catalog: &Catalog) -> Error {
        if self.code == "OPERATION_NOT_FOUND" {
            let expected = if self.field == "/collection" {
                catalog.collection_names()
            } else {
                catalog.expected_at(None)
            };
            return Error::core(
                "OPERATION_NOT_FOUND",
                "no operation or collection has this id",
            )
            .field(self.field)
            .expected(expected);
        }
        let error = Error::core(
            "INPUT_INVALID",
            "the schema operation refuses this selector",
        )
        .reason("INVALID_VALUE")
        .field(self.field);
        let registry = match self.field {
            "/error" => &catalog.errors,
            "/warning" => &catalog.warnings,
            _ => return error,
        };
        error.expected(
            registry
                .iter()
                .filter_map(|entry| entry["code"].as_str())
                .collect::<Vec<_>>(),
        )
    }
}

impl Catalog {
    /// An empty catalog of `tool` at `tool_version`; [`Catalog::insert`] adds its documents.
    pub fn new(tool: impl Into<String>, tool_version: impl Into<String>) -> Catalog {
        Catalog {
            tool: tool.into(),
            tool_version: tool_version.into(),
            ..Catalog::default()
        }
    }

    /// Adds the `data` of one `schema` answer by its `kind`: a tree (not a search answer, which carries `query`), a
    /// collection, an operation, a `schemas` document, or a registry. A document of the same kind and id replaces the
    /// one held; another kind is ignored.
    pub fn insert(&mut self, data: Value) {
        match data["kind"].as_str() {
            Some("tree") if data.get("query").is_none() => self.tree = data,
            Some("collection") => {
                let name = data["collection"].as_str().unwrap_or_default().to_string();
                self.collections.insert(name, data);
            }
            Some("operation") => {
                let id = data["operation"].as_str().unwrap_or_default().to_string();
                self.operations.insert(id, data);
            }
            Some("schemas") => {
                let id = data["operation"].as_str().unwrap_or_default().to_string();
                self.schemas.insert(id, data);
            }
            Some("errors") => self.errors = list(&data["errors"]).to_vec(),
            Some("warnings") => self.warnings = list(&data["warnings"]).to_vec(),
            _ => {}
        }
    }

    /// The catalog of the `schema` answer envelopes `answers` (`{ok, data, meta}`): the tool and its version from their
    /// `meta`, each `data` [inserted](Catalog::insert).
    pub fn from_answers<'a>(answers: impl IntoIterator<Item = &'a Value>) -> Catalog {
        let mut catalog = Catalog::default();
        for answer in answers {
            if !answer["data"].is_object() {
                continue;
            }
            if let Some(tool) = answer["meta"]["tool"].as_str() {
                catalog.tool = tool.to_string();
            }
            if let Some(version) = answer["meta"]["toolVersion"].as_str() {
                catalog.tool_version = version.to_string();
            }
            catalog.insert(answer["data"].clone());
        }
        catalog
    }

    /// The binding the tree declares.
    pub fn binding(&self) -> &str {
        self.tree["binding"].as_str().unwrap_or_default()
    }

    /// The level the tree declares.
    pub fn level(&self) -> &str {
        self.tree["level"].as_str().unwrap_or_default()
    }

    /// The surface segment the tree declares (`v1`).
    pub fn surface(&self) -> &str {
        self.tree["surface"].as_str().unwrap_or_default()
    }

    /// The operation entries of the tree, in its order.
    pub fn entries(&self) -> &[Value] {
        list(&self.tree["operations"])
    }

    /// The operation ids of the tree in its order.
    pub fn operation_ids(&self) -> Vec<&str> {
        self.entries()
            .iter()
            .filter_map(|entry| entry["operation"].as_str())
            .collect()
    }

    /// The collection names of the tree in its order.
    pub fn collection_names(&self) -> Vec<&str> {
        list(&self.tree["collections"])
            .iter()
            .filter_map(|collection| collection["collection"].as_str())
            .collect()
    }

    /// The ids valid where a request stopped (ATIP-0018 1.2): the operation ids of the collection `named` names (the
    /// collection itself, or the collection of an id), in tree order; otherwise the root operation ids in tree order
    /// followed by the collection names in tree order.
    pub fn expected_at(&self, named: Option<&str>) -> Vec<&str> {
        let collection = named.map(|named| id::split(named).0.unwrap_or(named));
        if let Some(document) = collection.and_then(|name| self.collections.get(name)) {
            return list(&document["operations"])
                .iter()
                .filter_map(|entry| entry["operation"].as_str())
                .collect();
        }
        let mut out: Vec<&str> = self
            .operation_ids()
            .into_iter()
            .filter(|id| id::split(id).0.is_none())
            .collect();
        out.extend(self.collection_names());
        out
    }

    /// The operation document of `id`.
    pub fn operation(&self, id: &str) -> Option<&Value> {
        self.operations.get(id)
    }

    /// The collection document an operation id belongs to.
    pub fn collection_of(&self, operation: &str) -> Option<&Value> {
        self.collections.get(id::split(operation).0?)
    }

    /// The `query` registry of the collection an operation id belongs to.
    pub fn query_of(&self, operation: &str) -> Option<&Value> {
        self.collection_of(operation)
            .and_then(|collection| collection.get("query"))
            .filter(|query| query.is_object())
    }

    /// Whether an operation acts on one item of a non-singleton collection: `get`, `update`, `delete`, or an action with
    /// `on: "item"` (ATIP-0018 1.5).
    pub fn is_item_operation(&self, operation: &Value) -> bool {
        let id = operation["operation"].as_str().unwrap_or_default();
        let Some(collection) = self.collection_of(id) else {
            return false;
        };
        if collection["singleton"] == json!(true) {
            return false;
        }
        matches!(id::split(id).1, "get" | "update" | "delete") || operation["on"] == json!("item")
    }

    /// The verbs of the actions with `on: "collection"` of the collection `name`: what an `id` (or, for its child, a
    /// `parent`) may never equal (ATIP-0018 1.3 R2).
    pub fn collection_action_verbs(&self, name: &str) -> Vec<&str> {
        self.collections
            .get(name)
            .map_or_else(Default::default, |collection| {
                list(&collection["operations"])
                    .iter()
                    .filter(|entry| entry["on"] == json!("collection"))
                    .filter_map(|entry| entry["operation"].as_str())
                    .map(|id| id::split(id).1)
                    .collect()
            })
    }

    /// The contract minor the tool of this catalog declares (ATIP-0004 2.4): `2.1` where an operation remembers the plan
    /// it showed (`planMemory`, ATIP-0041 1.6) or the MCP server gives idempotency keys
    /// ([`Catalog::mcp_fills_keys`]), else [`CONTRACT_VERSION`]. A tool writes it into each
    /// [`Meta::contract_version`](crate::Meta).
    pub fn contract_version(&self) -> &'static str {
        if self.mcp_fills_keys
            || self
                .operations
                .values()
                .any(|operation| operation["planMemory"].is_object())
        {
            MINORS[1]
        } else {
            CONTRACT_VERSION
        }
    }

    /// The `meta.schemaVersion` of an answer of `operation` (ATIP-0001 1.7): the contract minor for `schema`, else the
    /// `schemaVersion` of the operation's first non-batch output (`1.0` when it has none or the operation is unknown, as
    /// before an operation resolves).
    pub fn schema_version(&self, operation: &str) -> &str {
        if operation == "schema" {
            return self.contract_version();
        }
        self.operation(operation)
            .and_then(|document| {
                list(&document["outputs"])
                    .iter()
                    .find(|output| output["batch"] != json!(true))
            })
            .and_then(|output| output["schemaVersion"].as_str())
            .unwrap_or("1.0")
    }

    /// The error registry's row of `code`.
    pub fn error_entry(&self, code: &str) -> Option<&Value> {
        self.errors
            .iter()
            .find(|entry| entry["code"] == json!(code))
    }

    /// The argument object a reserved argument listed by name stands for in an operation (ATIP-0019 5.1): its fixed shape,
    /// `required: true` on `id` of an operation on an item and on `parent`; in a CLI catalog `cli.position: 0` on such an
    /// `id` and `cli.commaList` on `sort`.
    pub fn reserved_in(&self, reserved: &ReservedArgument, operation: &Value) -> Value {
        let mut argument = reserved.to_value();
        let item = self.is_item_operation(operation);
        let cli = self.binding() == "cli";
        if let Some(object) = argument.as_object_mut() {
            if (reserved.name == "id" && item) || reserved.name == "parent" {
                object.insert("required".into(), json!(true));
            }
            if cli && reserved.name == "id" && item {
                object.insert("cli".into(), json!({"position": 0}));
            }
            if cli && reserved.name == "sort" {
                object.insert("cli".into(), json!({"commaList": true}));
            }
        }
        argument
    }

    /// An operation's full argument set (ATIP-0022 7): its own argument objects; the shared and reserved arguments it names,
    /// as the tree and ATIP-0019 4.1 define them; and `fields` when an output declares `fields` and the operation does not.
    pub fn full_arguments(&self, operation: &Value) -> Vec<Value> {
        let shared = list(&self.tree["arguments"]);
        let mut out: Vec<Value> = Vec::new();
        for argument in list(&operation["arguments"]) {
            match argument {
                Value::Object(_) => out.push(argument.clone()),
                Value::String(name) => {
                    if let Some(found) = shared.iter().find(|shared| name_of(shared) == name) {
                        out.push(found.clone());
                    } else if let Some(reserved) = reserved_argument(name) {
                        out.push(self.reserved_in(reserved, operation));
                    }
                }
                _ => {}
            }
        }
        let fields_declared = list(&operation["outputs"])
            .iter()
            .any(|output| output.get("fields").is_some());
        if fields_declared
            && !out.iter().any(|argument| name_of(argument) == "fields")
            && let Some(fields) = reserved_argument("fields")
        {
            out.push(fields.to_value());
        }
        out
    }

    /// The `Input` schema of an operation, derived from its full argument set and its collection's registry.
    pub fn input_schema(&self, operation: &Value) -> Value {
        let id = operation["operation"].as_str().unwrap_or_default();
        derive_input(&self.full_arguments(operation), self.query_of(id))
    }

    /// The `Where*` and `Include` schemas a collection's `query` registry derives (ATIP-0031 6 and ATIP-0032 3), the ones an operation that
    /// takes `where` (`with_where`) or `include` (`with_include`) reaches.
    pub fn query_schemas(
        &self,
        query: &Value,
        with_where: bool,
        with_include: bool,
    ) -> Map<String, Value> {
        let mut out = Map::new();
        if with_where {
            where_layers(
                query,
                &|k| format!("WhereField{k}"),
                &|d| format!("Where{d}"),
                &mut out,
            );
            let depth = query["limits"]["depth"].as_u64().unwrap_or_default();
            out.insert(
                "Where".into(),
                json!({"$ref": format!("#/schemas/Where{depth}")}),
            );
        }
        if with_include {
            let fields_option = json!({"type": "array", "items": {"type": "string"}});
            let mut properties = Map::new();
            for (m, relation) in list(&query["relations"]).iter().enumerate() {
                let mut options = Map::new();
                options.insert("fields".into(), fields_option.clone());
                if relation["many"] == json!(true) {
                    let mut limit = json!({"type": "integer", "minimum": 1});
                    if let (Some(object), Some(max)) =
                        (limit.as_object_mut(), relation.get("maxLimit"))
                    {
                        object.insert("maximum".into(), max.clone());
                    }
                    options.insert("limit".into(), limit);
                    let target = relation["collection"]
                        .as_str()
                        .and_then(|name| self.collections.get(name))
                        .and_then(|collection| collection.get("query"))
                        .filter(|query| query.is_object());
                    if let Some(target) = target {
                        where_layers(
                            target,
                            &|k| format!("WhereRelation{m}Field{k}"),
                            &|d| format!("WhereRelation{m}Level{d}"),
                            &mut out,
                        );
                        let depth = target["limits"]["depth"].as_u64().unwrap_or_default();
                        options.insert(
                            "where".into(),
                            json!({"$ref": format!("#/schemas/WhereRelation{m}Level{depth}")}),
                        );
                    }
                }
                properties.insert(
                    name_of(relation).to_string(),
                    json!({"type": "object", "additionalProperties": false, "properties": options}),
                );
            }
            out.insert(
                "Include".into(),
                json!({"type": "object", "additionalProperties": false, "properties": properties}),
            );
        }
        out
    }

    /// What an operation's `schemas` answer holds besides its outputs: the layered query schemas it reaches and the
    /// derived `Input` (ATIP-0022 6.1).
    pub fn operation_schemas(&self, operation: &Value) -> Map<String, Value> {
        let id = operation["operation"].as_str().unwrap_or_default();
        let arguments = self.full_arguments(operation);
        let query = self.query_of(id);
        let has = |name: &str| arguments.iter().any(|argument| name_of(argument) == name);
        let mut out = match query {
            Some(query) => self.query_schemas(query, has("where"), has("include")),
            None => Map::new(),
        };
        out.insert("Input".into(), derive_input(&arguments, query));
        out
    }

    /// Whether an operation takes a `path` argument.
    fn has_path_argument(&self, operation: &Value) -> bool {
        self.full_arguments(operation)
            .iter()
            .any(|argument| value_type_of(argument) == "path")
    }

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
            stdio,
            mcp_fills_keys: self.mcp_fills_keys,
        }
    }

    /// The `search` answer of `task` (ATIP-0026 1.1): the tree with `query` and the entries whose id or summary holds a
    /// word of the task, ranked by the number of words they hold, ties in tree order. Every entry is the tree's,
    /// unchanged; which ones and in what order is the tool's choice.
    pub fn search(&self, task: &str) -> Value {
        let words: Vec<String> = task
            .split(|c: char| !c.is_alphanumeric())
            // Three ASCII letters tell a word from a particle; in another script two do.
            .filter(|word| word.chars().count() > if word.is_ascii() { 2 } else { 1 })
            .map(str::to_lowercase)
            .collect();
        let mut ranked: Vec<(usize, usize, &Value)> = self
            .entries()
            .iter()
            .enumerate()
            .filter_map(|(at, entry)| {
                let text = format!(
                    "{} {}",
                    entry["operation"].as_str().unwrap_or_default(),
                    entry["summary"].as_str().unwrap_or_default()
                )
                .to_lowercase();
                let score = words
                    .iter()
                    .filter(|word| text.contains(word.as_str()))
                    .count();
                (score > 0).then_some((score, at, entry))
            })
            .collect();
        ranked.sort_by(|a, b| b.0.cmp(&a.0).then(a.1.cmp(&b.1)));
        let mut tree = self.tree.clone();
        tree["query"] = json!(task);
        tree["operations"] = Value::Array(
            ranked
                .into_iter()
                .map(|(_, _, entry)| entry.clone())
                .collect(),
        );
        tree
    }

    /// What the `schema` operation answers for `arguments` (ATIP-0022 1): the `data` of its answer, or the refusal when
    /// they name nothing the catalog has (`INPUT_INVALID` on `/error`, `/warning` or `/schemas`; `OPERATION_NOT_FOUND` on
    /// `/operation` or `/collection`). A selector at its default (`false`) is not given. No arguments answer the tree,
    /// and in an MCP catalog the tree without the entries of collections' operations, which `tools/list` names already
    /// (ATIP-0022 3.1); [`Catalog::schema_step`] is the step that goes with it.
    ///
    /// # Errors
    /// The refusal, as above.
    pub fn schema_answer(&self, arguments: &Map<String, Value>) -> Result<Value, SchemaRefusal> {
        let has = |name: &str| {
            arguments
                .get(name)
                .is_some_and(|value| *value != Value::Bool(false))
        };
        let refuse = |code, field| Err(SchemaRefusal { code, field });
        if has("errors") {
            return Ok(json!({"kind": "errors", "errors": self.errors}));
        }
        if has("warnings") {
            return Ok(json!({"kind": "warnings", "warnings": self.warnings}));
        }
        if has("error") {
            return match self
                .errors
                .iter()
                .find(|entry| entry["code"] == arguments["error"])
            {
                Some(entry) => Ok(json!({"kind": "error", "error": entry})),
                None => refuse("INPUT_INVALID", "/error"),
            };
        }
        if has("warning") {
            return match self
                .warnings
                .iter()
                .find(|entry| entry["code"] == arguments["warning"])
            {
                Some(entry) => Ok(json!({"kind": "warning", "warning": entry})),
                None => refuse("INPUT_INVALID", "/warning"),
            };
        }
        if has("search") {
            return Ok(self.search(arguments["search"].as_str().unwrap_or_default()));
        }
        if has("collection") {
            let name = arguments["collection"].as_str().unwrap_or_default();
            return match self.collections.get(name) {
                Some(collection) => Ok(collection.clone()),
                None => refuse("OPERATION_NOT_FOUND", "/collection"),
            };
        }
        if has("operation") {
            let id = arguments["operation"].as_str().unwrap_or_default();
            if arguments.get("schemas") == Some(&json!(true)) {
                return match self.schemas.get(id) {
                    Some(answer) => Ok(answer.clone()),
                    None if self.collections.contains_key(id) => {
                        refuse("INPUT_INVALID", "/schemas")
                    }
                    None => refuse("OPERATION_NOT_FOUND", "/operation"),
                };
            }
            return match self.operations.get(id).or_else(|| self.collections.get(id)) {
                Some(document) => Ok(document.clone()),
                None => refuse("OPERATION_NOT_FOUND", "/operation"),
            };
        }
        let mut tree = self.tree.clone();
        if self.binding() == Binding::Mcp.as_str()
            && let Some(entries) = tree.get_mut("operations").and_then(Value::as_array_mut)
        {
            entries.retain(|entry| {
                id::split(entry["operation"].as_str().unwrap_or_default())
                    .0
                    .is_none()
            });
        }
        Ok(tree)
    }

    /// The step `meta.next` of the answer holding `data`, a `data` of [`Catalog::schema_answer`], SHOULD hold
    /// (ATIP-0022 3.1): when `data` is a tree that leaves entries out, the one that lists the first collection's
    /// operations. `None` for every other answer.
    pub fn schema_step(&self, data: &Value) -> Option<Step> {
        if data["kind"] != "tree"
            || data.get("query").is_some()
            || list(&data["operations"]).len() == self.entries().len()
        {
            return None;
        }
        let first = *self.collection_names().first()?;
        let mut arguments = Map::new();
        arguments.insert("collection".to_string(), json!(first));
        Some(
            Step::new("schema", arguments)
                .reason("a collection's operations are listed by its name"),
        )
    }

    /// The URL path segments of an operation's route after `{base}` (ATIP-0037 1.2, 4 step 2): the surface, then
    /// a root verb, or `[{parent collection}/{parent}/]{collection}[/{id}][/{verb}]`.
    pub fn route<'c>(&'c self, operation: &'c Value) -> Vec<RouteSegment<'c>> {
        let id = operation["operation"].as_str().unwrap_or_default();
        let mut segments = vec![RouteSegment::Literal(self.surface())];
        let (collection, verb) = id::split(id);
        let Some(collection) = collection else {
            segments.push(RouteSegment::Literal(verb));
            return segments;
        };
        if let Some(parent) = self
            .collections
            .get(collection)
            .and_then(|document| document["parent"].as_str())
        {
            segments.push(RouteSegment::Literal(parent));
            segments.push(RouteSegment::Parent);
        }
        segments.push(RouteSegment::Literal(collection));
        if self.is_item_operation(operation) {
            segments.push(RouteSegment::Id);
        }
        if !id::is_standard_verb(verb) {
            segments.push(RouteSegment::Literal(verb));
        }
        segments
    }

    /// The path template of an operation's route under `{base}`: `/v1/members/{id}/tag`.
    pub fn route_template(&self, operation: &Value) -> String {
        self.route(operation)
            .iter()
            .map(|segment| format!("/{}", segment.template()))
            .collect()
    }

    /// The arguments of an operation that travel in the JSON body on HTTP (ATIP-0037 Table T2): every argument but the control
    /// arguments, `parent`, `idempotencyKey`, and `id` on an operation on an item.
    pub fn body_arguments(&self, operation: &Value) -> Vec<Value> {
        let item = self.is_item_operation(operation);
        self.full_arguments(operation)
            .into_iter()
            .filter(|argument| {
                let name = name_of(argument);
                !(CONTROL_ARGUMENTS.contains(&name)
                    || name == "parent"
                    || name == "idempotencyKey"
                    || (name == "id" && item))
            })
            .collect()
    }

    /// The HTTP methods an operation's route takes (ATIP-0037 1.2, 2.2), in the order of `Allow`: a `read`
    /// operation takes `GET` and `HEAD` unless a body argument is required and `QUERY` when it has a body argument;
    /// `update` is `PATCH`, `delete` is `DELETE`, any other `write` or `destructive` operation `POST`.
    pub fn methods(&self, operation: &Value) -> Vec<&'static str> {
        let id = operation["operation"].as_str().unwrap_or_default();
        if operation["effect"] == json!("read") {
            let body = self.body_arguments(operation);
            let mut methods = Vec::new();
            if !body.iter().any(is_required) {
                methods.extend(["GET", "HEAD"]);
            }
            if !body.is_empty() {
                methods.push("QUERY");
            }
            return methods;
        }
        vec![match id::split(id).1 {
            "update" => "PATCH",
            "delete" => "DELETE",
            _ => "POST",
        }]
    }

    /// The HTTP statuses an operation's failures map to (ATIP-0052 1.1, ATIP-0014 Table T3): those of its declared codes and
    /// its implied ones, the CLI-only `INPUT_CONFLICT` and `BATCH_INCOMPLETE` excepted, and `415` for a method with a
    /// body, ascending.
    pub fn failure_statuses(&self, operation: &Value, has_body: bool) -> Vec<u16> {
        let arguments = self.full_arguments(operation);
        let item = self.is_item_operation(operation);
        let declared = list(&operation["errors"]).iter().filter_map(Value::as_str);
        let implied = implied_codes(operation, &arguments)
            .into_iter()
            .filter(|code| !matches!(*code, "INPUT_CONFLICT" | "BATCH_INCOMPLETE"));
        let mut statuses: BTreeSet<u16> = BTreeSet::new();
        for code in declared.chain(implied) {
            let verdict = self
                .error_entry(code)
                .is_some_and(|entry| entry["verdict"] == json!(true));
            statuses.extend(code_statuses(code, verdict, item));
        }
        if has_body {
            statuses.insert(415);
        }
        statuses.into_iter().collect()
    }

    /// The selectable and kept paths of a collection's items: the `fields` its `list` (else `get`) output declares.
    pub fn target_fields(&self, collection: &str) -> Option<(Vec<String>, Vec<String>)> {
        ["list", "get"].into_iter().find_map(|verb| {
            let operation = self.operations.get(&format!("{collection}.{verb}"))?;
            list(&operation["outputs"]).iter().find_map(|output| {
                let fields = output["fields"].as_object()?;
                let strings = |key: &str| {
                    fields
                        .get(key)
                        .map_or_else(Default::default, list)
                        .iter()
                        .filter_map(Value::as_str)
                        .map(str::to_string)
                        .collect::<Vec<_>>()
                };
                Some((strings("paths"), strings("keep")))
            })
        })
    }

    /// The output schemas of an operation with `required` removed from every object cut node at and below the records
    /// of an output that declares `fields`, and below each relation of the collection (ATIP-0030 5, ATIP-0032 2 rule 5): the
    /// components of a derived surface.
    pub fn relaxed_schemas(&self, operation: &Value, answer: &Value) -> Map<String, Value> {
        let mut schemas = answer["schemas"].as_object().cloned().unwrap_or_default();
        let id = operation["operation"].as_str().unwrap_or_default();
        let relations = self
            .query_of(id)
            .map_or_else(Default::default, |query| list(&query["relations"]).to_vec());
        let mut targets: Vec<Location> = Vec::new();
        for output in list(&operation["outputs"]) {
            let Some(fields) = output["fields"].as_object() else {
                continue;
            };
            let declared = &schemas;
            let root = name_of_ref(output["schemaRef"].as_str().unwrap_or_default());
            let mut current = cut(declared, Location::named(root));
            for token in pointer_tokens(
                fields
                    .get("records")
                    .and_then(Value::as_str)
                    .unwrap_or_default(),
            )
            .unwrap_or_default()
            {
                current = current.and_then(|location| {
                    let node = location.resolve(declared)?;
                    node.get("properties")?.get(&token)?;
                    cut(declared, location.child(&["properties", &token]))
                });
            }
            current = current.and_then(|location| {
                let node = location.resolve(declared)?;
                if node["type"] == json!("array") {
                    cut(declared, location.child(&["items"]))
                } else {
                    Some(location)
                }
            });
            let Some(record) = current else {
                continue;
            };
            targets.push(record.clone());
            let paths: Vec<&str> = ["paths", "keep", "default"]
                .into_iter()
                .flat_map(|key| fields.get(key).map_or(&[][..], list))
                .filter_map(Value::as_str)
                .collect();
            walk_paths(declared, &record, &paths, &mut targets);
            for relation in &relations {
                let name = name_of(relation);
                let member = record.resolve(declared).and_then(|node| {
                    node.get("properties")?.get(name)?;
                    cut(declared, record.child(&["properties", name]))
                });
                let item = member.and_then(|location| {
                    let node = location.resolve(declared)?;
                    if node["type"] == json!("array") {
                        cut(declared, location.child(&["items"]))
                    } else {
                        Some(location)
                    }
                });
                let Some(item) = item else {
                    continue;
                };
                targets.push(item.clone());
                if let Some((paths, keep)) = relation["collection"]
                    .as_str()
                    .and_then(|collection| self.target_fields(collection))
                {
                    let all: Vec<&str> = paths.iter().chain(&keep).map(String::as_str).collect();
                    walk_paths(declared, &item, &all, &mut targets);
                }
            }
        }
        for target in targets {
            if let Some(node) = target.resolve_mut(&mut schemas)
                && node["type"] != json!("array")
                && let Some(object) = node.as_object_mut()
            {
                object.remove("required");
            }
        }
        schemas
    }

    /// The schemas of an operation as a derived surface carries them (ATIP-0022 6.1, ATIP-0030 5): cut nodes relaxed,
    /// `#/schemas/X` rewritten by `target`, `Input` left out.
    pub fn surface_schemas(
        &self,
        operation: &Value,
        answer: &Value,
        target: &dyn Fn(&str) -> String,
    ) -> Map<String, Value> {
        self.relaxed_schemas(operation, answer)
            .into_iter()
            .filter(|(name, _)| name != "Input")
            .map(|(name, mut schema)| {
                rewrite_refs(&mut schema, target);
                (name, schema)
            })
            .collect()
    }

    /// The OpenAPI 3.2.1 document of this (HTTP) catalog (ATIP-0052 1.1): a pure function of the catalog, in
    /// catalog order.
    pub fn openapi(&self) -> Value {
        let mut paths = Map::new();
        let mut components = Map::new();
        let mut contract = BTreeSet::new();
        components.insert(
            "FailureProblem".into(),
            json!({"type": "object", "required": ["type", "title", "status", "detail", "ok", "error", "meta"],
                "properties": {"type": {"type": "string"}, "title": {"type": "string"}, "status": {"type": "integer"},
                    "detail": {"type": "string"}, "instance": {"type": "string"}, "ok": {"const": false},
                    "error": error_fragment(), "meta": meta_fragment()}}),
        );
        let surface = self.surface();
        for id in self.operation_ids() {
            let (Some(operation), Some(answer)) = (self.operations.get(id), self.schemas.get(id))
            else {
                continue;
            };
            let target = |name: &str| format!("#/components/schemas/{id}.{name}");
            for (name, mut schema) in self.surface_schemas(operation, answer, &target) {
                bundle::rewrite(&mut schema, &mut contract);
                components.insert(format!("{id}.{name}"), schema);
            }
            let stream = list(&operation["outputs"])
                .iter()
                .find(|output| output["kind"] == json!("stream"));
            if let Some(stream) = stream {
                components.insert(
                    format!("{id}.StreamItem"),
                    stream_item(
                        &target(name_of_ref(stream["eventRef"].as_str().unwrap_or_default())),
                        &target(name_of_ref(
                            stream["schemaRef"].as_str().unwrap_or_default(),
                        )),
                    ),
                );
            }
            let input = &answer["schemas"]["Input"];
            let properties = &input["properties"];
            let arguments = self.full_arguments(operation);
            let argument = |name: &str| arguments.iter().find(|argument| name_of(argument) == name);
            let route = self.route(operation);
            let item = self.is_item_operation(operation);
            let mut parameters = Vec::new();
            for segment in &route {
                let name = match segment {
                    RouteSegment::Id => "id",
                    RouteSegment::Parent => "parent",
                    RouteSegment::Literal(_) => continue,
                };
                parameters.push(json!({"name": name, "in": "path", "required": true, "schema": properties[name]}));
            }
            for control in CONTROL_ARGUMENTS {
                if let Some(found) = argument(control) {
                    parameters.push(
                        json!({"name": control, "in": "query", "required": is_required(found),
                        "schema": properties[control]}),
                    );
                }
            }
            let methods = self.methods(operation);
            let async_status = operation.get("async").is_some();
            let own = if async_status {
                "202"
            } else if id::split(id).1 == "create" {
                "201"
            } else {
                "200"
            };
            let previews =
                argument("dryRun").is_some() || operation["effect"] == json!("destructive");
            let ok: Vec<&str> = if own != "200" && previews {
                vec![own, "200"]
            } else {
                vec![own]
            };
            let success = |status: &str| {
                let description =
                    status_description(status.parse().unwrap_or_default()).unwrap_or_default();
                if stream.is_some() {
                    json!({"description": description, "content": {"text/event-stream": {
                        "itemSchema": {"$ref": format!("#/components/schemas/{id}.StreamItem")}}}})
                } else {
                    json!({"description": description, "content": {"application/json": {"schema": {
                        "type": "object", "required": ["ok", "data", "meta"],
                        "properties": {"ok": {"const": true}, "data": data_schema(operation, &target),
                            "meta": meta_fragment()}}}}})
                }
            };
            let path_item = paths
                .entry(self.route_template(operation))
                .or_insert_with(|| json!({}));
            let lower: Vec<String> = methods.iter().map(|method| method.to_lowercase()).collect();
            for method in ["get", "query", "post", "patch", "delete"] {
                if !lower.iter().any(|held| held == method) {
                    continue;
                }
                let has_body = matches!(method, "query" | "post" | "patch");
                let operation_id = if method == "get" && lower.iter().any(|held| held == "query") {
                    format!("{id}.get")
                } else {
                    id.to_string()
                };
                let mut document = Map::new();
                document.insert("operationId".into(), json!(operation_id));
                document.insert("summary".into(), operation["summary"].clone());
                if let Some(note) = operation.get("effectNote") {
                    document.insert("description".into(), note.clone());
                }
                document.insert("x-atip-effect".into(), operation["effect"].clone());
                if let Some(idempotency) = operation.get("idempotency") {
                    document.insert("x-atip-idempotency".into(), idempotency.clone());
                }
                let mut params = parameters.clone();
                if let (Some(key), true) = (
                    argument("idempotencyKey"),
                    matches!(method, "post" | "patch" | "delete"),
                ) {
                    params.push(json!({"name": "Idempotency-Key", "in": "header", "required": is_required(key),
                        "schema": properties["idempotencyKey"]}));
                }
                document.insert("parameters".into(), Value::Array(params));
                if has_body {
                    let mut body = body_input(input, item, &target);
                    bundle::rewrite(&mut body, &mut contract);
                    document.insert(
                        "requestBody".into(),
                        json!({"required": true, "content": {"application/json": {
                            "schema": body}}}),
                    );
                }
                let mut statuses: Vec<u16> =
                    ok.iter().filter_map(|status| status.parse().ok()).collect();
                statuses.extend(self.failure_statuses(operation, has_body));
                statuses.sort_unstable();
                statuses.dedup();
                let mut responses = Map::new();
                for status in statuses {
                    let key = status.to_string();
                    let response = if ok.contains(&key.as_str()) {
                        success(&key)
                    } else {
                        json!({"description": status_description(status).unwrap_or_default(),
                            "content": {"application/problem+json": {"schema": {"$ref": "#/components/schemas/FailureProblem"}}}})
                    };
                    responses.insert(key, response);
                }
                document.insert("responses".into(), Value::Object(responses));
                path_item[method] = Value::Object(document);
            }
        }
        components.extend(bundle::components(contract));
        let guides = if self.level() == "L2" {
            "; the guides are the operations skills.list and skills.get"
        } else {
            ""
        };
        let mut document = json!({
            "openapi": "3.2.1",
            "info": {
                "title": self.tool,
                "version": self.tool_version,
                "description": format!("{} over HTTP: operations under /{surface}. The operation schema describes every collection, operation, argument and error{guides}.", self.tool),
                "x-atip": {"contract": CONTRACT, "contractVersion": self.contract_version(), "surface": surface, "level": self.level()},
            },
            "paths": paths,
            "components": {"schemas": components},
        });
        bundle::mark_unions(&mut document);
        document
    }
}

/// Every `#/schemas/X` of a schema rewritten by `target`.
fn rewrite_refs(schema: &mut Value, target: &dyn Fn(&str) -> String) {
    walk_schemas_mut(schema, &mut |node| {
        if let Some(Value::String(reference)) = node.get_mut("$ref")
            && let Some(name) = reference.strip_prefix("#/schemas/")
        {
            *reference = target(name);
        }
    });
}

/// The body schema of an HTTP request (ATIP-0052 1.1): `Input` without the path, query and header arguments
/// (`id` only on an operation on an item), its references rewritten by `target`.
fn body_input(input: &Value, item: bool, target: &dyn Fn(&str) -> String) -> Value {
    let mut body = input.clone();
    let travels = |name: &str| !(BODYLESS.contains(&name) && (name != "id" || item));
    if let Some(object) = body.as_object_mut() {
        if let Some(properties) = object.get_mut("properties").and_then(Value::as_object_mut) {
            properties.retain(|name, _| travels(name));
        }
        let required: Vec<Value> = list(object.get("required").unwrap_or(&Value::Null))
            .iter()
            .filter(|name| name.as_str().is_some_and(travels))
            .cloned()
            .collect();
        if required.is_empty() {
            object.remove("required");
        } else {
            object.insert("required".into(), Value::Array(required));
        }
    }
    rewrite_refs(&mut body, target);
    body
}

/// The members every `error` has, as the derived surfaces state them.
pub fn error_fragment() -> Value {
    json!({"type": "object", "required": ["code", "message", "retryable", "refused"],
        "properties": {"code": {"type": "string"}, "message": {"type": "string"}, "retryable": {"type": "boolean"},
            "refused": {"type": "boolean"}}})
}

/// The members every `meta` has, as the derived surfaces state them.
pub fn meta_fragment() -> Value {
    json!({"type": "object", "required": ["contract", "contractVersion", "schemaVersion", "tool", "toolVersion"],
        "properties": {"contract": {"const": CONTRACT}, "contractVersion": {"type": "string"},
            "schemaVersion": {"type": "string"}, "tool": {"type": "string"}, "toolVersion": {"type": "string"}}})
}

/// `<operation>.StreamItem`: `oneOf` the start line, an event and the end line (ATIP-0052 1.1); the arms are titled, so a
/// generator names them.
fn stream_item(event_ref: &str, result_ref: &str) -> Value {
    json!({"oneOf": [
        {"title": "Start", "type": "object", "required": ["type", "contract", "contractVersion", "tool", "toolVersion", "operation", "schemaVersion"],
            "properties": {"type": {"const": "start"}, "contract": {"const": CONTRACT}, "contractVersion": {"type": "string"},
                "tool": {"type": "string"}, "toolVersion": {"type": "string"}, "operation": {"type": "string"},
                "schemaVersion": {"type": "string"}, "output": {"type": "string"}}},
        {
            "title": "Event",
            "type": "object",
            "required": ["type", "data"],
            "properties": {
                "type": {"const": "event"},
                "id": {"type": "string", "minLength": 1, "pattern": "^[^\\r\\n\\u0000]+$"},
                "data": {"$ref": event_ref}
            }
        },
        {"title": "End", "type": "object", "required": ["type", "result"], "properties": {"type": {"const": "end"},
            "result": {"type": "object", "required": ["ok", "meta"], "properties": {"ok": {"type": "boolean"},
                "data": {"$ref": result_ref}, "error": error_fragment(), "meta": meta_fragment()}}}},
    ]})
}

/// The schema of a success's `data`: the one report output's, or a `oneOf` of them.
fn data_schema(operation: &Value, target: &dyn Fn(&str) -> String) -> Value {
    let refs: Vec<Value> = data_refs(operation)
        .into_iter()
        .map(|name| json!({ "$ref": target(name) }))
        .collect();
    match <[Value; 1]>::try_from(refs) {
        Ok([one]) => one,
        Err(refs) => json!({ "oneOf": refs }),
    }
}

/// How deep a cut node may sit behind `$ref`s and null-admitting unions before the walk gives up: a schema that refers
/// to itself in a loop resolves to nothing.
const CUT_DEPTH: usize = 50;

/// The schema of a cut node's resolution (ATIP-0030 5): through `$ref` (`#/schemas/<Name>`) and a `null`-admitting
/// two-branch `anyOf` to the object or array schema; `None` when it resolves to nothing.
pub fn cut_node<'s>(schemas: &'s Map<String, Value>, node: Option<&'s Value>) -> Option<&'s Value> {
    let mut current = node?;
    for _ in 0..CUT_DEPTH {
        let object = current.as_object()?;
        if let Some(reference) = object.get("$ref").and_then(Value::as_str) {
            current = schemas.get(name_of_ref(reference))?;
        } else if let Some((_, branch)) = nullable_branch(object) {
            current = branch;
        } else {
            return Some(current);
        }
    }
    None
}

/// The branch that is not `{"type": "null"}` of a two-branch `anyOf` that admits `null`, with its index.
fn nullable_branch(object: &Map<String, Value>) -> Option<(usize, &Value)> {
    object
        .get("anyOf")
        .and_then(Value::as_array)
        .filter(|branches| {
            branches.len() == 2
                && branches
                    .iter()
                    .any(|branch| branch["type"] == json!("null"))
        })?
        .iter()
        .enumerate()
        .find(|(_, branch)| branch["type"] != json!("null"))
}

/// One segment of a field path (ATIP-0029 1): the member, and whether `[]` follows it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PathSegment {
    pub key: String,
    /// `[]` follows: the member is an array whose elements the path goes into.
    pub array: bool,
    /// The member is written in brackets (`["display-name"]`).
    pub bracket: bool,
}

/// The segments of a field path (ATIP-0029 1), or `None` when it is not one.
pub fn path_segments(path: &str) -> Option<Vec<PathSegment>> {
    let mut out = Vec::new();
    let mut rest = path;
    while !rest.is_empty() {
        let (key, bracket, after) = if let Some(inner) = rest.strip_prefix("[\"") {
            let mut key = String::new();
            let mut chars = inner.char_indices();
            let end = loop {
                let (at, c) = chars.next()?;
                match c {
                    '"' => break at,
                    '\\' => {
                        let (_, escaped) = chars.next()?;
                        if escaped != '"' && escaped != '\\' {
                            return None;
                        }
                        key.push(escaped);
                    }
                    '\0' => return None,
                    c => key.push(c),
                }
            };
            let after = inner[end + 1..].strip_prefix(']')?;
            (key, true, after)
        } else {
            let dotted = rest.strip_prefix('.');
            if dotted.is_some() == out.is_empty() {
                return None;
            }
            let body = dotted.unwrap_or(rest);
            let end = body
                .char_indices()
                .find(|&(at, c)| {
                    !(c.is_ascii_alphabetic() || c == '_' || (at > 0 && c.is_ascii_digit()))
                })
                .map_or(body.len(), |(at, _)| at);
            if end == 0 {
                return None;
            }
            (body[..end].to_string(), false, &body[end..])
        };
        let (array, after) = match after.strip_prefix("[]") {
            Some(after) => (true, after),
            None => (false, after),
        };
        out.push(PathSegment {
            key,
            array,
            bracket,
        });
        rest = after;
    }
    Some(out)
}

/// A path as text (ATIP-0029 1): the inverse of [`path_segments`]; a member is bracketed exactly when it is not an
/// identifier.
pub fn spell_path(segments: &[PathSegment]) -> String {
    let mut out = String::new();
    for (at, segment) in segments.iter().enumerate() {
        out.push_str(&key_path_segment(at == 0, &segment.key));
        if segment.array {
            out.push_str("[]");
        }
    }
    out
}

/// One member of a path in its one spelling: `.name` (or `name` first), or `["key"]` for a name that is not an
/// identifier.
pub fn key_path_segment(first: bool, key: &str) -> String {
    let identifier = key
        .chars()
        .next()
        .is_some_and(|c| c.is_ascii_alphabetic() || c == '_')
        && key.chars().all(|c| c.is_ascii_alphanumeric() || c == '_');
    if identifier {
        if first {
            key.to_string()
        } else {
            format!(".{key}")
        }
    } else {
        let escaped: String = key
            .chars()
            .flat_map(|c| match c {
                '"' | '\\' => vec!['\\', c],
                c => vec![c],
            })
            .collect();
        format!("[\"{escaped}\"]")
    }
}

/// Where a schema node lives in an operation's `schemas`: a named schema and the path of member names inside it.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Location {
    name: String,
    path: Vec<String>,
}

impl Location {
    fn named(name: &str) -> Location {
        Location {
            name: name.to_string(),
            path: Vec::new(),
        }
    }

    fn child(&self, keys: &[&str]) -> Location {
        let mut path = self.path.clone();
        path.extend(keys.iter().map(|key| (*key).to_string()));
        Location {
            name: self.name.clone(),
            path,
        }
    }

    fn resolve<'s>(&self, schemas: &'s Map<String, Value>) -> Option<&'s Value> {
        self.path
            .iter()
            .try_fold(schemas.get(&self.name)?, |node, key| {
                if node.is_array() {
                    node.get(key.parse::<usize>().ok()?)
                } else {
                    node.get(key.as_str())
                }
            })
    }

    fn resolve_mut<'s>(&self, schemas: &'s mut Map<String, Value>) -> Option<&'s mut Value> {
        let mut node = schemas.get_mut(&self.name)?;
        for key in &self.path {
            node = if node.is_array() {
                node.get_mut(key.parse::<usize>().ok()?)?
            } else {
                node.get_mut(key.as_str())?
            };
        }
        Some(node)
    }
}

/// [`cut_node`] that says where the node `location` resolves to lives.
fn cut(schemas: &Map<String, Value>, location: Location) -> Option<Location> {
    let mut location = location;
    for _ in 0..CUT_DEPTH {
        let object = location.resolve(schemas)?.as_object()?;
        if let Some(reference) = object.get("$ref").and_then(Value::as_str) {
            location = Location::named(name_of_ref(reference));
        } else if let Some((index, _)) = nullable_branch(object) {
            location = location.child(&["anyOf", &index.to_string()]);
        } else {
            return Some(location);
        }
    }
    None
}

/// The cut nodes along each of `paths` below `record` (ATIP-0030 5): each member's schema (a declared member, else a map's
/// `additionalProperties`) and, after `[]`, its `items`.
fn walk_paths(
    schemas: &Map<String, Value>,
    record: &Location,
    paths: &[&str],
    targets: &mut Vec<Location>,
) {
    for path in paths {
        let mut at = Some(record.clone());
        for segment in path_segments(path).unwrap_or_default() {
            let Some(location) = at.take() else {
                break;
            };
            let Some(node) = location.resolve(schemas) else {
                break;
            };
            let declared = node
                .get("properties")
                .and_then(Value::as_object)
                .is_some_and(|properties| properties.contains_key(&segment.key));
            let next = if declared {
                cut(schemas, location.child(&["properties", &segment.key]))
            } else if node
                .get("additionalProperties")
                .is_some_and(Value::is_object)
            {
                cut(schemas, location.child(&["additionalProperties"]))
            } else {
                None
            };
            let Some(next) = next else {
                break;
            };
            targets.push(next.clone());
            at = if segment.array {
                let items = cut(schemas, next.child(&["items"]));
                targets.extend(items.clone());
                items
            } else {
                Some(next)
            };
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_input_of_an_argument_set_follows_core_4_2_2() {
        let arguments = [
            json!({"name": "team", "required": true, "help": "The team"}),
            json!({"name": "limit", "valueType": "integer", "default": 50, "domain": {"minimum": 1}, "help": "At most"}),
            json!({"name": "tag", "required": true, "repeatable": true, "domain": {"pattern": "^[a-z]+$"}, "help": "A tag"}),
            json!({"name": "role", "valueType": "enum", "possibleValues": ["owner", "member"], "help": "A role"}),
            json!({"name": "where", "valueType": "json", "help": "Filter"}),
            reserved_argument("fields").expect("reserved").to_value(),
        ];
        let query = json!({"fields": [], "limits": {"depth": 1, "conditions": 4, "listItems": 5, "maxLimit": 100}});
        assert_eq!(
            derive_input(&arguments, Some(&query)),
            json!({"type": "object", "additionalProperties": false, "properties": {
                "team": {"type": "string", "description": "The team"},
                "limit": {"type": "integer", "minimum": 1, "maximum": 100, "description": "At most", "default": 50},
                "tag": {"type": "array", "items": {"type": "string", "pattern": "^[a-z]+$"}, "minItems": 1, "description": "A tag"},
                "role": {"type": "string", "enum": ["owner", "member"], "description": "A role"},
                "where": {"$ref": "#/schemas/Where"},
                "fields": {"type": "array", "items": {"type": "string"}}},
                "required": ["team", "tag"]})
        );
    }

    #[test]
    fn the_where_layers_follow_annex_q6() {
        let catalog = Catalog::default();
        let query = json!({"fields": [
                {"name": "role", "valueType": "enum", "possibleValues": ["a", "b"], "operators": ["$eq", "$in"], "help": "h"},
                {"name": "tags", "repeatable": true, "operators": ["$contains"], "help": "h"}],
            "limits": {"depth": 1, "conditions": 4, "listItems": 5, "maxLimit": 100}});
        let layers = catalog.query_schemas(&query, true, false);
        assert_eq!(
            layers["WhereField0"],
            json!({"anyOf": [{"type": "string", "enum": ["a", "b"]}, {"type": "object", "minProperties": 1,
                "additionalProperties": false, "properties": {"$eq": {"type": "string", "enum": ["a", "b"]},
                "$in": {"type": "array", "items": {"type": "string", "enum": ["a", "b"]}, "minItems": 1, "maxItems": 5, "uniqueItems": true}}}]})
        );
        assert_eq!(
            layers["WhereField1"],
            json!({"type": "object", "minProperties": 1, "additionalProperties": false,
                "properties": {"$contains": {"type": "string"}}})
        );
        assert_eq!(layers["Where0"]["minProperties"], json!(1));
        assert!(layers["Where1"].get("minProperties").is_none());
        assert_eq!(
            layers["Where1"]["properties"]["$not"],
            json!({"$ref": "#/schemas/Where0"})
        );
        assert_eq!(layers["Where"], json!({"$ref": "#/schemas/Where1"}));
    }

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
    fn a_field_path_reads_as_segments_and_spells_back() {
        let segments = path_segments(r"owners[].email").expect("a path");
        assert_eq!(segments.len(), 2);
        assert!(segments[0].array && segments[0].key == "owners");
        let bracketed = path_segments(r#"["display-name"]"#).expect("a path");
        assert!(bracketed[0].bracket && bracketed[0].key == "display-name");
        assert!(path_segments(".name").is_none());
        assert!(path_segments("a..b").is_none());
        assert!(path_segments("1a").is_none());
        assert_eq!(
            path_segments(r#"a["b\"c"]"#).expect("a path")[1].key,
            "b\"c"
        );
        for path in [
            r"owners[].email",
            r#"attributes["http.status-code"]"#,
            r#"["x.y"].value"#,
        ] {
            assert_eq!(spell_path(&path_segments(path).expect("a path")), path);
        }
    }

    #[test]
    fn a_deeply_nested_schema_is_walked_without_recursion() {
        let mut schema = json!({"type": "string"});
        // moved into each new object, never serialized: `json!` of a value clones it recursively
        for _ in 0..100_000 {
            schema = Value::Object(serde_json::Map::from_iter([("items".to_string(), schema)]));
        }
        let mut count = 0;
        walk_schemas(&schema, &mut |_| count += 1);
        assert_eq!(count, 100_001);
        walk_schemas_mut(&mut schema, &mut |node| {
            node.remove("type");
        });
        // dropping the value recurses inside serde_json; leak it so the test measures the walk alone
        std::mem::forget(schema);
    }
}
