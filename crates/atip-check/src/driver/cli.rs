//! The CLI driver (ATIP-0034 4, ATIP-0011 1.1): a request becomes argv by ATIP-0034 Table T9, the tool runs as a process in a copy of the
//! fixture state ([`crate::exec::Runner`]), and the answer is what stdout holds, with the exit status, stderr and the
//! paths the run changed as the transport's facts.
//!
//! The checks of the CLI binding alone also send argv the rendering never makes (a flag form, an unknown option, `--help`,
//! a run on a terminal): [`CliDriver::run`] and its siblings take a [`Call`] and read the request it stands for from the
//! catalog with `atip::check::parse_argv` once the catalog is known.

use std::path::Path;
use std::rc::Rc;
use std::time::Duration;

use serde_json::{Map, Value};

use atip::{Catalog, Outcome as Signal};

use super::{Answer, Driver, Request, State, Transport};
use crate::exec::{Call, Exit, Outcome, RunError, Runner, Setting};
use crate::fixture::Fixture;

/// The words after the tool name a request renders to (ATIP-0034 Table T9). A request that names no operation renders no words.
pub fn render(operation: &str, arguments: &Map<String, Value>) -> Vec<String> {
    if operation.is_empty() {
        let mut argv: Vec<String> = Vec::new();
        if !arguments.is_empty() {
            argv.push(format!("--input={}", Value::Object(arguments.clone())));
        }
        argv.push("--json".to_string());
        return argv;
    }
    atip::Step::new(operation, arguments.clone()).to_argv()
}

/// The JSON documents `stdout` holds, in order, up to the first text that is not one.
pub fn documents(stdout: &[u8]) -> Vec<Value> {
    serde_json::Deserializer::from_slice(stdout)
        .into_iter::<Value>()
        .map_while(Result::ok)
        .collect()
}

/// The CLI driver over one binary and one fixture.
#[derive(Debug)]
pub struct CliDriver {
    runner: Runner,
    /// The catalog the tool's `schema` answers make, once discovery has read it: how a raw argv reads as a request.
    catalog: Option<Catalog>,
}

impl CliDriver {
    /// The driver of `bin`: runs the fixture's `prepare` programs and its `setup` requests (rendered by T9) into the
    /// template, with up to `jobs` requests at once.
    ///
    /// # Errors
    /// When a `prepare` program or a `setup` request fails, or the scratch space cannot be made.
    pub fn new(bin: &Path, fixture: &Fixture, jobs: usize) -> Result<Self, RunError> {
        let setting = Setting {
            env: fixture.env.clone(),
            timeout: fixture.timeout,
            prepare: fixture.prepare.clone(),
            setup: fixture
                .setup
                .iter()
                .map(|invocation| invocation.step().to_argv())
                .collect(),
            probe: fixture
                .probe
                .as_ref()
                .map(|invocation| invocation.step().to_argv()),
        };
        Ok(Self {
            runner: Runner::new(bin, &setting)?.with_jobs(jobs),
            catalog: None,
        })
    }

    /// A lightweight CLI driver for `--static`: skips `prepare`, `setup`, and `probe` so discovery
    /// runs in an empty scratch directory without building fixture state.
    ///
    /// # Errors
    /// When the scratch space cannot be made.
    pub fn new_static(bin: &Path, fixture: &Fixture, jobs: usize) -> Result<Self, RunError> {
        let setting = Setting {
            env: fixture.env.clone(),
            timeout: fixture.timeout,
            prepare: Vec::new(),
            setup: Vec::new(),
            probe: None,
        };
        Ok(Self {
            runner: Runner::new(bin, &setting)?.with_jobs(jobs),
            catalog: None,
        })
    }

    /// The scratch space of the run, which holds every directory and `HOME` a call runs in.
    pub fn scratch(&self) -> &Path {
        self.runner.scratch()
    }

    /// Whether the directory the tool runs in is a repository in the fixture state.
    pub fn in_repository(&self) -> bool {
        self.runner.in_repository()
    }

    /// The fixture's time limit of one request.
    pub fn timeout(&self) -> Duration {
        self.runner.timeout()
    }

    fn call_of(request: &Request) -> Call {
        let mut call = Call::new(render(&request.operation, &request.arguments));
        call.env.clone_from(&request.env);
        call.measure = request.measure;
        if request.served {
            call = call.until_first_document();
        }
        match request.state {
            State::Empty => call.in_empty_state(),
            State::WithoutSetup => call.without_setup(),
            State::Fresh | State::Shared => call,
        }
    }

