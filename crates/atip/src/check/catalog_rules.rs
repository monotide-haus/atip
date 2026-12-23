//! The catalog a tool serves: ATIP-0022 7, the collections and R1–R5 (ATIP-0018 1), the query registries (ATIP-0031 and ATIP-0032), the domains
//! (ATIP-0020), the `fields` of an output (ATIP-0029 and ATIP-0030), the `schemas` answers (ATIP-0022 6.1) and the registries (ATIP-0002, ATIP-0003).

use std::collections::BTreeSet;

use serde_json::{Map, Value, json};

use super::bad;
use super::input::{PARENT_VERB, collection_action_verbs, input_problems};
use super::json::{has, is_identifier, list, omit, pointer_tokens, same, text, texts};
use super::validator::{rejection, user_validator};
use crate::catalog::{
    Catalog, SAFE_INTEGER, cut_node, implied_codes, is_repeatable, name_of_ref, output_refs,
    path_segments, reach, reserved_argument, schema_refs, value_schema, value_type_of,
    walk_schemas,
};
use crate::condition::{Condition, condition_of, core_code};
use crate::domain::pattern_problem;
use crate::id;

const DEFAULT: &str = "cat.default-member";
const RELATION_MAX_MISSING: &str = "cat.query-relation-max-limit-missing";
const OP_TWICE: &str = "cat.operation-twice";
const SCHEMA_MISSING: &str = "cat.schema-missing";
const SKILLS_MISSING: &str = "cat.skills-missing";
const NO_DOCUMENT: &str = "cat.operation-without-document";
const NO_ENTRY: &str = "cat.document-without-entry";
const ENTRY_DIFFERS: &str = "cat.entry-differs";
const COLLECTION_UNDECLARED: &str = "cat.collection-undeclared";
const COLLECTION_NO_DOCUMENT: &str = "cat.collection-without-document";
const COLLECTION_DIFFERS: &str = "cat.collection-document-differs";
const COLLECTION_OPERATIONS: &str = "cat.collection-operations";
const COLLECTION_ORDER: &str = "cat.collection-order";
const R1: &str = "cat.r1-root-is-collection";
const R2: &str = "cat.r2-id-verb";
const R3: &str = "cat.r3-action-is-child";
const R4: &str = "cat.r4-collection-twice";
const R5: &str = "cat.r5-reserved-name";
const ATIP_PREFIX: &str = "cat.atip-prefix-reserved";
const R5_CHILD: &str = "cat.r5-skills-child-collection";
const PARENT_MISSING: &str = "cat.parent-missing";
const PARENT_NESTED: &str = "cat.parent-has-parent";
const PARENT_SINGLETON: &str = "cat.parent-singleton";
const PARENT_ARGUMENT: &str = "cat.parent-argument";
const SINGLETON_VERB: &str = "cat.singleton-verb";
const VERB_EFFECT: &str = "cat.verb-effect";
const VERB_ID: &str = "cat.verb-id";
const DELETE_ARGUMENTS: &str = "cat.delete-arguments";
const DRY_RUN: &str = "cat.dry-run";
const ACTION_ON: &str = "cat.action-on";
const LIST_OUTPUT: &str = "cat.list-output";
const ITEM_SCHEMA: &str = "cat.item-schema";
const QUERY_FIELD: &str = "cat.query-field";
const QUERY_OPERATORS: &str = "cat.query-operators";
const QUERY_SORTABLE: &str = "cat.query-sortable-repeatable";
const QUERY_DEFAULT_SORT: &str = "cat.query-default-sort";
const QUERY_RELATION: &str = "cat.query-relation";
const QUERY_RELATION_MAX: &str = "cat.query-relation-max-limit";
const QUERY_ARGUMENTS: &str = "cat.query-arguments";
const LAYERS: &str = "cat.query-layers";
const ARG_ID: &str = "cat.argument-ends-in-id";
const ARG_FORBIDDEN: &str = "cat.argument-name-reserved-for-cli";
const ARG_RESERVED: &str = "cat.reserved-shape";
const ARG_BOOLEAN: &str = "cat.boolean-argument";
const ARG_REQUIRED_DEFAULT: &str = "cat.required-with-default";
const ARG_ENUM_DEFAULT: &str = "cat.enum-default";
const ARG_DEFAULT_DOMAIN: &str = "cat.default-outside-domain";
const ARG_TWICE: &str = "cat.argument-twice";
const ARG_UNKNOWN: &str = "cat.argument-unknown-reference";
const ARG_FIELDS: &str = "cat.fields-listed-and-implied";
const ARG_SHARED: &str = "cat.argument-shared-and-full";
const ARG_TYPE: &str = "cat.argument-type-differs";
const ARG_UNUSED: &str = "cat.shared-argument-unused";
const CLI_VARIADIC: &str = "cat.cli-variadic";
const CLI_COUNT: &str = "cat.cli-count";
const CLI_VALUE_NAME: &str = "cat.cli-value-name";
const CLI_COMMA_LIST: &str = "cat.cli-comma-list";
const CLI_POSITION: &str = "cat.cli-position-gap";
const CLI_SHORT: &str = "cat.cli-short-twice";
const CLI_MEMBER: &str = "cat.cli-member-on-other-binding";
const PATH_ARGUMENT: &str = "cat.path-argument-without-file-system";
const IDEMPOTENCY: &str = "cat.idempotency";
const IDEMPOTENCY_RECONCILE: &str = "cat.idempotency-required-code";
const ASYNC: &str = "cat.async";
const ASYNC_ARGUMENTS: &str = "cat.async-monitor-arguments";
const COMMIT: &str = "cat.commit-digest-pair";
const CURSOR: &str = "cat.cursor-without-limit";
const LIST_PAGING: &str = "cat.list-without-paging";
const BATCH: &str = "cat.batch";
const OUTPUTS: &str = "cat.outputs";
const OUTPUTS_TOLD: &str = "cat.outputs-not-told-apart";
const ERROR_IMPLIED: &str = "cat.implied-code-listed";
const ERROR_UNREGISTERED: &str = "cat.code-unregistered";
const CONSTRAINT_NAME: &str = "cat.constraint-names-unknown";
const CONSTRAINT_TWICE: &str = "cat.constraint-twice";
const CONSTRAINT_CODE: &str = "cat.constraint-code-unlisted";
const CONSTRAINT_IN: &str = "cat.constraint-in";
const VALIDATOR: &str = "cat.validator";
const EXAMPLE: &str = "cat.example-invalid";
const NO_SCHEMAS: &str = "cat.schemas-missing";
const INPUT_MISSING: &str = "cat.input-missing";
const INPUT_DIFFERS: &str = "cat.input-differs";
const SCHEMA_REF: &str = "cat.schema-ref";
const SCHEMA_UNREACHED: &str = "cat.schema-unreached";
const SCHEMA_SUBSET: &str = "cat.schema-dialect-subset";
const SCHEMA_COMPILE: &str = "cat.schema-does-not-compile";
const REJECTS: &str = "cat.rejects";
const FIELDS_DEFAULT: &str = "fields.default-not-in-paths";
const FIELDS_KEEP: &str = "fields.keep-also-path";
const FIELDS_RECORDS: &str = "fields.records-leave-declared";
const FIELDS_PATH: &str = "fields.path-undeclared";
const FIELDS_ARRAY: &str = "fields.path-array-brackets";
const FIELDS_SPELLING: &str = "fields.path-spelling";
const FIELDS_CUT: &str = "fields.cut-node-not-projectable";
const REGISTRY_TWICE: &str = "registry.code-twice";
const REGISTRY_RETIRED: &str = "registry.code-of-atip1";
const REGISTRY_CORE: &str = "registry.core-code-fixed";
const REGISTRY_GRAMMAR: &str = "registry.code-grammar";
const REGISTRY_REFUSED: &str = "registry.refused-differs-from-condition";
const REGISTRY_RETRYABLE: &str = "registry.retryable-differs-from-condition";
const REGISTRY_VERDICT: &str = "registry.verdict";
const REGISTRY_REASON: &str = "registry.reason-twice";
const REGISTRY_MISSING: &str = "registry.core-code-missing";
const WARNING_TWICE: &str = "registry.warning-twice";
const REGISTRY_MEANING: &str = "registry.meaning-differs";

const DOMAIN_TYPE: &str = "domain.value-type";
const DOMAIN_KEYWORD: &str = "domain.keyword";
const DOMAIN_PATTERN: &str = "domain.pattern";
const DOMAIN_SAFE: &str = "domain.safe-integer";

