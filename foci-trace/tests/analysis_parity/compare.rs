//! Rule-driven comparison of a Python golden against the Rust report in the Python shape.

use std::collections::BTreeSet;

use serde_json::Value;

/// How one golden field is compared.
#[derive(Debug, Clone, PartialEq)]
pub enum Rule {
    /// JSON equality.
    Exact,
    /// `|rust - python| <= max(abs_floor, 0.001 * |python|)`, Python as the reference.
    Tolerance {
        /// Absolute floor in the field's unit.
        abs_floor: f64,
    },
    /// Not compared.
    Excluded {
        /// Why the field is not compared.
        reason: String,
    },
    /// Container row: the elements carry their own rules.
    Structure,
}

/// The rule table keyed by dotted path patterns.
#[derive(Debug, Clone, Default)]
pub struct Rules {
    entries: Vec<(String, Rule)>,
}

/// One difference between the golden and the Rust value.
#[derive(Debug, Clone, PartialEq)]
pub struct Mismatch {
    /// Normalized path of the field (`[]` for list elements).
    pub path: String,
    /// What differs.
    pub detail: String,
    /// The Rust value at the field (`Null` when the key is missing on the Rust side).
    pub rust: Value,
}

/// Relative tolerance applied on top of the absolute floor.
const RELATIVE_TOLERANCE: f64 = 0.001;

impl Rules {
    /// Parse a `rules.toml` document of `[[rule]]` tables.
    ///
    /// # Panics
    ///
    /// Panics on a malformed table, which is a defect of the committed corpus.
    pub fn load(text: &str) -> Self {
        let document: toml::Table = text.parse().expect("rules.toml parses");
        let rows = document["rule"]
            .as_array()
            .expect("rules.toml has [[rule]] tables");
        let entries = rows
            .iter()
            .map(|row| {
                let path = row["path"].as_str().expect("rule path").to_string();
                let rule = match row["kind"].as_str().expect("rule kind") {
                    "exact" => Rule::Exact,
                    "structure" => Rule::Structure,
                    "tolerance" => Rule::Tolerance {
                        abs_floor: row["abs_floor"].as_float().expect("tolerance abs_floor"),
                    },
                    "excluded" => Rule::Excluded {
                        reason: row["reason"].as_str().expect("excluded reason").to_string(),
                    },
                    other => panic!("unknown rule kind {other:?} for {path}"),
                };
                (path, rule)
            })
            .collect();
        Self { entries }
    }

    /// The rule whose pattern matches the normalized `path`, if any.
    pub fn lookup(&self, path: &str) -> Option<&Rule> {
        self.entries
            .iter()
            .find(|(pattern, _)| pattern_matches(pattern, path))
            .map(|(_, rule)| rule)
    }

    /// A table that accepts every path matching one of `patterns`, used to name ported sections.
    pub fn from_patterns(patterns: &[&str]) -> Self {
        Self {
            entries: patterns
                .iter()
                .map(|pattern| ((*pattern).to_string(), Rule::Exact))
                .collect(),
        }
    }

    /// True when some rule pattern lies below `path`, so an empty or null container at `path`
    /// is accounted for by the rows of its elements. A `[]` suffix on the last token of either
    /// side is ignored, because an empty list has no element path of its own.
    pub fn has_rule_below(&self, path: &str) -> bool {
        let prefix: Vec<_> = path.split('.').collect();
        self.entries.iter().any(|(pattern, _)| {
            let tokens: Vec<_> = pattern.split('.').collect();
            let shared = prefix.len() - 1;
            if tokens.len() < prefix.len() {
                return false;
            }
            let head = tokens[..shared]
                .iter()
                .zip(&prefix)
                .all(|(p, c)| token_matches(p, c));
            let (last_pattern, last_path) = (tokens[shared], prefix[shared]);
            let same_name = last_pattern.trim_end_matches("[]") == last_path.trim_end_matches("[]")
                || last_pattern == "*";
            head && same_name && (tokens.len() > prefix.len() || last_pattern != last_path)
        })
    }
}

