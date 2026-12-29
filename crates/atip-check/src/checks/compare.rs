//! Comparing two JSON documents leaf by leaf, for the checks that hold two answers to one request equal (parity across
//! bindings, the two MCP eras): where they differ, as JSON Pointers, and the differences left once the places that vary
//! between two runs of the same request are set aside.

use serde_json::Value;

/// The JSON Pointers at which `a` and `b` differ: a member only one has, an array of another length, or another scalar.
pub fn differences(a: &Value, b: &Value) -> Vec<String> {
    let mut out = Vec::new();
    walk(a, b, &mut String::new(), &mut out);
    out
}

/// A member name as a JSON Pointer token (RFC 6901: `~` is `~0`, `/` is `~1`).
fn token(name: &str) -> String {
    name.replace('~', "~0").replace('/', "~1")
}

fn walk(a: &Value, b: &Value, at: &mut String, out: &mut Vec<String>) {
    match (a, b) {
        (Value::Object(left), Value::Object(right)) => {
            for (name, value) in left {
                let len = at.len();
                at.push('/');
                at.push_str(&token(name));
                match right.get(name) {
                    Some(other) => walk(value, other, at, out),
                    None => out.push(at.clone()),
                }
                at.truncate(len);
            }
            for name in right.keys().filter(|name| !left.contains_key(*name)) {
                out.push(format!("{at}/{}", token(name)));
            }
        }
        (Value::Array(left), Value::Array(right)) if left.len() == right.len() => {
            for (index, (value, other)) in left.iter().zip(right).enumerate() {
                let len = at.len();
                at.push_str(&format!("/{index}"));
                walk(value, other, at, out);
                at.truncate(len);
            }
        }
        _ if a == b => {}
        _ => out.push(at.clone()),
    }
}

/// The differences of `a` and `b` outside `varying`: a pointer in `varying`, or under one, is a place two runs of the
/// same request answer differently, so it says nothing of the two answers.
pub fn beyond(a: &Value, b: &Value, varying: &[String]) -> Vec<String> {
    differences(a, b)
        .into_iter()
        .filter(|at| {
            !varying
                .iter()
                .any(|place| at == place || at.starts_with(&format!("{place}/")))
        })
        .collect()
}

/// `pointer` with its value in `a` and in `b`, for a finding.
pub fn show(a: &Value, b: &Value, pointer: &str) -> String {
    let value = |document: &Value| {
        document
            .pointer(pointer)
            .map_or_else(|| "absent".to_string(), Value::to_string)
    };
    let shown = if pointer.is_empty() {
        "the document"
    } else {
        pointer
    };
    format!("{shown}: {} and {}", value(a), value(b))
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::{beyond, differences, show};

    #[test]
    fn two_documents_differ_where_a_leaf_or_a_member_differs() {
        let a = json!({"ok": true, "data": {"id": 1, "tags": ["a"], "only": 1}});
        let b = json!({"ok": true, "data": {"id": 2, "tags": ["a", "b"], "more": 2}});
        let mut found = differences(&a, &b);
        found.sort();
        assert_eq!(
            found,
            ["/data/id", "/data/more", "/data/only", "/data/tags"]
        );
        assert!(differences(&a, &a).is_empty());
        let mut left = beyond(&a, &b, &["/data/id".to_string(), "/data/tags".to_string()]);
        left.sort();
        assert_eq!(left, ["/data/more", "/data/only"]);
        assert_eq!(show(&a, &b, "/data/id"), "/data/id: 1 and 2");
        assert_eq!(differences(&json!(1), &json!(2)), [""]);
    }

    #[test]
    fn deeply_nested_objects_are_compared_in_linear_time() {
        let mut left = json!("a");
        let mut right = json!("b");
        for _ in 0..40 {
            left = json!({"nested": left});
            right = json!({"nested": right});
        }
        let expected = "/nested".repeat(40);
        assert_eq!(differences(&left, &right), [expected]);
    }
}
