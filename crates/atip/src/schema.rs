//! The contract's own JSON Schemas (`schema/`), embedded at build time with `include_str!` (ATIP-0004 1.1: the schemas are
//! normative for wire shapes).
//!
//! The files the spec publishes are the repository's `schema/`; `crates/atip/schema` is a link to them, and the published
//! crate carries the files themselves. With the feature `validate`, [`problems`] and [`def_problems`] check a document
//! against them, and [`compile`] builds a validator for a schema of the tool's own (an output schema, a derived `Input`)
//! whose `$ref`s may name the contract's schemas by `$id`.

#[cfg(feature = "validate")]
use std::collections::HashMap;
#[cfg(feature = "validate")]
use std::sync::{Arc, LazyLock, Mutex};

#[cfg(feature = "validate")]
use jsonschema::{Registry, Resource, Validator};
#[cfg(feature = "validate")]
use serde_json::{Value, json};

/// `meta.contract`: the contract every document follows.
pub const CONTRACT: &str = "atip/2";
/// `meta.contractVersion` of a tool that uses nothing of a later minor (ATIP-0004 2.4). One build of a tool declares one
/// minor; [`Catalog::contract_version`](crate::Catalog::contract_version) is the one its catalog asks for.
pub const CONTRACT_VERSION: &str = "2.0";
/// The minors of `atip/2` this crate knows, in order.
pub const MINORS: [&str; 2] = [CONTRACT_VERSION, "2.1"];
/// The base of every `$id` of the contract's schemas.
pub const ID_BASE: &str = "https://atip.chorok.dev/2/";

/// One schema file of `schema/`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Shape {
    /// `batch-report.schema.json`: the `data` every CLI batch output shares.
    BatchReport,
    /// `catalog.schema.json`: a `schema` answer, the whole envelope.
    Catalog,
    /// `cli-input.schema.json`: what a CLI `--input` value parses to.
    CliInput,
    /// `envelope.schema.json`: the one document every operation answers.
    Envelope,
    /// `error.schema.json`: the `error` member of a failure envelope.
    Error,
    /// `guide.schema.json`: the `data` of `skills.get`.
    Guide,
    /// `registry-entry.schema.json`: one row of the error registry.
    RegistryEntry,
    /// `step.schema.json`: one step of `meta.next`.
    Step,
    /// `stream-line.schema.json`: one line of a stream.
    StreamLine,
    /// `warning-entry.schema.json`: one row of the warning registry.
    WarningEntry,
}

impl Shape {
    /// Every schema of `schema/`, in file-name order.
    pub const ALL: [Shape; 10] = [
        Shape::BatchReport,
        Shape::Catalog,
        Shape::CliInput,
        Shape::Envelope,
        Shape::Error,
        Shape::Guide,
        Shape::RegistryEntry,
        Shape::Step,
        Shape::StreamLine,
        Shape::WarningEntry,
    ];

    /// The file's stem: `envelope`, `registry-entry`.
    pub const fn stem(self) -> &'static str {
        match self {
            Shape::BatchReport => "batch-report",
            Shape::Catalog => "catalog",
            Shape::CliInput => "cli-input",
            Shape::Envelope => "envelope",
            Shape::Error => "error",
            Shape::Guide => "guide",
            Shape::RegistryEntry => "registry-entry",
            Shape::Step => "step",
            Shape::StreamLine => "stream-line",
            Shape::WarningEntry => "warning-entry",
        }
    }

    /// The schema's text, as `schema/` publishes it.
    pub const fn text(self) -> &'static str {
        match self {
            Shape::BatchReport => include_str!("../schema/batch-report.schema.json"),
            Shape::Catalog => include_str!("../schema/catalog.schema.json"),
            Shape::CliInput => include_str!("../schema/cli-input.schema.json"),
            Shape::Envelope => include_str!("../schema/envelope.schema.json"),
            Shape::Error => include_str!("../schema/error.schema.json"),
            Shape::Guide => include_str!("../schema/guide.schema.json"),
            Shape::RegistryEntry => include_str!("../schema/registry-entry.schema.json"),
            Shape::Step => include_str!("../schema/step.schema.json"),
            Shape::StreamLine => include_str!("../schema/stream-line.schema.json"),
            Shape::WarningEntry => include_str!("../schema/warning-entry.schema.json"),
        }
    }

    /// The schema's `$id`: `https://atip.chorok.dev/2/<stem>.schema.json`.
    pub fn id(self) -> String {
        format!("{ID_BASE}{}.schema.json", self.stem())
    }
}

