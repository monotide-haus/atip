//! `docs/atip.cli.json`, the checked-in self-description of `atip`, so a change to its surface shows in review: every
//! `schema` answer of the tree, the collections, the operations and their `schemas`, and the registries, byte for byte the
//! committed file and equal to what the built binary answers. `docs/atip-vocabulary.tsv` names every value name of its
//! arguments, and every row is used. `ATIP_CHECK_BLESS_CLI_SPEC=1 cargo test -p atip-check --test cli_spec` rewrites the
//! spec.

#[expect(dead_code, reason = "this test uses a part of the shared helpers")]
mod support;

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use serde_json::{Map, Value, json};

use support::{atip_in, scratch};

fn docs(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../docs")
        .join(name)
}

/// The arguments of every `schema` answer the spec holds, in order.
fn asked() -> Vec<Map<String, Value>> {
    let catalog = atip_check::spec::described().catalog();
    let mut out = vec![json!({})];
    for id in catalog.operation_ids() {
        out.push(json!({"operation": id}));
        out.push(json!({"operation": id, "schemas": true}));
    }
    for name in catalog.collection_names() {
        out.push(json!({"collection": name}));
    }
    out.push(json!({"errors": true}));
    out.push(json!({"warnings": true}));
    out.into_iter()
        .map(|value| value.as_object().cloned().expect("an object"))
        .collect()
}

fn render() -> String {
    let answers: Vec<Value> = asked()
        .into_iter()
        .map(|arguments| {
            let data = atip_check::spec::answer(&arguments).expect("schema answers");
            json!({"arguments": arguments, "data": data})
        })
        .collect();
    let spec = json!({
        "$schema": "./atip.cli.schema.json",
        "_generated": "Every `atip schema` answer, generated from the clap tree of crates/atip-check/src/cli.rs and the table of crates/atip-check/src/spec.rs: do not edit. Regenerate with `ATIP_CHECK_BLESS_CLI_SPEC=1 cargo test -p atip-check --test cli_spec`.",
        "answers": answers,
        "schemaVersion": 1,
    });
    format!("{}\n", serde_json::to_string_pretty(&spec).expect("json"))
}

#[test]
fn the_checked_in_spec_is_generated() {
    let text = render();
    if std::env::var_os("ATIP_CHECK_BLESS_CLI_SPEC").is_some() {
        std::fs::write(docs("atip.cli.json"), &text).expect("write the spec");
    }
    let committed = std::fs::read_to_string(docs("atip.cli.json")).expect("docs/atip.cli.json");
    assert_eq!(
        committed, text,
        "docs/atip.cli.json is out of date; run ATIP_CHECK_BLESS_CLI_SPEC=1 cargo test -p atip-check --test cli_spec and commit"
    );
}

#[test]
fn the_binary_answers_what_the_spec_holds() {
    let spec: Value =
        serde_json::from_str(&std::fs::read_to_string(docs("atip.cli.json")).expect("the spec"))
            .expect("json");
    let dir = scratch();
    for entry in spec["answers"].as_array().expect("answers") {
        let input = format!("--input={}", entry["arguments"]);
        let output = atip_in(dir.path(), dir.path(), &["schema", &input, "--json"], None);
        assert_eq!(output.code, Some(0), "{input}: {}", output.stdout);
        let envelope = output.envelope();
        assert_eq!(envelope["data"], entry["data"], "{input}");
        assert_eq!(envelope["meta"]["operation"], "schema");
        assert_eq!(envelope["meta"]["schemaVersion"], atip::CONTRACT_VERSION);
    }
}

/// The value name of an argument object: `cli.valueName`, else its name in `UPPER_SNAKE_CASE`; `None` for a switch.
fn value_name(argument: &Value) -> Option<String> {
    if argument["valueType"] == "boolean" {
        return None;
    }
    let name = argument["name"].as_str()?;
    Some(argument["cli"]["valueName"].as_str().map_or_else(
        || {
            name.chars()
                .flat_map(|c| {
                    if c.is_ascii_uppercase() {
                        vec!['_', c]
                    } else {
                        vec![c.to_ascii_uppercase()]
                    }
                })
                .collect()
        },
        str::to_string,
    ))
}

#[test]
fn value_names_come_from_the_vocabulary_both_ways() {
    let text =
        std::fs::read_to_string(docs("atip-vocabulary.tsv")).expect("docs/atip-vocabulary.tsv");
    let listed: BTreeSet<(String, String)> = text
        .lines()
        .skip(1)
        .filter(|line| !line.is_empty())
        .map(|line| {
            let mut columns = line.split('\t');
            (
                columns.next().unwrap_or_default().to_string(),
                columns.next().unwrap_or_default().to_string(),
            )
        })
        .collect();
    let catalog = atip_check::spec::described().catalog();
    let mut used = BTreeSet::new();
    for id in catalog.operation_ids() {
        let operation = catalog.operation(id).expect("an operation");
        for argument in catalog.full_arguments(operation) {
            if let Some(value) = value_name(&argument) {
                used.insert((
                    argument["name"].as_str().unwrap_or_default().to_string(),
                    value,
                ));
            }
        }
    }
    assert_eq!(
        used, listed,
        "the value names used and docs/atip-vocabulary.tsv"
    );
}
