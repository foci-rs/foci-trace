//! FOCI trace wire protocol: frame header, assembler, and typed records.
//!
//! This crate defines the wire format for FOCI trace frames and provides tools to parse and
//! assemble them from streaming data. It has no I/O dependencies and can be used in both host and
//! embedded contexts.

mod assembler;
mod control_state;
mod critical;
mod event;
mod frame;
mod header;
mod metadata;
mod status;

pub mod vocabulary_generated;

pub use assembler::FrameAssembler;
pub use control_state::ControlState;
pub use critical::{ControlDetail, Critical, CurrentPath};
pub use event::Event;
pub use frame::{DecodeError, Frame, FrameBody, OpaqueReason, decode_frame};
pub use header::{FRAME_HEADER_LEN, FRAME_MAGIC, FrameHeader, ProtocolError};
pub use metadata::{Metadata, MetadataSource};
pub use status::Status;
