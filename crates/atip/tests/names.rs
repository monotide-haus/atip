//! The rules of names (ATIP-0018 1.2 and 1.5 to 1.7, ATIP-0022 3.1): one catalog that keeps them and, for each rule, one
//! change that breaks it. Scenarios checker.names.04 (verbs), .05 (declarations), .06 (plurals), .07 (transitions), .08
//! (`search`) and .09 (every form passes).

use atip::Catalog;
use atip::names::{LISTED_VERBS, VerbKind, problems, shape_advice};
use serde_json::{Value, json};

/// A tree of one tool with a collection of each form and an operation of each form of verb.
fn tree() -> Value {
    json!({"kind": "tree", "binding": "cli", "level": "L1", "surface": "v1",
    "collections": [
        {"collection": "members", "summary": "Members", "item": "#/schemas/Member"},
        {"collection": "people", "summary": "People", "singular": "person"},
        {"collection": "settings", "summary": "Settings", "singleton": true},
    ],
    "verbs": [{"verb": "steer", "like": "update", "meaning": "Turn a running job", "why": "update replaces it"}],
    "operations": [
        {"operation": "deploy", "summary": "A root operation is not judged", "effect": "write"},
        {"operation": "members.get", "summary": "Get", "effect": "read"},
        {"operation": "members.export", "summary": "Export", "effect": "read", "on": "collection"},
        {"operation": "members.start-challenge", "summary": "Challenge", "effect": "write", "on": "item"},
        {"operation": "members.steer", "summary": "Steer", "effect": "write", "on": "item"},
        {"operation": "members.cancel", "summary": "Cancel", "effect": "write", "on": "item"},
        {"operation": "members.search", "summary": "Search", "effect": "read", "on": "collection"},
        {"operation": "people.list", "summary": "List", "effect": "read"},
        {"operation": "settings.reset", "summary": "Reset", "effect": "write", "on": "collection"},
        {"operation": "settings.enable", "summary": "Enable", "effect": "write", "on": "collection"},
    ]})
}

fn document(operation: &str, output: &str, arguments: &[&str]) -> Value {
    let arguments: Vec<Value> = arguments.iter().map(|name| json!({"name": name})).collect();
    json!({"kind": "operation", "operation": operation, "summary": operation, "effect": "read",
        "arguments": arguments, "outputs": [{"schemaRef": output}], "input": {"maxBytes": 4096}})
}

fn schemas(operation: &str, items: &Value) -> Value {
    json!({"kind": "schemas", "operation": operation, "schemas": {
        "Found": {"type": "object", "required": ["items"], "properties": {"items": items}},
    }})
}

/// [`tree`] changed by `change`, with the documents of `search` and `cancel` that keep the rules, then `documents`.
fn catalog(change: impl FnOnce(&mut Value), documents: &[Value]) -> Catalog {
    let mut tree = tree();
    change(&mut tree);
    let mut catalog = Catalog::new("demo", "1.0.0");
    catalog.insert(tree);
    catalog.insert(document(
        "members.search",
        "#/schemas/Found",
        &["query", "limit", "cursor"],
    ));
    catalog.insert(schemas(
        "members.search",
        &json!({"type": "array", "items": {"$ref": "#/schemas/Member"}}),
    ));
    catalog.insert(document("members.cancel", "#/schemas/Member", &["id"]));
    for document in documents {
        catalog.insert(document.clone());
    }
    catalog
}

/// The problems of words and the advice on shapes of [`catalog`].
fn found(change: impl FnOnce(&mut Value), documents: &[Value]) -> (Vec<String>, Vec<String>) {
    let catalog = catalog(change, documents);
    (problems(&catalog), shape_advice(&catalog))
}

/// The one problem of words `change` makes: of `rule`, and saying `says`.
fn breaks(change: impl FnOnce(&mut Value), documents: &[Value], rule: &str, says: &str) {
    let (words, _) = found(change, documents);
    one(&words, rule, says);
}

/// The one advice on a shape `change` makes, which is no problem of words.
fn advises(change: impl FnOnce(&mut Value), documents: &[Value], rule: &str, says: &str) {
    let (words, shapes) = found(change, documents);
    assert_eq!(words, Vec::<String>::new(), "{rule} {says}");
    one(&shapes, rule, says);
}

