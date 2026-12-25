//! The servers of the HTTP and MCP drivers (approaches/checker.md 3.4): which request goes to which, and how many were
//! started.
//!
//! A request that cannot change what the next one sees, one of a `read` operation or one every binding must refuse
//! before an effect, is lent a server that answers others too, one at a time, so that a run has at most one such server
//! per job. The copy it runs in is measured before and after each: a server whose copy a request changed gets no other,
//! so that every request lent a server finds the copy as the server's start left it. What a server holds in memory is not
//! seen there, so an answer that could be its doing ([`Lent::Doubted`]) of a server that answered before is asked again
//! of a new one, and where the two differ, that is said ([`Pool::compare`]). Any other request has a server and a copy
//! of its own, and so does a request a later one continues, from the moment it is kept.

use std::collections::BTreeMap;
use std::path::Path;
use std::rc::Rc;
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::thread;
use std::time::{Duration, Instant};

use serde_json::Value;

use super::{Answer, Request, State, Transport};
use crate::exec::{RunError, Runner};
use crate::report::Servers;

/// What a request did to the server it was lent.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Left {
    /// The server answered whole, without saying it failed or has been asked too much.
    pub(crate) answered: bool,
    /// The copy is as it was. Said of a request that is measured or lent its server; `true` of any other.
    pub(crate) unchanged: bool,
}

/// What becomes of a lent server, and of the answer it gave.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Lent {
    /// It may answer another request.
    Free,
    /// It gets no other request.
    Spent,
    /// It gets no other request, and its answer is taken only when it had answered none before.
    Doubted,
}

impl Lent {
    /// What `answer`, which left the server as `left` says, means for them. A request that is not `harmless` by contract
    /// and was not refused may have changed what no copy shows; a change the answer reports is one a check judges; a
    /// limit on how much a server takes is one a new server does not have yet.
    pub(crate) fn after(answer: &Answer, left: Left, harmless: bool) -> Lent {
        let limited = answer.limited();
        if !left.answered
            || limited
            || !answer.changes.is_empty()
            || !(harmless || answer.refused())
        {
            Lent::Doubted
        } else if left.unchanged {
            Lent::Free
        } else {
            Lent::Spent
        }
    }
}

/// The fixture's secrets, which no finding shows.
#[derive(Debug, Default)]
pub(crate) struct Secrets(Vec<String>);

impl Secrets {
    /// The `credentials`, the token after a credential's scheme (`Bearer`) as well, and every value the fixture gives
    /// in `env` that is 8 characters or longer, whole, with the password of one that is a URL. A shorter value is a
    /// switch or a number, which taken out would take half of a finding with it.
    pub(crate) fn of<'a>(
        credentials: impl IntoIterator<Item = &'a String>,
        env: impl IntoIterator<Item = &'a String>,
    ) -> Secrets {
        let mut secrets: Vec<String> = Vec::new();
        for credential in credentials {
            secrets.push(credential.clone());
            if let Some((_, token)) = credential.split_once(' ') {
                secrets.push(token.trim().to_string());
            }
        }
        for value in env {
            if value.chars().count() >= 8 {
                secrets.push(value.clone());
            }
            if let Some(password) = password(value) {
                secrets.push(password.to_string());
            }
        }
        secrets.retain(|secret| !secret.is_empty());
        // The longest first: a secret that holds another goes whole.
        secrets.sort_by_key(|secret| std::cmp::Reverse(secret.len()));
        Secrets(secrets)
    }

    /// `text` with every secret taken out.
    pub(crate) fn clean(&self, text: &str) -> String {
        self.0.iter().fold(text.to_string(), |text, secret| {
            if text.contains(secret.as_str()) {
                text.replace(secret.as_str(), "[redacted]")
            } else {
                text
            }
        })
    }
}

/// The password of `value`, where it is a URL that holds one.
fn password(value: &str) -> Option<&str> {
    let (_, rest) = value.split_once("://")?;
    let authority = rest.split(['/', '?', '#']).next()?;
    let (user, _) = authority.rsplit_once('@')?;
    Some(user.split_once(':')?.1)
}

/// The last lines of what a process printed, for an error or a finding, the `secrets` taken out before the lines are
/// parted, so that one that spans lines goes too.
pub(crate) fn tail(bytes: &Mutex<Vec<u8>>, secrets: &Secrets) -> String {
    let bytes = bytes.lock().unwrap_or_else(PoisonError::into_inner);
    let text = secrets.clean(&String::from_utf8_lossy(&bytes));
    let lines: Vec<&str> = text.lines().rev().take(5).collect();
    lines.into_iter().rev().collect::<Vec<_>>().join(" | ")
}

