//! Every check against the fake tool (approaches/checker.md 7.2): the conforming fake passes every check of L2 on the CLI,
//! on HTTP and on MCP, and the parity checks of its CLI with each server binding; for every check one seeded violation
//! makes that check fail while every other MUST check still passes or does not apply. The seeds of the core checks run on
//! the CLI, and a few of them on HTTP and MCP too, through those drivers; the seeds of a binding run on it, the seeds of
//! the parity checks on the CLI with MCP.

mod support;

use std::sync::Mutex;

use serde_json::{Value, json};
use support::{check_deep_on, check_deep_with, fixture, scratch, seeded_fake};

/// Each seed of the fake tool and the one check it fails.
const SEEDS: [(&str, &str); 97] = [
    ("extraMember", "L0.envelope"),
    ("nullHint", "L0.no-null"),
    ("indented", "L0.compact"),
    ("contractVersion20", "L0.contract"),
    ("refusalExit1", "L0.outcome"),
    ("inputRetryable", "L0.error-class"),
    ("refusalEchoes", "L0.no-echo"),
    ("unregisteredWarning", "L0.registry"),
    ("refusalWrites", "L0.refusal-effects"),
    ("notFoundNoExpected", "L0.unknown-operation"),
    ("bareNotFound", "L0.bare"),
    ("notFoundExpectedShort", "L1.unknown-operation"),
    ("bareExpectedShort", "L1.bare"),
    ("unknownArgumentUnresolved", "L1.unknown-argument"),
    ("unknownArgumentNoExpected", "L1.unknown-argument"),
    ("versionStderr", "L1.version"),
    ("versionWords", "L1.version-format"),
    ("textRefusalStdout", "L0.text-refusal"),
    ("jsonModeLate", "L0.json-mode"),
    ("extraNewline", "L0.one-document"),
    ("envelopeOnStderr", "L0.stderr"),
    ("stderrProgress", "L0.stderr-quiet"),
    ("prompts", "L0.no-prompt"),
    ("ciSwitch", "L0.no-env-switch"),
    ("treeLevelL1", "L1.tree"),
    ("defaultMember", "L1.catalog"),
    ("unknownCodeNotFound", "L1.schema-answers"),
    ("verbUnused", "L1.names"),
    ("schemaWrites", "L1.no-state"),
    ("schemaUnstable", "L1.deterministic"),
    ("collectionExpectedShort", "L1.collections"),
    ("noOperationOnSuccess", "L0.answers"),
    ("toolVersionDiffers", "L1.answers"),
    ("jobFieldWrong", "L0.error-field"),
    ("missingFieldWrong", "L1.error-field"),
    ("dataBreaksSchema", "L1.output-data"),
    ("exampleRefused", "L1.examples"),
    ("unknownKeyIgnored", "L1.input-unknown"),
    ("numericStringAccepted", "L1.input-type"),
    ("nameDefaulted", "L1.input-missing"),
    ("sizeUnbounded", "L1.domains"),
    ("unsafeIntegerAccepted", "L1.numbers"),
    ("constraintIgnored", "L1.constraints"),
    ("validatorReadsState", "L1.validators"),
    ("stateFirst", "L1.check-order"),
    ("nextStepBroken", "L1.steps"),
    ("cursorIgnoresArgs", "L1.paging"),
    ("fieldsLeaveUnselected", "L1.fields"),
    ("includedOmitted", "L1.included"),
    ("serveEnds", "L1.not-run"),
    ("helpLine", "L1.help-line"),
    ("helpTooLong", "L1.help-length"),
    ("helpJsonTree", "L1.help-json"),
    ("flagFormDiffers", "L1.flag-form"),
    ("conflictAsInvalid", "L1.input-conflict"),
    ("controlAccepted", "L1.control-in-document"),
    ("notJsonUnreadable", "L1.input-framing"),
    ("inputValueMissingUnnamed", "L1.input-framing"),
    ("envOverridesExplicit", "L1.input-env"),
    ("envIgnored", "L1.input-env"),
    ("dashValueAsFlag", "L1.input-dash-values"),
    ("batchElementWhole", "L2.batch"),
    ("separateValueMisread", "L1.argv-grammar"),
    ("switchTwiceRefused", "L1.argv-grammar"),
    ("emptyPieceDropped", "L1.argv-grammar"),
    ("switchValueAccepted", "L1.malformed-argv"),
    ("inputReadFirst", "L1.argv-order"),
    ("helpNoGuide", "L2.help-guide"),
    ("previewWrites", "L2.destructive-preview"),
    ("staleAccepted", "L2.destructive-stale"),
    ("halfCommits", "L2.destructive-half"),
    ("commitNoop", "L2.destructive-commit"),
    ("previewKeyed", "L2.destructive-key"),
    ("digestCoversKey", "L2.destructive-key"),
    ("commitKeyIgnored", "L2.destructive-key"),
    ("pairRunsTwice", "L2.destructive-key"),
    ("digestUnbound", "L2.destructive-key"),
    ("refusedKeyKept", "L2.destructive-key"),
    ("dryRunWrites", "L2.dry-run"),
    ("dryRunKeyed", "L2.dry-run-key"),
    ("addAppends", "L1.idempotency"),
    ("keyIgnored", "L2.idempotency-key"),
    ("keyConflictAsInput", "L2.idempotency-key"),
    ("waitDoneFails", "L2.work"),
    ("streamNoEnd", "L2.stream"),
    ("batchNoItems", "L2.batch"),
    ("skillsUnknownOk", "L2.skills"),
    ("guideUnlisted", "L2.skills"),
    ("guideBadLine", "L2.guide-commands"),
    ("searchMisses", "L1.search"),
    ("readWrites", "L0.effects"),
    ("emptyScopeOk", "L0.unverifiable"),
    ("stepSecret", "L0.step-secrets"),
    ("streamResumeRepeats", "L2.stream-resume"),
    ("warningMeaningDiffers", "L1.catalog"),
    ("undeclaredConstraint", "L1.constraints"),
    ("batchKeyIgnored", "L2.idempotency-key"),
];

