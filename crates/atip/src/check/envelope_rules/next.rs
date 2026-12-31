//! The rules of the next step of a preview (ATIP-0041) and of a page (ATIP-0028).

use serde_json::{Value, json};

use crate::check::json::{has, list, omit, same, text};
use crate::check::{Request, bad};

const PREVIEW_COMMITTED: &str = "preview.committed-missing";
const PREVIEW_DIGEST: &str = "preview.digest-missing";
const PREVIEW_EFFECTS: &str = "preview.effects-missing";
const PREVIEW_NEXT: &str = "preview.commit-step-missing";
const PREVIEW_NEXT_WRONG: &str = "preview.commit-step-differs";
const PREVIEW_NEXT_ARGS: &str = "preview.commit-step-arguments";
const PREVIEW_COMMIT_IS_PREVIEW: &str = "preview.request-with-commit";
const PREVIEW_COMMITTED_WITHOUT: &str = "preview.committed-without-commit";
const PREVIEW_STALE: &str = "preview.stale-next-missing";
const PREVIEW_STALE_WRONG: &str = "preview.stale-next-not-preview";
const PREVIEW_STALE_ARGS: &str = "preview.stale-next-arguments";

const PAGE_CURSOR_STEP: &str = "page.cursor-step-without-next-cursor";
const PAGE_NEXT_MISSING: &str = "page.next-cursor-without-step";
const PAGE_NEXT_ARGUMENTS: &str = "page.step-arguments";
const PAGE_RETURNED: &str = "page.returned-differs";

/// ATIP-0041 1: preview and commit.
pub(crate) fn preview_problems(
    binding: &str,
    operation: &Value,
    envelope: &Value,
    request: Option<&Request>,
) -> Vec<String> {
    let meta = &envelope["meta"];
    let mut out = Vec::new();
    let next = list(&meta["next"]);
    let arguments = request.map(|request| Value::Object(request.arguments.clone()));
    // Without the declarations a value of `false` is the default (check.ts reads `given` so).
    let given = |document: &Value, name: &str| {
        document
            .get(name)
            .is_some_and(|value| *value != Value::Bool(false))
    };
    if envelope["ok"] == true && operation["effect"] == "destructive" {
        let data = &envelope["data"];
        let Some(committed) = data["committed"].as_bool() else {
            return vec![bad(
                PREVIEW_COMMITTED,
                "a destructive operation reports data.committed",
            )];
        };
        if committed {
            if let Some(arguments) = &arguments
                && !given(arguments, "commit")
            {
                out.push(bad(
                    PREVIEW_COMMITTED_WITHOUT,
                    "committed: true answers a request without commit",
                ));
            }
        } else {
            // an MCP server that knows the party may show no digest, in the data or in the step (ATIP-0041 1.7)
            let unnamed = binding == "mcp"
                && operation["planMemory"].is_object()
                && data.get("planDigest").is_none()
                && next
                    .first()
                    .is_some_and(|step| !has(&step["arguments"], "planDigest"));
            if !unnamed && !data["planDigest"].is_string() {
                out.push(bad(PREVIEW_DIGEST, "a preview answers data.planDigest"));
            }
            if !data["effects"].is_array() {
                out.push(bad(PREVIEW_EFFECTS, "a preview answers data.effects"));
            }
            let Some(step) = next.first() else {
                out.push(bad(
                    PREVIEW_NEXT,
                    "a preview's meta.next leads with the commit step",
                ));
                return out;
            };
            let empty = json!({});
            let step_arguments = if step["arguments"].is_object() {
                &step["arguments"]
            } else {
                &empty
            };
            // where the plan is remembered for the party, the step leaves its digest out (ATIP-0041 1.6)
            let digest_left_out =
                operation["planMemory"].is_object() && !has(step_arguments, "planDigest");
            if step["operation"] != meta["operation"]
                || step_arguments["commit"] != true
                || (!digest_left_out && step_arguments["planDigest"] != data["planDigest"])
            {
                out.push(bad(PREVIEW_NEXT_WRONG, "a preview's meta.next[0] is its operation with commit: true and the planDigest"));
            }
            if let Some(arguments) = &arguments {
                if !same(
                    &omit(step_arguments, &["commit", "planDigest"]),
                    &omit(arguments, &["commit", "planDigest"]),
                ) {
                    out.push(bad(
                        PREVIEW_NEXT_ARGS,
                        "a preview's commit step repeats the request's arguments",
                    ));
                }
                if given(arguments, "commit") {
                    out.push(bad(
                        PREVIEW_COMMIT_IS_PREVIEW,
                        "a request with commit is not a preview",
                    ));
                }
            }
        }
    }
    if envelope["ok"] == false && envelope["error"]["code"] == "PLAN_STALE" {
        match next.first() {
            None => out.push(bad(
                PREVIEW_STALE,
                "PLAN_STALE's meta.next leads with the preview",
            )),
            Some(step) => {
                let empty = json!({});
                let step_arguments = if step["arguments"].is_object() {
                    &step["arguments"]
                } else {
                    &empty
                };
                if step["operation"] != meta["operation"]
                    || has(step_arguments, "commit")
                    || has(step_arguments, "planDigest")
                {
                    out.push(bad(PREVIEW_STALE_WRONG, "PLAN_STALE's meta.next[0] is the preview: the operation without commit and planDigest"));
                }
                if let Some(arguments) = &arguments
                    && !same(
                        step_arguments,
                        &omit(arguments, &["commit", "planDigest", "cursor"]),
                    )
                {
                    out.push(bad(
                        PREVIEW_STALE_ARGS,
                        "PLAN_STALE's preview step repeats the request's other arguments, without its cursor (ATIP-0041 1.3)",
                    ));
                }
            }
        }
    }
    out
}