/// Gives an answer of a server that is no envelope what tells why, for a finding about it: the start of what the server
/// sent and the last lines of its stderr, the `secrets` taken out before either is cut and control characters escaped.
/// A server that did not answer as one should (`left`) is given a moment first, for the lines that say why.
pub(crate) fn note_evidence(
    answer: &mut Answer,
    left: Left,
    errors: &Mutex<Vec<u8>>,
    secrets: &Secrets,
) {
    // The OpenAPI document is JSON and no envelope by design.
    let openapi = |document: &Value| document.get("openapi").is_some();
    if answer.envelope().is_some() || answer.documents.first().is_some_and(openapi) {
        return;
    }
    let sent = match &answer.transport {
        Transport::Cli(_) => return,
        Transport::Http(exchange) => {
            // `HEAD`, `OPTIONS`, `204` and `304` have no body to be an envelope.
            let bodiless = matches!(exchange.request.method.as_str(), "HEAD" | "OPTIONS")
                || matches!(exchange.status(), Some(204 | 304));
            if bodiless && exchange.status().is_some_and(|status| status < 400) {
                return;
            }
            String::from_utf8_lossy(answer.raw()).into_owned()
        }
        Transport::Mcp(exchange) => match &exchange.response {
            Some(response) => response.to_string(),
            None => exchange.stray.join("\n"),
        },
    };
    if !left.answered {
        thread::sleep(Duration::from_millis(100));
    }
    let sent = secrets.clean(&sent);
    if !sent.is_empty() {
        let start = escaped(sent.chars().take(500));
        answer.evidence = format!("; the answer starts \"{start}\"");
    }
    let errors = tail(errors, secrets);
    if !errors.is_empty() {
        let skipped = errors.chars().count().saturating_sub(1000);
        let last = escaped(errors.chars().skip(skipped));
        answer
            .evidence
            .push_str(&format!("; the server's stderr ends \"{last}\""));
    }
}

/// `text` with its control characters escaped.
fn escaped(text: impl Iterator<Item = char>) -> String {
    let mut out = String::new();
    for c in text {
        if c.is_control() {
            out.extend(c.escape_default());
        } else {
            out.push(c);
        }
    }
    out
}

/// What a driver gives the pool: how its servers start and how they are asked.
pub(crate) trait Host: Sync {
    type Server: Send + Sync;

    fn runner(&self) -> &Runner;

    /// Starts a server in the sequence at `root` with `env` besides the fixture's (which the `empty` state leaves out),
    /// and returns it once it is ready.
    fn start(
        &self,
        root: &Path,
        env: &[(String, String)],
        empty: bool,
    ) -> Result<Self::Server, RunError>;

    /// Whether the server's process is still running.
    fn running(server: &mut Self::Server) -> bool;

    /// The effect the catalog gives `operation`, once discovery has read it.
    fn effect(&self, operation: &str) -> Option<&str>;

    /// Sends `request` to `server`, of sequence `number`. With `measured`, the answer says what the request changed in the
    /// copy when it was refused or asks for it. With `lent`, the copy is compared whatever the answer.
    fn send_in(
        &self,
        server: &Self::Server,
        number: usize,
        request: &Request,
        measured: bool,
        lent: bool,
    ) -> Result<(Answer, Left), RunError>;

    /// Whether a request of `operation` changes nothing by contract: one that names no operation, `schema` and the
    /// `skills` operations, which are reads before the catalog says so, and every `read` of the catalog.
    fn reads(&self, operation: &str) -> bool {
        matches!(operation, "" | "schema" | "skills.list" | "skills.get")
            || self.effect(operation) == Some("read")
    }
}

/// Whether `request` may go to a server that answers other requests.
fn may_share(host: &impl Host, request: &Request) -> bool {
    matches!(request.state, State::Fresh | State::WithoutSetup)
        && request.env.is_empty()
        && !request.served
        && (request.must_refuse || host.reads(&request.operation))
}

/// Whether the copy of a request in `state` is an empty directory.
fn empty_copy(state: State) -> bool {
    matches!(state, State::Empty | State::WithoutSetup)
}

/// The servers of a run.
struct Running<S> {
    /// Every server running, by its sequence; one a request has to itself is out of the map meanwhile.
    servers: BTreeMap<usize, S>,
    /// The free servers that answer any request that may share one: the sequence of each, whether its copy is empty,
    /// and how many requests it has answered.
    idle: Vec<(usize, bool, usize)>,
    /// The sequence later requests continue: its server stays until another is kept.
    kept: Option<usize>,
    /// The sequence of the one server of the interface mode.
    shared: Option<usize>,
}

