//! Binary capture file reader for FOCI trace streams.

use std::io::{self, Read};

use crate::writer::{
    FILE_HEADER_LEN, FILE_MAGIC, FILE_VERSION, RECORD_HEADER_LEN, RECORD_MAGIC,
    RECORD_TYPE_DEVICE_TABLE, RECORD_TYPE_FIRMWARE_FRAME, RECORD_TYPE_HOST_LOSS, RECORD_VERSION,
};

pub use crate::writer::{
    RECORD_TYPE_DEVICE_TABLE as RECORD_TYPE_DEVICE_TABLE_CONST,
    RECORD_TYPE_FIRMWARE_FRAME as RECORD_TYPE_FIRMWARE_FRAME_CONST,
    RECORD_TYPE_HOST_LOSS as RECORD_TYPE_HOST_LOSS_CONST,
};

/// Errors that can occur while reading a capture file.
#[derive(Debug, thiserror::Error)]
pub enum CaptureError {
    #[error("IO error: {0}")]
    Io(#[from] io::Error),

    #[error("bad capture magic")]
    BadMagic,

    #[error("unsupported capture file version {0}")]
    UnsupportedVersion(u16),

    #[error("unsupported capture header length {0}")]
    UnsupportedHeaderLength(u16),

    #[error("bad record magic")]
    BadRecordMagic,

    #[error("empty capture")]
    Empty,
}

/// One record from a capture file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CaptureRecord {
    /// Record type discriminator.
    pub record_type: u8,
    /// Device index within the capture.
    pub device_index: u16,
    /// Host-side receive timestamp in nanoseconds.
    pub host_recv_ns: u64,
    /// Record payload.
    pub payload: Vec<u8>,
}

/// Reader for FOCI trace capture files.
///
/// Reads a file header followed by a stream of variable-length records. Unknown record types are
/// skipped automatically. Records with wrong version, non-zero flags, or unexpected header length
/// are also skipped.
pub struct CaptureReader<R> {
    source: R,
    file_version: u16,
    start_unix_ns: u64,
    start_mono_ns: u64,
    truncated_tail_bytes: usize,
    done: bool,
}

impl<R: Read> CaptureReader<R> {
    /// Creates a new reader and parses the file header.
    ///
    /// Returns an error if the input is empty, the magic is wrong, the version is unsupported, or
    /// the header length is unexpected.
    pub fn new(mut source: R) -> Result<Self, CaptureError> {
        let mut header = [0u8; FILE_HEADER_LEN as usize];
        let mut total = 0;
        loop {
            match source.read(&mut header[total..]) {
                Ok(0) => {
                    // EOF
                    if total == 0 {
                        return Err(CaptureError::Empty);
                    }
                    // Got some bytes but not a full header; this is a truncated header
                    return Err(CaptureError::BadMagic);
                }
                Ok(n) => {
                    total += n;
                    if total == FILE_HEADER_LEN as usize {
                        break;
                    }
                }
                Err(e) if e.kind() == io::ErrorKind::Interrupted => {
                    // Retry on interrupt
                    continue;
                }
                Err(e) => return Err(CaptureError::Io(e)),
            }
        }

        let magic = u32::from_le_bytes(header[0..4].try_into().unwrap());
        if magic != FILE_MAGIC {
            return Err(CaptureError::BadMagic);
        }

        let file_version = u16::from_le_bytes(header[4..6].try_into().unwrap());
        if file_version != FILE_VERSION {
            return Err(CaptureError::UnsupportedVersion(file_version));
        }

        let header_len = u16::from_le_bytes(header[6..8].try_into().unwrap());
        if header_len != FILE_HEADER_LEN {
            return Err(CaptureError::UnsupportedHeaderLength(header_len));
        }

        let start_unix_ns = u64::from_le_bytes(header[8..16].try_into().unwrap());
        let start_mono_ns = u64::from_le_bytes(header[16..24].try_into().unwrap());

        Ok(Self {
            source,
            file_version,
            start_unix_ns,
            start_mono_ns,
            truncated_tail_bytes: 0,
            done: false,
        })
    }

    /// Returns the file format version.
    pub fn file_version(&self) -> u16 {
        self.file_version
    }

    /// Returns the UNIX-epoch start time in nanoseconds.
    pub fn start_unix_ns(&self) -> u64 {
        self.start_unix_ns
    }

    /// Returns the monotonic start time in nanoseconds.
    pub fn start_mono_ns(&self) -> u64 {
        self.start_mono_ns
    }

