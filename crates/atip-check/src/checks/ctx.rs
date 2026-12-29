//! What a run in progress does: which checks it runs, what each has found, the requests it sends and what its catalog says.

use std::collections::BTreeSet;
use std::rc::Rc;

use atip::Catalog;
use serde_json::{Map, Value, json};

use super::{CLI, Ctx, Res, Verdict, find, kind_of};
use crate::driver::{Answer, CliDriver, HttpDriver, McpDriver, Request};
use crate::progress;
use crate::report::{CheckResult, Detail};

/// The checks that judge the answers other checks ask for: a run that names one makes every request of the level.
const JUDGES_EVERY_ANSWER: [&str; 23] = [
    "L0.envelope",
    "L0.no-null",
    "L0.compact",
    "L0.contract",
    "L0.outcome",
    "L0.error-class",
    "L0.registry",
    "L0.refusal-effects",
    "L0.no-echo",
    "L0.step-secrets",
    "L0.text-refusal",
    "L0.json-mode",
    "L0.one-document",
    "L0.stderr",
    "L0.stderr-quiet",
    "L0.answers",
    "L1.answers",
    "L0.error-field",
    "L1.error-field",
    "L1.output-data",
    "L0.http-status",
    "L0.http-content-type",
    "L0.mcp-result",
];

/// The checks whose requests the check `id` rests on: where one of them fails, `id` has nothing to judge, so a run that
/// names `id` runs and reports them too.
fn rests_on(id: &str) -> &'static [&'static str] {
    match id {
        "L0.http-order" => &[
            "L0.http-method",
            "L0.http-media-type",
            "L0.http-query",
            "L0.http-body",
            "L0.http-authentication",
            "L0.http-too-large",
        ],
        "L2.destructive-stale" | "L2.destructive-half" | "L2.destructive-commit" => {
            &["L2.destructive-preview"]
        }
        "L2.guide-commands" => &["L2.skills"],
        "L2.http-accepted" => &["L2.work"],
        "L2.http-sse" => &["L2.stream"],
        _ => &[],
    }
}

impl<'a> Ctx<'a> {
    /// Whether the run runs the check `id` on its binding: one it was asked for, whatever its level; else one at the claimed
    /// level or below, and in interface mode only an interface check.
    pub fn runs(&self, id: &str) -> bool {
        if self.only.checks.is_empty() {
            return self.in_level(id);
        }
        let def = find(id);
        // a named check that judges every answer has those of its own level to judge, on a run of a lower one too
        let every = self
            .only
            .checks
            .iter()
            .filter(|named| JUDGES_EVERY_ANSWER.contains(&named.as_str()))
            .map(|named| find(named).level.max(self.level))
            .max();
        def.runs_in(self.on) && (self.names(id) || every.is_some_and(|level| def.level <= level))
    }

    /// Whether a run asked for everything runs the check `id`.
    pub fn in_level(&self, id: &str) -> bool {
        let def = find(id);
        def.runs_in(self.on) && def.level <= self.level && (self.deep || def.interface)
    }

    /// Whether the run was asked for the check `id`, or for one that rests on it.
    pub(crate) fn names(&self, id: &str) -> bool {
        self.only
            .checks
            .iter()
            .any(|named| named == id || rests_on(named).contains(&id))
    }

    /// Whether the run was asked for something that the documents of the tool's operations say, whatever the level.
    pub fn asks_the_catalog(&self) -> bool {
        !self.only.operations.is_empty() || self.only.checks.iter().any(|id| find(id).level > 0)
    }

    /// The operations the run was asked for alone; none when it probes them all.
    pub fn asked_operations(&self) -> &[String] {
        &self.only.operations
    }

