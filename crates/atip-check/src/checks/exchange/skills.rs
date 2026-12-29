//! The checks of the guides: the skills a tool serves and the commands they show.

use std::collections::BTreeSet;

use serde_json::{Map, Value, json};

use crate::checks::{Ctx, Res};
use crate::driver::{Answer, Request, State};
use crate::report::Detail;

/// `L2.skills` and `L2.guide-commands`: `skills.list` answers without state and changes nothing, `skills.get` answers
/// each guide it lists, an unknown id is refused at `/id` with `expected`, every guide a collection document names is
/// one it lists, and every fenced line of a guide that starts with the tool name parses as a request of the catalog
/// once its placeholders are filled (ATIP-0046 1, ATIP-0035 3).
pub(crate) fn skills(ctx: &mut Ctx<'_>) -> Res<()> {
    const ID: &str = "L2.skills";
    let listed = ctx.send(&Request::new("skills.list", Map::new()).in_state(State::Empty))?;
    if !listed.succeeded() {
        ctx.fail_at(
            ID,
            &listed,
            format!(
                "skills.list without state answered {}",
                listed.outcome_words()
            ),
        );
        return Ok(());
    }
    if !listed.changes.is_empty() {
        ctx.fail_at(
            ID,
            &listed,
            format!("skills.list changed {}", listed.changes.join(", ")),
        );
    }
    let ids: Vec<String> = listed
        .data()
        .and_then(|data| data["items"].as_array())
        .into_iter()
        .flatten()
        .filter_map(|guide| guide["id"].as_str().map(str::to_string))
        .collect();
    if ids.is_empty() {
        ctx.fail_at(ID, &listed, "skills.list lists no guide".to_string());
    }
    collection_guides(ctx, &listed, &ids)?;
    let mut requests: Vec<Request> = ids
        .iter()
        .map(|id| Request::new("skills.get", Map::new()).with("id", json!(id)))
        .collect();
    requests.push(Request::new("skills.get", Map::new()).with("id", json!(UNKNOWN_GUIDE)));
    let answers = ctx.send_many(&requests)?;
    let mut texts = Vec::new();
    for (id, answer) in ids.iter().zip(&answers) {
        let data = answer.data().cloned().unwrap_or_default();
        if !answer.succeeded() || data["id"] != *id.as_str() {
            ctx.fail_at(
                ID,
                answer,
                format!("the guide {id} answered {}", answer.outcome_words()),
            );
        } else if let Some(why) = atip::schema::problems(atip::schema::Shape::Guide, &data).first()
        {
            ctx.fail_at(ID, answer, format!("the guide {id}: {why}"));
        }
        texts.push(data["text"].as_str().unwrap_or_default().to_string());
    }
    if let Some(unknown) = answers.last() {
        let expected = unknown.envelope().is_some_and(|envelope| {
            envelope["error"]["expected"]
                .as_array()
                .is_some_and(|items| !items.is_empty())
        });
        if !unknown.refused() || unknown.field() != Some("/id") || !expected {
            ctx.fail_at(
                ID,
                unknown,
                format!(
                    "an unknown guide answered {}, not a refusal at /id with expected",
                    unknown.outcome_words()
                ),
            );
        }
    }
    if ctx.runs("L2.guide-commands") {
        guide_commands(ctx, &texts);
    }
    Ok(())
}

