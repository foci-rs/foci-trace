//! Analysis result model. Formatting lives with the consumers.

use std::collections::BTreeMap;

use crate::commissioning::CommissioningReport;
use crate::config::CorexySelectors;
pub use crate::contour::ContourClass;
use crate::phase::bounds::BoundaryDecision;
use crate::phase::{BoundarySource, PhaseName, PostDiscriminator};
pub use crate::tracking_lag::TrackingLagReport;

/// Host-side loss totals for one device.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, serde::Serialize)]
pub struct HostLossReport {
    /// Frames dropped by channel overflow.
    pub channel_drops: u64,
    /// Bytes discarded while resynchronizing.
    pub resync_bytes: u64,
    /// USB read errors.
    pub usb_errors: u64,
}

/// Near-limit current authority of one motion segment.
#[derive(Debug, Clone, PartialEq, serde::Serialize)]
pub struct CurrentAuthority {
    /// Samples whose torque target is at least 80 percent of the torque limit.
    pub near_limit_samples: usize,
    /// Near-limit samples as a fraction of the segment's critical samples.
    pub near_limit_sample_coverage: f64,
    /// Seconds spanned by the longest run of consecutive near-limit samples.
    pub near_limit_longest_run_s: f64,
    /// Near-limit samples where actual and target torque share a sign (or are both zero).
    pub sign_agreement_samples: usize,
    /// Median `|actual| / |command|`, rounded to three places.
    pub actual_to_command_abs_median: Option<f64>,
    /// Median `|target| / |command|`, rounded to three places.
    pub target_to_command_abs_median: Option<f64>,
    /// Median `|actual| / |target|`, rounded to three places.
    pub actual_to_target_abs_median: Option<f64>,
    /// Median `|iq| / |actual torque|` over paired current-path frames, rounded to three places.
    pub iq_to_actual_abs_median: Option<f64>,
    /// Range of the limited q voltage.
    pub uq_limited_range: (i64, i64),
    /// Range of requested minus limited q voltage.
    pub uq_delta_range: (i64, i64),
    /// Median `|uq limited| / voltage limit`, rounded to three places.
    pub uq_to_limit_abs_median: Option<f64>,
    /// Near-limit samples with the q voltage at 98 percent of the voltage limit or more.
    pub voltage_rail_samples: usize,
    /// Range of channel-0 ADC deltas from the segment median.
    pub adc_i0_delta_range: Option<(i64, i64)>,
    /// Range of channel-1 ADC deltas from the segment median.
    pub adc_i1_delta_range: Option<(i64, i64)>,
}

/// Phase-focused summary of one time bucket of a motion segment.
#[derive(Debug, Clone, PartialEq, serde::Serialize)]
pub struct PhaseReport {
    /// Which bucket this is.
    pub name: PhaseName,
    /// Critical samples in the bucket.
    pub critical_samples: usize,
    /// Root-mean-square fitted error in steps.
    pub fitted_error_rms_steps: f64,
    /// Peak fitted error in steps.
    pub fitted_error_peak_steps: f64,
    /// Median signed fitted error in steps.
    pub fitted_error_median_steps: f64,
    /// Signed fitted error of the last sample in steps.
    pub fitted_error_final_steps: f64,
    /// Range of the actual torque.
    pub actual_torque_range: (i64, i64),
    /// Range of the torque target.
    pub torque_target_range: (i64, i64),
    /// Median `|actual| / |target|` over samples with a real target, rounded to three places.
    pub actual_to_target_abs_median: Option<f64>,
    /// Median `|uq limited| / voltage limit`, rounded to three places.
    pub uq_to_limit_abs_median: Option<f64>,
    /// Peak `|uq limited| / voltage limit`.
    pub uq_to_limit_abs_peak: Option<f64>,
    /// Samples with the limited q voltage at 98 percent of the voltage limit or more.
    pub voltage_rail_samples: usize,
    /// Range of the accel feedforward offset.
    pub accel_feedforward_offset_range: (i64, i64),
    /// Samples with a non-zero accel feedforward offset.
    pub accel_feedforward_nonzero_samples: usize,
    /// Comparable samples where the offset and the torque target share a sign.
    pub accel_feedforward_sign_agreement_samples: usize,
    /// Samples where both the offset and the torque target are non-zero.
    pub accel_feedforward_sign_comparable_samples: usize,
    /// Range of the cached velocity feedforward offset.
    pub velocity_feedforward_offset_range: (i64, i64),
    /// Samples with a non-zero velocity feedforward offset.
    pub velocity_feedforward_nonzero_samples: usize,
    /// Comparable samples where the offset and the target velocity share a sign.
    pub velocity_feedforward_sign_agreement_samples: usize,
    /// Samples where both the offset and the target velocity are non-zero.
    pub velocity_feedforward_sign_comparable_samples: usize,
    /// Samples whose cached velocity feedforward was clamped.
    pub velocity_ff_clamp_engaged_samples: usize,
    /// Range of the target velocity.
    pub target_velocity_range: (i64, i64),
    /// Range of the actual velocity; `None` without velocity tracking.
    pub velocity_actual_range: Option<(i64, i64)>,
    /// Range of the effective velocity target; `None` without velocity tracking.
    pub velocity_effective_target_range: Option<(i64, i64)>,
    /// Root-mean-square velocity error; `None` without velocity tracking.
    pub velocity_error_rms: Option<f64>,
    /// Peak velocity error; `None` without velocity tracking.
    pub velocity_error_peak: Option<f64>,
    /// Median `|actual| / |effective target|`, rounded to three places.
    pub velocity_actual_to_effective_target_abs_median: Option<f64>,
    /// Range of the velocity PID input target; `None` without velocity tracking or details.
    pub velocity_pidin_target_range: Option<(i64, i64)>,
    /// Range of the velocity PID output target; `None` without velocity tracking or details.
    pub velocity_pidout_target_range: Option<(i64, i64)>,
    /// Median `|iq| / |actual torque|`, rounded to three places.
    pub iq_to_actual_abs_median: Option<f64>,
    /// Range of the limited q voltage.
    pub uq_limited_range: (i64, i64),
    /// Loop state after the move; only the post window has one.
    pub post_discriminator: Option<PostDiscriminator>,
    /// True when degraded kinematic bounds were replaced by fixed edge windows.
    pub kinematic_fallback: bool,
    /// Where the bucket's bounds came from.
    pub phase_boundary_source: BoundarySource,
}

