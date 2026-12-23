//! The fake tool's reservations of idempotency keys, kept in files so that a key outlives the process that reserved it
//! (each CLI request is one process). The rules (scope, fingerprint, replay, conflict, reconciliation) are
//! `atip::idempotency`'s; this is only its [`Store`].

use std::collections::HashMap;
use std::fs::{File, TryLockError};
use std::io::ErrorKind;
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, PoisonError};
use std::time::Duration;

use atip::Error;
use atip::idempotency::{Claim, Key, Settled, Store};
use serde_json::{Value, json};

const DIR: &str = "keys";

/// Reservations under `keys/`, one pair of files per key:
///
/// - `<key>.json`, the payload fingerprint the key is bound to and the reservation's state, written aside and renamed
///   into place, so a reader sees a whole entry or none;
/// - `<key>.lock`, held under an exclusive file lock by the request that holds the reservation. A repeat waits on the
///   lock, not on a clock, and the system releases it when the holder's process ends. An entry still `running` once its
///   lock is free was left by a holder that ended without settling, an unknown outcome.
///
/// A released key has neither file.
#[derive(Debug, Default)]
pub struct FileStore {
    held: Mutex<HashMap<Key, File>>,
}

fn entry_path(key: &Key) -> PathBuf {
    Path::new(DIR).join(format!("{}.json", key.as_str()))
}

fn lock_path(key: &Key) -> PathBuf {
    Path::new(DIR).join(format!("{}.lock", key.as_str()))
}

/// The lock file of `key`, locked. A request that released the key removed the file, maybe while this one waited on it:
/// a lock on a file that is no longer at its path excludes nobody, so the file now there is taken instead. `None` only
/// under the seed `pairRunsTwice`, when the holder is running and is not waited for.
fn locked(key: &Key) -> std::io::Result<Option<File>> {
    let path = lock_path(key);
    loop {
        let file = File::options()
            .create(true)
            .truncate(false)
            .write(true)
            .open(&path)?;
        if crate::seeded("pairRunsTwice") {
            match file.try_lock() {
                Ok(()) => {}
                Err(TryLockError::WouldBlock) => return Ok(None),
                Err(error) => return Err(error.into()),
            }
        } else {
            file.lock()?;
        }
        let held = file.metadata()?.ino();
        match std::fs::metadata(&path) {
            Ok(current) if current.ino() == held => return Ok(Some(file)),
            Ok(_) => {}
            Err(error) if error.kind() == ErrorKind::NotFound => {}
            Err(error) => return Err(error),
        }
    }
}

fn read(key: &Key) -> Option<Value> {
    std::fs::read_to_string(entry_path(key))
        .ok()
        .and_then(|text| serde_json::from_str(&text).ok())
}

fn write(key: &Key, entry: &Value) -> std::io::Result<()> {
    let aside = Path::new(DIR).join(format!(".{}.{}", key.as_str(), std::process::id()));
    std::fs::write(&aside, entry.to_string())?;
    std::fs::rename(&aside, entry_path(key))
}

fn internal(error: &std::io::Error) -> Error {
    Error::core("INTERNAL", format!("the idempotency store: {error}"))
}

impl Store for FileStore {
    fn claim(&self, key: &Key, fingerprint: &str) -> Result<Claim, Error> {
        // a reserved key is bound to its payload, so another payload is refused without waiting on the holder
        if read(key).is_some_and(|entry| entry["fingerprint"] != fingerprint) {
            return Ok(Claim::Conflict);
        }
        std::fs::create_dir_all(DIR).map_err(|error| internal(&error))?;
        // seeded: the key is reserved too late, so a repeat that finds the holder running does the work beside it
        let Some(lock) = locked(key).map_err(|error| internal(&error))? else {
            return Ok(Claim::Start);
        };
        let claim = match read(key) {
            None => Claim::Start,
            Some(entry) if entry["fingerprint"] != fingerprint => Claim::Conflict,
            Some(entry) if entry["state"] == "done" => Claim::Replay(entry["answer"].clone()),
            Some(_) => Claim::Retry,
        };
        if matches!(claim, Claim::Start | Claim::Retry) {
            write(
                key,
                &json!({"fingerprint": fingerprint, "state": "running"}),
            )
            .map_err(|error| internal(&error))?;
            self.held
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .insert(key.clone(), lock);
            if crate::seeded("pairRunsTwice") {
                // seeded: the holder is slow, so that the second of two requests sent at once finds it running
                std::thread::sleep(Duration::from_secs(1));
            }
        }
        Ok(claim)
    }

    fn settle(&self, key: &Key, settled: Settled) {
        // a settle that cannot be recorded leaves the entry `running` under a free lock: the next claim reconciles
        match settled {
            Settled::Known(answer) => {
                let mut entry = read(key).unwrap_or_default();
                entry["state"] = json!("done");
                entry["answer"] = answer;
                let _written = write(key, &entry);
            }
            Settled::Unknown => {
                let mut entry = read(key).unwrap_or_default();
                entry["state"] = json!("unknown");
                let _written = write(key, &entry);
            }
            // the entry first: once the lock file is gone another request may take the key and write its own entry
            Settled::Released => {
                let _removed = std::fs::remove_file(entry_path(key))
                    .and_then(|()| std::fs::remove_file(lock_path(key)));
            }
        }
        // dropping the file releases its lock
        self.held
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .remove(key);
    }
}
