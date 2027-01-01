//! Discovery and the checks of what a tool says of itself (ATIP-0018 1, ATIP-0022): unknown and missing operations, the tree, the
//! catalog against the rules of `atip::check`, the `schema` answers, statelessness, collections, examples, and the
//! `notRun` operations.

use std::collections::BTreeSet;

use serde_json::{Map, Value, json};

use atip::Catalog;
use atip::schema::Shape;

use super::{Ctx, Res, SchemaAnswer, plain, rank};
use crate::driver::{Request, State};
use crate::fixture::Registry;
use crate::progress;
use crate::report::{CheckResult, Detail};

fn arguments(value: Value) -> Map<String, Value> {
    value.as_object().cloned().unwrap_or_default()
}

/// The rows of a registry answer, when the tool answered one.
fn rows(answer: &crate::driver::Answer, member: &str) -> Option<Vec<Value>> {
    answer
        .succeeded()
        .then(|| {
            answer
                .data()
                .and_then(|data| data[member].as_array().cloned())
        })
        .flatten()
}

/// Reads what the tool says of itself: its tree (and the level it declares, the run's level when `from_tree`), its
/// registries, and in a deep run every collection, operation and `schemas` answer.
pub fn discover(ctx: &mut Ctx<'_>, from_tree: bool) -> Res<()> {
    let asked: Vec<Map<String, Value>> = vec![
        Map::new(),
        arguments(json!({"errors": true})),
        arguments(json!({"warnings": true})),
    ];
    let requests: Vec<Request> = asked
        .iter()
        .map(|args| plain(ctx, Request::new("schema", args.clone())))
        .collect();
    let mut answers = Vec::new();
    for request in &requests {
        answers.push(ctx.send(request)?);
    }
    let tree = &answers[0];
    let has_tree = tree.succeeded() && tree.data().is_some_and(|data| data["kind"] == "tree");
    if from_tree {
        ctx.level = if has_tree {
            rank(
                tree.data()
                    .and_then(|data| data["level"].as_str())
                    .unwrap_or_default(),
            )
        } else {
            0
        };
    }
    ctx.known.errors = rows(answers[1].newest(), "errors").or_else(|| match &ctx.fixture.registry {
        Registry::Listed(listed) => Some(
            listed
                .iter()
                .map(|row| {
                    let mut value = json!({"code": row.code, "refused": row.refused, "retryable": row.retryable});
                    if let Some(reasons) = &row.reasons {
                        value["reasons"] = reasons
                            .iter()
                            .map(|reason| json!({"reason": reason}))
                            .collect();
                    }
                    value
                })
                .collect(),
        ),
        _ => None,
    });
    ctx.known.warnings = rows(answers[2].newest(), "warnings")
        .map(|rows| {
            rows.iter()
                .filter_map(|row| row["code"].as_str().map(str::to_string))
                .collect()
        })
        .or_else(|| ctx.fixture.warnings.clone());
    let catalog = has_tree.then(|| {
        let mut catalog = Catalog::from_answers(
            answers
                .iter()
                .filter_map(|answer| answer.newest().envelope()),
        );
        // The MCP driver speaks stdio, where the server shares the caller's file system (ATIP-0025 2.1).
        catalog.stdio = ctx.binding == atip::Binding::Mcp;
        catalog
    });
    let mut found: Vec<SchemaAnswer> = asked.into_iter().zip(answers).collect();
    if let Some(mut catalog) = catalog {
        let deep = ctx.deep && (ctx.level >= 1 || ctx.asks_the_catalog());
        // a short tree (ATIP-0022 3.1) is completed from the collection documents, which a run that is not deep reads for
        // this alone
        if deep || is_short(ctx, &catalog) {
            let more = collection_requests(&catalog);
            found.extend(read_documents(ctx, &mut catalog, more)?);
            ctx.completed_tree = complete_tree(&mut catalog);
        }
        if deep {
            let mut more = Vec::new();
            for id in catalog.operation_ids() {
                more.push(arguments(json!({"operation": id})));
                more.push(arguments(json!({"operation": id, "schemas": true})));
            }
            found.extend(read_documents(ctx, &mut catalog, more)?);
        }
        ctx.set_catalog(&catalog);
        ctx.catalog = Some(catalog);
    }
    ctx.schema_answers = found;
    Ok(())
}

