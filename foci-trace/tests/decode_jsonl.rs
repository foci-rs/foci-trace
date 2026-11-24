//! Tests for `foci-trace decode --jsonl` command.

use std::io::Cursor;

use foci_trace_capture::{CaptureClock, CaptureWriter, HostLoss};

/// Create a minimal capture with only the file header.
fn fixture_header_only() -> Vec<u8> {
    let mut buf = Vec::new();
    let clock = CaptureClock::new().expect("create clock");
    CaptureWriter::new(&mut buf, &clock).expect("write header");
    buf
}

/// Create an empty capture (zero bytes).
fn fixture_empty() -> Vec<u8> {
    Vec::new()
}

/// Create a capture that is truncated mid-record.
fn fixture_truncated() -> Vec<u8> {
    let mut buf = Vec::new();
    let clock = CaptureClock::new().expect("create clock");
    let mut writer = CaptureWriter::new(&mut buf, &clock).expect("write header");
    let host_ns = clock.host_recv_ns().expect("get host_ns");
    writer
        .write_device_table(
            0,
            host_ns,
            "/dev/bus/usb/001/002",
            "TestDevice",
            "ABC123",
            &[0x01, 0x02],
        )
        .expect("write device");
    // Truncate by removing last 10 bytes
    buf.truncate(buf.len() - 10);
    buf
}

/// Create a capture with an unknown frame type (opaque).
fn fixture_unknown_frame_type() -> Vec<u8> {
    let mut buf = Vec::new();
    let clock = CaptureClock::new().expect("create clock");
    let mut writer = CaptureWriter::new(&mut buf, &clock).expect("write header");
    let host_ns = clock.host_recv_ns().expect("get host_ns");
    writer
        .write_device_table(
            0,
            host_ns,
            "/dev/bus/usb/001/002",
            "TestDevice",
            "ABC123",
            &[0x01, 0x02],
        )
        .expect("write device");
    // Write a frame with unknown frame type (0xFF)
    let unknown_frame = build_frame_with_type(0xFF, &[0xAA, 0xBB]);
    writer
        .write_firmware_frame(0, host_ns + 1000, &unknown_frame)
        .expect("write frame");
    buf
}

/// Create a capture with two devices and a malformed frame on device 1.
fn fixture_two_devices_bad_frame() -> Vec<u8> {
    let mut buf = Vec::new();
    let clock = CaptureClock::new().expect("create clock");
    let mut writer = CaptureWriter::new(&mut buf, &clock).expect("write header");
    let mut host_ns = clock.host_recv_ns().expect("get host_ns");

    // Device 0
    writer
        .write_device_table(
            0,
            host_ns,
            "/dev/bus/usb/001/002",
            "DeviceA",
            "SN001",
            &[0x01],
        )
        .expect("write device 0");
    host_ns += 1000;
    let frame0 = build_valid_critical_frame();
    writer
        .write_firmware_frame(0, host_ns, &frame0)
        .expect("write frame 0");

    // Device 1
    host_ns += 1000;
    writer
        .write_device_table(
            1,
            host_ns,
            "/dev/bus/usb/001/003",
            "DeviceB",
            "SN002",
            &[0x02],
        )
        .expect("write device 1");
    host_ns += 1000;
    let bad_frame = build_malformed_frame();
    writer
        .write_firmware_frame(1, host_ns, &bad_frame)
        .expect("write bad frame");

    // Another good frame on device 0
    host_ns += 1000;
    writer
        .write_firmware_frame(0, host_ns, &frame0)
        .expect("write frame 0 again");

    buf
}

