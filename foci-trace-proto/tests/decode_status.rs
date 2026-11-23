//! Integration tests for status frame decoding.
//!
//! Each test loads a golden `.bin` file and its paired `.json` expected decode, then verifies
//! field-by-field that `decode_frame` matches the Python oracle.

use std::fs;
use std::path::PathBuf;

use serde_json::Value;

use foci_trace_proto::{FrameBody, decode_frame};

fn golden_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/golden")
}

fn load_golden_pair(base: &str) -> (Vec<u8>, Value) {
    let bin_path = golden_dir().join(format!("{}.bin", base));
    let json_path = golden_dir().join(format!("{}.json", base));
    let raw = fs::read(&bin_path).unwrap_or_else(|e| panic!("read {}: {}", bin_path.display(), e));
    let json_text = fs::read_to_string(&json_path)
        .unwrap_or_else(|e| panic!("read {}: {}", json_path.display(), e));
    let expected: Value = serde_json::from_str(&json_text)
        .unwrap_or_else(|e| panic!("parse {}: {}", json_path.display(), e));
    (raw, expected)
}

fn assert_header_matches(frame: &foci_trace_proto::Frame, expected: &Value) {
    let exp_hdr = &expected["header"];
    assert_eq!(
        frame.header.protocol_version,
        exp_hdr["protocol_version"].as_u64().unwrap() as u8
    );
    assert_eq!(
        frame.header.header_len,
        exp_hdr["header_len"].as_u64().unwrap() as u8
    );
    assert_eq!(
        frame.header.frame_type,
        exp_hdr["frame_type"].as_u64().unwrap() as u8
    );
    assert_eq!(frame.header.flags, exp_hdr["flags"].as_u64().unwrap() as u8);
    assert_eq!(
        frame.header.payload_len,
        exp_hdr["payload_len"].as_u64().unwrap() as u16
    );
    assert_eq!(
        frame.header.source_kind,
        exp_hdr["source_kind"].as_u64().unwrap() as u8
    );
    assert_eq!(
        frame.header.source_index,
        exp_hdr["source_index"].as_u64().unwrap() as u8
    );
    assert_eq!(
        frame.header.sequence,
        exp_hdr["sequence"].as_u64().unwrap() as u32
    );
    assert_eq!(
        frame.header.timestamp_ticks,
        exp_hdr["timestamp_ticks"].as_u64().unwrap()
    );
    assert_eq!(
        frame.header.boot_id,
        exp_hdr["boot_id"].as_u64().unwrap() as u32
    );
}

macro_rules! test_status {
    ($name:ident, $version:literal) => {
        #[test]
        fn $name() {
            let (raw, expected) = load_golden_pair(&format!("status_v{}", $version));
            let frame = decode_frame(&raw).expect("decode_frame");
            assert_header_matches(&frame, &expected);

            let FrameBody::Status(status) = &frame.body else {
                panic!("expected Status, got {:?}", frame.body);
            };

            let exp_payload = &expected["payload"];
            assert_eq!(
                status.status_flags,
                exp_payload["status_flags"].as_u64().unwrap() as u32
            );
            assert_eq!(
                status.status_interrupt_count,
                exp_payload["status_interrupt_count"].as_u64().unwrap() as u32
            );
            assert_eq!(
                status.clipping_flags,
                exp_payload["clipping_flags"].as_u64().unwrap() as u32
            );
            assert_eq!(
                status.spi_error_count,
                exp_payload["spi_error_count"].as_u64().unwrap() as u32
            );
            assert_eq!(
                status.watchdog_or_step_overrun_count,
                exp_payload["watchdog_or_step_overrun_count"]
                    .as_u64()
                    .unwrap() as u32
            );
            assert_eq!(
                status.klipper_rx_queue_depth,
                exp_payload["klipper_rx_queue_depth"].as_u64().unwrap() as u16
            );
            assert_eq!(
                status.usb_trace_queue_high_water,
                exp_payload["usb_trace_queue_high_water"].as_u64().unwrap() as u16
            );
            assert_eq!(
                status.dropped_motion_sample_count,
                exp_payload["dropped_motion_sample_count"].as_u64().unwrap() as u32
            );
            assert_eq!(
                status.dropped_event_log_count,
                exp_payload["dropped_event_log_count"].as_u64().unwrap() as u32
            );
            assert_eq!(
                status.endpoint_not_ready_count,
                exp_payload["endpoint_not_ready_count"].as_u64().unwrap() as u32
            );
            assert_eq!(
                status.suppressed_status_change_count,
                exp_payload["suppressed_status_change_count"]
                    .as_u64()
                    .unwrap() as u32
            );

            // Version-dependent fields
            if let Some(pressure) = exp_payload.get("trace_deadline_pressure_count") {
                assert_eq!(
                    status.trace_deadline_pressure_count,
                    Some(pressure.as_u64().unwrap() as u32)
                );
            } else {
                assert_eq!(status.trace_deadline_pressure_count, None);
            }

            if let Some(cycles) = exp_payload.get("max_spi_sample_cycles") {
                assert_eq!(
                    status.max_spi_sample_cycles,
                    Some(cycles.as_u64().unwrap() as u32)
                );
            } else {
                assert_eq!(status.max_spi_sample_cycles, None);
            }
        }
    };
}

test_status!(status_v22, 22);
test_status!(status_v23, 23);
test_status!(status_v25, 25);
