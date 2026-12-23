//! Shared by the integration tests: the `atip` binary, the fake tool and its seeded copies.

use std::path::{Path, PathBuf};
use std::process::Command;

use serde_json::Value;

pub const ATIP: &str = env!("CARGO_BIN_EXE_atip");
pub const FAKE_TOOL: &str = env!("CARGO_BIN_EXE_atip-fake-tool");

/// The fake tool's fixture.
pub fn fixture() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("fake-tool/fixture.json")
}

/// A scratch directory under `TMPDIR`, removed when dropped.
pub fn scratch() -> tempfile::TempDir {
    tempfile::Builder::new()
        .prefix("atip-check-test-")
        .tempdir()
        .expect("a scratch directory under TMPDIR")
}

/// A copy of the fake tool in `dir` whose seeds file names `seeds`.
pub fn seeded_fake(dir: &Path, seeds: &[&str]) -> PathBuf {
    let name = if seeds.is_empty() {
        "fake".to_string()
    } else {
        format!("fake-{}", seeds.join("-"))
    };
    let copy = dir.join(name);
    std::fs::copy(FAKE_TOOL, &copy).expect("copy the fake tool");
    std::fs::write(format!("{}.seeds", copy.display()), seeds.join("\n")).expect("write the seeds");
    copy
}

/// The result of one run of `atip`.
#[derive(Debug)]
pub struct Output {
    pub code: Option<i32>,
    pub stdout: String,
    pub stderr: String,
}

impl Output {
    /// The one envelope on stdout.
    pub fn envelope(&self) -> Value {
        assert!(
            self.stdout.ends_with('\n') && self.stdout.matches('\n').count() == 1,
            "stdout is not one line: {:?} (exit {:?}, stderr {:?})",
            self.stdout,
            self.code,
            self.stderr
        );
        serde_json::from_str(&self.stdout)
            .unwrap_or_else(|error| panic!("stdout is not JSON ({error}): {:?}", self.stdout))
    }

    /// `data.checks` as `(id, strength, result)`.
    pub fn results(&self) -> Vec<(String, String, String)> {
        self.envelope()["data"]["checks"]
            .as_array()
            .expect("data.checks")
            .iter()
            .map(|check| {
                (
                    check["id"].as_str().unwrap_or_default().to_string(),
                    check["strength"].as_str().unwrap_or_default().to_string(),
                    check["result"].as_str().unwrap_or_default().to_string(),
                )
            })
            .collect()
    }

    /// The check `id` of `data.checks`.
    pub fn check(&self, id: &str) -> Value {
        self.envelope()["data"]["checks"]
            .as_array()
            .expect("data.checks")
            .iter()
            .find(|check| check["id"] == id)
            .cloned()
            .unwrap_or_else(|| panic!("{id} is not in data.checks"))
    }
}

/// Runs `atip` with `args` in `cwd`, its scratch space in `tmp`, and `PATH` led by `path` when given.
pub fn atip_in(cwd: &Path, tmp: &Path, args: &[&str], path: Option<&Path>) -> Output {
    let mut command = Command::new(ATIP);
    command.args(args).current_dir(cwd).env("TMPDIR", tmp);
    if let Some(dir) = path {
        let rest = std::env::var_os("PATH").unwrap_or_default();
        let joined = std::env::join_paths(
            std::iter::once(dir.to_path_buf()).chain(std::env::split_paths(&rest)),
        )
        .expect("a PATH");
        command.env("PATH", joined);
    }
    let output = command.output().expect("run atip");
    Output {
        code: output.status.code(),
        stdout: String::from_utf8_lossy(&output.stdout).into_owned(),
        stderr: String::from_utf8_lossy(&output.stderr).into_owned(),
    }
}

/// Runs `atip check --deep` against `bin` with the fake tool's fixture at `level`, in JSON mode, on `binding`.
pub fn check_deep_on(dir: &Path, bin: &Path, level: &str, binding: &str) -> Output {
    check_deep_with(dir, bin, &fixture(), level, binding)
}

/// [`check_deep_on`] with the fixture file at `fixture`.
pub fn check_deep_with(
    dir: &Path,
    bin: &Path,
    fixture: &Path,
    level: &str,
    binding: &str,
) -> Output {
    let tmp = dir.join("tmp");
    std::fs::create_dir_all(&tmp).expect("tmp");
    atip_in(
        dir,
        &tmp,
        &[
            "check",
            "--bin",
            bin.to_str().expect("a UTF-8 path"),
            "--fixture",
            fixture.to_str().expect("a UTF-8 path"),
            "--level",
            level,
            "--binding",
            binding,
            "--deep",
            "--jobs",
            "2",
            "--json",
        ],
        None,
    )
}
