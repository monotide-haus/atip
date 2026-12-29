//! The rules of `atip/2` that JSON Schema cannot state, over documents as `serde_json::Value` (feature `validate`): what a
//! checker of a real tool needs, and what `scripts/check.ts` applies to `examples/`.
//!
//! The documents are read as JSON, not through a typed model: a typed model would lose an invalid member (a `kind` at its
//! default) that a checker must refuse. Every function returns one line per problem, empty when the document is right;
//! the first line is the one to show. A line is `<rule id>: <text>` ([`rule_of`] reads the id), the rule ids of
//! `scripts/check.ts`.
//!
//! - [`catalog_problems`]: ATIP-0022 7 and the rules of each binding's catalog (ATIP-0025 2.1), the domains (ATIP-0020), the
//!   `fields` of an output (ATIP-0029 and ATIP-0030), the `schemas` answers and the registries (ATIP-0002, ATIP-0003).
//! - [`generator_advisories`]: what a generator cannot type in a tool's own operation schemas (ATIP-0052 1.1 item 5), advice and
//!   never a failure.
//! - [`input_problems`], [`cli_input_problems`]: an input document against the `Input` its arguments derive, the
//!   relations of the operation, the identifiers and the query profile (ATIP-0018 1.4, ATIP-0019 4, ATIP-0031 and ATIP-0032); a value of the CLI's `--input`
//!   (ATIP-0034, ATIP-0047 1.1 and 2).
//! - [`envelope_problems`], [`stream_problems`]: one envelope or stream in the context of the catalog and the request it
//!   answers (ATIP-0001 to ATIP-0003, ATIP-0008, ATIP-0021, ATIP-0028 to ATIP-0032, ATIP-0041 to ATIP-0045); [`contract_problem`] is the shape check they share.
//! - [`parse_argv`], [`render_cli_forms`]: the input document a CLI argv gives, and the argv a step renders to (ATIP-0033 2, ATIP-0034 3, 4, Table T9).
//! - [`exchange_problems`]: a recorded session of the CLI, HTTP or MCP binding against its tables (T1 to T11), with a
//!   [`Reference`] of the core documents; [`schema_answer_problems`] judges an answer of `schema`.
//! - [`core_file_problems`], [`exchange_file_problems`]: one file of an example tree, as `scripts/check.ts` judges it;
//!   [`substitute`] puts one `schema` answer into a catalog.
//!
//! A catalog is built from the `data` of the `schema` answers ([`crate::Catalog::from_answers`]); the HTTP and MCP
//! catalogs derive from the CLI one ([`crate::Catalog::project`]).

mod argv;
mod catalog_rules;
mod envelope_rules;
mod examples;
mod exchange;
mod generator_rules;
mod http_exchange;
mod input;
mod json;
mod mcp_exchange;
mod projection;
mod validator;

use std::fmt::Display;

use serde_json::{Map, Value};

pub use argv::{ParsedArgv, parse_argv, render_cli_forms};
pub use catalog_rules::catalog_problems;
pub use envelope_rules::{
    contract_problem, envelope_problems, envelope_problems_without_catalog, stream_problems,
};
pub use examples::{
    REFERENCE_TOOL, cli_input_problems, core_file_problems, exchange_file_problems, is_foreign,
};
pub use exchange::{Reference, exchange_problems, schema_answer_problems, substitute};
pub use generator_rules::generator_advisories;
pub use http_exchange::TIMEOUT_504_FIX;
pub use input::input_problems;

/// A problem line: the rule id, `: `, and what is wrong.
pub(crate) fn bad(rule: &str, text: impl Display) -> String {
    format!("{rule}: {text}")
}

/// The rule id of a problem line: the text before its first `: `.
pub fn rule_of(problem: &str) -> &str {
    problem.split_once(": ").map_or(problem, |(rule, _)| rule)
}

/// The request an answer is judged against: the operation it named and the input document the tool received (a CLI
/// batch: the documents of `--input`). With it a `field` pointer must resolve in the document, a preview's commit step
/// repeats its arguments and a next-page step is the arguments plus `cursor`; without it only what the answer says is
/// judged.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Request {
    /// The operation the request resolved to, when it did.
    pub operation: Option<String>,
    /// The operation or collection id the caller wrote, resolved or not (`""` for none, `~` for no collection): the
    /// position `expected` of `OPERATION_NOT_FOUND` and `OPERATION_REQUIRED` is judged at. Without it `expected` is not
    /// judged.
    pub attempted: Option<String>,
    /// The input document.
    pub arguments: Map<String, Value>,
    /// The documents of a CLI batch.
    pub batch: Option<Vec<Value>>,
}

