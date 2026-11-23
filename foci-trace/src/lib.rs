pub mod args;
pub mod decode;
pub mod record;

// Re-export foci-trace-proto as the protocol module for compatibility.
pub use foci_trace_proto as protocol;

// Re-export foci-trace-capture modules for backward compatibility.
pub use foci_trace_capture::clock;
pub use foci_trace_capture::writer as capture_file;

// Re-export foci-trace-usb as the usb module for backward compatibility.
pub use foci_trace_usb as usb;