const NUMERIC_KEYWORDS: [&str; 5] = [
    "minimum",
    "maximum",
    "exclusiveMinimum",
    "exclusiveMaximum",
    "multipleOf",
];
const STRING_KEYWORDS: [&str; 3] = ["minLength", "maxLength", "pattern"];
const STRUCTURAL_KEYWORDS: [&str; 7] = [
    "type",
    "enum",
    "const",
    "properties",
    "required",
    "additionalProperties",
    "items",
];
const DOMAIN_ANNOTATIONS: [&str; 4] = ["title", "description", "$comment", "format"];
const FORBIDDEN_NAMES: [&str; 4] = ["json", "input", "help", "version"];
const ALWAYS_CODES: [&str; 6] = [
    "INPUT_INVALID",
    "INPUT_TOO_LARGE",
    "OPERATION_NOT_FOUND",
    "OPERATION_REQUIRED",
    "AUTHENTICATION_REQUIRED",
    "INTERNAL",
];
/// The code names of atip/1 that atip/2 no longer has.
const RETIRED_CODES: [&str; 4] = [
    "USAGE",
    "UNKNOWN_COMMAND",
    "COMMAND_REQUIRED",
    "OPERATION_REUSED",
];
/// The keywords outside the subset the checker reads (no conditional, unevaluated or dependent schemas).
pub(crate) const FORBIDDEN_KEYWORDS: [&str; 8] = [
    "if",
    "then",
    "else",
    "unevaluatedProperties",
    "unevaluatedItems",
    "dependentRequired",
    "dependentSchemas",
    "dependencies",
];
const CUT_ANNOTATIONS: [&str; 8] = [
    "title",
    "description",
    "default",
    "examples",
    "deprecated",
    "readOnly",
    "writeOnly",
    "$comment",
];

/// The domain keywords of a value type, `None` for a type that has no domain.
fn domain_keywords(value_type: &str) -> Option<Vec<&'static str>> {
    match value_type {
        "integer" | "number" => Some(NUMERIC_KEYWORDS.to_vec()),
        "string" | "path" => Some(STRING_KEYWORDS.to_vec()),
        "json" => Some(
            NUMERIC_KEYWORDS
                .iter()
                .chain(&STRING_KEYWORDS)
                .chain(&STRUCTURAL_KEYWORDS)
                .copied()
                .collect(),
        ),
        _ => None,
    }
}

/// ATIP-0020, ATIP-0019 2: a domain keeps to its value type's profile; patterns have the I-Regexp form; integer bounds are safe. A `json`
/// domain's `properties`, `items` and `additionalProperties` are judged one level down, as check.ts does.
fn domain_problems(value_type: &str, domain: &Map<String, Value>, at: &str, out: &mut Vec<String>) {
    let mut todo: Vec<(&Map<String, Value>, String, bool)> = vec![(domain, at.to_string(), false)];
    while let Some((domain, at, nested)) = todo.pop() {
        let Some(allowed) = domain_keywords(value_type) else {
            out.push(bad(
                DOMAIN_TYPE,
                format!("{at}: a {value_type} argument has no domain"),
            ));
            return;
        };
        let mut below: Vec<(&Map<String, Value>, String, bool)> = Vec::new();
        for (key, value) in domain {
            if DOMAIN_ANNOTATIONS.contains(&key.as_str()) {
                continue;
            }
            if !allowed.contains(&key.as_str()) {
                out.push(bad(DOMAIN_KEYWORD, format!("{at}: domain keyword {key} is outside the profile of {value_type} (ATIP-0020 2)")));
                continue;
            }
            if key == "pattern" {
                let pattern = text(value);
                if let Some(problem) = pattern_problem(&pattern) {
                    out.push(bad(
                        DOMAIN_PATTERN,
                        format!("{at}: pattern {pattern} {problem} (ATIP-0020 3)"),
                    ));
                }
            }
            if value_type == "integer"
                && NUMERIC_KEYWORDS.contains(&key.as_str())
                && key != "multipleOf"
            {
                let safe = value
                    .as_f64()
                    .is_some_and(|number| number.abs() <= SAFE_INTEGER as f64);
                if !safe {
                    out.push(bad(
                        DOMAIN_SAFE,
                        format!(
                            "{at}: integer bound {key} {} is outside ±(2^53-1) (ATIP-0019 2)",
                            text(value)
                        ),
                    ));
                }
            }
            if value_type == "json"
                && !nested
                && key == "properties"
                && let Some(children) = value.as_object()
            {
                for (name, child) in children {
                    if let Some(child) = child.as_object() {
                        below.push((child, format!("{at}.{name}"), true));
                    }
                }
            }
            if value_type == "json"
                && (key == "items" || key == "additionalProperties")
                && let Some(child) = value.as_object()
            {
                below.push((child, format!("{at}.{key}"), true));
            }
        }
        todo.extend(below.into_iter().rev());
    }
}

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

/// Whether a pattern of a comma list may admit a comma, by the textual test check.ts makes.
fn comma_pattern(pattern: &str) -> bool {
    let admits = pattern.contains(',')
        || pattern.contains("[^")
        || pattern.contains("\\S")
        || pattern.contains(".*");
    let class_first = pattern.strip_prefix("^[").is_some_and(|rest| {
        rest.find(']').is_some_and(|end| {
            rest[..end]
                .bytes()
                .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
        })
    });
    admits && !class_first
}

/// The `--help` placeholder of an argument: its `cli.valueName`, which a document omits when it is the name in
/// `UPPER_SNAKE_CASE` (ATIP-0033 3.1 and 5.2 rule 4), so that an absent one is that name.
fn value_name(argument: &Value) -> Value {
    if let Some(shown) = argument["cli"]["valueName"].as_str() {
        return json!(shown);
    }
    let mut snake = String::new();
    for c in text(&argument["name"]).chars() {
        if c.is_ascii_uppercase() {
            snake.push('_');
        }
        snake.push(c.to_ascii_uppercase());
    }
    json!(snake)
}

/// What an operation's own definition of a shared argument changes that ATIP-0027 1.3 fixes (ATIP-0019 5.1 lets it change
/// `required`, `default`, the `cli` member and an enum to a subset of the shared one): the value type, `repeatable`, the
/// `domain`, `cli.valueName` (the same name with another value name is another meaning; an absent one is the default) and, of an enum, a value the shared
/// enum does not list. `help` is restated and not compared.
fn shared_differences(own: &Value, shared: &Value) -> Vec<String> {
    let mut out = Vec::new();
    let (own_type, kept_type) = (value_type_of(own), value_type_of(shared));
    if own_type != kept_type {
        out.push(format!(
            "is {own_type} here and {kept_type} as the shared argument of the tree"
        ));
    } else if own_type == "enum" {
        let held = list(&shared["possibleValues"]);
        if list(&own["possibleValues"])
            .iter()
            .any(|value| !held.contains(value))
        {
            out.push("lists values the shared enum of the tree does not".to_string());
        }
    }
    for (member, here, there) in [
        (
            "repeatable",
            json!(is_repeatable(own)),
            json!(is_repeatable(shared)),
        ),
        ("domain", own["domain"].clone(), shared["domain"].clone()),
        ("cli.valueName", value_name(own), value_name(shared)),
    ] {
        if here != there {
            out.push(format!(
                "has {member} {here} here and {there} as the shared argument of the tree"
            ));
        }
    }
    out
}

