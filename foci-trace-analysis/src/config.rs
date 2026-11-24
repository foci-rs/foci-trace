//! Analysis tuning knobs.

/// Selectors naming the two CoreXY motors whose contours are paired.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct CorexySelectors {
    /// Selector for the A (plus) motor.
    pub plus: String,
    /// Selector for the B (minus) motor.
    pub minus: String,
}

/// Parameters controlling segmentation and reporting.
#[derive(Debug, Clone, PartialEq)]
pub struct Config {
    /// Seconds after motion start before steady-state statistics begin.
    pub steady_after_s: f64,
    /// Idle gap in seconds that splits two motion segments.
    pub motion_gap_s: f64,
    /// Minimum step travel for a segment to count as motion.
    pub motion_min_steps: i64,
    /// CoreXY motor selectors; contour analysis runs only when set.
    pub corexy: Option<CorexySelectors>,
    /// Maximum start-time difference in milliseconds for pairing contour segments.
    pub contour_pair_tolerance_ms: f64,
    /// Millimetres of travel per motor revolution, when known.
    pub mm_per_rev: Option<f64>,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            steady_after_s: 10.0,
            motion_gap_s: 0.08,
            motion_min_steps: 1000,
            corexy: None,
            contour_pair_tolerance_ms: 5.0,
            mm_per_rev: None,
        }
    }
}
