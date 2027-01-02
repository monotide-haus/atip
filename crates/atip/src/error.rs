//! The error object (ATIP-0002 1) and the registry rows a tool keeps (ATIP-0002 5 and 6, ATIP-0003 1).
//!
//! A failure is an [`Error`]: a stable `code` (what a caller branches on), `refused` (whether the operation started),
//! `retryable`, a `message`, and the optional members of ATIP-0002 1.1: `reason`, `field` (an RFC 6901 JSON Pointer into
//! the input document), `hint` ([`Hint`], prose or a recovery step), `expected`, `received`, `suggestions` and
//! `details`. `refused` and `retryable` are never chosen where the error is built: they come from the code's row in the
//! tool's table of [`CodeInfo`] rows ([`Error::new`]) or, for a core code, from the core table ([`Error::core`]), so one
//! code has one outcome on every binding (ATIP-0002 5.2).
//!
//! The crate owns the shapes and the tool owns the table: which codes exist, what they mean and fix, and their reasons.
//! A row of a tool's own code is built with [`CodeInfo::of`], which takes `refused` and `retryable` from the code's
//! condition; a core code's with [`CodeInfo::core`].

use std::collections::BTreeMap;
use std::fmt;

use serde::ser::SerializeMap;
use serde::{Deserialize, Serialize, Serializer};
use serde_json::{Map, Value};

use crate::condition::core_code;
use crate::outcome::Outcome;
use crate::step::Step;

/// One reason registered under an error code (ATIP-0002 6): a situation under the code that needs another recovery. It
/// shares its code's `refused` and `retryable`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct ReasonInfo {
    /// UPPER_SNAKE_CASE, unique within its code.
    pub reason: &'static str,
    pub meaning: &'static str,
    /// What the caller does next in this situation.
    pub fix: &'static str,
}

/// One row of a tool's error registry (ATIP-0002 5.1): `{code, refused, retryable, verdict?, meaning, fix, reasons?}`,
/// serialized as `schema/registry-entry.schema.json`. Build a tool's own row with [`CodeInfo::of`] and a core code's with
/// [`CodeInfo::core`], so that `refused` and `retryable` are the condition's; [`CodeInfo::verdict`] marks a `FAILED` code
/// that reports a negative domain verdict.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct CodeInfo {
    pub code: &'static str,
    /// True when the operation did not start and nothing changed; fixed by the code's condition.
    pub refused: bool,
    /// True only where repeating the same request unchanged can succeed.
    pub retryable: bool,
    /// A `FAILED` code whose operation ran to completion and reports a negative domain verdict (ATIP-0002 5.1): HTTP 422,
    /// not 500. Left out at its default `false`.
    #[serde(skip_serializing_if = "is_false")]
    pub verdict: bool,
    pub meaning: &'static str,
    /// One imperative sentence telling the caller what to do about the code.
    pub fix: &'static str,
    /// The reasons registered under the code, sorted by name (empty: the code has none).
    #[serde(skip_serializing_if = "<[ReasonInfo]>::is_empty")]
    pub reasons: &'static [ReasonInfo],
}

/// For `skip_serializing_if`, which passes a reference.
fn is_false(flag: &bool) -> bool {
    !*flag
}

/// One row of a tool's warning registry (ATIP-0003 1): no `refused` and no retryability.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct WarningInfo {
    pub code: &'static str,
    pub meaning: &'static str,
    /// One sentence telling the caller what to do about the warning.
    pub fix: &'static str,
}

/// The row of `code` in `table`, which MUST be sorted by code.
pub fn find_code<'t>(table: &'t [CodeInfo], code: &str) -> Option<&'t CodeInfo> {
    table
        .binary_search_by(|info| info.code.cmp(code))
        .ok()
        .map(|index| &table[index])
}

/// The row of `code` in the warning `table`, which MUST be sorted by code.
pub fn find_warning<'t>(table: &'t [WarningInfo], code: &str) -> Option<&'t WarningInfo> {
    table
        .binary_search_by(|info| info.code.cmp(code))
        .ok()
        .map(|index| &table[index])
}

impl CodeInfo {
    /// The reason named `reason` registered under this code.
    pub fn find_reason(&self, reason: &str) -> Option<&'static ReasonInfo> {
        self.reasons.iter().find(|info| info.reason == reason)
    }
}

impl ReasonInfo {
    /// The reason that stands for the code of `row`: an operation stopped part-way reports the code it would have
    /// refused with as the `reason` of its `<SUBJECT>_INCOMPLETE` code (ATIP-0002 3.2). The name is the code; the meaning and
    /// the fix are the row's. A `const fn`, so a static table can build it from another row.
    pub const fn from_code(row: &CodeInfo) -> ReasonInfo {
        ReasonInfo {
            reason: row.code,
            meaning: row.meaning,
            fix: row.fix,
        }
    }
}

/// Whether `a` sorts before `b`, byte by byte: the order `str::cmp` and the tables' sort use.
const fn str_lt(a: &str, b: &str) -> bool {
    let (a, b) = (a.as_bytes(), b.as_bytes());
    let mut at = 0;
    while at < a.len() && at < b.len() {
        if a[at] != b[at] {
            return a[at] < b[at];
        }
        at += 1;
    }
    a.len() < b.len()
}

/// How many rows of `rows` are refusals: the `N` of [`refusal_reasons`].
pub const fn count_refusals(rows: &[CodeInfo]) -> usize {
    let mut count = 0;
    let mut at = 0;
    while at < rows.len() {
        if rows[at].refused {
            count += 1;
        }
        at += 1;
    }
    count
}

