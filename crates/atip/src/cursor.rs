//! Paging cursors bound to the request that issued them (ATIP-0028 1).
//!
//! A cursor is one opaque ASCII string. It carries the operation that issued it, the caller it was issued to (when the
//! tool has authenticated callers, ATIP-0007 2.1), a binding to every argument that decides the result set, and the tool's
//! own *position* in the result. It refuses to be resumed by another operation, for other arguments, or for another
//! caller: `CURSOR_INVALID`, `field` `/cursor`, with the reason `FOREIGN` (another operation, another caller, or not a
//! cursor this crate wrote) or `ARGUMENTS_CHANGED`, so changing a filter can never skip or repeat a record without saying
//! so. `EXPIRED` is the tool's to say when it cannot resume the position ([`expired`]).
//!
//! The arguments that bind are every argument of the request except the control arguments (`commit`, `planDigest`,
//! `limit`, `cursor`, `all`, `fields`, ATIP-0019 4.2, ATIP-0028 1.2), whether the caller gave them or a default or an environment
//! variable supplied them, together with the context the request resolved (`meta.context`, ATIP-0001 1.6): a cursor issued
//! for one team does not resume a listing of another team that the same arguments resolved to. The binding is the
//! SHA-256 of the RFC 8785 text ([`crate::jcs`]) of `[arguments, context]`, so the same request gives the same binding
//! in every tool and however it was spelled. [`next_page`] is the step that continues a page: the request's arguments
//! plus `cursor` (ATIP-0028 1.1).
//!
//! The text of a cursor is the crate's to change between releases; a caller never reads it, and a tool never parses one it
//! did not get from [`issue`].

use std::fmt;

use serde_json::{Map, Value};

use crate::error::{Error, Hint, ReasonInfo};
use crate::jcs;
use crate::step::{Step, is_control};

/// The first word of every cursor this crate writes.
const PREFIX: &str = "atip";

/// The digest of the non-control arguments a cursor is bound to: 64 lower-case hex digits.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Binding(String);

impl Binding {
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for Binding {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

/// The binding of a request whose arguments are `arguments` (the whole input document, control arguments included: they
/// are left out) and whose resolved context is `context`. An integer outside ±(2^53-1) cannot be digested exactly and is
/// an error (see [`crate::jcs`]); an input document that passed validation holds none.
pub fn binding(
    arguments: &Map<String, Value>,
    context: &Map<String, Value>,
) -> Result<Binding, jcs::Error> {
    let bound: Map<String, Value> = arguments
        .iter()
        .filter(|(name, _)| !is_control(name))
        .map(|(name, value)| (name.clone(), value.clone()))
        .collect();
    let document = Value::Array(vec![Value::Object(bound), Value::Object(context.clone())]);
    Ok(Binding(jcs::sha256_hex(
        jcs::to_string(&document)?.as_bytes(),
    )))
}

/// Why a cursor was refused (ATIP-0028 1.2).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Reason {
    /// The cursor was issued by another operation or to another caller, or is not a cursor.
    Foreign,
    /// The cursor was issued for other arguments.
    ArgumentsChanged,
    /// The tool cannot resume the position the cursor points at.
    Expired,
}

impl Reason {
    /// The `reason` of the error.
    pub const fn as_str(self) -> &'static str {
        match self {
            Reason::Foreign => "FOREIGN",
            Reason::ArgumentsChanged => "ARGUMENTS_CHANGED",
            Reason::Expired => "EXPIRED",
        }
    }

    fn message(self) -> &'static str {
        match self {
            Reason::Foreign => "the cursor is not one this operation issued to this caller",
            Reason::ArgumentsChanged => "the cursor was issued for other arguments",
            Reason::Expired => "the position the cursor points at can no longer be resumed",
        }
    }

    /// The refusal `CURSOR_INVALID` with this reason and `field` `/cursor`; its hint is prose, the registry's `fix` of the
    /// reason: it repeats no argument of the request (ATIP-0006 1.1).
    pub fn error(self) -> Error {
        let fix = CURSOR_INVALID_REASONS
            .iter()
            .find(|row| row.reason == self.as_str())
            .map_or("", |row| row.fix);
        Error::core("CURSOR_INVALID", self.message())
            .reason(self.as_str())
            .field("/cursor")
            .hint(Hint::text(fix))
    }
}

/// The refusal of a cursor whose position the tool can no longer resume (a record it points after is gone): the crate
/// cannot know, so the tool says it.
pub fn expired() -> Error {
    Reason::Expired.error()
}

