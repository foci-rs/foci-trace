//! Whole-file capture reading with optional zstd decompression.

use std::io::{self, Cursor, Read};
use std::path::Path;

use crate::reader::{CaptureError, CaptureReader};
use crate::writer::{RECORD_TYPE_DEVICE_TABLE, RECORD_TYPE_FIRMWARE_FRAME};

const ZSTD_MAGIC: [u8; 4] = [0x28, 0xB5, 0x2F, 0xFD];

/// One known record of a capture file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CaptureRecord {
    /// Record type: device table or firmware frame.
    pub record_type: u8,
    /// Index of the USB device the record came from.
    pub device_index: u16,
    /// Host receive time in monotonic nanoseconds.
    pub host_recv_ns: u64,
    /// Record payload; for a firmware frame, one complete trace frame.
    pub payload: Vec<u8>,
}

impl CaptureRecord {
    /// The first metadata frame embedded in a device-table record; `None` for any other
    /// record or a malformed table.
    pub fn device_table_metadata(&self) -> Option<&[u8]> {
        if self.record_type != RECORD_TYPE_DEVICE_TABLE {
            return None;
        }
        let p = self.payload.as_slice();
        let mut at = 0;
        for _ in 0..3 {
            let len = usize::from(u16::from_le_bytes(p.get(at..at + 2)?.try_into().ok()?));
            at += 2 + len;
        }
        let len = u32::from_le_bytes(p.get(at..at + 4)?.try_into().ok()?) as usize;
        p.get(at + 4..at + 4 + len)
    }
}

/// A parsed capture file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Capture {
    /// Capture start in UNIX nanoseconds.
    pub start_unix_ns: u64,
    /// Capture start in monotonic nanoseconds.
    pub start_mono_ns: u64,
    /// Known records in file order; unknown types and versions are skipped.
    pub records: Vec<CaptureRecord>,
    /// Bytes of a partial final record, 0 when the file ends on a record boundary.
    pub truncated_tail_bytes: usize,
}

impl Capture {
    /// The firmware-frame records in file order.
    pub fn firmware_frames(&self) -> impl Iterator<Item = &CaptureRecord> {
        self.records
            .iter()
            .filter(|r| r.record_type == RECORD_TYPE_FIRMWARE_FRAME)
    }
}

/// Opens a capture input stream, automatically decompressing zstd streams when the feature
/// is enabled.
///
/// Peeks the first 4 bytes to detect the zstd frame magic (0x28B52FFD little-endian).
/// When those bytes match and the `zstd` feature is enabled, wraps the stream with a
/// zstd decoder; when they match but the feature is disabled, returns
/// [`io::ErrorKind::Unsupported`]; otherwise passes the stream through unchanged.
///
/// # Errors
///
/// Returns [`io::ErrorKind::Unsupported`] when the input is zstd-compressed but the
/// `zstd` feature was not enabled at compile time.
pub fn open_capture<R: Read + 'static>(mut input: R) -> io::Result<Box<dyn Read>> {
    // Try to read 4 bytes for magic detection
    let mut magic = [0u8; 4];
    let mut bytes_read = 0;
    while bytes_read < 4 {
        match input.read(&mut magic[bytes_read..]) {
            Ok(0) => break, // EOF before 4 bytes
            Ok(n) => bytes_read += n,
            Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
            Err(e) => return Err(e),
        }
    }

    // Create a reader that replays the peeked bytes then continues with the input
    struct PeekableReader<R> {
        peeked: Vec<u8>,
        peek_index: usize,
        inner: R,
    }

    impl<R: Read> Read for PeekableReader<R> {
        fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
            let mut total = 0;

            // First, copy from peeked buffer if available
            if self.peek_index < self.peeked.len() {
                let available = self.peeked.len() - self.peek_index;
                let to_copy = available.min(buf.len());
                buf[..to_copy]
                    .copy_from_slice(&self.peeked[self.peek_index..self.peek_index + to_copy]);
                self.peek_index += to_copy;
                total = to_copy;
            }

            // Then, try to fill the rest from inner reader
            if total < buf.len() {
                match self.inner.read(&mut buf[total..]) {
                    Ok(0) if total == 0 => Ok(0),
                    Ok(n) => Ok(total + n),
                    Err(e) if total > 0 && e.kind() == io::ErrorKind::Interrupted => Ok(total),
                    Err(_e) if total > 0 => Ok(total),
                    Err(e) => Err(e),
                }
            } else {
                Ok(total)
            }
        }
    }

    let peekable = PeekableReader {
        peeked: magic[..bytes_read].to_vec(),
        peek_index: 0,
        inner: input,
    };

    // Check for zstd magic
    if bytes_read == 4 && magic == ZSTD_MAGIC {
        #[cfg(feature = "zstd")]
        {
            use structured_zstd::decoding::StreamingDecoder;
            Ok(Box::new(StreamingDecoder::new(peekable)))
        }
        #[cfg(not(feature = "zstd"))]
        {
            Err(io::Error::new(
                io::ErrorKind::Unsupported,
                "capture is zstd-compressed but the zstd feature is not enabled",
            ))
        }
    } else {
        // Plain capture or not enough bytes for magic detection
        Ok(Box::new(peekable))
    }
}

