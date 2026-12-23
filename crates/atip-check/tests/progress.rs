//! The progress lines of a run (`atip_check::progress`): a person who waits sees which check waits on the tool, and for
//! what.

#[expect(dead_code, reason = "this test uses a part of the shared helpers")]
mod support;

use std::io::Write;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use atip_check::app::{CheckArgs, check_binary};
use atip_check::progress::{self, Pace};
use serde_json::json;
use support::{fixture, scratch, seeded_fake};

/// Where the lines go, to be read once the run is over.
#[derive(Clone, Default)]
struct Sink(Arc<Mutex<Vec<u8>>>);

impl Write for Sink {
    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
        self.0
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .extend_from_slice(buf);
        Ok(buf.len())
    }

    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

#[test]
fn a_slow_answer_is_named_with_its_check_while_the_run_waits() {
    let dir = scratch();
    // The first `items.get` answers after 600 ms.
    let bin = seeded_fake(dir.path(), &["slowOnce"]);
    let arguments = json!({"bin": bin, "fixture": fixture(), "level": "L0", "deep": true});
    let args = CheckArgs::of(arguments.as_object().expect("an object"));
    let sink = Sink::default();
    let pace = Pace {
        wait: Duration::from_millis(100),
        count: Duration::from_millis(200),
    };
    let reporter = progress::start(pace, sink.clone());
    let report = check_binary(&args);
    drop(reporter);
    assert!(report.is_ok_and(|report| report.passed));
    let written = sink.0.lock().unwrap_or_else(PoisonError::into_inner);
    let text = String::from_utf8_lossy(&written);
    assert!(
        text.lines().all(|line| line.starts_with("atip: ")),
        "{text}"
    );
    // At 100 ms of waiting, and again once the wait has doubled.
    let waits: Vec<&str> = text
        .lines()
        .filter(|line| line.ends_with("for items.get over cli"))
        .collect();
    assert!(waits.len() >= 2, "{text}");
    assert!(
        waits.iter().all(|line| line.contains("s L0.")),
        "a check id: {text}"
    );
    assert!(
        text.lines().any(|line| line.ends_with("operations done")),
        "{text}"
    );
}
