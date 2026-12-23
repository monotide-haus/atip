//! The cost of the catalog projection by the size of a tool: a synthetic clap tree of `N` operations in groups of eight, `K`
//! arguments every operation shares (global on the root, so they are defined once in `tree.arguments` and named by every
//! operation), and report schemas that all operations share through the table.
//!
//! ```text
//! cargo run --release -p atip --example project_bench            # the default grid: N 20/80/320 × K 4/40
//! cargo run --release -p atip --example project_bench -- 320 40  # one cell
//! ```
//!
//! Each column is the minimum over the repetitions:
//!
//! - `project`: `Table::project` over the tree and the table: the typed documents and the `Catalog`;
//! - `per op`: `project` divided by `N`;
//! - `answer`: the bytes of one `schemas` answer, which holds only the schemas its outputs reach and its derived `Input`.
//!
//! The growth shape to hold: `project` grows linearly with `N`, and `K` adds only the work per argument: each operation reads
//! its `K` arguments from clap and derives an `Input` of `K` more properties (by the contract), while the shared arguments
//! are not copied into each operation document and the shared schemas are held in the table once.

use std::hint::black_box;
use std::time::{Duration, Instant};

use clap::{Arg, ArgAction, Command, value_parser};
use serde_json::{Value, json};

use atip::doc::Level;
use atip::project::schema_command;
use atip::{ArgRow, Op, Table};

/// Operations per group.
const GROUP: usize = 8;
/// Schemas every report reaches, the same in every operation (a tool's shared record types).
const SHARED_SCHEMAS: usize = 6;

/// `0` is `a`, `25` is `z`, `26` is `ba`: a lower-case word, since an option name has no digit after a `-`.
fn letters(mut at: usize) -> String {
    let mut word = vec![char::from(b'a' + u8::try_from(at % 26).unwrap_or(0))];
    at /= 26;
    while at > 0 {
        word.push(char::from(b'a' + u8::try_from(at % 26).unwrap_or(0)));
        at /= 26;
    }
    word.iter().rev().collect()
}

fn clap_tree(n: usize, k: usize) -> Command {
    let mut root = Command::new("bench").arg(
        Arg::new("json")
            .long("json")
            .global(true)
            .action(ArgAction::SetTrue)
            .help("JSON mode"),
    );
    for shared in 0..k {
        root = root.arg(
            Arg::new(format!("shared_{}", letters(shared)))
                .long(format!("shared-{}", letters(shared)))
                .global(true)
                .help(format!("Shared option number {shared}")),
        );
    }
    let mut group: Option<Command> = None;
    for at in 0..n {
        let op = Command::new(format!("c{}", at % GROUP))
            .about(format!("Do the thing number {at}"))
            .arg(
                Arg::new("target")
                    .required(true)
                    .help("The target to act on"),
            )
            .arg(
                Arg::new("size")
                    .long("size")
                    .value_parser(value_parser!(u32))
                    .default_value("10")
                    .help("A size"),
            )
            .arg(
                Arg::new("mode")
                    .long("mode")
                    .value_parser(["fast", "slow"])
                    .help("A mode"),
            )
            .arg(
                Arg::new("dry_run")
                    .long("dry-run")
                    .action(ArgAction::SetTrue)
                    .help("Change nothing"),
            );
        let current = group
            .take()
            .unwrap_or_else(|| Command::new(format!("g{}", at / GROUP)).about("A group of things"));
        let current = current.subcommand(op);
        if at % GROUP == GROUP - 1 || at + 1 == n {
            root = root.subcommand(current);
        } else {
            group = Some(current);
        }
    }
    root.subcommand(schema_command())
}

fn table(n: usize) -> Table {
    let mut table = Table::new("bench", "0.1.0", Level::L1)
        .schema_example("g0_c0")
        .schema(
            "Report",
            json!({"type": "object", "properties": (0..SHARED_SCHEMAS)
                .map(|at| (format!("part{at}"), json!({"$ref": format!("#/schemas/Part{at}")})))
                .collect::<serde_json::Map<String, Value>>()}),
        );
    for at in 0..SHARED_SCHEMAS {
        table = table.schema(
            format!("Part{at}"),
            json!({"type": "object", "properties": {"id": {"type": "integer"}, "name": {"type": "string"}}}),
        );
    }
    for at in 0..n {
        table = table.op(
            format!("g{}_c{}", at / GROUP, at % GROUP),
            Op::write(atip::doc::Idempotency::ReplaySafe)
                .report("Report")
                .argument("size", ArgRow::new().domain(json!({"maximum": 1000})))
                .example(json!({"target": "a"})),
        );
    }
    table
}

fn time<T>(mut run: impl FnMut() -> T) -> Duration {
    let mut best = Duration::MAX;
    for _ in 0..7 {
        let start = Instant::now();
        black_box(run());
        best = best.min(start.elapsed());
    }
    best
}

fn cell(n: usize, k: usize) {
    let tree = clap_tree(n, k);
    let table = table(n);
    let spent = time(|| table.project(&tree).expect("the synthetic tree projects"));
    let projection = table.project(&tree).expect("the synthetic tree projects");
    let answer = serde_json::to_string(&projection.schemas[0]).map_or(0, |text| text.len());
    println!(
        "{n:>5} {k:>4} {:>12.2?} {:>10.2?} {answer:>8}",
        spent,
        spent / u32::try_from(n).unwrap_or(1)
    );
}

fn main() {
    println!(
        "{:>5} {:>4} {:>12} {:>10} {:>8}",
        "N", "K", "project", "per op", "answer"
    );
    let args: Vec<usize> = std::env::args()
        .skip(1)
        .filter_map(|arg| arg.parse().ok())
        .collect();
    if let [n, k] = args[..] {
        cell(n, k);
        return;
    }
    for n in [20, 80, 320] {
        for k in [4, 40] {
            cell(n, k);
        }
    }
}
