//! The response envelope (ATIP-0001 1) and the lines of a stream (ATIP-0045 1), and printing a document as one compact line.
//!
//! An [`Envelope`] is `{ok: true, data, meta}` or `{ok: false, error, data?, meta}`; [`Meta`] holds the members of ATIP-0001 1.5: the contract, the versions, the tool, `operation` once an operation resolved, `output`, accepted `work`
//! ([`Work`]), `context`, the next steps ([`Step`]), `warnings`, `coverage`, `page`, `truncated` and `fields`. A
//! [`StreamLine`] is one `start`, `event` or `end` item. Every document a tool emits is compact UTF-8 JSON ([`line`]).

use std::collections::BTreeMap;

use serde::ser::SerializeMap;
use serde::{Serialize, Serializer};
use serde_json::{Map, Value};

use crate::error::Error;
use crate::outcome::Outcome;
use crate::schema::{CONTRACT, CONTRACT_VERSION};
use crate::step::Step;

/// The state of accepted work (ATIP-0044 1.2).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum WorkState {
    Working,
    Done,
    Failed,
    Cancelled,
}

/// `meta.work` (ATIP-0044 1): the work an `async` operation accepted, on its accepted answer and on every non-refusal answer
/// of its monitor, with when it was accepted and when its state last changed (RFC 3339).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Work {
    pub id: String,
    pub state: WorkState,
    pub created_at: String,
    pub updated_at: String,
}

/// `meta.page` (ATIP-0028 1).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Page {
    /// The number of items in this page.
    pub returned: u64,
    /// Present exactly when more items follow; on `2.0`, `meta.next` also holds the next-page step, while on `2.1`,
    /// `nextCursor` carries it alone.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub next_cursor: Option<String>,
    /// The number of items across all pages, when known exactly.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub total: Option<u64>,
}

/// `meta.truncated` (ATIP-0028 1.3): a list or value of `data` cut by a size bound.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Truncated {
    /// The JSON Pointer into `data` of what was cut.
    pub path: String,
    /// The number of items or bytes kept.
    pub kept: u64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub total: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub bytes: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub max_bytes: Option<u64>,
}

/// One cut included `many: true` relation array in `meta.included` (`2.1`, ATIP-0032 2.2).
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Included {
    /// Non-empty RFC 6901 JSON Pointer into `data` resolving to the cut relation array.
    pub path: String,
    /// Exact total count of matching related items when known (strictly greater than the embedded array length).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub total: Option<u64>,
    /// Runnable step calling `<target>.list` for the parent record's matching items (ATIP-0032 2.3).
    pub next: Step,
}

/// One item of `meta.warnings` (ATIP-0003 1.1): a registered warning code.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Warning {
    pub code: String,
    pub message: String,
    /// The JSON Pointer into the input document the warning is about.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub field: Option<String>,
}

/// The `meta` member of every envelope (ATIP-0001 1.5). `contract` is always `atip/2`; `contractVersion` is `2.0` until
/// the tool writes its catalog's ([`crate::Catalog::contract_version`]); the rest is the tool's.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Meta {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub operation: Option<String>,
    pub contract: &'static str,
    pub contract_version: &'static str,
    pub schema_version: String,
    pub tool: String,
    pub tool_version: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub output: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub work: Option<Work>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub context: Option<Map<String, Value>>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub next: Vec<Step>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub warnings: Vec<Warning>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub coverage: Option<Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub page: Option<Page>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub truncated: Option<Truncated>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub included: Vec<Included>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub fields: Vec<String>,
    /// The tool's own members (`x-<tool>`, ATIP-0004 3.1).
    #[serde(flatten)]
    pub extensions: BTreeMap<String, Value>,
}

