//! FOCI trace wire protocol: frame header, assembler, and typed records.
//!
//! This crate defines the wire format for FOCI trace frames and provides tools to parse and
//! assemble them from streaming data. It has no I/O dependencies and can be used in both host and
//! embedded contexts.

mod assembler;
mod header;

pub use assembler::FrameAssembler;
pub use header::{FRAME_HEADER_LEN, FRAME_MAGIC, FrameHeader, ProtocolError};
