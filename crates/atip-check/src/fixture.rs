//! The fixture file (approaches/checker.md 5): the state a tool's checks run against and the requests they need.
//!
//! Every request in it is an invocation `{operation, arguments}`, the shape of a step (ATIP-0021 1.1), which the driver of the
//! binding renders (the CLI driver by ATIP-0034 Table T9). Requests are grouped under the operation they call, in `operations`;
//! each one's `operation` must be that key. Nothing in the file declares a feature absent: which operation pages, previews
//! or streams comes from the tool's catalog.

use std::collections::BTreeMap;
use std::path::Path;
use std::time::Duration;

use serde::Deserialize;
use serde_json::{Map, Value};

use atip::{Error, Step};

use crate::output::fixture_invalid;

/// The time limit of one request when the fixture names none.
pub const DEFAULT_TIMEOUT: Duration = Duration::from_secs(30);

/// One request `{operation, arguments}`.
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Invocation {
    pub operation: String,
    #[serde(default)]
    pub arguments: Map<String, Value>,
}

impl Invocation {
    /// The step this request is.
    pub fn step(&self) -> Step {
        Step::new(self.operation.clone(), self.arguments.clone())
    }
}

/// One row of the fixture's copy of the error registry: what a code's `refused` and `retryable` are, and, when listed,
/// the names of its reasons. The prose of `meaning` and `fix` is not part of it.
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Row {
    pub code: String,
    pub refused: bool,
    pub retryable: bool,
    #[serde(default)]
    pub reasons: Option<Vec<String>>,
}

/// Where the registry the checks compare with comes from.
#[derive(Debug, Clone, PartialEq)]
pub enum Registry {
    /// No registry named: the checks that need one are `unprovided` unless the tool answers `schema` with `errors`.
    Absent,
    /// `"from-schema"`: the tool's own `schema` answers, compared with nothing.
    FromSchema,
    /// The fixture's own list, which the tool's registry must equal.
    Listed(Vec<Row>),
}

/// A batch the fixture expects to stop at `index` during its execution (ATIP-0047 2).
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct BatchCase {
    pub input: Vec<Value>,
    pub index: usize,
}

/// An operation that accepts work (ATIP-0044 1): the request that starts it, the environment variable the tool's test build
/// reads to pick its worker's outcome, and the outcomes that fake worker supports.
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Async {
    pub start: Invocation,
    pub worker: String,
    pub outcomes: Vec<String>,
}

/// The requests and facts of one operation.
#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct Entries {
    /// Requests that succeed in the fixture state.
    #[serde(default)]
    pub ok: Vec<Invocation>,
    /// Requests that leave one required argument out (`L0.no-prompt`).
    #[serde(default)]
    pub missing_value: Vec<Invocation>,
    /// Requests that answer `meta.page.nextCursor` in the fixture state.
    #[serde(default)]
    pub paged: Vec<Invocation>,
    /// Field selections, each given as `fields` to the first `ok` request.
    #[serde(default)]
    pub fields: Vec<Vec<String>>,
    /// Per argument, values that lie outside a `pattern` or another structural domain.
    #[serde(default)]
    pub domain_rejects: BTreeMap<String, Vec<Value>>,
    /// Preview requests of a destructive operation (no `commit`).
    #[serde(default)]
    pub preview: Vec<Invocation>,
    /// Paths a successful `read` with an `effectNote` may change (`crate::glob`).
    #[serde(default)]
    pub allowed_effects: Vec<String>,
    /// Batches that stop during execution at `index`.
    #[serde(default)]
    pub batch_fails_at: Vec<BatchCase>,
    #[serde(rename = "async", default)]
    pub asynchronous: Option<Async>,
    /// Requests of a check operation whose scope holds nothing (`L0.unverifiable`).
    #[serde(default)]
    pub empty_scope: Vec<Invocation>,
    /// Batches whose every element gives an `idempotencyKey`, each sent twice (`L2.idempotency-key`).
    #[serde(default)]
    pub keyed_batches: Vec<Vec<Value>>,
}

/// A `schema` search the tool should answer with `expect` among the first five operations.
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Search {
    pub query: String,
    pub expect: String,
}

/// How the drivers that start the tool as a server do it, one entry per binding (approaches/checker.md 3.4, 3.5).
#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Serve {
    /// The HTTP server.
    #[serde(default)]
    pub http: Option<HttpServe>,
    /// The MCP server over stdio.
    #[serde(default)]
    pub mcp: Option<McpServe>,
}

