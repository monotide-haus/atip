//! The progress lines of a run, for a person who waits for it (ATIP-0010 2.2 leaves stderr to such diagnostics): which
//! check waits on the tool, for what and how long, and now and then how many operations are done. A line holds the id of a
//! check and of an operation, a binding and durations, never an argument or a variable, so no credential of a fixture.

use std::collections::BTreeMap;
use std::io::Write;
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use serde_json::{Map, Value};

use crate::driver::Request;
use crate::exec::Call;

/// When the lines come.
#[derive(Debug, Clone, Copy)]
pub struct Pace {
    /// A request the tool has not answered for this long gets a line, and another each time the wait has doubled.
    pub wait: Duration,
    /// How often a line says how many operations are done.
    pub count: Duration,
}

impl Default for Pace {
    fn default() -> Self {
        Self {
            wait: Duration::from_secs(10),
            count: Duration::from_secs(60),
        }
    }
}

/// The run whose progress is written: a process has one at a time, as `atip` runs one.
static ACTIVE: Mutex<Option<Arc<Shared>>> = Mutex::new(None);

#[derive(Debug)]
struct Shared {
    began: Instant,
    pace: Pace,
    state: Mutex<State>,
    stopped: Condvar,
}

#[derive(Debug, Default)]
struct State {
    stop: bool,
    /// The check that runs, or `setup` or `discovery` before the first.
    check: &'static str,
    /// The requests still unanswered of each operation the check has asked about.
    unanswered: BTreeMap<String, usize>,
    /// Whether the check sent requests together: what is to be done is then the operations it asked about.
    batched: bool,
    /// The operation ids of the tool's catalog.
    catalog: Vec<String>,
    waits: BTreeMap<u64, Waiting>,
    next: u64,
}

#[derive(Debug)]
struct Waiting {
    what: String,
    operation: Option<String>,
    binding: Option<atip::Binding>,
    since: Instant,
    /// How long the wait has to have lasted for its next line.
    due: Duration,
}

/// Writes the progress of the run until it is dropped.
#[derive(Debug)]
pub struct Reporter {
    shared: Arc<Shared>,
    watcher: Option<JoinHandle<()>>,
}

/// Starts writing the progress of the run to `out`, at `pace`.
pub fn start(pace: Pace, out: impl Write + Send + 'static) -> Reporter {
    let shared = Arc::new(Shared {
        began: Instant::now(),
        pace,
        state: Mutex::new(State {
            check: "setup",
            ..State::default()
        }),
        stopped: Condvar::new(),
    });
    *lock(&ACTIVE) = Some(Arc::clone(&shared));
    let watched = Arc::clone(&shared);
    let watcher = thread::spawn(move || watch(&watched, out));
    Reporter {
        shared,
        watcher: Some(watcher),
    }
}

impl Drop for Reporter {
    fn drop(&mut self) {
        *lock(&ACTIVE) = None;
        lock(&self.shared.state).stop = true;
        self.shared.stopped.notify_all();
        if let Some(watcher) = self.watcher.take() {
            let _joined = watcher.join();
        }
    }
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

fn active() -> Option<Arc<Shared>> {
    lock(&ACTIVE).clone()
}

/// Writes the lines as they fall due, until the run is over.
fn watch(shared: &Shared, mut out: impl Write) {
    let pace = shared.pace;
    let tick = (pace.wait.min(pace.count) / 10).max(Duration::from_millis(1));
    let mut count_due = pace.count;
    loop {
        let lines = {
            let state = lock(&shared.state);
            let mut state = shared
                .stopped
                .wait_timeout_while(state, tick, |state| !state.stop)
                .unwrap_or_else(PoisonError::into_inner)
                .0;
            if state.stop {
                break;
            }
            let elapsed = shared.began.elapsed();
            let mut lines = state.waiting(elapsed);
            if elapsed >= count_due {
                count_due = elapsed + pace.count;
                lines.push(state.count(elapsed));
            }
            lines
        };
        // Outside the lock: a reader of stderr that stalls must not stall the requests.
        for line in lines {
            let _written = writeln!(out, "{line}");
        }
    }
}

impl State {
    /// The line of each wait that is due one.
    fn waiting(&mut self, elapsed: Duration) -> Vec<String> {
        let check = self.check;
        let mut lines = Vec::new();
        for wait in self.waits.values_mut() {
            let waited = wait.since.elapsed();
            if waited < wait.due {
                continue;
            }
            wait.due = waited * 2;
            let over = wait
                .binding
                .map_or_default(|binding| format!(" over {}", binding.as_str()));
            lines.push(format!(
                "atip: {}s {check}: waiting {}s for {}{over}",
                elapsed.as_secs(),
                waited.as_secs(),
                wait.what
            ));
        }
        lines
    }

