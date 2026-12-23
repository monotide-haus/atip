//! The plan of a destructive operation, its digest, and the commit gate (ATIP-0041 1, ATIP-0002 3.2).
//!
//! A destructive operation run without `commit` is a **preview**: it computes the [`Plan`], makes no effect, and
//! answers with a [`Preview`] (`planDigest`, `effects`, `committed: false`) whose first `meta.next` step is the exact
//! commit step ([`commit_step`]: the request's arguments plus `commit: true` and `planDigest`, ATIP-0041 1.1). Run with
//! `commit: true` and a `planDigest` it recomputes the plan and goes through [`gate`]: the same digest passes, another
//! is `PLAN_STALE` (`field` `/planDigest`, nothing changed, `meta.next[0]` the fresh preview step: the arguments without
//! `commit` and `planDigest`, ATIP-0041 1.3), and one of the two arguments without the other is refused by [`mode`]
//! (`INPUT_INVALID`, reason `CONSTRAINT`, or the tool's finer code, or the code of the `requires` constraints
//! [`commit_constraints`] declare).
//!
//! The digest is `sha256:` and the lower-case hex SHA-256 of the RFC 8785 canonical JSON ([`crate::jcs`]) of
//! `{"effects": [...], "inputs": {...}}` (ATIP-0041 1.2). The effects are in the order the tool lists them; `inputs` is what
//! the tool says determines them: the normalised arguments and a digest of every state and file content the plan read.
//! The crate does not look inside `inputs`, so the same plan has the same digest in every tool that agrees on its
//! `inputs`, and a plan that left something out of it would not be refused when that changes. When a remote backend
//! computes the digest, the tool passes it through and uses only [`gate`].
//!
//! [`stopped_part_way`] is the other end of a commit: an operation that, after some effects, meets a situation it would
//! have refused before its work (ATIP-0002 3.2) reports the tool's own `<SUBJECT>_INCOMPLETE` code with the refused code as
//! its `reason`, and leads `meta.next` with a step that reads what was done.
//!
//! The crate has no code that makes an effect: a preview and a refusal make none (ATIP-0008 2) because nothing here can.

use std::collections::BTreeMap;
use std::fmt;

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};

use crate::condition::{Condition, is_refusal};
use crate::doc::Constraint;
use crate::error::{CodeInfo, Error, Hint};
use crate::jcs;
use crate::step::Step;

/// The prefix of every digest the crate computes.
pub const DIGEST_PREFIX: &str = "sha256:";

/// `commit` and `planDigest` require each other (ATIP-0041 1.3): the two `requires` constraints an operation document lists
/// for them. A tool adds its own `code` to a rule ([`Constraint::code`]) when it registers a finer code than
/// `INPUT_INVALID` for it.
pub fn commit_constraints() -> [Constraint; 2] {
    [
        Constraint::requires("commit", Vec::new(), ["planDigest"]),
        Constraint::requires("planDigest", Vec::new(), ["commit"]),
    ]
}

/// One thing a commit would do (ATIP-0041 1.1): the `action` and its target, precise enough that a caller can decide from
/// the effects alone. `path` is a file (relative to the tool's root), `record` a record that is not a file, `detail`
/// where it goes or why. A tool may add members of its own ([`Effect::with`], such as a `target`); they are part of the
/// digest.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Effect {
    /// What happens: `delete`, `move`, `upload`, `rewrite`, `append`, ...
    pub action: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub path: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub record: Option<String>,
    /// Where it goes, or why: a sentence, or a JSON value the tool structures (`{"from": 1, "to": 2}`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub detail: Option<Value>,
    /// The tool's own members, written after the contract's.
    #[serde(flatten, skip_serializing_if = "BTreeMap::is_empty")]
    extensions: BTreeMap<String, Value>,
}

impl Effect {
    /// An effect that names no target.
    pub fn new(action: impl Into<String>) -> Self {
        Effect {
            action: action.into(),
            path: None,
            record: None,
            detail: None,
            extensions: BTreeMap::new(),
        }
    }

