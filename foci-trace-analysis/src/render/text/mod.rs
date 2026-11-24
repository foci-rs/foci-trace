//! Operator-readable text rendering of a [`Report`].

mod commissioning;
mod contour;
mod device;
mod phase;
mod segment;
mod tracking_lag;

use crate::Report;

/// Render a report as text, one line per fact, devices first.
///
/// Every device block starts with a line naming the device, followed by a `frames=` line that
/// carries the stable token `decode_errors=<n>`.
pub fn render(report: &Report) -> String {
    let mut lines = Vec::new();
    if report.truncated_tail_bytes > 0 {
        lines.push(format!(
            "capture truncated: final {} bytes were a partial record and were discarded",
            report.truncated_tail_bytes
        ));
    }
    for device in &report.devices {
        device::render(device, &mut lines);
    }
    if let Some(tracking) = &report.tracking_lag {
        tracking_lag::render(tracking, &mut lines);
    }
    if let Some(commissioning) = &report.commissioning {
        commissioning::render(commissioning, &mut lines);
    }
    contour::render(report, &mut lines);
    lines.join("\n")
}

/// `lo..hi` for an inclusive range.
fn range_text(range: (i64, i64)) -> String {
    format!("{}..{}", range.0, range.1)
}

/// `lo..hi`, or `n/a` when the range is absent.
fn optional_range_text(range: Option<(i64, i64)>) -> String {
    range.map_or_else(|| "n/a".to_owned(), range_text)
}

/// A ratio with two decimals, or `n/a`.
fn optional_ratio_text(value: Option<f64>) -> String {
    value.map_or_else(|| "n/a".to_owned(), |ratio| format!("{ratio:.2}"))
}

/// A value with one decimal, or `n/a`.
fn optional_float_text(value: Option<f64>) -> String {
    value.map_or_else(|| "n/a".to_owned(), |number| format!("{number:.1}"))
}

/// Seconds as milliseconds with one decimal, or `n/a`.
fn optional_milliseconds_text(seconds: Option<f64>) -> String {
    seconds.map_or_else(
        || "n/a".to_owned(),
        |value| format!("{:.1}ms", value * 1000.0),
    )
}