/// A seed that only a tool without a tree shows, so it is judged at L0, beside `noTree`
/// (`a_tool_that_serves_no_tree_is_judged_at_l0_without_a_catalog`): the first line of `--help` names the schema
/// command of a tool that has none.
const WITHOUT_TREE: [(&str, &str); 1] = [("helpNamesSchema", "L0.help-schema")];

/// Each seed of the fake tool's HTTP binding and the one check it fails.
const HTTP_SEEDS: [(&str, &str); 23] = [
    ("httpRefusalOk", "L0.outcome"),
    ("httpStaleStatus400", "L0.http-status"),
    ("httpTimeout504", "L0.http-status"),
    ("httpTextContentType", "L0.http-content-type"),
    ("httpNoAllow", "L0.http-method"),
    ("httpOptionsNoLink", "L1.http-method"),
    ("httpQueryLinkNext", "L1.http-method"),
    ("httpMediaIgnored", "L0.http-media-type"),
    ("httpQueryIgnored", "L0.http-query"),
    ("httpNoChallenge", "L0.http-authentication"),
    ("httpDiscoveryOpen", "L1.http-authentication"),
    ("httpEnumerableRoutes", "L0.http-authentication"),
    ("httpBareChallenge", "L0.http-authentication"),
    ("httpMissingChallengeError", "L0.http-authentication"),
    ("httpBodyBeforeLength", "L0.http-too-large"),
    ("httpNotObjectInvalid", "L0.http-body"),
    ("httpOrderSwapped", "L0.http-order"),
    ("httpEmptyBodyRefused", "L1.http-request"),
    ("httpOpenApiStale", "L1.http-openapi"),
    ("httpHeadRefused", "L1.http-openapi"),
    ("httpAccepted200", "L2.http-accepted"),
    ("httpSseId", "L2.http-sse"),
    ("generatorNot", "L1.generator-schemas"),
];

/// Each seed of the fake tool's MCP binding and the one check it fails.
const MCP_SEEDS: [(&str, &str); 15] = [
    ("mcpIsErrorFalse", "L0.outcome"),
    ("mcpToolsListOrder", "L1.mcp-tools-list"),
    ("mcpToolsListNoEnum", "L1.mcp-tools-list"),
    ("mcpTextDiffers", "L0.mcp-result"),
    ("mcpUnknownToolResult", "L1.mcp-unknown-tool"),
    ("mcpElicits", "L0.mcp-no-prompt"),
    ("mcpAnyVersion", "L0.mcp-revision"),
    ("mcpDiscoverNoHints", "L0.mcp-discover"),
    ("mcpInstructionsOld", "L1.mcp-discover"),
    ("mcpWrongToolRuns", "L1.mcp-resolution"),
    ("mcpProgressWithoutToken", "L2.mcp-progress"),
    ("mcpTaskUnknownInternal", "L2.mcp-tasks"),
    ("mcpListenOld", "L2.mcp-tasks"),
    ("workIdShared", "L2.mcp-tasks"),
    ("mcpSkillDigestStale", "L2.mcp-skills"),
];

/// Seeds of the core checks whose violation shows the same through the MCP driver.
const CORE_ON_MCP: [(&str, &str); 7] = [
    ("nullHint", "L0.no-null"),
    ("refusalWrites", "L0.refusal-effects"),
    ("schemaWrites", "L1.no-state"),
    ("dataBreaksSchema", "L1.output-data"),
    ("previewWrites", "L2.destructive-preview"),
    ("keyIgnored", "L2.idempotency-key"),
    ("readWrites", "L0.effects"),
];

/// Each seed of the parity checks, which makes the fake's MCP binding differ from its CLI, and the one check it fails.
const PARITY_SEEDS: [(&str, &str); 3] = [
    ("parityCatalogDiffers", "L1.parity-catalog"),
    ("parityAnswerDiffers", "L1.parity-answers"),
    ("parityKeyLeftOut", "L1.parity-catalog"),
];

/// Seeds of the core checks whose violation shows the same through the HTTP driver: the checks of the groups "All" run
/// unchanged on HTTP.
const CORE_ON_HTTP: [(&str, &str); 8] = [
    ("nullHint", "L0.no-null"),
    ("refusalWrites", "L0.refusal-effects"),
    ("schemaWrites", "L1.no-state"),
    ("dataBreaksSchema", "L1.output-data"),
    ("previewWrites", "L2.destructive-preview"),
    ("keyIgnored", "L2.idempotency-key"),
    ("streamNoEnd", "L2.stream"),
    ("readWrites", "L0.effects"),
];

