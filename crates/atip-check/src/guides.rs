//! `atip skills list` and `atip skills get`: the guides for agents built into the binary (ATIP-0046 1, ATIP-0035 3),
//! embedded at build time from `crates/atip-check/guides/`, so a guide always matches the binary it ships in and reads
//! no state.

use serde_json::{Map, Value, json};

use atip::doc::Output;
use atip::fields::{Declared, Plan};
use atip::project::SKILL_NOT_FOUND;
use atip::{Error, Page};

/// One guide: its id, what it covers, and its Markdown.
#[derive(Debug, Clone, Copy)]
pub struct Guide {
    pub id: &'static str,
    pub description: &'static str,
    pub text: &'static str,
}

/// Every guide of this build, in the order `skills.list` gives them.
pub const GUIDES: [Guide; 1] = [Guide {
    id: "checker",
    description: "How to run atip check against a built tool on the CLI, HTTP or MCP, read its report and fix what fails; read it before checking a tool.",
    text: include_str!("../guides/checker.md"),
}];

/// The id of every guide, in the order of [`GUIDES`].
pub fn ids() -> Vec<&'static str> {
    GUIDES.iter().map(|guide| guide.id).collect()
}

/// The `data` of `skills.get` for `id` (`schema/guide.schema.json`), with its Markdown for text mode. A guide has no
/// material beyond its text, so `full` adds nothing but its own echo.
///
/// # Errors
/// `SKILL_NOT_FOUND`, `field` `/id`, `expected` the guides, for an id that is no guide.
pub fn get(id: &str, full: bool) -> Result<(Value, &'static str), Error> {
    let guide = GUIDES.iter().find(|guide| guide.id == id).ok_or_else(|| {
        Error::new(&SKILL_NOT_FOUND, "no guide has this id")
            .field("/id")
            .expected(ids())
    })?;
    let mut data = json!({"id": guide.id, "description": guide.description, "text": guide.text});
    if full {
        data["full"] = Value::Bool(true);
    }
    Ok((data, guide.text))
}

/// One page of `skills.list`: its `data`, `meta.page` and `meta.fields`.
#[derive(Debug, Clone)]
pub struct Listed {
    pub data: Value,
    pub page: Page,
    pub fields: Option<Vec<String>>,
}

/// The page of `skills.list` the validated `arguments` ask for (ATIP-0028 1, ATIP-0046 1.1): from the position its `cursor`
/// resumes, `limit` guides (every one when there is no `limit`, or with `all`), projected by `fields` (ATIP-0029 and ATIP-0030).
///
/// # Errors
/// `CURSOR_INVALID` for a cursor this operation did not issue for these arguments; `INPUT_INVALID` on `/fields/<i>` for
/// a path that cannot be selected.
pub fn list(arguments: &Map<String, Value>) -> Result<Listed, Error> {
    const OPERATION: &str = "skills.list";
    let described = crate::spec::described();
    let context = Map::new();
    let start = match arguments.get("cursor").and_then(Value::as_str) {
        // the position is one this listing wrote into a cursor it issued: one that does not read is no usable cursor
        Some(cursor) => atip::cursor::resume(cursor, OPERATION, arguments, &context, None)?
            .parse::<usize>()
            .ok()
            .ok_or_else(atip::cursor::expired)?,
        None => 0,
    };
    let rest = GUIDES.get(start..).unwrap_or_default();
    let all = arguments.get("all") == Some(&Value::Bool(true));
    let limit = arguments
        .get("limit")
        .and_then(Value::as_u64)
        .and_then(|limit| usize::try_from(limit).ok())
        .filter(|_| !all)
        .unwrap_or(rest.len());
    let shown = &rest[..limit.min(rest.len())];
    let next_cursor = if shown.len() < rest.len() {
        Some(atip::cursor::issue(
            OPERATION,
            arguments,
            &context,
            None,
            &(start + shown.len()).to_string(),
        )?)
    } else {
        None
    };
    let mut data = json!({"items": shown
        .iter()
        .map(|guide| json!({"id": guide.id, "description": guide.description}))
        .collect::<Vec<_>>()});
    let declared = described
        .projection
        .operations
        .iter()
        .find(|doc| doc.operation == OPERATION)
        .and_then(|doc| {
            doc.outputs.iter().find_map(|output| match output {
                Output::Report {
                    fields: Some(fields),
                    ..
                } => Declared::new(fields, Vec::new()).ok(),
                _ => None,
            })
        })
        .ok_or_else(|| Error::core("INTERNAL", "atip hit a bug: skills.list declares no fields"))?;
    let selection = declared.select(atip::fields::requested(arguments).as_deref())?;
    let plan = Plan::new(
        described.catalog(),
        OPERATION,
        declared.records(),
        Some(&declared),
        selection.as_ref(),
        None,
    );
    plan.apply(&mut data);
    Ok(Listed {
        data,
        page: Page {
            returned: shown.len() as u64,
            next_cursor,
            total: Some(GUIDES.len() as u64),
        },
        fields: plan.meta_fields(),
    })
}

#[cfg(test)]
mod tests {
    use serde_json::{Map, Value, json};

    use atip::schema::Shape;

    use super::{GUIDES, get, ids, list};

    #[test]
    fn every_guide_validates_and_its_command_lines_parse() {
        let catalog = crate::spec::described().catalog();
        for guide in &GUIDES {
            let (data, text) = get(guide.id, false).expect("a guide");
            assert!(
                atip::schema::problems(Shape::Guide, &data).is_empty(),
                "{}: {:?}",
                guide.id,
                atip::schema::problems(Shape::Guide, &data)
            );
            let mut fenced = false;
            for line in text.lines() {
                if line.starts_with("```") {
                    fenced = !fenced;
                    continue;
                }
                let Some(words) = line.strip_prefix("atip ").filter(|_| fenced) else {
                    continue;
                };
                let words = words
                    .replace("<BINARY>", "atip")
                    .replace("<FILE>", "f.json")
                    .replace("<LEVEL>", "L0")
                    .replace("<ID>", "checker")
                    .replace("<CODE>", "FIXTURE_INVALID");
                let parsed = atip::check::parse_argv(
                    catalog,
                    &words
                        .split_whitespace()
                        .map(str::to_string)
                        .collect::<Vec<_>>(),
                );
                assert!(
                    parsed.operation.is_some() && parsed.problems.is_empty(),
                    "{}: {line}: {:?}",
                    guide.id,
                    parsed.problems
                );
            }
        }
        let missing = get("nosuch", false).expect_err("no such guide");
        assert_eq!(
            (missing.code(), missing.field_pointer()),
            ("SKILL_NOT_FOUND", Some("/id"))
        );
    }

    #[test]
    fn the_list_pages_by_a_cursor_bound_to_its_arguments() {
        let arguments = |value: Value| value.as_object().cloned().unwrap_or_else(Map::new);
        let whole = list(&Map::new()).expect("a page");
        assert_eq!(whole.data["items"][0]["id"], ids()[0]);
        assert_eq!(whole.page.next_cursor, None);
        let foreign = list(&arguments(json!({"cursor": "nope"}))).expect_err("a refusal");
        assert_eq!(
            (foreign.code(), foreign.reason_name()),
            ("CURSOR_INVALID", Some("FOREIGN"))
        );
        let bad = list(&arguments(json!({"fields": ["nosuch"]}))).expect_err("a refusal");
        assert_eq!(bad.field_pointer(), Some("/fields/0"));
    }
}
