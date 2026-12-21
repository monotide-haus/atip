//! The crate gives every document of `examples/` the verdict `scripts/check.ts` gives it: a file outside an `invalid/`
//! directory has no problem, a file inside one has at least one, and its first problem is of the rule its directory's
//! `EXPECTED.tsv` names. The walk is the one `main()` of check.ts does: the files of `core/` by name, the sessions and
//! `--input` documents of each binding.
//! `cargo test -p atip --features validate --test examples_verdict -- --nocapture` prints every wrong verdict.

#![cfg(feature = "validate")]

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

use atip::check::{
    catalog_problems, core_file_problems, exchange_file_problems, is_foreign, rule_of, Reference,
};
use atip::schema::{problems, Shape, ID_BASE};
use atip::{Binding, Catalog};
use serde_json::{json, Value};

fn examples() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples")
}

/// The `.json` and `.ndjson` files of a directory, by name; none when it does not exist.
fn files(dir: &Path) -> Vec<String> {
    let Ok(entries) = fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut names: Vec<String> = entries
        .filter_map(Result::ok)
        .map(|entry| entry.file_name().to_string_lossy().into_owned())
        .filter(|name| name.ends_with(".json") || name.ends_with(".ndjson"))
        .collect();
    names.sort();
    names
}

fn read(path: &Path) -> String {
    fs::read_to_string(path).unwrap_or_else(|error| panic!("{}: {error}", path.display()))
}

fn json(path: &Path) -> Value {
    serde_json::from_str(&read(path)).unwrap_or_else(|error| panic!("{}: {error}", path.display()))
}

/// The first rule `EXPECTED.tsv` names for each invalid file of a directory.
fn expected_rules(dir: &Path) -> BTreeMap<String, String> {
    let Ok(text) = fs::read_to_string(dir.join("EXPECTED.tsv")) else {
        return BTreeMap::new();
    };
    text.lines()
        .filter_map(|line| {
            let mut columns = line.split('\t');
            Some((columns.next()?.to_string(), columns.next()?.to_string()))
        })
        .collect()
}

#[derive(Default)]
struct Verdicts {
    /// Files whose verdict differs from their directory's.
    wrong: Vec<String>,
    /// Invalid files rejected first by another rule than `EXPECTED.tsv` names.
    other_rule: Vec<String>,
    count: usize,
    invalid_count: usize,
}

impl Verdicts {
    fn valid(&mut self, relative: &str, found: &[String]) {
        self.count += 1;
        if let Some(first) = found.first() {
            self.wrong.push(format!("{relative}: {first}"));
        }
    }

    fn invalid(&mut self, relative: &str, found: &[String], expected: Option<&String>) {
        self.count += 1;
        self.invalid_count += 1;
        let Some(first) = found.first() else {
            self.wrong
                .push(format!("{relative}: accepted, but it must be rejected"));
            return;
        };
        match expected {
            Some(rule) if rule == rule_of(first) => {}
            Some(rule) => self.other_rule.push(format!(
                "{relative}: EXPECTED.tsv says {rule}, first rejected by {first}"
            )),
            None => self.other_rule.push(format!(
                "{relative}: not in EXPECTED.tsv, first rejected by {first}"
            )),
        }
    }
}