/// ATIP-0028 1: paging. On `2.0`, `nextCursor` is present exactly when `meta.next` holds the same step with `cursor`.
/// On `2.1`, `meta.page.nextCursor` carries the continuation cursor alone: `meta.next` need not repeat a next-page step,
/// but any step with `cursor` it still includes must match `nextCursor` and the request's arguments.
pub(crate) fn page_problems(envelope: &Value, request: Option<&Request>) -> Vec<String> {
    let meta = &envelope["meta"];
    let page = &meta["page"];
    if !page.is_object() {
        return Vec::new();
    }
    let mut out = Vec::new();
    // A next-page step carries a cursor; a preview's commit step echoes the page's own cursor with `commit: true`
    // (ATIP-0041 1.1) and is no next page.
    let cursor_steps: Vec<&Value> = list(&meta["next"])
        .iter()
        .filter(|step| {
            step["arguments"].as_object().is_some_and(|arguments| {
                arguments.contains_key("cursor")
                    && arguments.get("commit") != Some(&Value::Bool(true))
            })
        })
        .collect();
    if let Some(next_cursor) = page["nextCursor"].as_str() {
        let matching = cursor_steps.iter().any(|step| {
            step["operation"] == meta["operation"] && step["arguments"]["cursor"] == next_cursor
        });
        let wanted = request.map(|request| {
            let mut arguments = request.arguments.clone();
            arguments.insert("cursor".into(), Value::from(next_cursor));
            Value::Object(arguments)
        });
        if !matching && meta["contractVersion"] == "2.0" {
            out.push(bad(
                PAGE_NEXT_MISSING,
                "meta.page.nextCursor is present, but meta.next holds no step of this operation with that cursor",
            ));
        } else if cursor_steps.iter().any(|step| {
            step["operation"] != meta["operation"]
                || step["arguments"]["cursor"] != next_cursor
                || wanted
                    .as_ref()
                    .is_some_and(|wanted| !same(&step["arguments"], wanted))
        }) {
            out.push(bad(
                PAGE_NEXT_ARGUMENTS,
                "the next-page step is the request's arguments plus cursor",
            ));
        }
    } else if !cursor_steps.is_empty() {
        out.push(bad(
            PAGE_CURSOR_STEP,
            "meta.next holds a step with cursor, but meta.page has no nextCursor",
        ));
    }
    if let Some(records) = envelope["data"]["items"].as_array()
        && page["returned"].as_f64() != Some(records.len() as f64)
    {
        out.push(bad(
            PAGE_RETURNED,
            format!(
                "meta.page.returned {} is not the number of records, {}",
                text(&page["returned"]),
                records.len()
            ),
        ));
    }
    out
}

#[cfg(test)]
mod tests {
    use serde_json::{Map, Value, json};

    use super::{PAGE_CURSOR_STEP, PAGE_NEXT_ARGUMENTS, PAGE_NEXT_MISSING, page_problems};
    use crate::check::Request;