/// Create a capture with invalid UTF-8 in device table strings.
fn fixture_invalid_utf8() -> Vec<u8> {
    let mut buf = Vec::new();
    let clock = CaptureClock::new().expect("create clock");
    let host_ns = clock.host_recv_ns().expect("get host_ns");
    // Manually write the file header
    buf.extend_from_slice(&0x46525446u32.to_le_bytes()); // FILE_MAGIC
    buf.extend_from_slice(&1u16.to_le_bytes()); // FILE_VERSION
    buf.extend_from_slice(&32u16.to_le_bytes()); // FILE_HEADER_LEN
    buf.extend_from_slice(&clock.start_unix_ns().to_le_bytes()); // start_unix_ns
    buf.extend_from_slice(&clock.start_mono_ns().to_le_bytes()); // start_mono_ns
    buf.extend_from_slice(&0u64.to_le_bytes()); // reserved

    // Manually write a device table record with invalid UTF-8
    buf.extend_from_slice(&0x52525446u32.to_le_bytes()); // RECORD_MAGIC
    buf.push(1); // RECORD_VERSION
    buf.push(1); // RECORD_TYPE_DEVICE_TABLE
    buf.extend_from_slice(&32u16.to_le_bytes()); // RECORD_HEADER_LEN
    buf.extend_from_slice(&0u16.to_le_bytes()); // device_index
    buf.extend_from_slice(&0u16.to_le_bytes()); // flags
    buf.extend_from_slice(&host_ns.to_le_bytes()); // host_recv_ns

    // Build payload with invalid UTF-8
    let mut payload = Vec::new();
    // usb_path with invalid UTF-8
    let invalid_bytes = vec![0xFF, 0xFE, 0xFD];
    payload.extend_from_slice(&(invalid_bytes.len() as u16).to_le_bytes());
    payload.extend_from_slice(&invalid_bytes);
    // product
    let product = b"Test";
    payload.extend_from_slice(&(product.len() as u16).to_le_bytes());
    payload.extend_from_slice(product);
    // serial
    let serial = b"SN";
    payload.extend_from_slice(&(serial.len() as u16).to_le_bytes());
    payload.extend_from_slice(serial);
    // metadata
    let metadata = vec![0x01];
    payload.extend_from_slice(&(metadata.len() as u32).to_le_bytes());
    payload.extend_from_slice(&metadata);

    buf.extend_from_slice(&(payload.len() as u32).to_le_bytes()); // payload_len
    buf.extend_from_slice(&0u64.to_le_bytes()); // reserved
    buf.extend_from_slice(&payload);

    buf
}

/// Build a valid Critical frame for testing.
fn build_valid_critical_frame() -> Vec<u8> {
    let mut frame = Vec::new();
    // Frame header (32 bytes)
    frame.extend_from_slice(b"FTRC"); // magic (4 bytes)
    frame.push(25); // protocol_version (1 byte)
    frame.push(32); // header_len (1 byte)
    frame.push(1); // frame_type (CRITICAL) (1 byte)
    frame.push(0); // flags (1 byte)
    frame.extend_from_slice(&88u16.to_le_bytes()); // payload_len (protocol 25) (2 bytes)
    frame.push(1); // source_kind (1 byte)
    frame.push(0); // source_index (1 byte)
    frame.extend_from_slice(&100u32.to_le_bytes()); // sequence (4 bytes)
    frame.extend_from_slice(&123456u64.to_le_bytes()); // timestamp_ticks (8 bytes)
    frame.extend_from_slice(&1u32.to_le_bytes()); // boot_id (4 bytes)
    // Total: 28 bytes, pad to 32
    frame.extend_from_slice(&[0u8; 4]);

    // Payload (88 bytes for protocol 25 Critical)
    frame.extend_from_slice(&[0u8; 88]);

    frame
}

/// Build a frame with a specific frame type.
fn build_frame_with_type(frame_type: u8, payload: &[u8]) -> Vec<u8> {
    let mut frame = Vec::new();
    // Frame header (32 bytes)
    frame.extend_from_slice(b"FTRC"); // magic (4 bytes)
    frame.push(25); // protocol_version (1 byte)
    frame.push(32); // header_len (1 byte)
    frame.push(frame_type); // frame_type (1 byte)
    frame.push(0); // flags (1 byte)
    frame.extend_from_slice(&(payload.len() as u16).to_le_bytes()); // payload_len (2 bytes)
    frame.push(1); // source_kind (1 byte)
    frame.push(0); // source_index (1 byte)
    frame.extend_from_slice(&100u32.to_le_bytes()); // sequence (4 bytes)
    frame.extend_from_slice(&123456u64.to_le_bytes()); // timestamp_ticks (8 bytes)
    frame.extend_from_slice(&1u32.to_le_bytes()); // boot_id (4 bytes)
    // Total so far: 4 + 1 + 1 + 1 + 1 + 2 + 1 + 1 + 4 + 8 + 4 = 28 bytes
    // Pad to 32 bytes
    frame.extend_from_slice(&[0u8; 4]);
    // Now add payload
    frame.extend_from_slice(payload);
    frame
}

/// Build a malformed frame (too short header).
fn build_malformed_frame() -> Vec<u8> {
    vec![0xAA, 0xBB, 0xCC, 0xDD] // Only 4 bytes, not a valid frame
}

/// Create a capture with a host loss record.
fn fixture_host_loss() -> Vec<u8> {
    let mut buf = Vec::new();
    let clock = CaptureClock::new().expect("create clock");
    let mut writer = CaptureWriter::new(&mut buf, &clock).expect("write header");
    let host_ns = clock.host_recv_ns().expect("get host_ns");
    writer
        .write_device_table(
            0,
            host_ns,
            "/dev/bus/usb/001/002",
            "TestDevice",
            "ABC123",
            &[0x01, 0x02],
        )
        .expect("write device");
    let counts = HostLoss {
        channel_drops: 123,
        resync_bytes: 456,
        usb_errors: 789,
    };
    writer
        .write_host_loss(0, 1000, 2000, counts)
        .expect("write host loss");
    buf
}

