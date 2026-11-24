//! Checks on the golden files themselves: rule coverage, ported-section pruning and the
//! hand-written expectations.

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

/// The part of `golden` whose paths match a ported pattern; `Null` when nothing does.
pub fn prune_to_ported(golden: &Value, ported: &Rules) -> Value {
    prune(golden, ported, &mut Vec::new()).unwrap_or(Value::Null)
}

fn prune(value: &Value, ported: &Rules, path: &mut Vec<String>) -> Option<Value> {
    let joined = path.join(".");
    if !path.is_empty() && ported.lookup(&joined).is_some() {
        return Some(value.clone());
    }
    match value {
        Value::Object(map) if !map.is_empty() => {
            let kept: serde_json::Map<_, _> = map
                .iter()
                .filter_map(|(key, child)| {
                    path.push(key.clone());
                    let kept = prune(child, ported, path);
                    path.pop();
                    kept.map(|child| (key.clone(), child))
                })
                .collect();
            (!kept.is_empty()).then_some(Value::Object(kept))
        }
        Value::Array(items) if !items.is_empty() => {
            let last = path.last_mut().expect("arrays sit below a key");
            last.push_str("[]");
            let kept: Vec<Value> = items
                .iter()
                .filter_map(|i| prune(i, ported, path))
                .collect();
            let last = path.last_mut().expect("path is not empty");
            last.truncate(last.len() - 2);
            (!kept.is_empty()).then_some(Value::Array(kept))
        }
        _ => (!path.is_empty() && ported.has_rule_below(&joined)).then(|| value.clone()),
    }
}

/// Check a hand-written golden's `expected` and `expected_contains` against the Rust report.
///
/// Only pointers that start with one of `ported_prefixes` are checked. Returns the failures.
pub fn check_expectations(golden: &Value, rust: &Value, ported_prefixes: &[&str]) -> Vec<String> {
    let ported = |pointer: &str| {
        ported_prefixes
            .iter()
            .any(|prefix| pointer.starts_with(prefix))
    };
    let mut failures = Vec::new();
    if let Some(expected) = golden["expected"].as_object() {
        for (pointer, want) in expected.iter().filter(|(pointer, _)| ported(pointer)) {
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
        if !ported(pointer) {
            continue;
        }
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
