//! Arguments and what derives from them: the full argument set, `Input` and the layered query schemas.

use serde_json::{Map, Value, json};

use super::reserved::{ReservedArgument, reserved_argument};
use super::{Catalog, SAFE_INTEGER};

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

impl Catalog {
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
                    if let Some(object) = limit.as_object_mut() {
                        if let Some(max) = relation.get("maxLimit") {
                            object.insert("maximum".into(), max.clone());
                        }
                        if let Some(default) = relation.get("defaultLimit") {
                            object.insert("default".into(), default.clone());
                        }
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
    pub(crate) fn has_path_argument(&self, operation: &Value) -> bool {
        self.full_arguments(operation)
            .iter()
            .any(|argument| value_type_of(argument) == "path")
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
}
