//! FOCI trace capture file format reader, writer, and monotonic clock.

pub mod clock;
pub mod file;
pub mod reader;
pub mod writer;

#[cfg(feature = "zstd")]
pub mod zstd;

// Re-export key items for convenience.
pub use clock::{CaptureClock, ClockError};
pub use file::{open_capture, parse_capture, read_capture, Capture, CaptureRecord};
pub use reader::{CaptureError, CaptureReader};
pub use writer::{
    CaptureWriter, FILE_HEADER_LEN, FILE_MAGIC, FILE_VERSION, RECORD_HEADER_LEN, RECORD_MAGIC,
    RECORD_TYPE_DEVICE_TABLE, RECORD_TYPE_FIRMWARE_FRAME, RECORD_VERSION,
};

#[cfg(feature = "zstd")]
pub use zstd::ZstdWriter;
