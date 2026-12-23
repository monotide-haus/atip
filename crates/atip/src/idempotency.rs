//! Idempotency keys (ATIP-0043 1): the rules a tool keeps when a request carries `idempotencyKey`.
//!
//! - **Scope** ([`Key::new`]): a key is scoped to the tool, the operation id, the resolved `meta.context` and the
//!   authenticated caller. The tool resolves the context (ATIP-0024 1.1 step 4) *before* it reserves the key, so one key
//!   used under two contexts names two reservations.
//! - **Binding** ([`fingerprint`]): the key is bound to the SHA-256 of the RFC 8785 text of the normalised input document
//!   without `idempotencyKey`.
//! - **Reservation** ([`Store::claim`]): atomic. A repeat that arrives while the first request runs waits for it and
//!   replays its answer, so concurrent requests with the same key and payload start the work once.
//! - **Replay**: a repeat with the same payload gets the first request's answer and makes no new effect.
//! - **Conflict**: a repeat with another payload is `IDEMPOTENCY_KEY_CONFLICT`, `field` `/idempotencyKey`, and the work
//!   is not entered, whatever state the reservation is in.
//! - **Reconciliation**: when the first request's outcome is unknown ([`Settled::Unknown`]), the reservation stays bound
//!   to its payload. A repeat with the same payload claims it atomically ([`Attempt::Repeat`]) and either reconciles
//!   with the system that holds the effect or, for a `replay-safe` operation, runs the work again; overlapping repeats
//!   start that second run once. When the tool still cannot tell, it answers with its own `…_REQUIRED` refusal and
//!   settles `Unknown` again. [`reconciliation_problem`] is the catalog rule that such a code is declared.
//! - **Refusal** (ATIP-0043 1 step 8): a refused request leaves its key as it found it, since nothing happened
//!   ([`Finish::Refused`]): a key it reserved is free again ([`Settled::Released`]), and a key whose outcome is unknown
//!   stays reserved.
//! - **No effect, no key** (ATIP-0043 1 step 7): a dry run (`dryRun: true`) and the preview of a `destructive` operation
//!   neither reserve a key nor are compared with one. [`run`] claims the key of whatever request it is called for, so the
//!   tool answers such a request without calling it.
//!
//! [`run`] puts the rules together over a [`Store`]; [`MemoryStore`] is a store for one process (`Mutex` and `Condvar`).
//! A store that outlives the process implements [`Store`] with the same atomic claim.

use std::collections::HashMap;
use std::sync::{Condvar, Mutex, PoisonError};

use serde_json::{Map, Value};

use crate::catalog::list;
use crate::condition::{Condition, condition_of, core_code};
use crate::error::Error;
use crate::jcs;

/// The scope a key is reserved in: the digest of the tool, the operation, the resolved context, the caller and the key.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Key(String);

