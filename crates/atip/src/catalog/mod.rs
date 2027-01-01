//! A tool's catalog as its `schema` answers hold it, and every surface derived from it (ATIP-0019 3.1, ATIP-0025 2.1, ATIP-0022 6.1;
//! ATIP-0031 6 and ATIP-0032 3; ATIP-0037 1, ATIP-0052 1).
//!
//! [`Catalog`] holds the `data` of the tree, collection, operation, `schemas`, `errors` and `warnings` answers as JSON,
//! the form every binding serves them in, so one value serves a tool that builds its documents ([`crate::doc`]) and a
//! checker that reads them. From it:
//!
//! - [`Catalog::full_arguments`], [`derive_input`] and [`Catalog::operation_schemas`]: an operation's full argument
//!   set, its `Input` schema and the layered `Where*` and `Include` schemas of its collection's `query` registry;
//! - [`Catalog::project`]: the catalog a binding serves, from the CLI catalog (no `cli`, no batch, no artifact, no
//!   operation with a `path` argument where tool and caller share no file system);
//! - [`Catalog::schema_answer`]: what the `schema` operation answers for its arguments, `search` included;
//! - [`Catalog::route`], [`Catalog::methods`]: the HTTP route and methods an operation folds into;
//! - [`Catalog::openapi`]: the OpenAPI 3.2.1 document of `GET {base}/{surface}/openapi.json`.
//!
//! Each derivation is a pure function of the catalog, in catalog order, and agrees with `scripts/check.ts`.

mod answers;
mod arguments;
mod openapi;
mod paths;
mod reserved;
mod routes;
mod schemas;
mod views;

use std::collections::BTreeMap;

use serde_json::{Value, json};

use crate::condition::{Condition, condition_of};
use crate::domain::bounds_a_list;
use crate::id;
use crate::schema::{CONTRACT_VERSION, MINORS};

pub use answers::SchemaRefusal;
pub use arguments::{
    derive_input, is_default, is_repeatable, is_required, list, name_of, value_schema,
    value_type_of,
};
pub use openapi::{error_fragment, meta_fragment};
pub use paths::{PathSegment, cut_node, key_path_segment, path_segments, spell_path};
pub use reserved::{RESERVED_ARGUMENTS, ReservedArgument, implied_codes, reserved_argument};
pub use routes::{BODYLESS, METHOD_ORDER, RouteSegment};
pub(crate) use schemas::{LIST_KEYWORDS, MAP_KEYWORDS, SCHEMA_KEYWORDS};
pub use schemas::{
    name_of_ref, output_refs, project_operation, reach, schema_refs, walk_schemas, walk_schemas_mut,
};

/// The largest integer every JSON parser reads exactly, `2^53 − 1` (ATIP-0019 2).
pub const SAFE_INTEGER: i64 = 9_007_199_254_740_991;

/// The domain of `id` and `parent` (ATIP-0018 1.4): non-empty, of the RFC 3986 unreserved characters and `:` and `@`.
pub const ID_PATTERN: &str = "^[A-Za-z0-9._~:@-]+$";

/// The domain of `idempotencyKey` (ATIP-0019 4.1): 1 to 255 printable ASCII characters, no space, no control character.
pub const IDEMPOTENCY_KEY_PATTERN: &str = "^[!-~]{1,255}$";

/// A tool's catalog: the `data` of each of its `schema` answers, as JSON.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Catalog {
    pub tool: String,
    pub tool_version: String,
    /// The `tree` document.
    pub tree: Value,
    /// The `collection` documents, by name.
    pub collections: BTreeMap<String, Value>,
    /// The `operation` documents, by id.
    pub operations: BTreeMap<String, Value>,
    /// The `schemas` documents, by operation id.
    pub schemas: BTreeMap<String, Value>,
    /// The error registry's rows.
    pub errors: Vec<Value>,
    /// The warning registry's rows.
    pub warnings: Vec<Value>,
    /// Whether an MCP catalog is served over stdio, sharing a file system with its caller (ATIP-0025 2.1).
    pub stdio: bool,
    /// Whether the tool's MCP server gives idempotency keys itself (ATIP-0043 1 step 9), which makes the tool declare
    /// `2.1` on every binding. It declares only: the server is what leaves `idempotencyKey` out on MCP and gives the key.
    pub mcp_fills_keys: bool,
    /// Whether the catalog this one was projected from needs `2.1` ([`Catalog::needs_2_1`]). A tool declares one minor on
    /// every binding (ATIP-0004 2.4), and what needs `2.1` may be on a collection this binding does not serve.
    pub projected_from_2_1: bool,
    /// The ids `skills.list` lists, which the `guides` of a collection are held to (`collection.guide-unknown`); empty
    /// where they are not known. No `schema` answer holds them.
    pub guides: Vec<String>,
}

