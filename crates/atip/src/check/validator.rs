//! The validators the rules compile, cached as `scripts/check.ts` caches them: a bare value schema (an argument's
//! element, a derived `Input`) and a named schema of an operation's `schemas` answer (ATIP-0022 7 rule 2), whose
//! `#/schemas/X` references resolve in the answer and whose `https://atip.chorok.dev/2/…` references in the contract.

use std::cmp::Reverse;
use std::collections::HashMap;
use std::sync::{Arc, LazyLock, Mutex, PoisonError};

use jsonschema::{Validator, error::ValidationErrorKind};
use serde_json::{Map, Value};

use super::json::escape_pointer;
use crate::bundle::ContractRef;
use crate::catalog::walk_schemas_mut;
use crate::schema::{compile, problems_of};

type Cache = Mutex<HashMap<String, Result<Arc<Validator>, String>>>;

static CACHE: LazyLock<Cache> = LazyLock::new(|| Mutex::new(HashMap::new()));

/// The validator `build` makes for `key`, compiled once.
fn cached(
    key: String,
    build: impl FnOnce() -> Result<Value, String>,
) -> Result<Arc<Validator>, String> {
    if let Some(hit) = CACHE
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .get(&key)
    {
        return hit.clone();
    }
    let made = build().and_then(|schema| compile(&schema)).map(Arc::new);
    CACHE
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .insert(key, made.clone());
    made
}

/// The longest problem text in characters: a schema's message quotes the instance, which may be a whole document.
const MAX_PROBLEM: usize = 200;

/// The deepest problems first (under a union the shallow ones only say that no branch matched), two at most.
pub(crate) fn describe(mut problems: Vec<String>) -> Option<String> {
    if problems.is_empty() {
        return None;
    }
    let depth = |problem: &String| {
        problem
            .split(' ')
            .next()
            .map_or(0, |at| at.matches('/').count())
    };
    problems.sort_by_key(|problem| Reverse(depth(problem)));
    problems.truncate(2);
    let shortened: Vec<String> = problems
        .into_iter()
        .map(|problem| match problem.char_indices().nth(MAX_PROBLEM) {
            Some((at, _)) => format!("{}…", &problem[..at]),
            None => problem,
        })
        .collect();
    Some(shortened.join("; "))
}

/// Why `schema` (without references of its own) rejects `value`, or `None` when it accepts it. A schema that does not
/// compile rejects everything, with the reason.
pub(crate) fn rejection(schema: &Value, value: &Value) -> Option<String> {
    match cached(format!("value\u{0}{schema}"), || Ok(schema.clone())) {
        Ok(validator) => describe(problems_of(&validator, value)),
        Err(error) => Some(format!("the schema does not compile: {error}")),
    }
}

/// The class of a failure of a derived `Input`, in the order ATIP-0024 1.1 step 2 (e) reports them.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum Class {
    /// A required argument is absent; the pointer names it.
    Missing,
    /// A key is no argument; the pointer names the object that holds it.
    Unknown,
    /// A value breaks its schema.
    Value,
}