/// The registry of the contract's schemas by `$id`, for a validator of this crate or of a tool's own schemas that `$ref`
/// them (`https://atip.chorok.dev/2/catalog.schema.json#/$defs/data`).
#[cfg(feature = "validate")]
pub fn contract_registry() -> Registry<'static> {
    Shape::ALL
        .iter()
        .fold(Registry::new(), |registry, shape| {
            let contents: Value =
                serde_json::from_str(shape.text()).expect("an embedded contract schema is JSON");
            registry
                .add(shape.id(), Resource::from_contents(contents))
                .expect("an embedded contract schema registers")
        })
        .prepare()
        .expect("the contract's schemas prepare")
}

#[cfg(feature = "validate")]
static REGISTRY: LazyLock<Registry<'static>> = LazyLock::new(contract_registry);

/// A validator of `schema` (JSON Schema draft 2020-12, `format` an annotation only) whose `$ref`s may name the
/// contract's schemas by `$id`. The error says why the schema does not compile.
#[cfg(feature = "validate")]
pub fn compile(schema: &Value) -> Result<Validator, String> {
    jsonschema::options()
        .with_draft(jsonschema::Draft::Draft202012)
        .with_registry(&REGISTRY)
        .build(schema)
        .map_err(|error| error.to_string())
}

/// The validators compiled so far, by the `$ref` they check against.
#[cfg(feature = "validate")]
static COMPILED: LazyLock<Mutex<HashMap<String, Arc<Validator>>>> =
    LazyLock::new(|| Mutex::new(HashMap::new()));

/// The validator of the schema `$ref` names, compiled once.
#[cfg(feature = "validate")]
fn validator_of(reference: String) -> Arc<Validator> {
    let mut compiled = COMPILED
        .lock()
        .expect("no validator compile panics while the cache is held");
    Arc::clone(compiled.entry(reference).or_insert_with_key(|reference| {
        Arc::new(compile(&json!({ "$ref": reference })).expect("a contract schema compiles"))
    }))
}

/// One line per way `value` breaks `validator`: the instance pointer and what is wrong. Empty when it conforms.
#[cfg(feature = "validate")]
pub fn problems_of(validator: &Validator, value: &Value) -> Vec<String> {
    validator
        .iter_errors(value)
        .map(|error| {
            let at = error.instance_path().to_string();
            format!("{} {error}", if at.is_empty() { "/" } else { &at })
        })
        .collect()
}

/// What breaks the contract schema `shape` in `value`: one line per violation, empty when it conforms.
#[cfg(feature = "validate")]
pub fn problems(shape: Shape, value: &Value) -> Vec<String> {
    problems_of(&validator_of(shape.id()), value)
}

/// What breaks the entry `def` of the `$defs` of `shape` in `value` (`envelope` `success`, `catalog` `operation`), or
/// `None` when the schema has no such entry.
#[cfg(feature = "validate")]
pub fn def_problems(shape: Shape, def: &str, value: &Value) -> Option<Vec<String>> {
    let schema: Value =
        serde_json::from_str(shape.text()).expect("an embedded contract schema is JSON");
    schema.get("$defs")?.get(def)?;
    Some(problems_of(
        &validator_of(format!("{}#/$defs/{def}", shape.id())),
        value,
    ))
}

#[cfg(all(test, feature = "validate"))]
mod tests {
    use serde_json::json;

    use super::{Shape, def_problems, problems};