impl Key {
    /// The reservation of `key` by `caller` (`None` when the tool has no authenticated caller) for `operation` of
    /// `tool` in the resolved `context`.
    ///
    /// # Errors
    /// When `context` holds an integer a digest cannot hold exactly ([`jcs::Error`]).
    pub fn new(
        tool: &str,
        operation: &str,
        context: &Map<String, Value>,
        caller: Option<&str>,
        key: &str,
    ) -> Result<Key, jcs::Error> {
        let scope = Value::Array(vec![
            Value::from(tool),
            Value::from(operation),
            Value::Object(context.clone()),
            caller.map_or(Value::Null, Value::from),
            Value::from(key),
        ]);
        Ok(Key(jcs::sha256_hex(jcs::to_string(&scope)?.as_bytes())))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

/// The fingerprint a key is bound to: the SHA-256 of the RFC 8785 text of the normalised input document `arguments`
/// without `idempotencyKey`.
///
/// # Errors
/// When `arguments` hold an integer a digest cannot hold exactly; a validated input document holds none.
pub fn fingerprint(arguments: &Map<String, Value>) -> Result<String, jcs::Error> {
    let payload: Map<String, Value> = arguments
        .iter()
        .filter(|(name, _)| name.as_str() != "idempotencyKey")
        .map(|(name, value)| (name.clone(), value.clone()))
        .collect();
    Ok(jcs::sha256_hex(
        jcs::to_string(&Value::Object(payload))?.as_bytes(),
    ))
}

/// What a claim of a key found.
#[derive(Debug, Clone, PartialEq)]
pub enum Claim {
    /// The key was free: it is now reserved for this payload, and the work starts.
    Start,
    /// The key is reserved for this payload and the earlier outcome is unknown: this request now holds the
    /// reservation and reconciles (or, replay-safe, runs again).
    Retry,
    /// The key's work finished: its answer, replayed.
    Replay(Value),
    /// The key is reserved for another payload.
    Conflict,
}

/// How a request that held a reservation ended.
#[derive(Debug, Clone, PartialEq)]
pub enum Settled {
    /// The outcome is known: the answer every repeat with the same payload gets.
    Known(Value),
    /// The outcome is unknown: the reservation stays bound to its payload and the next repeat reconciles.
    Unknown,
    /// Nothing happened: the reservation is removed, so the key is free and bound to no payload.
    Released,
}

/// Where reservations live. `claim` is atomic: two claims of one key never both get [`Claim::Start`] or
/// [`Claim::Retry`], and a claim of a key whose holder is still running waits for it to settle; when the holder
/// releases the key, a claim that waited finds it free.
pub trait Store {
    /// Claims `key` for the payload `fingerprint`.
    ///
    /// # Errors
    /// When the store cannot read or reserve the key (a store that outlives the process keeps it in files or a
    /// database); no work has started.
    fn claim(&self, key: &Key, fingerprint: &str) -> Result<Claim, Error>;
    /// Ends the hold of `key` that a [`Claim::Start`] or [`Claim::Retry`] gave. A store that cannot record it leaves the
    /// reservation held by no one, which the next claim reads as an unknown outcome. After [`Settled::Released`] nothing
    /// of the reservation is left.
    fn settle(&self, key: &Key, settled: Settled);
}

/// The state of one reservation.
#[derive(Debug, Clone, PartialEq)]
enum State {
    Running,
    Done(Value),
    Unknown,
}

/// A [`Store`] for one process: the reservations in memory, the claim under one lock, a waiter woken when a holder
/// settles.
#[derive(Debug, Default)]
pub struct MemoryStore {
    entries: Mutex<HashMap<Key, (String, State)>>,
    settled: Condvar,
    /// Told when a claim is about to wait on a running holder, so a test proves the wait without timing it.
    #[cfg(test)]
    waiting: Option<std::sync::mpsc::Sender<()>>,
}

impl MemoryStore {
    pub fn new() -> MemoryStore {
        MemoryStore::default()
    }
}

impl Store for MemoryStore {
    fn claim(&self, key: &Key, fingerprint: &str) -> Result<Claim, Error> {
        let mut entries = self.entries.lock().unwrap_or_else(PoisonError::into_inner);
        loop {
            let Some((bound, state)) = entries.get_mut(key) else {
                entries.insert(key.clone(), (fingerprint.to_string(), State::Running));
                return Ok(Claim::Start);
            };
            if bound != fingerprint {
                return Ok(Claim::Conflict);
            }
            match state {
                State::Done(answer) => return Ok(Claim::Replay(answer.clone())),
                State::Unknown => {
                    *state = State::Running;
                    return Ok(Claim::Retry);
                }
                State::Running => {
                    #[cfg(test)]
                    if let Some(waiting) = &self.waiting {
                        let _told = waiting.send(());
                    }
                    entries = self
                        .settled
                        .wait(entries)
                        .unwrap_or_else(PoisonError::into_inner);
                }
            }
        }
    }

    fn settle(&self, key: &Key, settled: Settled) {
        let mut entries = self.entries.lock().unwrap_or_else(PoisonError::into_inner);
        let next = match settled {
            Settled::Known(answer) => Some(State::Done(answer)),
            Settled::Unknown => Some(State::Unknown),
            Settled::Released => None,
        };
        if let Some(next) = next {
            if let Some((_, state)) = entries.get_mut(key) {
                *state = next;
            }
        } else {
            // a claim that waits on this holder finds no entry and takes the key itself
            entries.remove(key);
        }
        drop(entries);
        self.settled.notify_all();
    }
}

/// Which run of the work this is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Attempt {
    /// The key was free.
    First,
    /// The earlier outcome under this key and payload is unknown: reconcile with the system that holds the effect,
    /// or, for a `replay-safe` operation, run the work again (ATIP-0043 1 step 5).
    Repeat,
}

/// What the work of a [`run`] says happened.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Finish {
    /// The answer is how the request ended, a success or a failure that ran: every repeat gets it.
    Known,
    /// The request was refused (`error.refused: true`): nothing happened, so its key is free again (ATIP-0043 1
    /// step 8). On [`Attempt::Repeat`] the key stays reserved, since the earlier outcome is still unknown.
    Refused,
    /// The outcome is unknown: the next repeat reconciles (step 5).
    Unknown,
}