/// The `schema` requests for the collection documents of the tree.
fn collection_requests(catalog: &Catalog) -> Vec<Map<String, Value>> {
    catalog
        .collection_names()
        .into_iter()
        .map(|name| arguments(json!({"collection": name})))
        .collect()
}

/// Asks `schema` for each of `more`, adds the documents answered to `catalog` and returns the answers with their
/// arguments.
fn read_documents(
    ctx: &mut Ctx<'_>,
    catalog: &mut Catalog,
    more: Vec<Map<String, Value>>,
) -> Res<Vec<SchemaAnswer>> {
    if more.is_empty() {
        return Ok(Vec::new());
    }
    let requests: Vec<Request> = more
        .iter()
        .map(|args| Request::new("schema", args.clone()))
        .collect();
    let answers = ctx.send_many(&requests)?;
    for answer in &answers {
        let envelope = answer.newest().envelope();
        if let Some(envelope) = envelope.filter(|envelope| envelope["ok"] == true) {
            catalog.insert(envelope["data"].clone());
        }
    }
    Ok(more.into_iter().zip(answers).collect())
}

/// Whether the tree may leave out entries: on MCP, and where it carries `groups` (ATIP-0022 3.1).
fn may_be_short(ctx: &Ctx<'_>, catalog: &Catalog) -> bool {
    ctx.binding == atip::Binding::Mcp || catalog.tree.get("groups").is_some()
}

/// Whether the tree leaves out entries where it may.
fn is_short(ctx: &Ctx<'_>, catalog: &Catalog) -> bool {
    may_be_short(ctx, catalog) && leaves_out_a_collection(catalog)
}

/// Whether a collection of the tree has no entry in `operations`, as every one of a short tree.
fn leaves_out_a_collection(catalog: &Catalog) -> bool {
    let listed: BTreeSet<&str> = catalog
        .operation_ids()
        .into_iter()
        .filter_map(|id| atip::id::split(id).0)
        .collect();
    catalog
        .collection_names()
        .into_iter()
        .any(|name| !listed.contains(name))
}

/// Adds to the tree the entries of the collection documents that it leaves out, so that every check judges the whole
/// list: the root operations as the tree has them, then each collection's in the order of the collections and of its
/// document. What a tree may not leave out is added all the same, and its bare answer then differs from the catalog's
/// (`L1.schema-answers`). A tree that lists every entry of the documents is left as it is. Returns whether an entry
/// was added; how the operations of two collections, or of one and the root, interleave is then unknown.
fn complete_tree(catalog: &mut Catalog) -> bool {
    let documented: Vec<&Value> = catalog
        .collection_names()
        .into_iter()
        .filter_map(|name| catalog.collections.get(name))
        .filter_map(|document| document["operations"].as_array())
        .flatten()
        .collect();
    let listed: BTreeSet<&str> = catalog.operation_ids().into_iter().collect();
    if documented.iter().all(|entry| {
        entry["operation"]
            .as_str()
            .is_none_or(|id| listed.contains(id))
    }) {
        return false;
    }
    let (mut whole, mut rest): (Vec<Value>, Vec<Value>) =
        catalog.entries().iter().cloned().partition(|entry| {
            entry["operation"]
                .as_str()
                .is_some_and(|id| atip::id::split(id).0.is_none())
        });
    for entry in documented {
        let at = rest
            .iter()
            .position(|held| held["operation"] == entry["operation"]);
        whole.push(at.map_or_else(|| entry.clone(), |at| rest.remove(at)));
    }
    whole.append(&mut rest);
    catalog.tree["operations"] = Value::Array(whole);
    true
}