#[test]
fn every_example_gets_the_verdict_its_directory_says() {
    let root = examples();
    let mut verdicts = Verdicts::default();

    // schema: the files load, their `$id`s are where the contract puts them
    for shape in Shape::ALL {
        let schema: Value = serde_json::from_str(shape.text()).expect("a contract schema is JSON");
        let mut found = Vec::new();
        if schema["$id"] != format!("{ID_BASE}{}.schema.json", shape.stem()) {
            found.push(format!("{}: $id is {}", shape.stem(), schema["$id"]));
        }
        if schema["$schema"] != "https://json-schema.org/draft/2020-12/schema" {
            found.push(format!("{}: $schema is not draft 2020-12", shape.stem()));
        }
        // compiling the shape is what `problems` does first
        let _ = problems(shape, &json!(null));
        verdicts.valid(&format!("schema/{}.schema.json", shape.stem()), &found);
    }

    // the reference catalog, from the `schema-*` answers of acme in core/
    let core = root.join("core");
    let answers: Vec<Value> = files(&core)
        .iter()
        .filter(|name| name.starts_with("schema-") && name.ends_with(".json") && !is_foreign(name))
        .map(|name| json(&core.join(name)))
        .collect();
    let catalog = Catalog::from_answers(&answers);
    let mut reference = Reference {
        catalog: catalog.clone(),
        ..Reference::default()
    };
    for name in files(&core) {
        if let Some(stem) = name.strip_suffix(".ndjson") {
            let lines = read(&core.join(&name))
                .lines()
                .filter(|line| !line.is_empty())
                .map(|line| serde_json::from_str(line).expect("a stream line is JSON"))
                .collect();
            reference.streams.insert(stem.to_string(), lines);
        } else if !name.starts_with("input-") && !name.starts_with("schema-") {
            reference.envelopes.insert(
                name.trim_end_matches(".json").to_string(),
                json(&core.join(&name)),
            );
        }
    }
    verdicts.valid(
        "core/ the reference catalog of acme",
        &catalog_problems(&catalog),
    );
    for (binding, stdio) in [(Binding::Http, false), (Binding::Mcp, true)] {
        verdicts.valid(
            &format!("the {} catalog projected from it", binding.as_str()),
            &catalog_problems(&catalog.project(binding, stdio)),
        );
    }

    for name in files(&core) {
        verdicts.valid(
            &format!("core/{name}"),
            &core_file_problems(&name, &read(&core.join(&name)), &catalog, false),
        );
    }
    // a document of core/accepted/ takes the place of its counterpart in the catalog, as an invalid one does, and the catalog
    // has no problem
    let accepted = core.join("accepted");
    for name in files(&accepted) {
        verdicts.valid(
            &format!("core/accepted/{name}"),
            &core_file_problems(&name, &read(&accepted.join(&name)), &catalog, true),
        );
    }
    let invalid = core.join("invalid");
    let expected = expected_rules(&invalid);
    for name in files(&invalid) {
        let found = core_file_problems(&name, &read(&invalid.join(&name)), &catalog, true);
        verdicts.invalid(&format!("core/invalid/{name}"), &found, expected.get(&name));
    }
    for binding in ["cli", "http", "mcp"] {
        let dir = root.join(binding);
        for name in files(&dir) {
            verdicts.valid(
                &format!("{binding}/{name}"),
                &exchange_file_problems(&name, &json(&dir.join(&name)), &reference),
            );
        }
        let invalid = dir.join("invalid");
        let expected = expected_rules(&invalid);
        for name in files(&invalid) {
            let found = exchange_file_problems(&name, &json(&invalid.join(&name)), &reference);
            verdicts.invalid(
                &format!("{binding}/invalid/{name}"),
                &found,
                expected.get(&name),
            );
        }
    }

    for line in verdicts.wrong.iter().chain(&verdicts.other_rule) {
        println!("{line}");
    }
    println!(
        "{} files walked, {} of them invalid",
        verdicts.count, verdicts.invalid_count
    );
    assert!(
        verdicts.count > 1000,
        "only {} files were walked",
        verdicts.count
    );
    assert!(
        verdicts.wrong.is_empty() && verdicts.other_rule.is_empty(),
        "{} of {} files get the wrong verdict, {} are rejected first by another rule than EXPECTED.tsv names:\n{}",
        verdicts.wrong.len(),
        verdicts.count,
        verdicts.other_rule.len(),
        verdicts.wrong.iter().chain(&verdicts.other_rule).cloned().collect::<Vec<_>>().join("\n")
    );
}