impl Meta {
    /// The `meta` of an answer of `tool` at `tool_version`, whose `data` follows an output schema of `schema_version`
    /// (`"1.0"` before an operation resolves, the declared contract minor on a `schema` answer; ATIP-0001 1.7).
    pub fn new(
        tool: impl Into<String>,
        tool_version: impl Into<String>,
        schema_version: impl Into<String>,
    ) -> Meta {
        Meta {
            operation: None,
            contract: CONTRACT,
            contract_version: CONTRACT_VERSION,
            schema_version: schema_version.into(),
            tool: tool.into(),
            tool_version: tool_version.into(),
            output: None,
            work: None,
            context: None,
            next: Vec::new(),
            warnings: Vec::new(),
            coverage: None,
            page: None,
            truncated: None,
            included: Vec::new(),
            fields: Vec::new(),
            extensions: BTreeMap::new(),
        }
    }

    /// The operation (or the group, before `OPERATION_REQUIRED`) the request resolved to.
    pub fn operation(mut self, operation: impl Into<String>) -> Meta {
        self.operation = Some(operation.into());
        self
    }

    /// The output `data` follows, when the operation declares more than one: the schema's name in `schemas`.
    pub fn output(mut self, output: impl Into<String>) -> Meta {
        self.output = Some(output.into());
        self
    }

    /// The accepted work this answer reports (ATIP-0044 1.1, 1.2).
    pub fn work(mut self, work: Work) -> Meta {
        self.work = Some(work);
        self
    }

    /// The context arguments the operation used, by name (ATIP-0001 1.6).
    pub fn context(mut self, context: Map<String, Value>) -> Meta {
        self.context = (!context.is_empty()).then_some(context);
        self
    }

    /// Adds a next step after the ones already listed (best first).
    pub fn next(mut self, step: Step) -> Meta {
        self.next.push(step);
        self
    }

    /// Adds a warning.
    pub fn warning(mut self, warning: Warning) -> Meta {
        self.warnings.push(warning);
        self
    }

    /// What a check or a listing examined (ATIP-0002 3.3).
    pub fn coverage(mut self, coverage: Value) -> Meta {
        self.coverage = Some(coverage);
        self
    }

    /// The page this answer holds.
    pub fn page(mut self, page: Page) -> Meta {
        self.page = Some(page);
        self
    }

    /// What a size bound cut.
    pub fn truncated(mut self, truncated: Truncated) -> Meta {
        self.truncated = Some(truncated);
        self
    }

    /// Adds an entry for a cut included `many: true` relation array (`2.1`, ATIP-0032 2.2).
    pub fn included(mut self, included: Included) -> Meta {
        self.included.push(included);
        self
    }

    /// The field paths a projected answer kept, `keep` paths included (ATIP-0030 1.1).
    pub fn fields<I, S>(mut self, paths: I) -> Meta
    where
        I: IntoIterator<Item = S>,
        S: Into<String>,
    {
        self.fields = paths.into_iter().map(Into::into).collect();
        self
    }

    /// Sets the tool extension member `name` (`x-<tool>`).
    pub fn extension(mut self, name: impl Into<String>, value: Value) -> Meta {
        self.extensions.insert(name.into(), value);
        self
    }
}

/// The one document every operation answers on every binding (ATIP-0001 1.1): the CLI stdout line, the HTTP body, the MCP
/// `structuredContent`.
#[derive(Debug, Clone, PartialEq)]
pub enum Envelope<T = Value> {
    /// `{ok: true, data, meta}`.
    Success { data: T, meta: Meta },
    /// `{ok: false, error, data?, meta}`: `data` is a partial report, never on a refusal (ATIP-0002 1.3).
    Failure {
        error: Error,
        data: Option<T>,
        meta: Meta,
    },
}

impl<T> Envelope<T> {
    /// A success.
    pub fn success(data: T, meta: Meta) -> Envelope<T> {
        Envelope::Success { data, meta }
    }

    /// A failure without `data`.
    pub fn failure(error: Error, meta: Meta) -> Envelope<T> {
        Envelope::Failure {
            error,
            data: None,
            meta,
        }
    }