    /// An effect on a file.
    pub fn path(action: impl Into<String>, path: impl Into<String>) -> Self {
        Effect {
            path: Some(path.into()),
            ..Effect::new(action)
        }
    }

    /// An effect on a record that is not a file.
    pub fn record(action: impl Into<String>, record: impl Into<String>) -> Self {
        Effect {
            record: Some(record.into()),
            ..Effect::new(action)
        }
    }

    /// Where it goes, or why, when the action alone does not say.
    #[must_use]
    pub fn detail(mut self, detail: impl Into<Value>) -> Self {
        self.detail = Some(detail.into());
        self
    }

    /// A member of the tool's own. A name the contract has (`action`, `path`, `record`, `detail`) is not one a tool can
    /// replace.
    #[must_use]
    pub fn with(mut self, name: impl Into<String>, value: impl Into<Value>) -> Self {
        let name = name.into();
        if !["action", "path", "record", "detail"].contains(&name.as_str()) {
            self.extensions.insert(name, value.into());
        }
        self
    }
}

/// What a commit would do and what it rests on: the thing the digest covers (ATIP-0041 1.2).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Plan {
    /// Every effect the commit would make, in the order it makes them (the order is part of the digest).
    pub effects: Vec<Effect>,
    /// What determines the effects: the normalised arguments without `idempotencyKey`, `commit` and `planDigest`, and a
    /// digest of each state and file content the plan read.
    /// A JSON object whose content the tool decides; the crate does not look inside it.
    pub inputs: Map<String, Value>,
}

impl Plan {
    pub fn new(effects: Vec<Effect>, inputs: Map<String, Value>) -> Self {
        Plan { effects, inputs }
    }

    /// The digest of the plan, or the number it holds that a digest cannot (see [`crate::jcs`]).
    pub fn digest(&self) -> Result<PlanDigest, jcs::Error> {
        digest_of(&serde_json::to_value(self).expect("a plan serializes"))
    }

    /// The report of a preview of this plan.
    pub fn preview(&self) -> Result<Preview, jcs::Error> {
        Ok(Preview {
            plan_digest: self.digest()?.0,
            effects: self.effects.clone(),
            committed: false,
        })
    }
}

/// The digest of a plan written as a JSON document: `sha256:` and the lower-case hex SHA-256 of its RFC 8785 text (ATIP-0041 1.2). For a plan whose shape is the tool's own (the digest covers whatever document a tool builds), and what
/// [`Plan::digest`] is made of. The document holds only what JCS writes the same everywhere: an integer beyond
/// ±(2^53-1) goes in as a string (a [`jcs::Error`] otherwise), and a string holds valid Unicode, which a Rust `str` is.
pub fn digest_of(plan: &Value) -> Result<PlanDigest, jcs::Error> {
    Ok(PlanDigest(format!(
        "{DIGEST_PREFIX}{}",
        jcs::sha256_hex(jcs::to_string(plan)?.as_bytes())
    )))
}

/// A digest as `sha256:` and 64 lower-case hex digits.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PlanDigest(String);

