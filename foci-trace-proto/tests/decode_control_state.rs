//! Integration tests for control-state frame decoding.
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

#[test]
fn control_state_v25() {
    let (raw, expected) = load_golden_pair("control_state_v25");
    let frame = decode_frame(&raw).expect("decode_frame");
    assert_header_matches(&frame, &expected);

    let FrameBody::ControlState(cs) = &frame.body else {
        panic!("expected ControlState, got {:?}", frame.body);
    };

    let exp_payload = &expected["payload"];
    assert_eq!(
        cs.change_sequence,
        exp_payload["change_sequence"].as_u64().unwrap() as u32
    );
    assert_eq!(
        cs.applied_tick,
        exp_payload["applied_tick"].as_u64().unwrap()
    );
    assert_eq!(
        cs.applied_request,
        exp_payload["applied_request"].as_u64().unwrap() as u8
    );
    assert_eq!(
        cs.encoder_counts_per_rev,
        exp_payload["encoder_counts_per_rev"].as_u64().unwrap() as u32
    );
    assert_eq!(
        cs.pwm_frequency_hz,
        exp_payload["pwm_frequency_hz"].as_u64().unwrap() as u32
    );
    assert_eq!(
        cs.velocity_meter,
        exp_payload["velocity_meter"].as_u64().unwrap() as u8
    );
    assert_eq!(
        cs.velocity_filter_hz,
        exp_payload["velocity_filter_hz"].as_u64().unwrap() as u16
    );
    assert_eq!(
        cs.torque_filter_hz,
        exp_payload["torque_filter_hz"].as_u64().unwrap() as u16
    );
    assert_eq!(
        cs.position_filter_hz,
        exp_payload["position_filter_hz"].as_u64().unwrap() as u16
    );
    assert_eq!(
        cs.flux_filter_hz,
        exp_payload["flux_filter_hz"].as_u64().unwrap() as u16
    );

    // PID gains (signed)
    assert_eq!(
        cs.velocity_p,
        exp_payload["velocity_p"].as_i64().unwrap() as i32
    );
    assert_eq!(
        cs.velocity_i,
        exp_payload["velocity_i"].as_i64().unwrap() as i32
    );
    assert_eq!(
        cs.position_p,
        exp_payload["position_p"].as_i64().unwrap() as i32
    );
    assert_eq!(
        cs.position_i,
        exp_payload["position_i"].as_i64().unwrap() as i32
    );
    assert_eq!(
        cs.torque_p,
        exp_payload["torque_p"].as_i64().unwrap() as i32
    );
    assert_eq!(
        cs.torque_i,
        exp_payload["torque_i"].as_i64().unwrap() as i32
    );
    assert_eq!(cs.flux_p, exp_payload["flux_p"].as_i64().unwrap() as i32);
    assert_eq!(cs.flux_i, exp_payload["flux_i"].as_i64().unwrap() as i32);

    // Feedforward settings
    assert_eq!(
        cs.velocity_ff_enable,
        exp_payload["velocity_ff_enable"].as_u64().unwrap() != 0
    );
    assert_eq!(
        cs.velocity_ff_permille,
        exp_payload["velocity_ff_permille"].as_u64().unwrap() as u16
    );
    assert_eq!(
        cs.accel_ff_enable,
        exp_payload["accel_ff_enable"].as_u64().unwrap() != 0
    );
    assert_eq!(
        cs.accel_ff_gain,
        exp_payload["accel_ff_gain"].as_u64().unwrap() as u16
    );
    assert_eq!(
        cs.decel_ff_gain,
        exp_payload["decel_ff_gain"].as_u64().unwrap() as u16
    );

    // Current and voltage limits
    assert_eq!(
        cs.run_current,
        exp_payload["run_current"].as_u64().unwrap() as u32
    );
    assert_eq!(
        cs.voltage_limit,
        exp_payload["voltage_limit"].as_u64().unwrap() as u16
    );
}
