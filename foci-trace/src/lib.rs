pub mod args;
pub mod capture_file;
pub mod clock;
pub mod record;
pub mod usb;

// Re-export foci-trace-proto as the protocol module for compatibility.
pub use foci_trace_proto as protocol;