/// The rules a catalog breaks when `members.export` of acme takes `arguments` in place of its own.
fn export_with(catalog: &Catalog, arguments: Value) -> Vec<String> {
    let mut document = catalog
        .operation("members.export")
        .expect("acme has members.export")
        .clone();
    document["arguments"] = arguments;
    catalog_problems(&atip::check::substitute(catalog, &document))
        .iter()
        .map(|problem| rule_of(problem).to_string())
        // the examples of the operation keep a `team` of the shared type: another type makes them invalid, which is a consequence
        .filter(|rule| rule != "cat.example-invalid")
        .collect()
}

/// ATIP-0019 5.1: an operation may define a shared argument in full, keeping its value type (ATIP-0027 1.3) and not naming it
/// besides (ATIP-0022 7 rule 15).
#[test]
fn an_operation_may_define_a_shared_argument_in_full() {
    let core = examples().join("core");
    let answers: Vec<Value> = files(&core)
        .iter()
        .filter(|name| name.starts_with("schema-") && name.ends_with(".json") && !is_foreign(name))
        .map(|name| json(&core.join(name)))
        .collect();
    let catalog = Catalog::from_answers(&answers);
    assert!(
        catalog_problems(&catalog).is_empty(),
        "the reference catalog of acme has a problem"
    );
    // `string` is the default value type and is not written (ATIP-0022 7 rule 15)
    let own = |value_type: Option<&str>| {
        let mut argument =
            json!({"name": "team", "required": true, "help": "The team", "cli": {"short": "t"}});
        if let Some(value_type) = value_type {
            argument["valueType"] = json!(value_type);
        }
        argument
    };

    // the same value type: it is the operation's own definition of `team`, and no rule is broken
    assert_eq!(
        export_with(&catalog, json!([own(None)])),
        Vec::<String>::new()
    );
    // another value type than the shared argument's
    assert_eq!(
        export_with(&catalog, json!([own(Some("integer"))])),
        vec!["cat.argument-type-differs".to_string()]
    );
    // `repeatable`, the `domain` and `cli.valueName` are the shared argument's too
    let mut repeatable = own(None);
    repeatable["repeatable"] = json!(true);
    let mut domain = own(None);
    domain["domain"] = json!({"maxLength": 50});
    let mut value_name = own(None);
    value_name["cli"]["valueName"] = json!("TEAM_NAME");
    for changed in [repeatable, domain, value_name] {
        assert_eq!(
            export_with(&catalog, json!([changed])),
            vec!["cat.argument-type-differs".to_string()]
        );
    }
    // an explicit `cli.valueName` that is the name in UPPER_SNAKE_CASE is the absent one (ATIP-0033 3.1)
    let mut default_name = own(None);
    default_name["cli"]["valueName"] = json!("TEAM");
    assert_eq!(
        export_with(&catalog, json!([default_name])),
        Vec::<String>::new()
    );
    // `required`, the `cli` member and the wording of `help` may change
    assert_eq!(
        export_with(
            &catalog,
            json!([{"name": "team", "help": "The team, in other words", "cli": {"short": "T"}}])
        ),
        Vec::<String>::new()
    );
    // the string and the object give the same argument twice (the doubled definition breaks more, after this)
    assert_eq!(
        export_with(&catalog, json!(["team", own(None)])).first(),
        Some(&"cat.argument-shared-and-full".to_string())
    );

    // an enum keeps a subset of the shared enum's values
    let mut with_enum = catalog;
    with_enum.tree["arguments"]
        .as_array_mut()
        .expect("acme's tree has shared arguments")
        .push(json!({"name": "mode", "valueType": "enum", "possibleValues": ["a", "b"], "help": "A mode"}));
    let mode = |values: Value| json!([{"name": "mode", "valueType": "enum", "possibleValues": values, "help": "A mode"}]);
    // `mode` is shared and no operation names it by a string, which `cat.shared-argument-unused` reports and this case does not judge
    let mut subset = export_with(&with_enum, mode(json!(["a"])));
    subset.retain(|rule| rule != "cat.shared-argument-unused");
    assert_eq!(subset, Vec::<String>::new());
    let mut beyond = export_with(&with_enum, mode(json!(["a", "c"])));
    beyond.retain(|rule| rule != "cat.shared-argument-unused");
    assert_eq!(beyond, vec!["cat.argument-type-differs".to_string()]);
}

