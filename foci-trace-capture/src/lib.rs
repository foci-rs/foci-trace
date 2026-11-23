//! FOCI trace capture file format reader, writer, and monotonic clock.

pub mod clock;
pub mod file;
pub mod reader;
pub mod writer;

#[cfg(feature = "zstd")]
pub mod zstd;

// Re-export key items for convenience.
pub use clock::{CaptureClock, ClockError};
pub use file::{Capture, CaptureRecord, open_capture, parse_capture, read_capture};
pub use reader::{CaptureError, CaptureReader};
pub use writer::{
    CaptureWriter, FILE_HEADER_LEN, FILE_MAGIC, FILE_VERSION, HostLoss, RECORD_HEADER_LEN,
    RECORD_MAGIC, RECORD_TYPE_DEVICE_TABLE, RECORD_TYPE_FIRMWARE_FRAME, RECORD_TYPE_HOST_LOSS,
    RECORD_VERSION,
};

#[cfg(feature = "zstd")]
pub use zstd::ZstdWriter;