/// The reasons of `CURSOR_INVALID` for a tool's code row, sorted by name (ATIP-0002 4.3, 6).
pub const CURSOR_INVALID_REASONS: [ReasonInfo; 3] = [
    ReasonInfo {
        reason: "ARGUMENTS_CHANGED",
        meaning: "the cursor was issued for other arguments: a cursor is bound to every argument of the request that issued it except the control arguments",
        fix: "Repeat the request with the arguments that issued the cursor, or restart without a cursor.",
    },
    ReasonInfo {
        reason: "EXPIRED",
        meaning: "this operation issued the cursor for these arguments but the position it points at can no longer be resumed",
        fix: "Restart the listing without a cursor.",
    },
    ReasonInfo {
        reason: "FOREIGN",
        meaning: "the cursor was issued by another operation or to another caller, or is not a cursor",
        fix: "Pass the nextCursor this same operation returned to you, or restart without a cursor.",
    },
];

/// The step that starts the listing again: the request's arguments without `cursor`.
fn first_page(operation: &str, arguments: &Map<String, Value>) -> Step {
    let rest: Map<String, Value> = arguments
        .iter()
        .filter(|(name, _)| name.as_str() != "cursor")
        .map(|(name, value)| (name.clone(), value.clone()))
        .collect();
    Step::new(operation, rest).reason("the first page")
}

/// The step that continues a page for a tool that declares `2.0` (ATIP-0028 1.1): `operation` with the request's
/// `arguments` (any `cursor` among them replaced) and `"cursor": cursor`. A tool that declares `2.1` carries
/// `meta.page.nextCursor` alone and need not emit this step.
pub fn next_page(operation: &str, arguments: &Map<String, Value>, cursor: &str) -> Step {
    first_page(operation, arguments)
        .with("cursor", cursor)
        .reason("the next page")
}

/// The cursor of the position `position` that `operation` reached in a request with `arguments` and the resolved
/// `context`, issued to `caller` (the authenticated caller, `None` when the tool has none): one ASCII string without
/// whitespace or quotes, so it can be an argv word as it is.
///
/// # Errors
/// `INPUT_INVALID` when `arguments` hold an integer a digest cannot hold exactly ([`binding`]).
pub fn issue(
    operation: &str,
    arguments: &Map<String, Value>,
    context: &Map<String, Value>,
    caller: Option<&str>,
    position: &str,
) -> Result<String, Error> {
    let binding = binding(arguments, context).map_err(digest_error)?;
    let body = format!(
        "{PREFIX}.{}.{}.{}.{}",
        base64(operation),
        caller_digest(caller),
        binding.as_str(),
        base64(position)
    );
    let check = checksum(&body);
    Ok(format!("{body}.{check}"))
}

/// The position `text` points at, when `text` is a cursor `operation` issued to `caller` for a request with `arguments`
/// that resolved `context`.
///
/// # Errors
/// `CURSOR_INVALID`, `field` `/cursor`: `FOREIGN` for a text that is not a cursor of this crate (any change to a cursor
/// included), or was issued by another operation or to another caller; `ARGUMENTS_CHANGED` for one issued for other
/// arguments or another context. `INPUT_INVALID` when `arguments` hold an integer a digest cannot hold exactly.
pub fn resume(
    text: &str,
    operation: &str,
    arguments: &Map<String, Value>,
    context: &Map<String, Value>,
    caller: Option<&str>,
) -> Result<String, Error> {
    let foreign = || Reason::Foreign.error();
    let (body, check) = text.rsplit_once('.').ok_or_else(foreign)?;
    if checksum(body) != check {
        return Err(foreign());
    }
    let parts: Vec<&str> = body.split('.').collect();
    let [prefix, issued_by, issued_to, bound_to, position] = parts[..] else {
        return Err(foreign());
    };
    if prefix != PREFIX
        || bound_to.len() != 64
        || !bound_to
            .bytes()
            .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
    {
        return Err(foreign());
    }
    if unbase64(issued_by).ok_or_else(foreign)? != operation || issued_to != caller_digest(caller) {
        return Err(foreign());
    }
    let position = unbase64(position).ok_or_else(foreign)?;
    let binding = binding(arguments, context).map_err(digest_error)?;
    if bound_to != binding.as_str() {
        return Err(Reason::ArgumentsChanged.error());
    }
    Ok(position)
}

fn digest_error(error: jcs::Error) -> Error {
    Error::core("INPUT_INVALID", error.to_string())
}

/// The part of a cursor that names its caller: the first 16 hex digits of the SHA-256 of the caller, `-` for none.
fn caller_digest(caller: Option<&str>) -> String {
    caller.map_or_else(|| "-".to_string(), checksum)
}

/// The first 16 hex digits of the SHA-256 of `body`: any change to a cursor is found before it is read.
fn checksum(body: &str) -> String {
    jcs::sha256_hex(body.as_bytes()).chars().take(16).collect()
}

const ALPHABET: &str = "ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";