#[test]
fn sse_resumable_events_enforce_matching_id_framing() {
    let core = examples().join("core");
    let answers: Vec<Value> = files(&core)
        .iter()
        .filter(|name| name.starts_with("schema-") && name.ends_with(".json") && !is_foreign(name))
        .map(|name| json(&core.join(name)))
        .collect();
    let reference = Reference {
        catalog: Catalog::from_answers(&answers),
        ..Reference::default()
    };
    let start = json!({"type":"start","contract":"atip/2","contractVersion":"2.0","tool":"acme","toolVersion":"1.0.0","operation":"build","schemaVersion":"1.0"});
    let end = json!({"type":"end","result":{"ok":true,"data":{"artifacts":1},"meta":{"operation":"build","contract":"atip/2","contractVersion":"2.0","schemaVersion":"1.0","tool":"acme","toolVersion":"1.0.0"}}});
    let make_file = |body: String| {
        json!({
            "binding": "http",
            "tool": "acme",
            "title": "Resumable SSE event.id framing",
            "base": "/api",
            "authentication": {
                "credentials": ["Bearer example-token"],
                "open": ["schema", "skills.list", "skills.get"]
            },
            "exchanges": [{
                "request": {
                    "method": "POST",
                    "path": "/api/v1/build",
                    "headers": {
                        "authorization": "Bearer example-token",
                        "content-type": "application/json"
                    },
                    "body": {"verbose": 2}
                },
                "response": {
                    "status": 200,
                    "headers": {
                        "content-type": "text/event-stream",
                        "cache-control": "no-store"
                    },
                    "body": body
                }
            }]
        })
    };
    let with_id = json!({"type":"event","id":"evt-1","data":{"step":"compile","status":"done"}});
    let without_id = json!({"type":"event","data":{"step":"link","status":"done"}});

    let valid_body = format!(
        "{}{}{}{}",
        atip::http::sse_event(&start),
        atip::http::sse_event(&with_id),
        atip::http::sse_event(&without_id),
        atip::http::sse_event(&end),
    );
    assert_eq!(
        exchange_file_problems(
            "http/sse-resumable.json",
            &make_file(valid_body),
            &reference
        ),
        Vec::<String>::new()
    );

    let missing_id = format!(
        "{}event: event\ndata: {}\n\n{}",
        atip::http::sse_event(&start),
        atip::line(&with_id),
        atip::http::sse_event(&end),
    );
    assert_eq!(
        exchange_file_problems(
            "http/sse-missing-id.json",
            &make_file(missing_id),
            &reference
        )
        .first()
        .map(String::as_str)
        .map(rule_of),
        Some("http.sse-fields")
    );

    let wrong_id = format!(
        "{}id: evt-999\nevent: event\ndata: {}\n\n{}",
        atip::http::sse_event(&start),
        atip::line(&with_id),
        atip::http::sse_event(&end),
    );
    assert_eq!(
        exchange_file_problems("http/sse-wrong-id.json", &make_file(wrong_id), &reference)
            .first()
            .map(String::as_str)
            .map(rule_of),
        Some("http.sse-fields")
    );

    let spurious_id = format!(
        "{}id: evt-1\nevent: event\ndata: {}\n\n{}",
        atip::http::sse_event(&start),
        atip::line(&without_id),
        atip::http::sse_event(&end),
    );
    assert_eq!(
        exchange_file_problems(
            "http/sse-spurious-id.json",
            &make_file(spurious_id),
            &reference
        )
        .first()
        .map(String::as_str)
        .map(rule_of),
        Some("http.sse-fields")
    );
}
