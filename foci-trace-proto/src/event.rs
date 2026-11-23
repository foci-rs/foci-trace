//! Event trace frame payloads.
//!
//! Event frames capture structured log events with a level, subsystem, event ID, and up to four
//! integer arguments. They are used for commissioning state transitions, phase boundaries, and
//! other infrequent diagnostic events.

use crate::frame::DecodeError;
use crate::header::FrameHeader;

/// Decoded Event frame payload.
///
/// Event frames carry structured log events with a severity level, subsystem identifier, event ID,
/// and up to four signed integer arguments. The firmware vocabulary defines symbolic names for
/// subsystems and event IDs, but the decoder returns raw numeric values.
#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize))]
pub struct Event {
    pub level: u8,
    pub subsystem_id: u8,
    pub event_id: u16,
    pub arg_count: u8,
    #[cfg_attr(feature = "serde", serde(skip))]
    pub args: [i32; 4],
}

impl Event {
    /// Decode an Event frame payload.
    ///
    /// Returns an error if the payload is too short. Event frames are fixed at 24 bytes across all
    /// protocol versions.
    pub(crate) fn decode(header: &FrameHeader, payload: &[u8]) -> Result<Self, DecodeError> {
        const EVENT_LEN: usize = 24;

        if payload.len() < EVENT_LEN {
            return Err(DecodeError::PayloadTooShort {
                frame_type: header.frame_type,
                need: EVENT_LEN,
                got: payload.len(),
            });
        }

        let level = payload[0];
        let subsystem_id = payload[1];
        let event_id = u16::from_le_bytes(payload[2..4].try_into().unwrap());
        let arg_count = payload[4];

        // Arguments at offset 8 (4 bytes reserved at offset 4-8)
        let args = [
            i32::from_le_bytes(payload[8..12].try_into().unwrap()),
            i32::from_le_bytes(payload[12..16].try_into().unwrap()),
            i32::from_le_bytes(payload[16..20].try_into().unwrap()),
            i32::from_le_bytes(payload[20..24].try_into().unwrap()),
        ];

        Ok(Self {
            level,
            subsystem_id,
            event_id,
            arg_count,
            args,
        })
    }
}