impl PlanDigest {
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for PlanDigest {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

/// The `data` of a destructive operation's answer (ATIP-0041 1.1): `planDigest`, `effects`, `committed`. A tool's report
/// schema ([`preview_schema`]) adds members of its own beside these.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Preview {
    /// The digest of the plan; a commit repeats it as `planDigest`.
    pub plan_digest: String,
    /// Every effect the commit would make, in the order it makes them.
    pub effects: Vec<Effect>,
    /// `false` for a preview, `true` after the commit.
    pub committed: bool,
}

impl Preview {
    /// The same report, marked as acted on.
    #[must_use]
    pub fn committed(mut self) -> Self {
        self.committed = true;
        self
    }
}

/// The JSON Schema of [`Preview`] (draft 2020-12) for a tool's report schema to start from: an object with the three
/// members and no reference, so it can stand as one member of the operation's `schemas`.
pub fn preview_schema() -> Value {
    json!({
        "type": "object",
        "required": ["planDigest", "effects", "committed"],
        "properties": {
            "planDigest": {"type": "string", "minLength": 1},
            "effects": {"type": "array", "items": {
                "type": "object",
                "required": ["action"],
                "properties": {
                    "action": {"type": "string"},
                    "path": {"type": "string"},
                    "record": {"type": "string"},
                    "detail": {}
                }
            }},
            "committed": {"type": "boolean"}
        }
    })
}

/// An error and the `meta.next` that goes with it: what a refusal or a failure of this module answers.
#[derive(Debug, Clone, PartialEq)]
pub struct Failure {
    pub error: Error,
    /// The `meta.next` of the answer, best first.
    pub next: Vec<Step>,
}

/// The arguments without the two that make a request a commit.
fn without_commit(arguments: &Map<String, Value>) -> Map<String, Value> {
    arguments
        .iter()
        .filter(|(name, _)| !["commit", "planDigest"].contains(&name.as_str()))
        .map(|(name, value)| (name.clone(), value.clone()))
        .collect()
}

/// The step that commits `digest` (ATIP-0041 1.1): `operation` with the request's `arguments` plus `"commit": true` and
/// `"planDigest": digest`. A destructive operation takes no secret argument, so `arguments` echo nothing to hide.
pub fn commit_step(operation: &str, arguments: &Map<String, Value>, digest: &PlanDigest) -> Step {
    Step::new(operation, without_commit(arguments))
        .with("commit", true)
        .with("planDigest", digest.as_str())
        .reason("carry out exactly the previewed plan")
}

/// The preview step that goes with `arguments` (ATIP-0041 1.3): the same arguments without `commit`, `planDigest` and `cursor`,
/// the first page of the new plan, since the cursor of the plan that is gone resumes nothing.
pub fn preview_step(operation: &str, arguments: &Map<String, Value>) -> Step {
    let mut first = without_commit(arguments);
    first.remove("cursor");
    Step::new(operation, first).reason("preview again for a new digest")
}

/// What a request asks of a destructive operation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Mode {
    /// Neither argument: compute the plan, make no effect.
    Preview,
    /// Both: act when the plan's digest is the one given.
    Commit(String),
}

/// One of `commit` and `planDigest` given without the other (ATIP-0041 1.3).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Unpaired {
    /// The argument that is missing: `planDigest` or `commit`.
    pub missing: &'static str,
}

impl Unpaired {
    /// The refusal: `INPUT_INVALID` with reason `CONSTRAINT`, or the code of the row when the tool registered a finer
    /// one, or the `code` of the `requires` constraint that says the relation (ATIP-0002 4.2, ATIP-0023 1.1). `field` is the
    /// missing argument, which the caller can add (or remove the one it gave).
    pub fn error(self, finer: Option<&CodeInfo>) -> Error {
        let given = if self.missing == "commit" {
            "planDigest"
        } else {
            "commit"
        };
        let message = format!(
            "{given} needs {}: a commit repeats the digest of the preview, and a digest is for a commit",
            self.missing
        );
        let error = match finer {
            Some(row) => Error::new(row, message),
            None => Error::core("INPUT_INVALID", message).reason("CONSTRAINT"),
        };
        error.argument(self.missing).hint(Hint::text(
            "run the operation without them for a preview, then commit with the commit and planDigest it returns",
        ))
    }
}

impl fmt::Display for Unpaired {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{} is missing", self.missing)
    }
}

impl std::error::Error for Unpaired {}

