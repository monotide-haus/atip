//! The catalog a tool serves: ATIP-0022 7, the collections and R1–R5 (ATIP-0018 1), the query registries (ATIP-0031 and ATIP-0032), the domains
//! (ATIP-0020), the `fields` of an output (ATIP-0029 and ATIP-0030), the `schemas` answers (ATIP-0022 6.1) and the registries (ATIP-0002, ATIP-0003).

mod arguments;
mod collections;
mod defaults;
mod fields;
mod registry;
mod schemas;

use std::collections::BTreeSet;

use arguments::{argument_problems, shared_differences, value_name};
use collections::{collection_problems, query_registry_problems};
use defaults::default_problems;
use fields::fields_problems;
use registry::registry_problems;
use schemas::schemas_problems;
use serde_json::{Map, Value};

use super::bad;
use super::input::{PARENT_VERB, collection_action_verbs, input_problems};
use super::json::{has, list, same, text, texts};
use super::validator::rejection;
use crate::catalog::{
    Catalog, cut_node, implied_codes, name_of_ref, reserved_argument, value_schema, value_type_of,
};
use crate::condition::{Condition, condition_of, core_code};
use crate::id;

pub(crate) use fields::resolve_path;

const OP_TWICE: &str = "cat.operation-twice";
const SCHEMA_MISSING: &str = "cat.schema-missing";

const NO_DOCUMENT: &str = "cat.operation-without-document";
const NO_ENTRY: &str = "cat.document-without-entry";
const ENTRY_DIFFERS: &str = "cat.entry-differs";
const COLLECTION_UNDECLARED: &str = "cat.collection-undeclared";

const R2: &str = "cat.r2-id-verb";

const PARENT_ARGUMENT: &str = "cat.parent-argument";
const SINGLETON_VERB: &str = "cat.singleton-verb";

const VERB_ID: &str = "cat.verb-id";
const DELETE_ARGUMENTS: &str = "cat.delete-arguments";
const DRY_RUN: &str = "cat.dry-run";

const LIST_OUTPUT: &str = "cat.list-output";
const ITEM_SCHEMA: &str = "cat.item-schema";

const QUERY_ARGUMENTS: &str = "cat.query-arguments";

const ARG_TWICE: &str = "cat.argument-twice";
const ARG_UNKNOWN: &str = "cat.argument-unknown-reference";
const ARG_FIELDS: &str = "cat.fields-listed-and-implied";
const ARG_SHARED: &str = "cat.argument-shared-and-full";
const ARG_TYPE: &str = "cat.argument-type-differs";
const ARG_UNUSED: &str = "cat.shared-argument-unused";

const CLI_POSITION: &str = "cat.cli-position-gap";
const CLI_SHORT: &str = "cat.cli-short-twice";
const CLI_MEMBER: &str = "cat.cli-member-on-other-binding";

const IDEMPOTENCY: &str = "cat.idempotency";
const IDEMPOTENCY_RECONCILE: &str = "cat.idempotency-required-code";
const ASYNC: &str = "cat.async";
const ASYNC_ARGUMENTS: &str = "cat.async-monitor-arguments";
const COMMIT: &str = "cat.commit-digest-pair";
const CURSOR: &str = "cat.cursor-without-limit";
const LIST_PAGING: &str = "cat.list-without-paging";
const BATCH: &str = "cat.batch";
const OUTPUTS: &str = "cat.outputs";
const OUTPUTS_TOLD: &str = "cat.outputs-not-told-apart";
const ERROR_IMPLIED: &str = "cat.implied-code-listed";
const ERROR_UNREGISTERED: &str = "cat.code-unregistered";
const CONSTRAINT_NAME: &str = "cat.constraint-names-unknown";
const CONSTRAINT_TWICE: &str = "cat.constraint-twice";
const CONSTRAINT_CODE: &str = "cat.constraint-code-unlisted";
const CONSTRAINT_IN: &str = "cat.constraint-in";
const VALIDATOR: &str = "cat.validator";
const EXAMPLE: &str = "cat.example-invalid";
const NO_SCHEMAS: &str = "cat.schemas-missing";

/// The keywords outside the subset the checker reads (no conditional, unevaluated or dependent schemas).
pub(crate) const FORBIDDEN_KEYWORDS: [&str; 8] = [
    "if",
    "then",
    "else",
    "unevaluatedProperties",
    "unevaluatedItems",
    "dependentRequired",
    "dependentSchemas",
    "dependencies",
];