impl From<ParsedArgv> for Request {
    fn from(parsed: ParsedArgv) -> Request {
        Request {
            operation: parsed.operation,
            attempted: Some(parsed.attempted),
            arguments: parsed.arguments,
            batch: parsed.batch,
        }
    }
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::path::Path;

    use serde_json::{Value, json};

    use super::{catalog_problems, is_foreign, parse_argv, rule_of};
    use crate::Catalog;

    /// The reference catalog of `acme`, from the `schema-*` answers of `examples/core`.
    fn acme() -> Catalog {
        let core = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/core");
        let mut names: Vec<_> = fs::read_dir(&core)
            .expect("examples/core exists")
            .filter_map(Result::ok)
            .map(|entry| entry.file_name().to_string_lossy().into_owned())
            .filter(|name| {
                name.starts_with("schema-") && name.ends_with(".json") && !is_foreign(name)
            })
            .collect();
        names.sort();
        let answers: Vec<Value> = names
            .iter()
            .map(|name| {
                serde_json::from_str(&fs::read_to_string(core.join(name)).expect("readable"))
                    .expect("an example is JSON")
            })
            .collect();
        Catalog::from_answers(&answers)
    }

    #[test]
    fn a_problem_line_starts_with_its_rule() {
        assert_eq!(rule_of("id.pattern: /id is not an id"), "id.pattern");
        assert_eq!(rule_of("no rule"), "no rule");
    }

    #[test]
    fn the_reference_catalog_has_no_problem() {
        assert_eq!(catalog_problems(&acme()), Vec::<String>::new());
    }

    #[test]
    fn a_group_names_collections_of_the_tree_once_and_a_guide_is_one_that_is_listed() {
        // the rules broken by one change of a catalog that has a group and a guide, each listed
        let rules = |change: fn(&mut Catalog)| {
            let mut catalog = acme();
            catalog.tree["groups"] =
                json!([{"group": "work", "summary": "Work", "collections": ["deploys"]}]);
            catalog.collections.get_mut("deploys").expect("deploys")["guides"] = json!(["acme"]);
            catalog.guides = vec!["acme".into()];
            change(&mut catalog);
            catalog_problems(&catalog)
                .iter()
                .map(|problem| rule_of(problem).to_string())
                .collect::<Vec<_>>()
        };
        assert_eq!(rules(|_| ()), Vec::<String>::new());
        assert_eq!(
            rules(|catalog| {
                catalog.tree["groups"][0]["collections"] = json!(["nosuch"]);
            }),
            ["tree.group-collection-unknown"]
        );
        assert_eq!(
            rules(|catalog| {
                catalog.tree["groups"] = json!([
                    {"group": "work", "summary": "Work", "collections": ["deploys"]},
                    {"group": "more", "summary": "More", "collections": ["deploys"]}]);
            }),
            ["tree.group-collection-twice"]
        );
        assert_eq!(
            rules(|catalog| {
                catalog.tree["groups"] = json!([
                    {"group": "work", "summary": "Work", "collections": ["deploys"]},
                    {"group": "work", "summary": "More", "collections": ["users"]}]);
            }),
            ["tree.group-twice"]
        );
        assert_eq!(
            rules(|catalog| catalog.guides = vec!["other".into()]),
            ["collection.guide-unknown"]
        );
        // where the listed ids are not known, the guide is not judged
        assert_eq!(
            rules(|catalog| catalog.guides.clear()),
            Vec::<String>::new()
        );
    }

    #[test]
    fn a_destructive_operation_that_lacks_the_plan_digest_is_refused() {
        let mut catalog = acme();
        let prune = catalog
            .operations
            .get_mut("members.prune")
            .expect("members.prune");
        let arguments = prune["arguments"].as_array_mut().expect("arguments");
        arguments.retain(|argument| *argument != json!("planDigest"));
        let problems = catalog_problems(&catalog);
        assert!(
            problems.iter().any(|problem| problem
                .contains("members.prune: a destructive operation takes commit and planDigest")),
            "{problems:?}"
        );
    }

    #[test]
    fn an_argv_gives_the_input_document_of_its_operation() {
        let catalog = acme();
        let argv: Vec<String> = ["members", "get", "7", "--json"].map(String::from).to_vec();
        let parsed = parse_argv(&catalog, &argv);
        assert_eq!(parsed.operation.as_deref(), Some("members.get"));
        assert_eq!(Value::Object(parsed.arguments), json!({"id": "7"}));
        assert!(parsed.problems.is_empty(), "{:?}", parsed.problems);
    }