/// One motion segment with its metrics and phase reports.
#[derive(Debug, Clone, PartialEq, Default, serde::Serialize)]
pub struct SegmentReport {
    /// Position of the segment across all boots of the device, in report order.
    pub segment_index: usize,
    /// `(source_kind, source_index)` of the segment's critical samples.
    pub source_key: (u8, u8),
    /// Seconds from the device's first frame to the first segment sample.
    pub start_s: f64,
    /// Seconds from the first to the last segment sample.
    pub duration_s: f64,
    /// Step position at the last sample minus the position at the first.
    pub step_delta: i64,
    /// Critical samples in the segment.
    pub critical_samples: usize,
    /// Control-detail frames from the segment's source within its tick span.
    pub control_detail_samples: usize,
    /// Largest gap between critical samples, in seconds; zero for a single sample.
    pub critical_max_gap_s: f64,
    /// Largest gap between control-detail frames, when there are at least two.
    pub control_detail_max_gap_s: Option<f64>,
    /// Largest gap between current-path frames, when there are at least two.
    pub current_path_max_gap_s: Option<f64>,
    /// True when any stream's largest gap exceeds its threshold.
    pub trace_gap_suspect: bool,
    /// Root-mean-square fitted position error in steps.
    pub fitted_error_rms_steps: f64,
    /// Peak fitted position error in steps.
    pub fitted_error_peak_steps: f64,
    /// Range of the actual torque.
    pub actual_torque_range: (i64, i64),
    /// Range of the torque target.
    pub torque_target_range: (i64, i64),
    /// Range of the limited q voltage.
    pub uq_limited_range: (i64, i64),
    /// Samples with the limited q voltage at 98 percent of the voltage limit or more.
    pub voltage_rail_samples: usize,
    /// Range of the torque command; `None` without control-detail frames.
    pub torque_command_range: Option<(i64, i64)>,
    /// Control-detail frames with the command at 98 percent of the torque limit or more.
    pub torque_command_saturated_samples: usize,
    /// Median `|actual| / |command|` over saturated frames, unrounded.
    pub actual_to_command_abs_median: Option<f64>,
    /// Range of the q current from current-path frames.
    pub foc_iq_range: Option<(i64, i64)>,
    /// Range of the d current from current-path frames.
    pub foc_id_range: Option<(i64, i64)>,
    /// Range of the phase U current from current-path frames.
    pub foc_iux_range: Option<(i64, i64)>,
    /// Range of the phase W current from current-path frames.
    pub foc_iwy_range: Option<(i64, i64)>,
    /// Range of the raw channel-0 ADC from current-path frames.
    pub adc_i0_raw_range: Option<(i64, i64)>,
    /// Range of the raw channel-1 ADC from current-path frames.
    pub adc_i1_raw_range: Option<(i64, i64)>,
    /// Near-limit current authority, when the segment has a torque limit and near-limit samples.
    pub current_authority: Option<CurrentAuthority>,
    /// Range of the cached accel feedforward torque offset.
    pub accel_feedforward_offset_range: (i64, i64),
    /// Range of the accel feedforward gain in permille.
    pub accel_feedforward_gain_range: (i64, i64),
    /// Union of the accel feedforward flag bits.
    pub accel_feedforward_flags: u8,
    /// Phase reports; empty when the segment has no fit.
    pub phase_reports: Vec<PhaseReport>,
    /// How the marker-based phase bounds were decided; `None` when no phase split ran.
    pub boundary_decision: Option<BoundaryDecision>,
}