/// Lightweight discovery for `--static`: reads only the tree and each operation document (skipping
/// `errors`, `warnings`, `schemas: true`, and `collection` documents).
pub fn discover_static(ctx: &mut Ctx<'_>, from_tree: bool) -> Res<()> {
    let tree_req = plain(ctx, Request::new("schema", Map::new()));
    let tree = ctx.send(&tree_req)?;
    let has_tree = tree.succeeded() && tree.data().is_some_and(|data| data["kind"] == "tree");
    if from_tree {
        ctx.level = if has_tree {
            rank(
                tree.data()
                    .and_then(|data| data["level"].as_str())
                    .unwrap_or_default(),
            )
        } else {
            0
        };
    }
    if has_tree {
        let mut catalog = Catalog::from_answers(tree.envelope());
        catalog.stdio = ctx.binding == atip::Binding::Mcp;
        if is_short(ctx, &catalog) {
            let more = collection_requests(&catalog);
            read_documents(ctx, &mut catalog, more)?;
            ctx.completed_tree = complete_tree(&mut catalog);
        }
        if ctx.level >= 1 {
            let more = catalog
                .operation_ids()
                .into_iter()
                .map(|id| arguments(json!({"operation": id})))
                .collect();
            read_documents(ctx, &mut catalog, more)?;
        }
        ctx.set_catalog(&catalog);
        ctx.catalog = Some(catalog);
    }
    // the answer that says which minor the tool declares
    ctx.schema_answers = vec![(Map::new(), tree)];
    Ok(())
}

/// Loads a catalog directly from a checked-in ATIP self-description spec file
/// (`{"answers": [{"arguments": ..., "data": ...}, ...]}` as in `docs/atip.cli.json`)
/// without spawning the target tool.
pub fn load_spec(
    ctx: &mut Ctx<'_>,
    spec_path: &std::path::Path,
    from_tree: bool,
) -> Result<(), String> {
    let raw = std::fs::read_to_string(spec_path)
        .map_err(|err| format!("cannot read spec {}: {err}", spec_path.display()))?;
    let doc: Value = serde_json::from_str(&raw)
        .map_err(|err| format!("spec {} is not valid JSON: {err}", spec_path.display()))?;
    let entries = doc
        .get("answers")
        .and_then(Value::as_array)
        .ok_or_else(|| {
            format!(
                "spec {} must be an object with an \"answers\" array of schema answers (ATIP self-description format)",
                spec_path.display()
            )
        })?;
    let mut catalog = Catalog {
        stdio: ctx.binding == atip::Binding::Mcp,
        ..Catalog::default()
    };
    let mut has_tree = false;
    for entry in entries {
        let Some(data) = entry.get("data") else {
            continue;
        };
        if data["kind"] == "tree" {
            has_tree = true;
            if from_tree {
                ctx.level = rank(data["level"].as_str().unwrap_or_default());
            }
        }
        catalog.insert(data.clone());
    }
    if !has_tree {
        return Err(format!(
            "spec {} contains no tree schema answer",
            spec_path.display()
        ));
    }
    if may_be_short(ctx, &catalog) {
        ctx.completed_tree = complete_tree(&mut catalog);
    }
    ctx.set_catalog(&catalog);
    ctx.catalog = Some(catalog);
    Ok(())
}

/// The checks of this module, in the order of the report.
pub fn run(ctx: &mut Ctx<'_>) -> Res<()> {
    progress::check("L0.unknown-operation");
    unknown_operation(ctx)?;
    if ctx.begins("L0.bare") || ctx.begins("L1.bare") {
        bare(ctx)?;
    }
    if ctx.begins("L1.tree") {
        tree(ctx);
    }
    if ctx.begins("L1.catalog") {
        catalog(ctx);
    }
    names(ctx);
    if ctx.begins("L1.schema-answers") {
        schema_answers(ctx)?;
    }
    if ctx.begins("L1.no-state") {
        no_state(ctx)?;
    }
    if ctx.begins("L1.deterministic") {
        deterministic(ctx)?;
    }
    if ctx.begins("L1.collections") {
        collections(ctx)?;
    }
    if ctx.begins("L1.examples") {
        examples(ctx)?;
    }
    if ctx.begins("L1.not-run") {
        not_run(ctx)?;
    }
    Ok(())
}