    fn answer(request: Option<&Request>, outcome: Outcome, catalog: Option<&Catalog>) -> Answer {
        let documents = documents(&outcome.stdout);
        let (operation, arguments, batch) = match request {
            Some(request) => (
                (!request.operation.is_empty()).then(|| request.operation.clone()),
                request.arguments.clone(),
                None,
            ),
            None => match catalog {
                Some(catalog) => {
                    let parsed = atip::check::parse_argv(catalog, &outcome.call.argv);
                    (parsed.operation, parsed.arguments, parsed.batch)
                }
                None => (None, Map::new(), None),
            },
        };
        Answer {
            operation,
            arguments,
            batch,
            documents,
            changes: outcome.changes.clone(),
            remote_after: outcome
                .probe_after
                .as_deref()
                .and_then(|bytes| serde_json::from_slice::<Value>(bytes).ok())
                .and_then(|probe| probe.get("data").cloned()),
            evidence: String::new(),
            later: None,
            sequence: outcome.sequence,
            context: None,
            transport: Transport::Cli(Box::new(outcome)),
        }
    }

    fn of_call(&self, outcome: Outcome) -> Rc<Answer> {
        Rc::new(Self::answer(None, outcome, self.catalog.as_ref()))
    }

    /// Runs the raw `call` in a fresh copy (or the copy its state asks for).
    ///
    /// # Errors
    /// As [`Driver::send`].
    pub fn run(&mut self, call: &Call) -> Result<Rc<Answer>, RunError> {
        let outcome = self.runner.run(call)?;
        Ok(self.of_call(outcome))
    }

    /// Runs the raw `call` in the copy every shared request uses.
    ///
    /// # Errors
    /// As [`Driver::send`].
    pub fn run_shared(&mut self, call: &Call) -> Result<Rc<Answer>, RunError> {
        let outcome = self.runner.run_shared(call)?;
        Ok(self.of_call(outcome))
    }

    /// Runs each raw call in a fresh copy of its own, as many at once as the run allows.
    ///
    /// # Errors
    /// As [`Driver::send`].
    pub fn run_many(&mut self, calls: &[Call]) -> Result<Vec<Rc<Answer>>, RunError> {
        let outcomes = self.runner.run_many(calls, |_| false)?;
        Ok(outcomes
            .into_iter()
            .map(|outcome| self.of_call(outcome))
            .collect())
    }

    /// Runs the raw `call` in the copy `earlier` ran in.
    ///
    /// # Errors
    /// As [`Driver::send`].
    pub fn run_after(&mut self, earlier: &Answer, call: &Call) -> Result<Rc<Answer>, RunError> {
        let outcome = self.runner.run_after(earlier.sequence, call)?;
        Ok(self.of_call(outcome))
    }

    /// Runs the raw `call` with stdin and stdout on a canonical-mode terminal (`L0.no-prompt`); a process still running
    /// at `deadline` gets the end-of-file character.
    ///
    /// # Errors
    /// As [`Driver::send`].
    pub fn run_on_terminal(
        &mut self,
        call: &Call,
        deadline: Duration,
    ) -> Result<Rc<Answer>, RunError> {
        let outcome = self.runner.run_on_terminal(call, deadline)?;
        Ok(self.of_call(outcome))
    }

    /// Sends `request` as a raw call changed by `change`: the rendering of T9 with more words or another stdin.
    ///
    /// # Errors
    /// As [`Driver::send`].
    pub fn send_changed(
        &mut self,
        request: &Request,
        change: impl FnOnce(Call) -> Call,
    ) -> Result<Rc<Answer>, RunError> {
        let call = change(Self::call_of(request));
        let outcome = self.runner.run(&call)?;
        Ok(Rc::new(Self::answer(
            Some(request),
            outcome,
            self.catalog.as_ref(),
        )))
    }
}

impl Driver for CliDriver {
    fn binding(&self) -> atip::Binding {
        atip::Binding::Cli
    }

    fn send(&mut self, request: &Request) -> Result<Rc<Answer>, RunError> {
        let call = Self::call_of(request);
        let outcome = if request.state == State::Shared {
            self.runner.run_shared(&call)?
        } else {
            self.runner.run(&call)?
        };
        Ok(Rc::new(Self::answer(
            Some(request),
            outcome,
            self.catalog.as_ref(),
        )))
    }

    fn send_many(&mut self, requests: &[Request]) -> Result<Vec<Rc<Answer>>, RunError> {
        let calls: Vec<Call> = requests.iter().map(Self::call_of).collect();
        let outcomes = self.runner.run_many(&calls, |_| false)?;
        Ok(requests
            .iter()
            .zip(outcomes)
            .map(|(request, outcome)| {
                Rc::new(Self::answer(Some(request), outcome, self.catalog.as_ref()))
            })
            .collect())
    }

    fn send_after(&mut self, earlier: &Answer, request: &Request) -> Result<Rc<Answer>, RunError> {
        let outcome = self
            .runner
            .run_after(earlier.sequence, &Self::call_of(request))?;
        Ok(Rc::new(Self::answer(
            Some(request),
            outcome,
            self.catalog.as_ref(),
        )))
    }