    /// A failure of an operation that ran, with its partial report (ATIP-0002 1.3).
    ///
    /// # Panics
    /// When `error` is a refusal: a refusal carries no `data`, so passing one is a bug of the caller.
    pub fn failure_with_data(error: Error, data: T, meta: Meta) -> Envelope<T> {
        assert!(
            !error.refused(),
            "a refusal carries no data (ATIP-0002 1.3): {}",
            error.code()
        );
        Envelope::Failure {
            error,
            data: Some(data),
            meta,
        }
    }

    /// Whether the operation succeeded.
    pub fn ok(&self) -> bool {
        matches!(self, Envelope::Success { .. })
    }

    pub fn meta(&self) -> &Meta {
        match self {
            Envelope::Success { meta, .. } | Envelope::Failure { meta, .. } => meta,
        }
    }

    pub fn meta_mut(&mut self) -> &mut Meta {
        match self {
            Envelope::Success { meta, .. } | Envelope::Failure { meta, .. } => meta,
        }
    }

    /// The error of a failure.
    pub fn error(&self) -> Option<&Error> {
        match self {
            Envelope::Success { .. } => None,
            Envelope::Failure { error, .. } => Some(error),
        }
    }

    /// What happened: success, a failure after the operation ran, or a refusal.
    pub fn outcome(&self) -> Outcome {
        match self {
            Envelope::Success { .. } => Outcome::Success,
            Envelope::Failure { error, .. } => error.outcome(),
        }
    }

    /// The CLI exit status of this answer (ATIP-0011 1.1).
    pub fn exit(&self) -> u8 {
        self.outcome().exit()
    }

    /// The MCP `isError` of this answer (ATIP-0013 3).
    pub fn is_error(&self) -> bool {
        self.outcome().is_error()
    }

    /// The HTTP status of this answer (ATIP-0014 3): `success` for a success (what the operation and the request
    /// decide, [`crate::http::success_status`]), a failure's status by its code ([`crate::outcome::failure_status`]).
    pub fn http_status(&self, success: u16) -> u16 {
        match self {
            Envelope::Success { .. } => success,
            Envelope::Failure { error, .. } => crate::outcome::failure_status(error),
        }
    }
}

impl<T: Serialize> Serialize for Envelope<T> {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let mut map = serializer.serialize_map(None)?;
        match self {
            Envelope::Success { data, meta } => {
                map.serialize_entry("ok", &true)?;
                map.serialize_entry("data", data)?;
                map.serialize_entry("meta", meta)?;
            }
            Envelope::Failure { error, data, meta } => {
                map.serialize_entry("ok", &false)?;
                map.serialize_entry("error", error)?;
                if let Some(data) = data {
                    map.serialize_entry("data", data)?;
                }
                map.serialize_entry("meta", meta)?;
            }
        }
        map.end()
    }
}

/// One item of a stream (ATIP-0045 1.1): a `start` line first, `event` lines, an `end` line last that carries the final
/// envelope.
#[derive(Debug, Clone, PartialEq)]
pub enum StreamLine<T = Value, E = Value> {
    /// `{type: "start", contract, contractVersion, tool, toolVersion, operation, schemaVersion, output?}`, which agrees
    /// with the `meta` of the end's envelope.
    Start {
        contract_version: &'static str,
        operation: String,
        tool: String,
        tool_version: String,
        schema_version: String,
        output: Option<String>,
    },
    /// `{type: "event", data}`: `data` follows the stream output's `eventRef`.
    Event(E),
    /// `{type: "end", result}`.
    End(Box<Envelope<T>>),
}

impl<T, E> StreamLine<T, E> {
    /// The `start` line of a stream whose end will carry `meta`: the same tool, versions, operation and output.
    ///
    /// # Panics
    /// When `meta` names no operation: a stream starts only once its operation resolved.
    pub fn start(meta: &Meta) -> StreamLine<T, E> {
        StreamLine::Start {
            contract_version: meta.contract_version,
            operation: meta
                .operation
                .clone()
                .expect("a stream starts once its operation resolved"),
            tool: meta.tool.clone(),
            tool_version: meta.tool_version.clone(),
            schema_version: meta.schema_version.clone(),
            output: meta.output.clone(),
        }
    }
}