/// How the MCP driver starts the tool as an MCP server over stdio (ATIP-0012 1.1; approaches/checker.md 3.5): the binary
/// under test with `argv`, in the copy of the fixture state its sequence runs in, with the fixture's variables and `env`
/// (credentials over stdio come from the environment, ATIP-0039 2.3).
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct McpServe {
    /// The arguments after the binary that start the server (none for a binary that is an MCP server).
    #[serde(default)]
    pub argv: Vec<String>,
    /// Variables the server gets besides the fixture's (also in the empty state of `L1.no-state`: they start it).
    #[serde(default)]
    pub env: BTreeMap<String, String>,
}

/// How the HTTP driver starts the tool as a server (approaches/checker.md 3.4): the binary under test with `argv`, in
/// the copy of the fixture state its sequence runs in, with the fixture's variables and `env`.
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct HttpServe {
    /// The arguments after the binary that start the server (none for a binary that is a server).
    #[serde(default)]
    pub argv: Vec<String>,
    /// Variables the server gets besides the fixture's (also in the empty state of `L1.no-state`: they start it).
    #[serde(default)]
    pub env: BTreeMap<String, String>,
    /// The server's base URL, `http://host:port/base`, `{port}` standing for a free port the checker picks (also in
    /// `argv` and `env`). Without it, the first `http://` URL the server prints on stdout is the base URL. Without
    /// `{port}` it is one address for every server, and a run has one job.
    #[serde(default)]
    pub url: Option<String>,
    /// The path under the base whose `GET` answers with a status below `500` once the server is ready; by default the
    /// derived OpenAPI document, `/{surface}/openapi.json`.
    #[serde(default)]
    pub ready: Option<String>,
    /// The tool's surface version segment, the first path segment under the base (`tree.surface`, ATIP-0037 1.1):
    /// `v1` by default. The routes of every request start with it, `schema` included.
    #[serde(default = "default_surface")]
    pub surface: String,
    /// The headers of a valid credential, sent with every request but the ones that check authentication.
    #[serde(default)]
    pub credentials: BTreeMap<String, String>,
    /// The operations that answer a request without a caller: the deployment's choice (ATIP-0017 2.1).
    #[serde(default)]
    pub open: Vec<String>,
    /// The bound of the probe's operation on a request body, in bytes. `L0.http-too-large` reads `input.maxBytes` of the
    /// operation document when the tool answers one, and this member otherwise: the L0 bound is the tool's own until it
    /// serves operation documents (ATIP-0019 6.1).
    #[serde(default)]
    pub max_bytes: Option<u64>,
}

impl HttpServe {
    /// The path whose `GET` says the server is ready.
    pub fn ready_path(&self) -> String {
        self.ready
            .clone()
            .unwrap_or_else(|| format!("/{}/openapi.json", self.surface))
    }
}

fn default_surface() -> String {
    "v1".to_string()
}

/// The fixture file as written.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
struct File {
    #[serde(default)]
    prepare: Vec<Vec<String>>,
    #[serde(default)]
    setup: Vec<Invocation>,
    #[serde(default)]
    env: BTreeMap<String, String>,
    #[serde(default)]
    timeout_seconds: Option<u64>,
    #[serde(default)]
    probe: Option<Invocation>,
    #[serde(default)]
    not_run: Vec<String>,
    #[serde(default)]
    registry: Option<Value>,
    #[serde(default)]
    warnings: Option<Vec<String>>,
    #[serde(default)]
    key_store: Vec<String>,
    #[serde(default)]
    session_env: Option<String>,
    #[serde(default)]
    operations: BTreeMap<String, Entries>,
    #[serde(default)]
    search: Vec<Search>,
    #[serde(default)]
    serve: Serve,
}

/// The fixture, checked for shape.
#[derive(Debug, Clone, PartialEq)]
pub struct Fixture {
    /// Programs, each its argv, that make the world the tool works in, run once in the template before `setup`.
    pub prepare: Vec<Vec<String>>,
    /// Requests of the tool that build its state, run once in the template.
    pub setup: Vec<Invocation>,
    /// The variables added to every request's environment, by name.
    pub env: Vec<(String, String)>,
    pub timeout: Duration,
    /// A request that runs without state: the subject of the argv probes, and the reader of remote state after a refusal.
    pub probe: Option<Invocation>,
    /// Operations that do not end on their own: each runs once, up to its first JSON document.
    pub not_run: Vec<String>,
    pub registry: Registry,
    /// The fixture's copy of the warning registry's codes, with a listed registry.
    pub warnings: Option<Vec<String>>,
    /// Paths of the files that hold the tool's idempotency keys (`crate::glob`): a refused request that gave a key may
    /// change their bytes, since it reserves the key and frees it again (ATIP-0043 1 step 8).
    pub key_store: Vec<String>,
    /// The variable the tool documents for the party it remembers plans for (`planMemory`, ATIP-0041 1.6): the CLI checks
    /// set it to name one party and another.
    pub session_env: Option<String>,
    pub operations: BTreeMap<String, Entries>,
    pub search: Vec<Search>,
    /// How to start the tool as a server, per binding: what the HTTP and MCP drivers need.
    pub serve: Serve,
}