impl Catalog {
    /// An empty catalog of `tool` at `tool_version`; [`Catalog::insert`] adds its documents.
    pub fn new(tool: impl Into<String>, tool_version: impl Into<String>) -> Catalog {
        Catalog {
            tool: tool.into(),
            tool_version: tool_version.into(),
            ..Catalog::default()
        }
    }

    /// Adds the `data` of one `schema` answer by its `kind`: a tree (not a search answer, which carries `query`), a
    /// collection, an operation, a `schemas` document, or a registry. A document of the same kind and id replaces the
    /// one held; another kind is ignored.
    pub fn insert(&mut self, data: Value) {
        match data["kind"].as_str() {
            Some("tree") if data.get("query").is_none() => self.tree = data,
            Some("collection") => {
                let name = data["collection"].as_str().unwrap_or_default().to_string();
                self.collections.insert(name, data);
            }
            Some("operation") => {
                let id = data["operation"].as_str().unwrap_or_default().to_string();
                self.operations.insert(id, data);
            }
            Some("schemas") => {
                let id = data["operation"].as_str().unwrap_or_default().to_string();
                self.schemas.insert(id, data);
            }
            Some("errors") => self.errors = list(&data["errors"]).to_vec(),
            Some("warnings") => self.warnings = list(&data["warnings"]).to_vec(),
            _ => {}
        }
    }