/// A check a seed fails besides its owner, because both judge the same line: a wrong pointer on `MISSING_ARGUMENT` is the
/// subject of `L1.input-missing` (the refusal is at the argument) and of `L1.error-field` (the pointer names a declared
/// argument the document lacks); a batch element that is not an object answered at `""` is the subject of `L2.batch` (the
/// refusal is at the element) and of `L0.error-field` (the pointer names the document, not the element). A store that reserves
/// a key too late also runs a pair of `items.create` twice, which is `L2.idempotency-key`'s. A name the tool makes up is
/// the subject of `L1.input-missing` and of `L0.no-prompt`: the request without it is not refused.
const ALSO: [(&str, &str); 4] = [
    ("missingFieldWrong", "L1.input-missing"),
    ("nameDefaulted", "L0.no-prompt"),
    ("batchElementWhole", "L0.error-field"),
    ("pairRunsTwice", "L2.idempotency-key"),
];

/// The conforming fake on `binding`: every check of L2 passes, every check has its seed among `seeds`, and every check
/// `owned` names is in the report.
fn conforming(binding: &str, seeds: &[(&str, &str)], owned: &[(&str, &str)]) {
    let dir = scratch();
    let bin = seeded_fake(dir.path(), &[]);
    let output = check_deep_on(dir.path(), &bin, "L2", binding);
    assert_eq!(output.code, Some(0), "{}", output.stdout);
    let results = output.results();
    let blocking: Vec<_> = results
        .iter()
        .filter(|(_, _, result)| result != "pass")
        .collect();
    assert!(blocking.is_empty(), "{blocking:?}");
    // `L1.verb-shapes` is violated on a spec file (tests/suite/run.rs): the fake has no `search` and no transition
    for (id, _, _) in results.iter().filter(|(id, _, _)| id != "L1.verb-shapes") {
        assert!(
            seeds.iter().any(|(_, owner)| owner == id),
            "{id} has no seed on {binding}"
        );
    }
    for (_, id) in owned {
        assert!(
            results.iter().any(|(check, _, _)| check == id),
            "{id} is no check of the {binding} report"
        );
    }
}

/// Each of `seeds` on `binding`: the deep L2 run fails exactly the seed's check, every other MUST check passes or does
/// not apply. Linux plants one seed to a run. The macOS runners of CI take far longer over the same runs, so there a run
/// takes a group of seeds, and those of a group whose run fails other checks than theirs are planted again one by one.
fn each_seed(binding: &str, seeds: &[(&str, &str)]) {
    let groups = grouped(seeds, if cfg!(target_os = "macos") { 4 } else { 1 });
    let problems = Mutex::new(Vec::new());
    let next = Mutex::new(0usize);
    std::thread::scope(|scope| {
        for _ in 0..4 {
            scope.spawn(|| {
                loop {
                    let at = {
                        let mut next = next.lock().expect("the counter");
                        let at = *next;
                        *next += 1;
                        at
                    };
                    let Some(group) = groups.get(at) else {
                        break;
                    };
                    let mut found = planted(binding, group);
                    if group.len() > 1 && !found.is_empty() {
                        found = group
                            .iter()
                            .flat_map(|seed| planted(binding, &[*seed]))
                            .collect();
                    }
                    problems.lock().expect("the problems").append(&mut found);
                }
            });
        }
    });
    let problems = problems.into_inner().expect("the problems");
    assert!(problems.is_empty(), "\n{}", problems.join("\n"));
}

/// `seeds` in groups of at most `size`, no seed of a group failing the check of another. Neighbours, which touch one part of the tool,
/// go to different groups.
fn grouped<'a>(seeds: &[(&'a str, &'a str)], size: usize) -> Vec<Vec<(&'a str, &'a str)>> {
    let mut groups: Vec<Vec<(&str, &str)>> = vec![Vec::new(); seeds.len().div_ceil(size)];
    for (at, seed) in seeds.iter().enumerate() {
        let count = groups.len();
        let free = (0..count).map(|step| (at + step) % count).find(|&group| {
            let held = &groups[group];
            held.len() < size
                && held.iter().all(|other| {
                    other.1 != seed.1
                        && !ALSO.contains(&(other.0, seed.1))
                        && !ALSO.contains(&(seed.0, other.1))
                })
        });
        match free {
            Some(group) => groups[group].push(*seed),
            None => groups.push(vec![*seed]),
        }
    }
    groups
}

/// What is wrong with a deep L2 run of the fake with `group` planted: a check of theirs that does not fail, or another
/// MUST check that does.
fn planted(binding: &str, group: &[(&str, &str)]) -> Vec<String> {
    let names: Vec<&str> = group.iter().map(|(seed, _)| *seed).collect();
    let dir = scratch();
    let bin = seeded_fake(dir.path(), &names);
    let output = check_deep_on(dir.path(), &bin, "L2", binding);
    let results = output.results();
    let mut problems = Vec::new();
    for (seed, owner) in group {
        let own = results.iter().find(|(id, _, _)| id == owner);
        let own = own.map(|(_, _, result)| result.as_str());
        if own != Some("fail") {
            problems.push(format!("{seed} on {binding}: {owner} is {own:?}"));
        }
    }
    for (id, strength, result) in &results {
        let expected = group
            .iter()
            .any(|(seed, owner)| id == owner || ALSO.contains(&(*seed, id.as_str())));
        if !expected && strength == "MUST" && (result == "fail" || result == "unprovided") {
            problems.push(format!(
                "{} on {binding}: also {id} {result}: {}",
                names.join(", "),
                output.check(id)["reason"]
            ));
        }
    }
    problems
}

