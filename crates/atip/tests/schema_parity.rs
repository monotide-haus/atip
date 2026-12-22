//! The crate's validator gives each of the fifteen hand-written schemas and the file generated for it
//! (`schema-generated/`) one verdict on every document `scripts/schema-parity.ts` compared. That script writes the
//! documents to `target/schema-parity/documents.ndjson`: their number, then one `{schema, text}` per line, the text as
//! written, so that 1e300, -0 and an integer above 2^53 arrive as they are. `scripts/validate.sh` runs the script and
//! then this test, which is ignored elsewhere because only that run has the file.

#![cfg(feature = "validate")]

use std::collections::BTreeMap;
use std::fs::{self, File};
use std::io::{BufRead, BufReader};
use std::path::{Path, PathBuf};

use jsonschema::{Draft, Registry, Resource, Validator};
use serde_json::{json, Value};

fn repository() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn json_of(path: &Path) -> Value {
    let text =
        fs::read_to_string(path).unwrap_or_else(|error| panic!("{}: {error}", path.display()));
    serde_json::from_str(&text).unwrap_or_else(|error| panic!("{}: {error}", path.display()))
}

/// The published paths of the fifteen schemas: the files of `schema/`, and the five the repository keeps for itself.
fn published() -> Vec<String> {
    let entries = fs::read_dir(repository().join("schema")).expect("schema/ lists");
    let mut paths: Vec<String> = entries
        .map(|entry| {
            let name = entry.expect("an entry of schema/").file_name();
            format!("schema/{}", name.to_string_lossy())
        })
        .collect();
    paths.sort();
    paths.extend(
        [
            "decisions/decisions.schema.json",
            "docs/atip.cli.schema.json",
            "spec/ATIP-0000.header.schema.json",
            "spec/registries.schema.json",
            "spec/status.schema.json",
        ]
        .map(String::from),
    );
    assert_eq!(paths.len(), 15, "{paths:?}");
    paths
}

/// A validator of each schema below `directory`, by published path. The schemas go in a registry of this test's own: the
/// crate's resolves an `$id` to the files it embeds.
fn validators(directory: &Path, paths: &[String]) -> BTreeMap<String, Validator> {
    let schemas: Vec<(String, Value)> = paths
        .iter()
        .map(|path| (path.clone(), json_of(&directory.join(path))))
        .collect();
    let id = |schema: &Value| {
        schema["$id"]
            .as_str()
            .expect("a schema has an $id")
            .to_owned()
    };
    let registry = schemas
        .iter()
        .fold(Registry::new(), |registry, (_, schema)| {
            registry
                .add(id(schema), Resource::from_contents(schema.clone()))
                .expect("a schema registers")
        })
        .prepare()
        .expect("the schemas prepare");
    schemas
        .into_iter()
        .map(|(path, schema)| {
            let validator = jsonschema::options()
                .with_draft(Draft::Draft202012)
                .with_registry(&registry)
                .build(&json!({ "$ref": id(&schema) }))
                .unwrap_or_else(|error| panic!("{path}: {error}"));
            (path, validator)
        })
        .collect()
}

#[test]
#[ignore = "needs target/schema-parity/documents.ndjson, which `bun run scripts/schema-parity.ts` writes"]
fn the_hand_written_and_the_generated_schemas_give_one_verdict() {
    let paths = published();
    let hand = validators(&repository(), &paths);
    let generated = validators(&repository().join("schema-generated"), &paths);

    let file = repository().join("target/schema-parity/documents.ndjson");
    let mut lines = BufReader::new(
        File::open(&file).unwrap_or_else(|error| panic!("{}: {error}", file.display())),
    )
    .lines()
    .map(|line| line.expect("the document file reads"));
    let announced: usize = lines
        .next()
        .and_then(|line| line.parse().ok())
        .expect("the first line is the number of documents");

    let mut compared: BTreeMap<&str, usize> = paths.iter().map(|path| (path.as_str(), 0)).collect();
    // for each schema whose verdicts differ: how often, and the first document
    let mut differing: BTreeMap<String, (usize, String)> = BTreeMap::new();
    for line in lines {
        let document: Value = serde_json::from_str(&line).expect("a line is JSON");
        let path = document["schema"].as_str().expect("a line names a schema");
        let text = document["text"].as_str().expect("a line holds a document");
        let value: Value =
            serde_json::from_str(text).unwrap_or_else(|error| panic!("{path}: {error}: {text}"));
        *compared
            .get_mut(path)
            .unwrap_or_else(|| panic!("{path} is not one of the schemas")) += 1;
        let before = hand[path].is_valid(&value);
        if before != generated[path].is_valid(&value) {
            let word = if before { "accepts" } else { "rejects" };
            differing
                .entry(format!("{path}: only the hand-written file {word}"))
                .or_insert_with(|| (0, text.to_owned()))
                .0 += 1;
        }
    }

    assert_eq!(
        compared.values().sum::<usize>(),
        announced,
        "the number of documents in {}",
        file.display()
    );
    let without: Vec<&str> = compared
        .iter()
        .filter(|(_, count)| **count == 0)
        .map(|(path, _)| *path)
        .collect();
    assert_eq!(without, Vec::<&str>::new(), "schemas with no document");
    assert_eq!(differing, BTreeMap::new(), "verdicts that differ");
}
