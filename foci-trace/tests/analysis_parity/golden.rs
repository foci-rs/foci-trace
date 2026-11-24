//! Checks on the golden files themselves: rule coverage and the hand-written expectations.

use serde_json::Value;

use crate::compare::Rules;

/// Paths of golden fields that no rule accounts for.
///
/// A field is accounted for by a rule on its own path, or, when it is null or an empty container,
/// by a rule on the elements below it (an empty container has no leaf of its own).
pub fn unruled_paths(golden: &Value, rules: &Rules) -> Vec<String> {
    let mut out = Vec::new();
    collect_unruled(golden, rules, &mut Vec::new(), &mut out);
    out
}

fn collect_unruled(value: &Value, rules: &Rules, path: &mut Vec<String>, out: &mut Vec<String>) {
    let joined = path.join(".");
    if !path.is_empty() && rules.lookup(&joined).is_some() {
        return;
    }
    match value {
        Value::Object(map) if !map.is_empty() => {
            for (key, child) in map {
                path.push(key.clone());
                collect_unruled(child, rules, path, out);
                path.pop();
            }
        }
        Value::Array(items) if !items.is_empty() => {
            let last = path.last_mut().expect("arrays sit below a key");
            last.push_str("[]");
            for item in items {
                collect_unruled(item, rules, path, out);
            }
            let last = path.last_mut().expect("path is not empty");
            last.truncate(last.len() - 2);
        }
        _ if !path.is_empty() && rules.has_rule_below(&joined) => {}
        _ => out.push(joined),
    }
}

/// Check a hand-written golden's `expected` and `expected_contains` against the Rust report.
///
/// Returns the failures.
pub fn check_expectations(golden: &Value, rust: &Value) -> Vec<String> {
    let mut failures = Vec::new();
    if let Some(expected) = golden["expected"].as_object() {
        for (pointer, want) in expected.iter() {
            match rust.pointer(pointer) {
                Some(got) if got == want => {}
                got => failures.push(format!("{pointer}: expected {want}, rust has {got:?}")),
            }
        }
    }
    for entry in golden["expected_contains"].as_array().into_iter().flatten() {
        let pointer = entry["pointer"]
            .as_str()
            .expect("expected_contains pointer");
        let needle = entry["substring"]
            .as_str()
            .expect("expected_contains substring");
        let found = rust
            .pointer(pointer)
            .and_then(Value::as_array)
            .is_some_and(|items| {
                items
                    .iter()
                    .any(|item| item.as_str().is_some_and(|text| text.contains(needle)))
            });
        if !found {
            failures.push(format!("{pointer}: no entry contains {needle:?}"));
        }
    }
    failures
}