fn argument_problems(
    catalog: &Catalog,
    argument: &Value,
    at: &str,
    out: &mut Vec<String>,
    operation: Option<&Value>,
) {
    let name = text(&argument["name"]);
    let value_type = value_type_of(argument);
    if name.ends_with("Id") {
        out.push(bad(
            ARG_ID,
            format!("{at}: argument {name} ends in Id (ATIP-0018 1.4)"),
        ));
    }
    if FORBIDDEN_NAMES.contains(&name.as_ref()) {
        out.push(bad(
            ARG_FORBIDDEN,
            format!("{at}: no operation defines an argument named {name}"),
        ));
    }
    if let Some(reserved) = reserved_argument(&name) {
        if value_type != reserved.value_type.as_str()
            || is_repeatable(argument) != reserved.repeatable
        {
            out.push(bad(
                ARG_RESERVED,
                format!(
                    "{at}: reserved argument {name} has its fixed shape ({}{}), not {value_type}",
                    reserved.value_type.as_str(),
                    if reserved.repeatable {
                        ", repeatable"
                    } else {
                        ""
                    }
                ),
            ));
        }
        let query_limits = operation
            .and_then(|operation| super::input::query_of(catalog, operation))
            .map(|query| &query["limits"])
            .filter(|limits| limits.is_object());
        let wanted = reserved.domain().map(|mut domain| {
            if let (true, Some(limits), Some(object)) =
                (name == "limit", query_limits, domain.as_object_mut())
            {
                object.insert(
                    "maximum".into(),
                    limits.get("maxLimit").cloned().unwrap_or(Value::Null),
                );
            }
            domain
        });
        if let Some(wanted) = wanted
            && (!argument["domain"].is_object() || !same(&argument["domain"], &wanted))
        {
            out.push(bad(
                ARG_RESERVED,
                format!("{at}: reserved argument {name} keeps the domain {wanted}"),
            ));
        }
        if name == "sort" && catalog.binding() == "cli" && argument["cli"]["commaList"] != true {
            out.push(bad(ARG_RESERVED, format!("{at}: reserved argument sort declares cli.commaList: true on the CLI (ATIP-0031 5 rule 6)")));
        }
    }
    let default = argument.get("default");
    if value_type == "boolean"
        && (default.is_some() || argument["required"] == true || is_repeatable(argument))
    {
        out.push(bad(
            ARG_BOOLEAN,
            format!("{at}: a boolean argument is never required or repeatable and has no default"),
        ));
    }
    if argument["required"] == true && default.is_some() {
        out.push(bad(
            ARG_REQUIRED_DEFAULT,
            format!("{at}: a required argument has no default"),
        ));
    }
    if value_type == "enum" {
        let values = list(&argument["possibleValues"]);
        let defaults: Vec<&Value> = match default {
            Some(Value::Array(items)) => items.iter().collect(),
            Some(other) => vec![other],
            None => Vec::new(),
        };
        for value in defaults {
            if !values.contains(value) {
                out.push(bad(
                    ARG_ENUM_DEFAULT,
                    format!("{at}: default {} is not in possibleValues", text(value)),
                ));
            }
        }
    }
    let defaults = |default: &Value| -> Vec<Value> {
        if is_repeatable(argument) {
            list(default).to_vec()
        } else {
            vec![default.clone()]
        }
    };
    if let Some(domain) = argument["domain"].as_object() {
        domain_problems(value_type, domain, at, out);
        if let Some(default) = default.filter(|default| !default.is_null()) {
            let element = value_schema(argument);
            for value in defaults(default) {
                if let Some(why) = rejection(&element, &value) {
                    out.push(bad(
                        ARG_DEFAULT_DOMAIN,
                        format!("{at}: default {value} is outside the domain ({why})"),
                    ));
                }
            }
        }
    }
    if let (Some(default), false) = (default, argument["domain"].is_object()) {
        let element = value_schema(argument);
        for value in defaults(default) {
            if let Some(why) = rejection(&element, &value) {
                out.push(bad(
                    ARG_DEFAULT_DOMAIN,
                    format!("{at}: default {value} does not fit the value type ({why})"),
                ));
            }
        }
    }
    let cli = argument["cli"].as_object();
    let binding = catalog.binding();
    if cli.is_some() && binding != "cli" {
        out.push(bad(
            CLI_MEMBER,
            format!(
                "{at}: a catalog served by {binding} carries no cli member (ATIP-0025 4 rule 16)"
            ),
        ));
    }
    if value_type == "path" && (binding == "http" || (binding == "mcp" && !catalog.stdio)) {
        out.push(bad(PATH_ARGUMENT, format!("{at}: a {binding} catalog has no path argument (no shared file system, ATIP-0025 4 rule 16)")));
    }
    if let Some(cli) = cli {
        if cli.get("variadic") == Some(&Value::Bool(true))
            && (!cli.contains_key("position") || !is_repeatable(argument))
        {
            out.push(bad(
                CLI_VARIADIC,
                format!("{at}: cli.variadic needs cli.position and a repeatable argument"),
            ));
        }
        if cli.get("count") == Some(&Value::Bool(true))
            && (value_type != "integer" || is_repeatable(argument))
        {
            out.push(bad(
                CLI_COUNT,
                format!("{at}: cli.count is for a single integer argument"),
            ));
        }
        if cli.contains_key("valueName")
            && (value_type == "boolean" || cli.get("count") == Some(&Value::Bool(true)))
        {
            out.push(bad(
                CLI_VALUE_NAME,
                format!("{at}: a boolean or a count takes no value and declares no cli.valueName"),
            ));
        }
        if cli.get("commaList") == Some(&Value::Bool(true)) {
            if !is_repeatable(argument)
                || !matches!(
                    value_type,
                    "string" | "integer" | "number" | "path" | "enum"
                )
            {
                out.push(bad(CLI_COMMA_LIST, format!("{at}: cli.commaList needs a repeatable string, integer, number, path or enum argument")));
            }
            if list(&argument["possibleValues"])
                .iter()
                .any(|value| text(value).contains(','))
            {
                out.push(bad(
                    CLI_COMMA_LIST,
                    format!("{at}: a comma list's values hold no comma"),
                ));
            }
            if name != "sort"
                && argument["domain"]["pattern"]
                    .as_str()
                    .is_some_and(comma_pattern)
            {
                out.push(bad(
                    CLI_COMMA_LIST,
                    format!("{at}: a comma list's pattern must not admit a comma"),
                ));
            }
        }
    }
}

/// The schema a field path leads to in a record schema (ATIP-0029 1, ATIP-0030 3), or `None`.
pub(crate) fn resolve_path<'s>(
    schemas: &'s Map<String, Value>,
    record: &'s Value,
    path: &str,
) -> Option<&'s Value> {
    static EMPTY: Value = Value::Null;
    let segments = path_segments(path)?;
    let mut at: &Value = record;
    for (index, segment) in segments.iter().enumerate() {
        let properties = at["properties"].as_object();
        let next: &Value =
            if let Some(next) = properties.and_then(|properties| properties.get(&segment.key)) {
                next
            } else if index > 0
                && properties.is_none_or(Map::is_empty)
                && (at["additionalProperties"].is_object() || at["additionalProperties"] == true)
            {
                if at["additionalProperties"].is_object() {
                    &at["additionalProperties"]
                } else {
                    &EMPTY
                }
            } else {
                return None;
            };
        at = cut_node(schemas, Some(next)).unwrap_or(next);
        if segment.array {
            if at["type"] != "array" {
                return None;
            }
            let items = &at["items"];
            at = cut_node(schemas, Some(items)).unwrap_or(items);
        }
    }
    Some(at)
}

/// Why `node` is not a projectable cut node (ATIP-0030 5), or `None` when it is.
fn projectable_reason(node: Option<&Value>) -> Option<String> {
    let Some(object) = node.and_then(Value::as_object) else {
        return Some("a cut node is never a boolean schema".to_string());
    };
    let keys: Vec<&str> = object
        .keys()
        .map(String::as_str)
        .filter(|key| !CUT_ANNOTATIONS.contains(key))
        .collect();
    if keys == ["$ref"] {
        return None;
    }
    if keys == ["anyOf"] {
        let branches = list(&object["anyOf"]);
        let nullable = branches.len() == 2
            && branches.iter().any(|branch| {
                branch.is_object()
                    && same(&omit(branch, &CUT_ANNOTATIONS), &json!({"type": "null"}))
            });
        return (!nullable).then(|| {
            "an anyOf cut node has exactly two branches, one of them {\"type\": \"null\"}"
                .to_string()
        });
    }
    let types: Vec<&Value> = match &object.get("type") {
        Some(Value::Array(types)) => types.iter().collect(),
        Some(other) => vec![other],
        None => vec![&Value::Null],
    };
    let kind = if types.len() == 2 && types.iter().any(|t| **t == "null") {
        types
            .iter()
            .find(|t| ***t != "null")
            .and_then(|t| t.as_str())
    } else if types.len() == 1 {
        types[0].as_str()
    } else {
        None
    };
    let allowed: &[&str] = match kind {
        Some("object") => &["type", "properties", "required", "additionalProperties"],
        Some("array") => &["type", "items", "minItems", "maxItems"],
        _ => {
            return Some(
                "a cut node is an object or array schema, a $ref or a nullable union".to_string(),
            );
        }
    };
    let extra: Vec<&str> = keys
        .into_iter()
        .filter(|key| !allowed.contains(key))
        .collect();
    (!extra.is_empty()).then(|| {
        format!(
            "{} cut nodes use only {}; this one has {}",
            kind.unwrap_or_default(),
            allowed.join(", "),
            extra.join(", ")
        )
    })
}

/// The projectability of every schema `node` reaches through `$ref`, the null-admitting union and `items` (ATIP-0030 5).
fn cut_problems(
    schemas: &Map<String, Value>,
    node: Option<&Value>,
    label: &str,
    out: &mut Vec<String>,
) {
    let mut seen: BTreeSet<&str> = BTreeSet::new();
    let mut current = node;
    for _ in 0..50 {
        let Some(node) = current else {
            return;
        };
        if let Some(why) = projectable_reason(Some(node)) {
            let problem = bad(
                FIELDS_CUT,
                format!("{label} is not a projectable cut node: {why} (ATIP-0030 5)"),
            );
            if !out.contains(&problem) {
                out.push(problem);
            }
            return;
        }
        let Some(object) = node.as_object() else {
            return;
        };
        if let Some(reference) = object.get("$ref").and_then(Value::as_str) {
            let name = name_of_ref(reference);
            if !seen.insert(name) {
                return;
            }
            current = schemas.get(name);
        } else if let Some(branches) = object.get("anyOf").and_then(Value::as_array) {
            current = branches
                .iter()
                .find(|branch| !(branch.is_object() && branch["type"] == "null"));
        } else if object.get("type") == Some(&json!("array"))
            || object
                .get("type")
                .and_then(Value::as_array)
                .is_some_and(|types| types.contains(&json!("array")))
        {
            current = object.get("items");
        } else {
            return;
        }
    }
}