#[test]
fn the_conforming_fake_tool_passes_every_check_of_l2() {
    let all: Vec<(&str, &str)> = SEEDS.iter().chain(&WITHOUT_TREE).copied().collect();
    conforming("cli", &all, &SEEDS);
}

#[test]
fn the_conforming_fake_tool_passes_every_check_of_l2_on_http() {
    let all: Vec<(&str, &str)> = SEEDS.iter().chain(&HTTP_SEEDS).copied().collect();
    conforming("http", &all, &HTTP_SEEDS);
}

#[test]
fn the_conforming_fake_tool_passes_every_check_of_l2_on_mcp() {
    let all: Vec<(&str, &str)> = SEEDS.iter().chain(&MCP_SEEDS).copied().collect();
    conforming("mcp", &all, &MCP_SEEDS);
}

#[test]
fn the_conforming_fake_tool_has_parity_between_its_cli_and_each_server_binding() {
    conforming("cli,http", &PARITY_SEEDS, &PARITY_SEEDS);
    conforming("cli,mcp", &PARITY_SEEDS, &PARITY_SEEDS);
}

#[test]
fn every_seed_fails_exactly_its_own_check() {
    each_seed("cli", &SEEDS);
}

#[test]
fn every_http_seed_fails_exactly_its_own_check_on_http() {
    let seeds: Vec<(&str, &str)> = HTTP_SEEDS.iter().chain(&CORE_ON_HTTP).copied().collect();
    each_seed("http", &seeds);
}

#[test]
fn every_mcp_seed_fails_exactly_its_own_check_on_mcp() {
    let seeds: Vec<(&str, &str)> = MCP_SEEDS.iter().chain(&CORE_ON_MCP).copied().collect();
    each_seed("mcp", &seeds);
}

#[test]
fn every_parity_seed_fails_exactly_its_own_check() {
    each_seed("cli,mcp", &PARITY_SEEDS);
}

/// The root `--help` is held to 10,000 characters, counted as code points and not bytes (ATIP-0035 1.5): a tool that
/// declares 2.1 fails the level with one more, and a tool that declares 2.0 is only advised. Scenarios
/// checker.root-help.01 (at the limit), .02 (one over) and .03 (a tool of 2.0).
#[test]
fn the_root_help_is_held_to_10000_characters_and_a_tool_of_2_0_is_advised() {
    let cases: [(&[&str], &str, &str, i32); 3] = [
        (&["helpAtLimit"], "MUST", "pass", 0),
        (&["helpTooLong"], "MUST", "fail", 1),
        (&["helpTooLong", "declares20"], "SHOULD", "fail", 0),
    ];
    for (seeds, strength, result, code) in cases {
        let dir = scratch();
        let bin = seeded_fake(dir.path(), seeds);
        let output = check_deep_on(dir.path(), &bin, "L1", "cli");
        let check = output.check("L1.help-length");
        assert_eq!(check["strength"], strength, "{seeds:?}: {check}");
        assert_eq!(check["result"], result, "{seeds:?}: {check}");
        assert_eq!(output.code, Some(code), "{seeds:?}: {}", output.stdout);
        if result == "fail" {
            let reason = check["reason"].as_str().unwrap_or_default();
            assert!(reason.contains("10001 characters"), "{reason}");
            assert!(reason.contains("10000"), "{reason}");
            assert!(reason.contains("groups"), "{reason}");
        }
    }
}

/// Built-in `schema` examples may differ across bindings because each binding names operations and collections reachable
/// on that binding (ATIP-0025 1.1, issue #200), in the catalogs and in the answer of `schema` that shows its own
/// document; other fields of `schema` and `examples` of other operations still fail when they differ.
#[test]
fn schema_examples_may_differ_across_bindings_in_parity_catalog() {
    let failed = |seed: &str| -> Vec<String> {
        let dir = scratch();
        let bin = seeded_fake(dir.path(), &[seed]);
        let text = std::fs::read_to_string(fixture()).expect("the fixture");
        let mut listed: Value = serde_json::from_str(&text).expect("the fixture is JSON");
        listed["operations"]["schema"] =
            json!({"ok": [{"operation": "schema", "arguments": {"operation": "schema"}}]});
        let path = dir.path().join("fixture.json");
        std::fs::write(&path, listed.to_string()).expect("write the fixture");
        let output = check_deep_with(dir.path(), &bin, &path, "L1", "cli,mcp");
        output
            .results()
            .into_iter()
            .filter(|(_, _, result)| result == "fail")
            .map(|(id, _, _)| id)
            .collect()
    };
    assert_eq!(failed("paritySchemaExamplesDiffer"), Vec::<String>::new());
    assert_eq!(
        failed("paritySchemaSummaryDiffers"),
        vec!["L1.parity-catalog", "L1.parity-answers"]
    );
    assert_eq!(
        failed("parityNonSchemaExamplesDiffer"),
        vec!["L1.parity-catalog"]
    );
}