/// The mode the request's `arguments` select: a preview for neither `commit: true` nor `planDigest`, a commit for both,
/// [`Unpaired`] for one. `commit: false` is not given.
pub fn mode(arguments: &Map<String, Value>) -> Result<Mode, Unpaired> {
    let commit = arguments.get("commit") == Some(&Value::Bool(true));
    let digest = arguments.get("planDigest").and_then(Value::as_str);
    match (commit, digest) {
        (false, None) => Ok(Mode::Preview),
        (true, Some(digest)) => Ok(Mode::Commit(digest.to_string())),
        (true, None) => Err(Unpaired {
            missing: "planDigest",
        }),
        (false, Some(_)) => Err(Unpaired { missing: "commit" }),
    }
}

/// Whether a request acts: `Ok(false)` for a preview, `Ok(true)` for a commit of exactly the plan whose digest is
/// `current`, and `PLAN_STALE` for a commit of another (ATIP-0041 1.3). `current` is the digest of the plan the tool has
/// just recomputed ([`Plan::digest`]), or the one the system that makes the effects computed. The comparison is exact: a
/// digest that differs in one character, or one written without the `sha256:` prefix, is another digest. `operation` and
/// `arguments` are the request's, for the preview step that leads `meta.next`.
///
/// # Errors
/// [`Failure`] holding `PLAN_STALE` (`field` `/planDigest`, no `received`: the digest given is not repeated, nothing was changed, the hint
/// and `next[0]` the preview step).
pub fn gate(
    mode: &Mode,
    current: &str,
    operation: &str,
    arguments: &Map<String, Value>,
) -> Result<bool, Failure> {
    match mode {
        Mode::Preview => Ok(false),
        Mode::Commit(given) if given == current => Ok(true),
        Mode::Commit(_) => {
            let preview = preview_step(operation, arguments);
            let error = Error::core(
                "PLAN_STALE",
                "the plan changed since the preview; nothing was changed",
            )
            .field("/planDigest")
            .hint(Hint::from(preview.clone()));
            Err(Failure {
                error,
                next: vec![preview],
            })
        }
    }
}

/// An operation that stopped part-way, after an earlier step made effects, because it met a situation it would have
/// refused before its work (ATIP-0002 3.2): the tool's own `<SUBJECT>_INCOMPLETE` code (`incomplete`, its row: `refused` and
/// `retryable` are the row's), `reason` the refused code alone (`refused`, a refusal code of the tool or a core one, and
/// one of the reasons registered under `incomplete`), and a `meta.next` that leads with `what_was_done`, the read step
/// that reports what was done. Repeating the commit blindly could repeat the steps that ran, so it is not what `next`
/// leads with. `message` says what stopped and what was left.
///
/// # Panics
/// When `incomplete` is not a row whose code is `<SUBJECT>_INCOMPLETE`, when `refused` is not a refusal code, or is not
/// one of the reasons registered under `incomplete`: the tool's table is wrong, which its tests catch.
pub fn stopped_part_way(
    incomplete: &'static CodeInfo,
    refused: &'static str,
    message: impl Into<String>,
    what_was_done: Step,
) -> Failure {
    assert!(
        Condition::of_code(incomplete.code)
            .is_some_and(|(_, condition)| condition == Condition::Incomplete),
        "{} is not a <SUBJECT>_INCOMPLETE code (ATIP-0002 3.2)",
        incomplete.code
    );
    assert!(
        is_refusal(refused) == Some(true),
        "{refused} is not a refusal code (ATIP-0002 3.2)"
    );
    assert!(
        incomplete.find_reason(refused).is_some(),
        "{refused} is not a reason registered under {} (ATIP-0002 3.2)",
        incomplete.code
    );
    let error = Error::new(incomplete, message).reason(refused).hint(
        Hint::from(what_was_done.clone())
            .with_text("read what was done before running anything again"),
    );
    Failure {
        error,
        next: vec![what_was_done],
    }
}