/// ATIP-0030 7 rule 10: the declared `fields` of an output are consistent.
fn fields_problems(
    catalog: &Catalog,
    operation: &Value,
    output: &Value,
    schemas: &Map<String, Value>,
    at: &str,
    out: &mut Vec<String>,
) {
    let fields = &output["fields"];
    let paths = texts(&fields["paths"]);
    let keep = texts(&fields["keep"]);
    for path in texts(&fields["default"]) {
        if !paths.contains(&path) {
            out.push(bad(
                FIELDS_DEFAULT,
                format!("{at}: default path {path} is not in paths (ATIP-0030 7 rule 10)"),
            ));
        }
    }
    for path in &keep {
        if paths.contains(path) {
            out.push(bad(
                FIELDS_KEEP,
                format!("{at}: {path} is both kept and selectable (ATIP-0030 7 rule 10)"),
            ));
        }
    }
    let Some(root) = schemas.get(name_of_ref(&text(&output["schemaRef"]))) else {
        return;
    };
    cut_problems(schemas, Some(root), &format!("{at}: the root schema"), out);
    let mut current = cut_node(schemas, Some(root));
    for token in pointer_tokens(&text(&fields["records"])) {
        let next = current.and_then(|node| node["properties"].get(&token));
        if let Some(next) = next {
            cut_problems(
                schemas,
                Some(next),
                &format!("{at}: the schema at {token}"),
                out,
            );
        }
        current = next.and_then(|next| cut_node(schemas, Some(next)));
        if current.is_none() {
            out.push(bad(
                FIELDS_RECORDS,
                format!(
                    "{at}: records {} leaves the declared members at {token} (ATIP-0030 7 rule 10)",
                    text(&fields["records"])
                ),
            ));
            return;
        }
    }
    if current.is_some_and(|node| node["type"] == "array") {
        current = current.and_then(|node| cut_node(schemas, node.get("items")));
    }
    for path in paths.iter().chain(&keep) {
        let Some(segments) = path_segments(path) else {
            continue;
        };
        let mut at_node = current;
        for (index, segment) in segments.iter().enumerate() {
            let Some(node) = at_node else {
                break;
            };
            let properties = node["properties"].as_object();
            let declared =
                properties.is_some_and(|properties| properties.contains_key(&segment.key));
            let identifier = is_identifier(&segment.key);
            if segment.bracket == identifier {
                out.push(bad(
                    FIELDS_SPELLING,
                    format!(
                        "{at}: {path} writes {} {} (ATIP-0029 2 rule 14)",
                        segment.key,
                        if segment.bracket {
                            "in brackets although it is an identifier"
                        } else {
                            "without brackets although it is not an identifier"
                        }
                    ),
                ));
            }
            if !declared {
                let map_node = node["additionalProperties"].is_object()
                    || node["additionalProperties"] == true;
                if map_node && index > 0 && properties.is_none_or(Map::is_empty) {
                    at_node = node
                        .get("additionalProperties")
                        .filter(|value| value.is_object())
                        .and_then(|value| cut_node(schemas, Some(value)));
                    if segment.array {
                        at_node = at_node.and_then(|value| cut_node(schemas, value.get("items")));
                    }
                    continue;
                }
                out.push(bad(
                    FIELDS_PATH,
                    format!(
                        "{at}: path {path} names {}, which is not declared (ATIP-0030 7 rule 10)",
                        segment.key
                    ),
                ));
                break;
            }
            let member = properties.and_then(|properties| properties.get(&segment.key));
            at_node = cut_node(schemas, member);
            if segment.array {
                if !at_node.is_some_and(|value| value["type"] == "array") {
                    out.push(bad(
                        FIELDS_ARRAY,
                        format!(
                            "{at}: path {path} goes through {}[] but it is not an array (ATIP-0029 1)",
                            segment.key
                        ),
                    ));
                    break;
                }
                at_node = at_node.and_then(|value| cut_node(schemas, value.get("items")));
            } else if at_node.is_some_and(|value| value["type"] == "array")
                && index < segments.len() - 1
            {
                out.push(bad(
                    FIELDS_ARRAY,
                    format!(
                        "{at}: path {path} goes through the array {} without [] (ATIP-0029 1)",
                        segment.key
                    ),
                ));
                break;
            }
            if index < segments.len() - 1 {
                cut_problems(
                    schemas,
                    member,
                    &format!("{at}: {}, an ancestor of {path}", segment.key),
                    out,
                );
            }
        }
    }
    // The cut nodes of the relations are projectable too (ATIP-0032 2 rule 5).
    if let Some(query) = super::input::query_of(catalog, operation) {
        for relation in list(&query["relations"]) {
            let name = text(&relation["name"]);
            if let Some(member) = current.and_then(|node| node["properties"].get(name.as_ref())) {
                cut_problems(
                    schemas,
                    Some(member),
                    &format!("{at}: relation {name}"),
                    out,
                );
            }
        }
    }
}

/// ATIP-0022 7 rule 15: a member that holds its default value is absent from every document.
fn default_problems(catalog: &Catalog, out: &mut Vec<String>) {
    let mut arguments: Vec<(String, &Value)> = list(&catalog.tree["arguments"])
        .iter()
        .filter(|argument| argument.is_object())
        .map(|argument| {
            (
                format!("tree argument {}", text(&argument["name"])),
                argument,
            )
        })
        .collect();
    for collection in catalog.collections.values() {
        if collection["singleton"] == false {
            out.push(bad(DEFAULT, format!("collection {}: singleton false is the default and is omitted (ATIP-0022 7 rule 15)", text(&collection["collection"]))));
        }
        for field in list(&collection["query"]["fields"]) {
            if field["valueType"] == "string" {
                out.push(bad(
                    DEFAULT,
                    format!(
                        "query field {}: valueType string is the default and is omitted",
                        text(&field["name"])
                    ),
                ));
            }
            if field["repeatable"] == false || field["sortable"] == false {
                out.push(bad(DEFAULT, format!("query field {}: repeatable false and sortable false are the default and are omitted", text(&field["name"]))));
            }
        }
        for relation in list(&collection["query"]["relations"]) {
            if relation["many"] == false {
                out.push(bad(
                    DEFAULT,
                    format!(
                        "relation {}: many false is the default and is omitted",
                        text(&relation["name"])
                    ),
                ));
            }
        }
    }
    for (id, operation) in &catalog.operations {
        for argument in list(&operation["arguments"])
            .iter()
            .filter(|argument| argument.is_object())
        {
            arguments.push((
                format!("{id} argument {}", text(&argument["name"])),
                argument,
            ));
        }
        for output in list(&operation["outputs"]) {
            if output["kind"] == "report" {
                out.push(bad(
                    DEFAULT,
                    format!(
                        "{id}: output kind report is the default and is omitted (ATIP-0022 7 rule 15)"
                    ),
                ));
            }
            if output["schemaVersion"] == "1.0" {
                out.push(bad(DEFAULT, format!("{id}: output schemaVersion 1.0 is the default and is omitted (ATIP-0022 7 rule 15)")));
            }
        }
        if operation["input"]["batch"] == false {
            out.push(bad(
                DEFAULT,
                format!(
                    "{id}: input.batch false is the default and is omitted (ATIP-0022 7 rule 15)"
                ),
            ));
        }
    }
    for (at, argument) in arguments {
        let value_type = value_type_of(argument);
        let default = argument.get("default");
        let at_default = [
            ("required", argument["required"] == false),
            ("repeatable", argument["repeatable"] == false),
            ("valueType", argument["valueType"] == "string"),
            (
                "default",
                default == Some(&Value::Null)
                    || (value_type == "boolean" && default == Some(&Value::Bool(false)))
                    || (argument["cli"]["count"] == true
                        && default.is_some_and(|value| value.as_f64() == Some(0.0))),
            ),
        ];
        for (member, held) in at_default {
            if held {
                out.push(bad(
                    DEFAULT,
                    format!(
                        "{at}: {member} holds its default and is omitted (ATIP-0022 7 rule 15)"
                    ),
                ));
            }
        }
        if argument["cli"].is_object() {
            for key in ["variadic", "commaList", "count"] {
                if argument["cli"][key] == false {
                    out.push(bad(DEFAULT, format!("{at}: cli.{key} false is the default and is omitted (ATIP-0022 7 rule 15)")));
                }
            }
        }
    }
    for entry in &catalog.errors {
        if entry["verdict"] == false {
            out.push(bad(
                DEFAULT,
                format!(
                    "registry {}: verdict false is the default and is omitted",
                    text(&entry["code"])
                ),
            ));
        }
    }
}