    /// The catalog of the `schema` answer envelopes `answers` (`{ok, data, meta}`): the tool and its version from their
    /// `meta`, each `data` [inserted](Catalog::insert).
    pub fn from_answers<'a>(answers: impl IntoIterator<Item = &'a Value>) -> Catalog {
        let mut catalog = Catalog::default();
        for answer in answers {
            if !answer["data"].is_object() {
                continue;
            }
            if let Some(tool) = answer["meta"]["tool"].as_str() {
                catalog.tool = tool.to_string();
            }
            if let Some(version) = answer["meta"]["toolVersion"].as_str() {
                catalog.tool_version = version.to_string();
            }
            catalog.insert(answer["data"].clone());
        }
        catalog
    }

    /// The binding the tree declares.
    pub fn binding(&self) -> &str {
        self.tree["binding"].as_str().unwrap_or_default()
    }

    /// The level the tree declares.
    pub fn level(&self) -> &str {
        self.tree["level"].as_str().unwrap_or_default()
    }

    /// The surface segment the tree declares (`v1`).
    pub fn surface(&self) -> &str {
        self.tree["surface"].as_str().unwrap_or_default()
    }

    /// The operation entries of the tree, in its order.
    pub fn entries(&self) -> &[Value] {
        list(&self.tree["operations"])
    }

    /// The operation ids of the tree in its order.
    pub fn operation_ids(&self) -> Vec<&str> {
        self.entries()
            .iter()
            .filter_map(|entry| entry["operation"].as_str())
            .collect()
    }

    /// The collection names of the tree in its order.
    pub fn collection_names(&self) -> Vec<&str> {
        list(&self.tree["collections"])
            .iter()
            .filter_map(|collection| collection["collection"].as_str())
            .collect()
    }

    /// The ids valid where a request stopped (ATIP-0018 1.2): the operation ids of the collection `named` names (the
    /// collection itself, or the collection of an id), in tree order; otherwise the root operation ids in tree order
    /// followed by the collection names in tree order.
    pub fn expected_at(&self, named: Option<&str>) -> Vec<&str> {
        let collection = named.map(|named| id::split(named).0.unwrap_or(named));
        if let Some(document) = collection.and_then(|name| self.collections.get(name)) {
            return list(&document["operations"])
                .iter()
                .filter_map(|entry| entry["operation"].as_str())
                .collect();
        }
        let mut out: Vec<&str> = self
            .operation_ids()
            .into_iter()
            .filter(|id| id::split(id).0.is_none())
            .collect();
        out.extend(self.collection_names());
        out
    }

    /// The operation document of `id`.
    pub fn operation(&self, id: &str) -> Option<&Value> {
        self.operations.get(id)
    }

    /// The collection document an operation id belongs to.
    pub fn collection_of(&self, operation: &str) -> Option<&Value> {
        self.collections.get(id::split(operation).0?)
    }

    /// The `query` registry of the collection an operation id belongs to.
    pub fn query_of(&self, operation: &str) -> Option<&Value> {
        self.collection_of(operation)
            .and_then(|collection| collection.get("query"))
            .filter(|query| query.is_object())
    }

    /// Whether an operation acts on one item of a non-singleton collection: `get`, `update`, `delete`, or an action with
    /// `on: "item"` (ATIP-0018 1.5).
    pub fn is_item_operation(&self, operation: &Value) -> bool {
        let id = operation["operation"].as_str().unwrap_or_default();
        let Some(collection) = self.collection_of(id) else {
            return false;
        };
        if collection["singleton"] == json!(true) {
            return false;
        }
        matches!(id::split(id).1, "get" | "update" | "delete") || operation["on"] == json!("item")
    }

    /// The verbs of the actions with `on: "collection"` of the collection `name`: what an `id` (or, for its child, a
    /// `parent`) may never equal (ATIP-0018 1.3 R2).
    pub fn collection_action_verbs(&self, name: &str) -> Vec<&str> {
        self.collections
            .get(name)
            .map_or_else(Default::default, |collection| {
                list(&collection["operations"])
                    .iter()
                    .filter(|entry| entry["on"] == json!("collection"))
                    .filter_map(|entry| entry["operation"].as_str())
                    .map(|id| id::split(id).1)
                    .collect()
            })
    }

    /// The contract minor the tool of this catalog declares (ATIP-0004 2.4): `2.1` where what it declares needs it
    /// ([`Catalog::needs_2_1`]), the registry holds a `TIMEOUT` code, which is answered `503` (ATIP-0014 3), or the MCP
    /// server gives idempotency keys ([`Catalog::mcp_fills_keys`]), else [`CONTRACT_VERSION`]. A tool writes it into
    /// each [`Meta::contract_version`](crate::Meta).
    pub fn contract_version(&self) -> &'static str {
        if self.mcp_fills_keys
            || self.needs_2_1()
            || self
                .errors
                .iter()
                .any(|row| row["code"].as_str().and_then(condition_of) == Some(Condition::Timeout))
        {
            MINORS[1]
        } else {
            CONTRACT_VERSION
        }
    }

    /// Whether the tool of this catalog declares what only a tool of the minor `2.1` may, on this binding or on another:
    /// a remembered plan, groups, guides, declared verbs, a declared singular or a domain that bounds a list.
    pub fn needs_2_1(&self) -> bool {
        self.projected_from_2_1
            || self.remembers_plans()
            || self.declares_members_of_2_1()
            || self.bounds_lists()
    }

    /// Whether the domain of an argument, shared or an operation's own, states how many entries a list takes (`minItems`,
    /// `maxItems`, ATIP-0020 2), which only a tool of the minor `2.1` may.
    pub fn bounds_lists(&self) -> bool {
        self.operations
            .values()
            .chain([&self.tree])
            .flat_map(|document| list(&document["arguments"]))
            .any(|argument| bounds_a_list(&argument["domain"]))
    }

    /// Whether the tree declares `groups` or `verbs`, or a collection `guides`, `singular`, or a relation `defaultLimit`,
    /// in its summary of the tree or in its document, which only a tool of the minor `2.1` may.
    pub fn declares_members_of_2_1(&self) -> bool {
        let summaries = self.tree["collections"].as_array().into_iter().flatten();
        self.tree.get("groups").is_some()
            || self.tree.get("verbs").is_some()
            || summaries
                .chain(self.collections.values())
                .any(|collection| {
                    collection.get("guides").is_some()
                        || collection.get("singular").is_some()
                        || list(&collection["query"]["relations"])
                            .iter()
                            .any(|relation| relation.get("defaultLimit").is_some())
                })
    }

    /// Whether an operation remembers the plan it showed (`planMemory`, ATIP-0041 1.6), which only a tool of the minor
    /// `2.1` may declare.
    pub fn remembers_plans(&self) -> bool {
        self.operations
            .values()
            .any(|operation| operation["planMemory"].is_object())
    }

    /// The `meta.schemaVersion` of an answer of `operation` (ATIP-0001 1.7): the contract minor for `schema`, else the
    /// `schemaVersion` of the operation's first non-batch output (`1.0` when it has none or the operation is unknown, as
    /// before an operation resolves).
    pub fn schema_version(&self, operation: &str) -> &str {
        if operation == "schema" {
            return self.contract_version();
        }
        self.operation(operation)
            .and_then(|document| {
                list(&document["outputs"])
                    .iter()
                    .find(|output| output["batch"] != json!(true))
            })
            .and_then(|output| output["schemaVersion"].as_str())
            .unwrap_or("1.0")
    }

    /// The error registry's row of `code`.
    pub fn error_entry(&self, code: &str) -> Option<&Value> {
        self.errors
            .iter()
            .find(|entry| entry["code"] == json!(code))
    }
}