/// The document of any operation that `schema` answers with may differ between two bindings in what the catalogs may
/// (ATIP-0025 1.1, 2.1, issue #308): the `cli` of an argument, and over MCP a key the server gives or a digest it does not
/// show. Any other difference of the document still fails.
#[test]
fn the_document_schema_answers_with_may_differ_as_the_catalogs_may() {
    let failed = |seeds: &[&str], operations: &[&str]| -> Vec<String> {
        let dir = scratch();
        let bin = seeded_fake(dir.path(), seeds);
        let text = std::fs::read_to_string(fixture()).expect("the fixture");
        let mut listed: Value = serde_json::from_str(&text).expect("the fixture is JSON");
        let asked: Vec<Value> = operations
            .iter()
            .map(|id| json!({"operation": "schema", "arguments": {"operation": id}}))
            .collect();
        listed["operations"]["schema"] = json!({"ok": asked});
        let path = dir.path().join("fixture.json");
        std::fs::write(&path, listed.to_string()).expect("write the fixture");
        check_deep_with(dir.path(), &bin, &path, "L1", "cli,mcp")
            .results()
            .into_iter()
            .filter(|(_, _, result)| result == "fail")
            .map(|(id, _, _)| id)
            .collect()
    };
    let asked = ["items.list", "items.create", "items.prune"];
    let conforming: [&[&str]; 3] = [&[], &["fillsKeys"], &["remembers", "digestHidden"]];
    for seeds in conforming {
        assert_eq!(failed(seeds, &asked), Vec::<String>::new(), "{seeds:?}");
    }
    assert_eq!(
        failed(&["paritySchemaSummaryDiffers"], &["schema"]),
        vec!["L1.parity-catalog", "L1.parity-answers"]
    );
}

/// A commit whose effect is where no snapshot reaches may leave the plan of the same preview as it was: a comment posted to
/// a remote service. Its data then names what it made. `commitNoop` stands for that place, and alone it still fails.
#[test]
fn a_commit_that_names_what_it_made_may_answer_the_same_plan() {
    for binding in ["cli", "http", "mcp"] {
        let dir = scratch();
        let bin = seeded_fake(dir.path(), &["pruneReceipt", "commitNoop"]);
        let output = check_deep_on(dir.path(), &bin, "L2", binding);
        let commit = output.check("L2.destructive-commit");
        assert_eq!(commit["result"], "pass", "{binding}: {commit}");
    }
}

/// Over MCP the tree may leave out the entries of collections' operations, all of them (ATIP-0022 3.1). The conforming
/// fake does, and one that answers the whole tree passes too; every other leaving out is found. A root operation the
/// tree lacks is found where `tools/list` and the `expected` of a refusal name it.
#[test]
fn a_short_tree_on_mcp_or_with_groups_passes_and_every_other_leaving_out_is_found() {
    let cases: [(&[&str], &str, &[&str]); 9] = [
        (&[], "mcp", &[]),
        (&["mcpTreeWhole"], "mcp", &[]),
        (&["mcpTreePartial"], "mcp", &["L1.schema-answers"]),
        (
            &["mcpTreeRootLeftOut"],
            "mcp",
            &["L1.mcp-tools-list", "L1.unknown-operation"],
        ),
        (&[], "cli", &[]),
        (&[], "http", &[]),
        (&["treeUngrouped"], "cli", &[]),
        (
            &["treeUngrouped", "treeShort"],
            "cli",
            &["L1.schema-answers"],
        ),
        (
            &["treeUngrouped", "treeShort"],
            "http",
            &["L1.schema-answers"],
        ),
    ];
    for (seeds, binding, wanted) in cases {
        let dir = scratch();
        let bin = seeded_fake(dir.path(), seeds);
        let output = check_deep_on(dir.path(), &bin, "L1", binding);
        let mut failed: Vec<String> = output
            .results()
            .into_iter()
            .filter(|(_, strength, result)| {
                strength == "MUST" && (result == "fail" || result == "unprovided")
            })
            .map(|(id, _, _)| id)
            .collect();
        failed.sort();
        let why: Vec<String> = failed
            .iter()
            .map(|id| output.check(id).to_string())
            .collect();
        assert_eq!(
            failed,
            wanted,
            "{seeds:?} on {binding}:\n{}",
            why.join("\n")
        );
    }
}