    #[test]
    fn a_recorded_answer_to_a_malformed_argv_is_the_refusal_of_its_case() {
        let reference = super::Reference {
            catalog: acme(),
            ..super::Reference::default()
        };
        let rejected = |argv: &[&str], exit: u8, answer: Value| {
            let mut answer = answer;
            answer["meta"] = json!({"operation": "members.get", "contract": "atip/2", "contractVersion": "2.0",
                "schemaVersion": "1.0", "tool": "acme", "toolVersion": "1.0.0"});
            let file = json!({"binding": "cli", "tool": "acme", "exchanges": [
                {"request": {"argv": argv}, "response": {"exit": exit, "stdout": [answer]}}]});
            super::exchange_problems(&file, &reference)
                .iter()
                .any(|problem| rule_of(problem) == "cli.malformed-argv")
        };
        let refusal = |code: &str, reason: &str, field: &str| {
            json!({"ok": false, "error": {"code": code, "message": "refused", "retryable": false,
                "refused": true, "reason": reason, "field": field}})
        };
        let success = || json!({"ok": true, "data": {"id": "7"}});
        let extra = ["members", "get", "7", "8", "--json"];
        assert!(!rejected(&extra, 2, refusal("INPUT_INVALID", "SYNTAX", "")));
        assert!(!rejected(
            &extra,
            2,
            refusal("ARGUMENT_INVALID", "OTHER", "/id")
        ));
        assert!(rejected(&extra, 0, success()));
        assert!(rejected(
            &extra,
            2,
            refusal("INPUT_INVALID", "INVALID_VALUE", "")
        ));
        assert!(rejected(
            &extra,
            2,
            refusal("INPUT_INVALID", "SYNTAX", "/id")
        ));
        assert!(rejected(
            &extra,
            2,
            refusal("MEMBER_NOT_FOUND", "SYNTAX", "")
        ));
        let unknown = ["--json", "members", "get", "7", "--bogus"];
        assert!(!rejected(
            &unknown,
            2,
            refusal("INPUT_INVALID", "UNKNOWN_ARGUMENT", "/bogus")
        ));
        assert!(rejected(
            &unknown,
            2,
            refusal("INPUT_INVALID", "SYNTAX", "")
        ));
        // `--help` with `--json` is answered before argv is read further (ATIP-0035 1.2): neither its form nor the id it
        // leaves out is judged
        let help = ["members", "get", "--help", "--json", "--bogus"];
        let answer = refusal("INPUT_INVALID", "SYNTAX", "");
        assert!(!rejected(&help, 2, answer));
        let asked = json!({"binding": "cli", "tool": "acme", "exchanges": [{
            "request": {"argv": ["members", "get", "--help", "--json"]},
            "response": {"exit": 2, "stdout": [{"ok": false,
                "error": {"code": "INPUT_INVALID", "message": "text for a person", "retryable": false,
                    "refused": true, "field": "", "hint": {"text": "use schema", "operation": "schema",
                        "arguments": {"operation": "members.get"}}},
                "meta": {"operation": "members.get", "contract": "atip/2", "contractVersion": "2.0",
                    "schemaVersion": "2.0", "tool": "acme", "toolVersion": "1.0.0"}}]}}]});
        let problems = super::exchange_problems(&asked, &reference);
        assert!(
            !problems
                .iter()
                .any(|problem| rule_of(problem).starts_with("input.")),
            "{problems:?}"
        );
    }

    #[test]
    fn half_a_commit_may_name_the_half_it_lacks() {
        let catalog = acme();
        let refusal = json!({"ok": false, "error": {"code": "INPUT_INVALID", "message": "half a commit",
            "retryable": false, "refused": true, "reason": "CONSTRAINT", "field": "/planDigest"},
            "meta": {"operation": "members.prune", "contract": "atip/2", "contractVersion": "2.0",
                "schemaVersion": "1.0", "tool": "acme", "toolVersion": "1.0.0"}});
        let request = |arguments: Value| super::Request {
            operation: Some("members.prune".to_string()),
            attempted: Some("members.prune".to_string()),
            arguments: arguments.as_object().cloned().expect("an object"),
            batch: None,
        };
        let half = request(json!({"team": "core", "before": "2020-01-01", "commit": true}));
        let problems = super::envelope_problems(&catalog, &refusal, Some(&half));
        assert!(problems.is_empty(), "{problems:?}");
        let neither = request(json!({"team": "core", "before": "2020-01-01"}));
        let problems = super::envelope_problems(&catalog, &refusal, Some(&neither));
        assert!(
            problems
                .iter()
                .any(|problem| problem.contains("does not resolve")),
            "{problems:?}"
        );
    }
}
