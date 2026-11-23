//! Integration tests for critical-family frame decoding.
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

macro_rules! test_critical {
    ($name:ident, $version:literal) => {
        #[test]
        fn $name() {
            let (raw, expected) = load_golden_pair(&format!("critical_v{}", $version));
            let frame = decode_frame(&raw).expect("decode_frame");
            assert_header_matches(&frame, &expected);

            let FrameBody::Critical(crit) = &frame.body else {
                panic!("expected Critical, got {:?}", frame.body);
            };

            let exp_payload = &expected["payload"];
            assert_eq!(
                crit.step_position,
                exp_payload["step_position"].as_i64().unwrap() as i32
            );
            assert_eq!(
                crit.tmc_position_actual,
                exp_payload["tmc_position_actual"].as_i64().unwrap() as i32
            );
            assert_eq!(
                crit.position_error,
                exp_payload["position_error"].as_i64().unwrap() as i32
            );
            assert_eq!(
                crit.target_velocity,
                exp_payload["target_velocity"].as_i64().unwrap() as i32
            );
            assert_eq!(
                crit.pid_velocity_actual,
                exp_payload["pid_velocity_actual"].as_i64().unwrap() as i32
            );
            assert_eq!(
                crit.cached_pid_velocity_offset,
                exp_payload["cached_pid_velocity_offset"].as_i64().unwrap() as i32
            );
            assert_eq!(
                crit.velocity_error,
                exp_payload["velocity_error"].as_i64().unwrap() as i32
            );
            assert_eq!(
                crit.enable_and_direction,
                exp_payload["enable_and_direction"].as_u64().unwrap() as u8
            );
            assert_eq!(
                crit.sample_flags,
                exp_payload["sample_flags"].as_u64().unwrap() as u8
            );
            assert_eq!(
                crit.timer_queue_depth,
                exp_payload["timer_queue_depth"].as_u64().unwrap() as u16
            );
            assert_eq!(
                crit.step_timer_jitter,
                exp_payload["step_timer_jitter"].as_u64().unwrap() as u32
            );
            assert_eq!(
                crit.min_deadline_slack,
                exp_payload["min_deadline_slack"].as_i64().unwrap() as i32
            );
            assert_eq!(
                crit.last_served_step_tick,
                exp_payload["last_served_step_tick"].as_u64().unwrap()
            );
            assert_eq!(
                crit.last_klipper_command_service_tick,
                exp_payload["last_klipper_command_service_tick"]
                    .as_u64()
                    .unwrap()
            );
            assert_eq!(
                crit.missed_or_deferred_step_counter,
                exp_payload["missed_or_deferred_step_counter"]
                    .as_u64()
                    .unwrap() as u32
            );
            assert_eq!(
                crit.interim_foc_uq_ud,
                exp_payload["interim_foc_uq_ud"].as_u64().unwrap() as u32
            );
            assert_eq!(
                crit.interim_foc_uq_ud_limited,
                exp_payload["interim_foc_uq_ud_limited"].as_u64().unwrap() as u32
            );
            assert_eq!(
                crit.cached_accel_torque_offset,
                exp_payload["cached_accel_torque_offset"].as_i64().unwrap() as i32
            );
            assert_eq!(
                crit.accel_feedforward_gain_permille,
                exp_payload["accel_feedforward_gain_permille"]
                    .as_u64()
                    .unwrap() as u16
            );
            assert_eq!(
                crit.accel_feedforward_flags,
                exp_payload["accel_feedforward_flags"].as_u64().unwrap() as u8
            );
            assert_eq!(
                crit.cached_velocity_transient_offset,
                exp_payload["cached_velocity_transient_offset"]
                    .as_i64()
                    .unwrap() as i32
            );
            assert_eq!(
                crit.cached_velocity_clamped,
                exp_payload["cached_velocity_clamped"].as_bool().unwrap()
            );

            // Version-dependent fields
            if $version >= 3 {
                assert_eq!(
                    crit.interim_pidin_target_torque.unwrap(),
                    exp_payload["interim_pidin_target_torque"].as_i64().unwrap() as i32
                );
                assert_eq!(
                    crit.interim_pid_torque_target_actual.unwrap(),
                    exp_payload["interim_pid_torque_target_actual"]
                        .as_u64()
                        .unwrap() as u32
                );
                assert!(crit.pid_torque_flux_target.is_none());
                assert!(crit.pid_torque_flux_actual.is_none());
            } else {
                assert_eq!(
                    crit.pid_torque_flux_target.unwrap(),
                    exp_payload["pid_torque_flux_target"].as_u64().unwrap() as u32
                );
                assert_eq!(
                    crit.pid_torque_flux_actual.unwrap(),
                    exp_payload["pid_torque_flux_actual"].as_u64().unwrap() as u32
                );
                assert!(crit.interim_pidin_target_torque.is_none());
                assert!(crit.interim_pid_torque_target_actual.is_none());
            }

            if $version == 4 {
                assert!(crit.interim_foc_iq_id.is_some());
                assert!(crit.interim_foc_iwy_iux.is_some());
                assert!(crit.interim_adc_i1_i0.is_some());
            } else {
                assert!(crit.interim_foc_iq_id.is_none());
                assert!(crit.interim_foc_iwy_iux.is_none());
                assert!(crit.interim_adc_i1_i0.is_none());
            }
        }
    };
}

test_critical!(critical_v6, 6);
test_critical!(critical_v7, 7);
test_critical!(critical_v8, 8);
test_critical!(critical_v9, 9);

macro_rules! test_control_detail {
    ($name:ident, $version:literal) => {
        #[test]
        fn $name() {
            let (raw, expected) = load_golden_pair(&format!("control_detail_v{}", $version));
            let frame = decode_frame(&raw).expect("decode_frame");
            assert_header_matches(&frame, &expected);

            let FrameBody::ControlDetail(detail) = &frame.body else {
                panic!("expected ControlDetail, got {:?}", frame.body);
            };

            let exp_payload = &expected["payload"];
            assert_eq!(
                detail.interim_pidout_target_torque,
                exp_payload["interim_pidout_target_torque"]
                    .as_u64()
                    .unwrap() as u32
            );
            assert_eq!(
                detail.interim_pidout_target_flux,
                exp_payload["interim_pidout_target_flux"].as_u64().unwrap() as u32
            );
            assert_eq!(
                detail.interim_pidin_target_velocity,
                exp_payload["interim_pidin_target_velocity"]
                    .as_i64()
                    .unwrap() as i32
            );
            assert_eq!(
                detail.interim_pidout_target_velocity,
                exp_payload["interim_pidout_target_velocity"]
                    .as_i64()
                    .unwrap() as i32
            );
            assert_eq!(
                detail.pidout_uq_ud_limits,
                exp_payload["pidout_uq_ud_limits"].as_u64().unwrap() as u32
            );
            assert_eq!(
                detail.pid_torque_flux_limits,
                exp_payload["pid_torque_flux_limits"].as_u64().unwrap() as u32
            );
            assert_eq!(
                detail.pid_velocity_limit,
                exp_payload["pid_velocity_limit"].as_u64().unwrap() as u32
            );
        }
    };
}

test_control_detail!(control_detail_v6, 6);
test_control_detail!(control_detail_v7, 7);
test_control_detail!(control_detail_v8, 8);
test_control_detail!(control_detail_v9, 9);
