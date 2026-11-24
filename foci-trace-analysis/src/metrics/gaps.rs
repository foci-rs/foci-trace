//! Timestamp gaps inside a motion segment and the trace-gap suspicion they raise.

/// Largest critical-sample gap, in seconds, above which the trace is suspect.
pub const CRITICAL_GAP_SUSPECT_S: f64 = 0.005;
/// Largest control-detail gap, in seconds, above which the trace is suspect.
pub const CONTROL_DETAIL_GAP_SUSPECT_S: f64 = 0.020;
/// Largest current-path gap, in seconds, above which the trace is suspect.
pub const CURRENT_PATH_GAP_SUSPECT_S: f64 = 0.050;

/// Largest gap between consecutive timestamps in seconds; `None` for fewer than two.
pub fn max_gap_s(timestamps: impl IntoIterator<Item = u64>, clock_hz: u32) -> Option<f64> {
    let mut sorted: Vec<u64> = timestamps.into_iter().collect();
    sorted.sort_unstable();
    sorted
        .windows(2)
        .map(|pair| (pair[1] - pair[0]) as f64 / f64::from(clock_hz))
        .reduce(f64::max)
}

/// Whether any stream's largest gap exceeds its threshold; absent streams never do.
pub fn is_trace_gap_suspect(
    critical_gap_s: f64,
    control_detail_gap_s: Option<f64>,
    current_path_gap_s: Option<f64>,
) -> bool {
    critical_gap_s > CRITICAL_GAP_SUSPECT_S
        || control_detail_gap_s.is_some_and(|gap| gap > CONTROL_DETAIL_GAP_SUSPECT_S)
        || current_path_gap_s.is_some_and(|gap| gap > CURRENT_PATH_GAP_SUSPECT_S)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn trace_gap_suspect_when_any_stream_exceeds_its_threshold() {
        assert!(!is_trace_gap_suspect(0.005, Some(0.020), Some(0.050)));
        assert!(!is_trace_gap_suspect(0.001, None, None));
        assert!(is_trace_gap_suspect(0.0051, None, None));
        assert!(is_trace_gap_suspect(0.001, Some(0.0201), None));
        assert!(is_trace_gap_suspect(0.001, Some(0.001), Some(0.0501)));
    }

    #[test]
    fn max_gap_needs_two_timestamps_and_sorts_first() {
        assert_eq!(max_gap_s([5], 1000), None);
        assert_eq!(max_gap_s([], 1000), None);
        assert_eq!(max_gap_s([30, 0, 10], 1000), Some(0.020));
    }
}
