//! Maps the Rust report into the JSON shape of the Python reference dump.
//!
//! Only the sections that are ported so far appear; each stage task extends this together with
//! the harness's `PORTED_SECTIONS`.

use foci_trace_analysis::{DeviceReport, Report};
use serde_json::{Map, Value, json};

/// Spelling of a float the way the dump writes non-finite values, a number otherwise.
fn float(value: f64) -> Value {
    if value.is_nan() {
        json!("NaN")
    } else if value.is_infinite() {
        json!(if value > 0.0 { "Infinity" } else { "-Infinity" })
    } else {
        json!(value)
    }
}

fn device_shape(device: &DeviceReport) -> Value {
    let frame_counts: Map<String, Value> = device
        .frame_counts
        .iter()
        .map(|(frame_type, count)| (frame_type.to_string(), json!(count)))
        .collect();
    let sequence_gaps: Map<String, Value> = device
        .sequence_gaps
        .iter()
        .map(|(size, count)| (size.to_string(), json!(count)))
        .collect();
    let status_deltas: Map<String, Value> = device
        .status_deltas
        .iter()
        .map(|(name, delta)| (name.clone(), json!(delta)))
        .collect();
    let ranges: Map<String, Value> = device
        .ranges
        .iter()
        .map(|(name, (low, high))| (name.clone(), json!([low, high])))
        .collect();
    let source_keys: Vec<Value> = device
        .critical_source_keys
        .iter()
        .map(|(kind, index)| json!([kind, index]))
        .collect();
    let motion_segments: Vec<Value> = device
        .motion_segments
        .iter()
        .map(|segment| {
            json!({
                "segment_index": segment.segment_index,
                "source_key": [segment.source_key.0, segment.source_key.1],
                "start_s": float(segment.start_s),
                "duration_s": float(segment.duration_s),
                "step_delta": segment.step_delta,
                "critical_samples": segment.critical_samples,
                "control_detail_samples": segment.control_detail_samples,
            })
        })
        .collect();
    json!({
        "device_index": device.device_index,
        "usb_path": device.usb_path,
        "product": device.product,
        "serial": device.serial,
        "metadata_serial": device.metadata_serial,
        "source_labels": device.source_labels,
        "critical_source_keys": source_keys,
        "multiple_motion_sources": device.critical_source_keys.len() > 1,
        "frame_counts": frame_counts,
        "missing_frames": device.missing_frames,
        "sequence_gaps": sequence_gaps,
        "status_deltas": status_deltas,
        "steady_after_s": float(device.steady_after_s),
        "steady_samples": device.steady_samples,
        "voltage_limited_samples": device.voltage_limited_samples,
        "ranges": ranges,
        "motion_segments": motion_segments,
        "decode_errors": device.decode_errors,
    })
}

/// The Rust report in the Python dump's shape, rooted at `report`.
pub fn to_python_shape(report: &Report) -> Value {
    let devices: Vec<Value> = report.devices.iter().map(device_shape).collect();
    json!({
        "report": {
            "devices": devices,
            "truncated_tail_bytes": report.truncated_tail_bytes,
        }
    })
}

/// The Python-shaped report plus the counters only the Rust port has, for hand-written
/// expectations whose pointers address the report root (`/devices/0/duplicate_frames`).
pub fn to_expectation_shape(report: &Report) -> Value {
    let mut shape = to_python_shape(report)["report"].take();
    for (device, mapped) in report
        .devices
        .iter()
        .zip(shape["devices"].as_array_mut().expect("devices list"))
    {
        mapped["duplicate_frames"] = json!(device.duplicate_frames);
        mapped["host_loss"] = json!({
            "channel_drops": device.host_loss.channel_drops,
            "resync_bytes": device.host_loss.resync_bytes,
            "usb_errors": device.host_loss.usb_errors,
        });
    }
    shape
}