/// The codes an operation document must leave implied and the registry must hold, for the features the catalog offers.
fn required_codes(catalog: &Catalog) -> Vec<&'static str> {
    let mut codes: Vec<&'static str> = ALWAYS_CODES.to_vec();
    for operation in catalog.operations.values() {
        for code in implied_codes(operation, &catalog.full_arguments(operation)) {
            if code != "INPUT_CONFLICT" && code != "BATCH_INCOMPLETE" && !codes.contains(&code) {
                codes.push(code);
            }
        }
    }
    if catalog
        .operations
        .values()
        .any(|operation| operation["input"]["batch"] == true)
        && !codes.contains(&"BATCH_INCOMPLETE")
    {
        codes.push("BATCH_INCOMPLETE");
    }
    codes
}

/// The collections, their documents, R1–R5, nesting and singletons (ATIP-0018 1, 2).
fn collection_problems(catalog: &Catalog, out: &mut Vec<String>) {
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
        for key in ["summary", "parent", "singleton", "item", "query"] {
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
}

/// The query registry of one collection (ATIP-0031 2, 5, ATIP-0032 2, ATIP-0031 7 rule 4 and ATIP-0020 4.1).
fn query_registry_problems(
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

/// What an operation's own argument means for ATIP-0027 1.3: its value type (a `cli.count` integer is a kind of its own), where
/// the name holds one meaning and the `--help` placeholder that tells two meanings apart across collections.
struct Meaning<'c> {
    name: String,
    kind: String,
    /// A `boolean` or `cli.count` argument: its name holds one meaning tool-wide.
    tool_wide: bool,
    /// The collection, none for a root operation.
    collection: Option<&'c str>,
    value_name: Value,
    operation: &'c str,
}

impl<'c> Meaning<'c> {
    fn of(argument: &Value, collection: Option<&'c str>, operation: &'c str) -> Self {
        let value_type = value_type_of(argument);
        let count = argument["cli"]["count"] == true;
        Meaning {
            name: text(&argument["name"]).into_owned(),
            kind: if count {
                format!("{value_type} with cli.count")
            } else {
                value_type.to_string()
            },
            tool_wide: value_type == "boolean" || count,
            collection,
            value_name: value_name(argument),
            operation,
        }
    }

    /// Whether two arguments of one name mean different things where ATIP-0027 1.3 lets the name hold one meaning only: tool-wide
    /// when either is a `boolean` or `cli.count` argument, within a collection (or across root operations) otherwise, and on the CLI
    /// across collections when they show the same value name.
    fn clashes(&self, other: &Meaning, cli: bool) -> bool {
        self.name == other.name
            && self.kind != other.kind
            && (self.tool_wide
                || other.tool_wide
                || self.collection == other.collection
                || (cli && self.value_name == other.value_name))
    }
}

/// Every rule of the registry `catalog-rules` and the binding rules over the catalog a tool serves: one line per problem, empty when the
/// catalog is right.
#[expect(
    clippy::too_many_lines,
    reason = "one pass over the rules of the registry `catalog-rules` in the order check.ts reports them"
)]
pub fn catalog_problems(catalog: &Catalog) -> Vec<String> {
    let mut out = Vec::new();
    default_problems(catalog, &mut out);
    let tree = &catalog.tree;
    let entries = catalog.entries();
    let ids: Vec<String> = catalog
        .operation_ids()
        .into_iter()
        .map(str::to_string)
        .collect();
    let tree_arguments: Vec<String> = list(&tree["arguments"])
        .iter()
        .filter(|argument| argument.is_object())
        .map(|argument| text(&argument["name"]).into_owned())
        .collect();
    let distinct: BTreeSet<&String> = ids.iter().collect();
    if distinct.len() != ids.len() {
        out.push(bad(OP_TWICE, "an operation appears twice in the tree"));
    }
    if !ids.iter().any(|id| id == "schema") {
        out.push(bad(SCHEMA_MISSING, "the tree lists no `schema` operation"));
    }
    if list(&tree["collections"]).is_empty() && ids.iter().any(|id| id::split(id).0.is_some()) {
        out.push(bad(
            COLLECTION_UNDECLARED,
            "the tree declares no collection although operations belong to one",
        ));
    }
    collection_problems(catalog, &mut out);
    for (name, collection) in &catalog.collections {
        query_registry_problems(catalog, name, collection, &mut out);
    }
    for id in &ids {
        let Some(operation) = catalog.operations.get(id) else {
            out.push(bad(
                NO_DOCUMENT,
                format!("{id} is in the tree and has no operation document"),
            ));
            continue;
        };
        let entry = entries
            .iter()
            .find(|entry| entry["operation"] == id.as_str())
            .unwrap_or(&Value::Null);
        if operation["summary"] != entry["summary"]
            || operation["effect"] != entry["effect"]
            || operation["on"] != entry["on"]
        {
            out.push(bad(ENTRY_DIFFERS, format!("{id}: the tree entry says another summary, effect or on than the operation document")));
        }
    }
    for id in catalog.operations.keys() {
        if !ids.contains(id) {
            out.push(bad(
                NO_ENTRY,
                format!("{id} has an operation document and is not in the tree"),
            ));
        }
    }
    for argument in list(&tree["arguments"]) {
        argument_problems(
            catalog,
            argument,
            &format!("tree argument {}", text(&argument["name"])),
            &mut out,
            None,
        );
    }
    let mut used: BTreeSet<String> = BTreeSet::new();
    let mut meanings: Vec<Meaning> = Vec::new();
    let cli = catalog.binding() == "cli";
    for id in &ids {
        let Some(operation) = catalog.operations.get(id) else {
            continue;
        };
        let answer = catalog.schemas.get(id);
        let at = id.as_str();
        let (collection, verb) = id::split(id);
        let owner = collection.and_then(|name| catalog.collections.get(name));
        let arguments = catalog.full_arguments(operation);
        let names: Vec<String> = arguments
            .iter()
            .map(|argument| text(&argument["name"]).into_owned())
            .collect();
        let has_name = |name: &str| names.iter().any(|held| held == name);
        let mut shared_and_full = false;
        for argument in list(&operation["arguments"]) {
            if let Some(named) = argument.as_str() {
                used.insert(named.to_string());
                let reserved = reserved_argument(named).is_some();
                if !tree_arguments.iter().any(|shared| shared == named) && !reserved {
                    out.push(bad(ARG_UNKNOWN, format!("{at}: argument {named} is neither a shared argument of the tree nor a reserved one (ATIP-0022 7 rule 15)")));
                }
                if named == "fields"
                    && list(&operation["outputs"])
                        .iter()
                        .any(|output| output.is_object() && has(output, "fields"))
                {
                    out.push(bad(ARG_FIELDS, format!("{at}: fields is implied by an output's fields and is not listed (ATIP-0022 7 rule 15)")));
                }
                if tree_arguments.iter().any(|shared| shared == named) && reserved {
                    out.push(bad(
                        ARG_SHARED,
                        format!("{at}: {named} names a shared and a reserved argument"),
                    ));
                }
            } else if argument.is_object() {
                let name = text(&argument["name"]).into_owned();
                if tree_arguments.contains(&name) {
                    // An operation may define a shared argument in full (ATIP-0019 5.1), so long as it does not also name it by a
                    // string (ATIP-0022 7 rule 15) and keeps what ATIP-0027 1.3 fixes: the value type, `repeatable`, the `domain`,
                    // `cli.valueName` and, of an enum, a subset of its values.
                    if list(&operation["arguments"])
                        .iter()
                        .any(|other| other.as_str() == Some(name.as_str()))
                    {
                        shared_and_full = true;
                        out.push(bad(
                            ARG_SHARED,
                            format!(
                                "{at}: argument {name} is named by a string and given in full (ATIP-0022 7 rule 15)"
                            ),
                        ));
                    }
                    if let Some(shared) = list(&tree["arguments"])
                        .iter()
                        .find(|shared| text(&shared["name"]) == name.as_str())
                    {
                        for difference in shared_differences(argument, shared) {
                            out.push(bad(
                                ARG_TYPE,
                                format!("{at}: argument {name} {difference} (ATIP-0027 1.3)"),
                            ));
                        }
                    }
                }
                if !tree_arguments.contains(&name) {
                    let meaning = Meaning::of(argument, collection, id);
                    if let Some(previous) = meanings
                        .iter()
                        .find(|previous| previous.clashes(&meaning, cli))
                    {
                        out.push(bad(
                            ARG_TYPE,
                            format!(
                                "{at}: argument {name} is {} here and {} in {} (ATIP-0027 1.3)",
                                meaning.kind, previous.kind, previous.operation
                            ),
                        ));
                    }
                    meanings.push(meaning);
                }
            }
        }
        let distinct_names: BTreeSet<&String> = names.iter().collect();
        if !shared_and_full && distinct_names.len() != names.len() {
            out.push(bad(
                ARG_TWICE,
                format!("{at}: an argument name is given twice (ATIP-0019 8 rule 9)"),
            ));
        }
        for argument in &arguments {
            argument_problems(
                catalog,
                argument,
                &format!("{at} argument {}", text(&argument["name"])),
                &mut out,
                Some(operation),
            );
        }
        let positions: Vec<f64> = arguments
            .iter()
            .filter_map(|argument| argument["cli"]["position"].as_f64())
            .collect();
        let mut sorted = positions.clone();
        sorted.sort_by(f64::total_cmp);
        if !positions.is_empty()
            && sorted
                .iter()
                .enumerate()
                .any(|(index, position)| *position != index as f64)
        {
            out.push(bad(
                CLI_POSITION,
                format!("{at}: operand positions are not 0, 1, 2, … (CLI binding)"),
            ));
        }
        let shorts: Vec<&str> = arguments
            .iter()
            .filter_map(|argument| argument["cli"]["short"].as_str())
            .collect();
        let distinct_shorts: BTreeSet<&&str> = shorts.iter().collect();
        if distinct_shorts.len() != shorts.len() {
            out.push(bad(
                CLI_SHORT,
                format!("{at}: a short letter is used twice"),
            ));
        }

        // Collections, verbs, identifiers.
        if let Some(owner) = owner {
            let item = catalog.is_item_operation(operation);
            let required = |name: &str| {
                arguments
                    .iter()
                    .any(|argument| argument["name"] == name && argument["required"] == true)
            };
            if item && !required("id") {
                out.push(bad(
                    VERB_ID,
                    format!("{at}: an operation on an item takes id, required"),
                ));
            }
            if owner["parent"].is_string() && !required("parent") {
                out.push(bad(
                    PARENT_ARGUMENT,
                    format!(
                        "{at}: an operation of a collection with a parent takes parent, required"
                    ),
                ));
            }
            if owner["singleton"] == true && has_name("id") {
                out.push(bad(
                    SINGLETON_VERB,
                    format!("{at}: a singleton's operations take no id"),
                ));
            }
            if verb == "delete" {
                for name in &names {
                    if !matches!(
                        name.as_str(),
                        "id" | "parent" | "commit" | "planDigest" | "idempotencyKey"
                    ) {
                        out.push(bad(DELETE_ARGUMENTS, format!("{at}: delete takes only id, parent, commit, planDigest and idempotencyKey, not {name}")));
                    }
                }
            }
            let query = owner["query"].is_object();
            let relations = !list(&owner["query"]["relations"]).is_empty();
            if verb == "list" && !has_name("cursor") {
                out.push(bad(
                    LIST_PAGING,
                    format!("{at}: a list takes a cursor, with its limit (ATIP-0028 1.1)"),
                ));
            }
            if verb == "list" && query && !(has_name("where") && has_name("sort")) {
                out.push(bad(
                    QUERY_ARGUMENTS,
                    format!("{at}: a list of a collection with query takes where and sort"),
                ));
            }
            if matches!(verb, "list" | "get") && query && relations && !has_name("include") {
                out.push(bad(
                    QUERY_ARGUMENTS,
                    format!("{at}: {verb} of a collection with relations takes include"),
                ));
            }
            if !query && (has_name("where") || has_name("sort") || has_name("include")) {
                out.push(bad(
                    QUERY_ARGUMENTS,
                    format!(
                        "{at}: where, sort and include need a query registry on the collection"
                    ),
                ));
            }
            if query && has_name("include") && !relations {
                out.push(bad(
                    QUERY_ARGUMENTS,
                    format!("{at}: include needs query.relations"),
                ));
            }
            if let (Some(item_ref), Some(answer)) = (owner["item"].as_str(), answer) {
                let empty = Map::new();
                let schemas = answer["schemas"].as_object().unwrap_or(&empty);
                let refs: Vec<String> = list(&operation["outputs"])
                    .iter()
                    .filter(|output| output.is_object() && output["batch"] != true)
                    .map(|output| name_of_ref(&text(&output["schemaRef"])).to_string())
                    .collect();
                if verb == "list" {
                    let root = refs
                        .first()
                        .and_then(|name| cut_node(schemas, schemas.get(name)));
                    let items = root.and_then(|root| root["properties"].get("items"));
                    let fits = root.is_some_and(|root| {
                        list(&root["required"]).iter().any(|name| name == "items")
                    }) && items.is_some_and(|items| {
                        items["type"] == "array"
                            && items["items"].is_object()
                            && items["items"]["$ref"] == item_ref
                    });
                    if !fits {
                        out.push(bad(LIST_OUTPUT, format!("{at}: a list output is an object requiring items, an array of {item_ref}")));
                    }
                }
                if verb == "get"
                    && !refs
                        .iter()
                        .any(|name| format!("#/schemas/{name}") == item_ref)
                {
                    out.push(bad(
                        ITEM_SCHEMA,
                        format!("{at}: get answers the item {item_ref}"),
                    ));
                }
            }
        }
        if (verb == "dryRun" || has_name("dryRun"))
            && (operation["effect"] != "write" || verb == "delete")
        {
            out.push(bad(DRY_RUN, format!("{at}: dryRun is declared only on a write operation that has a body, never on delete")));
        }

        // Effect, idempotency, async.
        let effect = &operation["effect"];
        if effect == "read" && has(operation, "idempotency") {
            out.push(bad(
                IDEMPOTENCY,
                format!("{at}: a read operation has no idempotency (ATIP-0008 4 rule 6)"),
            ));
        }
        if effect != "read" && !has(operation, "idempotency") {
            out.push(bad(
                IDEMPOTENCY,
                format!(
                    "{at}: a {} operation declares idempotency (ATIP-0008 4 rule 6)",
                    text(effect)
                ),
            ));
        }
        if verb == "delete" && operation["idempotency"] == "appends" {
            out.push(bad(IDEMPOTENCY, format!("{at}: a delete is never appends")));
        }
        if has_name("idempotencyKey")
            && operation["idempotency"] != "replay-safe"
            && !list(&operation["errors"]).iter().any(|code| {
                let code = text(code);
                core_code(&code).is_none() && condition_of(&code) == Some(Condition::Required)
            })
        {
            out.push(bad(
                IDEMPOTENCY_RECONCILE,
                format!("{at}: an operation with idempotencyKey that is not replay-safe lists a code of its own whose condition is REQUIRED for a repeat it cannot reconcile (ATIP-0043 1 step 5)"),
            ));
        }
        if let Some(asynchronous) = operation.get("async") {
            let monitor = if asynchronous.is_object() {
                text(&asynchronous["monitor"]).into_owned()
            } else {
                String::new()
            };
            match catalog.operations.get(&monitor) {
                None => out.push(bad(ASYNC, format!("{at}: async.monitor {monitor} is not an operation of the catalog (ATIP-0008 4 rule 6)"))),
                Some(target) => {
                    if target["effect"] != "read" {
                        out.push(bad(ASYNC, format!("{at}: async.monitor {monitor} is not a read operation")));
                    }
                    let monitor_names: Vec<String> = catalog.full_arguments(target).iter().map(|argument| text(&argument["name"]).into_owned()).collect();
                    if !monitor_names.iter().any(|name| name == "wait") || !monitor_names.iter().any(|name| name == "timeout") {
                        out.push(bad(ASYNC, format!("{at}: async.monitor {monitor} offers no wait and timeout")));
                    }
                    let demanded: Vec<String> = catalog
                        .full_arguments(target)
                        .iter()
                        .filter(|argument| argument["required"] == true && argument["name"] != "id")
                        .map(|argument| text(&argument["name"]).into_owned())
                        .collect();
                    if !demanded.is_empty() {
                        out.push(bad(
                            ASYNC_ARGUMENTS,
                            format!("{at}: async.monitor {monitor} requires {}; a monitor is called with the work's id alone (ATIP-0044 1.1)", demanded.join(", ")),
                        ));
                    }
                }
            }
            if effect == "read" {
                out.push(bad(
                    ASYNC,
                    format!("{at}: a read operation does not start work"),
                ));
            }
        }
        // an MCP server that knows the party may leave the digest out where plans are remembered (ATIP-0041 1.7)
        let unnamed = catalog.binding() == "mcp"
            && operation["planMemory"].is_object()
            && !has_name("planDigest");
        if effect == "destructive" && !(has_name("commit") && (has_name("planDigest") || unnamed)) {
            out.push(bad(
                COMMIT,
                format!("{at}: a destructive operation takes commit and planDigest (ATIP-0041 1)"),
            ));
        }
        if has_name("commit") != has_name("planDigest") && !unnamed {
            out.push(bad(
                COMMIT,
                format!("{at}: commit and planDigest come together"),
            ));
        }
        let memory = &operation["planMemory"];
        if memory.is_object() {
            if effect != "destructive" {
                out.push(bad(
                    COMMIT,
                    format!("{at}: planMemory is declared only by a destructive operation (ATIP-0041 1.6)"),
                ));
            }
            if list(&operation["constraints"]).iter().any(|constraint| {
                constraint["rule"] == "requires"
                    && constraint["if"]["name"] == "commit"
                    && texts(&constraint["require"])
                        .iter()
                        .any(|name| name == "planDigest")
            }) {
                out.push(bad(
                    COMMIT,
                    format!(
                        "{at}: with planMemory commit does not require planDigest (ATIP-0041 1.3)"
                    ),
                ));
            }
            match (catalog.binding() == "cli", has(memory, "directory")) {
                (true, false) => out.push(bad(
                    COMMIT,
                    format!("{at}: planMemory on the CLI names its directory (ATIP-0022 5.1)"),
                )),
                (false, true) => out.push(bad(
                    CLI_MEMBER,
                    format!("{at}: planMemory.directory is a CLI fact (ATIP-0025 2.1)"),
                )),
                _ => {}
            }
        }
        if has_name("cursor") && !has_name("limit") {
            out.push(bad(CURSOR, format!("{at}: cursor without limit")));
        }

        // The CLI-only members.
        let input = &operation["input"];
        if input["batch"] == true {
            if catalog.binding() != "cli" {
                out.push(bad(
                    BATCH,
                    format!(
                        "{at}: a batch is a CLI feature; a catalog served by {} has none",
                        catalog.binding()
                    ),
                ));
            }
            if !has(input, "maxItems") {
                out.push(bad(BATCH, format!("{at}: a batch declares input.maxItems")));
            }
            if effect == "destructive" {
                out.push(bad(
                    BATCH,
                    format!("{at}: a destructive operation takes no batch"),
                ));
            }
        } else if has(input, "maxItems") {
            out.push(bad(
                BATCH,
                format!("{at}: input.maxItems without input.batch"),
            ));
        }
        let outputs: Vec<&Value> = list(&operation["outputs"])
            .iter()
            .filter(|output| output.is_object())
            .collect();
        if catalog.binding() != "cli" && outputs.iter().any(|output| output["kind"] == "artifact") {
            out.push(bad(
                CLI_MEMBER,
                format!("{at}: an artifact output is a CLI text-mode fact (ATIP-0025 4 rule 16)"),
            ));
        }
        if outputs.iter().any(|output| output["batch"] == true) != (input["batch"] == true) {
            out.push(bad(
                BATCH,
                format!("{at}: an output has batch: true exactly when input.batch is true"),
            ));
        }

        // Outputs.
        let refs: Vec<String> = outputs
            .iter()
            .map(|output| text(&output["schemaRef"]).into_owned())
            .collect();
        let distinct_refs: BTreeSet<&String> = refs.iter().collect();
        if distinct_refs.len() != refs.len() {
            out.push(bad(
                OUTPUTS,
                format!("{at}: two outputs share a schemaRef (ATIP-0022 7 rule 2)"),
            ));
        }
        if outputs
            .iter()
            .filter(|output| !has(output, "when") && output["batch"] != true)
            .count()
            > 1
        {
            out.push(bad(
                OUTPUTS_TOLD,
                format!(
                    "{at}: more than one output has neither when nor batch (ATIP-0022 7 rule 7)"
                ),
            ));
        }

        // Errors.
        let errors = texts(&operation["errors"]);
        let implied = implied_codes(operation, &arguments);
        let listed = |code: &str| errors.iter().any(|held| held == code) || implied.contains(&code);
        for code in &errors {
            if implied.contains(&code.as_str()) {
                out.push(bad(
                    ERROR_IMPLIED,
                    format!("{at}: {code} is implied and not listed (ATIP-0023 2 rule 5)"),
                ));
            }
            if !catalog
                .errors
                .iter()
                .any(|entry| entry["code"] == code.as_str())
            {
                out.push(bad(
                    ERROR_UNREGISTERED,
                    format!("{at}: {code} is not in the error registry"),
                ));
            }
        }
        for constraint in list(&operation["constraints"]) {
            let mut members: Vec<String> = texts(&constraint["names"]);
            members.extend(texts(&constraint["require"]));
            members.extend(texts(&constraint["forbid"]));
            if constraint["if"].is_object() {
                members.push(text(&constraint["if"]["name"]).into_owned());
            }
            for member in &members {
                if !has_name(member) {
                    out.push(bad(CONSTRAINT_NAME, format!("{at}: constraint names {member}, which is no argument (ATIP-0023 2 rule 5)")));
                }
            }
            if let Some(code) = constraint.get("code")
                && !listed(&text(code))
            {
                out.push(bad(
                    CONSTRAINT_CODE,
                    format!("{at}: constraint code {} is not in errors", text(code)),
                ));
            }
            if let Some(values) = constraint["if"]["in"].as_array() {
                let target = arguments
                    .iter()
                    .find(|argument| argument["name"] == constraint["if"]["name"]);
                if let Some(target) = target {
                    if value_type_of(target) == "boolean" {
                        out.push(bad(
                            CONSTRAINT_IN,
                            format!("{at}: a constraint's in is never on a boolean argument"),
                        ));
                    } else {
                        let element = value_schema(target);
                        for value in values {
                            if let Some(why) = rejection(&element, value) {
                                out.push(bad(
                                    CONSTRAINT_IN,
                                    format!(
                                        "{at}: in value {value} is not a value of {} ({why})",
                                        text(&target["name"])
                                    ),
                                ));
                            }
                        }
                    }
                }
            }
        }
        let relations = list(&operation["constraints"]);
        if relations
            .iter()
            .enumerate()
            .any(|(index, relation)| relations[..index].iter().any(|seen| same(seen, relation)))
        {
            out.push(bad(
                CONSTRAINT_TWICE,
                format!("{at}: a relation is stated twice (ATIP-0023 2 rule 5)"),
            ));
        }
        for validator in list(&operation["validators"]) {
            for name in texts(&validator["arguments"]) {
                if !has_name(&name) {
                    out.push(bad(
                        VALIDATOR,
                        format!(
                            "{at}: validator names {name}, which is no argument (ATIP-0023 2 rule 12)"
                        ),
                    ));
                }
            }
            let code = text(&validator["code"]);
            if !listed(&code) {
                out.push(bad(
                    VALIDATOR,
                    format!("{at}: validator code {code} is not in errors (ATIP-0023 2 rule 12)"),
                ));
            }
            if catalog
                .errors
                .iter()
                .any(|entry| entry["code"] == validator["code"] && entry["refused"] != true)
            {
                out.push(bad(
                    VALIDATOR,
                    format!("{at}: validator code {code} is not a refusal (ATIP-0023 2 rule 12)"),
                ));
            }
        }

        // Examples.
        let scope = if owner.is_some() {
            collection_action_verbs(catalog, collection)
        } else {
            Vec::new()
        };
        for (index, example) in list(&operation["examples"]).iter().enumerate() {
            if !example.is_object() {
                continue;
            }
            if let Some(item) = example["id"].as_str().filter(|item| scope.contains(item)) {
                out.push(bad(R2, format!("{at}: example {index} has id {item}, the verb of an action on the collection (R2)")));
                continue;
            }
            if let Some(first) = input_problems(catalog, operation, example, &[]).first() {
                let (rule, rest) = first.split_once(": ").unwrap_or(("", first));
                out.push(bad(
                    if rule == PARENT_VERB { R2 } else { EXAMPLE },
                    format!("{at}: example {index}: {rest} (ATIP-0022 7 rule 11)"),
                ));
            }
        }
        for argument in &arguments {
            let name = &argument["name"];
            if let Some(default) = argument.get("default")
                && (name == "id" || name == "parent")
                && scope.contains(&text(default).as_ref())
            {
                out.push(bad(R2, format!("{at}: the default {} of {} is the verb of an action on the collection (R2)", text(default), text(name))));
            }
        }

        // The schemas answer.
        let Some(answer) = answer else {
            out.push(bad(NO_SCHEMAS, format!("{at}: no schemas answer")));
            continue;
        };
        schemas_problems(catalog, id, operation, answer, &mut out);
        let empty = Map::new();
        let schemas = answer["schemas"].as_object().unwrap_or(&empty);
        for output in &outputs {
            if output["fields"].is_object() {
                fields_problems(
                    catalog,
                    operation,
                    output,
                    schemas,
                    &format!("{at} fields"),
                    &mut out,
                );
            }
        }
    }
    for name in &tree_arguments {
        if !used.contains(name) {
            out.push(bad(
                ARG_UNUSED,
                format!("tree argument {name} is named by no operation (ATIP-0022 7 rule 15)"),
            ));
        }
    }
    registry_problems(catalog, &mut out);
    out
}