/// A tool that remembers the plan it showed (`planMemory`, ATIP-0041 1.6) and declares `2.1` passes on every binding, and
/// each way it can get its memory wrong fails the check of that sentence.
#[test]
fn a_fake_tool_that_remembers_plans_passes_and_each_flaw_of_its_memory_is_found() {
    let failed = |seeds: &[&str], binding: &str| {
        let dir = scratch();
        let bin = seeded_fake(dir.path(), seeds);
        let output = check_deep_on(dir.path(), &bin, "L2", binding);
        let ids = output
            .results()
            .into_iter()
            .filter(|(_, strength, result)| {
                strength == "MUST" && (result == "fail" || result == "unprovided")
            })
            .map(|(id, _, _)| id)
            .collect::<Vec<_>>();
        // each of those checks whole, with what it found: an assertion on the ids alone does not say why
        let why = ids
            .iter()
            .map(|id| output.check(id).to_string())
            .collect::<Vec<_>>()
            .join("\n");
        (ids, why)
    };
    for binding in ["cli", "http", "mcp", "cli,http", "cli,mcp"] {
        let (ids, why) = failed(&["remembers"], binding);
        assert_eq!(ids, Vec::<String>::new(), "{binding}:\n{why}");
    }
    // an MCP server that knows the party may show it no digest (ATIP-0041 1.7)
    for binding in ["mcp", "cli,mcp"] {
        let (ids, why) = failed(&["remembers", "digestHidden"], binding);
        assert_eq!(ids, Vec::<String>::new(), "{binding}:\n{why}");
    }
    for (flaw, checks) in [
        // another party commits the plan it was never shown, and so changes what the first one's note is compared with
        (
            "noteShared",
            &["L2.destructive-stale", "L2.destructive-half"][..],
        ),
        ("noteKept", &["L2.destructive-half"][..]),
        ("noteUnchecked", &["L2.destructive-stale"][..]),
        ("digestInStep", &["L2.destructive-preview"][..]),
    ] {
        let (mut found, why) = failed(&["remembers", flaw], "cli");
        found.sort();
        let mut wanted = checks.to_vec();
        wanted.sort_unstable();
        assert_eq!(found, wanted, "{flaw}:\n{why}");
    }
}

/// A `TIMEOUT` is `503` of a tool that declares `2.1` and `504` of one that declares `2.0` (ATIP-0014 Table T3): a 2.0
/// tool that keeps `504` passes, and a 2.1 tool that still answers it is told once what to do, however many waits ran
/// out of time.
#[test]
fn a_timeout_answered_504_passes_at_2_0_and_is_said_once_at_2_1() {
    let run = |seed: &str| {
        let dir = scratch();
        let bin = seeded_fake(dir.path(), &[seed]);
        check_deep_on(dir.path(), &bin, "L2", "http")
    };
    let old = run("httpDeclares20");
    for id in ["L0.http-status", "L0.contract", "L1.http-openapi"] {
        assert_eq!(old.check(id)["result"], "pass", "{}", old.check(id));
    }
    let late = run("httpTimeout504").check("L0.http-status");
    let findings = late["findings"].as_array().expect("findings");
    assert_eq!(findings.len(), 1, "{late}");
    assert!(
        findings[0]["message"]
            .as_str()
            .is_some_and(|message| message.ends_with(atip::check::TIMEOUT_504_FIX)),
        "{late}"
    );
}

/// A tool may declare `2.1` with no operation that remembers a plan, for the keys its MCP server gives (ATIP-0043 1
/// step 9). A refused `schema` request follows the minor it declares (ATIP-0004 2.4), and one that does not is caught.
/// The HTTP checks refuse `schema` where the fixture names no probe.
#[test]
fn a_refused_schema_request_is_held_to_a_2_1_declared_without_plan_memory() {
    const REFUSALS: [&str; 3] = ["L0.http-media-type", "L0.http-query", "L0.http-body"];
    let judged = |seeds: &[&str]| {
        let dir = scratch();
        let bin = seeded_fake(dir.path(), seeds);
        let text = std::fs::read_to_string(fixture()).expect("the fixture of the fake tool");
        let mut made: Value = serde_json::from_str(&text).expect("a fixture is JSON");
        made.as_object_mut()
            .expect("a fixture is an object")
            .remove("probe");
        let path = dir.path().join("fixture.json");
        std::fs::write(&path, made.to_string()).expect("write the fixture");
        let output = check_deep_with(dir.path(), &bin, &path, "L2", "http");
        REFUSALS.map(|id| output.check(id)["result"].clone())
    };
    assert_eq!(judged(&["fillsKeys"]), ["pass"; 3]);
    assert_eq!(judged(&["fillsKeys", "schemaEarlierMinor"]), ["fail"; 3]);
}

/// The check `id` of a deep L2 CLI run of the fake with `seeds`, its fixture as `change` leaves it, and what the fake
/// kept beside its binary (`createRecorded`).
fn check_with(seeds: &[&str], change: impl FnOnce(&mut Value), id: &str) -> (Value, String) {
    check_on("cli", seeds, change, id)
}

/// [`check_with`] on `binding`.
fn check_on(
    binding: &str,
    seeds: &[&str],
    change: impl FnOnce(&mut Value),
    id: &str,
) -> (Value, String) {
    let dir = scratch();
    let bin = seeded_fake(dir.path(), seeds);
    let text = std::fs::read_to_string(fixture()).expect("the fixture of the fake tool");
    let mut made: Value = serde_json::from_str(&text).expect("a fixture is JSON");
    change(&mut made);
    let path = dir.path().join("fixture.json");
    std::fs::write(&path, made.to_string()).expect("write the fixture");
    let check = check_deep_with(dir.path(), &bin, &path, "L2", binding).check(id);
    let sent = std::fs::read_to_string(format!("{}.sent", bin.display())).unwrap_or_default();
    (check, sent)
}

/// The probes a check names as not sent.
fn skipped(check: &Value) -> Vec<String> {
    check["skipped"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|line| line.as_str().map(str::to_string))
        .collect()
}

