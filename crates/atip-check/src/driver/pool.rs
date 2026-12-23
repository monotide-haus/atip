//! The servers of the HTTP and MCP drivers (approaches/checker.md 3.4): which request goes to which, and how many were
//! started.
//!
//! A request that cannot change what the next one sees, one of a `read` operation or one every binding must refuse
//! before an effect, is lent a server that answers others too, one at a time, so that a run has at most one such server
//! per job. The copy it runs in is measured before and after each: a server whose copy a request changed gets no other,
//! so that every request lent a server finds the copy as the server's start left it. What a server holds in memory is not
//! seen there, so an answer that could be its doing ([`Lent::Doubted`]) is not taken from a server that answered before:
//! the request is sent again to a new one. Any other request has a server and a copy of its own, and so does a request a
//! later one continues, from the moment it is kept.

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;
use std::rc::Rc;
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::thread;
use std::time::{Duration, Instant};

use super::{Answer, Request, State};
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
        let limited = answer.code().and_then(atip::condition_of) == Some(atip::Condition::Limited);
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

/// The last lines of what a process printed, for an error or a finding.
pub(crate) fn tail(bytes: &Mutex<Vec<u8>>) -> String {
    let bytes = bytes.lock().unwrap_or_else(PoisonError::into_inner);
    let text = String::from_utf8_lossy(&bytes);
    let lines: Vec<&str> = text.lines().rev().take(5).collect();
    lines.into_iter().rev().collect::<Vec<_>>().join(" | ")
}

/// Gives an answer that is no envelope the last lines of its server's stderr, for a finding about it. A server that did
/// not answer as one should (`left`) is given a moment first, for the lines that say why.
pub(crate) fn note_errors(answer: &mut Answer, left: Left, errors: &Mutex<Vec<u8>>) {
    if answer.envelope().is_none() {
        if !left.answered {
            thread::sleep(Duration::from_millis(100));
        }
        answer.server_errors = tail(errors);
    }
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
    /// The sequences of the free servers that answer any request that may share one, each with whether its copy is empty.
    idle: Vec<(usize, bool)>,
    /// The sequences a later request continues: their servers stay until the run ends.
    kept: BTreeSet<usize>,
    /// The sequence of the one server of the interface mode.
    shared: Option<usize>,
}

/// The servers of one driver.
pub(crate) struct Pool<S> {
    running: Mutex<Running<S>>,
    started: AtomicU64,
    ready_micros: AtomicU64,
}

impl<S> std::fmt::Debug for Pool<S> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Pool")
            .field("started", &self.started)
            .finish_non_exhaustive()
    }
}

impl<S: Send + Sync> Pool<S> {
    pub(crate) fn new() -> Self {
        Self {
            running: Mutex::new(Running {
                servers: BTreeMap::new(),
                idle: Vec::new(),
                kept: BTreeSet::new(),
                shared: None,
            }),
            started: AtomicU64::new(0),
            ready_micros: AtomicU64::new(0),
        }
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
            kept.contains(number)
                || *shared == Some(*number)
                || idle.iter().any(|(free, _)| free == number)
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
        for (number, _) in free {
            runner.release_now(number);
        }
    }

    /// Keeps the server of sequence `number` until the run ends: from here on it answers only the requests that continue
    /// the sequence.
    pub(crate) fn keep(&self, number: usize) {
        let mut running = self.lock();
        running.idle.retain(|&(free, _)| free != number);
        running.kept.insert(number);
    }

    pub(crate) fn kept(&self, number: usize) -> bool {
        self.lock().kept.contains(&number)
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

    /// A free server whose copy is as `empty` asks, taken to one request.
    fn free<H: Host<Server = S>>(&self, host: &H, empty: bool) -> Option<(usize, S)> {
        loop {
            let (number, mut server) = {
                let mut running = self.lock();
                let at = running.idle.iter().position(|&(_, kind)| kind == empty)?;
                let (number, _) = running.idle.swap_remove(at);
                (number, running.servers.remove(&number)?)
            };
            if H::running(&mut server) {
                return Some((number, server));
            }
            drop(server);
            host.runner().release_now(number);
        }
    }

    /// Asks a free server, or a new one, for one request that may share it; `ask` says what becomes of the server.
    /// One of a `batch` is never continued, so a server that gets no other request is stopped at once.
    pub(crate) fn lend<H: Host<Server = S>, T>(
        &self,
        host: &H,
        empty: bool,
        batch: bool,
        ask: impl Fn(&S, usize) -> Result<(T, Lent), RunError>,
    ) -> Result<T, RunError> {
        let mut free = self.free(host, empty);
        loop {
            let used = free.is_some();
            let (number, server) = match free.take() {
                Some(found) => found,
                None => {
                    let number = host.runner().reserve_many(1);
                    let root = host.runner().make(number, empty)?;
                    (number, self.start(host, &root, &[], false)?)
                }
            };
            let (out, lent) = ask(&server, number)?;
            if used && lent == Lent::Doubted {
                drop(server);
                host.runner().release_now(number);
                continue;
            }
            let mut running = self.lock();
            if lent == Lent::Free {
                running.servers.insert(number, server);
                running.idle.push((number, empty));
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
            return Ok(out);
        }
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
                scope.spawn(|| loop {
                    let at = next.fetch_add(1, Ordering::Relaxed);
                    if at >= requests.len() {
                        break;
                    }
                    let result = run_one(at);
                    *slots[at].lock().unwrap_or_else(PoisonError::into_inner) = Some(result);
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
