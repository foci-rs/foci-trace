//! Integration tests for metadata frame decoding.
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

macro_rules! test_metadata {
    ($name:ident, $version:literal) => {
        #[test]
        fn $name() {
            let (raw, expected) = load_golden_pair(&format!("metadata_v{}", $version));
            let frame = decode_frame(&raw).expect("decode_frame");
            assert_header_matches(&frame, &expected);

            let FrameBody::Metadata(metadata) = &frame.body else {
                panic!("expected Metadata, got {:?}", frame.body);
            };

            let exp_payload = &expected["payload"];
            assert_eq!(
                metadata.payload_schema,
                exp_payload["metadata_schema_version"].as_u64().unwrap() as u8
            );
            assert_eq!(
                metadata.feature_revision,
                exp_payload["feature_revision"].as_u64().unwrap() as u8
            );
            assert_eq!(
                metadata.source_count,
                exp_payload["source_count"].as_u64().unwrap() as u8
            );
            assert_eq!(
                metadata.skipped_sample_counter_count,
                exp_payload["skipped_sample_counter_count"]
                    .as_u64()
                    .unwrap() as u8
            );
            assert_eq!(
                metadata.clock_freq,
                exp_payload["clock_freq"].as_u64().unwrap() as u32
            );
            assert_eq!(
                metadata.critical_hz,
                exp_payload["critical_hz"].as_u64().unwrap() as u32
            );
            assert_eq!(
                metadata.control_detail_hz,
                exp_payload["control_detail_hz"].as_u64().unwrap() as u32
            );
            assert_eq!(
                metadata.status_hz,
                exp_payload["status_hz"].as_u64().unwrap() as u32
            );
            assert_eq!(
                metadata.pre_configuration_elapsed_ms,
                exp_payload["pre_configuration_elapsed_ms"]
                    .as_u64()
                    .unwrap() as u32
            );
            assert_eq!(
                metadata.pre_configuration_skipped_critical,
                exp_payload["pre_configuration_skipped_critical"]
                    .as_u64()
                    .unwrap() as u32
            );
            assert_eq!(
                metadata.pre_configuration_skipped_control_detail,
                exp_payload["pre_configuration_skipped_control_detail"]
                    .as_u64()
                    .unwrap() as u32
            );
            assert_eq!(
                metadata.pre_configuration_skipped_status,
                exp_payload["pre_configuration_skipped_status"]
                    .as_u64()
                    .unwrap() as u32
            );

            // Strings
            assert_eq!(
                metadata.firmware_id,
                exp_payload["firmware_id"].as_str().unwrap()
            );
            assert_eq!(metadata.product, exp_payload["product"].as_str().unwrap());
            assert_eq!(metadata.serial, exp_payload["serial"].as_str().unwrap());

            // Sources
            let exp_sources = exp_payload["sources"].as_array().unwrap();
            assert_eq!(metadata.sources.len(), exp_sources.len());
            for (i, (src, exp_src)) in metadata.sources.iter().zip(exp_sources).enumerate() {
                assert_eq!(
                    src.source_kind,
                    exp_src["source_kind"].as_u64().unwrap() as u8,
                    "source[{}].source_kind",
                    i
                );
                assert_eq!(
                    src.source_index,
                    exp_src["source_index"].as_u64().unwrap() as u8,
                    "source[{}].source_index",
                    i
                );
                assert_eq!(
                    src.label,
                    exp_src["label"].as_str().unwrap(),
                    "source[{}].label",
                    i
                );
            }
        }
    };
}

test_metadata!(metadata_v22, 22);
test_metadata!(metadata_v23, 23);
test_metadata!(metadata_v25, 25);