/// The id of an operation no catalog has, in the grammar of ATIP-0018 1.1.
const UNKNOWN: &str = "nosuch-xyz";

/// `L0.unknown-operation`: an id outside the catalog is refused with `OPERATION_NOT_FOUND`, a non-empty `expected`, no
/// `meta.operation` and no `field`, `meta.schemaVersion` `1.0` (ATIP-0002 4.1, 1.1, ATIP-0001 1.5, 1.7). `L1.unknown-operation`:
/// `expected` lists the root ids of the tree (ATIP-0018 1.2, ATIP-0033 1.1).
fn unknown_operation(ctx: &mut Ctx<'_>) -> Res<()> {
    const ID: &str = "L0.unknown-operation";
    const TREE: &str = "L1.unknown-operation";
    let request = plain(ctx, Request::new(UNKNOWN, Map::new()).must_refuse());
    let answer = ctx.send(&request)?;
    let Some(envelope) = answer.envelope() else {
        ctx.fail_at(ID, &answer, "an unknown operation answered no envelope");
        return Ok(());
    };
    let mut problems = Vec::new();
    if answer.code() != Some("OPERATION_NOT_FOUND") {
        problems.push(format!(
            "answered {}, not OPERATION_NOT_FOUND",
            answer.outcome_words()
        ));
    }
    let want: Vec<&str> = ctx
        .catalog
        .as_ref()
        .map_or_default(|catalog| catalog.expected_at(Some(UNKNOWN)));
    let got: Vec<&str> = envelope["error"]["expected"]
        .as_array()
        .map_or_default(|items| items.iter().filter_map(Value::as_str).collect());
    if got.is_empty() {
        problems.push("error.expected does not list the operations and collections".to_string());
    } else if ctx.catalog.is_some() {
        if got != want {
            ctx.fail_at(
                TREE,
                &answer,
                format!("error.expected is {got:?}, not the ids valid at that position {want:?}: the root operations, then the collections (ATIP-0018 1.2)"),
            );
        }
        ctx.judged(TREE);
    }
    if envelope["meta"].get("operation").is_some() {
        problems.push("meta.operation is present though no operation resolved".to_string());
    }
    if envelope["error"].get("field").is_some() {
        problems.push("error.field is present though the id did not resolve".to_string());
    }
    if envelope["meta"]["schemaVersion"] != "1.0" {
        problems.push(format!(
            "meta.schemaVersion is {}, not 1.0 before an operation resolved",
            envelope["meta"]["schemaVersion"]
        ));
    }
    for problem in problems {
        ctx.fail_at(ID, &answer, problem);
    }
    ctx.judged(ID);
    Ok(())
}

/// `L0.bare`: a request that names no operation is refused with `OPERATION_REQUIRED` and a non-empty `expected`
/// (ATIP-0002 4.1). `L1.bare`: `expected` is the root entries of the tree (ATIP-0018 1.2, ATIP-0033 1.1).
fn bare(ctx: &mut Ctx<'_>) -> Res<()> {
    const ID: &str = "L0.bare";
    const TREE: &str = "L1.bare";
    let answer = ctx.send(&plain(ctx, Request::new("", Map::new())))?;
    if answer.code() != Some("OPERATION_REQUIRED") {
        ctx.fail_at(
            ID,
            &answer,
            format!(
                "a request with no operation answered {}, not OPERATION_REQUIRED",
                answer.outcome_words()
            ),
        );
    } else {
        let want: Vec<&str> = ctx
            .catalog
            .as_ref()
            .map_or_default(|catalog| catalog.expected_at(None));
        let got: Vec<&str> = answer.envelope().map_or_default(|envelope| {
            envelope["error"]["expected"]
                .as_array()
                .map_or_default(|items| items.iter().filter_map(Value::as_str).collect())
        });
        if got.is_empty() {
            ctx.fail_at(
                ID,
                &answer,
                "OPERATION_REQUIRED lists no operation in expected",
            );
        } else if ctx.catalog.is_some() {
            if got != want {
                ctx.fail_at(
                    TREE,
                    &answer,
                    format!("OPERATION_REQUIRED at the root lists {got:?} in expected, not the root entries {want:?}"),
                );
            }
            ctx.judged(TREE);
        }
    }
    Ok(())
}

