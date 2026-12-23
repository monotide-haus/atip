//! `atip` claims ATIP 2.0 CLI L2: every check of L2 against `atip` itself, with the fixture CI uses
//! (`tests/self/atip.fixture.json`), `atip` first on `PATH` because that fixture's `ok` request of `check` checks `atip`.

#[expect(dead_code, reason = "this test uses a part of the shared helpers")]
mod support;

use std::path::Path;

use support::{ATIP, atip_in, scratch};

#[test]
fn atip_meets_its_own_claim() {
    let dir = scratch();
    let fixture = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/self/atip.fixture.json");
    let bin_dir = Path::new(ATIP).parent().expect("the binary's directory");
    let output = atip_in(
        dir.path(),
        dir.path(),
        &[
            "check",
            "--bin",
            "atip",
            "--fixture",
            fixture.to_str().expect("a UTF-8 path"),
            "--level",
            "L2",
            "--deep",
            "--json",
        ],
        Some(bin_dir),
    );
    let failing: Vec<(String, String, String)> = output
        .results()
        .into_iter()
        .filter(|(_, strength, result)| {
            strength == "MUST" && (result == "fail" || result == "unprovided")
        })
        .collect();
    assert!(failing.is_empty(), "{failing:?}");
    assert_eq!(output.code, Some(0), "{}", output.stdout);
}