/// What an operation's own argument means for ATIP-0027 1.3: its value type (a `cli.count` integer is a kind of its own), where
/// the name holds one meaning and the `--help` placeholder that tells two meanings apart across collections.
struct Meaning<'c> {
    name: String,
    kind: String,
    /// A `boolean` or `cli.count` argument: its name holds one meaning tool-wide.
    tool_wide: bool,
    /// The collection, none for a root operation.
    collection: Option<&'c str>,
    value_name: Value,
    operation: &'c str,
}

impl<'c> Meaning<'c> {
    fn of(argument: &Value, collection: Option<&'c str>, operation: &'c str) -> Self {
        let value_type = value_type_of(argument);
        let count = argument["cli"]["count"] == true;
        Meaning {
            name: text(&argument["name"]).into_owned(),
            kind: if count {
                format!("{value_type} with cli.count")
            } else {
                value_type.to_string()
            },
            tool_wide: value_type == "boolean" || count,
            collection,
            value_name: value_name(argument),
            operation,
        }
    }

    /// Whether two arguments of one name mean different things where ATIP-0027 1.3 lets the name hold one meaning only: tool-wide
    /// when either is a `boolean` or `cli.count` argument, within a collection (or across root operations) otherwise, and on the CLI
    /// across collections when they show the same value name.
    fn clashes(&self, other: &Meaning, cli: bool) -> bool {
        self.name == other.name
            && self.kind != other.kind
            && (self.tool_wide
                || other.tool_wide
                || self.collection == other.collection
                || (cli && self.value_name == other.value_name))
    }
}