/// The reasons that stand for every refusal of `rows`, sorted by name whatever the order of `rows`: the reasons of a
/// `<SUBJECT>_INCOMPLETE` code, whose `reason` names the code the operation would have refused with before its work
/// (ATIP-0002 3.2). `N` is [`count_refusals`]`(rows)`; any other length stops the evaluation, so the table does not compile.
///
/// `rows` is the table of the codes the reasons come from, without the row that holds them (a row cannot read the table
/// that contains it). [`with_row`] then puts that row into the table.
///
/// ```
/// use atip::{count_refusals, refusal_reasons, CodeInfo, Condition, ReasonInfo};
///
/// const REFUSALS: &[CodeInfo] = &[
///     CodeInfo::of("LEASE_UNAVAILABLE", Condition::Unavailable, "m", "f", &[]),
///     CodeInfo::of("WRITE_FAILED", Condition::Failed, "m", "f", &[]),
///     CodeInfo::core("PLAN_STALE", "m", "f", &[]),
/// ];
/// const REASONS: [ReasonInfo; count_refusals(REFUSALS)] = refusal_reasons(REFUSALS);
/// assert_eq!(REASONS.map(|reason| reason.reason), ["LEASE_UNAVAILABLE", "PLAN_STALE"]);
/// ```
pub const fn refusal_reasons<const N: usize>(rows: &[CodeInfo]) -> [ReasonInfo; N] {
    assert!(
        count_refusals(rows) == N,
        "the length of the reasons is not the number of refusals"
    );
    let mut out = [ReasonInfo {
        reason: "",
        meaning: "",
        fix: "",
    }; N];
    let mut filled = 0;
    let mut at = 0;
    while at < rows.len() {
        if rows[at].refused {
            // Insertion sort by name: the result does not depend on the order of `rows`.
            let reason = ReasonInfo::from_code(&rows[at]);
            let mut place = filled;
            while place > 0 && str_lt(reason.reason, out[place - 1].reason) {
                out[place] = out[place - 1];
                place -= 1;
            }
            out[place] = reason;
            filled += 1;
        }
        at += 1;
    }
    out
}

/// `rows` with `row` inserted in code order: the whole table, once the row whose reasons come from `rows` is built.
/// `N` is `rows.len() + 1`, and `rows` is sorted by code.
pub const fn with_row<const N: usize>(rows: &[CodeInfo], row: CodeInfo) -> [CodeInfo; N] {
    assert!(
        rows.len() + 1 == N,
        "the table is the rows and the one row added"
    );
    let mut out = [row; N];
    let mut place = 0;
    while place < rows.len() && str_lt(rows[place].code, row.code) {
        out[place] = rows[place];
        place += 1;
    }
    out[place] = row;
    while place < rows.len() {
        out[place + 1] = rows[place];
        place += 1;
    }
    out
}

/// The RFC 6901 JSON Pointer of a sequence of tokens: each token escaped (`~` → `~0`, `/` → `~1`) after a `/`;
/// no tokens give `""`, the input document as a whole. `["tags", "0"]` → `/tags/0`.
pub fn pointer<I, S>(tokens: I) -> String
where
    I: IntoIterator<Item = S>,
    S: AsRef<str>,
{
    let mut out = String::new();
    for token in tokens {
        out.push('/');
        for c in token.as_ref().chars() {
            match c {
                '~' => out.push_str("~0"),
                '/' => out.push_str("~1"),
                c => out.push(c),
            }
        }
    }
    out
}

/// The tokens of an RFC 6901 JSON Pointer, unescaped; `None` when it is neither `""` nor starts with `/`, or holds a
/// `~` not followed by `0` or `1`.
pub fn pointer_tokens(pointer: &str) -> Option<Vec<String>> {
    if pointer.is_empty() {
        return Some(Vec::new());
    }
    pointer
        .strip_prefix('/')?
        .split('/')
        .map(|token| {
            let mut out = String::with_capacity(token.len());
            let mut chars = token.chars();
            while let Some(c) = chars.next() {
                if c == '~' {
                    match chars.next() {
                        Some('0') => out.push('~'),
                        Some('1') => out.push('/'),
                        _ => return None,
                    }
                } else {
                    out.push(c);
                }
            }
            Some(out)
        })
        .collect()
}

/// The hint of an error (ATIP-0021 2.1): prose for a reader, a recovery step `{operation, arguments?, missing?}`, or both.
/// A hint with `missing` names arguments the tool could not fill, so a caller never runs it as it stands.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Hint {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub text: Option<String>,
    /// The recovery operation, an id of the catalog.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub operation: Option<String>,
    /// The arguments the tool knows for `operation`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub arguments: Option<Map<String, Value>>,
    /// The required arguments of `operation` the tool could not fill; never also in `arguments`.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub missing: Vec<String>,
    /// The tool's own members (`x-<tool>`).
    #[serde(flatten)]
    pub extensions: BTreeMap<String, Value>,
}

impl Hint {
    /// A hint of prose only.
    pub fn text(text: impl Into<String>) -> Hint {
        Hint {
            text: Some(text.into()),
            ..Hint::default()
        }
    }

    /// A hint that names a recovery operation and the arguments known for it.
    pub fn operation(operation: impl Into<String>, arguments: Map<String, Value>) -> Hint {
        Hint {
            operation: Some(operation.into()),
            arguments: (!arguments.is_empty()).then_some(arguments),
            ..Hint::default()
        }
    }

    /// The same hint with prose beside the step.
    pub fn with_text(mut self, text: impl Into<String>) -> Hint {
        self.text = Some(text.into());
        self
    }

    /// The same hint naming the required arguments the caller supplies before running it.
    pub fn missing<I, S>(mut self, names: I) -> Hint
    where
        I: IntoIterator<Item = S>,
        S: Into<String>,
    {
        self.missing = names.into_iter().map(Into::into).collect();
        self
    }

    /// The hint as a runnable step: its operation and arguments, when it names an operation and nothing is missing.
    pub fn step(&self) -> Option<Step> {
        if !self.missing.is_empty() {
            return None;
        }
        let operation = self.operation.clone()?;
        Some(Step::new(
            operation,
            self.arguments.clone().unwrap_or_default(),
        ))
    }
}

impl From<Step> for Hint {
    fn from(step: Step) -> Hint {
        Hint {
            text: step.reason,
            operation: Some(step.operation),
            arguments: (!step.arguments.is_empty()).then_some(step.arguments),
            missing: Vec::new(),
            extensions: BTreeMap::new(),
        }
    }
}