    fn count(&self, elapsed: Duration) -> String {
        let of = if self.batched {
            self.unanswered.len()
        } else {
            self.catalog.len().max(self.unanswered.len())
        };
        let done = self.unanswered.values().filter(|left| **left == 0).count();
        let (elapsed, check) = (elapsed.as_secs(), self.check);
        if of == 0 {
            format!("atip: {elapsed}s {check}: running")
        } else {
            format!("atip: {elapsed}s {check}: {done} of {of} operations done")
        }
    }
}

/// The check `id` runs from here on.
pub(crate) fn check(id: &'static str) {
    if let Some(shared) = active() {
        let mut state = lock(&shared.state);
        state.check = id;
        state.unanswered.clear();
        state.batched = false;
    }
}

/// The tool's catalog has the operations `ids` gives.
pub(crate) fn catalog(ids: impl FnOnce() -> Vec<String>) {
    if let Some(shared) = active() {
        let ids = ids();
        lock(&shared.state).catalog = ids;
    }
}

/// The check is about to send `requests`.
pub(crate) fn queued(requests: &[Request]) {
    if let Some(shared) = active() {
        let mut state = lock(&shared.state);
        state.batched |= requests.len() > 1;
        for request in requests {
            if let Some(operation) = about(&request.operation, &request.arguments) {
                *state.unanswered.entry(operation.to_string()).or_default() += 1;
            }
        }
    }
}

/// The operation a request is about: the one it runs, or the one whose document it asks `schema` for.
fn about<'a>(operation: &'a str, arguments: &'a Map<String, Value>) -> Option<&'a str> {
    match operation {
        "" => None,
        "schema" => arguments.get("operation").and_then(Value::as_str),
        operation => Some(operation),
    }
}

/// A wait on the tool, over when dropped.
#[derive(Debug)]
pub(crate) struct Wait {
    shared: Arc<Shared>,
    number: u64,
}

impl Drop for Wait {
    fn drop(&mut self) {
        let mut state = lock(&self.shared.state);
        let Some(operation) = state.waits.remove(&self.number).and_then(|w| w.operation) else {
            return;
        };
        if let Some(left) = state.unanswered.get_mut(&operation) {
            *left = left.saturating_sub(1);
        }
    }
}

fn begin(
    shared: Arc<Shared>,
    what: String,
    operation: Option<String>,
    binding: Option<atip::Binding>,
) -> Wait {
    let number = {
        let mut state = lock(&shared.state);
        state.next += 1;
        let number = state.next;
        state.waits.insert(
            number,
            Waiting {
                what,
                operation,
                binding,
                since: Instant::now(),
                due: shared.pace.wait,
            },
        );
        number
    };
    Wait { shared, number }
}

/// The tool is asked for `operation` with `arguments` over `binding`.
pub(crate) fn request(
    binding: atip::Binding,
    operation: &str,
    arguments: &Map<String, Value>,
) -> Option<Wait> {
    let shared = active()?;
    let about = about(operation, arguments);
    let what = match (operation, about) {
        ("", _) => "a request".to_string(),
        ("schema", Some(about)) => format!("schema of {about}"),
        (operation, _) => operation.to_string(),
    };
    let operation = about.map(str::to_string);
    Some(begin(shared, what, operation, Some(binding)))
}

/// A server of the tool is started over `binding`.
pub(crate) fn server(binding: atip::Binding) -> Option<Wait> {
    let what = "the server to start".to_string();
    Some(begin(active()?, what, None, Some(binding)))
}

/// The command `call` runs: the tool, or a `prepare` program of the fixture.
pub(crate) fn command(call: &Call) -> Option<Wait> {
    let shared = active()?;
    if call.program.is_some() {
        let what = "a prepare command".to_string();
        return Some(begin(shared, what, None, None));
    }
    let operation = operation_of(&call.argv, &lock(&shared.state).catalog);
    let about = match operation.as_deref() {
        Some("schema") => asked_about(&call.argv),
        _ => operation.clone(),
    };
    // Only ids are written: the words and the values of the command line are not.
    let what = match (operation, &about) {
        (Some(operation), Some(about)) if operation == "schema" => format!("schema of {about}"),
        (Some(operation), _) => operation,
        (None, _) => "a command".to_string(),
    };
    Some(begin(shared, what, about, Some(atip::Binding::Cli)))
}

/// The longest run of the first words of `argv` that names `schema` or an operation of `catalog`.
fn operation_of(argv: &[String], catalog: &[String]) -> Option<String> {
    let words: Vec<&str> = argv
        .iter()
        .map(String::as_str)
        .take_while(|word| !word.starts_with('-'))
        .collect();
    (1..=words.len()).rev().find_map(|length| {
        let id = words[..length].join(".");
        (id == "schema" || catalog.contains(&id)).then_some(id)
    })
}

/// The operation whose document the `schema` command `argv` asks for.
fn asked_about(argv: &[String]) -> Option<String> {
    argv.iter().find_map(|word| {
        if let Some(operation) = word.strip_prefix("--operation=") {
            return Some(operation.to_string());
        }
        let document: Value = serde_json::from_str(word.strip_prefix("--input=")?).ok()?;
        document["operation"].as_str().map(str::to_string)
    })
}