/// The servers of one driver.
pub(crate) struct Pool<S> {
    running: Mutex<Running<S>>,
    started: AtomicU64,
    ready_micros: AtomicU64,
    differences: Mutex<Vec<String>>,
    /// Every server listens on one address (a `serve.url` without `{port}`): the free ones stop before another starts.
    lone: bool,
}

impl<S> std::fmt::Debug for Pool<S> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Pool")
            .field("started", &self.started)
            .finish_non_exhaustive()
    }
}

impl<S: Send + Sync> Pool<S> {
    pub(crate) fn new(lone: bool) -> Self {
        Self {
            running: Mutex::new(Running {
                servers: BTreeMap::new(),
                idle: Vec::new(),
                kept: None,
                shared: None,
            }),
            started: AtomicU64::new(0),
            ready_micros: AtomicU64::new(0),
            differences: Mutex::new(Vec::new()),
            lone,
        }
    }

    /// See [`super::Driver::take_differences`].
    pub(crate) fn take_differences(&self) -> Vec<String> {
        std::mem::take(
            &mut self
                .differences
                .lock()
                .unwrap_or_else(PoisonError::into_inner),
        )
    }

    fn lock(&self) -> MutexGuard<'_, Running<S>> {
        self.running.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// How many servers were started and how long they took to be ready.
    pub(crate) fn tally(&self) -> Servers {
        Servers {
            started: self.started.load(Ordering::Relaxed),
            ready_ms: self.ready_micros.load(Ordering::Relaxed) / 1000,
        }
    }

    /// Starts a server ([`Host::start`]) and counts it.
    pub(crate) fn start<H: Host<Server = S>>(
        &self,
        host: &H,
        root: &Path,
        env: &[(String, String)],
        empty: bool,
    ) -> Result<S, RunError> {
        if self.lone {
            self.restart(host.runner());
        }
        let began = Instant::now();
        let server = host.start(root, env, empty)?;
        self.started.fetch_add(1, Ordering::Relaxed);
        self.ready_micros.fetch_add(
            u64::try_from(began.elapsed().as_micros()).unwrap_or(u64::MAX),
            Ordering::Relaxed,
        );
        Ok(server)
    }

    /// Stops the servers no later request goes to: a new request is starting.
    pub(crate) fn settle(&self) {
        let mut running = self.lock();
        let Running {
            servers,
            idle,
            kept,
            shared,
        } = &mut *running;
        servers.retain(|number, _| {
            *kept == Some(*number)
                || *shared == Some(*number)
                || idle.iter().any(|(free, ..)| free == number)
        });
    }

    /// Stops every server.
    pub(crate) fn clear(&self) {
        let mut running = self.lock();
        running.idle.clear();
        running.servers.clear();
    }

    /// Stops the servers that answer any request, so that the next one goes to a server started for it.
    pub(crate) fn restart(&self, runner: &Runner) {
        let free = std::mem::take(&mut self.lock().idle);
        self.settle();
        for (number, ..) in free {
            runner.release_now(number);
        }
    }

    /// Keeps the server of sequence `number` until another is kept: from here on it answers only the requests that
    /// continue the sequence. A check continues one sequence at a time, so a run holds one such server however many
    /// operations it checks.
    pub(crate) fn keep(&self, number: usize) {
        let mut running = self.lock();
        running.idle.retain(|&(free, ..)| free != number);
        running.kept = Some(number);
    }

    /// Whether the server of sequence `number` is the kept one.
    pub(crate) fn kept(&self, number: usize) -> bool {
        self.lock().kept == Some(number)
    }

    /// Takes in the server of sequence `number`, which stays until the next request starts, or longer when kept.
    pub(crate) fn hold(&self, number: usize, server: S) {
        self.lock().servers.insert(number, server);
    }

    /// Asks the server of sequence `number`, which a request is about to join.
    ///
    /// # Panics
    /// When that server is gone: a request that continues a sequence needs `Driver::keep`.
    pub(crate) fn on<T>(&self, number: usize, ask: impl FnOnce(&S) -> T) -> T {
        let server = self.lock().servers.remove(&number).unwrap_or_else(|| {
            panic!("sequence {number} was not kept: a request that continues a sequence needs `Driver::keep`")
        });
        let out = ask(&server);
        self.hold(number, server);
        out
    }

