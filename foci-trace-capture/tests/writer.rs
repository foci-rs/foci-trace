use std::io::Cursor;

use foci_trace_capture::clock::CaptureClock;
use foci_trace_capture::reader::CaptureReader;
use foci_trace_capture::writer::{
    CaptureWriter, HostLoss, RECORD_TYPE_DEVICE_TABLE, RECORD_TYPE_FIRMWARE_FRAME,
    RECORD_TYPE_HOST_LOSS,
};

#[test]
fn file_header_uses_one_clock_source() {
    let clock = CaptureClock::new().unwrap();
    let mut output = Cursor::new(Vec::new());

    CaptureWriter::new(&mut output, &clock).unwrap();

    let bytes = output.into_inner();
    assert_eq!(&bytes[0..4], b"FTRF");
    assert_eq!(&bytes[4..6], &1u16.to_le_bytes());
    assert_eq!(&bytes[6..8], &32u16.to_le_bytes());
    let start_mono = u64::from_le_bytes(bytes[16..24].try_into().unwrap());
    assert!(start_mono > 0);
}

#[test]
fn device_and_frame_records_use_supplied_host_timestamp() {
    let clock = CaptureClock::new().unwrap();
    let mut output = Cursor::new(Vec::new());
    let mut writer = CaptureWriter::new(&mut output, &clock).unwrap();
    let usb_path = "1-50";
    let product = "FOCI OpenFFBoard (trace)";
    let serial = "ABC";

    writer
        .write_device_table(0, 123, usb_path, product, serial, b"")
        .unwrap();
    writer.write_firmware_frame(0, 456, b"FTRCfake").unwrap();

    let bytes = output.into_inner();
    assert_eq!(&bytes[32..36], b"FTRR");
    assert_eq!(bytes[37], RECORD_TYPE_DEVICE_TABLE);
    assert_eq!(&bytes[44..52], &123u64.to_le_bytes());

    let device_payload_len = 2 + usb_path.len() + 2 + product.len() + 2 + serial.len() + 4;
    let second = 32 + 32 + device_payload_len;
    assert_eq!(&bytes[second..second + 4], b"FTRR");
    assert_eq!(bytes[second + 5], RECORD_TYPE_FIRMWARE_FRAME);
    assert_eq!(&bytes[second + 12..second + 20], &456u64.to_le_bytes());
}

#[test]
fn write_host_loss_round_trip() {
    let clock = CaptureClock::new().unwrap();
    let mut output = Cursor::new(Vec::new());
    let mut writer = CaptureWriter::new(&mut output, &clock).unwrap();

    let counts = HostLoss {
        channel_drops: 123,
        resync_bytes: 456,
        usb_errors: 789,
    };

    writer.write_host_loss(0, 1000, 2000, counts).unwrap();

    // Verify the written bytes
    let bytes = output.into_inner();
    let record_start = 32; // After file header

    // Check record magic and type
    assert_eq!(&bytes[record_start..record_start + 4], b"FTRR");
    assert_eq!(bytes[record_start + 5], RECORD_TYPE_HOST_LOSS);
    assert_eq!(
        &bytes[record_start + 8..record_start + 10],
        &0u16.to_le_bytes()
    ); // device_index
    assert_eq!(
        &bytes[record_start + 12..record_start + 20],
        &2000u64.to_le_bytes()
    ); // host_recv_ns
    assert_eq!(
        &bytes[record_start + 20..record_start + 24],
        &32u32.to_le_bytes()
    ); // payload_len

    // Check payload bytes: exactly 32 bytes, little-endian
    let payload_start = record_start + 32;
    assert_eq!(
        &bytes[payload_start..payload_start + 8],
        &1000u64.to_le_bytes()
    ); // interval_start_host_ns
    assert_eq!(
        &bytes[payload_start + 8..payload_start + 16],
        &123u64.to_le_bytes()
    ); // channel_drops
    assert_eq!(
        &bytes[payload_start + 16..payload_start + 24],
        &456u64.to_le_bytes()
    ); // resync_bytes
    assert_eq!(
        &bytes[payload_start + 24..payload_start + 32],
        &789u64.to_le_bytes()
    ); // usb_errors

    // Round trip: read it back
    let cursor = Cursor::new(bytes);
    let mut reader = CaptureReader::new(cursor).unwrap();
    let records: Vec<_> = reader.records().collect();
    assert_eq!(records.len(), 1);

    let record = records[0].as_ref().unwrap();
    assert_eq!(record.record_type, RECORD_TYPE_HOST_LOSS);
    assert_eq!(record.device_index, 0);
    assert_eq!(record.host_recv_ns, 2000);
    assert_eq!(record.payload.len(), 32);

    // Parse the payload
    let interval_start = u64::from_le_bytes(record.payload[0..8].try_into().unwrap());
    let channel_drops = u64::from_le_bytes(record.payload[8..16].try_into().unwrap());
    let resync_bytes = u64::from_le_bytes(record.payload[16..24].try_into().unwrap());
    let usb_errors = u64::from_le_bytes(record.payload[24..32].try_into().unwrap());

    assert_eq!(interval_start, 1000);
    assert_eq!(channel_drops, 123);
    assert_eq!(resync_bytes, 456);
    assert_eq!(usb_errors, 789);
}

#[test]
fn truncated_file_header_is_rejected() {
    // Create a valid file header start (magic + version + header_len)
    let mut truncated = Vec::new();
    truncated.extend_from_slice(b"FTRF"); // magic
    truncated.extend_from_slice(&1u16.to_le_bytes()); // version
    truncated.extend_from_slice(&32u16.to_le_bytes()); // header_len
    // Stop here - only 8 bytes, should be 32

    let cursor = Cursor::new(truncated);
    let result = CaptureReader::new(cursor);

    // Should return an error, not succeed with zero-filled remainder
    assert!(result.is_err());
    match result {
        Err(foci_trace_capture::reader::CaptureError::BadMagic) => (),
        Err(e) => panic!("Expected BadMagic error, got {}", e),
        Ok(_) => panic!("Expected error but got Ok"),
    }
}

#[test]
fn empty_file_returns_empty_error() {
    let cursor = Cursor::new(Vec::new());
    let result = CaptureReader::new(cursor);

    assert!(result.is_err());
    match result {
        Err(foci_trace_capture::reader::CaptureError::Empty) => (),
        Err(e) => panic!("Expected Empty error, got {}", e),
        Ok(_) => panic!("Expected error but got Ok"),
    }
}