/// Settles a hold as `Unknown` when the work unwinds, so a waiter is never left waiting on a holder that is gone.
struct Hold<'s, S: Store + ?Sized> {
    store: &'s S,
    key: &'s Key,
    armed: bool,
}

impl<S: Store + ?Sized> Drop for Hold<'_, S> {
    fn drop(&mut self) {
        if self.armed {
            self.store.settle(self.key, Settled::Unknown);
        }
    }
}

/// Runs a request that carries an idempotency key (ATIP-0043 1): claims `key` for `fingerprint`, replays a finished answer,
/// refuses another payload without entering `work`, and otherwise runs `work` once per claim, which returns the answer
/// for this request and how it ended ([`Finish`]). The answer `work` returns is this request's answer in every case.
///
/// # Errors
/// `IDEMPOTENCY_KEY_CONFLICT`, `field` `/idempotencyKey`, for a key reserved for another payload; the store's own error
/// when it cannot claim the key.
pub fn run<S: Store + ?Sized>(
    store: &S,
    key: &Key,
    fingerprint: &str,
    work: impl FnOnce(Attempt) -> (Value, Finish),
) -> Result<Value, Error> {
    let attempt = match store.claim(key, fingerprint)? {
        Claim::Start => Attempt::First,
        Claim::Retry => Attempt::Repeat,
        Claim::Replay(answer) => return Ok(answer),
        Claim::Conflict => {
            return Err(Error::core(
                "IDEMPOTENCY_KEY_CONFLICT",
                "the idempotency key was used for another request",
            )
            .field("/idempotencyKey"));
        }
    };
    let mut hold = Hold {
        store,
        key,
        armed: true,
    };
    let (answer, finish) = work(attempt);
    hold.armed = false;
    store.settle(
        key,
        match finish {
            Finish::Known => Settled::Known(answer.clone()),
            Finish::Refused if attempt == Attempt::First => Settled::Released,
            // a refused repeat says nothing of the first request, whose outcome stays unknown
            Finish::Refused | Finish::Unknown => Settled::Unknown,
        },
    );
    Ok(answer)
}