/// `text` in base64url without padding.
fn base64(text: &str) -> String {
    let alphabet = ALPHABET.as_bytes();
    let sextet = |n: u32, shift: u32| {
        char::from(
            alphabet
                .get(usize::try_from((n >> shift) & 63).unwrap_or(0))
                .copied()
                .unwrap_or(b'A'),
        )
    };
    let mut out = String::new();
    for chunk in text.as_bytes().chunks(3) {
        let byte = |at: usize| chunk.get(at).copied().map_or(0, u32::from);
        let n = (byte(0) << 16) | (byte(1) << 8) | byte(2);
        out.push(sextet(n, 18));
        out.push(sextet(n, 12));
        if chunk.len() > 1 {
            out.push(sextet(n, 6));
        }
        if chunk.len() > 2 {
            out.push(sextet(n, 0));
        }
    }
    out
}

/// The text `base64` wrote, or `None` for anything else, including bytes that are not UTF-8.
fn unbase64(text: &str) -> Option<String> {
    let mut values: Vec<u32> = Vec::new();
    for c in text.chars() {
        values.push(u32::try_from(ALPHABET.find(c)?).ok()?);
    }
    if values.len() % 4 == 1 {
        return None;
    }
    let mut bytes: Vec<u8> = Vec::new();
    for chunk in values.chunks(4) {
        let value = |at: usize| chunk.get(at).copied().unwrap_or(0);
        let n = (value(0) << 18) | (value(1) << 12) | (value(2) << 6) | value(3);
        bytes.push(u8::try_from((n >> 16) & 0xff).ok()?);
        if chunk.len() > 2 {
            bytes.push(u8::try_from((n >> 8) & 0xff).ok()?);
        }
        if chunk.len() > 3 {
            bytes.push(u8::try_from(n & 0xff).ok()?);
        }
    }
    String::from_utf8(bytes).ok()
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn arguments(value: Value) -> Map<String, Value> {
        value.as_object().cloned().expect("an object")
    }

    fn refusal(error: &Error) -> (&'static str, Option<&'static str>, Option<&str>) {
        (error.code(), error.reason_name(), error.field_pointer())
    }

    fn none() -> Map<String, Value> {
        Map::new()
    }

    #[test]
    fn a_cursor_resumes_the_position_for_the_same_operation_arguments_context_and_caller() {
        let request = arguments(json!({"team": "core", "limit": 2}));
        let context = arguments(json!({"org": "acme"}));
        let cursor =
            issue("members.list", &request, &context, Some("ada"), "member:2").expect("issued");
        assert!(
            cursor.is_ascii() && !cursor.contains(char::is_whitespace),
            "{cursor}"
        );
        // Control arguments do not bind: the next request may change the page size, the projection, or carry the cursor.
        let next = arguments(
            json!({"team": "core", "limit": 50, "fields": ["id"], "all": false, "cursor": cursor}),
        );
        assert_eq!(
            resume(&cursor, "members.list", &next, &context, Some("ada")),
            Ok("member:2".to_string())
        );
    }

    #[test]
    fn a_cursor_of_another_operation_or_caller_or_a_made_up_one_is_foreign() {
        let request = arguments(json!({"team": "core"}));
        let cursor = issue("members.list", &request, &none(), Some("ada"), "p").expect("issued");
        for (text, operation, caller) in [
            (cursor.as_str(), "members.roster", Some("ada")),
            (cursor.as_str(), "members.list", Some("grace")),
            (cursor.as_str(), "members.list", None),
            ("", "members.list", Some("ada")),
            ("bWVtYmVyOjI", "members.list", Some("ada")),
            ("a.b.c.d.e.f", "members.list", Some("ada")),
        ] {
            let error = resume(text, operation, &request, &none(), caller).expect_err(text);
            assert_eq!(
                refusal(&error),
                ("CURSOR_INVALID", Some("FOREIGN"), Some("/cursor")),
                "{text}"
            );
            assert!(error.refused() && !error.retryable());
        }
        let mut tampered = cursor;
        tampered.insert(5, 'x');
        assert_eq!(
            resume(&tampered, "members.list", &request, &none(), Some("ada"))
                .expect_err("changed")
                .reason_name(),
            Some("FOREIGN"),
            "any change to a cursor is found before it is read"
        );
    }

    #[test]
    fn a_cursor_for_other_arguments_is_arguments_changed_and_its_hint_says_to_restart_the_listing()
    {
        let request = arguments(json!({"team": "core", "tag": ["a", "b"]}));
        let cursor = issue("members.list", &request, &none(), None, "p").expect("issued");
        let other = arguments(json!({"team": "ops", "tag": ["a", "b"], "cursor": cursor}));
        let error =
            resume(&cursor, "members.list", &other, &none(), None).expect_err("another team");
        assert_eq!(
            refusal(&error),
            ("CURSOR_INVALID", Some("ARGUMENTS_CHANGED"), Some("/cursor"))
        );
        let hint = error.hint_value().expect("a hint");
        assert_eq!(hint.operation, None, "prose: it repeats no argument");
        assert_eq!(hint.arguments, None);
        assert!(
            hint.text
                .as_deref()
                .is_some_and(|text| text.contains("restart"))
        );
        let reordered = arguments(json!({"tag": ["a", "b"], "team": "core"}));
        assert!(
            resume(&cursor, "members.list", &reordered, &none(), None).is_ok(),
            "member order carries no meaning"
        );
        let reversed = arguments(json!({"team": "core", "tag": ["b", "a"]}));
        assert_eq!(
            resume(&cursor, "members.list", &reversed, &none(), None)
                .expect_err("order of a list")
                .reason_name(),
            Some("ARGUMENTS_CHANGED")
        );
    }

    #[test]
    fn a_cursor_resumed_where_the_request_resolves_another_context_is_arguments_changed() {
        let given = arguments(json!({"team": "core"}));
        let cursor = issue(
            "members.list",
            &given,
            &arguments(json!({"org": "acme"})),
            None,
            "p",
        )
        .expect("issued");
        // The same arguments in an environment that resolves another organisation: the context binds too.
        assert_eq!(
            resume(
                &cursor,
                "members.list",
                &given,
                &arguments(json!({"org": "other"})),
                None
            )
            .expect_err("another context")
            .reason_name(),
            Some("ARGUMENTS_CHANGED")
        );
    }

    #[test]
    fn the_binding_is_the_digest_of_the_canonical_text_so_spelling_does_not_matter() {
        let a = binding(
            &arguments(json!({"n": 1, "ratio": 0.5, "team": "core", "limit": 2})),
            &none(),
        )
        .expect("digest");
        let b: Map<String, Value> =
            serde_json::from_str(r#"{"team":"core","ratio":5e-1,"n":1.0,"cursor":"x"}"#)
                .expect("JSON");
        assert_eq!(a, binding(&b, &none()).expect("digest"));
        assert_eq!(a.as_str().len(), 64);
        binding(&arguments(json!({"n": 9_007_199_254_740_993_i64})), &none()).unwrap_err();
    }

    #[test]
    fn the_next_page_step_is_the_request_plus_the_cursor() {
        let request = arguments(
            json!({"team": "core", "limit": 2, "fields": ["profile.name", "owners[].email"], "cursor": "old"}),
        );
        let step = next_page("members.list", &request, "NEW");
        assert_eq!(step.operation, "members.list");
        assert_eq!(
            step.arguments,
            arguments(
                json!({"team": "core", "limit": 2, "fields": ["profile.name", "owners[].email"], "cursor": "NEW"})
            )
        );
        assert_eq!(step.reason.as_deref(), Some("the next page"));
        assert_eq!(
            step.to_argv(),
            [
                "members",
                "list",
                "--limit=2",
                "--cursor=NEW",
                "--fields=profile.name,owners[].email",
                "--input={\"team\":\"core\"}",
                "--json"
            ]
            .map(String::from)
        );
    }

    #[test]
    fn an_expired_position_is_the_tools_to_say() {
        let error = expired();
        assert_eq!(
            refusal(&error),
            ("CURSOR_INVALID", Some("EXPIRED"), Some("/cursor"))
        );
        assert!(
            error.hint_value().is_some_and(|hint| hint.step().is_none()),
            "the hint is prose: it repeats no argument of the request"
        );
        for reason in CURSOR_INVALID_REASONS {
            assert!(!reason.fix.is_empty() && !reason.meaning.is_empty());
        }
        let names: Vec<&str> = CURSOR_INVALID_REASONS
            .iter()
            .map(|reason| reason.reason)
            .collect();
        let mut sorted = names.clone();
        sorted.sort_unstable();
        assert_eq!(names, sorted);
    }

    #[cfg(feature = "validate")]
    #[test]
    fn a_refusal_and_the_next_page_step_are_valid_documents() {
        let request = arguments(json!({"team": "core"}));
        let error = Reason::ArgumentsChanged.error();
        let value = serde_json::to_value(&error).expect("JSON");
        assert_eq!(
            crate::schema::problems(crate::schema::Shape::Error, &value),
            Vec::<String>::new(),
            "{value}"
        );
        let step = serde_json::to_value(next_page("members.list", &request, "c")).expect("JSON");
        assert_eq!(
            crate::schema::problems(crate::schema::Shape::Step, &step),
            Vec::<String>::new(),
            "{step}"
        );
    }
}
