//! End-to-end tests of `foci-trace analyze`.

use std::path::{Path, PathBuf};

use assert_cmd::Command;
use foci_trace_capture::{CaptureClock, CaptureWriter, ZstdWriter};
use tempfile::TempDir;

fn corpus(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../tests/corpus/analysis")
        .join(name)
}

fn analyze(args: &[&str]) -> assert_cmd::assert::Assert {
    Command::cargo_bin("foci-trace")
        .expect("binary builds")
        .arg("analyze")
        .args(args)
        .assert()
}

fn stdout_of(assert: &assert_cmd::assert::Assert) -> String {
    String::from_utf8(assert.get_output().stdout.clone()).expect("utf-8 stdout")
}

fn write_device_only_capture(path: &Path) {
    let clock = CaptureClock::new().expect("clock");
    let mut writer = CaptureWriter::new(std::fs::File::create(path).unwrap(), &clock).unwrap();
    writer
        .write_device_table(0, 1, "usb-0", "FOCI OpenFFBoard", "SER0", &[])
        .unwrap();
    writer.flush().unwrap();
}

#[test]
fn analyze_json_has_schema_1() {
    let capture = corpus("real/v22-row6-clean.cap");

    let assert = analyze(&[capture.to_str().unwrap(), "--json"]).code(0);

    let value: serde_json::Value = serde_json::from_str(&stdout_of(&assert)).expect("valid JSON");
    assert_eq!(value["schema"], 1);
    assert!(!value["devices"].as_array().unwrap().is_empty());
}

#[test]
fn text_report_has_decode_errors_token_per_device() {
    let capture = corpus("synthetic/synth-two-source.cap");
    let json = analyze(&[capture.to_str().unwrap(), "--json"]).code(0);
    let value: serde_json::Value = serde_json::from_str(&stdout_of(&json)).unwrap();
    let devices = value["devices"].as_array().unwrap().len();

    let text = stdout_of(&analyze(&[capture.to_str().unwrap()]).code(0));

    assert_eq!(text.matches("decode_errors=").count(), devices);
    for (index, device) in value["devices"].as_array().unwrap().iter().enumerate() {
        let expected = format!("decode_errors={}", device["decode_errors"]);
        let identity = text
            .lines()
            .find(|line| line.starts_with(&format!("dev{index} ")))
            .unwrap_or_else(|| panic!("no block starts at dev{index}"));
        assert!(
            identity.contains(&expected),
            "dev{index} identity line lacks {expected}: {identity}"
        );
    }
}

#[test]
fn lone_corexy_selector_exits_2() {
    let capture = corpus("synthetic/synth-corexy-pair.cap");

    analyze(&[capture.to_str().unwrap(), "--corexy-plus", "dev0"]).code(2);
}

#[test]
fn negative_motion_min_steps_exits_2() {
    let capture = corpus("synthetic/synth-tracking-skips.cap");

    analyze(&[capture.to_str().unwrap(), "--motion-min-steps", "-1"]).code(2);
}

#[test]
fn motion_min_steps_changes_segment_count() {
    let capture = corpus("synthetic/synth-tracking-skips.cap");
    let segments = |min_steps: &str| {
        let assert = analyze(&[
            capture.to_str().unwrap(),
            "--json",
            "--motion-min-steps",
            min_steps,
        ])
        .code(0);
        let value: serde_json::Value = serde_json::from_str(&stdout_of(&assert)).unwrap();
        value["devices"][0]["motion_segments"]
            .as_array()
            .unwrap()
            .len()
    };

    assert_eq!(segments("1000"), 1);
    assert_eq!(segments("100000000"), 0);
}

#[test]
fn real_capture_text_report_has_no_debug_formatting() {
    for name in [
        "v22-row6-clean.cap",
        "v22-row1-skips-events.cap",
        "v22-row5b-skips.cap",
    ] {
        let capture = corpus(&format!("real/{name}"));

        let text = stdout_of(&analyze(&[capture.to_str().unwrap()]).code(0));

        for leak in ["Some(", "None", "Accepted(", "Rejected(", "NoMarkers"] {
            assert!(!text.contains(leak), "{name}: report contains {leak}");
        }
    }
}

#[test]
fn selector_matching_nothing_exits_1() {
    let capture = corpus("synthetic/synth-corexy-pair.cap");

    let assert = analyze(&[
        capture.to_str().unwrap(),
        "--corexy-plus",
        "nonexistent",
        "--corexy-minus",
        "dev0",
    ])
    .code(1);

    let stderr = String::from_utf8(assert.get_output().stderr.clone()).unwrap();
    assert!(stderr.contains("nonexistent"), "{stderr}");
}

#[test]
fn unreadable_file_exits_2() {
    analyze(&["/nonexistent/capture.cap"]).code(2);
}

#[test]
fn protocol_19_capture_exits_1_with_device_in_message() {
    let capture = corpus("synthetic/synth-mixed-v19-v20.cap");

    let assert = analyze(&[capture.to_str().unwrap()]).code(1);

    let stderr = String::from_utf8(assert.get_output().stderr.clone()).unwrap();
    assert!(
        stderr.contains("device") && stderr.contains("v19"),
        "{stderr}"
    );
}

#[test]
fn empty_capture_exits_2() {
    let dir = TempDir::new().unwrap();
    let path = dir.path().join("empty.cap");
    std::fs::write(&path, b"").unwrap();

    let assert = analyze(&[path.to_str().unwrap()]).code(2);

    let stderr = String::from_utf8(assert.get_output().stderr.clone()).unwrap();
    assert!(stderr.contains("empty capture"), "{stderr}");
}

#[test]
fn capture_with_only_a_device_table_exits_0() {
    let dir = TempDir::new().unwrap();
    let path = dir.path().join("device-only.cap");
    write_device_only_capture(&path);

    let assert = analyze(&[path.to_str().unwrap(), "--json"]).code(0);

    let value: serde_json::Value = serde_json::from_str(&stdout_of(&assert)).unwrap();
    let devices = value["devices"].as_array().unwrap();
    assert_eq!(devices.len(), 1);
    assert_eq!(devices[0]["motion_segments"], serde_json::json!([]));
}

#[test]
fn zstd_capture_is_analyzed() {
    let dir = TempDir::new().unwrap();
    let path = dir.path().join("device-only.cap.zst");
    let clock = CaptureClock::new().expect("clock");
    let mut writer = ZstdWriter::new(std::fs::File::create(&path).unwrap(), &clock).unwrap();
    writer
        .write_device_table(0, 1, "usb-0", "FOCI OpenFFBoard", "SER0", &[])
        .unwrap();
    writer.finish().unwrap();

    let assert = analyze(&[path.to_str().unwrap(), "--json"]).code(0);

    let value: serde_json::Value = serde_json::from_str(&stdout_of(&assert)).unwrap();
    assert_eq!(value["devices"][0]["serial"], "SER0");
}