/// One refusal or failure (ATIP-0002 1.1).
///
/// The members every error has stay inline; the optional ones most errors leave empty live in one boxed detail, so the
/// `Err` side of a `Result<_, Error>` stays small.
#[derive(Debug, Clone, PartialEq)]
pub struct Error {
    code: &'static str,
    message: String,
    refused: bool,
    retryable: bool,
    /// The code's row registers `verdict: true` (ATIP-0002 5.1); `UNVERIFIABLE` is one by definition.
    verdict: bool,
    detail: Option<Box<Detail>>,
}

/// The optional members of an [`Error`].
#[derive(Debug, Clone, Default, PartialEq)]
struct Detail {
    retry_after: Option<u64>,
    reason: Option<&'static str>,
    field: Option<String>,
    hint: Option<Hint>,
    expected: Vec<String>,
    received: Option<Value>,
    suggestions: Vec<String>,
    details: Vec<Error>,
    extensions: BTreeMap<String, Value>,
}

impl Error {
    /// An error with the code, `refused`, `retryable` and `verdict` of the tool's registry `row`.
    pub fn new(row: &CodeInfo, message: impl Into<String>) -> Error {
        Error {
            code: row.code,
            message: message.into(),
            refused: row.refused,
            retryable: row.retryable,
            verdict: row.verdict,
            detail: None,
        }
    }

    /// An error with the core code `code` (ATIP-0002 4.1), its `refused` and `retryable` from the core table.
    ///
    /// # Panics
    /// When `code` is not a core code: the caller names a code, so this is a bug.
    pub fn core(code: &'static str, message: impl Into<String>) -> Error {
        let core = core_code(code).expect("Error::core names a core code (ATIP-0002 4.1)");
        Error {
            code: core.code,
            message: message.into(),
            refused: core.refused,
            retryable: core.retryable,
            verdict: core.code == "UNVERIFIABLE",
            detail: None,
        }
    }

    /// An error with the code of this one, and what the code's row fixes, that says `message` and nothing else.
    pub(crate) fn same_code(&self, message: impl Into<String>) -> Error {
        Error {
            message: message.into(),
            detail: None,
            ..*self
        }
    }

    fn detail_mut(&mut self) -> &mut Detail {
        self.detail.get_or_insert_with(Box::default)
    }