/// Every rule of the registry `catalog-rules` and the binding rules over the catalog a tool serves: one line per problem, empty when the
/// catalog is right.
#[expect(
    clippy::too_many_lines,
    reason = "one pass over the rules of the registry `catalog-rules` in the order check.ts reports them"
)]
pub fn catalog_problems(catalog: &Catalog) -> Vec<String> {
    let mut out = Vec::new();
    default_problems(catalog, &mut out);
    let tree = &catalog.tree;
    let entries = catalog.entries();
    let ids: Vec<String> = catalog
        .operation_ids()
        .into_iter()
        .map(str::to_string)
        .collect();
    let tree_arguments: Vec<String> = list(&tree["arguments"])
        .iter()
        .filter(|argument| argument.is_object())
        .map(|argument| text(&argument["name"]).into_owned())
        .collect();
    let distinct: BTreeSet<&String> = ids.iter().collect();
    if distinct.len() != ids.len() {
        out.push(bad(OP_TWICE, "an operation appears twice in the tree"));
    }
    if !ids.iter().any(|id| id == "schema") {
        out.push(bad(SCHEMA_MISSING, "the tree lists no `schema` operation"));
    }
    if list(&tree["collections"]).is_empty() && ids.iter().any(|id| id::split(id).0.is_some()) {
        out.push(bad(
            COLLECTION_UNDECLARED,
            "the tree declares no collection although operations belong to one",
        ));
    }
    collection_problems(catalog, &mut out);
    for (name, collection) in &catalog.collections {
        query_registry_problems(catalog, name, collection, &mut out);
    }
    for id in &ids {
        let Some(operation) = catalog.operations.get(id) else {
            out.push(bad(
                NO_DOCUMENT,
                format!("{id} is in the tree and has no operation document"),
            ));
            continue;
        };
        let entry = entries
            .iter()
            .find(|entry| entry["operation"] == id.as_str())
            .unwrap_or(&Value::Null);
        if operation["summary"] != entry["summary"]
            || operation["effect"] != entry["effect"]
            || operation["on"] != entry["on"]
        {
            out.push(bad(ENTRY_DIFFERS, format!("{id}: the tree entry says another summary, effect or on than the operation document")));
        }
    }
    for id in catalog.operations.keys() {
        if !ids.contains(id) {
            out.push(bad(
                NO_ENTRY,
                format!("{id} has an operation document and is not in the tree"),
            ));
        }
    }
    for argument in list(&tree["arguments"]) {
        argument_problems(
            catalog,
            argument,
            &format!("tree argument {}", text(&argument["name"])),
            &mut out,
            None,
        );
    }
    let mut used: BTreeSet<String> = BTreeSet::new();
    let mut meanings: Vec<Meaning> = Vec::new();
    let cli = catalog.binding() == "cli";
    for id in &ids {
        let Some(operation) = catalog.operations.get(id) else {
            continue;
        };
        let answer = catalog.schemas.get(id);
        let at = id.as_str();
        let (collection, verb) = id::split(id);
        let owner = collection.and_then(|name| catalog.collections.get(name));
        let arguments = catalog.full_arguments(operation);
        let names: Vec<String> = arguments
            .iter()
            .map(|argument| text(&argument["name"]).into_owned())
            .collect();
        let has_name = |name: &str| names.iter().any(|held| held == name);
        let mut shared_and_full = false;
        for argument in list(&operation["arguments"]) {
            if let Some(named) = argument.as_str() {
                used.insert(named.to_string());
                let reserved = reserved_argument(named).is_some();
                if !tree_arguments.iter().any(|shared| shared == named) && !reserved {
                    out.push(bad(ARG_UNKNOWN, format!("{at}: argument {named} is neither a shared argument of the tree nor a reserved one (ATIP-0022 7 rule 15)")));
                }
                if named == "fields"
                    && list(&operation["outputs"])
                        .iter()
                        .any(|output| output.is_object() && has(output, "fields"))
                {
                    out.push(bad(ARG_FIELDS, format!("{at}: fields is implied by an output's fields and is not listed (ATIP-0022 7 rule 15)")));
                }
                if tree_arguments.iter().any(|shared| shared == named) && reserved {
                    out.push(bad(
                        ARG_SHARED,
                        format!("{at}: {named} names a shared and a reserved argument"),
                    ));
                }
            } else if argument.is_object() {
                let name = text(&argument["name"]).into_owned();
                if tree_arguments.contains(&name) {
                    // An operation may define a shared argument in full (ATIP-0019 5.1), so long as it does not also name it by a
                    // string (ATIP-0022 7 rule 15) and keeps what ATIP-0027 1.3 fixes: the value type, `repeatable`, the `domain`,
                    // `cli.valueName` and, of an enum, a subset of its values.
                    if list(&operation["arguments"])
                        .iter()
                        .any(|other| other.as_str() == Some(name.as_str()))
                    {
                        shared_and_full = true;
                        out.push(bad(
                            ARG_SHARED,
                            format!(
                                "{at}: argument {name} is named by a string and given in full (ATIP-0022 7 rule 15)"
                            ),
                        ));
                    }
                    if let Some(shared) = list(&tree["arguments"])
                        .iter()
                        .find(|shared| text(&shared["name"]) == name.as_str())
                    {
                        for difference in shared_differences(argument, shared) {
                            out.push(bad(
                                ARG_TYPE,
                                format!("{at}: argument {name} {difference} (ATIP-0027 1.3)"),
                            ));
                        }
                    }
                }
                if !tree_arguments.contains(&name) {
                    let meaning = Meaning::of(argument, collection, id);
                    if let Some(previous) = meanings
                        .iter()
                        .find(|previous| previous.clashes(&meaning, cli))
                    {
                        out.push(bad(
                            ARG_TYPE,
                            format!(
                                "{at}: argument {name} is {} here and {} in {} (ATIP-0027 1.3)",
                                meaning.kind, previous.kind, previous.operation
                            ),
                        ));
                    }
                    meanings.push(meaning);
                }
            }
        }
        let distinct_names: BTreeSet<&String> = names.iter().collect();
        if !shared_and_full && distinct_names.len() != names.len() {
            out.push(bad(
                ARG_TWICE,
                format!("{at}: an argument name is given twice (ATIP-0019 8 rule 9)"),
            ));
        }
        for argument in &arguments {
            argument_problems(
                catalog,
                argument,
                &format!("{at} argument {}", text(&argument["name"])),
                &mut out,
                Some(operation),
            );
        }
        let positions: Vec<f64> = arguments
            .iter()
            .filter_map(|argument| argument["cli"]["position"].as_f64())
            .collect();
        let mut sorted = positions.clone();
        sorted.sort_by(f64::total_cmp);
        if !positions.is_empty()
            && sorted
                .iter()
                .enumerate()
                .any(|(index, position)| *position != index as f64)
        {
            out.push(bad(
                CLI_POSITION,
                format!("{at}: operand positions are not 0, 1, 2, … (CLI binding)"),
            ));
        }
        let shorts: Vec<&str> = arguments
            .iter()
            .filter_map(|argument| argument["cli"]["short"].as_str())
            .collect();
        let distinct_shorts: BTreeSet<&&str> = shorts.iter().collect();
        if distinct_shorts.len() != shorts.len() {
            out.push(bad(
                CLI_SHORT,
                format!("{at}: a short letter is used twice"),
            ));
        }

        // Collections, verbs, identifiers.
        if let Some(owner) = owner {
            let item = catalog.is_item_operation(operation);
            let required = |name: &str| {
                arguments
                    .iter()
                    .any(|argument| argument["name"] == name && argument["required"] == true)
            };
            if item && !required("id") {
                out.push(bad(
                    VERB_ID,
                    format!("{at}: an operation on an item takes id, required"),
                ));
            }
            if owner["parent"].is_string() && !required("parent") {
                out.push(bad(
                    PARENT_ARGUMENT,
                    format!(
                        "{at}: an operation of a collection with a parent takes parent, required"
                    ),
                ));
            }
            if owner["singleton"] == true && has_name("id") {
                out.push(bad(
                    SINGLETON_VERB,
                    format!("{at}: a singleton's operations take no id"),
                ));
            }
            if verb == "delete" {
                for name in &names {
                    if !matches!(
                        name.as_str(),
                        "id" | "parent" | "commit" | "planDigest" | "idempotencyKey"
                    ) {
                        out.push(bad(DELETE_ARGUMENTS, format!("{at}: delete takes only id, parent, commit, planDigest and idempotencyKey, not {name}")));
                    }
                }
            }
            let query = owner["query"].is_object();
            let relations = !list(&owner["query"]["relations"]).is_empty();
            if verb == "list" && !has_name("cursor") {
                out.push(bad(
                    LIST_PAGING,
                    format!("{at}: a list takes a cursor, with its limit (ATIP-0028 1.1)"),
                ));
            }
            if verb == "list" && query && !(has_name("where") && has_name("sort")) {
                out.push(bad(
                    QUERY_ARGUMENTS,
                    format!("{at}: a list of a collection with query takes where and sort"),
                ));
            }
            if matches!(verb, "list" | "get") && query && relations && !has_name("include") {
                out.push(bad(
                    QUERY_ARGUMENTS,
                    format!("{at}: {verb} of a collection with relations takes include"),
                ));
            }
            if !query && (has_name("where") || has_name("sort") || has_name("include")) {
                out.push(bad(
                    QUERY_ARGUMENTS,
                    format!(
                        "{at}: where, sort and include need a query registry on the collection"
                    ),
                ));
            }
            if query && has_name("include") && !relations {
                out.push(bad(
                    QUERY_ARGUMENTS,
                    format!("{at}: include needs query.relations"),
                ));
            }
            if let (Some(item_ref), Some(answer)) = (owner["item"].as_str(), answer) {
                let empty = Map::new();
                let schemas = answer["schemas"].as_object().unwrap_or(&empty);
                let refs: Vec<String> = list(&operation["outputs"])
                    .iter()
                    .filter(|output| output.is_object() && output["batch"] != true)
                    .map(|output| name_of_ref(&text(&output["schemaRef"])).to_string())
                    .collect();
                if verb == "list" {
                    let root = refs
                        .first()
                        .and_then(|name| cut_node(schemas, schemas.get(name)));
                    let items = root.and_then(|root| root["properties"].get("items"));
                    let fits = root.is_some_and(|root| {
                        list(&root["required"]).iter().any(|name| name == "items")
                    }) && items.is_some_and(|items| {
                        items["type"] == "array"
                            && items["items"].is_object()
                            && items["items"]["$ref"] == item_ref
                    });
                    if !fits {
                        out.push(bad(LIST_OUTPUT, format!("{at}: a list output is an object requiring items, an array of {item_ref}")));
                    }
                }
                if verb == "get"
                    && !refs
                        .iter()
                        .any(|name| format!("#/schemas/{name}") == item_ref)
                {
                    out.push(bad(
                        ITEM_SCHEMA,
                        format!("{at}: get answers the item {item_ref}"),
                    ));
                }
            }
        }
        if (verb == "dryRun" || has_name("dryRun"))
            && (operation["effect"] != "write" || verb == "delete")
        {
            out.push(bad(DRY_RUN, format!("{at}: dryRun is declared only on a write operation that has a body, never on delete")));
        }

        // Effect, idempotency, async.
        let effect = &operation["effect"];
        if effect == "read" && has(operation, "idempotency") {
            out.push(bad(
                IDEMPOTENCY,
                format!("{at}: a read operation has no idempotency (ATIP-0008 4 rule 6)"),
            ));
        }
        if effect != "read" && !has(operation, "idempotency") {
            out.push(bad(
                IDEMPOTENCY,
                format!(
                    "{at}: a {} operation declares idempotency (ATIP-0008 4 rule 6)",
                    text(effect)
                ),
            ));
        }
        if verb == "delete" && operation["idempotency"] == "appends" {
            out.push(bad(IDEMPOTENCY, format!("{at}: a delete is never appends")));
        }
        if has_name("idempotencyKey")
            && operation["idempotency"] != "replay-safe"
            && !list(&operation["errors"]).iter().any(|code| {
                let code = text(code);
                core_code(&code).is_none() && condition_of(&code) == Some(Condition::Required)
            })
        {
            out.push(bad(
                IDEMPOTENCY_RECONCILE,
                format!("{at}: an operation with idempotencyKey that is not replay-safe lists a code of its own whose condition is REQUIRED for a repeat it cannot reconcile (ATIP-0043 1 step 5)"),
            ));
        }
        if let Some(asynchronous) = operation.get("async") {
            let monitor = if asynchronous.is_object() {
                text(&asynchronous["monitor"]).into_owned()
            } else {
                String::new()
            };
            match catalog.operations.get(&monitor) {
                None => out.push(bad(ASYNC, format!("{at}: async.monitor {monitor} is not an operation of the catalog (ATIP-0008 4 rule 6)"))),
                Some(target) => {
                    if target["effect"] != "read" {
                        out.push(bad(ASYNC, format!("{at}: async.monitor {monitor} is not a read operation")));
                    }
                    let monitor_names: Vec<String> = catalog.full_arguments(target).iter().map(|argument| text(&argument["name"]).into_owned()).collect();
                    if !monitor_names.iter().any(|name| name == "wait") || !monitor_names.iter().any(|name| name == "timeout") {
                        out.push(bad(ASYNC, format!("{at}: async.monitor {monitor} offers no wait and timeout")));
                    }
                    let demanded: Vec<String> = catalog
                        .full_arguments(target)
                        .iter()
                        .filter(|argument| argument["required"] == true && argument["name"] != "id")
                        .map(|argument| text(&argument["name"]).into_owned())
                        .collect();
                    if !demanded.is_empty() {
                        out.push(bad(
                            ASYNC_ARGUMENTS,
                            format!("{at}: async.monitor {monitor} requires {}; a monitor is called with the work's id alone (ATIP-0044 1.1)", demanded.join(", ")),
                        ));
                    }
                }
            }
            if effect == "read" {
                out.push(bad(
                    ASYNC,
                    format!("{at}: a read operation does not start work"),
                ));
            }
        }
        // an MCP server that knows the party may leave the digest out where plans are remembered (ATIP-0041 1.7)
        let unnamed = catalog.binding() == "mcp"
            && operation["planMemory"].is_object()
            && !has_name("planDigest");
        if effect == "destructive" && !(has_name("commit") && (has_name("planDigest") || unnamed)) {
            out.push(bad(
                COMMIT,
                format!("{at}: a destructive operation takes commit and planDigest (ATIP-0041 1)"),
            ));
        }
        if has_name("commit") != has_name("planDigest") && !unnamed {
            out.push(bad(
                COMMIT,
                format!("{at}: commit and planDigest come together"),
            ));
        }
        let memory = &operation["planMemory"];
        if memory.is_object() {
            if effect != "destructive" {
                out.push(bad(
                    COMMIT,
                    format!("{at}: planMemory is declared only by a destructive operation (ATIP-0041 1.6)"),
                ));
            }
            if list(&operation["constraints"]).iter().any(|constraint| {
                constraint["rule"] == "requires"
                    && constraint["if"]["name"] == "commit"
                    && texts(&constraint["require"])
                        .iter()
                        .any(|name| name == "planDigest")
            }) {
                out.push(bad(
                    COMMIT,
                    format!(
                        "{at}: with planMemory commit does not require planDigest (ATIP-0041 1.3)"
                    ),
                ));
            }
            match (catalog.binding() == "cli", has(memory, "directory")) {
                (true, false) => out.push(bad(
                    COMMIT,
                    format!("{at}: planMemory on the CLI names its directory (ATIP-0022 5.1)"),
                )),
                (false, true) => out.push(bad(
                    CLI_MEMBER,
                    format!("{at}: planMemory.directory is a CLI fact (ATIP-0025 2.1)"),
                )),
                _ => {}
            }
        }
        if has_name("cursor") && !has_name("limit") {
            out.push(bad(CURSOR, format!("{at}: cursor without limit")));
        }

        // The CLI-only members.
        let input = &operation["input"];
        if input["batch"] == true {
            if catalog.binding() != "cli" {
                out.push(bad(
                    BATCH,
                    format!(
                        "{at}: a batch is a CLI feature; a catalog served by {} has none",
                        catalog.binding()
                    ),
                ));
            }
            if !has(input, "maxItems") {
                out.push(bad(BATCH, format!("{at}: a batch declares input.maxItems")));
            }
            if effect == "destructive" {
                out.push(bad(
                    BATCH,
                    format!("{at}: a destructive operation takes no batch"),
                ));
            }
        } else if has(input, "maxItems") {
            out.push(bad(
                BATCH,
                format!("{at}: input.maxItems without input.batch"),
            ));
        }
        let outputs: Vec<&Value> = list(&operation["outputs"])
            .iter()
            .filter(|output| output.is_object())
            .collect();
        if catalog.binding() != "cli" && outputs.iter().any(|output| output["kind"] == "artifact") {
            out.push(bad(
                CLI_MEMBER,
                format!("{at}: an artifact output is a CLI text-mode fact (ATIP-0025 4 rule 16)"),
            ));
        }
        if outputs.iter().any(|output| output["batch"] == true) != (input["batch"] == true) {
            out.push(bad(
                BATCH,
                format!("{at}: an output has batch: true exactly when input.batch is true"),
            ));
        }

        // Outputs.
        let refs: Vec<String> = outputs
            .iter()
            .map(|output| text(&output["schemaRef"]).into_owned())
            .collect();
        let distinct_refs: BTreeSet<&String> = refs.iter().collect();
        if distinct_refs.len() != refs.len() {
            out.push(bad(
                OUTPUTS,
                format!("{at}: two outputs share a schemaRef (ATIP-0022 7 rule 2)"),
            ));
        }
        if outputs
            .iter()
            .filter(|output| !has(output, "when") && output["batch"] != true)
            .count()
            > 1
        {
            out.push(bad(
                OUTPUTS_TOLD,
                format!(
                    "{at}: more than one output has neither when nor batch (ATIP-0022 7 rule 7)"
                ),
            ));
        }

        // Errors.
        let errors = texts(&operation["errors"]);
        let implied = implied_codes(operation, &arguments);
        let listed = |code: &str| errors.iter().any(|held| held == code) || implied.contains(&code);
        for code in &errors {
            if implied.contains(&code.as_str()) {
                out.push(bad(
                    ERROR_IMPLIED,
                    format!("{at}: {code} is implied and not listed (ATIP-0023 2 rule 5)"),
                ));
            }
            if !catalog
                .errors
                .iter()
                .any(|entry| entry["code"] == code.as_str())
            {
                out.push(bad(
                    ERROR_UNREGISTERED,
                    format!("{at}: {code} is not in the error registry"),
                ));
            }
        }
        for constraint in list(&operation["constraints"]) {
            let mut members: Vec<String> = texts(&constraint["names"]);
            members.extend(texts(&constraint["require"]));
            members.extend(texts(&constraint["forbid"]));
            if constraint["if"].is_object() {
                members.push(text(&constraint["if"]["name"]).into_owned());
            }
            for member in &members {
                if !has_name(member) {
                    out.push(bad(CONSTRAINT_NAME, format!("{at}: constraint names {member}, which is no argument (ATIP-0023 2 rule 5)")));
                }
            }
            if let Some(code) = constraint.get("code")
                && !listed(&text(code))
            {
                out.push(bad(
                    CONSTRAINT_CODE,
                    format!("{at}: constraint code {} is not in errors", text(code)),
                ));
            }
            if let Some(values) = constraint["if"]["in"].as_array() {
                let target = arguments
                    .iter()
                    .find(|argument| argument["name"] == constraint["if"]["name"]);
                if let Some(target) = target {
                    if value_type_of(target) == "boolean" {
                        out.push(bad(
                            CONSTRAINT_IN,
                            format!("{at}: a constraint's in is never on a boolean argument"),
                        ));
                    } else {
                        let element = value_schema(target);
                        for value in values {
                            if let Some(why) = rejection(&element, value) {
                                out.push(bad(
                                    CONSTRAINT_IN,
                                    format!(
                                        "{at}: in value {value} is not a value of {} ({why})",
                                        text(&target["name"])
                                    ),
                                ));
                            }
                        }
                    }
                }
            }
        }
        let relations = list(&operation["constraints"]);
        if relations
            .iter()
            .enumerate()
            .any(|(index, relation)| relations[..index].iter().any(|seen| same(seen, relation)))
        {
            out.push(bad(
                CONSTRAINT_TWICE,
                format!("{at}: a relation is stated twice (ATIP-0023 2 rule 5)"),
            ));
        }
        for validator in list(&operation["validators"]) {
            for name in texts(&validator["arguments"]) {
                if !has_name(&name) {
                    out.push(bad(
                        VALIDATOR,
                        format!(
                            "{at}: validator names {name}, which is no argument (ATIP-0023 2 rule 12)"
                        ),
                    ));
                }
            }
            let code = text(&validator["code"]);
            if !listed(&code) {
                out.push(bad(
                    VALIDATOR,
                    format!("{at}: validator code {code} is not in errors (ATIP-0023 2 rule 12)"),
                ));
            }
            if catalog
                .errors
                .iter()
                .any(|entry| entry["code"] == validator["code"] && entry["refused"] != true)
            {
                out.push(bad(
                    VALIDATOR,
                    format!("{at}: validator code {code} is not a refusal (ATIP-0023 2 rule 12)"),
                ));
            }
        }

        // Examples.
        let scope = if owner.is_some() {
            collection_action_verbs(catalog, collection)
        } else {
            Vec::new()
        };
        for (index, example) in list(&operation["examples"]).iter().enumerate() {
            if !example.is_object() {
                continue;
            }
            if let Some(item) = example["id"].as_str().filter(|item| scope.contains(item)) {
                out.push(bad(R2, format!("{at}: example {index} has id {item}, the verb of an action on the collection (R2)")));
                continue;
            }
            if let Some(first) = input_problems(catalog, operation, example, &[]).first() {
                let (rule, rest) = first.split_once(": ").unwrap_or(("", first));
                out.push(bad(
                    if rule == PARENT_VERB { R2 } else { EXAMPLE },
                    format!("{at}: example {index}: {rest} (ATIP-0022 7 rule 11)"),
                ));
            }
        }
        for argument in &arguments {
            let name = &argument["name"];
            if let Some(default) = argument.get("default")
                && (name == "id" || name == "parent")
                && scope.contains(&text(default).as_ref())
            {
                out.push(bad(R2, format!("{at}: the default {} of {} is the verb of an action on the collection (R2)", text(default), text(name))));
            }
        }

        // The schemas answer.
        let Some(answer) = answer else {
            out.push(bad(NO_SCHEMAS, format!("{at}: no schemas answer")));
            continue;
        };
        schemas_problems(catalog, id, operation, answer, &mut out);
        let empty = Map::new();
        let schemas = answer["schemas"].as_object().unwrap_or(&empty);
        for output in &outputs {
            if output["fields"].is_object() {
                fields_problems(
                    catalog,
                    operation,
                    output,
                    schemas,
                    &format!("{at} fields"),
                    &mut out,
                );
            }
        }
    }
    for name in &tree_arguments {
        if !used.contains(name) {
            out.push(bad(
                ARG_UNUSED,
                format!("tree argument {name} is named by no operation (ATIP-0022 7 rule 15)"),
            ));
        }
    }
    registry_problems(catalog, &mut out);
    out
}
