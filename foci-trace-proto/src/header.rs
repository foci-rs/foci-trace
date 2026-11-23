use thiserror::Error;

/// Length of the wire frame header in bytes.
pub const FRAME_HEADER_LEN: usize = 32;

/// Magic bytes identifying a FOCI trace frame.
pub const FRAME_MAGIC: &[u8; 4] = b"FTRC";

/// Errors that can occur during protocol parsing.
#[derive(Debug, Error)]
pub enum ProtocolError {
    #[error("bad FTRC magic")]
    BadMagic,
    #[error("unsupported FTRC header length {0}")]
    UnsupportedHeaderLength(u8),
    #[error("truncated FTRC header")]
    TruncatedHeader,
    #[error("payload length {0} exceeds maximum {1} for frame type {2}")]
    PayloadLengthTooLarge(u16, usize, u8),
}

/// Frame type discriminators.
pub const FRAME_TYPE_CRITICAL: u8 = 1;
pub const FRAME_TYPE_CONTROL_DETAIL: u8 = 2;
pub const FRAME_TYPE_STATUS: u8 = 3;
pub const FRAME_TYPE_EVENT: u8 = 4;
pub const FRAME_TYPE_METADATA: u8 = 5;
pub const FRAME_TYPE_CURRENT_PATH: u8 = 6;
pub const FRAME_TYPE_CONTROL_STATE: u8 = 10;

/// Maximum payload length for a frame type.
///
/// Returns the maximum payload bytes a frame of the given type may declare. Unknown types use the
/// generic firmware buffer capacity bound. These limits are conservative: they accept every
/// payload length a real firmware frame can produce, while rejecting obviously corrupt headers
/// that would block later frames.
pub fn max_payload_len(frame_type: u8) -> usize {
    match frame_type {
        FRAME_TYPE_CRITICAL => 96,
        FRAME_TYPE_CONTROL_DETAIL => 28,
        FRAME_TYPE_STATUS => 48,
        FRAME_TYPE_EVENT => 24,
        FRAME_TYPE_METADATA => 192,
        FRAME_TYPE_CURRENT_PATH => 16,
        FRAME_TYPE_CONTROL_STATE => 88,
        _ => 224,
    }
}

/// Wire frame header.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FrameHeader {
    /// Protocol version number.
    pub protocol_version: u8,
    /// Length of the header in bytes.
    pub header_len: u8,
    /// Frame type discriminator.
    pub frame_type: u8,
    /// Frame flags.
    pub flags: u8,
    /// Length of the payload in bytes.
    pub payload_len: u16,
    /// Source kind (task, ISR, etc.).
    pub source_kind: u8,
    /// Source index within kind.
    pub source_index: u8,
    /// Frame sequence number.
    pub sequence: u32,
    /// Timestamp in device ticks.
    pub timestamp_ticks: u64,
    /// Device boot identifier.
    pub boot_id: u32,
}

impl FrameHeader {
    /// Parse a frame header from raw bytes.
    ///
    /// Returns an error if the data is too short, the magic is wrong, the header length is
    /// unsupported, or the payload length exceeds the maximum for the frame type.
    pub fn parse(data: &[u8]) -> Result<Self, ProtocolError> {
        Self::parse_internal(data, true)
    }

    /// Parse a frame header without checking payload length bounds.
    ///
    /// Used by decode_frame to defer payload length checking until after the protocol
    /// version is known. For unsupported versions, oversized payloads are kept opaque
    /// instead of being rejected.
    pub(crate) fn parse_unchecked(data: &[u8]) -> Result<Self, ProtocolError> {
        Self::parse_internal(data, false)
    }

    fn parse_internal(data: &[u8], check_payload_bounds: bool) -> Result<Self, ProtocolError> {
        if data.len() < FRAME_HEADER_LEN {
            return Err(ProtocolError::TruncatedHeader);
        }
        if &data[0..4] != FRAME_MAGIC {
            return Err(ProtocolError::BadMagic);
        }
        let header_len = data[5];
        if usize::from(header_len) != FRAME_HEADER_LEN {
            return Err(ProtocolError::UnsupportedHeaderLength(header_len));
        }

        let frame_type = data[6];
        let payload_len = u16::from_le_bytes(data[8..10].try_into().unwrap());
        if check_payload_bounds {
            let max_len = max_payload_len(frame_type);
            if usize::from(payload_len) > max_len {
                return Err(ProtocolError::PayloadLengthTooLarge(
                    payload_len,
                    max_len,
                    frame_type,
                ));
            }
        }

        Ok(Self {
            protocol_version: data[4],
            header_len,
            frame_type,
            flags: data[7],
            payload_len,
            source_kind: data[10],
            source_index: data[11],
            sequence: u32::from_le_bytes(data[12..16].try_into().unwrap()),
            timestamp_ticks: u64::from_le_bytes(data[16..24].try_into().unwrap()),
            boot_id: u32::from_le_bytes(data[24..28].try_into().unwrap()),
        })
    }

    /// Total length of the frame including header and payload.
    pub fn frame_len(&self) -> usize {
        FRAME_HEADER_LEN + usize::from(self.payload_len)
    }
}