    /// Returns the number of truncated tail bytes encountered during reading.
    ///
    /// If this is non-zero after iteration completes, the capture file was truncated mid-record.
    pub fn truncated_tail_bytes(&self) -> usize {
        self.truncated_tail_bytes
    }

    /// Returns an iterator over known records, skipping unknown record types and malformed records.
    pub fn records(&mut self) -> RecordIterator<'_, R> {
        RecordIterator { reader: self }
    }
}

/// Iterator over capture records.
pub struct RecordIterator<'a, R> {
    reader: &'a mut CaptureReader<R>,
}

impl<'a, R: Read> Iterator for RecordIterator<'a, R> {
    type Item = Result<CaptureRecord, CaptureError>;

    fn next(&mut self) -> Option<Self::Item> {
        if self.reader.done {
            return None;
        }

        loop {
            // Read record header using read() to track partial bytes
            let mut header = [0u8; RECORD_HEADER_LEN as usize];
            let mut total = 0;
            loop {
                match self.reader.source.read(&mut header[total..]) {
                    Ok(0) => {
                        // EOF
                        if total > 0 {
                            self.reader.truncated_tail_bytes = total;
                        }
                        self.reader.done = true;
                        return None;
                    }
                    Ok(n) => {
                        total += n;
                        if total == RECORD_HEADER_LEN as usize {
                            break;
                        }
                    }
                    Err(e) if e.kind() == io::ErrorKind::Interrupted => {
                        // Retry on interrupt
                        continue;
                    }
                    Err(e) => {
                        self.reader.done = true;
                        return Some(Err(CaptureError::Io(e)));
                    }
                }
            }

            let magic = u32::from_le_bytes(header[0..4].try_into().unwrap());
            if magic != RECORD_MAGIC {
                self.reader.done = true;
                return Some(Err(CaptureError::BadRecordMagic));
            }

            let version = header[4];
            let record_type = header[5];
            let header_len = u16::from_le_bytes(header[6..8].try_into().unwrap());
            let device_index = u16::from_le_bytes(header[8..10].try_into().unwrap());
            let flags = u16::from_le_bytes(header[10..12].try_into().unwrap());
            let host_recv_ns = u64::from_le_bytes(header[12..20].try_into().unwrap());
            let payload_len = u32::from_le_bytes(header[20..24].try_into().unwrap());

            // Read payload using read() to track partial bytes
            let mut payload = vec![0u8; payload_len as usize];
            let mut total = 0;
            // Skip the read loop if payload_len is 0 to avoid interpreting Ok(0) as EOF
            if payload_len > 0 {
                loop {
                    match self.reader.source.read(&mut payload[total..]) {
                        Ok(0) => {
                            // EOF with partial payload
                            self.reader.truncated_tail_bytes = RECORD_HEADER_LEN as usize + total;
                            self.reader.done = true;
                            return None;
                        }
                        Ok(n) => {
                            total += n;
                            if total == payload_len as usize {
                                break;
                            }
                        }
                        Err(e) if e.kind() == io::ErrorKind::Interrupted => {
                            // Retry on interrupt
                            continue;
                        }
                        Err(e) => {
                            self.reader.done = true;
                            return Some(Err(CaptureError::Io(e)));
                        }
                    }
                }
            }

            // Skip records with wrong version, non-zero flags, or unexpected header length
            if version != RECORD_VERSION || flags != 0 || header_len != RECORD_HEADER_LEN {
                continue;
            }

            // Skip unknown record types
            if record_type != RECORD_TYPE_DEVICE_TABLE
                && record_type != RECORD_TYPE_FIRMWARE_FRAME
                && record_type != RECORD_TYPE_HOST_LOSS
            {
                continue;
            }

            return Some(Ok(CaptureRecord {
                record_type,
                device_index,
                host_recv_ns,
                payload,
            }));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{self, Cursor};

    /// A `Read` impl that returns at most one byte per `read()` call.
    struct OneByteReader<R> {
        inner: R,
    }

    impl<R: Read> Read for OneByteReader<R> {
        fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
            if buf.is_empty() {
                return Ok(0);
            }
            let mut single = [0u8; 1];
            match self.inner.read(&mut single) {
                Ok(0) => Ok(0),
                Ok(_) => {
                    buf[0] = single[0];
                    Ok(1)
                }
                Err(e) => Err(e),
            }
        }
    }

    #[test]
    fn test_empty_capture() {
        let data = Vec::new();
        let result = CaptureReader::new(Cursor::new(data));
        assert!(matches!(result, Err(CaptureError::Empty)));
    }

    #[test]
    fn test_one_byte_at_a_time_empty() {
        let data = Vec::new();
        let reader = OneByteReader {
            inner: Cursor::new(data),
        };
        let result = CaptureReader::new(reader);
        assert!(matches!(result, Err(CaptureError::Empty)));
    }

    #[test]
    fn test_one_byte_at_a_time_short_header() {
        // 15 bytes, less than the required 32-byte header
        let data = vec![0xAAu8; 15];
        let reader = OneByteReader {
            inner: Cursor::new(data),
        };
        let result = CaptureReader::new(reader);
        // Should be a short header error (not Empty, because we got some bytes)
        assert!(matches!(result, Err(CaptureError::BadMagic)));
    }

    #[test]
    fn test_one_byte_at_a_time_valid_capture() {
        // Build a valid file header + one firmware frame record
        let mut data = vec![0u8; FILE_HEADER_LEN as usize];
        data[0..4].copy_from_slice(&FILE_MAGIC.to_le_bytes());
        data[4..6].copy_from_slice(&FILE_VERSION.to_le_bytes());
        data[6..8].copy_from_slice(&FILE_HEADER_LEN.to_le_bytes());
        data[8..16].copy_from_slice(&1000u64.to_le_bytes());
        data[16..24].copy_from_slice(&2000u64.to_le_bytes());

        // Add a firmware frame record
        data.extend_from_slice(&RECORD_MAGIC.to_le_bytes());
        data.push(RECORD_VERSION);
        data.push(RECORD_TYPE_FIRMWARE_FRAME);
        data.extend_from_slice(&RECORD_HEADER_LEN.to_le_bytes());
        data.extend_from_slice(&0u16.to_le_bytes()); // device_index
        data.extend_from_slice(&0u16.to_le_bytes()); // flags
        data.extend_from_slice(&3000u64.to_le_bytes()); // host_recv_ns
        data.extend_from_slice(&10u32.to_le_bytes()); // payload_len
        data.extend_from_slice(&0u64.to_le_bytes()); // reserved
        data.extend_from_slice(&[0xBB; 10]); // payload

        let reader = OneByteReader {
            inner: Cursor::new(data),
        };
        let mut capture = CaptureReader::new(reader).expect("parse header");
        assert_eq!(capture.file_version(), FILE_VERSION);
        assert_eq!(capture.start_unix_ns(), 1000);
        assert_eq!(capture.start_mono_ns(), 2000);

        let records: Vec<_> = capture.records().collect();
        assert_eq!(records.len(), 1);
        let record = records[0].as_ref().expect("valid record");
        assert_eq!(record.record_type, RECORD_TYPE_FIRMWARE_FRAME);
        assert_eq!(record.device_index, 0);
        assert_eq!(record.host_recv_ns, 3000);
        assert_eq!(record.payload.len(), 10);
        assert_eq!(record.payload, vec![0xBB; 10]);
    }

    #[test]
    fn test_bad_magic() {
        let mut data = vec![0u8; FILE_HEADER_LEN as usize];
        data[0..4].copy_from_slice(&0xDEADBEEFu32.to_le_bytes());
        let result = CaptureReader::new(Cursor::new(data));
        assert!(matches!(result, Err(CaptureError::BadMagic)));
    }

    #[test]
    fn test_unsupported_version() {
        let mut data = vec![0u8; FILE_HEADER_LEN as usize];
        data[0..4].copy_from_slice(&FILE_MAGIC.to_le_bytes());
        data[4..6].copy_from_slice(&99u16.to_le_bytes());
        data[6..8].copy_from_slice(&FILE_HEADER_LEN.to_le_bytes());
        let result = CaptureReader::new(Cursor::new(data));
        assert!(matches!(result, Err(CaptureError::UnsupportedVersion(99))));
    }

    #[test]
    fn test_header_only() {
        let mut data = vec![0u8; FILE_HEADER_LEN as usize];
        data[0..4].copy_from_slice(&FILE_MAGIC.to_le_bytes());
        data[4..6].copy_from_slice(&FILE_VERSION.to_le_bytes());
        data[6..8].copy_from_slice(&FILE_HEADER_LEN.to_le_bytes());
        data[8..16].copy_from_slice(&1234u64.to_le_bytes());
        data[16..24].copy_from_slice(&5678u64.to_le_bytes());

        let mut reader = CaptureReader::new(Cursor::new(data)).expect("parse header");
        assert_eq!(reader.file_version(), FILE_VERSION);
        assert_eq!(reader.start_unix_ns(), 1234);
        assert_eq!(reader.start_mono_ns(), 5678);
        assert_eq!(reader.truncated_tail_bytes(), 0);

        let records: Vec<_> = reader.records().collect();
        assert_eq!(records.len(), 0);
    }

    #[test]
    fn test_truncated_header_at_5_bytes() {
        // Create a valid file header + partial record header (5 bytes)
        let mut data = vec![0u8; FILE_HEADER_LEN as usize];
        data[0..4].copy_from_slice(&FILE_MAGIC.to_le_bytes());
        data[4..6].copy_from_slice(&FILE_VERSION.to_le_bytes());
        data[6..8].copy_from_slice(&FILE_HEADER_LEN.to_le_bytes());
        data[8..16].copy_from_slice(&1000u64.to_le_bytes());
        data[16..24].copy_from_slice(&2000u64.to_le_bytes());

        // Append 5 bytes of a record header (truncated)
        data.extend_from_slice(&[0xAA, 0xBB, 0xCC, 0xDD, 0xEE]);

        let mut reader = CaptureReader::new(Cursor::new(data)).expect("parse header");
        let records: Vec<_> = reader.records().collect();
        assert_eq!(records.len(), 0);
        assert_eq!(reader.truncated_tail_bytes(), 5);
    }

    #[test]
    fn test_truncated_header_at_15_bytes() {
        // Create a valid file header + partial record header (15 bytes)
        let mut data = vec![0u8; FILE_HEADER_LEN as usize];
        data[0..4].copy_from_slice(&FILE_MAGIC.to_le_bytes());
        data[4..6].copy_from_slice(&FILE_VERSION.to_le_bytes());
        data[6..8].copy_from_slice(&FILE_HEADER_LEN.to_le_bytes());
        data[8..16].copy_from_slice(&1000u64.to_le_bytes());
        data[16..24].copy_from_slice(&2000u64.to_le_bytes());

        // Append 15 bytes of a record header (truncated)
        data.extend_from_slice(&[0xBB; 15]);

        let mut reader = CaptureReader::new(Cursor::new(data)).expect("parse header");
        let records: Vec<_> = reader.records().collect();
        assert_eq!(records.len(), 0);
        assert_eq!(reader.truncated_tail_bytes(), 15);
    }

    #[test]
    fn test_truncated_payload_at_half() {
        // Create a valid file header + complete record header + partial payload
        let mut data = vec![0u8; FILE_HEADER_LEN as usize];
        data[0..4].copy_from_slice(&FILE_MAGIC.to_le_bytes());
        data[4..6].copy_from_slice(&FILE_VERSION.to_le_bytes());
        data[6..8].copy_from_slice(&FILE_HEADER_LEN.to_le_bytes());
        data[8..16].copy_from_slice(&1000u64.to_le_bytes());
        data[16..24].copy_from_slice(&2000u64.to_le_bytes());

        // Append a complete record header
        data.extend_from_slice(&RECORD_MAGIC.to_le_bytes()); // magic
        data.push(RECORD_VERSION); // version
        data.push(RECORD_TYPE_FIRMWARE_FRAME); // type
        data.extend_from_slice(&RECORD_HEADER_LEN.to_le_bytes()); // header_len
        data.extend_from_slice(&0u16.to_le_bytes()); // device_index
        data.extend_from_slice(&0u16.to_le_bytes()); // flags
        data.extend_from_slice(&3000u64.to_le_bytes()); // host_recv_ns
        let payload_len = 100u32;
        data.extend_from_slice(&payload_len.to_le_bytes()); // payload_len
        data.extend_from_slice(&0u64.to_le_bytes()); // reserved

        // Append only half of the expected payload
        data.extend_from_slice(&[0xCC; 50]);

        let mut reader = CaptureReader::new(Cursor::new(data)).expect("parse header");
        let records: Vec<_> = reader.records().collect();
        assert_eq!(records.len(), 0);
        // Should be: full header (24 bytes) + partial payload (50 bytes) = 74
        assert_eq!(
            reader.truncated_tail_bytes(),
            RECORD_HEADER_LEN as usize + 50
        );
    }
}