/// The `guides` of the collection documents are ids `skills.list` lists, on this page or a later one
/// (`collection.guide-unknown`).
fn collection_guides(ctx: &mut Ctx<'_>, listed: &Answer, ids: &[String]) -> Res<()> {
    const ID: &str = "L2.skills";
    let Some(catalog) = ctx.catalog.clone() else {
        return Ok(());
    };
    let mut unlisted: Vec<(&str, &str)> = catalog
        .collections
        .iter()
        .flat_map(|(name, document)| {
            document["guides"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(move |guide| Some((name.as_str(), guide.as_str()?)))
        })
        .filter(|(_, guide)| !ids.iter().any(|id| id == guide))
        .collect();
    let mut cursor = listed.meta()["page"]["nextCursor"]
        .as_str()
        .map(str::to_string);
    let mut followed = BTreeSet::new();
    while !unlisted.is_empty()
        && let Some(next) = cursor.take()
        && followed.insert(next.clone())
    {
        let page = ctx.send(
            &Request::new("skills.list", Map::new())
                .with("cursor", json!(next))
                .in_state(State::Empty),
        )?;
        let items = page.data().and_then(|data| data["items"].as_array());
        unlisted.retain(|(_, guide)| {
            !items.into_iter().flatten().any(|item| item["id"] == *guide)
        });
        cursor = page.meta()["page"]["nextCursor"]
            .as_str()
            .map(str::to_string);
    }
    for (collection, guide) in unlisted {
        ctx.fail_at(
            ID,
            listed,
            format!(
                "the collection {collection} names the guide {guide}, which skills.list does not list"
            ),
        );
    }
    Ok(())
}

/// A guide id no tool has.
const UNKNOWN_GUIDE: &str = "nosuch-xyz";

/// The argv words of a fenced guide command line, with every `<UPPER_CASE>` placeholder replaced by `x`. The line is
/// shell text: it becomes words by the shell's quoting (single quotes literal; in double quotes a backslash escapes
/// `"`, `\`, `$` and `` ` ``; elsewhere a backslash escapes the next character). `Err` names why the line is no single
/// command: an unterminated quote, or an unquoted shell operator (`|`, `>`, `<`, `;`, `&`, `` ` ``, `$(`).
fn filled(line: &str) -> Result<Vec<String>, &'static str> {
    let mut out = String::new();
    let mut rest = line;
    while let Some(start) = rest.find('<') {
        let Some(end) = rest[start..].find('>') else {
            break;
        };
        let inner = &rest[start + 1..start + end];
        out.push_str(&rest[..start]);
        if !inner.is_empty()
            && inner
                .chars()
                .all(|c| c.is_ascii_uppercase() || c.is_ascii_digit() || c == '_')
        {
            out.push('x');
        } else {
            out.push_str(&rest[start..=start + end]);
        }
        rest = &rest[start + end + 1..];
    }
    out.push_str(rest);
    shell_words(&out)
}

/// The words of `line` by POSIX shell quoting, or why it is no single simple command.
fn shell_words(line: &str) -> Result<Vec<String>, &'static str> {
    let mut words = Vec::new();
    let mut word = String::new();
    let mut started = false;
    let mut chars = line.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '\'' => {
                started = true;
                loop {
                    match chars.next() {
                        Some('\'') => break,
                        Some(c) => word.push(c),
                        None => return Err("an unterminated quote"),
                    }
                }
            }
            '"' => {
                started = true;
                loop {
                    match chars.next() {
                        Some('"') => break,
                        Some('\\') => match chars.next() {
                            Some(c @ ('"' | '\\' | '$' | '`')) => word.push(c),
                            Some(c) => {
                                word.push('\\');
                                word.push(c);
                            }
                            None => return Err("an unterminated quote"),
                        },
                        Some('`') => return Err("a shell operator"),
                        Some('$') if chars.peek() == Some(&'(') => return Err("a shell operator"),
                        Some(c) => word.push(c),
                        None => return Err("an unterminated quote"),
                    }
                }
            }
            '\\' => {
                started = true;
                if let Some(c) = chars.next() {
                    word.push(c);
                }
            }
            '|' | '>' | '<' | ';' | '&' | '`' => return Err("a shell operator"),
            '$' if chars.peek() == Some(&'(') => return Err("a shell operator"),
            c if c.is_whitespace() => {
                if started {
                    words.push(std::mem::take(&mut word));
                    started = false;
                }
            }
            c => {
                started = true;
                word.push(c);
            }
        }
    }
    if started {
        words.push(word);
    }
    Ok(words)
}

/// What keeps a guide line that is a step, `{"operation": …, "arguments": …}`, from being a request of `catalog` (ATIP-0046 1.2, ATIP-0021 1.1): the operation is one of the catalog, and the arguments validate against its `Input` and constraints. An
/// argument whose value is a `<UPPER_CASE>` placeholder is the reader's to fill: it is left out and not required, and
/// the constraints are then not judged, as for a hint's `missing` (ATIP-0021 2.1). A step may carry `x-` members
/// (`schema/step.schema.json`). `None` for a line that is no invocation: no JSON object, or one with neither
/// `operation` nor `arguments` (a sample answer or a manifest in a fence).
fn step_problems(catalog: &atip::Catalog, line: &str) -> Option<Vec<String>> {
    let Ok(Value::Object(step)) = serde_json::from_str::<Value>(line) else {
        return None;
    };
    if !step.contains_key("operation") && !step.contains_key("arguments") {
        return None;
    }
    let id = step.get("operation").unwrap_or(&Value::Null);
    if let Some(other) = step.keys().find(|key| {
        !matches!(key.as_str(), "operation" | "arguments" | "reason") && !is_extension(key)
    }) {
        return Some(vec![format!(
            "a step has operation, arguments, reason and x- members, not {other}"
        )]);
    }
    let Some(id) = id.as_str() else {
        return Some(vec!["a step names its operation".to_string()]);
    };
    let Some(operation) = catalog.operation(id) else {
        return Some(vec![format!("{id} is no operation of the catalog")]);
    };
    let mut arguments = match step.get("arguments") {
        None => Map::new(),
        Some(Value::Object(arguments)) => arguments.clone(),
        Some(_) => return Some(vec!["arguments is an object".to_string()]),
    };
    let placeholders: Vec<String> = arguments
        .iter()
        .filter(|(_, value)| {
            value.as_str().is_some_and(|text| {
                text.len() > 2
                    && text.starts_with('<')
                    && text.ends_with('>')
                    && text[1..text.len() - 1]
                        .chars()
                        .all(|c| c.is_ascii_uppercase() || c.is_ascii_digit() || c == '_')
            })
        })
        .map(|(name, _)| name.clone())
        .collect();
    arguments.retain(|name, _| !placeholders.contains(name));
    Some(atip::check::input_problems(
        catalog,
        operation,
        &Value::Object(arguments),
        &placeholders,
    ))
}

