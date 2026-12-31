//! `atip schema`: the self-description of `atip` itself (ATIP-0022), projected from its clap tree ([`crate::cli::command`])
//! and the table below by `atip::project`, and the input processing each of its operations runs (ATIP-0024 1.1).
//!
//! The table holds what clap cannot say: the effect and note of `check`, its codes, its output (the report's JSON Schema,
//! written by schemars), its example, which arguments are required, and the bounds of `jobs` and `toolOperation`. The crate adds `schema`
//! and the `skills` collection with their documents. `docs/atip.cli.json` holds every `schema` answer as `atip` gives
//! it; a test keeps it equal (`tests/suite/cli_spec.rs`).

use std::sync::LazyLock;

use serde_json::{Map, Value, json};

use atip::doc::{Argument, Constraint, InputDoc, Level, OperationDoc, ValueType};
use atip::project::add_schema;
use atip::{ArgRow, Catalog, Error, Op, Projection, Table};

use crate::output::{ERRORS, TOOL, VERSION, WARNINGS};
use crate::report::Report;
use crate::shard;

/// The level `atip` claims on the CLI.
pub const LEVEL: Level = Level::L2;

/// The `effectNote` of `check`.
pub const CHECK_NOTE: &str = "Runs the binary under test (on HTTP as a server, stopped with its process group), and the fixture's prepare programs and setup requests, in scratch copies of the fixture state under TMPDIR, and removes the copies before it ends; it writes nothing else.";

/// The largest `jobs`: the largest integer the contract carries (ATIP-0019 2).
pub const MAX_JOBS: u64 = 9_007_199_254_740_991;

fn table() -> Table {
    let mut report = Map::new();
    add_schema(
        &mut report,
        "Report",
        serde_json::to_value(schemars::schema_for!(Report)).expect("a schema serializes"),
    )
    .expect("the report's schema lifts into a schemas answer");
    let check = Op::read()
        .note(CHECK_NOTE)
        .errors([
            "BINARY_INVALID",
            "FIXTURE_INVALID",
            "LEVEL_FAILED",
            "SCRATCH_FAILED",
            "SCRATCH_UNAVAILABLE",
        ])
        .report("Report")
        .schemas(report)
        .argument("bin", ArgRow::new())
        .argument("fixture", ArgRow::new().required(true))
        .constraint(Constraint::exactly_one(["bin", "spec"]))
        .constraint(Constraint::requires("spec", Vec::new(), ["static"]))
        .constraint(Constraint::requires("check", Vec::new(), ["deep"]))
        .constraint(Constraint::requires("toolOperation", Vec::new(), ["deep"]))
        .constraint(Constraint::requires("shard", Vec::new(), ["deep"]))
        .argument(
            "level",
            ArgRow::new().default_note(
                "the level the tool's own schema tree declares, and L0 when it answers none",
            ),
        )
        .argument(
            "binding",
            ArgRow::new().default_note(
                "cli; two different bindings run the parity checks of the pair instead of the checks of one",
            ),
        )
        .argument(
            "toolOperation",
            ArgRow::new()
                .value_type(ValueType::String)
                .domain(json!({"minLength": 1})),
        )
        .argument(
            "shard",
            ArgRow::new()
                .value_type(ValueType::String)
                .domain(json!({"pattern": shard::PATTERN})),
        )
        .argument(
            "jobs",
            ArgRow::new()
                .domain(json!({"minimum": 1, "maximum": MAX_JOBS}))
                .default_note("half the processors atip may use, at most 4 and at least 1"),
        )
        // Examples of a read operation are run by a deep check of `atip` itself: none of them asks for `deep`, which would
        // run the examples again.
        .example(json!({"bin": "atip", "fixture": "atip.fixture.json", "level": "L0"}))
        .example(json!({"bin": "atip", "fixture": "atip.fixture.json", "level": "L1", "jobs": 1}));
    Table::new(TOOL, VERSION, LEVEL)
        .errors(ERRORS)
        .warnings(WARNINGS)
        .schema_example("check")
        .guides(crate::guides::ids())
        .op("check", check)
}

/// What the request processing needs of one operation: its full argument set, constraints and input bound.
#[derive(Debug, Clone)]
pub struct OperationSpec {
    pub arguments: Vec<Argument>,
    pub constraints: Vec<Constraint>,
    pub input: InputDoc,
}

/// `atip`'s catalog and the request processing of each operation, built once.
#[derive(Debug)]
pub struct Described {
    pub projection: Projection,
    operations: Vec<(String, OperationSpec)>,
}