/// `L1.tree`: `schema` with no arguments answers a valid `tree` of the run's binding at the claimed level or above, as
/// the operation `schema` with `meta.schemaVersion` the declared minor (ATIP-0022 1, 3.1, ATIP-0009 1.2).
fn tree(ctx: &mut Ctx<'_>) {
    const ID: &str = "L1.tree";
    let Some((_, answer)) = ctx.schema_answers.first().cloned() else {
        return;
    };
    let Some(envelope) = answer.envelope().filter(|envelope| envelope["ok"] == true) else {
        ctx.fail_at(
            ID,
            &answer,
            format!("schema answered {}, not the tree", answer.outcome_words()),
        );
        return;
    };
    if let Some(why) = atip::check::contract_problem(Shape::Catalog, envelope) {
        ctx.fail_at(ID, &answer, why);
    }
    let data = &envelope["data"];
    if data["kind"] != "tree" {
        ctx.fail_at(
            ID,
            &answer,
            format!("data.kind is {}, not tree", data["kind"]),
        );
        return;
    }
    let binding = ctx.binding.as_str();
    if data["binding"] != binding {
        ctx.fail_at(
            ID,
            &answer,
            format!("the tree's binding is {}, not {binding}", data["binding"]),
        );
    }
    let declared = rank(data["level"].as_str().unwrap_or_default());
    if data["level"].as_str().is_none() || declared < ctx.level {
        ctx.fail_at(
            ID,
            &answer,
            format!(
                "the tree declares level {}, below the claimed L{}",
                data["level"], ctx.level
            ),
        );
    } else if declared > ctx.level {
        ctx.note(
            ID,
            format!(
                "the tree declares L{declared}; only L{} was checked",
                ctx.level
            ),
        );
    }
    if envelope["meta"]["operation"] != "schema" {
        ctx.fail_at(ID, &answer, "meta.operation of a schema answer is schema");
    }
    let minor = ctx.minor();
    if envelope["meta"]["schemaVersion"] != minor {
        ctx.fail_at(
            ID,
            &answer,
            format!(
                "meta.schemaVersion of a schema answer is {}, not {minor}",
                envelope["meta"]["schemaVersion"]
            ),
        );
    }
}

/// `L1.catalog`: every `schema` answer is a valid catalog document, and the catalog they make has no problem of the rules
/// of `atip::check::catalog_problems` (ATIP-0022 7, ATIP-0033 5.2, ATIP-0036 2, ATIP-0047 3, the derived `Input`, examples, schemas, registries).
fn catalog(ctx: &mut Ctx<'_>) {
    const ID: &str = "L1.catalog";
    for (args, answer) in ctx.schema_answers.clone() {
        let Some(envelope) = answer.envelope().filter(|envelope| envelope["ok"] == true) else {
            ctx.fail_at(
                ID,
                &answer,
                format!(
                    "schema {} answered {}",
                    Value::Object(args),
                    answer.outcome_words()
                ),
            );
            continue;
        };
        if let Some(why) = atip::check::contract_problem(Shape::Catalog, envelope) {
            ctx.fail_at(
                ID,
                &answer,
                format!("schema {}: {why}", Value::Object(args)),
            );
        }
    }
    let Some(catalog) = &ctx.catalog else {
        return;
    };
    let later = catalog.needs_2_1();
    let mut problems = atip::check::catalog_problems(catalog);
    if ctx.minor() == "2.1" && catalog.contract_version() != "2.1" {
        for (name, collection) in &catalog.collections {
            for relation in collection["query"]["relations"]
                .as_array()
                .into_iter()
                .flatten()
            {
                if relation["many"] == true
                    && let Some(target) = relation["collection"].as_str()
                    && catalog.collections.contains_key(target)
                    && !catalog.operations.contains_key(&format!("{target}.list"))
                {
                    let rel = relation["name"].as_str().unwrap_or_default();
                    problems.push(format!(
                        "[cat.query-relation-target-list] collection {name} query relation {rel}: target collection {target} offers no {target}.list (ATIP-0032 2.1)"
                    ));
                }
            }
        }
    }
    for problem in problems {
        ctx.fail(ID, Detail::new("catalog", problem));
    }
    if later && ctx.minor() == atip::CONTRACT_VERSION {
        ctx.fail(
            ID,
            Detail::new(
                "catalog",
                "the catalog declares planMemory, tree.groups, tree.verbs, guides, singular, query.relations[].defaultLimit or a domain that bounds a list, of the minor 2.1, and the tool declares 2.0 (ATIP-0004 2.4)",
            ),
        );
    }
}