/// `L2.guide-commands`: every fenced invocation of a guide is a request of the catalog (ATIP-0046 1.2). A line that is a
/// step is validated against its operation's `Input` on every binding. A line that starts with the tool name is the CLI
/// form: on the CLI it parses by the argv grammar once its placeholders are filled and the shell has split it into
/// words, a line ending in `\` continuing on the next; on another binding it is judged by the run on the CLI, whose
/// catalog this one does not hold. A line that is no single command (a pipe, a redirect, an unterminated quote) is
/// not judged.
fn guide_commands(ctx: &mut Ctx<'_>, texts: &[String]) {
    const ID: &str = "L2.guide-commands";
    let Some(catalog) = ctx.catalog.clone() else {
        return;
    };
    let prefix = format!("{} ", ctx.tool_name());
    let cli = ctx.binding == atip::Binding::Cli;
    let mut seen = BTreeSet::new();
    for text in texts {
        for line in fenced_lines(text) {
            let line = line.as_str();
            if !seen.insert(line.to_string()) {
                continue;
            }
            if let Some(problems) = step_problems(&catalog, line) {
                if !problems.is_empty() {
                    ctx.fail(
                        ID,
                        Detail::new(
                            "guide-commands",
                            format!(
                                "the guide step `{line}` is no request of the catalog: {}",
                                problems.join("; ")
                            ),
                        ),
                    );
                }
                ctx.judged(ID);
                continue;
            }
            let Some(rest) = line.strip_prefix(&prefix) else {
                continue;
            };
            let words = match filled(rest) {
                Ok(words) => words,
                Err(why) => {
                    ctx.note(ID, format!("the guide line `{line}` is not judged: {why}"));
                    continue;
                }
            };
            if !cli {
                ctx.note(
                    ID,
                    "the guide's command lines are the CLI form: the run on the CLI binding parses them",
                );
                continue;
            }
            let parsed = atip::check::parse_argv(&catalog, &words);
            if parsed.operation.is_none() || !parsed.problems.is_empty() {
                ctx.fail(
                    ID,
                    Detail::new(
                        "guide-commands",
                        format!(
                            "the guide line `{line}` does not parse: {}",
                            parsed.problems.join("; ")
                        ),
                    ),
                );
            }
            ctx.judged(ID);
        }
    }
}

/// The lines inside the fences of `text`, trimmed, a line ending in `\` joined with the next by one space; a fence
/// ends a pending continuation.
fn fenced_lines(text: &str) -> Vec<String> {
    let mut lines = Vec::new();
    let mut fenced = false;
    let mut pending = String::new();
    for raw in text.lines() {
        if raw.trim_start().starts_with("```") {
            fenced = !fenced;
            pending.clear();
            continue;
        }
        if !fenced {
            continue;
        }
        let raw = raw.trim();
        if let Some(head) = raw.strip_suffix('\\') {
            pending.push_str(head.trim_end());
            pending.push(' ');
            continue;
        }
        let joined = std::mem::take(&mut pending) + raw;
        lines.push(joined.trim().to_string());
    }
    lines
}

