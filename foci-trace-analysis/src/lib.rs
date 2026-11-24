//! Pure analysis of decoded FOCI trace events.

pub mod commissioning;
pub mod config;
pub mod contour;
pub mod error;
pub mod ingest;
pub mod input;
pub mod metrics;
pub mod phase;
pub mod render;
pub mod report;
pub mod segment;
pub mod stats;
pub mod tracking_lag;

#[cfg(feature = "test-support")]
pub mod test_support;

pub use commissioning::CommissioningReport;
pub use config::{Config, CorexySelectors};
pub use error::AnalysisError;
pub use input::CaptureEvent;
pub use report::{
    ContourSegment, CurrentAuthority, DeviceReport, HostLossReport, PhaseReport, Report,
    SegmentReport, TrackingLagReport,
};

/// Oldest firmware protocol version the analysis accepts.
pub const MIN_PROTOCOL_VERSION: u8 = 20;

/// Analyze a decoded capture.
///
/// # Errors
///
/// Returns [`AnalysisError`] when a device protocol or selector is unusable.
pub fn analyze(
    events: impl IntoIterator<Item = CaptureEvent>,
    config: &Config,
) -> Result<Report, AnalysisError> {
    let ingested = ingest::ingest(events, config)?;
    let devices = ingested
        .devices
        .values()
        .map(|device| DeviceReport {
            motion_segments: metrics::segment_reports(device, config),
            ..device.report()
        })
        .collect();
    let has_frames = ingested
        .devices
        .values()
        .any(|device| !device.frame_counts.is_empty());
    let commissioning = commissioning::commissioning(&ingested);
    let contour_segments = match &config.corexy {
        Some(selectors) => contour::contour(&ingested, selectors, config)?,
        None => Vec::new(),
    };
    Ok(Report {
        devices,
        commissioning: (!commissioning.runs.is_empty()).then_some(commissioning),
        contour_segments,
        corexy: config.corexy.clone(),
        tracking_lag: has_frames.then(|| tracking_lag::tracking_lag(&ingested, config)),
        truncated_tail_bytes: ingested.truncated_tail_bytes,
    })
}
