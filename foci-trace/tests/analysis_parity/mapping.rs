//! Maps the Rust report into the JSON shape of the Python reference dump.
//!
//! Only the sections that are ported so far appear; each stage task extends this together with
//! the harness's `PORTED_SECTIONS`.

use foci_trace_analysis::phase::bounds::{BoundaryDecision, RejectionReason};
use foci_trace_analysis::{CurrentAuthority, DeviceReport, PhaseReport, Report, SegmentReport};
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

/// An optional float as a number or null.
fn optional_float(value: Option<f64>) -> Value {
    value.map_or(Value::Null, float)
}

/// An optional `(min, max)` pair as a two-element array or null.
fn optional_range(range: Option<(i64, i64)>) -> Value {
    range.map_or(Value::Null, |(low, high)| json!([low, high]))
}

fn authority_shape(authority: &CurrentAuthority) -> Value {
    json!({
        "near_limit_samples": authority.near_limit_samples,
        "near_limit_sample_coverage": float(authority.near_limit_sample_coverage),
        "near_limit_longest_run_s": float(authority.near_limit_longest_run_s),
        "sign_agreement_samples": authority.sign_agreement_samples,
        "actual_to_command_abs_median": optional_float(authority.actual_to_command_abs_median),
        "target_to_command_abs_median": optional_float(authority.target_to_command_abs_median),
        "actual_to_target_abs_median": optional_float(authority.actual_to_target_abs_median),
        "iq_to_actual_abs_median": optional_float(authority.iq_to_actual_abs_median),
        "uq_limited_range": optional_range(Some(authority.uq_limited_range)),
        "uq_delta_range": optional_range(Some(authority.uq_delta_range)),
        "uq_to_limit_abs_median": optional_float(authority.uq_to_limit_abs_median),
        "voltage_rail_samples": authority.voltage_rail_samples,
        "adc_i0_delta_range": optional_range(authority.adc_i0_delta_range),
        "adc_i1_delta_range": optional_range(authority.adc_i1_delta_range),
    })
}

/// The dump's name of a marker-bounds decision.
pub fn decision_name(decision: BoundaryDecision) -> &'static str {
    match decision {
        BoundaryDecision::NoMarkers => "no_markers",
        BoundaryDecision::Accepted(_) => "accepted",
        BoundaryDecision::Rejected(reason) => match reason {
            RejectionReason::InvalidClass => "invalid_class",
            RejectionReason::SameClass => "same_class",
            RejectionReason::DropFlag => "drop_flag",
            RejectionReason::ChainGap => "chain_gap",
            RejectionReason::NoStatusBefore => "no_status_before",
            RejectionReason::NoStatusAfter => "no_status_after",
            RejectionReason::DroppedCountChanged => "dropped_count_changed",
            RejectionReason::ClassRegression => "class_regression",
        },
    }
}