impl Fixture {
    /// A fixture with nothing in it.
    pub fn empty() -> Self {
        Self {
            prepare: Vec::new(),
            setup: Vec::new(),
            env: Vec::new(),
            timeout: DEFAULT_TIMEOUT,
            probe: None,
            not_run: Vec::new(),
            registry: Registry::Absent,
            warnings: None,
            key_store: Vec::new(),
            session_env: None,
            operations: BTreeMap::new(),
            search: Vec::new(),
            serve: Serve::default(),
        }
    }

    /// The entries of `operation`, empty when the fixture lists none.
    pub fn entries(&self, operation: &str) -> &Entries {
        static NONE: std::sync::LazyLock<Entries> = std::sync::LazyLock::new(Entries::default);
        self.operations.get(operation).unwrap_or(&NONE)
    }

    /// Whether `operation` is listed under `notRun`.
    pub fn is_not_run(&self, operation: &str) -> bool {
        self.not_run.iter().any(|id| id == operation)
    }

    /// Reads and checks the fixture at `path`.
    ///
    /// # Errors
    /// `FIXTURE_INVALID` with the reason `UNREADABLE`, `NOT_JSON` or `WRONG_SHAPE`.
    pub fn read(path: &Path) -> Result<Self, Error> {
        let text = std::fs::read_to_string(path).map_err(|error| {
            fixture_invalid(
                "UNREADABLE",
                format!("the fixture {} cannot be read: {error}", path.display()),
            )
        })?;
        let value: Value = serde_json::from_str(&text).map_err(|error| {
            fixture_invalid(
                "NOT_JSON",
                format!("the fixture {} is not JSON: {error}", path.display()),
            )
        })?;
        Self::from_value(value)
    }