fn schemas_problems(
    catalog: &Catalog,
    id: &str,
    operation: &Value,
    answer: &Value,
    out: &mut Vec<String>,
) {
    let at = format!("{id} schemas");
    let empty = Map::new();
    let schemas = answer["schemas"].as_object().unwrap_or(&empty);
    if answer["operation"] != id {
        out.push(bad(
            INPUT_DIFFERS,
            format!("{at}: the answer names {}", text(&answer["operation"])),
        ));
    }
    let derived = catalog.operation_schemas(operation);
    match schemas.get("Input") {
        None => out.push(bad(
            INPUT_MISSING,
            format!("{at}: no Input (ATIP-0019 8 rule 3)"),
        )),
        Some(input)
            if !derived
                .get("Input")
                .is_some_and(|derived| same(input, derived)) =>
        {
            out.push(bad(INPUT_DIFFERS, format!("{at}: Input differs from the schema derived from the arguments (ATIP-0019 8 rule 3)")));
        }
        Some(_) => {}
    }
    for (name, schema) in &derived {
        if name == "Input" {
            continue;
        }
        if !schemas.get(name).is_some_and(|held| same(held, schema)) {
            out.push(bad(LAYERS, format!("{at}: {name} differs from the layered schema the query registry derives (ATIP-0031 6 and ATIP-0032 3)")));
        }
    }
    let roots = output_refs(operation);
    for root in &roots {
        if !schemas.contains_key(root) {
            out.push(bad(
                SCHEMA_REF,
                format!(
                    "{at}: a ref names {root}, which the answer does not hold (ATIP-0022 7 rule 2)"
                ),
            ));
        }
    }
    let mut all_roots = roots.clone();
    all_roots.extend(schema_refs(schemas.get("Input").unwrap_or(&Value::Null)));
    let reached = reach(schemas, &all_roots);
    for name in schemas.keys() {
        if name != "Input" && !reached.contains(name) {
            out.push(bad(
                SCHEMA_UNREACHED,
                format!("{at}: {name} is reached by no ref (ATIP-0022 7 rule 2)"),
            ));
        }
    }
    if roots.iter().any(|root| root == "Input") {
        out.push(bad(
            SCHEMA_REF,
            format!("{at}: no ref takes the name Input"),
        ));
    }
    let mut subset_broken: BTreeSet<&str> = BTreeSet::new();
    for (name, schema) in schemas {
        if name == "Input" {
            continue;
        }
        walk_schemas(schema, &mut |node| {
            for key in FORBIDDEN_KEYWORDS {
                if node.contains_key(key) {
                    out.push(bad(SCHEMA_SUBSET, format!("{at}: {name} uses {key}, outside the zod-readable subset (ATIP-0022 7 rule 17)")));
                    subset_broken.insert(name);
                }
            }
        });
    }
    for name in schemas.keys() {
        if name == "Input" || subset_broken.contains(name.as_str()) {
            continue;
        }
        if let Err(error) = user_validator(schemas, name) {
            out.push(bad(
                SCHEMA_COMPILE,
                format!("{at}: {name} does not compile: {error} (ATIP-0022 7 rule 2)"),
            ));
        }
    }
    let validators = list(&operation["validators"]);
    let rejects = list(&answer["rejects"]);
    if validators.len() != rejects.len() {
        out.push(bad(
            REJECTS,
            format!(
                "{at}: rejects holds {} lists for {} validators (ATIP-0023 2 rule 12)",
                rejects.len(),
                validators.len()
            ),
        ));
    }
    let examples = list(&operation["examples"]);
    for (index, documents) in rejects.iter().enumerate() {
        for document in list(documents)
            .iter()
            .filter(|document| document.is_object())
        {
            if let Some(first) = input_problems(catalog, operation, document, &[]).first() {
                out.push(bad(REJECTS, format!("{at}: rejects {index} holds a document that is not complete: {first} (ATIP-0023 2 rule 12)")));
            }
            if examples.iter().any(|example| same(example, document)) {
                out.push(bad(
                    REJECTS,
                    format!("{at}: a rejects document is also an example (ATIP-0023 2 rule 12)"),
                ));
            }
        }
    }
}