/// Create a capture with an empty device table payload.
fn fixture_device_table_empty() -> Vec<u8> {
    let mut buf = Vec::new();
    let clock = CaptureClock::new().expect("create clock");
    let host_ns = clock.host_recv_ns().expect("get host_ns");
    // Manually write the file header
    buf.extend_from_slice(&0x46525446u32.to_le_bytes()); // FILE_MAGIC
    buf.extend_from_slice(&1u16.to_le_bytes()); // FILE_VERSION
    buf.extend_from_slice(&32u16.to_le_bytes()); // FILE_HEADER_LEN
    buf.extend_from_slice(&clock.start_unix_ns().to_le_bytes());
    buf.extend_from_slice(&clock.start_mono_ns().to_le_bytes());
    buf.extend_from_slice(&0u64.to_le_bytes()); // reserved

    // Manually write a device table record with empty payload
    buf.extend_from_slice(&0x52525446u32.to_le_bytes()); // RECORD_MAGIC
    buf.push(1); // RECORD_VERSION
    buf.push(1); // RECORD_TYPE_DEVICE_TABLE
    buf.extend_from_slice(&32u16.to_le_bytes()); // RECORD_HEADER_LEN
    buf.extend_from_slice(&0u16.to_le_bytes()); // device_index
    buf.extend_from_slice(&0u16.to_le_bytes()); // flags
    buf.extend_from_slice(&host_ns.to_le_bytes()); // host_recv_ns
    buf.extend_from_slice(&0u32.to_le_bytes()); // payload_len = 0
    buf.extend_from_slice(&0u64.to_le_bytes()); // reserved
    // No payload

    // Add a valid frame after the malformed device table
    let frame = build_valid_critical_frame();
    buf.extend_from_slice(&0x52525446u32.to_le_bytes()); // RECORD_MAGIC
    buf.push(1); // RECORD_VERSION
    buf.push(2); // RECORD_TYPE_FIRMWARE_FRAME
    buf.extend_from_slice(&32u16.to_le_bytes()); // RECORD_HEADER_LEN
    buf.extend_from_slice(&0u16.to_le_bytes()); // device_index
    buf.extend_from_slice(&0u16.to_le_bytes()); // flags
    buf.extend_from_slice(&(host_ns + 1000).to_le_bytes()); // host_recv_ns
    buf.extend_from_slice(&(frame.len() as u32).to_le_bytes()); // payload_len
    buf.extend_from_slice(&0u64.to_le_bytes()); // reserved
    buf.extend_from_slice(&frame);

    buf
}

/// Create a capture with a device table payload where length prefix exceeds available bytes.
fn fixture_device_table_short() -> Vec<u8> {
    let mut buf = Vec::new();
    let clock = CaptureClock::new().expect("create clock");
    let host_ns = clock.host_recv_ns().expect("get host_ns");
    // Manually write the file header
    buf.extend_from_slice(&0x46525446u32.to_le_bytes()); // FILE_MAGIC
    buf.extend_from_slice(&1u16.to_le_bytes()); // FILE_VERSION
    buf.extend_from_slice(&32u16.to_le_bytes()); // FILE_HEADER_LEN
    buf.extend_from_slice(&clock.start_unix_ns().to_le_bytes());
    buf.extend_from_slice(&clock.start_mono_ns().to_le_bytes());
    buf.extend_from_slice(&0u64.to_le_bytes()); // reserved

    // Manually write a device table record with length prefix exceeding payload
    buf.extend_from_slice(&0x52525446u32.to_le_bytes()); // RECORD_MAGIC
    buf.push(1); // RECORD_VERSION
    buf.push(1); // RECORD_TYPE_DEVICE_TABLE
    buf.extend_from_slice(&32u16.to_le_bytes()); // RECORD_HEADER_LEN
    buf.extend_from_slice(&0u16.to_le_bytes()); // device_index
    buf.extend_from_slice(&0u16.to_le_bytes()); // flags
    buf.extend_from_slice(&host_ns.to_le_bytes()); // host_recv_ns

    // Build a payload with a length prefix that exceeds available bytes
    let mut payload = Vec::new();
    payload.extend_from_slice(&100u16.to_le_bytes()); // usb_path_len = 100 (too large)
    payload.extend_from_slice(b"short"); // only 5 bytes

    buf.extend_from_slice(&(payload.len() as u32).to_le_bytes()); // payload_len
    buf.extend_from_slice(&0u64.to_le_bytes()); // reserved
    buf.extend_from_slice(&payload);

    // Add a valid frame after the malformed device table
    let frame = build_valid_critical_frame();
    buf.extend_from_slice(&0x52525446u32.to_le_bytes()); // RECORD_MAGIC
    buf.push(1); // RECORD_VERSION
    buf.push(2); // RECORD_TYPE_FIRMWARE_FRAME
    buf.extend_from_slice(&32u16.to_le_bytes()); // RECORD_HEADER_LEN
    buf.extend_from_slice(&0u16.to_le_bytes()); // device_index
    buf.extend_from_slice(&0u16.to_le_bytes()); // flags
    buf.extend_from_slice(&(host_ns + 1000).to_le_bytes()); // host_recv_ns
    buf.extend_from_slice(&(frame.len() as u32).to_le_bytes()); // payload_len
    buf.extend_from_slice(&0u64.to_le_bytes()); // reserved
    buf.extend_from_slice(&frame);

    buf
}