    /// The contract minor the tool declares (ATIP-0004 2.4): the `meta.contractVersion` of its tree where that is a minor
    /// of `atip/2`, else `2.0`. A spec file holds no envelope: it is the minor its catalog takes.
    pub fn minor(&self) -> &'static str {
        let Some((_, answer)) = self.schema_answers.first() else {
            return self
                .catalog
                .as_ref()
                .map_or(atip::CONTRACT_VERSION, atip::Catalog::contract_version);
        };
        answer.meta()["contractVersion"]
            .as_str()
            .and_then(|declared| {
                atip::schema::MINORS
                    .into_iter()
                    .find(|minor| *minor == declared)
            })
            .unwrap_or(atip::CONTRACT_VERSION)
    }

    /// [`Ctx::runs`], and when it holds, the progress lines name `id` from here on.
    pub(crate) fn begins(&self, id: &'static str) -> bool {
        let runs = self.runs(id);
        if runs {
            progress::check(id);
        }
        runs
    }

    /// [`Ctx::begins`] for checks that share their requests: whether the run runs any of `ids`.
    pub(crate) fn begins_any(&self, ids: &[&'static str]) -> bool {
        ids.iter().copied().any(|id| self.begins(id))
    }

    fn verdict(&mut self, id: &'static str) -> &mut Verdict {
        self.verdicts.entry(find(id).id).or_default()
    }

    /// Records that `id` judged something (and found it right).
    pub fn judged(&mut self, id: &'static str) {
        self.verdict(id).judged = true;
    }

    /// Whether `id` judged anything: a check whose subject the run never met has passed nothing.
    pub fn was_judged(&self, id: &str) -> bool {
        self.verdicts.get(id).is_some_and(|verdict| verdict.judged)
    }

    /// A failure of `id`.
    pub fn fail(&mut self, id: &'static str, detail: Detail) {
        let verdict = self.verdict(id);
        verdict.failed = true;
        verdict.judged = true;
        verdict.findings.push(detail);
    }

    /// A failure of `id` seen in `answer`.
    pub fn fail_at(&mut self, id: &'static str, answer: &Answer, message: impl Into<String>) {
        let detail = answer.detail(kind_of(id), message);
        self.fail(id, detail);
    }

    /// Whether the tool has a value for `argument` when a request leaves it out: the fixture's environment holds its
    /// `cli.env`, which only a command line reads (ATIP-0034 3.2 step 4).
    pub fn fills(&self, argument: &Value) -> bool {
        let variable = &argument["cli"]["env"];
        self.binding == CLI
            && self
                .fixture
                .env
                .iter()
                .any(|(name, _)| *variable == name.as_str())
    }

    /// A missing fixture entry, or a listed request refused for want of state, for `id`.
    pub fn unprovided(&mut self, id: &'static str, detail: Detail) {
        let verdict = self.verdict(id);
        verdict.unprovided = true;
        verdict.findings.push(detail);
    }

    /// `id` is `unsupported` or `entailed` unless something fails or is missing.
    pub fn set(&mut self, id: &'static str, state: CheckResult) {
        self.verdict(id).state = Some(state);
    }

    /// A fact `id` found that changes no result.
    pub fn note(&mut self, id: &'static str, note: impl Into<String>) {
        let note = note.into();
        let verdict = self.verdict(id);
        if !verdict.notes.contains(&note) {
            verdict.notes.push(note);
        }
    }

    /// A run that `id` did not make: of a `notRun` operation, of a write the fixture lists no request of, or of a probe no
    /// request takes.
    pub fn skip(&mut self, id: &'static str, what: impl Into<String>) {
        let what = what.into();
        let verdict = self.verdict(id);
        if !verdict.skipped.contains(&what) {
            verdict.skipped.push(what);
        }
    }

    fn record(&mut self, answer: &Rc<Answer>) {
        if self.tool.is_empty()
            && let Some(tool) = answer.meta()["tool"].as_str()
        {
            self.tool = tool.to_string();
        }
        self.answers.push(Rc::clone(answer));
        if let Some(later) = &answer.later {
            self.answers.push(Rc::new(later.as_ref().clone()));
        }
    }

    /// Sends `request` through the driver.
    pub fn send(&mut self, request: &Request) -> Res<Rc<Answer>> {
        progress::queued(std::slice::from_ref(request));
        let answer = self.driver.send(request)?;
        self.record(&answer);
        Ok(answer)
    }

    /// Sends each of `requests` as [`Ctx::send`] does, as many at once as the run allows.
    pub fn send_many(&mut self, requests: &[Request]) -> Res<Vec<Rc<Answer>>> {
        progress::queued(requests);
        let answers = self.driver.send_many(requests)?;
        for answer in &answers {
            self.record(answer);
        }
        Ok(answers)
    }

    /// Sends `request` in the copy `earlier` ran in (kept).
    pub fn send_after(&mut self, earlier: &Answer, request: &Request) -> Res<Rc<Answer>> {
        progress::queued(std::slice::from_ref(request));
        let answer = self.driver.send_after(earlier, request)?;
        self.record(&answer);
        Ok(answer)
    }

    /// Sends `requests` at once in one copy: the one `after` ran in (kept), or else a fresh one.
    pub fn send_together(
        &mut self,
        after: Option<&Answer>,
        requests: &[Request],
    ) -> Res<Vec<Rc<Answer>>> {
        progress::queued(requests);
        let answers = self.driver.send_together(after, requests)?;
        for answer in &answers {
            self.record(answer);
        }
        Ok(answers)
    }

    /// Keeps the copy `answer` ran in for a request that continues it.
    pub fn keep(&mut self, answer: &Answer) {
        self.driver.keep(answer);
    }

    /// Whether the run's binding can carry `request` to its operation ([`crate::driver::Driver::carries`]).
    ///
    /// # Errors
    /// Why it cannot.
    pub fn carries(&self, request: &Request) -> Result<(), String> {
        self.driver.carries(request)
    }

    /// What breaks the binding's outcome rule in `answer` (ATIP-0011 Table T3, ATIP-0014 Table T3, ATIP-0013 Table T3).
    pub fn outcome_problems(&self, answer: &Answer) -> Vec<String> {
        self.driver.outcome_problems(answer)
    }

    /// The CLI driver, for the checks of the CLI binding.
    ///
    /// # Panics
    /// When the run's driver is not the CLI one: the CLI checks run only on the CLI binding.
    pub fn cli(&mut self) -> &mut CliDriver {
        self.driver
            .cli()
            .expect("the CLI checks run on the CLI binding")
    }

    /// The HTTP driver, for the checks of the HTTP binding.
    ///
    /// # Panics
    /// When the run's driver is not the HTTP one: the HTTP checks run only on the HTTP binding.
    pub fn http(&mut self) -> &mut HttpDriver {
        self.driver
            .http()
            .expect("the HTTP checks run on the HTTP binding")
    }

    /// The MCP driver, for the checks of the MCP binding.
    ///
    /// # Panics
    /// When the run's driver is not the MCP one: the MCP checks run only on the MCP binding.
    pub fn mcp(&mut self) -> &mut McpDriver {
        self.driver
            .mcp()
            .expect("the MCP checks run on the MCP binding")
    }

    /// Gives the driver the catalog discovery read.
    pub fn set_catalog(&mut self, catalog: &Catalog) {
        progress::catalog(|| {
            catalog
                .operation_ids()
                .into_iter()
                .map(str::to_string)
                .collect()
        });
        self.driver.set_catalog(catalog);
    }

    /// Records an answer a driver of one binding gave outside [`Ctx::send`].
    pub fn seen(&mut self, answer: &Rc<Answer>) {
        self.record(answer);
    }

    /// The operation document of `id`, from the catalog.
    pub fn op(&self, id: &str) -> Option<&Value> {
        self.catalog
            .as_ref()
            .and_then(|catalog| catalog.operation(id))
    }

    /// The full argument set of the operation `id`.
    pub fn arguments(&self, id: &str) -> Vec<Value> {
        match (self.catalog.as_ref(), self.op(id)) {
            (Some(catalog), Some(op)) => catalog.full_arguments(op),
            _ => Vec::new(),
        }
    }

    /// The operation ids the run probes, in tree order: those it was asked for, else every one of the catalog, and of
    /// those the ones of its part (`--shard`).
    pub fn operation_ids(&self) -> Vec<String> {
        let mut ids = self.asked_ids();
        if let Some(shard) = self.only.shard {
            shard.retain(&mut ids);
        }
        ids
    }

    /// [`Ctx::operation_ids`] of every part together: those the run was asked for, else every one of the catalog.
    pub fn asked_ids(&self) -> Vec<String> {
        let mut ids = self.catalog_ids();
        if !self.only.operations.is_empty() {
            ids.retain(|id| self.only.operations.contains(id));
        }
        ids
    }

    /// What `pick` reads as a run of no part (`--shard`) does: the sample that shows a rule of the parser, which every
    /// part picks as the whole run picks it, and whether another part has a subject this one lacks.
    pub fn of_whole<T>(&mut self, pick: impl FnOnce(&Self) -> T) -> T {
        let shard = self.only.shard.take();
        let picked = pick(self);
        self.only.shard = shard;
        picked
    }

    /// `id` met no subject: `unprovided`, naming `message`. A part of the operations without one does not say so where
    /// `elsewhere` finds one in the whole catalog: it is another part's to judge.
    pub fn no_subject(
        &mut self,
        id: &'static str,
        message: &str,
        elsewhere: impl FnOnce(&Self) -> bool,
    ) {
        if self.only.shard.is_some() && self.of_whole(elsewhere) {
            self.skip(id, "no operation of this part gives it a subject");
            return;
        }
        self.unprovided(id, Detail::new("missing-fixture-entry", message));
    }

    /// The operation ids of the catalog, in tree order.
    pub fn catalog_ids(&self) -> Vec<String> {
        self.catalog.as_ref().map_or_default(|catalog| {
            catalog
                .operation_ids()
                .into_iter()
                .map(str::to_string)
                .collect()
        })
    }

    /// The effect of the operation `id` (`read` when the catalog does not say).
    pub fn effect(&self, id: &str) -> String {
        self.op(id)
            .and_then(|op| op["effect"].as_str())
            .unwrap_or("read")
            .to_string()
    }

    /// The arguments of the first request the fixture lists of the operation `id`: its first `ok`, else its first `preview`,
    /// else the start of its accepted work. A write is sent only as the fixture lists it.
    pub fn listed(&self, id: &str) -> Option<Map<String, Value>> {
        let entries = self.fixture.entries(id);
        entries
            .ok
            .first()
            .or_else(|| entries.preview.first())
            .or_else(|| entries.asynchronous.as_ref().map(|a| &a.start))
            .map(|invocation| invocation.arguments.clone())
    }

    /// The first declared example of the operation `id` when it is a `read`: what a check may send without the fixture
    /// listing it. A write has none: the copied state does not hold all that its example may reach.
    pub fn read_example(&self, id: &str) -> Option<&Map<String, Value>> {
        if self.effect(id) != "read" {
            return None;
        }
        self.op(id)?["examples"].get(0)?.as_object()
    }

    /// The operations the generated requests may run, each with a complete input document to change: every `read`
    /// operation (with the arguments of its first fixture request, else its first example) and every other operation the
    /// fixture lists a request of. A `notRun` operation, which does not end, is left out.
    pub fn covered(&self) -> Vec<(String, Map<String, Value>)> {
        let mut out = Vec::new();
        for id in self.operation_ids() {
            if self.fixture.is_not_run(&id) {
                continue;
            }
            let base = self.listed(&id).or_else(|| self.read_example(&id).cloned());
            if let Some(base) = base {
                out.push((id, base));
            }
        }
        out
    }

    /// The `write` and `destructive` operations no fixture request covers: generated requests never run them.
    pub fn unlisted_writes(&self) -> Vec<String> {
        let covered: BTreeSet<String> = self.covered().into_iter().map(|(id, _)| id).collect();
        self.operation_ids()
            .into_iter()
            .filter(|id| self.effect(id) != "read" && !covered.contains(id))
            .collect()
    }

    /// The probe request: the fixture's, else (from L1) `schema` with no arguments.
    pub fn probe(&self) -> Option<Request> {
        match &self.fixture.probe {
            Some(probe) => Some(Request::step(&probe.step())),
            None => self
                .catalog
                .as_ref()
                .map(|_| Request::new("schema", Map::new())),
        }
    }

    /// The tool's name: `meta.tool` of its envelopes, else the executable's file name.
    pub fn tool_name(&self) -> &str {
        if self.tool.is_empty() {
            &self.executable
        } else {
            &self.tool
        }
    }

    /// Judges a request the fixture lists to succeed: `true` when it did. A refusal with a code of the stateless steps
    /// (ATIP-0024 1.1 steps 1 to 3) fails `id`; another refusal is the state or environment the fixture did not give, so `id` is
    /// `unprovided`, naming the code.
    pub fn listed_ok(&mut self, id: &'static str, answer: &Answer) -> bool {
        if answer.succeeded() {
            return true;
        }
        let code = answer.code().unwrap_or_default().to_string();
        if answer.refused() && !self.is_stateless_code(answer) {
            let detail = answer
                .detail(
                    "refused-precondition",
                    format!(
                        "{} was refused with {code}: the fixture's state or environment does not give it what it needs",
                        answer.describe()
                    ),
                )
                .with_code(code);
            self.unprovided(id, detail);
        } else {
            self.fail_at(
                id,
                answer,
                format!(
                    "{} is listed to succeed and answered {}",
                    answer.describe(),
                    answer.outcome_words()
                ),
            );
        }
        false
    }

    /// Whether `answer`'s refusal comes from a stateless step: an input code, or a code the operation declares on a
    /// constraint or a validator.
    pub fn is_stateless_code(&self, answer: &Answer) -> bool {
        let Some(code) = answer.code() else {
            return false;
        };
        if code.starts_with("INPUT_") || code.starts_with("OPERATION_") {
            return true;
        }
        let Some(op) = answer.operation.as_deref().and_then(|id| self.op(id)) else {
            return false;
        };
        ["constraints", "validators"].iter().any(|member| {
            op[member]
                .as_array()
                .is_some_and(|items| items.iter().any(|item| item["code"] == code))
        })
    }
}