/// ATIP-0002 7 rule 13 and the presence of the core codes: the error and warning registries.
fn registry_problems(catalog: &Catalog, out: &mut Vec<String>) {
    let mut seen: BTreeSet<String> = BTreeSet::new();
    for entry in &catalog.errors {
        let code = text(&entry["code"]).into_owned();
        if seen.contains(&code) {
            out.push(bad(
                REGISTRY_TWICE,
                format!("registry: {code} appears twice (ATIP-0002 7 rule 13)"),
            ));
        }
        seen.insert(code.clone());
        if RETIRED_CODES.contains(&code.as_str()) {
            out.push(bad(
                REGISTRY_RETIRED,
                format!(
                    "registry: {code} is a code name of atip/1 and no atip/2 code (ATIP-0002 4)"
                ),
            ));
        }
        if let Some(core) = core_code(&code) {
            if entry["refused"] != core.refused || entry["retryable"] != core.retryable {
                out.push(bad(
                    REGISTRY_CORE,
                    format!(
                        "registry: {code} is registered refused {}, retryable {}; the core code is refused {}, retryable {} (ATIP-0002 7 rule 13)",
                        text(&entry["refused"]),
                        text(&entry["retryable"]),
                        core.refused,
                        core.retryable
                    ),
                ));
            }
            if entry["verdict"] == true && core.code != "UNVERIFIABLE" {
                out.push(bad(
                    REGISTRY_VERDICT,
                    format!("registry: {code} is no verdict"),
                ));
            }
        } else {
            match Condition::of_code(&code) {
                None => out.push(bad(REGISTRY_GRAMMAR, format!("registry: code {code} is neither a core code nor <SUBJECT>_<CONDITION> (ATIP-0002 7 rule 13)"))),
                Some((_, condition)) => {
                    if code.len() > 63 {
                        out.push(bad(REGISTRY_GRAMMAR, format!("registry: {code} is over 63 characters")));
                    }
                    let refused = condition.refused();
                    if entry["refused"] != refused {
                        out.push(bad(
                            REGISTRY_REFUSED,
                            format!(
                                "registry: {code} is registered refused {}, but its condition {} fixes {refused} (ATIP-0002 7 rule 13)",
                                text(&entry["refused"]),
                                condition.suffix()
                            ),
                        ));
                    }
                    let fixed = condition.retryable();
                    if refused && entry["retryable"] != fixed {
                        out.push(bad(
                            REGISTRY_RETRYABLE,
                            format!(
                                "registry: {code} is registered retryable {}, but its condition {} fixes {fixed} (ATIP-0002 7 rule 13)",
                                text(&entry["retryable"]),
                                condition.suffix()
                            ),
                        ));
                    }
                    if entry["verdict"] == true && condition != Condition::Failed {
                        out.push(bad(REGISTRY_VERDICT, format!("registry: {code} has verdict true and is not a FAILED code (ATIP-0002 5.1)")));
                    }
                }
            }
        }
        let reasons: Vec<String> = list(&entry["reasons"])
            .iter()
            .map(|reason| {
                if reason.is_object() {
                    text(&reason["reason"]).into_owned()
                } else {
                    String::new()
                }
            })
            .collect();
        let distinct: BTreeSet<&String> = reasons.iter().collect();
        if distinct.len() != reasons.len() {
            out.push(bad(
                REGISTRY_REASON,
                format!("registry: a reason appears twice under {code} (ATIP-0002 7 rule 13)"),
            ));
        }
    }
    for code in required_codes(catalog) {
        if !seen.contains(code) {
            out.push(bad(
                REGISTRY_MISSING,
                format!("registry: the core code {code} is not registered"),
            ));
        }
    }
    let warnings: Vec<String> = catalog
        .warnings
        .iter()
        .map(|warning| text(&warning["code"]).into_owned())
        .collect();
    let distinct: BTreeSet<&String> = warnings.iter().collect();
    if distinct.len() != warnings.len() {
        out.push(bad(
            WARNING_TWICE,
            "warnings: a code appears twice (ATIP-0002 7 rule 13)",
        ));
    }
    if catalog.warnings.iter().any(|warning| {
        catalog
            .errors
            .iter()
            .any(|entry| entry["code"] == warning["code"] && entry["meaning"] != warning["meaning"])
    }) {
        out.push(bad(
            REGISTRY_MEANING,
            "registry: a code of both registries has one meaning (ATIP-0022 1.4)",
        ));
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::{CLI_VALUE_NAME, argument_problems, comma_pattern};
    use crate::catalog::Catalog;
    use crate::check::rule_of;

    #[test]
    fn a_comma_list_pattern_admits_a_comma_by_the_text_check_ts_reads() {
        assert!(comma_pattern("^[^:]+$"));
        assert!(comma_pattern("^.*$"));
        assert!(!comma_pattern("^[a-z0-9-]+$"));
        assert!(!comma_pattern("^[a-z][^,]*$"));
    }

    #[test]
    fn a_switch_declares_no_value_name() {
        let flagged = |argument: serde_json::Value| {
            let mut out = Vec::new();
            argument_problems(&Catalog::default(), &argument, "at", &mut out, None);
            out.iter().any(|line| rule_of(line) == CLI_VALUE_NAME)
        };
        assert!(flagged(
            json!({"name": "deep", "valueType": "boolean", "cli": {"valueName": "X"}})
        ));
        assert!(flagged(
            json!({"name": "verbose", "valueType": "integer", "cli": {"count": true, "valueName": "N"}})
        ));
        assert!(!flagged(
            json!({"name": "limit", "valueType": "integer", "cli": {"valueName": "N"}})
        ));
        assert!(!flagged(json!({"name": "deep", "valueType": "boolean"})));
    }
}
