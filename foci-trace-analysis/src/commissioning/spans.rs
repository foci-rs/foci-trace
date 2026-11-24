//! Phase spans and the correlation of trace samples to them.

use crate::ingest::boot::BootTrace;
use crate::ingest::traces::SourceKey;

use super::{CONTROL_DETAIL_HZ, CRITICAL_HZ, DEFAULT_BOUNDARY_TOLERANCE_S};

/// Clock used for the boundary tolerance when a device has no usable clock.
const FALLBACK_CLOCK_HZ: u64 = 84_000_000;

/// One lifecycle phase span plus the samples correlated to it by timestamp.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct CommissioningPhaseSpan {
    /// Firmware phase id.
    pub phase_id: i32,
    /// Phase name, or `Phase<id>` for an id outside the vocabulary.
    pub phase_name: String,
    /// Phase sequence number; -1 for a span reconstructed from its end event alone.
    pub phase_seq: i32,
    /// Device tick of the phase start (of the phase end for a reconstructed span).
    pub start_ticks: u64,
    /// Device tick of the phase end, when seen.
    pub end_ticks: Option<u64>,
    /// Phase status code, when the phase ended.
    pub status_code: Option<i32>,
    /// Phase status name, or `status_<code>` outside the vocabulary.
    pub status_name: Option<String>,
    /// Critical samples of the run's boot and source inside the span plus tolerance.
    pub critical_samples: u64,
    /// Control-detail samples of the run's boot and source inside the span plus tolerance.
    pub control_detail_samples: u64,
    /// Caveats about this span.
    pub caveats: Vec<String>,
}

/// Ticks either side of a span that still count as inside it.
///
/// The larger of two critical periods and one control-detail period, so a sample that straddles
/// a phase boundary by one sampling interval is kept.
pub fn boundary_tolerance_ticks(clock_hz: u32) -> u64 {
    let clock_hz = u64::from(clock_hz);
    if clock_hz == 0 {
        return (FALLBACK_CLOCK_HZ as f64 * DEFAULT_BOUNDARY_TOLERANCE_S) as u64;
    }
    (2 * (clock_hz / CRITICAL_HZ)).max(clock_hz / CONTROL_DETAIL_HZ)
}

/// Count the ticks within `[start - tolerance, end + tolerance]`; an open span has no upper bound.
pub fn count_in_span(
    ticks: impl Iterator<Item = u64>,
    start_ticks: u64,
    end_ticks: Option<u64>,
    tolerance_ticks: u64,
) -> u64 {
    let lower = start_ticks.saturating_sub(tolerance_ticks);
    let upper = end_ticks.map(|end| end.saturating_add(tolerance_ticks));
    ticks
        .filter(|&tick| tick >= lower && upper.is_none_or(|upper| tick <= upper))
        .count() as u64
}

/// Critical and control-detail sample counts of one span within a single boot.
pub fn correlate(
    boot: Option<&BootTrace>,
    source_index: i32,
    span: &CommissioningPhaseSpan,
    tolerance_ticks: u64,
) -> (u64, u64) {
    let Some(boot) = boot else {
        return (0, 0);
    };
    let on_source = |key: SourceKey| i32::from(key.index) == source_index;
    let critical = boot
        .critical
        .iter()
        .filter(|obs| on_source(obs.source_key))
        .map(|obs| obs.timestamp_ticks);
    let detail = boot
        .control_detail
        .iter()
        .filter(|obs| on_source(obs.source_key))
        .map(|obs| obs.timestamp_ticks);
    (
        count_in_span(critical, span.start_ticks, span.end_ticks, tolerance_ticks),
        count_in_span(detail, span.start_ticks, span.end_ticks, tolerance_ticks),
    )
}
