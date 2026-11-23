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
    /// Returns an error if the data is too short, the magic is wrong, or the header length is
    /// unsupported.
    pub fn parse(data: &[u8]) -> Result<Self, ProtocolError> {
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

        Ok(Self {
            protocol_version: data[4],
            header_len,
            frame_type: data[6],
            flags: data[7],
            payload_len: u16::from_le_bytes(data[8..10].try_into().unwrap()),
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
