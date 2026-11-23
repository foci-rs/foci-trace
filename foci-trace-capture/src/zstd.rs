//! Zstd-compressed capture file writer.

use std::io::{self, Write};

use structured_zstd::encoding::{CompressionLevel, StreamingEncoder};

use crate::clock::CaptureClock;
use crate::writer::{
    FILE_HEADER_LEN, FILE_MAGIC, FILE_VERSION, HostLoss, RECORD_HEADER_LEN, RECORD_MAGIC,
    RECORD_TYPE_DEVICE_TABLE, RECORD_TYPE_FIRMWARE_FRAME, RECORD_TYPE_HOST_LOSS, RECORD_VERSION,
};

/// Writer for zstd-compressed FOCI trace capture files.
///
/// Wraps a streaming zstd encoder at fastest compression level and writes capture records
/// directly to it.
pub struct ZstdWriter<W: Write> {
    encoder: StreamingEncoder<W>,
}

impl<W: Write> ZstdWriter<W> {
    /// Creates a new zstd writer and writes the capture file header.
    ///
    /// Uses [`CompressionLevel::Fastest`] for minimal CPU overhead during capture.
    ///
    /// # Errors
    ///
    /// Returns an I/O error if writing the file header fails.
    pub fn new(output: W, clock: &CaptureClock) -> io::Result<Self> {
        let mut encoder = StreamingEncoder::new(output, CompressionLevel::Fastest);

        // Write file header
        encoder.write_all(&FILE_MAGIC.to_le_bytes())?;
        encoder.write_all(&FILE_VERSION.to_le_bytes())?;
        encoder.write_all(&FILE_HEADER_LEN.to_le_bytes())?;
        encoder.write_all(&clock.start_unix_ns().to_le_bytes())?;
        encoder.write_all(&clock.start_mono_ns().to_le_bytes())?;
        encoder.write_all(&0u64.to_le_bytes())?;

        Ok(Self { encoder })
    }

    /// Writes a device table record.
    ///
    /// Records the USB path, product name, serial number, and first metadata frame for a device.
    ///
    /// # Errors
    ///
    /// Returns an I/O error if writing the record fails.
    pub fn write_device_table(
        &mut self,
        device_index: u16,
        host_recv_ns: u64,
        usb_path: &str,
        product: &str,
        serial: &str,
        first_metadata: &[u8],
    ) -> io::Result<()> {
        let mut payload = Vec::new();
        for value in [usb_path, product, serial] {
            let bytes = value.as_bytes();
            let len = u16::try_from(bytes.len()).map_err(|_| {
                io::Error::new(io::ErrorKind::InvalidInput, "device string too long")
            })?;
            payload.write_all(&len.to_le_bytes())?;
            payload.write_all(bytes)?;
        }
        let metadata_len = u32::try_from(first_metadata.len())
            .map_err(|_| io::Error::new(io::ErrorKind::InvalidInput, "metadata frame too large"))?;
        payload.write_all(&metadata_len.to_le_bytes())?;
        payload.write_all(first_metadata)?;
        self.write_record(
            RECORD_TYPE_DEVICE_TABLE,
            device_index,
            host_recv_ns,
            &payload,
        )
    }

    /// Writes a firmware diagnostic frame record.
    ///
    /// # Errors
    ///
    /// Returns an I/O error if writing the record fails.
    pub fn write_firmware_frame(
        &mut self,
        device_index: u16,
        host_recv_ns: u64,
        frame: &[u8],
    ) -> io::Result<()> {
        self.write_record(
            RECORD_TYPE_FIRMWARE_FRAME,
            device_index,
            host_recv_ns,
            frame,
        )
    }

    /// Writes a host loss record.
    ///
    /// Records host-side loss counters for a device over an interval.
    /// The header's `host_recv_ns` is the end of the interval.
    ///
    /// # Errors
    ///
    /// Returns an I/O error if writing the record fails.
    pub fn write_host_loss(
        &mut self,
        device_index: u16,
        interval_start_host_ns: u64,
        host_recv_ns: u64,
        counts: HostLoss,
    ) -> io::Result<()> {
        let mut payload = [0u8; 32];
        payload[0..8].copy_from_slice(&interval_start_host_ns.to_le_bytes());
        payload[8..16].copy_from_slice(&counts.channel_drops.to_le_bytes());
        payload[16..24].copy_from_slice(&counts.resync_bytes.to_le_bytes());
        payload[24..32].copy_from_slice(&counts.usb_errors.to_le_bytes());
        self.write_record(RECORD_TYPE_HOST_LOSS, device_index, host_recv_ns, &payload)
    }

    fn write_record(
        &mut self,
        record_type: u8,
        device_index: u16,
        host_recv_ns: u64,
        payload: &[u8],
    ) -> io::Result<()> {
        let payload_len = u32::try_from(payload.len())
            .map_err(|_| io::Error::new(io::ErrorKind::InvalidInput, "record too large"))?;
        self.encoder.write_all(&RECORD_MAGIC.to_le_bytes())?;
        self.encoder.write_all(&[RECORD_VERSION, record_type])?;
        self.encoder.write_all(&RECORD_HEADER_LEN.to_le_bytes())?;
        self.encoder.write_all(&device_index.to_le_bytes())?;
        self.encoder.write_all(&0u16.to_le_bytes())?;
        self.encoder.write_all(&host_recv_ns.to_le_bytes())?;
        self.encoder.write_all(&payload_len.to_le_bytes())?;
        self.encoder.write_all(&0u64.to_le_bytes())?;
        self.encoder.write_all(payload)
    }

    /// Flushes the underlying writer.
    ///
    /// # Errors
    ///
    /// Returns an I/O error if flushing fails.
    pub fn flush(&mut self) -> io::Result<()> {
        self.encoder.flush()
    }

    /// Ends the zstd frame and returns the underlying writer.
    ///
    /// Consumes the writer, so nothing can be written afterwards.
    ///
    /// # Errors
    ///
    /// Returns an I/O error if finalizing the zstd stream fails.
    pub fn finish(mut self) -> io::Result<W> {
        self.encoder.flush()?;
        self.encoder.finish()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::file::read_capture;
    use tempfile::NamedTempFile;

    #[test]
    fn zstd_writer_round_trip() {
        let clock = CaptureClock::new().unwrap();
        let mut buf = Vec::new();
        {
            let mut writer = ZstdWriter::new(&mut buf, &clock).unwrap();

            writer
                .write_device_table(0, 10, "1-1.2", "FOCI Ouroboros", "SER1", b"FTRCmeta")
                .unwrap();
            writer.write_firmware_frame(0, 100, b"FTRCfirst").unwrap();
            writer
                .write_firmware_frame(1, 101, b"FTRCsecond-frame")
                .unwrap();
            writer.write_firmware_frame(0, 102, b"").unwrap();

            let _ = writer.finish().unwrap();
        }

        // Write to temp file and read back
        let temp_file = NamedTempFile::new().unwrap();
        let path = temp_file.path();
        std::fs::write(path, &buf).unwrap();

        let capture = read_capture(path).unwrap();
        assert_eq!(capture.records.len(), 4);
        assert_eq!(capture.records[0].host_recv_ns, 10);
        assert_eq!(
            capture.records[0].device_table_metadata(),
            Some(&b"FTRCmeta"[..])
        );
        assert_eq!(capture.records[1].payload, b"FTRCfirst");
        assert_eq!(capture.records[2].payload, b"FTRCsecond-frame");
        assert_eq!(capture.records[3].payload, b"");
    }
}
