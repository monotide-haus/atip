//! The progress lines of a run (`atip_check::progress`): a person who waits sees which check waits on the tool, and for
//! what.

#[expect(dead_code, reason = "this test uses a part of the shared helpers")]
mod support;

use std::io::Write;
use std::path::Path;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use atip_check::app::check_reporting;
use atip_check::progress::Pace;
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

/// What one deep run of `check` against `bin` writes, at a pace a test can wait for.
fn written(bin: &Path, quiet: bool) -> String {
    // At L2: below it an operation has no document and counts as a `read`, and the fake's writes would fail the run.
    let arguments =
        json!({"bin": bin, "fixture": fixture(), "level": "L2", "deep": true, "quiet": quiet});
    let sink = Sink::default();
    let pace = Pace {
        wait: Duration::from_millis(100),
        count: Duration::from_millis(200),
    };
    let arguments = arguments.as_object().expect("an object");
    let run = check_reporting(arguments, pace, sink.clone());
    let report = run.expect("a run");
    assert!(report.passed, "{}", report.text());
    let written = sink.0.lock().unwrap_or_else(PoisonError::into_inner);
    String::from_utf8_lossy(&written).into_owned()
}

#[test]
fn a_slow_answer_is_named_with_its_check_while_the_run_waits() {
    let dir = scratch();
    // The first `items.get` answers after 600 ms.
    let bin = seeded_fake(dir.path(), &["slowOnce"]);
    let text = written(&bin, false);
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
        waits.iter().all(|line| line.contains("s L")),
        "a check id: {text}"
    );
    assert!(
        text.lines().any(|line| line.ends_with("operations done")),
        "{text}"
    );
    // The same slow answer again, with `quiet`.
    std::fs::remove_file(format!("{}.slept", bin.display()))
        .expect("the mark of the first run");
    assert_eq!(written(&bin, true), "");
}