    fn send_together(
        &mut self,
        after: Option<&Answer>,
        requests: &[Request],
    ) -> Result<Vec<Rc<Answer>>, RunError> {
        let calls: Vec<Call> = requests.iter().map(Self::call_of).collect();
        let after = after.map(|answer| answer.sequence);
        let (_, outcomes) = self.runner.run_concurrently(after, &calls)?;
        Ok(requests
            .iter()
            .zip(outcomes)
            .map(|(request, outcome)| {
                Rc::new(Self::answer(Some(request), outcome, self.catalog.as_ref()))
            })
            .collect())
    }

    fn keep(&mut self, answer: &Answer) {
        self.runner.keep(answer.sequence);
    }

    fn state_of(&self, answer: &Answer) -> Result<String, RunError> {
        self.runner.fingerprint(answer.sequence)
    }

    /// ATIP-0011 Table T3 on the CLI (ATIP-0011 1.1): exit 0 exactly when `ok`, 1 for a failure that ran, 2 for a refusal; a run
    /// that ended early ([`Answer::ended_early`]: a signal, the time limit, the checker's own end) answers no envelope and
    /// has no exit to judge. In text mode only the three exits are allowed.
    fn outcome_problems(&self, answer: &Answer) -> Vec<String> {
        if answer.ended_early() {
            return Vec::new();
        }
        let Exit::Code(code) = answer.cli().exit else {
            return Vec::new();
        };
        if !(0..=2).contains(&code) {
            return vec![format!(
                "exit {code}: a tool exits 0, 1 or 2 (ATIP-0011 1.1)"
            )];
        }
        let Some(envelope) = answer.envelope() else {
            return Vec::new();
        };
        let Some(ok) = envelope["ok"].as_bool() else {
            return Vec::new();
        };
        let expected = Signal::of(ok, envelope["error"]["refused"] == true).exit();
        if i32::from(expected) == code {
            Vec::new()
        } else {
            vec![format!(
                "exit {code} with {}: ATIP-0011 Table T3 makes it exit {expected}",
                answer.outcome_words()
            )]
        }
    }

    /// Reads raw argv as requests of `catalog` from now on.
    fn set_catalog(&mut self, catalog: &Catalog) {
        self.catalog = Some(catalog.clone());
    }

    fn cli(&mut self) -> Option<&mut CliDriver> {
        Some(self)
    }
}

#[cfg(test)]
mod tests {
    use serde_json::{Map, Value, json};

    use super::{CliDriver, documents, render};
    use crate::driver::Driver;
    use crate::exec::{Call, Exit, Runner, Setting};

    #[test]
    fn a_request_renders_by_table_t9_and_a_bare_one_renders_no_words() {
        let arguments: Map<String, Value> = json!({"limit": 1, "kind": "a"})
            .as_object()
            .cloned()
            .expect("an object");
        assert_eq!(
            render("items.list", &arguments),
            [
                "items",
                "list",
                "--limit=1",
                r#"--input={"kind":"a"}"#,
                "--json"
            ]
        );
        assert_eq!(render("", &Map::new()), ["--json"]);
    }

    #[test]
    fn stdout_reads_as_its_json_documents_up_to_the_first_text() {
        assert_eq!(documents(b"{\"a\":1}\n{\"b\":2}\n").len(), 2);
        assert_eq!(documents(b"{\"a\":1}\nnot json\n{\"b\":2}").len(), 1);
        assert!(documents(b"usage: tool").is_empty());
    }

    /// `L0.no-prompt`'s terminal run of a tool that prompts and, once the checker's end of file comes at the deadline,
    /// exits with `exit` without printing more: its exit is the only event after the end of file, so the run keeps the
    /// tool's own exit status every time (the order that lost the race).
    fn exits_after_end_of_file(exit: u8) -> super::Answer {
        let setting = Setting {
            timeout: std::time::Duration::from_secs(10),
            ..Setting::default()
        };
        let runner = Runner::new("/bin/sh".as_ref(), &setting).expect("runner");
        let mut driver = CliDriver {
            runner,
            catalog: None,
        };
        let script = format!("printf 'id? '; read line; exit {exit}");
        let prompting = Call::new(["-c", script.as_str()]).on_terminal();
        let outcome = driver
            .runner
            .run_on_terminal(&prompting, std::time::Duration::from_millis(200))
            .expect("run");
        assert_eq!(
            outcome.exit,
            Exit::Code(i32::from(exit)),
            "the tool exited on its own"
        );
        assert!(
            outcome.at_deadline.is_some(),
            "the checker ended the wait for input"
        );
        let answer = CliDriver::answer(None, outcome, None);
        assert_eq!(
            driver.outcome_problems(&answer),
            Vec::<String>::new(),
            "what the tool did after the checker's end of file is not judged as an exit"
        );
        answer
    }

    #[test]
    fn a_terminal_run_the_checker_ended_with_end_of_file_ended_early_however_the_tool_then_exits() {
        assert!(exits_after_end_of_file(2).ended_early());
    }

    #[test]
    fn an_exit_after_the_checkers_end_of_file_is_not_judged_by_table_t3() {
        assert!(exits_after_end_of_file(3).ended_early());
    }
}