    #[test]
    fn a_last_pages_commit_step_keeps_its_cursor_and_is_no_next_page() {
        let page = |next: serde_json::Value| {
            json!({"ok": true, "data": {"items": [{"id": "a"}]},
                "meta": {"operation": "items.prune", "contractVersion": "2.1", "page": {"returned": 1}, "next": next}})
        };
        let cursor_step = |problems: Vec<String>| {
            problems
                .iter()
                .filter(|problem| problem.contains(PAGE_CURSOR_STEP))
                .count()
        };
        let commit = json!([{"operation": "items.prune",
            "arguments": {"cursor": "c2", "commit": true, "planDigest": "sha256:ab"}}]);
        assert_eq!(cursor_step(page_problems(&page(commit), None)), 0);
        let next_page = json!([{"operation": "items.prune", "arguments": {"cursor": "c3"}}]);
        assert_eq!(cursor_step(page_problems(&page(next_page), None)), 1);
    }

    #[test]
    fn next_page_step_is_required_on_2_0_and_optional_but_truthful_on_2_1() {
        let page = |minor: &str, next: Option<Value>| {
            let mut meta = json!({
                "operation": "items.list",
                "contractVersion": minor,
                "page": {"returned": 1, "nextCursor": "c2"}
            });
            if let Some(next) = next {
                meta["next"] = next;
            }
            json!({"ok": true, "data": {"items": [{"id": "a"}]}, "meta": meta})
        };
        let req = Request {
            operation: Some("items.list".into()),
            arguments: Map::from_iter([("limit".into(), json!(1))]),
            ..Request::default()
        };

        // 2.0 requires the next-page step in meta.next
        let missing_2_0 = page_problems(&page("2.0", None), Some(&req));
        assert!(missing_2_0.iter().any(|p| p.contains(PAGE_NEXT_MISSING)));

        // 2.1 omits it cleanly
        assert!(page_problems(&page("2.1", None), Some(&req)).is_empty());

        // 2.1 with a wrong cursor in meta.next still fails
        let wrong_cursor =
            json!([{"operation": "items.list", "arguments": {"limit": 1, "cursor": "other"}}]);
        let problems = page_problems(&page("2.1", Some(wrong_cursor.clone())), Some(&req));
        assert!(problems.iter().any(|p| p.contains(PAGE_NEXT_ARGUMENTS)));

        // 2.1 with a matching cursor but wrong arguments still fails
        let wrong_args =
            json!([{"operation": "items.list", "arguments": {"limit": 2, "cursor": "c2"}}]);
        let problems = page_problems(&page("2.1", Some(wrong_args)), Some(&req));
        assert!(problems.iter().any(|p| p.contains(PAGE_NEXT_ARGUMENTS)));

        // 2.1 with an exact matching step still passes
        let matching =
            json!([{"operation": "items.list", "arguments": {"limit": 1, "cursor": "c2"}}]);
        assert!(page_problems(&page("2.1", Some(matching.clone())), Some(&req)).is_empty());

        // 2.1 with request: None still rejects wrong cursor and accepts matching cursor
        let wrong_no_req = page_problems(&page("2.1", Some(wrong_cursor)), None);
        assert!(wrong_no_req.iter().any(|p| p.contains(PAGE_NEXT_ARGUMENTS)));
        assert!(page_problems(&page("2.1", Some(matching)), None).is_empty());

        // duplicate next-page step where the second has wrong arguments still fails
        let duplicate_bad = json!([
            {"operation": "items.list", "arguments": {"limit": 1, "cursor": "c2"}},
            {"operation": "items.list", "arguments": {"limit": 99, "cursor": "c2"}}
        ]);
        let dup_problems = page_problems(&page("2.1", Some(duplicate_bad)), Some(&req));
        assert!(dup_problems.iter().any(|p| p.contains(PAGE_NEXT_ARGUMENTS)));

        // foreign-operation cursor step when nextCursor is present fails
        let foreign =
            json!([{"operation": "other.list", "arguments": {"limit": 1, "cursor": "c2"}}]);
        let foreign_problems = page_problems(&page("2.1", Some(foreign)), Some(&req));
        assert!(
            foreign_problems
                .iter()
                .any(|p| p.contains(PAGE_NEXT_ARGUMENTS))
        );
    }
}