/// A value of the argument `argument` that its type and domain accept and that is not its default (ATIP-0023 1.1: a
/// default is not given), from the documents `seen` give it, else made up: what a generated request gives an argument
/// it has to add.
pub fn valid_value(argument: &Value, seen: &[&Map<String, Value>]) -> Option<Value> {
    let name = atip::catalog::name_of(argument);
    let wrap = |value: Value| {
        if atip::catalog::is_repeatable(argument) && value != json!(true) {
            json!([value])
        } else {
            value
        }
    };
    let differs = |value: &Value| !atip::catalog::is_default(argument, value);
    if let Some(value) = seen
        .iter()
        .filter_map(|document| document.get(name))
        .find(|value| differs(value))
    {
        return Some(value.clone());
    }
    let domain = &argument["domain"];
    let value = match atip::catalog::value_type_of(argument) {
        "boolean" => json!(true),
        "enum" => argument["possibleValues"]
            .as_array()?
            .iter()
            .find(|value| differs(&wrap((*value).clone())))?
            .clone(),
        "integer" | "number" => {
            let low = domain["minimum"]
                .as_i64()
                .or_else(|| domain["exclusiveMinimum"].as_i64().map(|low| low + 1))
                .unwrap_or(1);
            let high = domain["maximum"]
                .as_i64()
                .or_else(|| domain["exclusiveMaximum"].as_i64().map(|high| high - 1))
                .unwrap_or(i64::MAX);
            [low, low + 1]
                .into_iter()
                .find(|value| *value <= high && differs(&wrap(json!(value))))
                .map(Value::from)?
        }
        "string" | "path" => {
            if domain["pattern"].is_string() {
                return None;
            }
            ["x", "y"]
                .into_iter()
                .find(|value| differs(&wrap(json!(value))))
                .map(Value::from)?
        }
        _ => return None,
    };
    Some(wrap(value))
}
