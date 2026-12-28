//! The rules of the error and warning registries (ATIP-0002, ATIP-0003).

use std::collections::BTreeSet;

use crate::catalog::{Catalog, implied_codes};
use crate::check::bad;
use crate::check::json::{list, text};
use crate::condition::{Condition, core_code};

const REGISTRY_TWICE: &str = "registry.code-twice";
const REGISTRY_RETIRED: &str = "registry.code-of-atip1";
const REGISTRY_CORE: &str = "registry.core-code-fixed";
const REGISTRY_GRAMMAR: &str = "registry.code-grammar";
const REGISTRY_REFUSED: &str = "registry.refused-differs-from-condition";
const REGISTRY_RETRYABLE: &str = "registry.retryable-differs-from-condition";
const REGISTRY_VERDICT: &str = "registry.verdict";
const REGISTRY_REASON: &str = "registry.reason-twice";
const REGISTRY_MISSING: &str = "registry.core-code-missing";
const WARNING_TWICE: &str = "registry.warning-twice";
const REGISTRY_MEANING: &str = "registry.meaning-differs";

const ALWAYS_CODES: [&str; 6] = [
    "INPUT_INVALID",
    "INPUT_TOO_LARGE",
    "OPERATION_NOT_FOUND",
    "OPERATION_REQUIRED",
    "AUTHENTICATION_REQUIRED",
    "INTERNAL",
];

/// The code names of atip/1 that atip/2 no longer has.
const RETIRED_CODES: [&str; 4] = [
    "USAGE",
    "UNKNOWN_COMMAND",
    "COMMAND_REQUIRED",
    "OPERATION_REUSED",
];

/// The codes an operation document must leave implied and the registry must hold, for the features the catalog offers.
fn required_codes(catalog: &Catalog) -> Vec<&'static str> {
    let mut codes: Vec<&'static str> = ALWAYS_CODES.to_vec();
    for operation in catalog.operations.values() {
        for code in implied_codes(operation, &catalog.full_arguments(operation)) {
            if code != "INPUT_CONFLICT" && code != "BATCH_INCOMPLETE" && !codes.contains(&code) {
                codes.push(code);
            }
        }
    }
    if catalog
        .operations
        .values()
        .any(|operation| operation["input"]["batch"] == true)
        && !codes.contains(&"BATCH_INCOMPLETE")
    {
        codes.push("BATCH_INCOMPLETE");
    }
    codes
}

/// ATIP-0002 7 rule 13 and the presence of the core codes: the error and warning registries.
pub(crate) fn registry_problems(catalog: &Catalog, out: &mut Vec<String>) {
    let mut seen: BTreeSet<String> = BTreeSet::new();
    for entry in &catalog.errors {
        let code = text(&entry["code"]).into_owned();
        if seen.contains(&code) {
            out.push(bad(
                REGISTRY_TWICE,
                format!("registry: {code} appears twice (ATIP-0002 7 rule 13)"),
            ));
        }
        seen.insert(code.clone());
        if RETIRED_CODES.contains(&code.as_str()) {
            out.push(bad(
                REGISTRY_RETIRED,
                format!(
                    "registry: {code} is a code name of atip/1 and no atip/2 code (ATIP-0002 4)"
                ),
            ));
        }
        if let Some(core) = core_code(&code) {
            if entry["refused"] != core.refused || entry["retryable"] != core.retryable {
                out.push(bad(
                    REGISTRY_CORE,
                    format!(
                        "registry: {code} is registered refused {}, retryable {}; the core code is refused {}, retryable {} (ATIP-0002 7 rule 13)",
                        text(&entry["refused"]),
                        text(&entry["retryable"]),
                        core.refused,
                        core.retryable
                    ),
                ));
            }
            if entry["verdict"] == true && core.code != "UNVERIFIABLE" {
                out.push(bad(
                    REGISTRY_VERDICT,
                    format!("registry: {code} is no verdict"),
                ));
            }
        } else {
            match Condition::of_code(&code) {
                None => out.push(bad(REGISTRY_GRAMMAR, format!("registry: code {code} is neither a core code nor <SUBJECT>_<CONDITION> (ATIP-0002 7 rule 13)"))),
                Some((_, condition)) => {
                    if code.len() > 63 {
                        out.push(bad(REGISTRY_GRAMMAR, format!("registry: {code} is over 63 characters")));
                    }
                    let refused = condition.refused();
                    if entry["refused"] != refused {
                        out.push(bad(
                            REGISTRY_REFUSED,
                            format!(
                                "registry: {code} is registered refused {}, but its condition {} fixes {refused} (ATIP-0002 7 rule 13)",
                                text(&entry["refused"]),
                                condition.suffix()
                            ),
                        ));
                    }
                    let fixed = condition.retryable();
                    if refused && entry["retryable"] != fixed {
                        out.push(bad(
                            REGISTRY_RETRYABLE,
                            format!(
                                "registry: {code} is registered retryable {}, but its condition {} fixes {fixed} (ATIP-0002 7 rule 13)",
                                text(&entry["retryable"]),
                                condition.suffix()
                            ),
                        ));
                    }
                    if entry["verdict"] == true && condition != Condition::Failed {
                        out.push(bad(REGISTRY_VERDICT, format!("registry: {code} has verdict true and is not a FAILED code (ATIP-0002 5.1)")));
                    }
                }
            }
        }
        let reasons: Vec<String> = list(&entry["reasons"])
            .iter()
            .map(|reason| {
                if reason.is_object() {
                    text(&reason["reason"]).into_owned()
                } else {
                    String::new()
                }
            })
            .collect();
        let distinct: BTreeSet<&String> = reasons.iter().collect();
        if distinct.len() != reasons.len() {
            out.push(bad(
                REGISTRY_REASON,
                format!("registry: a reason appears twice under {code} (ATIP-0002 7 rule 13)"),
            ));
        }
    }
    for code in required_codes(catalog) {
        if !seen.contains(code) {
            out.push(bad(
                REGISTRY_MISSING,
                format!("registry: the core code {code} is not registered"),
            ));
        }
    }
    let warnings: Vec<String> = catalog
        .warnings
        .iter()
        .map(|warning| text(&warning["code"]).into_owned())
        .collect();
    let distinct: BTreeSet<&String> = warnings.iter().collect();
    if distinct.len() != warnings.len() {
        out.push(bad(
            WARNING_TWICE,
            "warnings: a code appears twice (ATIP-0002 7 rule 13)",
        ));
    }
    if catalog.warnings.iter().any(|warning| {
        catalog
            .errors
            .iter()
            .any(|entry| entry["code"] == warning["code"] && entry["meaning"] != warning["meaning"])
    }) {
        out.push(bad(
            REGISTRY_MEANING,
            "registry: a code of both registries has one meaning (ATIP-0022 1.4)",
        ));
    }
}
