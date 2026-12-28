//! The rule that a member holding its default value is absent (ATIP-0022 7 rule 15).

use serde_json::Value;

use crate::catalog::{Catalog, value_type_of};
use crate::check::bad;
use crate::check::json::{list, text};

const DEFAULT: &str = "cat.default-member";

/// ATIP-0022 7 rule 15: a member that holds its default value is absent from every document.
pub(crate) fn default_problems(catalog: &Catalog, out: &mut Vec<String>) {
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