/// The stop of a commit that met a changed plan after `done` effects of `of` were made: [`stopped_part_way`] with the core
/// code `PLAN_STALE` as the reason (ATIP-0041 1.3).
///
/// # Panics
/// As [`stopped_part_way`]: `incomplete` must list `PLAN_STALE` among its reasons.
pub fn stopped_by_changed_plan(
    incomplete: &'static CodeInfo,
    done: usize,
    of: usize,
    what_was_done: Step,
) -> Failure {
    stopped_part_way(
        incomplete,
        "PLAN_STALE",
        format!(
            "the plan changed after {done} of {of} effects were made; the effects already made were not undone"
        ),
        what_was_done,
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::error::ReasonInfo;
    #[cfg(feature = "validate")]
    use crate::schema::drift::holds_schema;

    fn map(value: Value) -> Map<String, Value> {
        value.as_object().cloned().expect("an object")
    }

    fn plan(before: &str) -> Plan {
        Plan::new(
            vec![
                Effect::path("delete", "members/2019-11.jsonl").detail("412 records"),
                Effect::path("append", "audit/access.jsonl").with("target", "audit"),
            ],
            map(
                json!({"arguments": {"before": before}, "read": {"members/2019-11.jsonl": "sha256:aa"}}),
            ),
        )
    }

    #[test]
    fn a_plan_digests_as_sha256_of_its_canonical_text_and_any_change_is_another_digest() {
        let a = plan("2020-01-01").digest().expect("digest");
        assert!(
            a.as_str().starts_with("sha256:") && a.as_str().len() == 7 + 64,
            "{a}"
        );
        assert_eq!(a, plan("2020-01-01").digest().expect("digest"));
        assert_ne!(a, plan("2020-01-02").digest().expect("digest"));
        let mut reordered = plan("2020-01-01");
        reordered.effects.reverse();
        assert_ne!(
            a,
            reordered.digest().expect("digest"),
            "the order of the effects is part of the digest"
        );
    }

    #[test]
    fn a_preview_is_the_digest_the_effects_and_committed_false() {
        let preview = plan("2020-01-01").preview().expect("preview");
        let value = serde_json::to_value(&preview).expect("JSON");
        assert_eq!(value["committed"], json!(false));
        assert_eq!(value["planDigest"], json!(preview.plan_digest));
        assert_eq!(
            value["effects"][0],
            json!({"action": "delete", "path": "members/2019-11.jsonl", "detail": "412 records"})
        );
        assert_eq!(
            value["effects"][1],
            json!({"action": "append", "path": "audit/access.jsonl", "target": "audit"})
        );
        assert_eq!(
            serde_json::to_value(preview.committed()).expect("JSON")["committed"],
            json!(true)
        );
    }

    #[test]
    fn the_commit_step_is_the_requests_arguments_plus_commit_and_the_digest() {
        let digest = plan("2020-01-01").digest().expect("digest");
        let request = map(json!({"team": "core", "before": "2020-01-01"}));
        let step = commit_step("members.purge", &request, &digest);
        assert_eq!(step.operation, "members.purge");
        assert_eq!(
            step.arguments,
            map(
                json!({"team": "core", "before": "2020-01-01", "commit": true, "planDigest": digest.as_str()})
            )
        );
        assert_eq!(
            step.to_argv()[..4],
            [
                "members",
                "purge",
                "--commit",
                &format!("--plan-digest={digest}")
            ]
            .map(String::from)
        );
        // A step built from a request that was itself a commit does not carry the old pair twice.
        let again = commit_step("members.purge", &step.arguments, &digest);
        assert_eq!(again.arguments, step.arguments);
    }

    #[test]
    fn commit_and_plan_digest_require_each_other() {
        assert_eq!(mode(&map(json!({"before": "x"}))), Ok(Mode::Preview));
        assert_eq!(
            mode(&map(json!({"commit": false}))),
            Ok(Mode::Preview),
            "false is not given"
        );
        assert_eq!(
            mode(&map(json!({"commit": true, "planDigest": "sha256:aa"}))),
            Ok(Mode::Commit("sha256:aa".to_string()))
        );
        let no_digest = mode(&map(json!({"commit": true}))).expect_err("commit alone");
        let error = no_digest.error(None);
        assert_eq!(
            (
                error.code(),
                error.reason_name(),
                error.field_pointer(),
                error.refused()
            ),
            (
                "INPUT_INVALID",
                Some("CONSTRAINT"),
                Some("/planDigest"),
                true
            )
        );
        let no_commit = mode(&map(json!({"planDigest": "sha256:aa"}))).expect_err("digest alone");
        assert_eq!(no_commit.error(None).field_pointer(), Some("/commit"));
        assert_eq!(
            mode(&map(json!({"commit": false, "planDigest": "sha256:aa"})))
                .expect_err("false is not a commit")
                .missing,
            "commit"
        );
        // The constraints an operation document lists say the same relation.
        let [commit, digest] = commit_constraints();
        let declared: Vec<_> = ["commit", "planDigest"]
            .into_iter()
            .filter_map(crate::input::reserved)
            .collect();
        assert!(commit.is_broken(&declared, &map(json!({"commit": true}))));
        assert!(digest.is_broken(&declared, &map(json!({"planDigest": "x"}))));
        assert!(!commit.is_broken(&declared, &map(json!({"commit": true, "planDigest": "x"}))));
        assert!(!commit.is_broken(&declared, &map(json!({"commit": false}))));
    }

    #[test]
    fn a_registered_finer_code_replaces_the_core_one() {
        const ROW: CodeInfo = CodeInfo::of("COMMIT_INVALID", Condition::Invalid, "m", "f", &[]);
        let error = Unpaired {
            missing: "planDigest",
        }
        .error(Some(&ROW));
        assert_eq!(
            (error.code(), error.reason_name()),
            ("COMMIT_INVALID", None)
        );
    }

    #[test]
    fn the_preview_step_of_a_stale_commit_is_the_first_page_of_the_new_plan() {
        let request = map(
            json!({"team": "core", "limit": 2, "cursor": "c2", "commit": true, "planDigest": "sha256:old"}),
        );
        let stale = gate(
            &Mode::Commit("sha256:old".to_string()),
            "sha256:now",
            "members.purge",
            &request,
        )
        .expect_err("stale");
        assert_eq!(
            stale.next[0].arguments,
            map(json!({"team": "core", "limit": 2})),
            "no commit, planDigest or cursor; limit stays"
        );
    }

    #[test]
    fn the_gate_passes_a_preview_and_the_current_digest_and_refuses_a_stale_one_with_the_preview_step()
     {
        let request = map(
            json!({"team": "core", "before": "2020-01-01", "commit": true, "planDigest": "sha256:old"}),
        );
        assert_eq!(
            gate(&Mode::Preview, "sha256:now", "members.purge", &request),
            Ok(false)
        );
        assert_eq!(
            gate(
                &Mode::Commit("sha256:now".to_string()),
                "sha256:now",
                "members.purge",
                &request
            ),
            Ok(true)
        );
        let stale = gate(
            &Mode::Commit("sha256:old".to_string()),
            "sha256:now",
            "members.purge",
            &request,
        )
        .expect_err("stale");
        let error = &stale.error;
        assert_eq!(
            (
                error.code(),
                error.field_pointer(),
                error.refused(),
                error.retryable()
            ),
            ("PLAN_STALE", Some("/planDigest"), true, false)
        );
        assert_eq!(error.received_value(), None);
        assert_eq!(stale.next.len(), 1);
        assert_eq!(stale.next[0].operation, "members.purge");
        assert_eq!(
            stale.next[0].arguments,
            map(json!({"team": "core", "before": "2020-01-01"})),
            "the arguments without commit and planDigest"
        );
        let hinted = error
            .hint_value()
            .and_then(Hint::step)
            .expect("a hint step");
        assert_eq!(
            (hinted.operation.as_str(), &hinted.arguments),
            ("members.purge", &stale.next[0].arguments)
        );
        // A digest that differs in the prefix only is another digest.
        gate(
            &Mode::Commit("aa".to_string()),
            "sha256:aa",
            "members.purge",
            &request,
        )
        .unwrap_err();
    }

    const REFUSALS: &[CodeInfo] = &[CodeInfo::core("PLAN_STALE", "m", "f", &[])];
    const REASONS: [ReasonInfo; 1] = [ReasonInfo::from_code(&REFUSALS[0])];
    static INCOMPLETE: CodeInfo = CodeInfo::of(
        "PURGE_INCOMPLETE",
        Condition::Incomplete,
        "m",
        "f",
        &REASONS,
    );

    #[test]
    fn a_commit_that_stops_part_way_reports_the_incomplete_code_with_the_refused_code_as_its_reason()
     {
        let read = Step::new("purge_status", map(json!({"purge": "p-1"})))
            .reason("see what the stop left");
        let stopped = stopped_by_changed_plan(&INCOMPLETE, 2, 5, read.clone());
        let error = &stopped.error;
        assert_eq!(
            (
                error.code(),
                error.reason_name(),
                error.refused(),
                error.retryable()
            ),
            ("PURGE_INCOMPLETE", Some("PLAN_STALE"), false, false)
        );
        assert!(error.message().contains("2 of 5"), "{}", error.message());
        assert_eq!(
            stopped.next,
            vec![read],
            "meta.next leads with the step that reads what was done"
        );
        assert_eq!(error.field_pointer(), None);
    }

    #[test]
    #[should_panic(expected = "not a reason registered")]
    fn a_stop_with_a_reason_the_code_does_not_register_is_a_bug_of_the_tools_table() {
        let read = Step::new("purge_status", Map::new());
        let _ = stopped_part_way(&INCOMPLETE, "CURSOR_INVALID", "m", read);
    }

    #[cfg(feature = "validate")]
    #[test]
    fn the_answers_are_valid_documents() {
        use crate::schema::{Shape, problems};
        let request = map(json!({"team": "core"}));
        let digest = plan("x").digest().expect("digest");
        for step in [
            commit_step("members.purge", &request, &digest),
            preview_step("members.purge", &request),
        ] {
            let value = serde_json::to_value(&step).expect("JSON");
            assert_eq!(
                problems(Shape::Step, &value),
                Vec::<String>::new(),
                "{value}"
            );
        }
        let stale = gate(
            &Mode::Commit("a".to_string()),
            "b",
            "members.purge",
            &request,
        )
        .expect_err("stale");
        let value = serde_json::to_value(&stale.error).expect("JSON");
        assert_eq!(
            problems(Shape::Error, &value),
            Vec::<String>::new(),
            "{value}"
        );
        let value = serde_json::to_value(Unpaired { missing: "commit" }.error(None)).expect("JSON");
        assert_eq!(
            problems(Shape::Error, &value),
            Vec::<String>::new(),
            "{value}"
        );
    }

    #[cfg(feature = "validate")]
    #[test]
    fn a_preview_and_its_effects_write_the_members_of_their_schema() {
        let schema = preview_schema();
        let effect = Effect {
            action: "delete".to_string(),
            path: Some("members/2019-11.jsonl".to_string()),
            record: Some("member 41".to_string()),
            detail: Some(json!("412 records")),
            extensions: BTreeMap::from([("x-acme".to_string(), json!(1))]),
        };
        let empty = Effect {
            action: String::new(),
            path: None,
            record: None,
            detail: None,
            extensions: BTreeMap::new(),
        };
        let items = &schema["properties"]["effects"]["items"];
        holds_schema("Effect", items, items, &effect, &empty, &[]);
        holds_schema(
            "Preview",
            &schema,
            &schema,
            &Preview {
                plan_digest: "sha256:aa".to_string(),
                effects: vec![effect],
                committed: true,
            },
            &Preview {
                plan_digest: String::new(),
                effects: Vec::new(),
                committed: false,
            },
            &[],
        );
        let read: Effect = serde_json::from_value(serde_json::to_value(&empty).expect("JSON"))
            .expect("an effect reads");
        assert_eq!(read, empty);
    }
}
