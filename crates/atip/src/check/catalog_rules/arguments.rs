//! The rules of an argument and its domain (ATIP-0020).

use serde_json::{Map, Value, json};

use super::CLI_MEMBER;
use crate::catalog::{
    Catalog, SAFE_INTEGER, is_repeatable, reserved_argument, value_schema, value_type_of,
};
use crate::check::bad;
use crate::check::json::{list, same, text};
use crate::check::validator::rejection;
use crate::domain::pattern_problem;

const ARG_ID: &str = "cat.argument-ends-in-id";
const ARG_FORBIDDEN: &str = "cat.argument-name-reserved-for-cli";
const ARG_RESERVED: &str = "cat.reserved-shape";
const ARG_BOOLEAN: &str = "cat.boolean-argument";
const ARG_REQUIRED_DEFAULT: &str = "cat.required-with-default";
const ARG_ENUM_DEFAULT: &str = "cat.enum-default";
const ARG_DEFAULT_DOMAIN: &str = "cat.default-outside-domain";

const CLI_VARIADIC: &str = "cat.cli-variadic";
const CLI_COUNT: &str = "cat.cli-count";
const CLI_VALUE_NAME: &str = "cat.cli-value-name";
const CLI_COMMA_LIST: &str = "cat.cli-comma-list";

const PATH_ARGUMENT: &str = "cat.path-argument-without-file-system";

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

const LIST_BOUNDS: [&str; 2] = ["minItems", "maxItems"];

const DOMAIN_ANNOTATIONS: [&str; 4] = ["title", "description", "$comment", "format"];
const FORBIDDEN_NAMES: [&str; 4] = ["json", "input", "help", "version"];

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
                .chain(&LIST_BOUNDS)
                .copied()
                .collect(),
        ),
        _ => None,
    }
}

/// ATIP-0020, ATIP-0019 2: a domain keeps to its value type's profile; patterns have the I-Regexp form; integer bounds are safe. A `json`
/// domain's `properties`, `items` and `additionalProperties` are judged one level down, as check.ts does.
pub(crate) fn domain_problems(
    value_type: &str,
    domain: &Map<String, Value>,
    at: &str,
    out: &mut Vec<String>,
) {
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
pub(crate) fn value_name(argument: &Value) -> Value {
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
pub(crate) fn shared_differences(own: &Value, shared: &Value) -> Vec<String> {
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

pub(crate) fn argument_problems(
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
            .and_then(|operation| crate::check::input::query_of(catalog, operation))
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