    pub fn code(&self) -> &'static str {
        self.code
    }

    pub fn message(&self) -> &str {
        &self.message
    }

    /// Whether the operation refused before starting (ATIP-0002 1.2).
    pub fn refused(&self) -> bool {
        self.refused
    }

    pub fn retryable(&self) -> bool {
        self.retryable
    }

    /// Whether the code reports a negative verdict of an operation that ran (ATIP-0002 5.1).
    pub fn verdict(&self) -> bool {
        self.verdict
    }

    /// The seconds after which the caller may repeat the request, when the error says (ATIP-0002 1.1).
    pub fn retry_after_seconds(&self) -> Option<u64> {
        self.detail.as_deref()?.retry_after
    }

    /// When the caller may repeat the request: `error.retryAfter`, mirrored in HTTP's `Retry-After` (ATIP-0002 1.1). Only a
    /// retryable code carries it.
    ///
    /// # Panics
    /// When the code is not retryable: a call site that sets it on such a code is a bug.
    pub fn retry_after(mut self, seconds: u64) -> Error {
        assert!(
            self.retryable,
            "retryAfter is allowed only on a retryable code (ATIP-0002 1.1)"
        );
        self.detail_mut().retry_after = Some(seconds);
        self
    }

    /// The outcome of a failure with this error.
    pub fn outcome(&self) -> Outcome {
        Outcome::of(false, self.refused)
    }

    /// The reason, if the error has one.
    pub fn reason_name(&self) -> Option<&'static str> {
        self.detail.as_deref()?.reason
    }

    /// The JSON Pointer of the argument at fault, if the error names one (`""` is the input document as a whole).
    pub fn field_pointer(&self) -> Option<&str> {
        self.detail.as_deref()?.field.as_deref()
    }

    /// The hint, if the error has one.
    pub fn hint_value(&self) -> Option<&Hint> {
        self.detail.as_deref()?.hint.as_ref()
    }

    /// The values the refused argument accepts, empty when the error lists none.
    pub fn expected_values(&self) -> &[String] {
        self.detail
            .as_deref()
            .map_or(&[], |detail| detail.expected.as_slice())
    }

    /// The refused value as given, before redaction.
    pub fn received_value(&self) -> Option<&Value> {
        self.detail.as_deref()?.received.as_ref()
    }

    /// The close matches set on the error, best first.
    pub fn suggested(&self) -> &[String] {
        self.detail
            .as_deref()
            .map_or(&[], |detail| detail.suggestions.as_slice())
    }

    /// The errors listed with [`Error::details`].
    pub fn detail_errors(&self) -> &[Error] {
        self.detail
            .as_deref()
            .map_or(&[], |detail| detail.details.as_slice())
    }

    /// The tool extension members the error carries, by name.
    pub fn extensions(&self) -> Option<&BTreeMap<String, Value>> {
        self.detail
            .as_deref()
            .map(|detail| &detail.extensions)
            .filter(|extensions| !extensions.is_empty())
    }

    /// Which of the situations registered under the code this is (ATIP-0002 6). The reason MUST be registered under the
    /// code: [`CodeInfo::find_reason`] is the check a tool's tests run.
    pub fn reason(mut self, reason: &'static str) -> Error {
        self.detail_mut().reason = Some(reason);
        self
    }

    /// Names the argument or element at fault by its JSON Pointer into the input document (`/round`, `/tags/0`, `""` for
    /// the document as a whole, `/<index>` for an element of a CLI batch, `/<index>/…` for a member of one).
    pub fn field(mut self, pointer: impl Into<String>) -> Error {
        self.detail_mut().field = Some(pointer.into());
        self
    }

    /// Names the argument `name` at fault: the pointer `/<name>`.
    pub fn argument(self, name: &str) -> Error {
        self.field(pointer([name]))
    }

    /// How the caller recovers (ATIP-0021 2.1).
    pub fn hint(mut self, hint: Hint) -> Error {
        self.detail_mut().hint = Some(hint);
        self
    }

    /// The same error without its hint.
    pub(crate) fn without_hint(mut self) -> Error {
        if let Some(detail) = self.detail.as_deref_mut() {
            detail.hint = None;
        }
        self
    }

    /// Lists the values the refused argument accepts, when a closed set applies.
    pub fn expected<I, S>(mut self, expected: I) -> Error
    where
        I: IntoIterator<Item = S>,
        S: Into<String>,
    {
        self.detail_mut().expected = expected.into_iter().map(Into::into).collect();
        self
    }

    /// The value that was refused (any JSON value but `null`). It is redacted when the error is serialized ([`redact`]).
    pub fn received(mut self, received: impl Into<Value>) -> Error {
        let received = received.into();
        self.detail_mut().received = (!received.is_null()).then_some(received);
        self
    }

    /// The close matches from `expected`, best first.
    pub fn suggestions<I, S>(mut self, suggestions: I) -> Error
    where
        I: IntoIterator<Item = S>,
        S: Into<String>,
    {
        self.detail_mut().suggestions = suggestions.into_iter().map(Into::into).collect();
        self
    }

    /// Lists every error of an input that yields several (ATIP-0002 1.1), the error itself first. The object carries them
    /// as `details` when there are two or more.
    pub fn details(mut self, errors: Vec<Error>) -> Error {
        self.detail_mut().details = errors;
        self
    }

    /// Sets the tool extension member `name` (`x-<tool>`, ATIP-0004 3.1) of the error object to `value`.
    pub fn extension(mut self, name: impl Into<String>, value: Value) -> Error {
        self.detail_mut().extensions.insert(name.into(), value);
        self
    }

    /// The stderr text of text mode: `<tool>: <CODE>: <message>`, then one indented line for each of `field`,
    /// `expected`, `suggestions`, `hint` and every detail. Outside the protocol.
    pub fn human(&self, tool: &str) -> String {
        let mut text = format!("{tool}: {}: {}", self.code, self.message);
        if let Some(field) = self.field_pointer().filter(|field| !field.is_empty()) {
            text.push_str(&format!("\n  field: {field}"));
        }
        if !self.expected_values().is_empty() {
            text.push_str(&format!(
                "\n  expected: {}",
                self.expected_values().join(", ")
            ));
        }
        if !self.suggested().is_empty() {
            text.push_str(&format!("\n  suggestions: {}", self.suggested().join(", ")));
        }
        if let Some(hint) = self.hint_value().and_then(|hint| hint.text.as_deref()) {
            text.push_str(&format!("\n  hint: {hint}"));
        }
        for item in self.detail_errors() {
            text.push_str(&format!(
                "\n  problem: {}: {}",
                item.field_pointer().unwrap_or_default(),
                item.message
            ));
        }
        text
    }

    /// Serializes the members an error and a detail share; `whole` adds `refused`, `retryable` and `details`.
    fn serialize_members<S: SerializeMap>(&self, map: &mut S, whole: bool) -> Result<(), S::Error> {
        map.serialize_entry("code", self.code)?;
        if let Some(reason) = self.reason_name() {
            map.serialize_entry("reason", reason)?;
        }
        map.serialize_entry("message", &self.message)?;
        if whole {
            map.serialize_entry("retryable", &self.retryable)?;
            if let Some(seconds) = self.retry_after_seconds() {
                map.serialize_entry("retryAfter", &seconds)?;
            }
            map.serialize_entry("refused", &self.refused)?;
        }
        if let Some(field) = self.field_pointer() {
            map.serialize_entry("field", field)?;
        }
        if !self.expected_values().is_empty() {
            map.serialize_entry("expected", self.expected_values())?;
        }
        if let Some(received) = self.received_value() {
            map.serialize_entry("received", &redact(self.field_pointer(), received))?;
        }
        if !self.suggested().is_empty() {
            map.serialize_entry("suggestions", self.suggested())?;
        }
        if let Some(hint) = self.hint_value() {
            map.serialize_entry("hint", hint)?;
        }
        if whole && self.detail_errors().len() > 1 {
            let details: Vec<DetailView<'_>> =
                self.detail_errors().iter().map(DetailView).collect();
            map.serialize_entry("details", &details)?;
        }
        for (name, value) in self.extensions().into_iter().flatten() {
            map.serialize_entry(name, value)?;
        }
        Ok(())
    }
}

/// An error as one item of `details`: no `refused`, `retryable` or `details` of its own.
struct DetailView<'e>(&'e Error);

impl Serialize for DetailView<'_> {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let mut map = serializer.serialize_map(None)?;
        self.0.serialize_members(&mut map, false)?;
        map.end()
    }
}

/// The `error` member of a failure envelope (`schema/error.schema.json`): absent members left out, `received`
/// redacted, `details` only when two or more errors are listed.
impl Serialize for Error {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let mut map = serializer.serialize_map(None)?;
        self.serialize_members(&mut map, true)?;
        map.end()
    }
}

/// `<CODE>: <message>`: the form for logs and `?` chains. Every rendering a caller sees goes through the envelope or
/// [`Error::human`] instead.
impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}: {}", self.code, self.message)
    }
}

impl std::error::Error for Error {}

const REDACTED: &str = "<redacted>";

/// The prefixes of well-known credential forms.
const TOKEN_PREFIXES: [&str; 9] = [
    "sk-",
    "ghp_",
    "gho_",
    "ghs_",
    "github_pat_",
    "xoxb-",
    "xoxp-",
    "AKIA",
    "eyJ",
];

/// What a `received` value may keep (ATIP-0006 1.1): an argument named for a secret (the last token of `field` holds
/// `token`, `secret`, `password`, `key`, … and does not end in `file`) loses its whole value; in a string, a
/// `NAME=value` environment assignment keeps only the name, a token-shaped word (a well-known prefix, a bearer
/// credential, or 24 or more mixed-case letters and digits) is replaced, and a URL loses its userinfo and the values of
/// its parameters that are named for a secret or token-shaped; a string over 200 characters is cut. Arrays and objects
/// are redacted member by member, an object member named for a secret losing its value.
pub fn redact(field: Option<&str>, received: &Value) -> Value {
    let name = field.and_then(pointer_tokens).and_then(|tokens| {
        tokens
            .into_iter()
            .rev()
            .find(|token| token.parse::<usize>().is_err())
    });
    if name.as_deref().is_some_and(names_secret) {
        return Value::String(REDACTED.to_string());
    }
    redact_value(received)
}