fn token_matches(pattern: &str, token: &str) -> bool {
    pattern == "*" || pattern == token
}

/// Match a pattern (`*` is one key, a trailing `**` is any non-empty subtree) against a path.
pub fn pattern_matches(pattern: &str, path: &str) -> bool {
    let pattern: Vec<_> = pattern.split('.').collect();
    let path: Vec<_> = path.split('.').collect();
    match pattern.split_last() {
        Some((&"**", head)) => {
            path.len() > head.len() && head.iter().zip(&path).all(|(p, t)| token_matches(p, t))
        }
        _ => {
            pattern.len() == path.len()
                && pattern.iter().zip(&path).all(|(p, t)| token_matches(p, t))
        }
    }
}

/// Compare `python` with `rust` under `rules`.
///
/// A scalar with no rule is a mismatch, so a field the inventory does not cover cannot pass.
pub fn diff(python: &Value, rust: &Value, rules: &Rules) -> Vec<Mismatch> {
    let mut out = Vec::new();
    walk(python, rust, rules, &mut Vec::new(), &mut out);
    out
}

fn report(out: &mut Vec<Mismatch>, path: &[String], detail: String, rust: &Value) {
    out.push(Mismatch {
        path: path.join("."),
        detail,
        rust: rust.clone(),
    });
}

fn walk(
    python: &Value,
    rust: &Value,
    rules: &Rules,
    path: &mut Vec<String>,
    out: &mut Vec<Mismatch>,
) {
    match rules.lookup(&path.join(".")) {
        Some(Rule::Excluded { .. }) => {}
        Some(Rule::Exact) => compare_exact(python, rust, path, out),
        Some(Rule::Tolerance { abs_floor }) => {
            compare_tolerance(python, rust, *abs_floor, path, out);
        }
        Some(Rule::Structure) | None => descend(python, rust, rules, path, out),
    }
}

fn descend(
    python: &Value,
    rust: &Value,
    rules: &Rules,
    path: &mut Vec<String>,
    out: &mut Vec<Mismatch>,
) {
    match (python, rust) {
        (Value::Object(left), Value::Object(right)) => {
            let keys: BTreeSet<_> = left.keys().chain(right.keys()).collect();
            for key in keys {
                path.push(key.clone());
                match (left.get(key), right.get(key)) {
                    (Some(l), Some(r)) => walk(l, r, rules, path, out),
                    (l, r) if !excluded(rules, path) => {
                        let detail = format!("key on one side only: python {l:?}, rust {r:?}");
                        report(out, path, detail, r.unwrap_or(&Value::Null));
                    }
                    _ => {}
                }
                path.pop();
            }
        }
        (Value::Array(left), Value::Array(right)) if left.len() == right.len() => {
            let last = path.last_mut().expect("arrays sit below a key");
            last.push_str("[]");
            for (l, r) in left.iter().zip(right) {
                walk(l, r, rules, path, out);
            }
            let last = path.last_mut().expect("path is not empty");
            last.truncate(last.len() - 2);
        }
        (Value::Array(left), Value::Array(right)) => {
            let detail = format!("length python {}, rust {}", left.len(), right.len());
            report(out, path, detail, rust);
        }
        (l, r) if is_empty_or_null(l) && l == r && rules.has_rule_below(&path.join(".")) => {}
        (l, r) if l.is_object() || l.is_array() || r.is_object() || r.is_array() => {
            report(out, path, format!("shape differs: python {l}, rust {r}"), r);
        }
        (l, r) => report(
            out,
            path,
            format!("no rule for scalar: python {l}, rust {r}"),
            r,
        ),
    }
}

fn excluded(rules: &Rules, path: &[String]) -> bool {
    matches!(rules.lookup(&path.join(".")), Some(Rule::Excluded { .. }))
}

fn is_empty_or_null(value: &Value) -> bool {
    match value {
        Value::Null => true,
        Value::Array(items) => items.is_empty(),
        Value::Object(map) => map.is_empty(),
        _ => false,
    }
}

