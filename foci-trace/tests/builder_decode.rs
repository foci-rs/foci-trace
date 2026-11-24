//! Checks that frames from the test-support builders survive `foci-trace decode --jsonl`.

mod support;

use assert_cmd::Command;
use foci_trace_analysis::test_support::{
    CriticalFields, EventFields, FRAME_TYPE_CRITICAL, FRAME_TYPE_EVENT, FRAME_TYPE_STATUS,
    FrameBuilder, SOURCE_INDEX_NA, SOURCE_KIND_BOARD, StatusFields, critical, event, status,
};
use serde_json::Value;
use support::{TestDevice, TestRecord, write_capture};

fn decode_jsonl(capture: Vec<u8>) -> Vec<Value> {
    let output = Command::cargo_bin("foci-trace")
        .expect("find binary")
        .args(["decode", "--jsonl"])
        .write_stdin(capture)
        .assert()
        .success()
        .get_output()
        .stdout
        .clone();
    String::from_utf8(output)
        .expect("utf-8 output")
        .lines()
        .map(|line| serde_json::from_str(line).expect("json line"))
        .collect()
}

#[test]
fn built_frames_decode_to_their_inputs_in_every_protocol() {
    for version in 20..=25u8 {
        let critical_fields = CriticalFields {
            step_position: -1234,
            tmc_position_actual: 5678,
            position_error: -9,
            pid_velocity_actual: 321,
            cached_velocity_clamped: true,
            ..CriticalFields::default()
        };
        let status_fields = StatusFields {
            dropped_event_log_count: 4,
            trace_deadline_pressure_count: 6,
            max_spi_sample_cycles: 77,
            ..StatusFields::default()
        };
        let event_fields = EventFields {
            level: 1,
            subsystem_id: 2,
            event_id: 12,
            arg_count: 3,
            args: [1, 0, 1, 0],
        };
        let frames = [
            FrameBuilder::new(version, FRAME_TYPE_CRITICAL)
                .sequence(10)
                .ticks(1_000)
                .boot_id(7)
                .payload(critical(&critical_fields)),
            FrameBuilder::new(version, FRAME_TYPE_STATUS)
                .source(SOURCE_KIND_BOARD, SOURCE_INDEX_NA)
                .sequence(11)
                .ticks(2_000)
                .boot_id(7)
                .payload(status(version, &status_fields)),
            FrameBuilder::new(version, FRAME_TYPE_EVENT)
                .sequence(12)
                .ticks(3_000)
                .boot_id(7)
                .payload(event(&event_fields)),
        ];
        let records: Vec<_> = frames
            .iter()
            .enumerate()
            .map(|(index, frame)| TestRecord::Frame {
                device: 0,
                host_ns: 10_000 + index as u64,
                bytes: frame.build(),
            })
            .collect();
        let capture = write_capture(&[TestDevice::new(0, "FOCI Test", "SN0")], &records);

        let decoded = decode_jsonl(capture);
        let lines: Vec<&Value> = decoded.iter().filter(|r| r["t"] == "frame").collect();

        assert_eq!(lines.len(), 3, "protocol {version}");
        let critical_line = lines[0];
        assert_eq!(critical_line["protocol_version"], version);
        assert_eq!(critical_line["sequence"], 10);
        assert_eq!(critical_line["timestamp_ticks"], 1_000);
        assert_eq!(critical_line["boot_id"], 7);
        assert_eq!(critical_line["step_position"], -1234);
        assert_eq!(critical_line["tmc_position_actual"], 5678);
        assert_eq!(critical_line["position_error"], -9);
        assert_eq!(critical_line["pid_velocity_actual"], 321);
        assert_eq!(critical_line["cached_velocity_clamped"], true);
        let status_line = lines[1];
        assert_eq!(status_line["source_kind"], 0);
        assert_eq!(status_line["source_index"], 255);
        assert_eq!(status_line["dropped_event_log_count"], 4);
        let budget = version >= 22;
        assert_eq!(
            status_line["trace_deadline_pressure_count"],
            if budget { Value::from(6) } else { Value::Null }
        );
        assert_eq!(
            status_line["max_spi_sample_cycles"],
            if budget { Value::from(77) } else { Value::Null }
        );
        let event_line = lines[2];
        assert_eq!(event_line["event_id"], 12);
        assert_eq!(event_line["args"], serde_json::json!([1, 0, 1]));
    }
}
