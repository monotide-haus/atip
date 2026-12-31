//! Integration tests for `atip-check` outside the seeded conformance sweep (`seeds.rs`).

#[path = "../support/mod.rs"]
mod support;

mod argv;
mod cli_spec;
mod progress;
mod run;
mod self_check;
mod servers;