/// Create a capture with a short host loss payload.
fn fixture_host_loss_short() -> Vec<u8> {
    let mut buf = Vec::new();
    let clock = CaptureClock::new().expect("create clock");
    let host_ns = clock.host_recv_ns().expect("get host_ns");
    // Manually write the file header
    buf.extend_from_slice(&0x46525446u32.to_le_bytes()); // FILE_MAGIC
    buf.extend_from_slice(&1u16.to_le_bytes()); // FILE_VERSION
    buf.extend_from_slice(&32u16.to_le_bytes()); // FILE_HEADER_LEN
    buf.extend_from_slice(&clock.start_unix_ns().to_le_bytes());
    buf.extend_from_slice(&clock.start_mono_ns().to_le_bytes());
    buf.extend_from_slice(&0u64.to_le_bytes()); // reserved

    // Manually write a host loss record with short payload (16 bytes instead of 32)
    buf.extend_from_slice(&0x52525446u32.to_le_bytes()); // RECORD_MAGIC
    buf.push(1); // RECORD_VERSION
    buf.push(3); // RECORD_TYPE_HOST_LOSS
    buf.extend_from_slice(&32u16.to_le_bytes()); // RECORD_HEADER_LEN
    buf.extend_from_slice(&0u16.to_le_bytes()); // device_index
    buf.extend_from_slice(&0u16.to_le_bytes()); // flags
    buf.extend_from_slice(&host_ns.to_le_bytes()); // host_recv_ns
    buf.extend_from_slice(&16u32.to_le_bytes()); // payload_len (too short)
    buf.extend_from_slice(&0u64.to_le_bytes()); // reserved
    buf.extend_from_slice(&[0u8; 16]); // short payload

    buf
}

#[test]
fn test_decode_empty_capture() {
    let capture = fixture_empty();
    let mut output = Vec::new();
    let result = foci_trace::decode::run_decode(
        foci_trace::args::DecodeArgs {
            input: None,
            jsonl: true,
        },
        Cursor::new(capture),
        &mut output,
    );

    // Should fail with empty capture
    assert!(result.is_err());
    let err_msg = result.unwrap_err().to_string();
    // Should print exactly "empty capture" not "capture error: empty capture"
    assert_eq!(err_msg, "empty capture");
}