fn names_secret(name: &str) -> bool {
    const SECRET_NAMES: [&str; 8] = [
        "token",
        "secret",
        "password",
        "passwd",
        "key",
        "signature",
        "credential",
        "auth",
    ];
    let name = name.to_ascii_lowercase();
    // An argument *named* for a secret; `signatureFile` names a path, which is not one.
    SECRET_NAMES.iter().any(|secret| name.contains(secret)) && !name.ends_with("file")
}

fn redact_value(value: &Value) -> Value {
    match value {
        Value::String(text) => Value::String(redact_text(text)),
        Value::Array(items) => Value::Array(items.iter().map(redact_value).collect()),
        Value::Object(members) => Value::Object(
            members
                .iter()
                .map(|(name, member)| {
                    let kept = if names_secret(name) {
                        Value::String(REDACTED.to_string())
                    } else {
                        redact_value(member)
                    };
                    (name.clone(), kept)
                })
                .collect(),
        ),
        other => other.clone(),
    }
}

/// Whether `value`, given as the argument `name` of a step a caller can follow, is a secret (ATIP-0006 1.1). Narrower
/// than [`redact`], which may replace too much where this fails a tool: a string is a secret when the last word of the
/// name says so (`apiToken`, `password`, `secretKey`; not `tokenId`, `secretName`, `sortKey` or `signatureFile`), or when it has the form of a well-known credential (a known prefix or `Bearer` before an opaque word, or a `NAME=value`
/// assignment whose name says so). An opaque id of any length is none. Arrays and objects are judged member by member,
/// a member of an object also by its own name.
pub fn holds_secret(name: &str, value: &Value) -> bool {
    holds_under(named_for_secret(name), value)
}

/// [`holds_secret`] of a value under a name that does (`named`) or does not say it is a secret.
fn holds_under(named: bool, value: &Value) -> bool {
    match value {
        Value::String(text) => {
            !text.is_empty() && text != REDACTED && (named || is_credential(text))
        }
        Value::Array(items) => items.iter().any(|item| holds_under(named, item)),
        Value::Object(members) => members
            .iter()
            .any(|(name, member)| holds_under(named || named_for_secret(name), member)),
        _ => false,
    }
}

/// Whether the last word of the camelCase, snake_case or kebab-case `name`, which says what the value is, names a secret:
/// `apiToken` holds one, `tokenId` and `secretName` tell which one is meant. A last `value` or `text` is read through to
/// the word before it. `key` names a secret only when the word before it says whose it is (`apiKey`, `SECRET_KEY`): a
/// bare `key` or a `sortKey` looks something up.
fn named_for_secret(name: &str) -> bool {
    const WORDS: [&str; 8] = [
        "token",
        "secret",
        "password",
        "passwd",
        "passphrase",
        "signature",
        "credential",
        "credentials",
    ];
    const WHOSE_KEY: [&str; 6] = [
        "api",
        "access",
        "private",
        "secret",
        "signing",
        "encryption",
    ];
    let is = |word: &str, of: &[&str]| of.iter().any(|it| word.eq_ignore_ascii_case(it));
    let bytes = name.as_bytes();
    // the last word that is no `value` or `text`, and the word before it
    let (mut start, mut previous, mut last) = (0, "", "");
    for end in 1..=bytes.len() {
        // a word ends before `_`, `-` and a capital: `apiKey`, `APIKey`
        let boundary = end == bytes.len()
            || matches!(bytes[end], b'_' | b'-')
            || bytes[end].is_ascii_uppercase()
                && (!bytes[end - 1].is_ascii_uppercase()
                    || bytes.get(end + 1).is_some_and(u8::is_ascii_lowercase));
        if !boundary {
            continue;
        }
        let word = name[start..end].trim_matches(['_', '-']);
        start = end;
        if word.is_empty() || end == bytes.len() && is(word, &["value", "text"]) {
            continue;
        }
        (previous, last) = (last, word);
    }
    // `apikey`, written as one word
    let joined = last
        .len()
        .checked_sub(3)
        .filter(|&at| last.is_char_boundary(at) && is(&last[at..], &["key"]))
        .is_some_and(|at| is(&last[..at], &WHOSE_KEY));
    is(last, &WORDS) || is(last, &["key"]) && is(previous, &WHOSE_KEY) || joined
}

/// Whether `text` has the form of a well-known credential.
fn is_credential(text: &str) -> bool {
    if let Some((name, value)) = env_assignment(text) {
        return value != REDACTED && named_for_secret(name);
    }
    // What follows a prefix or `Bearer` is opaque: one long word with a digit, which `sk-SK`, a locale, is not.
    let opaque = |word: &str| {
        word.len() >= 16
            && !word.contains(char::is_whitespace)
            && word.bytes().any(|byte| byte.is_ascii_digit())
    };
    let word = text.trim();
    match bearer(word) {
        Some(token) => opaque(token.trim_start()),
        None => TOKEN_PREFIXES.iter().any(|prefix| word.starts_with(prefix)) && opaque(word),
    }
}

/// The name and value of a `NAME=value` environment assignment.
fn env_assignment(text: &str) -> Option<(&str, &str)> {
    let (name, value) = text.split_once('=')?;
    let env_name = name.starts_with(|c: char| c.is_ascii_uppercase())
        && name
            .chars()
            .all(|c| c.is_ascii_uppercase() || c.is_ascii_digit() || c == '_');
    (env_name && !value.is_empty()).then_some((name, value))
}

/// What follows `Bearer ` in `word`.
fn bearer(word: &str) -> Option<&str> {
    word.get(..7)
        .filter(|prefix| prefix.eq_ignore_ascii_case("bearer "))
        .map(|_| &word[7..])
}

fn redact_text(received: &str) -> String {
    if let Some((name, _)) = env_assignment(received) {
        return format!("{name}={REDACTED}");
    }
    if token_shaped(received.trim()) {
        return REDACTED.to_string();
    }
    let mut kept = redact_urls(received);
    if let Some((end, _)) = kept.char_indices().nth(200) {
        kept.truncate(end);
        kept.push('…');
    }
    kept
}

