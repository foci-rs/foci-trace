//! Integration tests for event frame decoding.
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

macro_rules! test_event {
    ($name:ident, $version:literal) => {
        #[test]
        fn $name() {
            let (raw, expected) = load_golden_pair(&format!("event_v{}", $version));
            let frame = decode_frame(&raw).expect("decode_frame");
            assert_header_matches(&frame, &expected);

            let FrameBody::Event(event) = &frame.body else {
                panic!("expected Event, got {:?}", frame.body);
            };

            let exp_payload = &expected["payload"];
            assert_eq!(
                event.level,
                exp_payload["level"].as_u64().unwrap() as u8
            );
            assert_eq!(
                event.subsystem_id,
                exp_payload["subsystem_id"].as_u64().unwrap() as u8
            );
            assert_eq!(
                event.event_id,
                exp_payload["event_id"].as_u64().unwrap() as u16
            );
            assert_eq!(
                event.arg_count,
                exp_payload["arg_count"].as_u64().unwrap() as u8
            );

            // Compare args array
            let exp_args = exp_payload["args"].as_array().unwrap();
            let arg_count = event.arg_count as usize;
            for i in 0..arg_count {
                assert_eq!(
                    event.args[i],
                    exp_args[i].as_i64().unwrap() as i32,
                    "arg[{}]",
                    i
                );
            }
        }
    };
}

test_event!(event_v22, 22);
test_event!(event_v23, 23);
test_event!(event_v25, 25);
