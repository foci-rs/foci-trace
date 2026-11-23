pub mod args;
pub mod record;
pub mod usb;

// Re-export foci-trace-proto as the protocol module for compatibility.
pub use foci_trace_proto as protocol;

// Re-export foci-trace-capture modules for backward compatibility.
pub use foci_trace_capture::clock;
pub use foci_trace_capture::writer as capture_file;