fn one(found: &[String], rule: &str, says: &str) {
    assert_eq!(found.len(), 1, "{rule} {says}: {found:#?}");
    assert!(
        found[0].starts_with(&format!("{rule}: ")) && found[0].contains(says),
        "{rule} {says}: {found:#?}"
    );
}

/// Renames the verb of `members.export`, a `read` action of the collection.
fn verb(word: &'static str) -> impl FnOnce(&mut Value) {
    move |tree| tree["operations"][2]["operation"] = json!(format!("members.{word}"))
}

#[test]
fn a_catalog_with_every_form_of_verb_and_name_keeps_the_rules() {
    assert_eq!(found(|_| {}, &[]), (Vec::new(), Vec::new()));
}

#[test]
fn a_verb_of_a_collection_is_listed_compound_or_declared() {
    breaks(verb("tag"), &[], "name.verb", "no listed verb");
    breaks(verb("show"), &[], "name.verb", "use `get`");
    breaks(verb("purge"), &[], "name.verb", "use `prune`");
    breaks(verb("delete-all"), &[], "name.verb", "use `clear`");
    breaks(
        verb("dismiss"),
        &[],
        "name.verb",
        "use `cancel` or `reject`",
    );
    breaks(verb("remove-tag"), &[], "name.verb", "use `delete`");
    breaks(
        verb("list-changes"),
        &[],
        "name.verb",
        "a noun on the standard verb `list`",
    );
    breaks(verb("roster"), &[], "name.verb", "no listed verb");
    assert_eq!(found(verb("export-roster"), &[]).0, Vec::<String>::new());
}

#[test]
fn a_declared_word_is_new_used_and_like_a_listed_verb() {
    let declare = |word: &'static str, like: &'static str| {
        move |tree: &mut Value| {
            tree["verbs"][0]["verb"] = json!(word);
            tree["verbs"][0]["like"] = json!(like);
            tree["operations"][4]["operation"] = json!(format!("members.{word}"));
        }
    };
    breaks(
        declare("show", "get"),
        &[],
        "name.declared",
        "name the operation `get`",
    );
    // a noun on a standard verb is refused as the name of its operation too, declared or not
    let (words, _) = found(declare("list-changes", "list"), &[]);
    assert!(
        matches!(words.as_slice(), [declared, verb]
            if declared.starts_with("name.declared: ") && verb.starts_with("name.verb: ")),
        "{words:#?}"
    );
    breaks(
        declare("steer", "poke"),
        &[],
        "name.declared",
        "no listed verb",
    );
    breaks(
        |tree| {
            let row = tree["verbs"][0].clone();
            tree["verbs"].as_array_mut().expect("verbs").push(row);
        },
        &[],
        "name.declared",
        "declared twice",
    );
    breaks(
        |tree| {
            tree["operations"]
                .as_array_mut()
                .expect("operations")
                .retain(|entry| entry["operation"] != "members.steer");
        },
        &[],
        "name.declared",
        "no operation of a collection",
    );
    // a listed verb declared: the operation that uses it is no problem of its own
    breaks(
        declare("retry", "start"),
        &[],
        "name.declared",
        "a listed verb already",
    );
}

#[test]
fn a_declaration_has_a_meaning_and_a_why() {
    for member in ["meaning", "why"] {
        breaks(
            |tree| tree["verbs"][0][member] = json!(" "),
            &[],
            "name.declared",
            &format!("the `{member}` of `steer` is empty"),
        );
    }
}

#[test]
fn a_declared_verb_and_a_singular_are_words() {
    for word in ["Steer", &"a".repeat(65)] {
        breaks(
            |tree| {
                let mut row = tree["verbs"][0].clone();
                row["verb"] = json!(word);
                tree["verbs"].as_array_mut().expect("verbs").push(row);
            },
            &[],
            "name.declared",
            "is no word",
        );
    }
    breaks(
        |tree| tree["collections"][1]["singular"] = json!("Person"),
        &[],
        "name.plural",
        "is no word",
    );
}