/// `L1.names`: the verbs of the operations of collections, the words `tree.verbs` declares and the names of the
/// collections (ATIP-0018 1.2 and 1.7, ATIP-0022 3.1). `L1.verb-shapes`: `search` and a transition have the shape of
/// ATIP-0018 1.5 and 1.6, a SHOULD. Both read the tree, so the interface mode and the static modes run them; the
/// arguments and the answers of a shape are judged where the operation documents are read.
pub fn names(ctx: &mut Ctx<'_>) {
    type Rule = fn(&Catalog) -> Vec<String>;
    let rules: [(&'static str, Rule); 2] = [
        ("L1.names", atip::names::problems),
        ("L1.verb-shapes", atip::names::shape_advice),
    ];
    for (id, problems) in rules {
        if !ctx.begins(id) {
            continue;
        }
        let Some(found) = ctx.catalog.as_ref().map(problems) else {
            continue;
        };
        for problem in found {
            ctx.fail(id, Detail::new("catalog", problem));
        }
    }
}

/// `L1.schema-answers`: every `schema` answer is what the catalog says for its arguments, the registries answer each of
/// their entries, and what names nothing is refused with the pointer of its argument (ATIP-0022 1, 1.3, 1.4).
fn schema_answers(ctx: &mut Ctx<'_>) -> Res<()> {
    const ID: &str = "L1.schema-answers";
    let Some(catalog) = ctx.catalog.clone() else {
        return Ok(());
    };
    let mut asked: Vec<(Map<String, Value>, Option<&'static str>)> = vec![
        (arguments(json!({"operation": UNKNOWN})), Some("/operation")),
        (
            arguments(json!({"collection": UNKNOWN})),
            Some("/collection"),
        ),
        (arguments(json!({"error": "NOSUCH_XYZ"})), Some("/error")),
        (
            arguments(json!({"warning": "NOSUCH_XYZ"})),
            Some("/warning"),
        ),
    ];
    if let Some(collection) = catalog.collection_names().first() {
        asked.push((
            arguments(json!({"operation": collection, "schemas": true})),
            Some("/schemas"),
        ));
    }
    for row in &catalog.errors {
        asked.push((arguments(json!({"error": row["code"]})), None));
    }
    for row in &catalog.warnings {
        asked.push((arguments(json!({"warning": row["code"]})), None));
        if !catalog
            .errors
            .iter()
            .any(|error| error["code"] == row["code"])
        {
            asked.push((arguments(json!({"error": row["code"]})), Some("/error")));
        }
    }
    let requests: Vec<Request> = asked
        .iter()
        .map(|(args, _)| Request::new("schema", args.clone()))
        .collect();
    let answers = ctx.send_many(&requests)?;
    let mut all: Vec<SchemaAnswer> = ctx.schema_answers.clone();
    for ((args, field), answer) in asked.into_iter().zip(answers) {
        if let Some(field) = field
            && (!answer.refused() || answer.field() != Some(field))
        {
            ctx.fail_at(
                ID,
                &answer,
                format!(
                    "schema {} answered {}, not a refusal at {field}",
                    Value::Object(args.clone()),
                    answer.outcome_words()
                ),
            );
        }
        all.push((args, answer));
    }
    for (args, answer) in all {
        let Some(envelope) = answer.envelope() else {
            continue;
        };
        for problem in atip::check::schema_answer_problems(&catalog, envelope, &args) {
            ctx.fail_at(
                ID,
                &answer,
                format!("schema {}: {problem}", Value::Object(args.clone())),
            );
        }
    }
    Ok(())
}

/// `L1.no-state`: `schema` answers the tree in an empty directory with no fixture variables and writes nothing (ATIP-0022 2.1, ATIP-0008 2).
fn no_state(ctx: &mut Ctx<'_>) -> Res<()> {
    const ID: &str = "L1.no-state";
    let answer = ctx.send(&Request::new("schema", Map::new()).in_state(State::Empty))?;
    if !answer.succeeded() {
        ctx.fail_at(
            ID,
            &answer,
            format!("schema without state answered {}", answer.outcome_words()),
        );
    } else if ctx.catalog.is_some()
        && ctx
            .schema_answers
            .first()
            .is_some_and(|(_, tree)| answer.data() != tree.newest().data())
    {
        ctx.fail_at(
            ID,
            &answer,
            "schema without state answers another tree than with the fixture state",
        );
    }
    if !answer.changes.is_empty() {
        ctx.fail_at(
            ID,
            &answer,
            format!("schema wrote {}", answer.changes.join(", ")),
        );
    }
    Ok(())
}

/// `L1.deterministic`: the tree and each operation document are the same bytes twice (ATIP-0022 2.1): stdout on the CLI,
/// the body on HTTP.
fn deterministic(ctx: &mut Ctx<'_>) -> Res<()> {
    const ID: &str = "L1.deterministic";
    let earlier: Vec<_> = ctx
        .schema_answers
        .iter()
        .filter(|(args, _)| {
            args.is_empty() || (args.contains_key("operation") && !args.contains_key("schemas"))
        })
        .cloned()
        .collect();
    let requests: Vec<Request> = earlier
        .iter()
        .map(|(args, _)| Request::new("schema", args.clone()))
        .collect();
    // The second answer has to come from another process than the first.
    ctx.driver.restart();
    let again = ctx.send_many(&requests)?;
    for ((args, first), second) in earlier.into_iter().zip(again) {
        if first.raw() != second.raw() {
            ctx.fail_at(
                ID,
                &second,
                format!(
                    "schema {} answered other bytes the second time",
                    Value::Object(args)
                ),
            );
        }
    }
    Ok(())
}

/// `L1.collections`: each collection named without a verb is refused with `OPERATION_REQUIRED` and `expected` its
/// operations in tree order; `meta.operation` is the collection (ATIP-0018 1.2, ATIP-0001 1.5). On HTTP the method is the verb, so
/// the check has no request there.
fn collections(ctx: &mut Ctx<'_>) -> Res<()> {
    const ID: &str = "L1.collections";
    let Some(catalog) = ctx.catalog.clone() else {
        return Ok(());
    };
    let names: Vec<String> = catalog
        .collection_names()
        .into_iter()
        .map(str::to_string)
        .collect();
    if names.is_empty() {
        ctx.set(ID, CheckResult::Unsupported);
        return Ok(());
    }
    let requests: Vec<Request> = names
        .iter()
        .map(|name| Request::new(name.clone(), Map::new()).must_refuse())
        .collect();
    let answers = ctx.send_many(&requests)?;
    for (name, answer) in names.iter().zip(answers) {
        if answer.code() != Some("OPERATION_REQUIRED") {
            ctx.fail_at(
                ID,
                &answer,
                format!(
                    "the collection {name} answered {}, not OPERATION_REQUIRED",
                    answer.outcome_words()
                ),
            );
            continue;
        }
        let operation = &answer.meta()["operation"];
        if *operation != *name.as_str() {
            ctx.fail_at(
                ID,
                &answer,
                format!("meta.operation of the refused collection {name} is {operation}, not the collection"),
            );
        }
        let want = catalog.expected_at(Some(name));
        let got: Vec<&str> = answer
            .envelope()
            .and_then(|envelope| envelope["error"]["expected"].as_array())
            .map_or_default(|items| items.iter().filter_map(Value::as_str).collect());
        if got != want {
            ctx.fail_at(
                ID,
                &answer,
                format!(
                    "expected of the collection {name} is {got:?}, not its operations in tree order {want:?}"
                ),
            );
        }
    }
    Ok(())
}

/// `L1.examples`: every example of a `read` operation runs in the fixture state without a refusal of the stateless steps;
/// another refusal is for state the checker did not set up, and is a note (ATIP-0022 5.1).
fn examples(ctx: &mut Ctx<'_>) -> Res<()> {
    const ID: &str = "L1.examples";
    let mut requests = Vec::new();
    for id in ctx.operation_ids() {
        if ctx.effect(&id) != "read" {
            continue;
        }
        if ctx.fixture.is_not_run(&id) {
            ctx.skip(ID, format!("{id}: examples: notRun"));
            continue;
        }
        let examples = ctx
            .op(&id)
            .and_then(|op| op["examples"].as_array().cloned())
            .unwrap_or_default();
        for example in examples {
            requests.push(Request::new(
                id.clone(),
                example.as_object().cloned().unwrap_or_default(),
            ));
        }
    }
    let answers = ctx.send_many(&requests)?;
    for answer in answers {
        // A stream, cut or whole, is `L2.stream`'s.
        if answer.succeeded() || answer.is_stream() {
            continue;
        }
        if answer.envelope().is_none() || (answer.refused() && ctx.is_stateless_code(&answer)) {
            ctx.fail_at(
                ID,
                &answer,
                format!(
                    "the example {} answered {}",
                    answer.describe(),
                    answer.outcome_words()
                ),
            );
        } else {
            ctx.note(
                ID,
                format!(
                    "{}: {} (state the fixture does not set up)",
                    answer.describe(),
                    answer.outcome_words()
                ),
            );
        }
    }
    Ok(())
}

/// `L1.not-run`: each `notRun` operation runs once, up to its first JSON document, which is an envelope; the request is
/// then ended: on the CLI by the checker's signal, on HTTP by closing the connection (ATIP-0009 1.4). Its document joins the
/// checks of every envelope.
fn not_run(ctx: &mut Ctx<'_>) -> Res<()> {
    const ID: &str = "L1.not-run";
    if ctx.fixture.not_run.is_empty() {
        ctx.set(ID, CheckResult::Unsupported);
        return Ok(());
    }
    for id in ctx.fixture.not_run.clone() {
        let arguments = ctx
            .fixture
            .entries(&id)
            .ok
            .first()
            .map(|invocation| invocation.arguments.clone())
            .or_else(|| ctx.read_example(&id).cloned());
        let Some(arguments) = arguments else {
            let wanted = if ctx.effect(&id) == "read" {
                "ok request or example"
            } else {
                "ok request"
            };
            ctx.unprovided(
                ID,
                Detail::new(
                    "missing-fixture-entry",
                    format!("{id} is notRun and has no {wanted}"),
                ),
            );
            continue;
        };
        let answer = ctx.send(&Request::new(id.clone(), arguments).until_first_document())?;
        if answer.ended_alone() {
            ctx.fail_at(
                ID,
                &answer,
                format!("{id} ended on its own: it belongs in no notRun"),
            );
        } else if answer.timed_out() || answer.envelope().is_none() {
            ctx.fail_at(
                ID,
                &answer,
                format!("{id} printed no envelope before the time limit"),
            );
        }
    }
    Ok(())
}
