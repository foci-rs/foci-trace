//! Renderer behaviour on empty and populated reports.

use foci_trace_analysis::render::{json, text};
use foci_trace_analysis::test_support::{
    CriticalFields, FRAME_TYPE_CRITICAL, FrameBuilder, critical,
};
use foci_trace_analysis::{CaptureEvent, Config, Report, analyze};
use foci_trace_proto::decode_frame;

fn two_device_report() -> Report {
    let mut events = Vec::new();
    for device in 0..2u16 {
        events.push(CaptureEvent::Device {
            device,
            usb_path: format!("1-{device}"),
            product: "FOCI OpenFFBoard".to_owned(),
            serial: "S".to_owned(),
        });
        let builder = FrameBuilder::new(22, FRAME_TYPE_CRITICAL)
            .sequence(1)
            .boot_id(1)
            .ticks(0)
            .payload(critical(&CriticalFields::default()));
        events.push(CaptureEvent::Frame {
            device,
            host_ns: 0,
            frame: decode_frame(&builder.build()).expect("builder output decodes"),
        });
    }
    analyze(events, &Config::default()).expect("analysis succeeds")
}

#[test]
fn all_empty_report_renders_in_both_formats() {
    let report = Report::default();

    assert_eq!(text::render(&report), "");
    let value = json::to_value(&report);
    assert_eq!(value["schema"], 1);
    assert_eq!(value["devices"], serde_json::json!([]));
}

#[test]
fn text_has_a_decode_errors_token_per_device() {
    let rendered = text::render(&two_device_report());

    assert_eq!(rendered.matches("decode_errors=0").count(), 2);
}

#[test]
fn json_has_every_top_level_section() {
    let value = json::to_value(&two_device_report());
    let object = value.as_object().expect("top level is an object");

    for key in [
        "schema",
        "devices",
        "commissioning",
        "contour_segments",
        "corexy",
        "tracking_lag",
        "truncated_tail_bytes",
    ] {
        assert!(object.contains_key(key), "missing {key}");
    }
    assert_eq!(value["devices"].as_array().map(Vec::len), Some(2));
}