    /// The fixture of the JSON document `value`.
    ///
    /// # Errors
    /// `FIXTURE_INVALID` with the reason `WRONG_SHAPE`.
    pub fn from_value(value: Value) -> Result<Self, Error> {
        let shape = |message: String| fixture_invalid("WRONG_SHAPE", message);
        let file: File = serde_json::from_value(value)
            .map_err(|error| shape(format!("the fixture has the wrong shape: {error}")))?;
        let registry =
            match file.registry {
                None => Registry::Absent,
                Some(Value::String(word)) if word == "from-schema" => Registry::FromSchema,
                Some(rows @ Value::Array(_)) => Registry::Listed(
                    serde_json::from_value(rows)
                        .map_err(|error| shape(format!("registry: {error}")))?,
                ),
                Some(_) => return Err(shape(
                    "registry is \"from-schema\" or a list of {code, refused, retryable, reasons}"
                        .to_string(),
                )),
            };
        if registry == Registry::FromSchema && file.warnings.is_some() {
            return Err(shape(
                "warnings is taken from the tool with \"registry\": \"from-schema\"; leave it out"
                    .to_string(),
            ));
        }
        if file.prepare.iter().any(Vec::is_empty) {
            return Err(shape("a prepare entry is an empty argv".to_string()));
        }
        let timeout = match file.timeout_seconds {
            None => DEFAULT_TIMEOUT,
            Some(0) => return Err(shape("timeoutSeconds is at least 1".to_string())),
            Some(seconds) => Duration::from_secs(seconds),
        };
        let ids = |invocations: &[Invocation], what: &str| -> Result<(), Error> {
            for invocation in invocations {
                if !atip::id::is_operation_id(&invocation.operation) {
                    return Err(shape(format!(
                        "{what}: {} is not an operation id",
                        invocation.operation
                    )));
                }
            }
            Ok(())
        };
        ids(&file.setup, "setup")?;
        ids(file.probe.as_slice(), "probe")?;
        for (id, entries) in &file.operations {
            let lists: [(&str, &[Invocation]); 5] = [
                ("ok", &entries.ok),
                ("missingValue", &entries.missing_value),
                ("paged", &entries.paged),
                ("preview", &entries.preview),
                ("emptyScope", &entries.empty_scope),
            ];
            for (name, invocations) in lists {
                if let Some(other) = invocations.iter().find(|i| i.operation != *id) {
                    return Err(shape(format!(
                        "operations.{id}.{name} calls {}, not {id}",
                        other.operation
                    )));
                }
            }
            if let Some(asynchronous) = &entries.asynchronous {
                if asynchronous.start.operation != *id {
                    return Err(shape(format!(
                        "operations.{id}.async.start calls {}, not {id}",
                        asynchronous.start.operation
                    )));
                }
                if let Some(outcome) = asynchronous
                    .outcomes
                    .iter()
                    .find(|outcome| !["done", "failed", "timeout"].contains(&outcome.as_str()))
                {
                    return Err(shape(format!(
                        "operations.{id}.async.outcomes: {outcome} is not done, failed or timeout"
                    )));
                }
            }
            for case in &entries.batch_fails_at {
                if case.index >= case.input.len() {
                    return Err(shape(format!(
                        "operations.{id}.batchFailsAt: index {} is past the batch",
                        case.index
                    )));
                }
            }
            if entries.keyed_batches.iter().any(|batch| {
                batch.is_empty()
                    || batch
                        .iter()
                        .any(|document| !document["idempotencyKey"].is_string())
            }) {
                return Err(shape(format!(
                    "operations.{id}.keyedBatches: a batch is a list of documents, each with an idempotencyKey"
                )));
            }
        }
        if let Some(serve) = &file.serve.http {
            let url = serve.url.as_deref().map(|url| url.replace("{port}", "1"));
            if url.is_some_and(|url| crate::wire::Origin::parse(&url).is_none()) {
                return Err(shape(
                    "serve.http.url is an http:// URL, {port} for the port the checker picks"
                        .to_string(),
                ));
            }
            if !serve.ready_path().starts_with('/') {
                return Err(shape(
                    "serve.http.ready is a path under the base, starting with /".to_string(),
                ));
            }
            if !(serve.surface.len() > 1
                && serve.surface.starts_with('v')
                && serve.surface[1..].bytes().all(|byte| byte.is_ascii_digit())
                && !serve.surface[1..].starts_with('0'))
            {
                return Err(shape(
                    "serve.http.surface is the tool's surface segment, ^v[1-9][0-9]*$ (ATIP-0022 3.1)"
                        .to_string(),
                ));
            }
        }
        Ok(Self {
            prepare: file.prepare,
            setup: file.setup,
            env: file.env.into_iter().collect(),
            timeout,
            probe: file.probe,
            not_run: file.not_run,
            registry,
            warnings: file.warnings,
            key_store: file.key_store,
            session_env: file.session_env,
            operations: file.operations,
            search: file.search,
            serve: file.serve,
        })
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::{Fixture, Registry};

    #[test]
    fn a_fixture_reads_its_requests_as_invocations_under_their_operation() {
        let fixture = Fixture::from_value(json!({
            "setup": [{"operation": "items.create", "arguments": {"name": "a"}}],
            "registry": "from-schema",
            "operations": {"items.list": {"ok": [{"operation": "items.list"}], "fields": [["name"]]}}
        }))
        .expect("a fixture");
        assert_eq!(fixture.setup[0].step().to_argv()[0], "items");
        assert_eq!(fixture.registry, Registry::FromSchema);
        assert_eq!(fixture.entries("items.list").fields, [["name"]]);
        assert!(fixture.entries("nosuch").ok.is_empty());
    }

    #[test]
    fn a_request_under_another_operation_and_an_unknown_member_are_wrong_shapes() {
        for document in [
            json!({"operations": {"item_list": {"ok": [{"operation": "item_show"}]}}}),
            json!({"operations": {"item_list": {"emptyScope": [{"operation": "item_show"}]}}}),
            json!({"operations": {"item_create": {"keyedBatches": [[{"name": "a"}]]}}}),
            json!({"operations": {"item_list": {"oks": []}}}),
            json!({"registry": "from-schema", "warnings": []}),
            json!({"setup": [["item", "add"]]}),
            json!({"serve": {"http": {"argv": ["serve"], "ready": "openapi.json"}}}),
            json!({"serve": {"http": {"argv": ["serve"], "url": "https://x"}}}),
            json!({"serve": {"argv": ["serve"]}}),
            json!({"serve": {"mcp": {"argv": ["mcp"], "url": "http://x"}}}),
        ] {
            let error = Fixture::from_value(document.clone()).expect_err("wrong shape");
            assert_eq!(
                (error.code(), error.reason_name()),
                ("FIXTURE_INVALID", Some("WRONG_SHAPE")),
                "{document}"
            );
        }
    }
}