#[test]
fn test_decode_header_only() {
    let capture = fixture_header_only();
    let mut output = Vec::new();
    let result = foci_trace::decode::run_decode(
        foci_trace::args::DecodeArgs {
            input: None,
            jsonl: true,
        },
        Cursor::new(capture),
        &mut output,
    );

    assert!(result.is_ok());
    let output_str = String::from_utf8(output).expect("valid UTF-8");
    let lines: Vec<&str> = output_str.trim().lines().collect();

    assert_eq!(lines.len(), 2, "output: {}", output_str);
    // First line: schema
    assert!(lines[0].contains(r#""schema":1"#), "line 0: {}", lines[0]);
    // Second line: header
    assert!(lines[1].contains(r#""t":"header"#), "line 1: {}", lines[1]);
    assert!(
        lines[1].contains(r#""file_version":1"#),
        "line 1: {}",
        lines[1]
    );
    // Check that timestamps exist (don't check exact values since we use real clock)
    assert!(
        lines[1].contains(r#""start_unix_ns":"#),
        "line 1: {}",
        lines[1]
    );
    assert!(
        lines[1].contains(r#""start_mono_ns":"#),
        "line 1: {}",
        lines[1]
    );
}

#[test]
fn test_decode_truncated() {
    let capture = fixture_truncated();
    let mut output = Vec::new();
    let result = foci_trace::decode::run_decode(
        foci_trace::args::DecodeArgs {
            input: None,
            jsonl: true,
        },
        Cursor::new(capture),
        &mut output,
    );

    assert!(result.is_ok());
    let output_str = String::from_utf8(output).expect("valid UTF-8");
    let lines: Vec<&str> = output_str.trim().lines().collect();

    // Should have schema, header, and truncated (the device record was truncated mid-payload)
    assert_eq!(lines.len(), 3, "output: {}", output_str);
    // Last line should be truncated
    let last = lines.last().unwrap();
    assert!(last.contains(r#""t":"truncated"#), "last: {}", last);
    assert!(last.contains(r#""tail_bytes":"#), "last: {}", last);
}

#[test]
fn test_decode_unknown_frame_type() {
    let capture = fixture_unknown_frame_type();
    let mut output = Vec::new();
    let result = foci_trace::decode::run_decode(
        foci_trace::args::DecodeArgs {
            input: None,
            jsonl: true,
        },
        Cursor::new(capture),
        &mut output,
    );

    assert!(result.is_ok());
    let output_str = String::from_utf8(output).expect("valid UTF-8");
    let lines: Vec<&str> = output_str.trim().lines().collect();

    // Should have schema, header, device, and opaque
    assert!(lines.len() >= 4, "output: {}", output_str);

    // Find the opaque line
    let opaque_line = lines.iter().find(|l| l.contains(r#""t":"opaque"#));
    assert!(opaque_line.is_some(), "output: {}", output_str);
    let opaque = opaque_line.unwrap();
    assert!(opaque.contains(r#""device":0"#));
    assert!(opaque.contains(r#""reason":"#));
    assert!(opaque.contains(r#""payload_hex":"#));
}

#[test]
fn test_decode_two_devices_bad_frame() {
    let capture = fixture_two_devices_bad_frame();
    let mut output = Vec::new();
    let result = foci_trace::decode::run_decode(
        foci_trace::args::DecodeArgs {
            input: None,
            jsonl: true,
        },
        Cursor::new(capture),
        &mut output,
    );

    assert!(result.is_ok());
    let output_str = String::from_utf8(output).expect("valid UTF-8");
    let lines: Vec<&str> = output_str.trim().lines().collect();

    // Count device records
    let device_lines: Vec<_> = lines
        .iter()
        .filter(|l| l.contains(r#""t":"device"#))
        .collect();
    assert_eq!(device_lines.len(), 2);

    // Check device 0 and device 1
    assert!(device_lines.iter().any(|l| l.contains(r#""device":0"#)));
    assert!(device_lines.iter().any(|l| l.contains(r#""device":1"#)));

    // Should have a decode_error for device 1
    let error_line = lines.iter().find(|l| l.contains(r#""t":"decode_error"#));
    assert!(error_line.is_some());
    let error = error_line.unwrap();
    assert!(error.contains(r#""device":1"#));
    assert!(error.contains(r#""reason":"#));
    assert!(error.contains(r#""raw_hex":"#));

    // Should still have good frames from device 0
    let frame_lines: Vec<_> = lines
        .iter()
        .filter(|l| l.contains(r#""t":"frame"#))
        .collect();
    assert!(frame_lines.len() >= 2);
    assert!(frame_lines.iter().all(|l| l.contains(r#""device":0"#)));
}

#[test]
fn test_decode_invalid_utf8() {
    let capture = fixture_invalid_utf8();
    let mut output = Vec::new();
    let result = foci_trace::decode::run_decode(
        foci_trace::args::DecodeArgs {
            input: None,
            jsonl: true,
        },
        Cursor::new(capture),
        &mut output,
    );

    // Should succeed with lossy conversion
    assert!(result.is_ok());
    let output_str = String::from_utf8(output).expect("valid UTF-8");
    let lines: Vec<&str> = output_str.trim().lines().collect();

    // Should have device line with replacement characters
    let device_line = lines.iter().find(|l| l.contains(r#""t":"device"#));
    assert!(device_line.is_some());
    // The lossy conversion should produce a valid JSON string
    let device = device_line.unwrap();
    assert!(device.contains(r#""usb_path":"#));
}

#[test]
fn test_decode_zstd_compressed() {
    use foci_trace_capture::ZstdWriter;

    // Create a plain capture with a device and a frame
    let clock = CaptureClock::new().expect("create clock");
    let mut plain_buf = Vec::new();
    {
        let mut writer = CaptureWriter::new(&mut plain_buf, &clock).expect("write plain");
        let host_ns = clock.host_recv_ns().expect("get host_ns");
        writer
            .write_device_table(0, host_ns, "/dev/usb", "TestDevice", "SN123", &[0x01, 0x02])
            .expect("write device");
        let frame = build_valid_critical_frame();
        writer
            .write_firmware_frame(0, host_ns + 1000, &frame)
            .expect("write frame");
    }

    // Decode the plain capture
    let mut plain_output = Vec::new();
    let result = foci_trace::decode::run_decode(
        foci_trace::args::DecodeArgs {
            input: None,
            jsonl: true,
        },
        Cursor::new(plain_buf.clone()),
        &mut plain_output,
    );
    assert!(result.is_ok());
    let plain_output_str = String::from_utf8(plain_output).expect("valid UTF-8");
    let plain_lines: Vec<&str> = plain_output_str.trim().lines().collect();

    // Create a zstd-compressed capture with the same content
    let mut zstd_buf = Vec::new();
    {
        let mut writer = ZstdWriter::new(&mut zstd_buf, &clock).expect("create zstd writer");
        let host_ns = clock.host_recv_ns().expect("get host_ns");
        writer
            .write_device_table(0, host_ns, "/dev/usb", "TestDevice", "SN123", &[0x01, 0x02])
            .expect("write device");
        let frame = build_valid_critical_frame();
        writer
            .write_firmware_frame(0, host_ns + 1000, &frame)
            .expect("write frame");
        let _ = writer.finish().expect("finish zstd");
    }

    // Decode the zstd-compressed capture
    let mut zstd_output = Vec::new();
    let result = foci_trace::decode::run_decode(
        foci_trace::args::DecodeArgs {
            input: None,
            jsonl: true,
        },
        Cursor::new(zstd_buf),
        &mut zstd_output,
    );
    assert!(result.is_ok());
    let zstd_output_str = String::from_utf8(zstd_output).expect("valid UTF-8");
    let zstd_lines: Vec<&str> = zstd_output_str.trim().lines().collect();

    // Compare line counts
    assert_eq!(
        plain_lines.len(),
        zstd_lines.len(),
        "plain and zstd should have same number of lines"
    );

    // Both should have schema, header, device, and frame lines
    assert!(plain_lines.len() >= 4);
    assert!(zstd_lines.len() >= 4);

    // Compare schema lines
    assert_eq!(plain_lines[0], zstd_lines[0], "schema lines should match");

    // Compare structure of other lines (not exact timestamps)
    for (i, (plain, zstd)) in plain_lines
        .iter()
        .skip(1)
        .zip(zstd_lines.iter().skip(1))
        .enumerate()
    {
        let plain_json: serde_json::Value = serde_json::from_str(plain).expect("parse plain");
        let zstd_json: serde_json::Value = serde_json::from_str(zstd).expect("parse zstd");
        assert_eq!(
            plain_json["t"],
            zstd_json["t"],
            "line {} type should match",
            i + 1
        );
    }
}

/// Test helper to decode a golden vector and compare with its JSON oracle.
fn test_golden_frame_kind(golden_bin_name: &str, golden_json_name: &str, expected_kind: &str) {
    // Load the golden binary frame
    let manifest_dir = env!("CARGO_MANIFEST_DIR");
    let bin_path = format!(
        "{}/../foci-trace-proto/tests/golden/{}",
        manifest_dir, golden_bin_name
    );
    let json_path = format!(
        "{}/../foci-trace-proto/tests/golden/{}",
        manifest_dir, golden_json_name
    );

    let frame_bytes =
        std::fs::read(&bin_path).unwrap_or_else(|e| panic!("Failed to read {}: {}", bin_path, e));
    let expected_json_str = std::fs::read_to_string(&json_path)
        .unwrap_or_else(|e| panic!("Failed to read {}: {}", json_path, e));
    let expected: serde_json::Value = serde_json::from_str(&expected_json_str)
        .unwrap_or_else(|e| panic!("Failed to parse {}: {}", json_path, e));

    // Wrap the frame in a capture
    let mut buf = Vec::new();
    let clock = foci_trace_capture::CaptureClock::new().expect("create clock");
    let mut writer =
        foci_trace_capture::CaptureWriter::new(&mut buf, &clock).expect("write header");
    let host_ns = clock.host_recv_ns().expect("get host_ns");
    writer
        .write_firmware_frame(0, host_ns, &frame_bytes)
        .expect("write frame");

    // Decode
    let mut output = Vec::new();
    let result = foci_trace::decode::run_decode(
        foci_trace::args::DecodeArgs {
            input: None,
            jsonl: true,
        },
        Cursor::new(buf),
        &mut output,
    );
    assert!(result.is_ok(), "Decode failed: {:?}", result.err());

    let output_str = String::from_utf8(output).expect("valid UTF-8");
    let lines: Vec<&str> = output_str.trim().lines().collect();

    // Find the frame line (skip schema and header)
    let frame_line = lines
        .iter()
        .find(|line| line.contains(r#""t":"frame""#))
        .expect("No frame line found");
    let decoded: serde_json::Value = serde_json::from_str(frame_line).expect("parse frame JSON");

    // Verify kind
    assert_eq!(
        decoded["kind"].as_str().unwrap(),
        expected_kind,
        "Wrong kind"
    );

    // Compare payload fields from the golden JSON
    // Skip Python-computed fields that the Rust decoder doesn't generate
    let skip_fields = [
        "level_name",
        "subsystem_name",
        "event_name",
        "engine_kind_name",
        "phase_boundary_channel",
        "phase_boundary_old_class_name",
        "phase_boundary_new_class_name",
        "spi_sample_cycles",
        "max_spi_sample_cycles",
        "applied_request_name",
        "trace_mode",
    ];
    let expected_payload = &expected["payload"];
    if let Some(payload_obj) = expected_payload.as_object() {
        for (key, expected_value) in payload_obj {
            if skip_fields.contains(&key.as_str()) {
                continue;
            }
            assert_eq!(&decoded[key], expected_value, "Field '{}' mismatch", key);
        }
    }
}

#[test]
fn test_decode_control_detail_v6() {
    test_golden_frame_kind(
        "control_detail_v6.bin",
        "control_detail_v6.json",
        "control_detail",
    );
}

#[test]
fn test_decode_control_state_v25() {
    test_golden_frame_kind(
        "control_state_v25.bin",
        "control_state_v25.json",
        "control_state",
    );
}

#[test]
fn test_decode_status_v22() {
    test_golden_frame_kind("status_v22.bin", "status_v22.json", "status");
}

#[test]
fn test_decode_event_v22() {
    test_golden_frame_kind("event_v22.bin", "event_v22.json", "event");
}

#[test]
fn test_decode_metadata_v22() {
    test_golden_frame_kind("metadata_v22.bin", "metadata_v22.json", "metadata");
}

#[test]
fn test_decode_host_loss() {
    let capture = fixture_host_loss();
    let mut output = Vec::new();
    let result = foci_trace::decode::run_decode(
        foci_trace::args::DecodeArgs {
            input: None,
            jsonl: true,
        },
        Cursor::new(capture),
        &mut output,
    );

    assert!(result.is_ok());
    let output_str = String::from_utf8(output).expect("valid UTF-8");
    let lines: Vec<&str> = output_str.trim().lines().collect();

    // Should have schema, header, device, and host_loss
    assert!(lines.len() >= 4, "output: {}", output_str);

    // Find the host_loss line
    let host_loss_line = lines.iter().find(|l| l.contains(r#""t":"host_loss""#));
    assert!(host_loss_line.is_some(), "output: {}", output_str);
    let host_loss = host_loss_line.unwrap();
    assert!(host_loss.contains(r#""device":0"#));
    assert!(host_loss.contains(r#""host_ns":2000"#));
    assert!(host_loss.contains(r#""interval_start_ns":1000"#));
    assert!(host_loss.contains(r#""channel_drops":123"#));
    assert!(host_loss.contains(r#""resync_bytes":456"#));
    assert!(host_loss.contains(r#""usb_errors":789"#));
}

#[test]
fn test_decode_host_loss_short_payload() {
    let capture = fixture_host_loss_short();
    let mut output = Vec::new();
    let result = foci_trace::decode::run_decode(
        foci_trace::args::DecodeArgs {
            input: None,
            jsonl: true,
        },
        Cursor::new(capture),
        &mut output,
    );

    assert!(result.is_ok());
    let output_str = String::from_utf8(output).expect("valid UTF-8");
    let lines: Vec<&str> = output_str.trim().lines().collect();

    // Should have schema, header, and decode_error
    assert!(lines.len() >= 3, "output: {}", output_str);

    // Find the decode_error line
    let error_line = lines.iter().find(|l| l.contains(r#""t":"decode_error""#));
    assert!(error_line.is_some(), "output: {}", output_str);
    let error = error_line.unwrap();
    assert!(error.contains(r#""device":0"#));
    assert!(error.contains(r#""reason":"host loss payload too short""#));
    assert!(error.contains(r#""raw_hex":"#));
}

#[test]
fn test_decode_device_table_empty_payload() {
    let capture = fixture_device_table_empty();
    let mut output = Vec::new();
    let result = foci_trace::decode::run_decode(
        foci_trace::args::DecodeArgs {
            input: None,
            jsonl: true,
        },
        Cursor::new(capture),
        &mut output,
    );

    assert!(result.is_ok());
    let output_str = String::from_utf8(output).expect("valid UTF-8");
    let lines: Vec<&str> = output_str.trim().lines().collect();

    // Should have schema, header, device (with empty fields), and frame
    assert!(lines.len() >= 4, "output: {}", output_str);

    // Find the device line
    let device_line = lines.iter().find(|l| l.contains(r#""t":"device""#));
    assert!(device_line.is_some(), "output: {}", output_str);
    let device = device_line.unwrap();
    // Device should have empty strings for all fields
    assert!(device.contains(r#""usb_path":"""#));
    assert!(device.contains(r#""product":"""#));
    assert!(device.contains(r#""serial":"""#));
    assert!(device.contains(r#""metadata_hex":"""#));

    // Frame should still decode
    let frame_line = lines.iter().find(|l| l.contains(r#""t":"frame""#));
    assert!(frame_line.is_some(), "output: {}", output_str);
}

#[test]
fn test_decode_device_table_short_payload() {
    let capture = fixture_device_table_short();
    let mut output = Vec::new();
    let result = foci_trace::decode::run_decode(
        foci_trace::args::DecodeArgs {
            input: None,
            jsonl: true,
        },
        Cursor::new(capture),
        &mut output,
    );

    assert!(result.is_ok());
    let output_str = String::from_utf8(output).expect("valid UTF-8");
    let lines: Vec<&str> = output_str.trim().lines().collect();

    // Should have schema, header, device (with empty fields), and frame
    assert!(lines.len() >= 4, "output: {}", output_str);

    // Find the device line
    let device_line = lines.iter().find(|l| l.contains(r#""t":"device""#));
    assert!(device_line.is_some(), "output: {}", output_str);
    let device = device_line.unwrap();
    // Device should have empty strings for all fields when length prefix exceeds payload
    assert!(device.contains(r#""usb_path":"""#));
    assert!(device.contains(r#""product":"""#));
    assert!(device.contains(r#""serial":"""#));
    assert!(device.contains(r#""metadata_hex":"""#));

    // Frame should still decode
    let frame_line = lines.iter().find(|l| l.contains(r#""t":"frame""#));
    assert!(frame_line.is_some(), "output: {}", output_str);
}

/// Create a capture with a metadata frame with unsupported schema version.
fn fixture_unsupported_metadata_schema() -> Vec<u8> {
    let mut buf = Vec::new();
    let clock = CaptureClock::new().expect("create clock");
    let mut writer = CaptureWriter::new(&mut buf, &clock).expect("write header");
    let host_ns = clock.host_recv_ns().expect("get host_ns");
    writer
        .write_device_table(
            0,
            host_ns,
            "/dev/bus/usb/001/002",
            "TestDevice",
            "ABC123",
            &[0x01, 0x02],
        )
        .expect("write device");

    // Build metadata frame with schema version 2
    let payload = vec![
        0x02, // payload_schema = 2 (unsupported)
        0x00, // feature_revision
        0x00, // source_count
        0x00, // skipped_sample_counter_count
        0x00, 0x00, 0x00, 0x00, // clock_freq
        0x00, 0x00, 0x00, 0x00, // critical_hz
        0x00, 0x00, 0x00, 0x00, // control_detail_hz
        0x00, 0x00, 0x00, 0x00, // status_hz
        0x00, 0x00, 0x00, 0x00, // pre_configuration_elapsed_ms
        0x00, 0x00, 0x00, 0x00, // pre_configuration_skipped_critical
        0x00, 0x00, 0x00, 0x00, // pre_configuration_skipped_control_detail
        0x00, 0x00, 0x00, 0x00, // pre_configuration_skipped_status
        0x00, // firmware_id length
        0x00, // product length
        0x00, // serial length
    ];
    let metadata_frame = build_frame_with_type(5, &payload); // frame_type 5 = metadata
    writer
        .write_firmware_frame(0, host_ns + 1000, &metadata_frame)
        .expect("write metadata frame");

    buf
}

#[test]
fn test_unsupported_metadata_schema() {
    let capture = fixture_unsupported_metadata_schema();
    let mut output = Vec::new();
    let result = foci_trace::decode::run_decode(
        foci_trace::args::DecodeArgs {
            input: None,
            jsonl: true,
        },
        Cursor::new(capture),
        &mut output,
    );

    assert!(result.is_ok());
    let output_str = String::from_utf8(output).expect("valid UTF-8");
    let lines: Vec<&str> = output_str.trim().lines().collect();

    // Find the metadata frame line
    let metadata_line = lines.iter().find(|l| l.contains(r#""kind":"metadata""#));
    assert!(metadata_line.is_some(), "output: {}", output_str);
    let metadata_json: serde_json::Value =
        serde_json::from_str(metadata_line.unwrap()).expect("parse metadata JSON");

    // Should have unsupported_metadata_schema_version field
    assert_eq!(
        metadata_json["unsupported_metadata_schema_version"],
        serde_json::Value::Number(2.into()),
        "metadata line: {}",
        metadata_line.unwrap()
    );

    // Should NOT have other metadata fields like clock_freq, firmware_id, etc.
    assert!(
        metadata_json["clock_freq"].is_null(),
        "should not have clock_freq field, got: {}",
        metadata_line.unwrap()
    );
    assert!(
        metadata_json["firmware_id"].is_null(),
        "should not have firmware_id field, got: {}",
        metadata_line.unwrap()
    );
}
