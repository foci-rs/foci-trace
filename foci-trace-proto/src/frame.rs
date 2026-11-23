//! Typed frame decoding.
//!
//! This module provides the main `decode_frame` function that parses raw frame bytes into typed
//! Rust structures. Unknown frame types or unsupported protocol versions are returned as
//! `FrameBody::Opaque`.

use bytes::Bytes;
use thiserror::Error;

use crate::control_state::ControlState;
use crate::critical::{ControlDetail, Critical, CurrentPath};
use crate::event::Event;
use crate::header::{
    FRAME_TYPE_CONTROL_DETAIL, FRAME_TYPE_CONTROL_STATE, FRAME_TYPE_CRITICAL,
    FRAME_TYPE_CURRENT_PATH, FRAME_TYPE_EVENT, FRAME_TYPE_METADATA, FRAME_TYPE_STATUS, FrameHeader,
    ProtocolError,
};
use crate::metadata::Metadata;
use crate::status::Status;

/// Supported protocol versions.
///
/// This list matches the Python decoder's `SUPPORTED_PROTOCOL_VERSIONS`. Frames with protocol
/// versions not in this set are rejected with `DecodeError::Header(UnsupportedVersion)`.
const SUPPORTED_PROTOCOL_VERSIONS: &[u8] = &[
    1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15, 16, 17, 18, 19, 20, 21, 22, 23, 24, 25,
];

/// Errors that can occur during frame decoding.
#[derive(Debug, Error)]
pub enum DecodeError {
    /// Frame bytes are shorter than the header.
    #[error("frame truncated (need >= 32 bytes, got {0})")]
    Truncated(usize),

    /// Header parsing failed.
    #[error("header parse failed: {0}")]
    Header(#[from] ProtocolError),

    /// Payload is too short for the declared frame type and protocol version.
    #[error("payload too short for frame type {frame_type}: need {need} bytes, got {got}")]
    PayloadTooShort {
        frame_type: u8,
        need: usize,
        got: usize,
    },
}

/// Reason a frame could not be fully decoded.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum OpaqueReason {
    /// Frame type is not yet implemented in this crate.
    UnknownFrameType,
    /// Protocol version is not supported.
    UnsupportedVersion,
}

/// Decoded frame body, discriminated by frame type.
#[derive(Debug, Clone, PartialEq)]
pub enum FrameBody {
    /// Critical motion-control snapshot.
    Critical(Critical),
    /// Current-path intermediate values.
    CurrentPath(CurrentPath),
    /// Control-loop intermediate values.
    ControlDetail(ControlDetail),
    /// Status diagnostic counters.
    Status(Status),
    /// Event log entry.
    Event(Event),
    /// Metadata capture configuration.
    Metadata(Metadata),
    /// Control-state parameter snapshot.
    ControlState(ControlState),
    /// Frame type not yet implemented or protocol version unsupported.
    Opaque {
        reason: OpaqueReason,
        payload: Bytes,
    },
}

/// Decoded trace frame.
///
/// Every decoded frame carries its parsed header and a typed or opaque body.
#[derive(Debug, Clone, PartialEq)]
pub struct Frame {
    pub header: FrameHeader,
    pub body: FrameBody,
}

/// Decode one complete trace frame from raw bytes.
///
/// Returns an error if the frame is truncated, the header is invalid, or the payload is too short
/// for the declared frame type and protocol version. Unknown frame types or unsupported protocol
/// versions are returned as `FrameBody::Opaque`.
pub fn decode_frame(data: &[u8]) -> Result<Frame, DecodeError> {
    if data.len() < 32 {
        return Err(DecodeError::Truncated(data.len()));
    }

    let header = FrameHeader::parse(data)?;
    let payload_start = usize::from(header.header_len);
    let payload_end = payload_start + usize::from(header.payload_len);

    if data.len() < payload_end {
        return Err(DecodeError::Truncated(data.len()));
    }

    let payload = &data[payload_start..payload_end];

    // Check protocol version support
    if !SUPPORTED_PROTOCOL_VERSIONS.contains(&header.protocol_version) {
        return Ok(Frame {
            header,
            body: FrameBody::Opaque {
                reason: OpaqueReason::UnsupportedVersion,
                payload: Bytes::copy_from_slice(payload),
            },
        });
    }

    let body = match header.frame_type {
        FRAME_TYPE_CRITICAL => FrameBody::Critical(Critical::decode(&header, payload)?),
        FRAME_TYPE_CURRENT_PATH => FrameBody::CurrentPath(CurrentPath::decode(&header, payload)?),
        FRAME_TYPE_CONTROL_DETAIL => {
            FrameBody::ControlDetail(ControlDetail::decode(&header, payload)?)
        }
        FRAME_TYPE_STATUS => FrameBody::Status(Status::decode(&header, payload)?),
        FRAME_TYPE_EVENT => FrameBody::Event(Event::decode(&header, payload)?),
        FRAME_TYPE_METADATA => FrameBody::Metadata(Metadata::decode(&header, payload)?),
        FRAME_TYPE_CONTROL_STATE => {
            FrameBody::ControlState(ControlState::decode(&header, payload)?)
        }
        _ => FrameBody::Opaque {
            reason: OpaqueReason::UnknownFrameType,
            payload: Bytes::copy_from_slice(payload),
        },
    };

    Ok(Frame { header, body })
}
