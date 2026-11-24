//! Analysis result model. Formatting lives with the consumers.

use std::collections::BTreeMap;

/// Host-side loss totals for one device.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct HostLossReport {
    /// Frames dropped by channel overflow.
    pub channel_drops: u64,
    /// Bytes discarded while resynchronizing.
    pub resync_bytes: u64,
    /// USB read errors.
    pub usb_errors: u64,
}

/// One motion segment; the per-segment metrics arrive with the metrics stage.
#[derive(Debug, Clone, PartialEq, Default)]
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
}

/// Per-device results; segment and phase fields arrive with the stages that fill them.
#[derive(Debug, Clone, PartialEq, Default)]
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

/// Commissioning results; fields arrive with the commissioning stage.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct CommissioningReport {}

/// One paired CoreXY contour segment; fields arrive with the contour stage.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct ContourSegment {}

/// Tracking-lag results; fields arrive with the tracking-lag stage.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct TrackingLagReport {}

/// Complete analysis of one capture.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Report {
    /// Per-device reports.
    pub devices: Vec<DeviceReport>,
    /// Commissioning results, when the capture holds a commissioning run.
    pub commissioning: Option<CommissioningReport>,
    /// Paired CoreXY contour segments.
    pub contour_segments: Vec<ContourSegment>,
    /// Tracking-lag results, when available.
    pub tracking_lag: Option<TrackingLagReport>,
    /// Bytes of an incomplete trailing record, or zero.
    pub truncated_tail_bytes: usize,
}
