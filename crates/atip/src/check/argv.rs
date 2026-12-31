//! The CLI binding seen from the checker: the argv a step renders to (ATIP-0034 Table T9) and the input document an argv gives
//! (ATIP-0033 2, ATIP-0034 3).

use serde_json::{Map, Value};

use super::json::{list, same, text};
use crate::argv::argv_refusal;
use crate::catalog::{Catalog, is_repeatable, value_type_of};
use crate::error::Error;
use crate::help::Resolved;
use crate::id;
use crate::step::CONTROL_ARGUMENTS;

/// `forAgent` as `for-agent`.
fn kebab(name: &str) -> String {
    let mut out = String::with_capacity(name.len() + 2);
    for c in name.chars() {
        if c.is_ascii_uppercase() {
            out.push('-');
            out.push(c.to_ascii_lowercase());
        } else {
            out.push(c);
        }
    }
    out
}

/// `String(value)` of a flag value: an array joined by commas.
fn flag_text(value: &Value) -> String {
    match value {
        Value::Array(items) => items
            .iter()
            .map(|item| text(item).into_owned())
            .collect::<Vec<_>>()
            .join(","),
        other => text(other).into_owned(),
    }
}

/// T9 (ATIP-0034 4): the argv of a step in its two forms: `id` and `parent` as operand and flag, or left in
/// `--input`.
pub fn render_cli_forms(catalog: &Catalog, step: &Value) -> [Vec<String>; 2] {
    let empty = Map::new();
    let arguments = step["arguments"].as_object().unwrap_or(&empty);
    let id = text(&step["operation"]);
    let item = catalog
        .operations
        .get(id.as_ref())
        .is_some_and(|operation| catalog.is_item_operation(operation));
    let mut controls: Vec<String> = Vec::new();
    for name in CONTROL_ARGUMENTS {
        match arguments.get(name) {
            None | Some(Value::Bool(false)) => {}
            Some(Value::Bool(true)) => controls.push(format!("--{}", kebab(name))),
            Some(value) => controls.push(format!("--{}={}", kebab(name), flag_text(value))),
        }
    }
    let form = |inline: bool| -> Vec<String> {
        let mut argv: Vec<String> = id.split('.').map(str::to_string).collect();
        let mut emitted: Vec<&str> = Vec::new();
        if inline {
            if let (true, Some(value)) = (item, arguments.get("id")) {
                argv.push(text(value).into_owned());
                emitted.push("id");
            }
            if let Some(value) = arguments.get("parent") {
                argv.push(format!("--parent={}", text(value)));
                emitted.push("parent");
            }
        }
        argv.extend(controls.iter().cloned());
        let rest: Map<String, Value> = arguments
            .iter()
            .filter(|(name, _)| {
                !CONTROL_ARGUMENTS.contains(&name.as_str()) && !emitted.contains(&name.as_str())
            })
            .map(|(name, value)| (name.clone(), value.clone()))
            .collect();
        if !rest.is_empty() {
            argv.push(format!("--input={}", Value::Object(rest)));
        }
        argv.push("--json".to_string());
        argv
    };
    [form(true), form(false)]
}

/// What an argv gives: the operation it names (when it names one), the words the caller wrote (`attempted`, `""` for none),
/// the input document or the batch, and what does not parse.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct ParsedArgv {
    pub operation: Option<String>,
    pub attempted: String,
    pub arguments: Map<String, Value>,
    pub batch: Option<Vec<Value>>,
    /// One line each: an inline `--input` or a `json` word that is no JSON, an argument given twice with different values,
    /// a malformed argv.
    pub problems: Vec<String>,
    /// The refusal of ATIP-0033 2.4 a tool answers this argv with, when it is malformed.
    pub malformed: Option<Error>,
    /// Whether `arguments` is not the whole of what the tool received: a malformed argv, a `--input` that names a file or
    /// stdin, or text that is no JSON.
    pub unread: bool,
}

/// `Number(text)` as JavaScript reads it, as a JSON number; `None` for `NaN`.
fn js_number(raw: &str) -> Option<Value> {
    let trimmed = raw.trim();
    let number: f64 = if trimmed.is_empty() {
        0.0
    } else {
        trimmed.parse().ok()?
    };
    if !number.is_finite() {
        return None;
    }
    if number.fract() == 0.0 && number.abs() < 9_007_199_254_740_992.0 {
        #[expect(
            clippy::cast_possible_truncation,
            reason = "an integral value within ±2^53 converts exactly"
        )]
        return Some(Value::from(number as i64));
    }
    serde_json::Number::from_f64(number).map(Value::Number)
}

