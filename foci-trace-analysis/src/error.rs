//! Analysis failure modes.

/// Reasons `analyze` cannot produce a report.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum AnalysisError {
    /// A device reports a protocol version below [`crate::MIN_PROTOCOL_VERSION`].
    #[error("device {device} uses protocol v{version}, below the supported minimum")]
    UnsupportedProtocol {
        /// Device index within the capture.
        device: u16,
        /// Protocol version seen in the device's frames.
        version: u8,
    },
    /// A device selector matched no device.
    #[error("selector {0:?} matches no device")]
    SelectorNoMatch(String),
    /// A device selector matched more than one device.
    #[error("selector {0:?} matches several devices")]
    SelectorAmbiguous(String),
}