/// The first failure of the derived `Input` `schema` for `value`: missing arguments, then unknown keys, then values, the
/// deepest first within a class; with its pointer and what is wrong. `None` when `value` conforms.
pub(crate) fn input_issue(schema: &Value, value: &Value) -> Option<(Class, String, String)> {
    let validator = match cached(format!("value\u{0}{schema}"), || Ok(schema.clone())) {
        Ok(validator) => validator,
        Err(error) => {
            return Some((
                Class::Value,
                String::new(),
                format!("the schema does not compile: {error}"),
            ));
        }
    };
    let mut issues: Vec<(Class, String, String)> = Vec::new();
    for error in validator.iter_errors(value) {
        let at = error.instance_path().to_string();
        match error.kind() {
            ValidationErrorKind::Required { property } => {
                let name = property
                    .as_str()
                    .map_or_else(|| property.to_string(), str::to_string);
                issues.push((
                    Class::Missing,
                    format!("{at}/{}", escape_pointer(&name)),
                    "is required".to_string(),
                ));
            }
            ValidationErrorKind::AdditionalProperties { unexpected } => {
                for key in unexpected {
                    issues.push((
                        Class::Unknown,
                        at.clone(),
                        format!("has the unknown key {key:?}"),
                    ));
                }
            }
            _ => issues.push((Class::Value, at, error.to_string())),
        }
    }
    let depth = |at: &str| at.matches('/').count();
    issues.sort_by(|a, b| a.0.cmp(&b.0).then_with(|| depth(&b.1).cmp(&depth(&a.1))));
    issues.into_iter().next().map(|(class, at, message)| {
        let message = match message.char_indices().nth(MAX_PROBLEM) {
            Some((cut, _)) => format!("{}…", &message[..cut]),
            None => message,
        };
        (class, at, message)
    })
}

/// Whether `reference` is a reference into the contract's schemas, `https://atip.chorok.dev/2/<stem>.schema.json` with
/// an optional `#/$defs/<Name>`.
fn is_contract_ref(reference: &str) -> bool {
    ContractRef::published(reference).is_some()
}

/// `schema` with every `#/schemas/X` reference pointing at `#/$defs/S__X`; a reference that names no schema of `schemas`
/// and no schema of the contract is an error.
fn rewritten(schema: &Value, schemas: &Map<String, Value>) -> Result<Value, String> {
    let mut copy = schema.clone();
    let mut failure = None;
    walk_schemas_mut(&mut copy, &mut |node| {
        // The profile of the checker (scripts/check.ts reads schemas with zod): no conditional schemas. Draft 2020-12
        // allows them, so this is stricter than ATIP-0022 6.1.
        if ["if", "then", "else"]
            .iter()
            .any(|keyword| node.contains_key(*keyword))
        {
            failure.get_or_insert_with(|| {
                "Conditional schemas (if/then/else) are not supported".to_string()
            });
        }
        let Some(Value::String(reference)) = node.get("$ref") else {
            return;
        };
        if let Some(name) = reference
            .strip_prefix("#/schemas/")
            .filter(|name| !name.contains('/'))
        {
            if schemas.contains_key(name) {
                let target = format!("#/$defs/S__{name}");
                node.insert("$ref".to_string(), Value::String(target));
            } else {
                failure.get_or_insert_with(|| format!("can't resolve reference {reference}"));
            }
        } else if !is_contract_ref(reference) {
            failure.get_or_insert_with(|| format!("can't resolve reference {reference}"));
        }
    });
    failure.map_or(Ok(copy), Err)
}

/// The validator of the named schema `name` of an operation's `schemas` answer.
pub(crate) fn user_validator(
    schemas: &Map<String, Value>,
    name: &str,
) -> Result<Arc<Validator>, String> {
    let key = format!(
        "user\u{0}{name}\u{0}{}",
        serde_json::to_string(schemas).unwrap_or_default()
    );
    cached(key, || {
        let mut defs = Map::new();
        for (each, schema) in schemas {
            defs.insert(format!("S__{each}"), rewritten(schema, schemas)?);
        }
        if !schemas.contains_key(name) {
            return Err(format!("can't resolve reference #/schemas/{name}"));
        }
        let mut root = Map::new();
        root.insert(
            "$ref".to_string(),
            Value::String(format!("#/$defs/S__{name}")),
        );
        root.insert("$defs".to_string(), Value::Object(defs));
        Ok(Value::Object(root))
    })
}

/// Why the named schema `name` of `schemas` rejects `value`, or `None` when it accepts it.
pub(crate) fn named_rejection(
    schemas: &Map<String, Value>,
    name: &str,
    value: &Value,
) -> Option<String> {
    match user_validator(schemas, name) {
        Ok(validator) => describe(problems_of(&validator, value)),
        Err(error) => Some(error),
    }
}
