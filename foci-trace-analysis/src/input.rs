//! Decoded capture events consumed by the analysis.

use foci_trace_proto::{Frame, FrameHeader};

/// One decoded item of a capture, in file order.
#[derive(Debug, Clone, PartialEq)]
pub enum CaptureEvent {
    /// Device table record.
    Device {
        /// Device index within the capture.
        device: u16,
        /// USB path of the device.
        usb_path: String,
        /// Product string.
        product: String,
        /// Serial number string.
        serial: String,
    },
    /// Successfully decoded firmware frame.
    Frame {
        /// Device index within the capture.
        device: u16,
        /// Host receive time in nanoseconds.
        host_ns: u64,
        /// Decoded frame.
        frame: Frame,
    },
    /// Frame the decoder preserved without interpreting.
    Opaque {
        /// Device index within the capture.
        device: u16,
        /// Host receive time in nanoseconds.
        host_ns: u64,
        /// Frame header.
        header: FrameHeader,
        /// Why the frame stayed opaque.
        reason: String,
    },
    /// Record that failed to decode.
    DecodeError {
        /// Device index within the capture.
        device: u16,
        /// Host receive time in nanoseconds.
        host_ns: u64,
        /// Decoder failure description.
        reason: String,
    },
    /// Host-side loss counters for an interval.
    HostLoss {
        /// Device index within the capture.
        device: u16,
        /// Interval start in host nanoseconds.
        interval_start_ns: u64,
        /// Interval end in host nanoseconds.
        host_ns: u64,
        /// Frames dropped by channel overflow.
        channel_drops: u64,
        /// Bytes discarded while resynchronizing.
        resync_bytes: u64,
        /// USB read errors.
        usb_errors: u64,
    },
    /// Capture ended mid-record.
    Truncated {
        /// Bytes of the incomplete trailing record.
        tail_bytes: usize,
    },
}