/// A write is sent only as the fixture lists it: where the listed request breaks a constraint with a probed argument,
/// the declared example, which does not, is not sent, and the probe is named.
#[test]
fn a_write_is_never_sent_as_an_example_the_fixture_does_not_list() {
    let change = |made: &mut Value| {
        made["operations"]["items.create"] = json!({"ok": [{
            "operation": "items.create",
            "arguments": {"name": "gamma", "tag": ["red"], "note": "kept"}
        }]});
    };
    let (check, sent) = check_with(&["noteBarsSize", "createRecorded"], change, "L1.domains");
    assert!(sent.contains("gamma"), "{sent}");
    assert!(!sent.contains("unlisted"), "{sent}");
    assert_eq!(check["result"], "pass", "{check}");
    assert_eq!(
        skipped(&check),
        ["a value outside the domain:", "a bound of the domain:"].map(|what| format!(
            "{what} items.create size: every request with it breaks a constraint, the first items.create constraint 0"
        ))
    );
}

/// An open write is sent without a credential only as the fixture lists it (issue #277): with no listed request it is left
/// out and named, with one it is sent. The fake keeps `items.create` closed, so a run that sends it says so.
#[test]
fn an_open_write_is_sent_without_a_credential_only_as_the_fixture_lists_it() {
    let judged = |listed: bool| {
        let change = |made: &mut Value| {
            made["serve"]["http"]["open"]
                .as_array_mut()
                .expect("open")
                .push(json!("items.create"));
            if !listed {
                made["operations"]
                    .as_object_mut()
                    .expect("operations")
                    .remove("items.create");
            }
        };
        check_on("http", &[], change, "L0.http-authentication").0
    };
    let unlisted = judged(false);
    assert_eq!(unlisted["result"], "pass", "{unlisted}");
    assert_eq!(
        skipped(&unlisted),
        ["items.create: open: the fixture lists no request of this write"]
    );
    let listed = judged(true);
    assert_eq!(listed["result"], "fail", "{listed}");
    assert!(
        listed["findings"][0]["message"]
            .as_str()
            .is_some_and(|message| message.starts_with("items.create is open")),
        "{listed}"
    );
}

/// A `notRun` write with no `ok` request is unprovided: its declared example is not run (issue #277).
#[test]
fn a_not_run_write_with_no_ok_request_is_unprovided() {
    let change = |made: &mut Value| {
        made["notRun"]
            .as_array_mut()
            .expect("notRun")
            .push(json!("jobs.create"));
    };
    let (check, _) = check_with(&[], change, "L1.not-run");
    assert_eq!(check["result"], "unprovided", "{check}");
    assert_eq!(
        check["findings"][0]["message"],
        "jobs.create is notRun and has no ok request"
    );
}

/// A constraint on `commit` counts too when a probe is made: what a commit alone takes is not put into a preview.
#[test]
fn a_domain_probe_keeps_a_constraint_on_commit() {
    let (check, _) = check_with(&["reasonNeedsCommit"], |_| {}, "L1.domains");
    assert_eq!(check["result"], "pass", "{check}");
    assert_eq!(
        skipped(&check),
        [
            "a value outside the domain: items.prune reason: every request with it breaks a constraint, the first items.prune constraint 2"
        ]
    );
}

/// An argument may belong to one kind alone, forbidden with the others (ATIP-0023 1.1): its domain is probed in a request
/// that keeps the constraints, and where no request of the operation does, the probe is named and not sent.
#[test]
fn a_domain_is_probed_in_a_request_that_keeps_the_constraints() {
    let judged = |seeds: &[&str]| {
        let change = |made: &mut Value| {
            made["operations"]["items.check"]["ok"] =
                json!([{"operation": "items.check", "arguments": {"kind": "project"}}]);
        };
        let (check, _) = check_with(seeds, change, "L1.domains");
        (check["result"].clone(), skipped(&check))
    };
    assert_eq!(judged(&["kinds"]), (json!("pass"), vec![]));
    assert_eq!(judged(&["kinds", "kindsUnbounded"]).0, "fail");
    let (result, skipped) = judged(&["kinds", "kindsNoExample"]);
    assert_eq!(result, "pass", "{skipped:?}");
    assert_eq!(
        skipped,
        ["a value outside the domain:", "a bound of the domain:"].map(|what| format!(
            "{what} items.check revision: every request with it breaks a constraint, the first items.check constraint 2"
        ))
    );
}

/// A list that needs an argument is asked for with those of its `ok` requests: one item leaves nothing to page, a longer
/// list in any of them has to page, whatever `limit` the request gives, and with no `ok` request the fixture has to name
/// a paged one (ATIP-0028 1).
#[test]
fn a_list_that_needs_an_argument_is_paged_through_its_ok_requests() {
    let paging = |seeds: &[&str], ok: Value| {
        let change = |made: &mut Value| {
            // `beta` carries both tags, so that one of them lists two items
            made["setup"][1]["arguments"]["tag"] = json!(["blue", "red"]);
            made["operations"]["items.list"] = json!({"ok": ok});
        };
        check_with(seeds, change, "L1.paging").0
    };
    let list = |arguments: Value| json!({"operation": "items.list", "arguments": arguments});
    let one = list(json!({"tag": ["blue"]}));
    let check = paging(&["tagRequired"], json!([one]));
    assert_eq!(check["result"], "pass", "{check}");
    assert!(
        check["skipped"]
            .as_array()
            .is_some_and(|skipped| skipped.contains(&json!(
                "items.list: lists 1 item(s) in the fixture state, nothing to page"
            ))),
        "{check}"
    );
    let two = list(json!({"tag": ["red"], "limit": 1}));
    let check = paging(&["tagRequired", "noNextCursor"], json!([one, two]));
    assert_eq!(check["result"], "fail", "{check}");
    let check = paging(&["tagRequired"], json!([]));
    assert_eq!(check["result"], "unprovided", "{check}");
}