/// Whether `key` is a tool's extension member, `^x-[a-z][a-z0-9-]*$` (`schema/step.schema.json`).
fn is_extension(key: &str) -> bool {
    key.strip_prefix("x-").is_some_and(|rest| {
        rest.starts_with(|c: char| c.is_ascii_lowercase())
            && rest
                .chars()
                .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-')
    })
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::{fenced_lines, filled, step_problems};

    #[test]
    fn a_guide_step_is_a_request_of_the_catalog_with_its_placeholders_left_to_fill() {
        let mut catalog = atip::Catalog::new("fake", "1.0.0");
        catalog.insert(json!({"kind": "tree", "binding": "http", "level": "L2",
            "collections": [{"collection": "items", "summary": "Items"}],
            "operations": [{"operation": "items.find", "summary": "Find", "effect": "read", "on": "collection"}]}));
        catalog.insert(json!({"kind": "operation", "operation": "items.find", "summary": "Find", "effect": "read",
            "on": "collection",
            "arguments": [{"name": "name", "required": true, "domain": {"pattern": "^[a-z]+$"}}],
            "input": {"maxBytes": 4096}}));
        let problems = |line: &str| step_problems(&catalog, line);
        assert_eq!(
            problems(r#"{"operation":"items.find","arguments":{"name":"<NAME>"}}"#),
            Some(Vec::new())
        );
        assert_eq!(
            problems(r#"{"operation":"items.find","arguments":{"name":"alpha"}}"#),
            Some(Vec::new())
        );
        assert!(
            problems(r#"{"operation":"items.find","arguments":{"name":"Alpha"}}"#)
                .is_some_and(|found| !found.is_empty())
        );
        assert!(
            problems(r#"{"operation":"items.find","arguments":{}}"#)
                .is_some_and(|found| !found.is_empty())
        );
        assert!(problems(r#"{"operation":"items.nosuch"}"#).is_some_and(|found| !found.is_empty()));
        assert_eq!(problems("fake items find --name alpha --json"), None);
    }

    #[test]
    fn a_placeholder_becomes_a_value_and_a_line_splits_by_the_shells_quoting() {
        assert_eq!(
            filled("check --bin <BINARY> --level <LEVEL>"),
            Ok(vec!["check", "--bin", "x", "--level", "x"]
                .into_iter()
                .map(String::from)
                .collect())
        );
        assert_eq!(
            filled(
                r#"changes create --title "Add login" --input '[{"title":"Logs in"}]' --note it\'s"#
            ),
            Ok(vec![
                "changes",
                "create",
                "--title",
                "Add login",
                "--input",
                r#"[{"title":"Logs in"}]"#,
                "--note",
                "it's"
            ]
            .into_iter()
            .map(String::from)
            .collect())
        );
        assert_eq!(
            filled(r#"get --id "<ID>""#),
            Ok(vec!["get".into(), "--id".into(), "x".into()])
        );
        assert_eq!(
            filled(r#"find --where '{"a":">"}'"#).map(|w| w.len()),
            Ok(3)
        );
        assert_eq!(filled("show <a b>"), Err("a shell operator"));
        assert_eq!(filled("list | head"), Err("a shell operator"));
        assert_eq!(filled("get --id \"open"), Err("an unterminated quote"));
        assert_eq!(
            filled("tag --note ''"),
            Ok(vec!["tag".into(), "--note".into(), String::new()])
        );
    }

    #[test]
    fn a_line_ending_in_a_backslash_continues_until_a_fence_ends_it() {
        let text = "```sh\nfake items find \\\n  --name alpha\nfake items find \\\n```\n```\nfake quota\n```";
        assert_eq!(
            fenced_lines(text),
            ["fake items find --name alpha", "fake quota"]
        );
    }

    #[test]
    fn a_fenced_json_object_without_operation_is_no_invocation_and_a_step_may_carry_x_members() {
        let mut catalog = atip::Catalog::new("fake", "1.0.0");
        catalog.insert(json!({"kind": "tree", "binding": "cli", "level": "L2",
            "collections": [{"collection": "items", "summary": "Items"}],
            "operations": [{"operation": "items.find", "summary": "Find", "effect": "read", "on": "collection"}]}));
        catalog.insert(json!({"kind": "operation", "operation": "items.find", "summary": "Find", "effect": "read",
            "on": "collection", "arguments": [], "input": {"maxBytes": 4096}}));
        assert_eq!(
            step_problems(&catalog, r#"{"files": ["a.parquet"], "rows": 3}"#),
            None
        );
        assert_eq!(
            step_problems(
                &catalog,
                r#"{"operation":"items.find","arguments":{},"x-canon":{"why":"next"}}"#
            ),
            Some(Vec::new())
        );
        assert!(
            step_problems(
                &catalog,
                r#"{"operation":"items.find","arguments":{},"extra":1}"#
            )
            .is_some_and(|found| !found.is_empty())
        );
        assert!(
            step_problems(&catalog, r#"{"operaton":"items.find","arguments":{}}"#)
                .is_some_and(|found| !found.is_empty())
        );
    }
}