fn compare_exact(python: &Value, rust: &Value, path: &[String], out: &mut Vec<Mismatch>) {
    if python != rust {
        report(out, path, format!("python {python}, rust {rust}"), rust);
    }
}

fn compare_tolerance(
    python: &Value,
    rust: &Value,
    abs_floor: f64,
    path: &[String],
    out: &mut Vec<Mismatch>,
) {
    match (python, rust) {
        (Value::Number(l), Value::Number(r)) => {
            let (l, r) = (l.as_f64().expect("finite"), r.as_f64().expect("finite"));
            let allowed = abs_floor.max(RELATIVE_TOLERANCE * l.abs());
            if (r - l).abs() > allowed {
                let detail = format!("python {l}, rust {r}, allowed {allowed}");
                report(out, path, detail, &Value::from(r));
            }
        }
        (Value::Array(left), Value::Array(right)) if left.len() == right.len() => {
            for (l, r) in left.iter().zip(right) {
                compare_tolerance(l, r, abs_floor, path, out);
            }
        }
        _ => compare_exact(python, rust, path, out),
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn rules_for(path: &str, rule: Rule) -> Rules {
        Rules {
            entries: vec![(path.to_string(), rule)],
        }
    }

    fn tolerance(floor: f64) -> Rules {
        rules_for("x", Rule::Tolerance { abs_floor: floor })
    }

    fn mismatches(python: Value, rust: Value, rules: &Rules) -> usize {
        diff(&json!({"x": python}), &json!({"x": rust}), rules).len()
    }

    #[test]
    fn tolerance_boundary_is_inclusive() {
        let rules = tolerance(0.0);
        assert_eq!(mismatches(json!(1000.0), json!(1001.0), &rules), 0);
        assert_eq!(mismatches(json!(1000.0), json!(1001.5), &rules), 1);
    }

    #[test]
    fn zero_python_value_uses_abs_floor() {
        let rules = tolerance(0.001);
        assert_eq!(mismatches(json!(0.0), json!(0.001), &rules), 0);
        assert_eq!(mismatches(json!(0.0), json!(0.0011), &rules), 1);
    }

    #[test]
    fn near_zero_uses_floor_not_relative() {
        let rules = tolerance(0.001);
        assert_eq!(mismatches(json!(0.0001), json!(0.0011), &rules), 0);
        assert_eq!(mismatches(json!(0.0001), json!(0.0012), &rules), 1);
    }

    #[test]
    fn none_versus_value_is_a_mismatch() {
        let rules = tolerance(1.0);
        assert_eq!(mismatches(Value::Null, json!(0.0), &rules), 1);
        assert_eq!(mismatches(json!(0.0), Value::Null, &rules), 1);
        assert_eq!(mismatches(Value::Null, Value::Null, &rules), 0);
    }

    #[test]
    fn non_finite_values_compare_exactly() {
        let rules = tolerance(1.0);
        assert_eq!(mismatches(json!("NaN"), json!("NaN"), &rules), 0);
        assert_eq!(mismatches(json!("Infinity"), json!("-Infinity"), &rules), 1);
        assert_eq!(mismatches(json!("Infinity"), json!(1.0e308), &rules), 1);
    }

    #[test]
    fn integer_fields_do_not_get_tolerance() {
        let rules = rules_for("x", Rule::Exact);
        assert_eq!(mismatches(json!(1000), json!(1001), &rules), 1);
        assert_eq!(mismatches(json!(1000), json!(1000), &rules), 0);
    }

    #[test]
    fn rounded_median_field_floor_is_at_least_half_a_thousandth() {
        let rules = Rules::load(&std::fs::read_to_string(crate::rules_path()).unwrap());
        let medians: Vec<_> = rules
            .entries
            .iter()
            .filter(|(path, _)| path.ends_with("_abs_median"))
            .collect();
        assert!(!medians.is_empty());
        for (path, rule) in medians {
            let Rule::Tolerance { abs_floor } = rule else {
                panic!("{path} is not a tolerance rule");
            };
            assert!(*abs_floor >= 0.0005, "{path} floor {abs_floor}");
        }
    }
}