/// Parses an uncompressed capture held in memory.
///
/// A partial final record ends parsing and is counted in
/// [`Capture::truncated_tail_bytes`], as a capture stopped mid-write leaves one.
///
/// # Errors
///
/// Returns [`CaptureError::BadMagic`] for a wrong file header,
/// [`CaptureError::BadRecordMagic`] when a complete record header lacks the record magic.
pub fn parse_capture(bytes: &[u8]) -> Result<Capture, CaptureError> {
    let mut reader = CaptureReader::new(Cursor::new(bytes))?;
    let start_unix_ns = reader.start_unix_ns();
    let start_mono_ns = reader.start_mono_ns();

    let mut records = Vec::new();
    for record_result in reader.records() {
        let record = record_result?;
        records.push(CaptureRecord {
            record_type: record.record_type,
            device_index: record.device_index,
            host_recv_ns: record.host_recv_ns,
            payload: record.payload,
        });
    }

    let truncated_tail_bytes = reader.truncated_tail_bytes();

    Ok(Capture {
        start_unix_ns,
        start_mono_ns,
        records,
        truncated_tail_bytes,
    })
}

/// Reads a capture file, decompressing it first when it is a zstd stream.
///
/// Compression is detected from the zstd frame magic, not the file name.
///
/// # Errors
///
/// Returns [`CaptureError::Io`] when the file cannot be read, plus io errors for
/// corrupt zstd streams, otherwise as [`parse_capture`].
pub fn read_capture(path: &Path) -> Result<Capture, CaptureError> {
    let file = std::fs::File::open(path)?;
    let mut reader = open_capture(file)?;
    let mut bytes = Vec::new();
    reader.read_to_end(&mut bytes)?;
    parse_capture(&bytes)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::clock::CaptureClock;
    use crate::writer::CaptureWriter;
    use std::io::Cursor;
    use tempfile::NamedTempFile;

    const FRAMES: [&[u8]; 3] = [b"FTRCfirst", b"FTRCsecond-frame", b""];

    fn synthetic_capture() -> Vec<u8> {
        let clock = CaptureClock::new().unwrap();
        let mut out = Cursor::new(Vec::new());
        let mut writer = CaptureWriter::new(&mut out, &clock).unwrap();
        writer
            .write_device_table(0, 10, "1-1.2", "FOCI Ouroboros", "SER1", b"FTRCmeta")
            .unwrap();
        for (k, frame) in FRAMES.iter().enumerate() {
            writer
                .write_firmware_frame(k as u16 % 2, 100 + k as u64, frame)
                .unwrap();
        }
        writer.flush().unwrap();
        out.into_inner()
    }

    fn assert_synthetic(capture: &Capture) {
        assert_eq!(capture.truncated_tail_bytes, 0);
        assert_eq!(capture.records.len(), 4);
        assert_eq!(capture.records[0].record_type, RECORD_TYPE_DEVICE_TABLE);
        assert_eq!(capture.records[0].host_recv_ns, 10);
        assert_eq!(
            capture.records[0].device_table_metadata(),
            Some(&b"FTRCmeta"[..])
        );
        let frames: Vec<&CaptureRecord> = capture.firmware_frames().collect();
        assert_eq!(frames.len(), FRAMES.len());
        for (k, (record, expected)) in frames.iter().zip(FRAMES).enumerate() {
            assert_eq!(record.record_type, RECORD_TYPE_FIRMWARE_FRAME);
            assert_eq!(record.device_index, k as u16 % 2);
            assert_eq!(record.host_recv_ns, 100 + k as u64);
            assert_eq!(record.payload, expected);
        }
    }

    #[test]
    fn plain_capture_round_trips() {
        let temp_file = NamedTempFile::new().unwrap();
        let path = temp_file.path();
        std::fs::write(path, synthetic_capture()).unwrap();

        let capture = read_capture(path).unwrap();

        assert_synthetic(&capture);
    }

    #[cfg(feature = "zstd")]
    #[test]
    fn zstd_capture_round_trips() {
        use structured_zstd::encoding::{CompressionLevel, compress_slice_to_vec};

        let temp_file = NamedTempFile::new().unwrap();
        let path = temp_file.path();
        let compressed =
            compress_slice_to_vec(&synthetic_capture(), CompressionLevel::from_level(3));
        std::fs::write(path, compressed).unwrap();

        let capture = read_capture(path).unwrap();

        assert_synthetic(&capture);
    }

    #[test]
    fn partial_final_record_is_reported_not_fatal() {
        let mut bytes = synthetic_capture();
        bytes.truncate(bytes.len() - 3);

        let capture = parse_capture(&bytes).unwrap();

        assert_eq!(capture.firmware_frames().count(), 2);
        assert_eq!(capture.truncated_tail_bytes, 32 - 3);
    }

    #[test]
    fn bad_file_magic_is_an_error() {
        let mut bytes = synthetic_capture();
        bytes[0] ^= 0xFF;

        assert!(parse_capture(&bytes).is_err());
    }

    #[cfg(not(feature = "zstd"))]
    #[test]
    fn zstd_magic_without_feature_is_unsupported() {
        let temp_file = NamedTempFile::new().unwrap();
        let path = temp_file.path();
        // Create a file with the zstd magic bytes followed by some data
        let mut compressed = vec![0x28, 0xB5, 0x2F, 0xFD]; // zstd magic
        compressed.extend_from_slice(b"fake zstd data");
        std::fs::write(path, compressed).unwrap();

        let result = read_capture(path);

        assert!(result.is_err());
        let err = result.unwrap_err();
        if let CaptureError::Io(io_err) = err {
            assert_eq!(io_err.kind(), io::ErrorKind::Unsupported);
        } else {
            panic!("Expected Io error with Unsupported kind");
        }
    }

    #[test]
    fn open_capture_passes_through_plain() {
        let bytes = synthetic_capture();
        let reader = open_capture(Cursor::new(bytes.clone())).unwrap();
        let mut result = Vec::new();
        reader
            .take(bytes.len() as u64 + 10)
            .read_to_end(&mut result)
            .unwrap();
        assert_eq!(result, bytes);
    }

    #[cfg(feature = "zstd")]
    #[test]
    fn open_capture_decompresses_zstd() {
        use structured_zstd::encoding::{CompressionLevel, compress_slice_to_vec};

        let plain = synthetic_capture();
        let compressed = compress_slice_to_vec(&plain, CompressionLevel::from_level(3));

        let reader = open_capture(Cursor::new(compressed)).unwrap();
        let mut result = Vec::new();
        reader
            .take(plain.len() as u64 + 10)
            .read_to_end(&mut result)
            .unwrap();
        assert_eq!(result, plain);
    }
}
