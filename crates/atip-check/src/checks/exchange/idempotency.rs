//! The checks of a request sent again: dry run, idempotency and idempotency keys, and what counts as the same answer.

use serde_json::{Map, Value, json};

use super::{
    listed_request, missing, operations_where, takes, takes_dry_run_and_key, unexplained,
    works_with_key,
};
use crate::checks::{Ctx, Res};
use crate::driver::{Answer, Request};
use crate::report::CheckResult;

/// `L2.dry-run`: a request with `dryRun: true` succeeds and changes nothing (ATIP-0042 1, ATIP-0008 2).
pub(crate) fn dry_run(ctx: &mut Ctx<'_>) -> Res<()> {
    const ID: &str = "L2.dry-run";
    let ops = operations_where(ctx, |_, arguments| takes(arguments, "dryRun"));
    if ops.is_empty() {
        ctx.set(ID, CheckResult::Unsupported);
        return Ok(());
    }
    for op in ops {
        let Some(request) = listed_request(ctx, &op) else {
            missing(
                ctx,
                ID,
                format!("{op} takes dryRun and the fixture lists no request of it"),
            );
            continue;
        };
        let answer = ctx.send(&request.with("dryRun", json!(true)).measured())?;
        if ctx.listed_ok(ID, &answer) && !answer.changes.is_empty() {
            ctx.fail_at(
                ID,
                &answer,
                format!("a dry run changed {}", answer.changes.join(", ")),
            );
        }
    }
    Ok(())
}

/// `L2.dry-run-key`: a dry run neither reserves its `idempotencyKey` nor is compared with one: the write under the key of
/// a dry run does the work, and a dry run under the key of a write is no `IDEMPOTENCY_KEY_CONFLICT` (ATIP-0043 1 step 7).
pub(crate) fn dry_run_key(ctx: &mut Ctx<'_>) -> Res<()> {
    const ID: &str = "L2.dry-run-key";
    let ops = operations_where(ctx, takes_dry_run_and_key);
    if ops.is_empty() {
        ctx.set(ID, CheckResult::Unsupported);
        return Ok(());
    }
    for op in ops {
        let Some(request) = listed_request(ctx, &op) else {
            missing(
                ctx,
                ID,
                format!(
                    "{op} takes dryRun and idempotencyKey and the fixture lists no request of it"
                ),
            );
            continue;
        };
        let write = request
            .clone()
            .with("idempotencyKey", json!("atip-check-key-3"));
        let dry = write.clone().with("dryRun", json!(true));
        let tried = ctx.send(&dry)?;
        ctx.keep(&tried);
        if !ctx.listed_ok(ID, &tried) {
            continue;
        }
        let done = ctx.send_after(&tried, &write.measured())?;
        if !done.succeeded() {
            ctx.fail_at(
                ID,
                &done,
                format!(
                    "the write under the key of a dry run answered {}, not its own answer",
                    done.outcome_words()
                ),
            );
            continue;
        }
        if done.changes.is_empty() && identity(&done) == identity(&tried) {
            // The report of the dry run may be a replay, or what this write answers anyway: a write without a key tells.
            let plain = ctx.send(&request.measured())?;
            if plain.succeeded()
                && (!plain.changes.is_empty() || identity(&plain) != identity(&tried))
            {
                ctx.fail_at(
                    ID,
                    &done,
                    "the write under the key of a dry run answered the dry run's report and did nothing",
                );
                continue;
            }
        }
        // the state has changed, so the dry run may be refused by a precondition: only the key must not refuse it
        let again = ctx.send_after(&tried, &dry)?;
        if again.code() == Some("IDEMPOTENCY_KEY_CONFLICT") {
            ctx.fail_at(
                ID,
                &again,
                "a dry run under the key of a write was compared with the write",
            );
        }
    }
    Ok(())
}

