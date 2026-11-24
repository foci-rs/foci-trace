//! Frame envelope builder.

/// Critical frame type.
pub const FRAME_TYPE_CRITICAL: u8 = 1;
/// Control-detail frame type.
pub const FRAME_TYPE_CONTROL_DETAIL: u8 = 2;
/// Status frame type.
pub const FRAME_TYPE_STATUS: u8 = 3;
/// Event frame type.
pub const FRAME_TYPE_EVENT: u8 = 4;
/// Metadata frame type.
pub const FRAME_TYPE_METADATA: u8 = 5;
/// Current-path frame type.
pub const FRAME_TYPE_CURRENT_PATH: u8 = 6;
/// Control-state frame type.
pub const FRAME_TYPE_CONTROL_STATE: u8 = 10;

/// Source kind of board-level frames.
pub const SOURCE_KIND_BOARD: u8 = 0;
/// Source kind of FOC channel frames.
pub const SOURCE_KIND_FOCI: u8 = 1;
/// Source kind of USB frames.
pub const SOURCE_KIND_USB: u8 = 2;
/// Source index of sources without an index.
pub const SOURCE_INDEX_NA: u8 = 255;

/// Header flag: the firmware dropped frames before this one.
pub const FLAG_DROP_GAP_BEFORE_THIS_FRAME: u8 = 1 << 0;
/// Header flag: the payload was truncated by the firmware.
pub const FLAG_PAYLOAD_TRUNCATED: u8 = 1 << 1;

const HEADER_LEN: usize = 32;

/// Builds the bytes of one FTRC frame: a 32-byte envelope followed by the payload.
#[derive(Debug, Clone)]
pub struct FrameBuilder {
    protocol_version: u8,
    frame_type: u8,
    flags: u8,
    source_kind: u8,
    source_index: u8,
    sequence: u32,
    ticks: u64,
    boot_id: u32,
    payload: Vec<u8>,
}

impl FrameBuilder {
    /// Starts a frame of `frame_type` for `protocol_version` with a zero envelope and no payload.
    pub fn new(protocol_version: u8, frame_type: u8) -> Self {
        Self {
            protocol_version,
            frame_type,
            flags: 0,
            source_kind: SOURCE_KIND_FOCI,
            source_index: 0,
            sequence: 0,
            ticks: 0,
            boot_id: 0,
            payload: Vec::new(),
        }
    }

    /// Sets the source kind and index.
    pub fn source(mut self, kind: u8, index: u8) -> Self {
        self.source_kind = kind;
        self.source_index = index;
        self
    }

    /// Sets the per-device sequence number.
    pub fn sequence(mut self, sequence: u32) -> Self {
        self.sequence = sequence;
        self
    }

    /// Sets the device timestamp in ticks.
    pub fn ticks(mut self, ticks: u64) -> Self {
        self.ticks = ticks;
        self
    }

    /// Sets the boot identifier.
    pub fn boot_id(mut self, boot_id: u32) -> Self {
        self.boot_id = boot_id;
        self
    }

    /// Sets the header flags.
    pub fn flags(mut self, flags: u8) -> Self {
        self.flags = flags;
        self
    }

    /// Sets the payload bytes; the header's payload length follows.
    pub fn payload(mut self, payload: impl Into<Vec<u8>>) -> Self {
        self.payload = payload.into();
        self
    }

    /// Returns the frame bytes.
    ///
    /// # Panics
    ///
    /// Panics when the payload is longer than `u16::MAX` bytes.
    pub fn build(&self) -> Vec<u8> {
        let payload_len = u16::try_from(self.payload.len()).expect("payload fits the u16 length");
        let mut frame = Vec::with_capacity(HEADER_LEN + self.payload.len());
        frame.extend_from_slice(b"FTRC");
        frame.push(self.protocol_version);
        frame.push(HEADER_LEN as u8);
        frame.push(self.frame_type);
        frame.push(self.flags);
        frame.extend_from_slice(&payload_len.to_le_bytes());
        frame.push(self.source_kind);
        frame.push(self.source_index);
        frame.extend_from_slice(&self.sequence.to_le_bytes());
        frame.extend_from_slice(&self.ticks.to_le_bytes());
        frame.extend_from_slice(&self.boot_id.to_le_bytes());
        frame.extend_from_slice(&[0; 4]);
        frame.extend_from_slice(&self.payload);
        frame
    }
}