/// Whether the whole of `word` looks like a credential.
fn token_shaped(word: &str) -> bool {
    let token_alphabet = word.len() >= 24
        && word
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '+' | '=' | '/'));
    let mixed = word.chars().any(|c| c.is_ascii_digit())
        && word.chars().any(|c| c.is_ascii_uppercase())
        && word.chars().any(|c| c.is_ascii_lowercase());
    bearer(word).is_some()
        || TOKEN_PREFIXES.iter().any(|prefix| word.starts_with(prefix))
        || (token_alphabet && mixed)
}

/// `text` with the credentials of each URL in it replaced.
fn redact_urls(text: &str) -> String {
    if !text.contains("://") {
        return text.to_string();
    }
    // The parameters first: `<redacted>` in a userinfo would end the URL before them.
    redact_userinfo(&redact_parameters(text))
}

fn ends_url(c: char) -> bool {
    c.is_whitespace() || matches!(c, '"' | '<' | '>')
}

/// `text` with the userinfo after each `://` replaced (RFC 3986 3.2.1).
fn redact_userinfo(text: &str) -> String {
    let mut kept = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(at) = rest.find("://") {
        let (scheme, after) = rest.split_at(at + "://".len());
        kept.push_str(scheme);
        let url = &after[..after.find(ends_url).unwrap_or(after.len())];
        let authority = &url[..url.find(['/', '?', '#']).unwrap_or(url.len())];
        let end = authority.rfind('@');
        let host = &authority[end.unwrap_or(0)..];
        // A password may hold a raw `/`, `?` or `#`. The authority then ends inside it, at a port that is no number.
        let cut = !host.ends_with(']') // an IPv6 address without a port
            && host
                .rsplit_once(':')
                .is_some_and(|(_, port)| !port.bytes().all(|byte| byte.is_ascii_digit()));
        let userinfo = if cut { url.rfind('@') } else { end };
        rest = match userinfo {
            Some(end) => {
                kept.push_str(REDACTED);
                &after[end..]
            }
            None => after,
        };
    }
    kept.push_str(rest);
    kept
}

/// `text` with the values of the secret parameters of each URL in it replaced, in its query and its fragment.
fn redact_parameters(text: &str) -> String {
    let mut kept = String::with_capacity(text.len());
    for piece in text.split_inclusive(ends_url) {
        let url = piece.trim_end_matches(ends_url);
        let start = url
            .find("://")
            .and_then(|at| url[at..].find(['?', '#']).map(|from| at + from))
            .unwrap_or(url.len());
        kept.push_str(&url[..start]);
        push_parameters(&mut kept, &url[start..]);
        kept.push_str(&piece[url.len()..]);
    }
    kept
}