/// `L1.idempotency`: each `ok` request of a `write` operation repeated in the state it left: `replay-safe` and
/// `content-keyed` change nothing more, `once` is refused and changes nothing (ATIP-0008 3).
pub(crate) fn idempotency(ctx: &mut Ctx<'_>) -> Res<()> {
    const ID: &str = "L1.idempotency";
    let writes = operations_where(ctx, |op, _| {
        op["effect"] == "write" && op["async"].is_null()
    });
    if writes.is_empty() {
        ctx.set(ID, CheckResult::Unsupported);
        return Ok(());
    }
    let mut any = false;
    for op in writes {
        let Some(invocation) = ctx.fixture.entries(&op).ok.first().cloned() else {
            continue;
        };
        any = true;
        let request = Request::new(op.clone(), invocation.arguments);
        let first = ctx.send(&request)?;
        ctx.keep(&first);
        if !ctx.listed_ok(ID, &first) {
            continue;
        }
        let second = ctx.send_after(&first, &request.clone().measured())?;
        let class = ctx
            .op(&op)
            .and_then(|doc| doc["idempotency"].as_str())
            .unwrap_or_default()
            .to_string();
        let more = unexplained(ctx, &op, &second);
        match class.as_str() {
            "replay-safe" | "content-keyed" => {
                if !second.succeeded() {
                    ctx.fail_at(
                        ID,
                        &second,
                        format!("a {class} repeat answered {}", second.outcome_words()),
                    );
                } else if !more.is_empty() {
                    ctx.fail_at(
                        ID,
                        &second,
                        format!("a {class} repeat changed {}", more.join(", ")),
                    );
                }
            }
            "once" if (!second.refused() || !second.changes.is_empty()) => {
                ctx.fail_at(
                    ID,
                    &second,
                    format!(
                        "a once repeat answered {} and changed {:?}",
                        second.outcome_words(),
                        second.changes
                    ),
                );
            }
            _ => {}
        }
    }
    if !any {
        ctx.no_subject(
            ID,
            "the fixture lists no ok request of a write operation",
            |whole| {
                whole.operation_ids().iter().any(|op| {
                    whole.effect(op) == "write" && !whole.fixture.entries(op).ok.is_empty()
                })
            },
        );
    }
    Ok(())
}

/// What identifies an answer's result: `meta.work.id` of accepted work, else its `data`.
fn identity(answer: &Answer) -> Value {
    match answer.meta()["work"]["id"].as_str() {
        Some(id) => json!(id),
        None => answer.data().cloned().unwrap_or_default(),
    }
}

/// Whether `repeat` returns the answer of `first`, but for a secret the tool shows once ([`repeats_data`]).
pub(crate) fn returns_first(
    catalog: &atip::Catalog,
    op: &str,
    first: &Answer,
    repeat: &Answer,
) -> bool {
    repeats_data(catalog, op, &identity(first), &identity(repeat))
}

/// Whether one of two answers sent at once returns the other, since either may have been the first.
pub(crate) fn answer_one(catalog: &atip::Catalog, op: &str, one: &Answer, other: &Answer) -> bool {
    returns_first(catalog, op, one, other) || returns_first(catalog, op, other, one)
}

/// Whether `repeat` is `first`, the `data` of an answer of `op`, but for a secret the tool shows once and does not keep: an
/// optional member that is a string of `format: "password"`, or holds one, may be missing (ATIP-0043 1 step 3).
pub(crate) fn repeats_data(
    catalog: &atip::Catalog,
    op: &str,
    first: &Value,
    repeat: &Value,
) -> bool {
    if first == repeat {
        return true;
    }
    let Some(operation) = catalog.operation(op) else {
        return false;
    };
    let schemas = catalog.schemas.get(op).map(|answer| &answer["schemas"]);
    let Some(schemas) = schemas.and_then(Value::as_object) else {
        return false;
    };
    let outputs: Vec<&Value> = atip::catalog::list(&operation["outputs"])
        .iter()
        .filter_map(|output| schemas.get(atip::catalog::name_of_ref(output["schemaRef"].as_str()?)))
        .collect();
    repeats(schemas, &outputs, first, repeat)
}