/// Resolves the leading command words of `argv` to `(operation_id, attempted_name, next_index)`.
fn resolve_command(catalog: &Catalog, argv: &[String]) -> (String, String, usize) {
    // `--json` is the one tool-wide option a recording may hold before the command words
    let start = argv.iter().take_while(|word| *word == "--json").count();
    let word = |at: usize| argv.get(at).filter(|word| !word.starts_with('-'));
    let mut index = start;
    let mut id = String::new();
    let mut attempted = String::new();
    if let Some(first) = word(start) {
        index += 1;
        if catalog.collections.contains_key(first) {
            if let Some(second) = word(index) {
                index += 1;
                attempted = format!("{first}.{second}");
                id.clone_from(&attempted);
            } else {
                attempted.clone_from(first);
            }
        } else {
            attempted.clone_from(first);
            id.clone_from(first);
        }
    }
    (id, attempted, index)
}

/// Parses one argument value (or switch/count) into `document`, recording any JSON syntax problems.
fn put_argument(
    document: &mut Map<String, Value>,
    argument: &Value,
    raw: Option<&str>,
    problems: &mut Vec<String>,
) {
    let name = text(&argument["name"]).into_owned();
    let value_type = value_type_of(argument);
    let parse_one = |raw: &str, problems: &mut Vec<String>| -> Value {
        match value_type {
            "integer" | "number" => js_number(raw).unwrap_or_else(|| Value::from(raw)),
            "json" => serde_json::from_str(raw).unwrap_or_else(|error| {
                problems.push(format!("--{} is not JSON: {error}", kebab(&name)));
                Value::from(raw)
            }),
            _ => Value::from(raw),
        }
    };
    if value_type == "boolean" {
        document.insert(name, Value::Bool(true));
    } else if argument["cli"]["count"] == true {
        let count = document.get(&name).and_then(Value::as_u64).unwrap_or(0);
        document.insert(name, Value::from(count + 1));
    } else if let Some(raw) = raw {
        let values: Vec<Value> = if argument["cli"]["commaList"] == true || name == "fields" {
            raw.split(',')
                .map(|part| parse_one(part, problems))
                .collect()
        } else {
            vec![parse_one(raw, problems)]
        };
        if is_repeatable(argument) {
            let mut held: Vec<Value> = document
                .get(&name)
                .map_or_else(Default::default, |value| list(value).to_vec());
            held.extend(values);
            document.insert(name, Value::Array(held));
        } else if let Some(first) = values.into_iter().next() {
            document.insert(name, first);
        }
    }
}

/// Merges inline `--input` (batch or object) with the parsed flag/operand `document`.
fn merge_input_document(
    result: &mut ParsedArgv,
    document: Map<String, Value>,
    input: Option<Value>,
    problems: &mut Vec<String>,
) {
    match input {
        Some(Value::Array(batch)) => {
            // The documents of a batch are the input; the argv's own arguments are no document of it.
            result.batch = Some(batch);
        }
        Some(Value::Object(given)) => {
            let mut merged = document.clone();
            for (name, value) in given {
                if document.get(&name).is_some_and(|held| !same(held, &value)) {
                    problems.push(format!(
                        "INPUT_CONFLICT: {name} is given twice with different values"
                    ));
                }
                merged.insert(name, value);
            }
            result.arguments = merged;
        }
        _ => result.arguments = document,
    }
}