/// The catalog rule of ATIP-0043 1 step 5 and ATIP-0022 5.2: an operation that declares `idempotencyKey` and whose `idempotency`
/// is not `replay-safe` lists a code of its own whose condition is `REQUIRED`. `arguments` is its full argument set.
/// `None` when the operation keeps the rule.
pub fn reconciliation_problem(operation: &Value, arguments: &[Value]) -> Option<String> {
    let declares_key = arguments
        .iter()
        .any(|argument| argument["name"] == "idempotencyKey");
    if !declares_key || operation["idempotency"] == "replay-safe" {
        return None;
    }
    let has_code = list(&operation["errors"])
        .iter()
        .filter_map(Value::as_str)
        .any(|code| core_code(code).is_none() && condition_of(code) == Some(Condition::Required));
    (!has_code).then(|| {
        format!(
            "{} declares idempotencyKey and its idempotency is not replay-safe: it lists a code of its own whose condition is REQUIRED, for an outcome it cannot reconcile (ATIP-0043 1 step 5)",
            operation["operation"].as_str().unwrap_or_default()
        )
    })
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::{Arc, Barrier};
    use std::thread;

    use serde_json::json;

    use super::*;

    fn object(value: Value) -> Map<String, Value> {
        match value {
            Value::Object(members) => members,
            _ => Map::new(),
        }
    }

    fn key(context: Value) -> Key {
        Key::new(
            "acme",
            "deploys.create",
            &object(context),
            Some("ada"),
            "k-1",
        )
        .expect("a key")
    }

    #[test]
    fn a_repeat_replays_and_another_payload_conflicts_without_entering_the_work() {
        let store = MemoryStore::new();
        let key = key(json!({"org": "acme"}));
        let first =
            fingerprint(&object(json!({"ref": "main", "idempotencyKey": "k-1"}))).expect("digest");
        let answer = run(&store, &key, &first, |attempt| {
            assert_eq!(attempt, Attempt::First);
            (json!({"ok": true, "data": {"id": "d-1"}}), Finish::Known)
        })
        .expect("runs");
        let replayed = run(&store, &key, &first, |_| {
            unreachable!("a replay enters no work")
        })
        .expect("replays");
        assert_eq!(replayed, answer);
        let other = fingerprint(&object(json!({"ref": "next"}))).expect("digest");
        let error = run(&store, &key, &other, |_| {
            unreachable!("a conflict enters no work")
        })
        .expect_err("conflict");
        assert_eq!(
            (error.code(), error.field_pointer()),
            ("IDEMPOTENCY_KEY_CONFLICT", Some("/idempotencyKey"))
        );
    }

    #[test]
    fn the_key_is_scoped_to_the_resolved_context() {
        let store = MemoryStore::new();
        let payload = fingerprint(&object(json!({"ref": "main"}))).expect("digest");
        run(&store, &key(json!({"org": "acme"})), &payload, |_| {
            (json!(1), Finish::Known)
        })
        .expect("runs");
        let other = fingerprint(&object(json!({"ref": "next"}))).expect("digest");
        let answer = run(&store, &key(json!({"org": "other"})), &other, |attempt| {
            assert_eq!(
                attempt,
                Attempt::First,
                "another context is another reservation"
            );
            (json!(2), Finish::Known)
        })
        .expect("runs");
        assert_eq!(answer, json!(2));
    }

    #[test]
    fn after_an_unknown_outcome_the_key_stays_bound_and_a_repeat_reconciles() {
        let store = MemoryStore::new();
        let key = key(json!({}));
        let payload = fingerprint(&object(json!({"ref": "main"}))).expect("digest");
        let lost = run(&store, &key, &payload, |_| {
            (
                json!({"ok": false, "error": {"code": "INTERNAL"}}),
                Finish::Unknown,
            )
        })
        .expect("runs");
        assert_eq!(lost["ok"], false);
        let other = fingerprint(&object(json!({"ref": "next"}))).expect("digest");
        run(&store, &key, &other, |_| {
            unreachable!("bound to its payload")
        })
        .unwrap_err();
        let reconciled = run(&store, &key, &payload, |attempt| {
            assert_eq!(attempt, Attempt::Repeat);
            (json!({"ok": true}), Finish::Known)
        })
        .expect("reconciles");
        assert_eq!(
            run(&store, &key, &payload, |_| unreachable!("settled")).expect("replays"),
            reconciled
        );
    }

    #[test]
    fn overlapping_repeats_start_the_work_once() {
        let (told, waiting) = std::sync::mpsc::channel();
        let store = Arc::new(MemoryStore {
            waiting: Some(told),
            ..MemoryStore::default()
        });
        let key = key(json!({}));
        let payload = fingerprint(&object(json!({"ref": "main"}))).expect("digest");
        // the first outcome is unknown, so both repeats would run the work again if the claim were not atomic
        run(&*store, &key, &payload, |_| (json!(null), Finish::Unknown)).expect("runs");
        let runs = Arc::new(AtomicUsize::new(0));
        let inside = Arc::new(Barrier::new(2));
        let holder = {
            let (store, key, payload, runs, inside) = (
                Arc::clone(&store),
                key.clone(),
                payload.clone(),
                Arc::clone(&runs),
                Arc::clone(&inside),
            );
            thread::spawn(move || {
                run(&*store, &key, &payload, |_| {
                    runs.fetch_add(1, Ordering::SeqCst);
                    inside.wait();
                    // the work ends only once the other repeat is waiting in its claim on this one
                    waiting.recv().expect("the other repeat waits");
                    (json!("second run"), Finish::Known)
                })
            })
        };
        inside.wait();
        let answer = run(&*store, &key, &payload, |_| {
            runs.fetch_add(1, Ordering::SeqCst);
            (json!("a third run"), Finish::Known)
        })
        .expect("replays");
        assert_eq!(
            holder.join().expect("joins").expect("runs"),
            json!("second run")
        );
        assert_eq!(answer, json!("second run"));
        assert_eq!(runs.load(Ordering::SeqCst), 1);
    }

    #[test]
    fn a_holder_that_unwinds_leaves_the_outcome_unknown() {
        let store = MemoryStore::new();
        let key = key(json!({}));
        let payload = fingerprint(&object(json!({}))).expect("digest");
        let unwound = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            run(&store, &key, &payload, |_| {
                panic!("the work failed part-way")
            })
        }));
        unwound.unwrap_err();
        assert_eq!(store.claim(&key, &payload).expect("claims"), Claim::Retry);
    }

    #[test]
    fn a_refused_request_frees_the_key_for_another_payload() {
        let store = MemoryStore::new();
        let key = key(json!({}));
        let stale = fingerprint(&object(json!({"planDigest": "old"}))).expect("digest");
        run(&store, &key, &stale, |_| {
            (json!("refused"), Finish::Refused)
        })
        .expect("runs");
        let fresh = fingerprint(&object(json!({"planDigest": "new"}))).expect("digest");
        let answer = run(&store, &key, &fresh, |attempt| {
            assert_eq!(attempt, Attempt::First);
            (json!("committed"), Finish::Known)
        })
        .expect("the key is free");
        assert_eq!(answer, json!("committed"));
    }

    #[test]
    fn a_request_waiting_on_a_refused_one_runs_the_work_itself() {
        let (told, waiting) = std::sync::mpsc::channel();
        let store = Arc::new(MemoryStore {
            waiting: Some(told),
            ..MemoryStore::default()
        });
        let key = key(json!({}));
        let payload = fingerprint(&object(json!({"ref": "main"}))).expect("digest");
        let inside = Arc::new(Barrier::new(2));
        let holder = {
            let (store, key, payload, inside) = (
                Arc::clone(&store),
                key.clone(),
                payload.clone(),
                Arc::clone(&inside),
            );
            thread::spawn(move || {
                run(&*store, &key, &payload, |_| {
                    inside.wait();
                    // the refusal comes only once the other request is waiting in its claim on this one
                    waiting.recv().expect("the other request waits");
                    (json!("refused"), Finish::Refused)
                })
            })
        };
        inside.wait();
        let answer = run(&*store, &key, &payload, |attempt| {
            assert_eq!(attempt, Attempt::First);
            (json!("its own run"), Finish::Known)
        })
        .expect("runs");
        assert_eq!(
            holder.join().expect("joins").expect("runs"),
            json!("refused")
        );
        assert_eq!(answer, json!("its own run"));
    }

    #[test]
    fn a_refused_repeat_of_an_unknown_outcome_keeps_the_key_bound() {
        let store = MemoryStore::new();
        let key = key(json!({}));
        let payload = fingerprint(&object(json!({"ref": "main"}))).expect("digest");
        run(&store, &key, &payload, |_| (json!(null), Finish::Unknown)).expect("runs");
        run(&store, &key, &payload, |attempt| {
            assert_eq!(attempt, Attempt::Repeat);
            (json!("reconciliation required"), Finish::Refused)
        })
        .expect("runs");
        let other = fingerprint(&object(json!({"ref": "next"}))).expect("digest");
        run(&store, &key, &other, |_| {
            unreachable!("bound to its payload")
        })
        .unwrap_err();
        assert_eq!(store.claim(&key, &payload).expect("claims"), Claim::Retry);
    }

    #[test]
    fn a_keyed_operation_that_is_not_replay_safe_declares_a_required_code() {
        let arguments = [json!({"name": "idempotencyKey"})];
        let operation = json!({"operation": "deploys.create", "idempotency": "once", "errors": ["DEPLOY_EXISTS"]});
        assert!(reconciliation_problem(&operation, &arguments).is_some());
        let declared = json!({"operation": "deploys.create", "idempotency": "once",
            "errors": ["RECONCILIATION_REQUIRED"]});
        assert_eq!(reconciliation_problem(&declared, &arguments), None);
        let core_only = json!({"operation": "x", "idempotency": "appends", "errors": ["AUTHENTICATION_REQUIRED"]});
        assert!(reconciliation_problem(&core_only, &arguments).is_some());
        let safe = json!({"operation": "x", "idempotency": "replay-safe"});
        assert_eq!(reconciliation_problem(&safe, &arguments), None);
    }
}