/// Whether `repeat` is `first`, a value of one of the schemas `nodes`, without a member that may be left out.
fn repeats(schemas: &Map<String, Value>, nodes: &[&Value], first: &Value, repeat: &Value) -> bool {
    let (Some(whole), Some(part)) = (first.as_object(), repeat.as_object()) else {
        return first == repeat;
    };
    let shapes = shapes(schemas, nodes);
    part.keys().all(|name| whole.contains_key(name))
        && whole.iter().all(|(name, value)| {
            let holding = || shapes.iter().filter(|it| !it["properties"][name].is_null());
            let members: Vec<&Value> = holding().map(|it| &it["properties"][name]).collect();
            match part.get(name) {
                Some(other) => repeats(schemas, &members, value, other),
                None => {
                    let required = holding().any(|it| {
                        atip::catalog::list(&it["required"])
                            .iter()
                            .any(|it| it == name)
                    });
                    !required && members.iter().any(|it| holds_secret(schemas, it))
                }
            }
        })
}

/// The schemas `nodes` stand for: each itself, what its `$ref` names and the arms of its unions and intersections.
fn shapes<'s>(schemas: &'s Map<String, Value>, nodes: &[&'s Value]) -> Vec<&'s Value> {
    let mut todo = nodes.to_vec();
    let mut seen: Vec<&Value> = Vec::new();
    while let Some(node) = todo.pop() {
        if seen.iter().any(|it| std::ptr::eq(*it, node)) {
            continue;
        }
        seen.push(node);
        if let Some(name) = node["$ref"].as_str() {
            todo.extend(schemas.get(atip::catalog::name_of_ref(name)));
        }
        for arms in ["anyOf", "oneOf", "allOf"] {
            todo.extend(atip::catalog::list(&node[arms]));
        }
    }
    seen
}

/// Whether `node`, or a schema it reaches, is a string of `format: "password"`.
fn holds_secret(schemas: &Map<String, Value>, node: &Value) -> bool {
    let mut found = false;
    let reached = atip::catalog::reach(schemas, &atip::catalog::schema_refs(node));
    for schema in std::iter::once(node).chain(reached.iter().filter_map(|name| schemas.get(name))) {
        atip::catalog::walk_schemas(schema, &mut |it| {
            found |= it.get("format").is_some_and(|format| format == "password");
        });
    }
    found
}

/// The payloads other than `arguments` to send with its key, best first, because a tool validates its input and may look
/// up what it names before it compares the key (ATIP-0024 1.1). The first of the requests `listed` that differs is
/// alone, since the fixture says the tool accepts it. Else each is `arguments` with one value changed inside its domain:
/// an argument without a domain goes first, then one whose domain gives no form, then a string of a given form, which
/// may name an object, and `id` and `parent` last.
fn other_payloads(
    declared: &[Value],
    arguments: &Map<String, Value>,
    listed: &[&Map<String, Value>],
) -> Vec<OtherPayload> {
    let argument = |name: &str| {
        declared
            .iter()
            .find(|argument| atip::catalog::name_of(argument) == name)
    };
    let payload = |document: &Map<String, Value>| -> Map<String, Value> {
        document
            .iter()
            .filter(|(name, value)| {
                !atip::step::is_control(name)
                    && name.as_str() != "idempotencyKey"
                    && !argument(name).is_some_and(|it| atip::catalog::is_default(it, value))
            })
            .map(|(name, value)| (name.clone(), value.clone()))
            .collect()
    };
    let given = payload(arguments);
    if let Some(other) = listed.iter().find(|other| payload(other) != given) {
        return vec![OtherPayload::Listed((*other).clone())];
    }
    let mut values: Vec<_> = given
        .iter()
        .filter_map(|(name, value)| {
            let argument = argument(name)?;
            let domain = &argument["domain"];
            let rank = match name.as_str() {
                "id" | "parent" => 3,
                _ if !domain["pattern"].is_null() || !domain["format"].is_null() => 2,
                _ => u8::from(!domain.is_null()),
            };
            Some((rank, name, value_beside(argument, value)?))
        })
        .collect();
    values.sort_by_key(|(rank, ..)| *rank);
    values
        .into_iter()
        .map(|(_, name, value)| {
            let mut other = arguments.clone();
            other.insert(name.clone(), value);
            OtherPayload::Made(other)
        })
        .collect()
}

/// A payload to send with a key that is bound to another.
#[derive(Debug, Clone, PartialEq)]
enum OtherPayload {
    /// A request the fixture lists as accepted.
    Listed(Map<String, Value>),
    /// One the checker made, which the tool may refuse for a value before it compares the key.
    Made(Map<String, Value>),
}

/// Whether `answer` may refuse the request for what it holds or names, before the tool came to compare the key.
fn refused_for_the_input(answer: &Answer) -> bool {
    answer.refused()
        && answer.field() != Some("/idempotencyKey")
        && answer
            .code()
            .and_then(atip::condition_of)
            .is_some_and(|condition| {
                matches!(
                    condition,
                    atip::Condition::Invalid | atip::Condition::Denied | atip::Condition::NotFound
                )
            })
}

/// `text` with the letters and digits at the end of its last word, `most` of them, replaced by others of their kind, so that a
/// code, a UUID or a hexadecimal digest keeps its form and an id its prefix.
pub(crate) fn beside(text: &str, most: usize) -> Option<String> {
    let mut bytes = text.as_bytes().to_vec();
    let word = bytes
        .iter_mut()
        .rev()
        .skip_while(|it| !it.is_ascii_alphanumeric())
        .take_while(|it| it.is_ascii_alphanumeric());
    for byte in word.take(most) {
        *byte = match *byte {
            digit @ b'0'..=b'9' => b'9' - (digit - b'0'),
            first @ (b'a' | b'A') => first + 1,
            other => other - 1,
        };
    }
    String::from_utf8(bytes).ok().filter(|other| other != text)
}

/// Another value than `value` that `argument` accepts, as far as its domain tells.
fn value_beside(argument: &Value, value: &Value) -> Option<Value> {
    let domain = &argument["domain"];
    let made = match value {
        _ if atip::catalog::value_type_of(argument) == "enum" => {
            atip::catalog::list(&argument["possibleValues"])
                .iter()
                .filter(|other| *other != value)
                .cloned()
                .collect()
        }
        Value::String(text) => {
            let mut shorter = text.clone();
            shorter.pop();
            let mut made: Vec<Value> = beside(text, 1).into_iter().map(Value::String).collect();
            made.extend([json!(format!("{text}z")), json!(shorter)]);
            made
        }
        Value::Number(number) => {
            let number = number.as_i64()?;
            vec![json!(number + 1), json!(number - 1)]
        }
        _ => return None,
    };
    made.into_iter()
        .find(|other| domain.is_null() || atip::domain::admits(domain, other) == Ok(true))
}

/// `L2.idempotency-key`: a repeated key with the same payload answers the first answer and changes nothing, a pair sent
/// at once with a fresh key answers one result, and the key with another payload is `IDEMPOTENCY_KEY_CONFLICT` at
/// `/idempotencyKey` (ATIP-0043 1).
pub(crate) fn idempotency_key(ctx: &mut Ctx<'_>) -> Res<()> {
    const ID: &str = "L2.idempotency-key";
    let ops = operations_where(ctx, works_with_key);
    if ops.is_empty() {
        ctx.set(ID, CheckResult::Unsupported);
        return Ok(());
    }
    let catalog = ctx.catalog.clone().unwrap_or_default();
    for op in ops {
        let Some(request) = listed_request(ctx, &op) else {
            missing(
                ctx,
                ID,
                format!("{op} takes idempotencyKey and the fixture lists no request of it"),
            );
            continue;
        };
        let keyed = |key: &str| request.clone().with("idempotencyKey", json!(key));
        let first = ctx.send(&keyed("atip-check-key-1"))?;
        ctx.keep(&first);
        if !ctx.listed_ok(ID, &first) {
            continue;
        }
        let repeat = ctx.send_after(&first, &keyed("atip-check-key-1").measured())?;
        if !repeat.succeeded() || !returns_first(&catalog, &op, &first, &repeat) {
            ctx.fail_at(
                ID,
                &repeat,
                format!(
                    "the repeated key answered {}, not the first answer",
                    repeat.outcome_words()
                ),
            );
        } else if !repeat.changes.is_empty() {
            ctx.fail_at(
                ID,
                &repeat,
                format!("the repeated key changed {}", repeat.changes.join(", ")),
            );
        }
        let twice = [keyed("atip-check-key-2"), keyed("atip-check-key-2")];
        let pair = ctx.send_together(None, &twice)?;
        if pair.iter().any(|answer| !answer.succeeded())
            || !answer_one(&catalog, &op, &pair[0], &pair[1])
        {
            ctx.fail_at(
                ID,
                &pair[1],
                "two requests with one fresh key at once answered two results",
            );
        }
        let ok = ctx.fixture.entries(&op).ok.clone();
        let listed: Vec<_> = ok.iter().map(|ok| &ok.arguments).collect();
        let mut judged = false;
        for (at, payload) in other_payloads(&ctx.arguments(&op), &request.arguments, &listed)
            .into_iter()
            .enumerate()
        {
            let (arguments, made) = match payload {
                OtherPayload::Listed(arguments) => (arguments, false),
                OtherPayload::Made(arguments) => (arguments, true),
            };
            let mut other = request.clone();
            other.arguments = arguments;
            let under = |key: String| other.clone().with("idempotencyKey", json!(key));
            let other = ctx.send_after(&first, &under("atip-check-key-1".to_string()))?;
            if made && refused_for_the_input(&other) {
                // refused the same under a key of its own, the payload is what the tool does not take
                let fresh = ctx.send_after(&first, &under(format!("atip-check-key-3-{at}")))?;
                if fresh.code() == other.code() && fresh.field() == other.field() {
                    continue;
                }
            }
            judged = true;
            if other.code() != Some("IDEMPOTENCY_KEY_CONFLICT")
                || other.field() != Some("/idempotencyKey")
            {
                ctx.fail_at(
                    ID,
                    &other,
                    format!("the key with another payload answered {}, not IDEMPOTENCY_KEY_CONFLICT at /idempotencyKey", other.outcome_words()),
                );
            }
            break;
        }
        if !judged {
            ctx.note(
                ID,
                format!("{op}: the key was not judged with another payload: the operation accepts none the checker can make, and the fixture lists no second ok request"),
            );
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::{OtherPayload, beside, other_payloads, repeats};

    #[test]
    fn another_payload_is_one_the_input_accepts() {
        let channel = json!({"name": "channel", "domain": {"pattern": "^ch_[0-9]{4}$"}});
        let id = json!({"name": "id"});
        let mode = json!({"name": "mode", "valueType": "enum", "possibleValues": ["fast", "slow"]});
        let note = json!({"name": "note"});
        let size =
            json!({"name": "size", "valueType": "integer", "domain": {"minimum": 1, "maximum": 9}});
        let code = json!({"name": "code", "domain": {"maxLength": 3}});
        let declared = [channel, id, mode, note, size, code];
        let other = |given: serde_json::Value, listed: serde_json::Value| {
            let listed: Vec<_> = listed
                .as_array()
                .unwrap()
                .iter()
                .filter_map(|it| it.as_object())
                .collect();
            other_payloads(&declared, given.as_object().unwrap(), &listed)
                .into_iter()
                .map(|payload| match payload {
                    OtherPayload::Listed(it) | OtherPayload::Made(it) => {
                        serde_json::Value::Object(it)
                    }
                })
                .collect::<Vec<_>>()
        };
        // a value of a given form, which may name an object, goes after the others
        assert_eq!(
            other(json!({"channel": "ch_0001", "note": "a"}), json!([])),
            [
                json!({"channel": "ch_0001", "note": "b"}),
                json!({"channel": "ch_0008", "note": "a"})
            ]
        );
        assert_eq!(
            other(json!({"mode": "fast"}), json!([])),
            [json!({"mode": "slow"})]
        );
        // an integer at its maximum and a string at its greatest length
        assert_eq!(other(json!({"size": 9}), json!([])), [json!({"size": 8})]);
        assert_eq!(
            other(json!({"code": "---"}), json!([])),
            [json!({"code": "--"})]
        );
        // no domain before a domain, and an id after both
        assert_eq!(
            other(json!({"id": "alpha", "note": "a", "size": 3}), json!([])),
            [
                json!({"id": "alpha", "note": "b", "size": 3}),
                json!({"id": "alpha", "note": "a", "size": 4}),
                json!({"id": "alphb", "note": "a", "size": 3})
            ]
        );
        // the fixture's own second request, not one that differs only in its key
        assert_eq!(
            other(
                json!({"channel": "ch_0001"}),
                json!([{"channel": "ch_0001", "idempotencyKey": "k"}, {"channel": "ch_0002"}])
            ),
            [json!({"channel": "ch_0002"})]
        );
    }

    #[test]
    fn a_value_beside_another_keeps_its_form() {
        for (given, most, other) in [
            ("WDJB-MJHT", 1, "WDJB-MJHS"),
            (
                "app_0193a1c0-7a12-7000-8000-00000000000f",
                8,
                "app_0193a1c0-7a12-7000-8000-00009999999e",
            ),
            ("w-0", 8, "w-9"),
            ("é a)", 1, "é b)"),
        ] {
            assert_eq!(beside(given, most).as_deref(), Some(other));
        }
        assert_eq!(beside("é", 1), None);
    }

    #[test]
    fn a_repeat_may_lack_only_an_optional_member_that_holds_a_secret() {
        let schemas = json!({
            "Invite": {"type": "object", "required": ["id", "pin"], "properties": {
                "id": {"type": "string"},
                "note": {"type": "string"},
                "pin": {"type": "string", "format": "password"},
                "code": {"type": "string", "format": "password"},
                "signIn": {"anyOf": [{"$ref": "#/schemas/SignIn"}, {"type": "null"}]},
            }},
            "SignIn": {"type": "object", "properties": {"url": {"type": "string", "format": "password"}}},
        });
        let schemas = schemas.as_object().unwrap();
        let first =
            json!({"id": "i-1", "note": "n", "pin": "1", "code": "c", "signIn": {"url": "u"}});
        let same = |change: &dyn Fn(&mut serde_json::Map<String, serde_json::Value>)| {
            let mut repeat = first.clone();
            change(repeat.as_object_mut().unwrap());
            repeats(schemas, &[&schemas["Invite"]], &first, &repeat)
        };
        assert!(same(&|_| ()));
        assert!(same(&|it| {
            it.remove("code");
            it.remove("signIn");
        }));
        assert!(same(&|it| it["signIn"] = json!({})));
        // no secret, a required one, another value, a member the first lacked
        assert!(!same(&|it| drop(it.remove("note"))));
        assert!(!same(&|it| drop(it.remove("pin"))));
        assert!(!same(&|it| it["code"] = json!("d")));
        assert!(!same(&|it| drop(it.insert("more".to_string(), json!(1)))));
    }
}
