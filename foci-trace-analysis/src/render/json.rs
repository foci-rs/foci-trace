//! JSON rendering of a [`Report`] under a versioned schema.

use serde_json::{Map, Value};

use crate::Report;

/// Version of the JSON layout; bumped on any incompatible change.
pub const SCHEMA_VERSION: u64 = 1;

/// Convert a report to JSON.
///
/// The object carries `schema` plus one key per [`Report`] field: `devices`, `commissioning`,
/// `contour_segments`, `corexy`, `tracking_lag` and `truncated_tail_bytes`. Absent optional
/// sections are `null`; enums are snake_case strings; ranges are two-element arrays.
pub fn to_value(report: &Report) -> Value {
    let Ok(Value::Object(fields)) = serde_json::to_value(report) else {
        unreachable!("a Report always serializes to a JSON object");
    };
    let mut root = Map::with_capacity(fields.len() + 1);
    root.insert("schema".to_owned(), Value::from(SCHEMA_VERSION));
    root.extend(fields);
    Value::Object(root)
}