    /// A server of its own, started with `env` in a fresh copy (an empty directory when `empty`, without the fixture's
    /// variables when `bare`): the sequence number and the server, which the caller gives to [`Pool::hold`].
    pub(crate) fn open<H: Host<Server = S>>(
        &self,
        host: &H,
        env: &[(String, String)],
        empty: bool,
        bare: bool,
    ) -> Result<(usize, S), RunError> {
        self.settle();
        let (number, root) = host.runner().open(empty)?;
        Ok((number, self.start(host, &root, env, bare)?))
    }

    /// Starts the server of the interface mode in sequence `number` at `root`, unless it runs.
    pub(crate) fn share<H: Host<Server = S>>(
        &self,
        host: &H,
        number: usize,
        root: &Path,
    ) -> Result<(), RunError> {
        if !self.lock().servers.contains_key(&number) {
            let server = self.start(host, root, &[], false)?;
            self.hold(number, server);
        }
        self.lock().shared = Some(number);
        Ok(())
    }

    /// A free server whose copy is as `empty` asks, taken to one request, with how many requests it has answered.
    fn free<H: Host<Server = S>>(&self, host: &H, empty: bool) -> Option<(usize, S, usize)> {
        loop {
            let (number, mut server, served) = {
                let mut running = self.lock();
                let at = running
                    .idle
                    .iter()
                    .position(|&(_, kind, _)| kind == empty)?;
                let (number, _, served) = running.idle.swap_remove(at);
                (number, running.servers.remove(&number)?, served)
            };
            if H::running(&mut server) {
                return Some((number, server, served));
            }
            drop(server);
            host.runner().release_now(number);
        }
    }

    /// Asks a free server, or a new one, for one request that may share it; `ask` says what becomes of the server.
    /// One of a `batch` is never continued, so a server that gets no other request is stopped at once.
    pub(crate) fn lend<H: Host<Server = S>>(
        &self,
        host: &H,
        empty: bool,
        batch: bool,
        ask: impl Fn(&S, usize) -> Result<(Answer, Lent), RunError>,
    ) -> Result<Answer, RunError> {
        let mut free = self.free(host, empty);
        // The answer of a server that had answered others, asked again of a new one.
        let mut doubted = None;
        loop {
            let (number, server, served) = match free.take() {
                Some(found) => found,
                None => {
                    let number = host.runner().reserve_many(1);
                    let root = host.runner().make(number, empty)?;
                    (number, self.start(host, &root, &[], false)?, 0)
                }
            };
            let (mut answer, lent) = ask(&server, number)?;
            if served > 0 && lent == Lent::Doubted {
                drop(server);
                host.runner().release_now(number);
                doubted = Some((answer, served));
                continue;
            }
            if let Some((first, served)) = doubted {
                answer = self.compare(first, served, answer);
            }
            let mut running = self.lock();
            if lent == Lent::Free {
                running.servers.insert(number, server);
                running.idle.push((number, empty, served + 1));
            } else if batch {
                drop(running);
                drop(server);
                host.runner().release_now(number);
            } else {
                // A later request may continue it: it is stopped when the next one starts, unless kept.
                running.servers.insert(number, server);
                drop(running);
                host.runner().finish(number);
            }
            return Ok(answer);
        }
    }

    /// What `first`, the answer of a server that had answered `served` requests, and `second`, a new server's to the
    /// same request, give the check. Where they differ that is said ([`super::Driver::take_differences`]), and the
    /// check gets `first` to judge, continued on the new server, so that what a server does only after others still
    /// fails; but a limit on requests is the checker's own doing, and the check gets `second`.
    fn compare(&self, mut first: Answer, served: usize, second: Answer) -> Answer {
        let (one, two) = (first.told(), second.told());
        if one == two {
            return second;
        }
        let plural = if served == 1 { "" } else { "s" };
        let said = format!(
            "{} answered {one} on a server that had answered {served} request{plural} and {two} on a new one",
            second.describe()
        );
        self.differences
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .push(said.clone());
        if first.limited() {
            return second;
        }
        first.sequence = second.sequence;
        first.evidence.push_str("; ");
        first.evidence.push_str(&said);
        first.later = Some(Box::new(second));
        first
    }

    /// [`Pool::lend`] for a request of the core.
    fn lend_to<H: Host<Server = S>>(
        &self,
        host: &H,
        request: &Request,
        batch: bool,
    ) -> Result<Answer, RunError> {
        let reads = host.reads(&request.operation);
        self.lend(host, empty_copy(request.state), batch, |server, number| {
            let (answer, left) = host.send_in(server, number, request, true, true)?;
            let lent = Lent::after(&answer, left, reads);
            Ok((answer, lent))
        })
    }

