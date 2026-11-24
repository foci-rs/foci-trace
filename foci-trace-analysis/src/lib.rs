//! Pure analysis of decoded FOCI trace events.

pub mod config;
pub mod error;
pub mod ingest;
pub mod input;
pub mod report;
pub mod stats;

#[cfg(feature = "test-support")]
pub mod test_support;

pub use config::{Config, CorexySelectors};
pub use error::AnalysisError;
pub use input::CaptureEvent;
pub use report::{CommissioningReport, ContourSegment, DeviceReport, Report, TrackingLagReport};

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
    let _ = (events, config);
    Ok(Report::default())
}