/// What is no `read` is asked for its page with the requests the fixture lists of it: a preview of one item leaves
/// nothing to page.
#[test]
fn a_destructive_operation_that_pages_is_asked_with_its_listed_preview() {
    let (check, _) = check_with(&["prunePages"], |_| {}, "L1.paging");
    assert_eq!(check["result"], "pass", "{check}");
    let nothing = "items.prune: lists 1 item(s) in the fixture state, nothing to page";
    assert!(
        skipped(&check).iter().any(|line| line == nothing),
        "{check}"
    );
}

/// On `2.1`, `meta.page.nextCursor` carries the next page alone (`ATIP-0028` 1.1, D78): omitting the next-page step in
/// `meta.next` passes `L1.paging` while still exercising page 2 and cursor binding; on `2.0`, omitting it fails.
#[test]
fn omitting_next_page_step_passes_on_2_1_and_fails_on_2_0() {
    let (pass_2_1, _) = check_with(&["omitPageNextStep"], |_| {}, "L1.paging");
    assert_eq!(pass_2_1["result"], "pass", "{pass_2_1}");

    let (binding_2_1, _) = check_with(
        &["omitPageNextStep", "cursorIgnoresArgs"],
        |_| {},
        "L1.paging",
    );
    assert_eq!(binding_2_1["result"], "fail", "{binding_2_1}");
    assert!(
        binding_2_1.to_string().contains("CURSOR_INVALID"),
        "{binding_2_1}"
    );

    let (fail_2_0, _) = check_with(&["declares20", "omitPageNextStep"], |_| {}, "L1.paging");
    assert_eq!(fail_2_0["result"], "fail", "{fail_2_0}");
    assert!(
        fail_2_0
            .to_string()
            .contains("page.next-cursor-without-step"),
        "{fail_2_0}"
    );
}

/// Notes under `.git/` lie in a repository (ATIP-0041 1.6). Where the fixture makes none, nothing can be remembered and
/// the probes of the memory are `unprovided`; where it makes one, the tool is held to what it remembers.
#[test]
fn notes_under_git_are_probed_where_the_fixture_makes_a_repository() {
    let judged = |seeds: &[&str], repository: bool| {
        let dir = scratch();
        let bin = seeded_fake(dir.path(), seeds);
        let text = std::fs::read_to_string(fixture()).expect("the fixture of the fake tool");
        let mut made: Value = serde_json::from_str(&text).expect("a fixture is JSON");
        if repository {
            made["prepare"] = json!([["mkdir", ".git"]]);
        }
        let path = dir.path().join("fixture.json");
        std::fs::write(&path, made.to_string()).expect("write the fixture");
        check_deep_with(dir.path(), &bin, &path, "L2", "cli")
            .results()
            .into_iter()
            .filter(|(_, strength, result)| {
                strength == "MUST" && (result == "fail" || result == "unprovided")
            })
            .map(|(id, _, result)| format!("{id} {result}"))
            .collect::<Vec<_>>()
    };
    let notes = ["remembers", "notesUnderGit"];
    assert_eq!(judged(&notes, false), ["L2.destructive-half unprovided"]);
    assert_eq!(judged(&notes, true), Vec::<String>::new());
    assert_eq!(
        judged(&["remembers", "notesUnderGit", "digestInStep"], true),
        ["L2.destructive-preview fail"]
    );
}

/// A tool that answers no tree is an L0 tool: the L0 halves that need no catalog judge it (approaches/checker.md 6).
#[test]
fn a_tool_that_serves_no_tree_is_judged_at_l0_without_a_catalog() {
    let judged = |seeds: &[&str]| {
        let dir = scratch();
        let bin = seeded_fake(dir.path(), seeds);
        let output = check_deep_on(dir.path(), &bin, "L0", "cli");
        output
            .results()
            .into_iter()
            .filter(|(_, strength, result)| strength == "MUST" && result != "pass")
            .map(|(id, _, result)| format!("{id} {result}"))
            .collect::<Vec<_>>()
    };
    // the registry is the tree's to answer: nothing else is held against a conforming tool without one
    let unprovided = ["L0.error-class unprovided", "L0.registry unprovided"];
    assert_eq!(judged(&["noTree"]), unprovided);
    let mut failing = judged(&["noTree", "statusNoOperation"]);
    failing.sort();
    assert_eq!(failing, ["L0.answers fail", unprovided[0], unprovided[1]]);
    for (seed, owner) in WITHOUT_TREE {
        let mut failing = judged(&["noTree", seed]);
        failing.sort();
        let owned = format!("{owner} fail");
        assert_eq!(failing, [unprovided[0], &owned, unprovided[1]]);
    }
}
