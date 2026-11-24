//! Pure analysis of decoded FOCI trace events.

pub mod config;
pub mod error;
pub mod ingest;
pub mod input;
pub mod metrics;
pub mod phase;
pub mod report;
pub mod segment;
pub mod stats;

#[cfg(feature = "test-support")]
pub mod test_support;

pub use config::{Config, CorexySelectors};
pub use error::AnalysisError;
pub use input::CaptureEvent;
pub use report::{
    CommissioningReport, ContourSegment, CurrentAuthority, DeviceReport, HostLossReport,
    PhaseReport, Report, SegmentReport, TrackingLagReport,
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
    Ok(Report {
        devices,
        truncated_tail_bytes: ingested.truncated_tail_bytes,
        ..Report::default()
    })
}
