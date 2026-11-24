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

            let FrameBody::Metadata(metadata_enum) = &frame.body else {
                panic!("expected Metadata, got {:?}", frame.body);
            };

            let foci_trace_proto::Metadata::Supported(metadata) = metadata_enum else {
                panic!("expected Supported metadata, got {:?}", metadata_enum);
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

#[test]
fn unsupported_metadata_schema() {
    // Craft a minimal metadata frame with schema version 2
    // Header: 32 bytes
    let mut frame_bytes = vec![
        0x46, 0x54, 0x52, 0x43, // magic (4 bytes)
        0x16, // protocol version 22 (1 byte)
        0x20, // header_len = 32 (1 byte)
        0x05, // frame_type (metadata) (1 byte)
        0x00, // flags (1 byte)
        0x27, 0x00, // payload_len (39 bytes: 36 fixed + 3 string lengths) (2 bytes)
        0x00, 0x00, // reserved (2 bytes)
        0x01, // source_kind (1 byte)
        0x00, // source_index (1 byte)
        0x00, 0x00, 0x00, 0x00, // sequence (4 bytes)
        0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, // timestamp_ticks (8 bytes)
        0x00, 0x00, 0x00, 0x00, // boot_id (4 bytes)
        // Total: 4+1+1+1+1+2+2+1+1+4+8+4 = 30 bytes, need 2 more
        0x00, 0x00, // padding to 32
    ];

    // Payload: 36 bytes fixed header with schema version 2, plus 3 empty strings
    frame_bytes.extend_from_slice(&[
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
        // Three empty strings (firmware_id, product, serial)
        0x00, // firmware_id length
        0x00, // product length
        0x00, // serial length
    ]);

    let frame = decode_frame(&frame_bytes).expect("decode_frame");

    // Should decode as Metadata, not as Opaque
    let FrameBody::Metadata(metadata) = &frame.body else {
        panic!("expected Metadata, got {:?}", frame.body);
    };

    // When serialized to JSON, should produce {"unsupported_metadata_schema_version": 2}
    #[cfg(feature = "serde")]
    {
        let json = serde_json::to_value(metadata).expect("serialize");
        eprintln!(
            "Serialized metadata: {}",
            serde_json::to_string_pretty(&json).unwrap()
        );

        // Currently this will fail because the code decodes all fields as schema 1
        // After the fix, it should only have unsupported_metadata_schema_version
        assert_eq!(
            json["unsupported_metadata_schema_version"],
            serde_json::Value::Number(2.into()),
            "unsupported schema should serialize to unsupported_metadata_schema_version field"
        );
        // Should not have other fields
        let obj = json.as_object().expect("object");
        assert_eq!(
            obj.len(),
            1,
            "unsupported metadata should only have unsupported_metadata_schema_version field, got: {}",
            serde_json::to_string(&json).unwrap()
        );
    }
}
