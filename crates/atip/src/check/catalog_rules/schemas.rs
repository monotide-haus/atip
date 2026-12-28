//! The rules of the `schemas` answers (ATIP-0022 6.1).

use std::collections::BTreeSet;

use serde_json::{Map, Value};

use super::FORBIDDEN_KEYWORDS;
use crate::catalog::{Catalog, output_refs, reach, schema_refs, walk_schemas};
use crate::check::bad;
use crate::check::input::input_problems;
use crate::check::json::{list, same, text};
use crate::check::validator::user_validator;

const LAYERS: &str = "cat.query-layers";

const INPUT_MISSING: &str = "cat.input-missing";
const INPUT_DIFFERS: &str = "cat.input-differs";
const SCHEMA_REF: &str = "cat.schema-ref";
const SCHEMA_UNREACHED: &str = "cat.schema-unreached";
const SCHEMA_SUBSET: &str = "cat.schema-dialect-subset";
const SCHEMA_COMPILE: &str = "cat.schema-does-not-compile";
const REJECTS: &str = "cat.rejects";

pub(crate) fn schemas_problems(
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