    /// Sends `request`, whose state is not the interface mode's shared one.
    pub(crate) fn send<H: Host<Server = S>>(
        &self,
        host: &H,
        request: &Request,
    ) -> Result<Answer, RunError> {
        self.settle();
        if may_share(host, request) {
            return self.lend_to(host, request, false);
        }
        let (number, server) = self.open(
            host,
            &request.env,
            empty_copy(request.state),
            request.state == State::Empty,
        )?;
        let (answer, _) = host.send_in(&server, number, request, true, false)?;
        self.hold(number, server);
        Ok(answer)
    }

    /// Sends `request` to a server of its own in the reserved sequence `number`, stopped once it answered.
    fn alone<H: Host<Server = S>>(
        &self,
        host: &H,
        number: usize,
        request: &Request,
    ) -> Result<Answer, RunError> {
        let root = host.runner().make(number, empty_copy(request.state))?;
        let server = self.start(host, &root, &request.env, request.state == State::Empty)?;
        let (answer, _) = host.send_in(&server, number, request, true, false)?;
        Ok(answer)
    }

    /// Sends each of `requests` as [`Pool::send`] does, as many at once as the run allows; the answers in order.
    pub(crate) fn send_many<H: Host<Server = S>>(
        &self,
        host: &H,
        requests: &[Request],
    ) -> Result<Vec<Rc<Answer>>, RunError> {
        self.settle();
        let first = host.runner().reserve_many(requests.len());
        let run_one = |at: usize| -> Result<Answer, RunError> {
            let request = &requests[at];
            if may_share(host, request) {
                return self.lend_to(host, request, true);
            }
            let number = first + at;
            let result = self.alone(host, number, request);
            host.runner().release_now(number);
            result
        };
        let jobs = host.runner().jobs().min(requests.len()).max(1);
        let slots: Vec<Mutex<Option<Result<Answer, RunError>>>> =
            requests.iter().map(|_| Mutex::new(None)).collect();
        let next = AtomicUsize::new(0);
        thread::scope(|scope| {
            for _ in 0..jobs {
                scope.spawn(|| {
                    loop {
                        let at = next.fetch_add(1, Ordering::Relaxed);
                        if at >= requests.len() {
                            break;
                        }
                        let result = run_one(at);
                        *slots[at].lock().unwrap_or_else(PoisonError::into_inner) = Some(result);
                    }
                });
            }
        });
        slots
            .into_iter()
            .map(|slot| {
                slot.into_inner()
                    .unwrap_or_else(PoisonError::into_inner)
                    .unwrap_or_else(|| {
                        Err(RunError::Spawn(
                            "a request thread ended before its request".to_string(),
                        ))
                    })
                    .map(Rc::new)
            })
            .collect()
    }

    /// Sends `request` to the server of sequence `number`, as the requests before it left it.
    pub(crate) fn send_after<H: Host<Server = S>>(
        &self,
        host: &H,
        number: usize,
        request: &Request,
    ) -> Result<Answer, RunError> {
        let (answer, _) = self.on(number, |server| {
            host.send_in(server, number, request, true, false)
        })?;
        Ok(answer)
    }

    /// Sends `requests` at once to one server: that of sequence `after`, or else one of a fresh copy; none is measured.
    pub(crate) fn send_together<H: Host<Server = S>>(
        &self,
        host: &H,
        after: Option<usize>,
        requests: &[Request],
    ) -> Result<Vec<Rc<Answer>>, RunError> {
        let number = match after {
            Some(number) => number,
            None => {
                let env = requests.first().map_or(&[][..], |request| &request.env);
                let (number, server) = self.open(host, env, false, false)?;
                self.hold(number, server);
                number
            }
        };
        let answers: Vec<Result<Answer, RunError>> = self.on(number, |server| {
            thread::scope(|scope| {
                let handles: Vec<_> = requests
                    .iter()
                    .map(|request| {
                        scope.spawn(move || {
                            host.send_in(server, number, request, false, false)
                                .map(|(answer, _)| answer)
                        })
                    })
                    .collect();
                handles
                    .into_iter()
                    .map(|handle| {
                        handle.join().unwrap_or_else(|_| {
                            Err(RunError::Spawn("a request thread panicked".to_string()))
                        })
                    })
                    .collect()
            })
        });
        answers
            .into_iter()
            .map(|answer| answer.map(Rc::new))
            .collect()
    }
}