impl<T: Serialize, E: Serialize> Serialize for StreamLine<T, E> {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let mut map = serializer.serialize_map(None)?;
        match self {
            StreamLine::Start {
                contract_version,
                operation,
                tool,
                tool_version,
                schema_version,
                output,
            } => {
                map.serialize_entry("type", "start")?;
                map.serialize_entry("contract", CONTRACT)?;
                map.serialize_entry("contractVersion", contract_version)?;
                map.serialize_entry("tool", tool)?;
                map.serialize_entry("toolVersion", tool_version)?;
                map.serialize_entry("operation", operation)?;
                map.serialize_entry("schemaVersion", schema_version)?;
                if let Some(output) = output {
                    map.serialize_entry("output", output)?;
                }
            }
            StreamLine::Event(data) => {
                map.serialize_entry("type", "event")?;
                map.serialize_entry("data", data)?;
            }
            StreamLine::End(result) => {
                map.serialize_entry("type", "end")?;
                map.serialize_entry("result", result)?;
            }
        }
        map.end()
    }
}

/// A document as one compact JSON line, without the newline (ATIP-0001 1: no space, tab, CR or LF outside strings).
///
/// # Panics
/// When `document` does not serialize to JSON (a map with non-string keys): a bug of the document's type.
pub fn line<T: Serialize + ?Sized>(document: &T) -> String {
    serde_json::to_string(document).expect("a protocol document serializes to JSON")
}