/// A `--static --spec` file may hold no collection document.
#[test]
fn a_singular_of_the_tree_alone_is_of_the_minor_2_1() {
    let catalog = catalog(
        |tree| {
            tree.as_object_mut().expect("tree").remove("verbs");
        },
        &[],
    );
    assert_eq!(catalog.contract_version(), "2.1");
}

#[test]
fn a_collection_is_plural_or_declares_its_singular() {
    let people = |member: &'static str, value: Value| {
        move |tree: &mut Value| tree["collections"][1][member] = value
    };
    breaks(
        people("singular", Value::Null),
        &[],
        "name.plural",
        "use the plural, or declare `singular`",
    );
    breaks(
        people("singular", json!("people")),
        &[],
        "name.plural",
        "the item that is counted",
    );
    breaks(
        |tree| tree["collections"][0]["singular"] = json!("member"),
        &[],
        "name.plural",
        "ends in `s`",
    );
    breaks(
        |tree| tree["collections"][2]["singular"] = json!("setting"),
        &[],
        "name.plural",
        "singleton",
    );
}

#[test]
fn a_transition_is_advised_to_act_on_an_item_change_state_and_answer_it() {
    let cancel = |member: &'static str, value: &'static str| {
        move |tree: &mut Value| tree["operations"][5][member] = json!(value)
    };
    advises(
        cancel("on", "collection"),
        &[],
        "name.transition",
        "acts on the item",
    );
    advises(
        cancel("effect", "read"),
        &[],
        "name.transition",
        "write or destructive",
    );
    advises(
        |_| {},
        &[document("members.cancel", "#/schemas/Found", &["id"])],
        "name.transition",
        "answers the item",
    );
    advises(
        |tree| tree["operations"][9]["on"] = json!("item"),
        &[],
        "name.transition",
        "acts on the collection",
    );
}

#[test]
fn a_search_is_advised_to_read_take_query_page_and_answer_the_items() {
    advises(
        |tree| tree["operations"][6]["effect"] = json!("write"),
        &[],
        "name.search",
        "a read on the collection",
    );
    advises(
        |_| {},
        &[document(
            "members.search",
            "#/schemas/Found",
            &["limit", "cursor"],
        )],
        "name.search",
        "lacks query",
    );
    advises(
        |_| {},
        &[schemas(
            "members.search",
            &json!({"type": "array", "items": {"type": "string"}}),
        )],
        "name.search",
        "an array of #/schemas/Member",
    );
}

/// The words of the first column and of the last of each row of `table`, a table of ATIP-0018.
fn rows_of(table: &str) -> Vec<(String, Vec<String>)> {
    let code = |cell: &str| -> Vec<String> {
        cell.split('`')
            .skip(1)
            .step_by(2)
            .map(str::to_string)
            .collect()
    };
    table
        .lines()
        .skip(2)
        .take_while(|line| line.starts_with('|'))
        .map(|line| {
            let cells: Vec<&str> = line.trim_matches('|').split('|').collect();
            (code(cells[0]).remove(0), code(cells[cells.len() - 1]))
        })
        .collect()
}

#[test]
fn the_listed_verbs_are_those_of_the_tables_of_the_specification() {
    let spec = std::fs::read_to_string(
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../spec/ATIP-0018-operations.md"),
    )
    .expect("ATIP-0018");
    let table = |head: &str| rows_of(&spec[spec.find(head).expect(head)..]);
    for (head, kind) in [
        ("| Transition | Meaning | Replaces |", VerbKind::Transition),
        ("| Common verb | Meaning | Replaces |", VerbKind::Common),
    ] {
        let held: Vec<(String, Vec<String>)> = LISTED_VERBS
            .iter()
            .filter(|listed| listed.kind == kind)
            .map(|listed| {
                let replaces = listed.replaces.iter().map(ToString::to_string).collect();
                (listed.verb.to_string(), replaces)
            })
            .collect();
        assert_eq!(table(head), held, "{head}");
    }
    let standard: Vec<String> = table("| Standard verb | Scope (`on`) |")
        .into_iter()
        .map(|(verb, _)| verb)
        .collect();
    let held: Vec<&str> = LISTED_VERBS
        .iter()
        .filter(|listed| listed.kind == VerbKind::Standard)
        .map(|listed| listed.verb)
        .collect();
    assert_eq!(standard, held);
}