/// Per-device results; segment and phase fields arrive with the stages that fill them.
#[derive(Debug, Clone, PartialEq, Default, serde::Serialize)]
pub struct DeviceReport {
    /// Device index within the capture.
    pub device_index: u16,
    /// USB path from the device table.
    pub usb_path: String,
    /// Product string from the device table.
    pub product: String,
    /// Serial number from the device table.
    pub serial: String,
    /// Serial number from the metadata frame; empty when none arrived.
    pub metadata_serial: String,
    /// Source labels from the metadata frame.
    pub source_labels: Vec<String>,
    /// Device tick frequency used for time conversion.
    pub clock_hz: u32,
    /// True when no metadata frame supplied the clock and the default applies.
    pub clock_defaulted: bool,
    /// `(source_kind, source_index)` of every source that sent critical frames.
    pub critical_source_keys: Vec<(u8, u8)>,
    /// Frames seen per frame type.
    pub frame_counts: BTreeMap<u8, u64>,
    /// Frames missing according to the per-device sequence rule.
    pub missing_frames: u64,
    /// Number of gaps per gap size (missing frames).
    pub sequence_gaps: BTreeMap<u32, u64>,
    /// Frames repeating the previous sequence number.
    pub duplicate_frames: u64,
    /// Counter growth between the first and last status frame.
    pub status_deltas: BTreeMap<String, i64>,
    /// Steady-state start in seconds.
    pub steady_after_s: f64,
    /// Critical samples at or after the steady-state start.
    pub steady_samples: u64,
    /// Steady samples whose requested and limited voltage differ.
    pub voltage_limited_samples: u64,
    /// Inclusive `(min, max)` per named quantity over the steady samples.
    pub ranges: BTreeMap<String, (i64, i64)>,
    /// Records that failed to decode or carry an unsupported protocol.
    pub decode_errors: u64,
    /// Host-side loss totals.
    pub host_loss: HostLossReport,
    /// Motion segments across all boots, ordered by boot then start tick then source.
    pub motion_segments: Vec<SegmentReport>,
}

/// One paired CoreXY contour segment: commanded-minus-actual error projected on its path.
#[derive(Debug, Clone, PartialEq, serde::Serialize)]
pub struct ContourSegment {
    /// Position of the segment among the capture's contour segments.
    pub segment_index: usize,
    /// Paired samples in the segment.
    pub samples: usize,
    /// Seconds from the first to the last pair.
    pub duration_s: f64,
    /// Commanded X travel in steps.
    pub delta_x: f64,
    /// Commanded Y travel in steps.
    pub delta_y: f64,
    /// Root-mean-square error along the path in steps.
    pub along_rms: f64,
    /// Peak error magnitude along the path in steps.
    pub along_peak: f64,
    /// Root-mean-square error across the path in steps.
    pub cross_rms: f64,
    /// Peak error magnitude across the path in steps.
    pub cross_peak: f64,
    /// Along-path error of the last pair in steps.
    pub final_along: f64,
    /// Cross-path error of the last pair in steps.
    pub final_cross: f64,
    /// Geometric class of the error, ignoring trace quality and settling.
    pub path_classification: ContourClass,
    /// Class of the error after trace-gap and post-move caveats.
    pub classification: ContourClass,
    /// True when an overlapping segment's critical stream has a suspect gap.
    pub position_trace_gap: bool,
    /// True when an overlapping segment's control-detail or current-path stream has a suspect gap.
    pub support_trace_gap: bool,
    /// Loop state after the move; `LoopActive` wins over `SettlingPossible`.
    pub post_discriminator: Option<PostDiscriminator>,
    /// Largest host-time distance between the two motors of a pair, in milliseconds.
    pub max_pair_delta_ms: f64,
}

/// Complete analysis of one capture.
#[derive(Debug, Clone, PartialEq, Default, serde::Serialize)]
pub struct Report {
    /// Per-device reports.
    pub devices: Vec<DeviceReport>,
    /// Commissioning results, when the capture holds a commissioning run.
    pub commissioning: Option<CommissioningReport>,
    /// Paired CoreXY contour segments.
    pub contour_segments: Vec<ContourSegment>,
    /// The CoreXY selectors the contour analysis ran with.
    pub corexy: Option<CorexySelectors>,
    /// Tracking-lag results, when available.
    pub tracking_lag: Option<TrackingLagReport>,
    /// Bytes of an incomplete trailing record, or zero.
    pub truncated_tail_bytes: usize,
}