    #[test]
    fn every_contract_schema_compiles_and_names_its_id() {
        for shape in Shape::ALL {
            let schema: serde_json::Value = serde_json::from_str(shape.text()).expect("JSON");
            assert_eq!(schema["$id"], json!(shape.id()), "{}", shape.stem());
            // A value of the wrong kind is refused, so the validator was built.
            assert!(
                !problems(shape, &json!(null)).is_empty(),
                "{}",
                shape.stem()
            );
        }
    }

    #[test]
    fn an_envelope_of_atip_2_validates_and_one_of_atip_1_does_not() {
        let meta = json!({"operation": "members.get", "contract": "atip/2", "contractVersion": "2.0",
            "schemaVersion": "1.0", "tool": "acme", "toolVersion": "1.0.0"});
        assert_eq!(
            problems(
                Shape::Envelope,
                &json!({"ok": true, "data": {}, "meta": meta})
            ),
            Vec::<String>::new()
        );
        let mut old = meta.clone();
        old["command"] = json!("members get");
        assert!(
            !problems(
                Shape::Envelope,
                &json!({"ok": true, "data": {}, "meta": old})
            )
            .is_empty()
        );
        assert!(
            def_problems(
                Shape::Envelope,
                "success",
                &json!({"ok": true, "data": 1, "meta": meta})
            )
            .is_some_and(|problems| problems.is_empty())
        );
        assert!(def_problems(Shape::Envelope, "nothing", &json!({})).is_none());
    }
}

/// How the drift tests of the wire types compare a type with its schema. Each test sits in the module of its types and
/// builds them field by field, so that a new field or variant stops compilation until it is listed.
#[cfg(all(test, feature = "validate"))]
pub(crate) mod drift {
    use std::collections::BTreeSet;

    use serde::Serialize;
    use serde_json::{Value, json};

    use super::{Shape, compile, problems_of};

    /// The variants of an enum, each listed once: a variant that is not listed here does not compile.
    macro_rules! variants {
        ($type:ident: $($variant:ident)+) => {{
            let _: fn($type) = |variant| match variant {
                $($type::$variant)|+ => {}
            };
            [$($type::$variant),+]
        }};
    }
    pub(crate) use variants;

    /// The `$ref` of the schema at `pointer` of `shape` (`""` for the whole file).
    fn reference(shape: Shape, pointer: &str) -> Value {
        json!({ "$ref": format!("{}#{pointer}", shape.id()) })
    }

    /// The schema at `pointer` of `shape`, as the file writes it.
    fn node(shape: Shape, pointer: &str) -> Value {
        let file: Value =
            serde_json::from_str(shape.text()).expect("an embedded contract schema is JSON");
        file.pointer(pointer)
            .unwrap_or_else(|| panic!("{} has nothing at {pointer}", shape.stem()))
            .clone()
    }

    /// The names of the members a document writes, extension members (`x-`) aside.
    fn members(document: &Value) -> BTreeSet<&str> {
        document
            .as_object()
            .expect("a document of this type is an object")
            .keys()
            .map(String::as_str)
            .filter(|name| !name.starts_with("x-"))
            .collect()
    }

    /// Compares the type `name` with the object schema at `pointer` of `shape`; see [`holds_schema`].
    #[track_caller]
    pub(crate) fn holds<T: Serialize + ?Sized>(
        name: &str,
        (shape, pointer): (Shape, &str),
        full: &T,
        empty: &T,
        never: &[&str],
    ) {
        holds_schema(
            name,
            &node(shape, pointer),
            &reference(shape, pointer),
            full,
            empty,
            never,
        );
    }