impl Described {
    /// The processing of `operation`, a request of which resolved over the clap tree.
    pub fn spec(&self, operation: &str) -> Option<atip::input::Spec<'_>> {
        self.operations
            .iter()
            .find(|(id, _)| id == operation)
            .map(|(id, spec)| atip::input::Spec {
                operation: id,
                arguments: &spec.arguments,
                constraints: &spec.constraints,
                input: spec.input,
                errors: &ERRORS,
                catalog: &self.projection.catalog,
            })
    }

    /// The catalog every `schema` answer is read from.
    pub fn catalog(&self) -> &Catalog {
        &self.projection.catalog
    }
}

/// The full argument set of `doc` (ATIP-0019 5.1): its own arguments, the shared ones of the tree and the reserved ones it
/// names (`id` on an operation on an item, `cli` in this CLI catalog), and `fields` when an output declares it.
fn full_set(doc: &OperationDoc, shared: &[Argument], catalog: &Catalog) -> Vec<Argument> {
    let item = catalog
        .operation(&doc.operation)
        .is_some_and(|operation| catalog.is_item_operation(operation));
    atip::input::full_arguments(&doc.arguments, &doc.outputs, shared, item, true)
}

/// The described `atip`: the projection of [`crate::cli::command`] and the table.
///
/// # Panics
/// When the tree and the table do not project: a bug of this build, which `tests/suite/cli_spec.rs` catches.
pub fn described() -> &'static Described {
    static DESCRIBED: LazyLock<Described> = LazyLock::new(|| {
        let projection = table()
            .project(&crate::cli::command())
            .unwrap_or_else(|problem| panic!("atip's tree does not project: {problem}"));
        let operations = projection
            .operations
            .iter()
            .map(|doc| {
                (
                    doc.operation.clone(),
                    OperationSpec {
                        arguments: full_set(doc, &projection.tree.arguments, &projection.catalog),
                        constraints: doc.constraints.clone(),
                        input: doc.input,
                    },
                )
            })
            .collect();
        Described {
            projection,
            operations,
        }
    });
    &DESCRIBED
}

/// The answer of `schema` for the validated `arguments` (ATIP-0022 1): the `data` of the answer, or its refusal.
///
/// # Errors
/// `OPERATION_NOT_FOUND` for an id or collection the catalog lacks (`field` `/operation` or `/collection`),
/// `INPUT_INVALID` for an unknown error or warning code (`/error`, `/warning`) and for `schemas` of a collection
/// (`/schemas`).
pub fn answer(arguments: &Map<String, Value>) -> Result<Value, Error> {
    let catalog = described().catalog();
    catalog
        .schema_answer(arguments)
        .map_err(|refusal| refusal.error(catalog))
}

#[cfg(test)]
mod tests {
    use serde_json::{Map, Value, json};

    use super::{answer, described};

    fn arguments(value: Value) -> Map<String, Value> {
        value.as_object().cloned().expect("an object")
    }

    #[test]
    fn atip_describes_itself_with_no_problem_of_the_catalog_rules() {
        let catalog = described().catalog();
        assert_eq!(atip::check::catalog_problems(catalog), Vec::<String>::new());
        assert_eq!(catalog.level(), "L2");
        assert_eq!(
            catalog.operation_ids(),
            ["check", "schema", "skills.get", "skills.list"]
        );
        for id in catalog.operation_ids() {
            assert!(described().spec(id).is_some(), "{id}");
        }
    }

    #[test]
    fn schema_refuses_what_names_nothing_with_the_pointer_of_the_argument() {
        for (given, code, field) in [
            (
                json!({"operation": "nosuch"}),
                "OPERATION_NOT_FOUND",
                "/operation",
            ),
            (
                json!({"operation": "skills", "schemas": true}),
                "INPUT_INVALID",
                "/schemas",
            ),
            (
                json!({"collection": "nosuch"}),
                "OPERATION_NOT_FOUND",
                "/collection",
            ),
            (json!({"error": "NOSUCH_XYZ"}), "INPUT_INVALID", "/error"),
            (json!({"error": "SHOULD_FAILED"}), "INPUT_INVALID", "/error"),
            (
                json!({"warning": "NOSUCH_XYZ"}),
                "INPUT_INVALID",
                "/warning",
            ),
        ] {
            let error = answer(&arguments(given.clone())).expect_err("a refusal");
            assert_eq!(
                (error.code(), error.field_pointer()),
                (code, Some(field)),
                "{given}"
            );
        }
        let found = answer(&arguments(json!({"search": "check a binary"}))).expect("a tree");
        assert_eq!(found["query"], "check a binary");
        assert_eq!(found["operations"][0]["operation"], "check");
    }
}