fn phase_shape(phase: &PhaseReport) -> Value {
    json!({
        "name": phase.name.as_str(),
        "critical_samples": phase.critical_samples,
        "fitted_error_rms_steps": float(phase.fitted_error_rms_steps),
        "fitted_error_peak_steps": float(phase.fitted_error_peak_steps),
        "fitted_error_median_steps": float(phase.fitted_error_median_steps),
        "fitted_error_final_steps": float(phase.fitted_error_final_steps),
        "actual_torque_range": optional_range(Some(phase.actual_torque_range)),
        "torque_target_range": optional_range(Some(phase.torque_target_range)),
        "actual_to_target_abs_median": optional_float(phase.actual_to_target_abs_median),
        "uq_to_limit_abs_median": optional_float(phase.uq_to_limit_abs_median),
        "uq_to_limit_abs_peak": optional_float(phase.uq_to_limit_abs_peak),
        "voltage_rail_samples": phase.voltage_rail_samples,
        "accel_feedforward_offset_range":
            optional_range(Some(phase.accel_feedforward_offset_range)),
        "accel_feedforward_nonzero_samples": phase.accel_feedforward_nonzero_samples,
        "accel_feedforward_sign_agreement_samples":
            phase.accel_feedforward_sign_agreement_samples,
        "accel_feedforward_sign_comparable_samples":
            phase.accel_feedforward_sign_comparable_samples,
        "velocity_feedforward_offset_range":
            optional_range(Some(phase.velocity_feedforward_offset_range)),
        "velocity_feedforward_nonzero_samples": phase.velocity_feedforward_nonzero_samples,
        "velocity_feedforward_sign_agreement_samples":
            phase.velocity_feedforward_sign_agreement_samples,
        "velocity_feedforward_sign_comparable_samples":
            phase.velocity_feedforward_sign_comparable_samples,
        "velocity_ff_clamp_engaged_samples": phase.velocity_ff_clamp_engaged_samples,
        "target_velocity_range": optional_range(Some(phase.target_velocity_range)),
        "velocity_actual_range": optional_range(phase.velocity_actual_range),
        "velocity_effective_target_range": optional_range(phase.velocity_effective_target_range),
        "velocity_error_rms": optional_float(phase.velocity_error_rms),
        "velocity_error_peak": optional_float(phase.velocity_error_peak),
        "velocity_actual_to_effective_target_abs_median":
            optional_float(phase.velocity_actual_to_effective_target_abs_median),
        "velocity_pidin_target_range": optional_range(phase.velocity_pidin_target_range),
        "velocity_pidout_target_range": optional_range(phase.velocity_pidout_target_range),
        "iq_to_actual_abs_median": optional_float(phase.iq_to_actual_abs_median),
        "uq_limited_range": optional_range(Some(phase.uq_limited_range)),
        "post_discriminator": phase.post_discriminator.map(|kind| kind.as_str()),
        "kinematic_fallback": phase.kinematic_fallback,
        "phase_boundary_source": phase.phase_boundary_source.as_str(),
    })
}

fn segment_shape(segment: &SegmentReport) -> Value {
    json!({
        "segment_index": segment.segment_index,
        "source_key": [segment.source_key.0, segment.source_key.1],
        "start_s": float(segment.start_s),
        "duration_s": float(segment.duration_s),
        "step_delta": segment.step_delta,
        "critical_samples": segment.critical_samples,
        "control_detail_samples": segment.control_detail_samples,
        "critical_max_gap_s": float(segment.critical_max_gap_s),
        "control_detail_max_gap_s": optional_float(segment.control_detail_max_gap_s),
        "current_path_max_gap_s": optional_float(segment.current_path_max_gap_s),
        "trace_gap_suspect": segment.trace_gap_suspect,
        "fitted_error_rms_steps": float(segment.fitted_error_rms_steps),
        "fitted_error_peak_steps": float(segment.fitted_error_peak_steps),
        "actual_torque_range": optional_range(Some(segment.actual_torque_range)),
        "torque_target_range": optional_range(Some(segment.torque_target_range)),
        "uq_limited_range": optional_range(Some(segment.uq_limited_range)),
        "voltage_rail_samples": segment.voltage_rail_samples,
        "torque_command_range": optional_range(segment.torque_command_range),
        "torque_command_saturated_samples": segment.torque_command_saturated_samples,
        "actual_to_command_abs_median": optional_float(segment.actual_to_command_abs_median),
        "foc_iq_range": optional_range(segment.foc_iq_range),
        "foc_id_range": optional_range(segment.foc_id_range),
        "foc_iux_range": optional_range(segment.foc_iux_range),
        "foc_iwy_range": optional_range(segment.foc_iwy_range),
        "adc_i0_raw_range": optional_range(segment.adc_i0_raw_range),
        "adc_i1_raw_range": optional_range(segment.adc_i1_raw_range),
        "current_authority": segment.current_authority.as_ref().map(authority_shape),
        "accel_feedforward_offset_range":
            optional_range(Some(segment.accel_feedforward_offset_range)),
        "accel_feedforward_gain_range": optional_range(Some(segment.accel_feedforward_gain_range)),
        "accel_feedforward_flags": segment.accel_feedforward_flags,
        "phase_reports": segment.phase_reports.iter().map(phase_shape).collect::<Vec<_>>(),
        "boundary_decision": segment.boundary_decision.map(decision_name),
        "event_log_lossless":
            segment.boundary_decision.and_then(BoundaryDecision::event_log_lossless),
    })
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
    let motion_segments: Vec<Value> = device.motion_segments.iter().map(segment_shape).collect();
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