/// The input document a CLI argv gives (ATIP-0033 2): the words of the id, flags by their kebab-case names, `-x`
/// shorts, operands by `cli.position`, comma lists, repeated flags, inline `--input` (merged; a conflict is
/// `INPUT_CONFLICT`). A malformed argv (ATIP-0033 2.4, [`argv_refusal`]) is read no further than its operation: its
/// refusal is [`ParsedArgv::malformed`], and its arguments hold only the undeclared option the refusal points at.
pub fn parse_argv(catalog: &Catalog, argv: &[String]) -> ParsedArgv {
    let (id, attempted, mut index) = resolve_command(catalog, argv);
    let mut result = ParsedArgv {
        attempted,
        ..ParsedArgv::default()
    };
    // a request that names no operation is answered for that, whatever else argv holds (ATIP-0033 2.5)
    let Some(operation) = catalog.operations.get(&id) else {
        return result;
    };
    result.operation = Some(id);
    // `--help` and `--version` are answered before argv is read further (ATIP-0035 1.2): no argument decides that answer
    if argv
        .iter()
        .take_while(|word| *word != "--")
        .any(|word| matches!(word.as_str(), "--help" | "-h" | "--version" | "-V"))
    {
        result.unread = true;
        return result;
    }
    if let Some((Resolved::Operation(_), refusal)) = argv_refusal(catalog, argv) {
        if refusal.reason_name() == Some("UNKNOWN_ARGUMENT")
            && let Some(name) = refusal
                .field_pointer()
                .and_then(|field| field.strip_prefix('/'))
        {
            result.arguments.insert(name.to_string(), Value::Bool(true));
        }
        result
            .problems
            .push(format!("malformed argv: {}", refusal.message()));
        result.malformed = Some(refusal);
        result.unread = true;
        return result;
    }
    let arguments = catalog.full_arguments(operation);
    let by_name = |name: &str| arguments.iter().find(|argument| argument["name"] == name);
    let by_short = |short: char| {
        arguments.iter().find(|argument| {
            argument["cli"]["short"]
                .as_str()
                .is_some_and(|held| held.chars().eq([short]))
        })
    };
    let mut operands: Vec<&Value> = arguments
        .iter()
        .filter(|argument| argument["cli"]["position"].is_number())
        .collect();
    operands.sort_by(|a, b| {
        a["cli"]["position"]
            .as_f64()
            .unwrap_or_default()
            .total_cmp(&b["cli"]["position"].as_f64().unwrap_or_default())
    });
    let mut document = Map::new();
    let mut input: Option<Value> = None;
    let mut unread_source = false;
    let mut operand_words: Vec<String> = Vec::new();
    let mut problems: Vec<String> = Vec::new();
    while let Some(current) = argv.get(index) {
        index += 1;
        if current == "--" {
            operand_words.extend(argv[index..].iter().cloned());
            break;
        }
        if current == "-" || !current.starts_with('-') {
            operand_words.push(current.clone());
            continue;
        }
        let (flag, joined) = match current.split_once('=') {
            Some((flag, value)) => (flag, Some(value)),
            None => (current.as_str(), None),
        };
        let mut value = || {
            joined.or_else(|| {
                index += 1;
                argv.get(index - 1).map(String::as_str)
            })
        };
        if flag == "--input" {
            match value() {
                Some(source) if source.is_empty() || source.starts_with(['{', '[']) => {
                    match serde_json::from_str::<Value>(source) {
                        Ok(parsed) => input = Some(parsed),
                        Err(error) => problems.push(format!("--input is not JSON: {error}")),
                    }
                }
                // a file or stdin, which the checker does not have
                _ => unread_source = true,
            }
            continue;
        }
        let argument = match flag.strip_prefix("--") {
            Some(long) => id::argument_of_flag(long).and_then(|name| by_name(&name)),
            None => flag.chars().nth(1).and_then(by_short),
        };
        // `--json`, `--help` and `--version` are no arguments
        let Some(argument) = argument else {
            continue;
        };
        let switch = value_type_of(argument) == "boolean" || argument["cli"]["count"] == true;
        let raw = if switch { None } else { value() };
        put_argument(&mut document, argument, raw, &mut problems);
    }
    let mut rest = operand_words.into_iter();
    for argument in operands {
        if argument["cli"]["variadic"] == true {
            for word in rest.by_ref() {
                put_argument(&mut document, argument, Some(&word), &mut problems);
            }
        } else if let Some(word) = rest.next() {
            put_argument(&mut document, argument, Some(&word), &mut problems);
        } else {
            break;
        }
    }
    result.unread = unread_source || !problems.is_empty();
    merge_input_document(&mut result, document, input, &mut problems);
    result.problems = problems;
    result
}

#[cfg(test)]
mod tests {
    use super::{js_number, kebab};
    use serde_json::json;

    #[test]
    fn a_number_reads_as_javascript_reads_it() {
        assert_eq!(js_number("7"), Some(json!(7)));
        assert_eq!(js_number(" 2.5 "), Some(json!(2.5)));
        assert_eq!(js_number(""), Some(json!(0)));
        assert_eq!(js_number("seven"), None);
        assert_eq!(kebab("planDigest"), "plan-digest");
    }
}
