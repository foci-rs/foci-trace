//! Analysis result model. Formatting lives with the consumers.

/// Per-device results; fields arrive with the stages that fill them.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct DeviceReport {}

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