/// Writes `parameters`, each after its separator, without the values that are secret.
fn push_parameters(kept: &mut String, parameters: &str) {
    const SEPARATORS: [char; 4] = ['?', '#', '&', ';'];
    let mut rest = parameters;
    let mut after_secret = false;
    while let Some(separator) = rest.chars().next() {
        let body = &rest[separator.len_utf8()..];
        let (pair, left) = body.split_at(body.find(SEPARATORS).unwrap_or(body.len()));
        rest = left;
        let (name, value) = pair.split_once('=').unwrap_or((pair, ""));
        // The rest of a secret that holds a raw `;` or `?`: nothing of it is written.
        if after_secret && matches!(separator, ';' | '?') && !pair.contains('=') {
            continue;
        }
        // what closes the text around the URL is no part of the value
        let secret = value.trim_end_matches([')', ']', '\'', ',', '.']);
        after_secret = !secret.is_empty() && (names_secret(name) || token_shaped(secret));
        kept.push(separator);
        if after_secret {
            kept.push_str(name);
            kept.push('=');
            kept.push_str(REDACTED);
            kept.push_str(&value[secret.len()..]);
        } else {
            kept.push_str(pair);
        }
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;
    use crate::condition::Condition;
    #[cfg(feature = "validate")]
    use crate::schema::Shape;
    #[cfg(feature = "validate")]
    use crate::schema::drift::{chooses, holds};

    const NOT_FOUND: CodeInfo = CodeInfo::of(
        "MEMBER_NOT_FOUND",
        Condition::NotFound,
        "No member has that number.",
        "List the members.",
        &[],
    );

    #[test]
    fn an_error_takes_refused_and_retryable_from_its_row_and_serializes_without_absent_members() {
        let error = Error::new(&NOT_FOUND, "no member 41")
            .argument("number")
            .received(41);
        assert!(error.refused() && !error.retryable());
        assert_eq!(error.outcome(), Outcome::Refused);
        assert_eq!(
            serde_json::to_value(&error).expect("JSON"),
            json!({"code": "MEMBER_NOT_FOUND", "message": "no member 41", "retryable": false, "refused": true,
                "field": "/number", "received": 41})
        );
        let core = Error::core("BATCH_INCOMPLETE", "item 1 failed").field("/1");
        assert!(!core.refused());
    }

    #[test]
    fn a_hint_is_prose_or_a_step_and_details_need_two_errors() {
        let hint = Hint::operation(
            "schema",
            Map::from_iter([("operation".to_string(), json!("member_show"))]),
        )
        .with_text("use schema");
        let error = Error::core("INPUT_INVALID", "--help is text")
            .field("")
            .hint(hint.clone())
            .details(vec![Error::core("INPUT_INVALID", "one")]);
        let value = serde_json::to_value(&error).expect("JSON");
        assert_eq!(
            value["hint"],
            json!({"text": "use schema", "operation": "schema", "arguments": {"operation": "member_show"}})
        );
        assert!(value.get("details").is_none());
        assert_eq!(
            hint.step().map(|step| step.operation),
            Some("schema".to_string())
        );
        assert_eq!(hint.missing(["number"]).step(), None);
        let two = Error::core("INPUT_INVALID", "two problems").details(vec![
            Error::core("INPUT_INVALID", "a").argument("tag"),
            Error::core("INPUT_INVALID", "b").argument("by"),
        ]);
        let value = serde_json::to_value(&two).expect("JSON");
        assert_eq!(
            value["details"],
            json!([{"code": "INPUT_INVALID", "message": "a", "field": "/tag"},
            {"code": "INPUT_INVALID", "message": "b", "field": "/by"}])
        );
    }

    #[test]
    fn a_pointer_escapes_its_tokens_and_reads_back() {
        assert_eq!(pointer(["member/list", "a~b", "0"]), "/member~1list/a~0b/0");
        assert_eq!(pointer::<[&str; 0], &str>([]), "");
        assert_eq!(
            pointer_tokens("/member~1list/a~0b/0"),
            Some(vec!["member/list".into(), "a~b".into(), "0".into()])
        );
        assert_eq!(pointer_tokens(""), Some(vec![]));
        assert_eq!(pointer_tokens("x"), None);
        assert_eq!(pointer_tokens("/a~2"), None);
    }

    #[test]
    fn a_secret_is_redacted() {
        assert_eq!(redact(Some("/apiToken"), &json!("abc")), json!(REDACTED));
        assert_eq!(
            redact(Some("/signatureFile"), &json!("a.sig")),
            json!("a.sig")
        );
        assert_eq!(
            redact(Some("/env/0"), &json!("GITHUB_TOKEN=x")),
            json!("GITHUB_TOKEN=<redacted>")
        );
        assert_eq!(redact(None, &json!("ghp_abcdef")), json!(REDACTED));
        assert_eq!(
            redact(None, &json!({"password": "p", "name": "n"})),
            json!({"password": REDACTED, "name": "n"})
        );
        assert_eq!(redact(None, &json!("sha256:9f2c")), json!("sha256:9f2c"));
    }

    #[test]
    fn a_url_loses_its_credentials_and_keeps_the_rest() {
        for (given, kept) in [
            (
                "https://user:ghp_xxxx@example.com/repo.git",
                "https://<redacted>@example.com/repo.git",
            ),
            (
                "https://example.com/x?access_token=xxxx&page=2#top",
                "https://example.com/x?access_token=<redacted>&page=2#top",
            ),
            (
                "https://example.com/cb#id_token=xxxx&state=7",
                "https://example.com/cb#id_token=<redacted>&state=7",
            ),
            (
                "https://example.com/x?q=ghp_abcdef",
                "https://example.com/x?q=<redacted>",
            ),
            (
                "cannot clone https://u:p@a.example/x, then postgres://u:p@b.example:5432/db",
                "cannot clone https://<redacted>@a.example/x, then postgres://<redacted>@b.example:5432/db",
            ),
            (
                "https://example.com/go?next=https://u:p@b.example/?token=xxxx",
                "https://example.com/go?next=https://<redacted>@b.example/?token=<redacted>",
            ),
            (
                "https://example.com/@scope/pkg?page=2&token=",
                "https://example.com/@scope/pkg?page=2&token=",
            ),
            (
                "amqp://u:p1@a.example,amqp://u:p2@b.example",
                "amqp://<redacted>@a.example,amqp://<redacted>@b.example",
            ),
            (
                "https://a.example/#https://u:p@b.example/",
                "https://a.example/#https://<redacted>@b.example/",
            ),
            (
                "https://a.example/https://u:p@b.example/@scope",
                "https://a.example/https://<redacted>@b.example/@scope",
            ),
            (
                "postgres://u:ab/c?d@b.example:5432/db",
                "postgres://<redacted>@b.example:5432/db",
            ),
            (
                "https://u:p@[::1]:8080/x?password=Pa55;word&page=2",
                "https://<redacted>@[::1]:8080/x?password=<redacted>&page=2",
            ),
            (
                "(see 'https://example.com/?token=xxxx'), 그리고 https://example.com/?q=값",
                "(see 'https://example.com/?token=<redacted>'), 그리고 https://example.com/?q=값",
            ),
            (
                "https://[::1]/npm/@scope/pkg",
                "https://[::1]/npm/@scope/pkg",
            ),
        ] {
            assert_eq!(redact(None, &json!(given)), json!(kept));
        }
        // cut after the redaction, so that no part of a secret is left at the end
        let path = "a".repeat(170);
        let given = format!("https://example.com/{path}?token=xxxx");
        let kept = format!("https://example.com/{path}?token=<re…");
        assert_eq!(redact(None, &json!(given)), json!(kept));
    }

    #[test]
    fn a_step_argument_is_a_secret_by_its_name_or_a_credential_form() {
        for (name, value) in [
            ("apiToken", json!("abc")),
            ("APIKey", json!("abc")),
            ("SECRET_KEY", json!("abc")),
            ("apikey", json!("abc")),
            ("dbPassword", json!("abc")),
            ("clientSecret", json!("abc")),
            ("secretValue", json!("abc")),
            ("credentialId", json!("ghp_0123456789abcdefgh")),
            ("note", json!("ghp_0123456789abcdefgh")),
            ("header", json!("Bearer 0123456789abcdefgh")),
            ("env", json!(["DB_PASSWORD=x"])),
            ("options", json!({"password": "p"})),
        ] {
            assert!(holds_secret(name, &value), "{name} {value}");
        }
        // the id, the name or the kind of a secret, an opaque id, a locale, a bare or sorting key and a path are none,
        // whatever `redact` makes of them
        for (name, value) in [
            ("credentialId", json!("cred-7")),
            ("tokenId", json!("t7")),
            ("secretName", json!("db")),
            ("credentialName", json!("deploy")),
            ("tokenProvider", json!("github")),
            ("authMode", json!("oidc")),
            ("auth", json!("oidc")),
            ("value", json!("x")),
            ("member", json!("Q7f3kLm9Zp2Xv8Rt4Bn6Hs1D")),
            ("locale", json!("sk-SK")),
            ("author", json!("alice")),
            ("keyword", json!("x")),
            ("sortKey", json!("name")),
            ("maxTokens", json!("100")),
            ("tokenFile", json!("t.txt")),
            ("env", json!("REGION=eu")),
            ("auth", json!(true)),
        ] {
            assert!(!holds_secret(name, &value), "{name} {value}");
        }
    }

    #[test]
    fn refusal_reasons_are_the_refused_codes_sorted() {
        const ROWS: &[CodeInfo] = &[
            CodeInfo::of("WRITE_FAILED", Condition::Failed, "m", "f", &[]),
            CodeInfo::core("PLAN_STALE", "m", "f", &[]),
            CodeInfo::of("LEASE_UNAVAILABLE", Condition::Unavailable, "m", "f", &[]),
        ];
        const REASONS: [ReasonInfo; count_refusals(ROWS)] = refusal_reasons(ROWS);
        assert_eq!(
            REASONS.map(|reason| reason.reason),
            ["LEASE_UNAVAILABLE", "PLAN_STALE"]
        );
        const SORTED: &[CodeInfo] = &[
            CodeInfo::of("LEASE_UNAVAILABLE", Condition::Unavailable, "m", "f", &[]),
            CodeInfo::core("PLAN_STALE", "m", "f", &[]),
        ];
        const TABLE: [CodeInfo; 3] = with_row(
            SORTED,
            CodeInfo::of("RUN_INCOMPLETE", Condition::Incomplete, "m", "f", &REASONS),
        );
        assert_eq!(
            TABLE.map(|row| row.code),
            ["LEASE_UNAVAILABLE", "PLAN_STALE", "RUN_INCOMPLETE"]
        );
        assert!(find_code(&TABLE, "PLAN_STALE").is_some());
        assert_eq!(
            serde_json::to_value(TABLE[0]).expect("JSON"),
            json!({"code": "LEASE_UNAVAILABLE", "refused": true, "retryable": true, "meaning": "m", "fix": "f"})
        );
    }

    #[cfg(feature = "validate")]
    fn full_hint() -> Hint {
        Hint {
            text: Some("List the members.".to_string()),
            operation: Some("members.list".to_string()),
            arguments: Some(Map::from_iter([("limit".to_string(), json!(1))])),
            missing: vec!["team".to_string()],
            extensions: BTreeMap::from([("x-acme".to_string(), json!(1))]),
        }
    }

    /// An error with `detail`, its other members at their empty, false or default value.
    #[cfg(feature = "validate")]
    fn bare_error(detail: Option<Box<Detail>>) -> Error {
        Error {
            code: "",
            message: String::new(),
            refused: false,
            retryable: false,
            verdict: false,
            detail,
        }
    }

    /// An error whose every member is set, listing `details`.
    #[cfg(feature = "validate")]
    fn full_error(details: Vec<Error>) -> Error {
        Error {
            code: "INPUT_INVALID",
            message: "two problems".to_string(),
            refused: true,
            retryable: true,
            verdict: true,
            detail: Some(Box::new(Detail {
                retry_after: Some(1),
                reason: Some("CONSTRAINT"),
                field: Some("/limit".to_string()),
                hint: Some(full_hint()),
                expected: vec!["1".to_string()],
                received: Some(json!(0)),
                suggestions: vec!["1".to_string()],
                details,
                extensions: BTreeMap::from([("x-acme".to_string(), json!(1))]),
            })),
        }
    }

    #[cfg(feature = "validate")]
    #[test]
    fn an_error_and_its_hint_write_the_members_of_their_schemas() {
        let error = full_error(vec![full_error(Vec::new()), full_error(Vec::new())]);
        holds("Error", (Shape::Error, ""), &error, &bare_error(None), &[]);
        // an item of `details` has no `refused`, `retryable`, `retryAfter` or `details`
        holds(
            "Error in details",
            (Shape::Error, "/$defs/detail"),
            &DetailView(&full_error(Vec::new())),
            &DetailView(&bare_error(None)),
            &[],
        );

        // a hint is prose, a step or both: each alternative has its own required member
        let prose = Hint {
            text: Some(String::new()),
            operation: None,
            arguments: None,
            missing: Vec::new(),
            extensions: BTreeMap::new(),
        };
        let step = Hint {
            text: None,
            operation: Some(String::new()),
            arguments: None,
            missing: Vec::new(),
            extensions: BTreeMap::new(),
        };
        holds(
            "Hint",
            (Shape::Error, "/$defs/hintStep"),
            &full_hint(),
            &step,
            &[],
        );
        holds(
            "Hint",
            (Shape::Error, "/$defs/hintText"),
            &Hint::text("List the members."),
            &prose,
            &[],
        );
        chooses(
            "Hint",
            Shape::Error,
            "/$defs/hint",
            &["#/$defs/hintText", "#/$defs/hintStep"],
        );
        for hint in [prose, step] {
            let read: Hint = serde_json::from_value(serde_json::to_value(&hint).expect("JSON"))
                .expect("a hint reads");
            assert_eq!(read, hint);
        }
    }

    #[cfg(feature = "validate")]
    #[test]
    fn a_registry_row_writes_the_members_of_its_schema() {
        const REASON: ReasonInfo = ReasonInfo {
            reason: "LEASE_UNAVAILABLE",
            meaning: "The lease is held.",
            fix: "Wait.",
        };
        const NO_REASON: ReasonInfo = ReasonInfo {
            reason: "",
            meaning: "",
            fix: "",
        };
        holds(
            "CodeInfo",
            (Shape::RegistryEntry, ""),
            &CodeInfo {
                code: "WRITE_FAILED",
                refused: true,
                retryable: true,
                verdict: true,
                meaning: "The write failed.",
                fix: "Retry.",
                reasons: &[REASON],
            },
            &CodeInfo {
                code: "",
                refused: false,
                retryable: false,
                verdict: false,
                meaning: "",
                fix: "",
                reasons: &[],
            },
            &[],
        );
        holds(
            "ReasonInfo",
            (Shape::RegistryEntry, "/$defs/reason"),
            &REASON,
            &NO_REASON,
            &[],
        );
        holds(
            "WarningInfo",
            (Shape::WarningEntry, ""),
            &WarningInfo {
                code: "PAGE_DEPRECATED",
                meaning: "The page is old.",
                fix: "Use the new one.",
            },
            &WarningInfo {
                code: "",
                meaning: "",
                fix: "",
            },
            &[],
        );
    }
}