    /// Compares the type `name` with the object schema `node`, which `schema` validates.
    ///
    /// `full` sets every member: it validates, and it writes every property of the schema but the ones of `never`, which
    /// the type leaves out at their default. `empty` holds every required member at its empty, false, default or null
    /// value: it writes the required members and no other, none of them of a JSON type the schema refuses.
    #[track_caller]
    pub(crate) fn holds_schema<T: Serialize + ?Sized>(
        name: &str,
        node: &Value,
        schema: &Value,
        full: &T,
        empty: &T,
        never: &[&str],
    ) {
        let validator = compile(schema).expect("a contract schema compiles");
        let properties: BTreeSet<&str> = node["properties"]
            .as_object()
            .expect("the schema names its members")
            .keys()
            .map(String::as_str)
            .collect();
        let required: BTreeSet<&str> = node["required"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(Value::as_str)
            .collect();

        let full = serde_json::to_value(full).expect("the type serializes");
        let written = members(&full);
        for member in &properties {
            assert!(
                written.contains(member) != never.contains(member),
                "{name}: the schema has `{member}`, which the type {}",
                if never.contains(member) {
                    "writes although the test says it never does"
                } else {
                    "does not write"
                }
            );
        }
        for member in &written {
            assert!(
                properties.contains(member),
                "{name}: the type writes `{member}`, which the schema does not have"
            );
        }
        assert_eq!(
            problems_of(&validator, &full),
            Vec::<String>::new(),
            "{name}: {full}"
        );

        let empty = serde_json::to_value(empty).expect("the type serializes");
        let written = members(&empty);
        for member in &required {
            assert!(
                written.contains(member),
                "{name}: the schema requires `{member}`, which the type leaves out when it is empty"
            );
        }
        for member in &written {
            assert!(
                required.contains(member),
                "{name}: the type writes `{member}` when it is empty, which the schema does not require"
            );
        }
        let mistyped: Vec<String> = validator
            .iter_errors(&empty)
            .filter(|error| error.schema_path().to_string().ends_with("/type"))
            .map(|error| format!("{} {error}", error.instance_path()))
            .collect();
        assert_eq!(mistyped, Vec::<String>::new(), "{name}: {empty}");
    }

    /// The variants of the type `name` are the values the schemas at `pointers` of `shape` list, by `enum` or `const`.
    #[track_caller]
    pub(crate) fn lists<T: Serialize>(name: &str, shape: Shape, pointers: &[&str], variants: &[T]) {
        let mut listed = BTreeSet::new();
        for pointer in pointers {
            let node = node(shape, pointer);
            let values = node["enum"]
                .as_array()
                .cloned()
                .unwrap_or_else(|| vec![node["const"].clone()]);
            listed.extend(values.iter().map(Value::to_string));
        }
        let written: BTreeSet<String> = variants
            .iter()
            .map(|variant| {
                serde_json::to_value(variant)
                    .expect("a variant serializes")
                    .to_string()
            })
            .collect();
        for value in &listed {
            assert!(
                written.contains(value),
                "{name}: the schema lists {value}, which no variant writes"
            );
        }
        for value in &written {
            assert!(
                listed.contains(value),
                "{name}: a variant writes {value}, which the schema does not list"
            );
        }
    }

    /// The alternatives of the `oneOf` at `pointer` of `shape` are the references `variants`, one for each variant of
    /// the type `name`.
    #[track_caller]
    pub(crate) fn chooses(name: &str, shape: Shape, pointer: &str, variants: &[&str]) {
        let node = node(shape, pointer);
        let listed: BTreeSet<&str> = node["oneOf"]
            .as_array()
            .expect("the schema has alternatives")
            .iter()
            .filter_map(|one| one["$ref"].as_str())
            .collect();
        assert_eq!(
            listed,
            variants.iter().copied().collect::<BTreeSet<_>>(),
            "{name}: the alternatives of the schema and the variants of the type"
        );
    }

    /// `document` validates against the schema at `pointer` of `shape`.
    #[track_caller]
    pub(crate) fn validates<T: Serialize>(shape: Shape, pointer: &str, document: &T) {
        let validator = compile(&reference(shape, pointer)).expect("a contract schema compiles");
        let value = serde_json::to_value(document).expect("the type serializes");
        assert_eq!(
            problems_of(&validator, &value),
            Vec::<String>::new(),
            "{value}"
        );
    }
}
