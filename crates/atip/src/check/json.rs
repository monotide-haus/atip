//! Small helpers over `serde_json::Value` that carry the semantics of the JavaScript `scripts/check.ts` was written in:
//! an absent member and `null`, `String(x)`, equality of documents independent of member order.

use std::borrow::Cow;

use serde_json::Value;

/// The items of an array, none for any other value.
pub(crate) fn list(value: &Value) -> &[Value] {
    match value {
        Value::Array(items) => items,
        _ => &[],
    }
}

/// `String(value)`: a string as it is, any other value as its JSON text.
pub(crate) fn text(value: &Value) -> Cow<'_, str> {
    match value {
        Value::String(text) => Cow::Borrowed(text),
        other => Cow::Owned(other.to_string()),
    }
}

/// The items of an array as text.
pub(crate) fn texts(value: &Value) -> Vec<String> {
    list(value)
        .iter()
        .map(|item| text(item).into_owned())
        .collect()
}

/// Whether a member is present, whatever its value (`Object.hasOwn`).
pub(crate) fn has(value: &Value, name: &str) -> bool {
    value.get(name).is_some()
}

/// Whether two documents are equal, independent of member order and of how a number is written (`1` and `1.0`).
pub(crate) fn same(a: &Value, b: &Value) -> bool {
    match (a, b) {
        (Value::Number(x), Value::Number(y)) => x == y || x.as_f64() == y.as_f64(),
        (Value::Array(x), Value::Array(y)) => {
            x.len() == y.len() && x.iter().zip(y).all(|(x, y)| same(x, y))
        }
        (Value::Object(x), Value::Object(y)) => {
            x.len() == y.len()
                && x.iter()
                    .all(|(name, x)| y.get(name).is_some_and(|y| same(x, y)))
        }
        _ => a == b,
    }
}

/// The object `value` holds without the members `names`.
pub(crate) fn omit(value: &Value, names: &[&str]) -> Value {
    match value {
        Value::Object(members) => Value::Object(
            members
                .iter()
                .filter(|(name, _)| !names.contains(&name.as_str()))
                .map(|(name, member)| (name.clone(), member.clone()))
                .collect(),
        ),
        other => other.clone(),
    }
}

/// Whether a document's text holds no white space outside strings (every document of the contract is compact).
pub(crate) fn is_compact(text: &str) -> bool {
    let mut in_string = false;
    let mut chars = text.chars();
    while let Some(c) = chars.next() {
        if in_string {
            match c {
                '\\' => {
                    chars.next();
                }
                '"' => in_string = false,
                _ => {}
            }
        } else if c == '"' {
            in_string = true;
        } else if matches!(c, ' ' | '\n' | '\t' | '\r') {
            return false;
        }
    }
    true
}

/// The tokens of an RFC 6901 pointer, unescaped. A pointer that is not `""` loses its first character, as every reading of
/// one in the checker does; the schemas hold the form of a pointer.
pub(crate) fn pointer_tokens(pointer: &str) -> Vec<String> {
    let mut chars = pointer.chars();
    if chars.next().is_none() {
        return Vec::new();
    }
    chars
        .as_str()
        .split('/')
        .map(|token| token.replace("~1", "/").replace("~0", "~"))
        .collect()
}

/// One token of an RFC 6901 pointer, escaped.
pub(crate) fn escape_pointer(token: &str) -> String {
    token.replace('~', "~0").replace('/', "~1")
}

/// The value an RFC 6901 pointer names in `document`.
pub(crate) fn pointer_get<'v>(document: &'v Value, pointer: &str) -> Option<&'v Value> {
    let mut current = document;
    for token in pointer_tokens(pointer) {
        current = match current {
            Value::Array(items) if is_index(&token) => items.get(token.parse::<usize>().ok()?)?,
            Value::Object(members) => members.get(&token)?,
            _ => return None,
        };
    }
    Some(current)
}

fn is_index(token: &str) -> bool {
    token == "0"
        || (!token.starts_with('0')
            && !token.is_empty()
            && token.bytes().all(|b| b.is_ascii_digit()))
}

/// Whether `doc` gives the argument `name` (ATIP-0023 1.1): present, with a value other than its default. `arguments`
/// are the declarations; an undeclared argument has no default.
pub(crate) fn given(arguments: &[Value], doc: &Value, name: &str) -> bool {
    doc.get(name).is_some_and(|value| {
        !arguments
            .iter()
            .find(|argument| argument["name"].as_str() == Some(name))
            .is_some_and(|argument| crate::catalog::is_default(argument, value))
    })
}

/// `[A-Za-z_][A-Za-z0-9_]*`.
pub(crate) fn is_identifier(word: &str) -> bool {
    let mut chars = word.chars();
    chars
        .next()
        .is_some_and(|c| c.is_ascii_alphabetic() || c == '_')
        && chars.all(|c| c.is_ascii_alphanumeric() || c == '_')
}