/// Prints `line` on stdout, ended by one newline (ATIP-0010 2.1).
pub fn print_line(line: &str) {
    println!("{line}");
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;
    #[cfg(feature = "validate")]
    use crate::schema::Shape;
    #[cfg(feature = "validate")]
    use crate::schema::drift::{chooses, holds, lists, variants};

    fn meta() -> Meta {
        Meta::new("acme", "1.0.0", "1.0").operation("deploys.create")
    }

    #[test]
    fn a_success_and_a_failure_serialize_as_the_envelope_schema_says() {
        let work = Work {
            id: "d-7f3a".into(),
            state: WorkState::Working,
            created_at: "2026-12-01T10:00:00Z".into(),
            updated_at: "2026-12-01T10:00:00Z".into(),
        };
        let accepted = Envelope::success(
            json!({"deployment": "d-7f3a"}),
            meta().work(work).next(
                Step::new("deploys.get", Map::new())
                    .with("id", "d-7f3a")
                    .with("wait", true),
            ),
        );
        assert_eq!(
            serde_json::to_value(&accepted).expect("JSON"),
            json!({"ok": true, "data": {"deployment": "d-7f3a"}, "meta": {"operation": "deploys.create",
                "contract": "atip/2", "contractVersion": "2.0", "schemaVersion": "1.0", "tool": "acme",
                "toolVersion": "1.0.0", "work": {"id": "d-7f3a", "state": "working",
                    "createdAt": "2026-12-01T10:00:00Z", "updatedAt": "2026-12-01T10:00:00Z"},
                "next": [{"operation": "deploys.get", "arguments": {"id": "d-7f3a", "wait": true}}]}})
        );
        assert_eq!(
            (
                accepted.exit(),
                accepted.http_status(202),
                accepted.is_error()
            ),
            (0, 202, false)
        );
        let refused: Envelope = Envelope::failure(
            Error::core("PLAN_STALE", "the plan changed").argument("planDigest"),
            meta(),
        );
        assert_eq!(
            (refused.exit(), refused.http_status(200), refused.is_error()),
            (2, 409, true)
        );
        let text = line(&refused);
        assert!(!text.contains(' ') || text.contains("the plan changed"));
        assert!(text.starts_with(r#"{"ok":false,"error":{"code":"PLAN_STALE""#));
    }

    #[test]
    #[should_panic(expected = "a refusal carries no data")]
    fn a_refusal_with_data_is_a_bug() {
        let _refused =
            Envelope::failure_with_data(Error::core("INPUT_INVALID", "no"), json!({}), meta());
    }

    #[test]
    fn a_stream_starts_with_the_end_s_meta() {
        let meta = Meta::new("acme", "1.0.0", "1.0").operation("build");
        let start: StreamLine = StreamLine::start(&meta);
        assert_eq!(
            serde_json::to_value(&start).expect("JSON"),
            json!({"type": "start", "contract": "atip/2", "contractVersion": "2.0", "tool": "acme",
                "toolVersion": "1.0.0", "operation": "build", "schemaVersion": "1.0"})
        );
        let event: StreamLine = StreamLine::Event(json!({"step": "compile"}));
        assert_eq!(
            line(&event),
            r#"{"type":"event","data":{"step":"compile"}}"#
        );
        let end: StreamLine = StreamLine::End(Box::new(Envelope::success(json!({}), meta)));
        assert!(line(&end).starts_with(r#"{"type":"end","result":{"ok":true"#));
    }

    #[cfg(feature = "validate")]
    fn full_meta() -> Meta {
        Meta {
            operation: Some("deploys.create".to_string()),
            contract: CONTRACT,
            contract_version: CONTRACT_VERSION,
            schema_version: "1.0".to_string(),
            tool: "acme".to_string(),
            tool_version: "1.0.0".to_string(),
            output: Some("Deployment".to_string()),
            work: Some(full_work()),
            context: Some(Map::from_iter([("team".to_string(), json!("core"))])),
            next: vec![Step::new("deploys.get", Map::new())],
            warnings: vec![full_warning()],
            coverage: Some(json!({"pages": 1})),
            page: Some(full_page()),
            truncated: Some(full_truncated()),
            included: vec![full_included()],
            fields: vec!["id".to_string()],
            extensions: BTreeMap::from([("x-acme".to_string(), json!(1))]),
        }
    }

    /// `meta` with every optional member absent and every required string empty.
    #[cfg(feature = "validate")]
    fn empty_meta() -> Meta {
        Meta {
            operation: None,
            contract: CONTRACT,
            contract_version: CONTRACT_VERSION,
            schema_version: String::new(),
            tool: String::new(),
            tool_version: String::new(),
            output: None,
            work: None,
            context: None,
            next: Vec::new(),
            warnings: Vec::new(),
            coverage: None,
            page: None,
            truncated: None,
            included: Vec::new(),
            fields: Vec::new(),
            extensions: BTreeMap::new(),
        }
    }

    #[cfg(feature = "validate")]
    fn full_work() -> Work {
        Work {
            id: "d-7f3a".to_string(),
            state: WorkState::Working,
            created_at: "2026-12-01T10:00:00Z".to_string(),
            updated_at: "2026-12-01T10:00:00Z".to_string(),
        }
    }

    #[cfg(feature = "validate")]
    fn full_warning() -> Warning {
        Warning {
            code: "PAGE_DEPRECATED".to_string(),
            message: "the page is old".to_string(),
            field: Some("/id".to_string()),
        }
    }

    #[cfg(feature = "validate")]
    fn full_page() -> Page {
        Page {
            returned: 1,
            next_cursor: Some("c2".to_string()),
            total: Some(2),
        }
    }

    #[cfg(feature = "validate")]
    fn full_truncated() -> Truncated {
        Truncated {
            path: "/items".to_string(),
            kept: 1,
            total: Some(2),
            bytes: Some(10),
            max_bytes: Some(10),
        }
    }

    #[cfg(feature = "validate")]
    fn full_included() -> Included {
        Included {
            path: "/owners".to_string(),
            total: Some(3),
            next: Step::new("users.list", Map::new()),
        }
    }

    #[cfg(feature = "validate")]
    #[test]
    fn meta_and_its_parts_write_the_members_of_their_schemas() {
        lists(
            "WorkState",
            Shape::Envelope,
            &["/$defs/work/properties/state"],
            &variants!(WorkState: Working Done Failed Cancelled),
        );
        holds(
            "Meta",
            (Shape::Envelope, "/$defs/meta"),
            &full_meta(),
            &empty_meta(),
            &[],
        );
        holds(
            "Work",
            (Shape::Envelope, "/$defs/work"),
            &full_work(),
            &Work {
                id: String::new(),
                state: WorkState::Working,
                created_at: String::new(),
                updated_at: String::new(),
            },
            &[],
        );
        holds(
            "Page",
            (Shape::Envelope, "/$defs/page"),
            &full_page(),
            &Page {
                returned: 0,
                next_cursor: None,
                total: None,
            },
            &[],
        );
        holds(
            "Truncated",
            (Shape::Envelope, "/$defs/truncated"),
            &full_truncated(),
            &Truncated {
                path: String::new(),
                kept: 0,
                total: None,
                bytes: None,
                max_bytes: None,
            },
            &[],
        );
        holds(
            "Included",
            (Shape::Envelope, "/$defs/included"),
            &full_included(),
            &Included {
                path: String::new(),
                total: None,
                next: Step::new("", Map::new()),
            },
            &[],
        );
        holds(
            "Warning",
            (Shape::Envelope, "/$defs/warning"),
            &full_warning(),
            &Warning {
                code: String::new(),
                message: String::new(),
                field: None,
            },
            &[],
        );
    }

    #[cfg(feature = "validate")]
    #[test]
    fn an_envelope_and_a_stream_line_write_the_members_of_their_schemas() {
        let failed = || Error::core("INPUT_INVALID", "no");
        let success: Envelope = Envelope::Success {
            data: json!({}),
            meta: full_meta(),
        };
        let failure = Envelope::Failure {
            error: failed(),
            data: Some(json!({})),
            meta: full_meta(),
        };
        holds(
            "Envelope::Success",
            (Shape::Envelope, "/$defs/success"),
            &success,
            &Envelope::Success {
                data: Value::Null,
                meta: empty_meta(),
            },
            &[],
        );
        holds(
            "Envelope::Failure",
            (Shape::Envelope, "/$defs/failure"),
            &failure,
            &Envelope::Failure {
                error: failed(),
                data: None,
                meta: empty_meta(),
            },
            &[],
        );
        let defs: Vec<&str> = [&success, &failure]
            .iter()
            .map(|envelope| match envelope {
                Envelope::Success { .. } => "#/$defs/success",
                Envelope::Failure { .. } => "#/$defs/failure",
            })
            .collect();
        chooses("Envelope", Shape::Envelope, "", &defs);

        let start: StreamLine = StreamLine::Start {
            contract_version: CONTRACT_VERSION,
            operation: "build".to_string(),
            tool: "acme".to_string(),
            tool_version: "1.0.0".to_string(),
            schema_version: "1.0".to_string(),
            output: Some("Line".to_string()),
        };
        let event: StreamLine = StreamLine::Event(json!({"step": "compile"}));
        let end: StreamLine = StreamLine::End(Box::new(success));
        holds(
            "StreamLine::Start",
            (Shape::StreamLine, "/$defs/start"),
            &start,
            &StreamLine::Start {
                contract_version: "",
                operation: String::new(),
                tool: String::new(),
                tool_version: String::new(),
                schema_version: String::new(),
                output: None,
            },
            &[],
        );
        holds(
            "StreamLine::Event",
            (Shape::StreamLine, "/$defs/event"),
            &event,
            &StreamLine::Event(Value::Null),
            // the crate numbers no event
            &["id"],
        );
        holds(
            "StreamLine::End",
            (Shape::StreamLine, "/$defs/end"),
            &end,
            &StreamLine::End(Box::new(Envelope::Success {
                data: Value::Null,
                meta: empty_meta(),
            })),
            &[],
        );
        let defs: Vec<&str> = [&start, &event, &end]
            .iter()
            .map(|line| match line {
                StreamLine::Start { .. } => "#/$defs/start",
                StreamLine::Event(_) => "#/$defs/event",
                StreamLine::End(_) => "#/$defs/end",
            })
            .collect();
        chooses("StreamLine", Shape::StreamLine, "", &defs);
    }
}
