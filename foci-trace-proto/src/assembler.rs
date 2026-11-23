use bytes::{Buf, Bytes, BytesMut};

use crate::header::{FRAME_HEADER_LEN, FRAME_MAGIC, FrameHeader, ProtocolError};

/// Assembles complete frames from streaming data.
#[derive(Debug, Default)]
pub struct FrameAssembler {
    buffer: BytesMut,
    discarded_bytes: u64,
}

impl FrameAssembler {
    /// Create a new frame assembler.
    pub fn new() -> Self {
        Self {
            buffer: BytesMut::with_capacity(8192),
            discarded_bytes: 0,
        }
    }

    /// Push new data into the assembler and extract complete frames.
    ///
    /// Returns all complete frames found in the buffer. Partial frames remain buffered.
    pub fn push(&mut self, data: &[u8]) -> Result<Vec<Bytes>, ProtocolError> {
        self.buffer.extend_from_slice(data);
        let mut frames = Vec::new();

        loop {
            self.resync_to_magic();
            if self.buffer.len() < FRAME_HEADER_LEN {
                break;
            }

            let header = match FrameHeader::parse(&self.buffer[..FRAME_HEADER_LEN]) {
                Ok(header) => header,
                Err(_) => {
                    self.buffer.advance(1);
                    self.discarded_bytes = self.discarded_bytes.saturating_add(1);
                    continue;
                }
            };
            let frame_len = header.frame_len();
            if self.buffer.len() < frame_len {
                break;
            }

            frames.push(self.buffer.split_to(frame_len).freeze());
        }

        if self.buffer.capacity() > 1_048_576 && self.buffer.is_empty() {
            self.buffer = BytesMut::with_capacity(8192);
        }

        Ok(frames)
    }

    /// Take and reset the count of bytes discarded during resyncing.
    pub fn take_discarded_bytes(&mut self) -> u64 {
        let discarded = self.discarded_bytes;
        self.discarded_bytes = 0;
        discarded
    }

    /// Clear the buffer and count all bytes as discarded.
    pub fn clear(&mut self) {
        self.discarded_bytes = self
            .discarded_bytes
            .saturating_add(u64::try_from(self.buffer.len()).unwrap_or(u64::MAX));
        self.buffer.clear();
    }

    fn resync_to_magic(&mut self) {
        if self.buffer.len() < FRAME_MAGIC.len() {
            return;
        }
        if &self.buffer[..FRAME_MAGIC.len()] == FRAME_MAGIC {
            return;
        }

        if let Some(offset) = self
            .buffer
            .windows(FRAME_MAGIC.len())
            .position(|window| window == FRAME_MAGIC)
        {
            self.buffer.advance(offset);
            self.discarded_bytes = self
                .discarded_bytes
                .saturating_add(u64::try_from(offset).unwrap_or(u64::MAX));
            return;
        }

        let keep = FRAME_MAGIC.len() - 1;
        let discard = self.buffer.len().saturating_sub(keep);
        self.buffer.advance(discard);
        self.discarded_bytes = self
            .discarded_bytes
            .saturating_add(u64::try_from(discard).unwrap_or(u64::MAX));
    }
}
