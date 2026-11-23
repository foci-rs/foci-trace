//! Decode FOCI trace capture files to JSONL.

use std::io::{Read, Write};

use foci_trace_capture::{
    CaptureError, CaptureReader, RECORD_TYPE_DEVICE_TABLE, RECORD_TYPE_FIRMWARE_FRAME,
    RECORD_TYPE_HOST_LOSS, open_capture,
};
use foci_trace_proto::{Frame, FrameBody, OpaqueReason, decode_frame};
use serde_json::json;

use crate::args::DecodeArgs;

/// Error type for decode operations.
#[derive(Debug, thiserror::Error)]
pub enum DecodeError {
    #[error("IO error: {0}")]
    Io(#[from] std::io::Error),

    #[error("empty capture")]
    Empty,

    #[error("capture error: {0}")]
    Capture(#[from] CaptureError),

    #[error("JSON serialization error: {0}")]
    Json(#[from] serde_json::Error),
}

/// Run the decode command, writing JSONL to the given output.
pub fn run_decode<R: Read + 'static, W: Write>(
    _args: DecodeArgs,
    input: R,
    mut output: W,
) -> Result<(), DecodeError> {
    let opened = open_capture(input)?;
    let mut reader = CaptureReader::new(opened).map_err(|e| match e {
        CaptureError::Empty => DecodeError::Empty,
        other => DecodeError::Capture(other),
    })?;

    writeln!(output, "{}", json!({"t": "schema", "schema": 1}))?;

    writeln!(
        output,
        "{}",
        json!({
            "t": "header",
            "file_version": reader.file_version(),
            "start_unix_ns": reader.start_unix_ns(),
            "start_mono_ns": reader.start_mono_ns(),
        })
    )?;

    for record in reader.records() {
        let record = record?;

        match record.record_type {
            RECORD_TYPE_DEVICE_TABLE => {
                let device = decode_device_table(&record.payload);
                writeln!(
                    output,
                    "{}",
                    json!({
                        "t": "device",
                        "device": record.device_index,
                        "host_ns": record.host_recv_ns,
                        "usb_path": device.usb_path,
                        "product": device.product,
                        "serial": device.serial,
                        "metadata_hex": device.metadata_hex,
                    })
                )?;
            }
            RECORD_TYPE_FIRMWARE_FRAME => match decode_frame(&record.payload) {
                Ok(frame) => {
                    write_frame(
                        &mut output,
                        record.device_index,
                        record.host_recv_ns,
                        &frame,
                    )?;
                }
                Err(e) => {
                    writeln!(
                        output,
                        "{}",
                        json!({
                            "t": "decode_error",
                            "device": record.device_index,
                            "host_ns": record.host_recv_ns,
                            "reason": e.to_string(),
                            "raw_hex": hex::encode(&record.payload),
                        })
                    )?;
                }
            },
            RECORD_TYPE_HOST_LOSS => {
                if record.payload.len() < 32 {
                    writeln!(
                        output,
                        "{}",
                        json!({
                            "t": "decode_error",
                            "device": record.device_index,
                            "host_ns": record.host_recv_ns,
                            "reason": "host loss payload too short",
                            "raw_hex": hex::encode(&record.payload),
                        })
                    )?;
                } else {
                    let interval_start_ns =
                        u64::from_le_bytes(record.payload[0..8].try_into().unwrap());
                    let channel_drops =
                        u64::from_le_bytes(record.payload[8..16].try_into().unwrap());
                    let resync_bytes =
                        u64::from_le_bytes(record.payload[16..24].try_into().unwrap());
                    let usb_errors = u64::from_le_bytes(record.payload[24..32].try_into().unwrap());
                    writeln!(
                        output,
                        "{}",
                        json!({
                            "t": "host_loss",
                            "device": record.device_index,
                            "host_ns": record.host_recv_ns,
                            "interval_start_ns": interval_start_ns,
                            "channel_drops": channel_drops,
                            "resync_bytes": resync_bytes,
                            "usb_errors": usb_errors,
                        })
                    )?;
                }
            }
            _ => {
                // Unknown record types are already skipped by the reader
            }
        }
    }

    if reader.truncated_tail_bytes() > 0 {
        writeln!(
            output,
            "{}",
            json!({
                "t": "truncated",
                "tail_bytes": reader.truncated_tail_bytes(),
            })
        )?;
    }

    Ok(())
}

struct DeviceTable {
    usb_path: String,
    product: String,
    serial: String,
    metadata_hex: String,
}

fn decode_device_table(payload: &[u8]) -> DeviceTable {
    let mut offset = 0;

    // Helper to safely read a string field
    let read_string = |offset: &mut usize| -> Option<String> {
        if *offset + 2 > payload.len() {
            return None;
        }
        let len = u16::from_le_bytes(payload[*offset..*offset + 2].try_into().unwrap()) as usize;
        *offset += 2;
        let end = *offset + len;
        if end > payload.len() {
            return None;
        }
        let s = String::from_utf8_lossy(&payload[*offset..end]).to_string();
        *offset = end;
        Some(s)
    };

    // Read usb_path, product, serial
    let usb_path = read_string(&mut offset).unwrap_or_default();
    let product = read_string(&mut offset).unwrap_or_default();
    let serial = read_string(&mut offset).unwrap_or_default();

    // Read metadata
    let metadata_hex = if offset + 4 <= payload.len() {
        let metadata_len =
            u32::from_le_bytes(payload[offset..offset + 4].try_into().unwrap()) as usize;
        offset += 4;
        let end = offset + metadata_len;
        if end <= payload.len() {
            hex::encode(&payload[offset..end])
        } else {
            String::new()
        }
    } else {
        String::new()
    };

    DeviceTable {
        usb_path,
        product,
        serial,
        metadata_hex,
    }
}

fn write_frame<W: Write>(
    output: &mut W,
    device_index: u16,
    host_recv_ns: u64,
    frame: &Frame,
) -> Result<(), DecodeError> {
    let header = &frame.header;

    // Helper to build base frame object with header fields
    let base_obj = || {
        json!({
            "t": "frame",
            "device": device_index,
            "host_ns": host_recv_ns,
            "protocol_version": header.protocol_version,
            "header_len": header.header_len,
            "payload_len": header.payload_len,
            "frame_type": header.frame_type,
            "flags": header.flags,
            "source_kind": header.source_kind,
            "source_index": header.source_index,
            "sequence": header.sequence,
            "timestamp_ticks": header.timestamp_ticks,
            "boot_id": header.boot_id,
        })
    };

    match &frame.body {
        FrameBody::Critical(critical) => {
            let mut obj = json!({
                "t": "frame",
                "device": device_index,
                "host_ns": host_recv_ns,
                "protocol_version": header.protocol_version,
                "header_len": header.header_len,
                "payload_len": header.payload_len,
                "frame_type": header.frame_type,
                "flags": header.flags,
                "source_kind": header.source_kind,
                "source_index": header.source_index,
                "sequence": header.sequence,
                "timestamp_ticks": header.timestamp_ticks,
                "boot_id": header.boot_id,
                "kind": "critical",
                "step_position": critical.step_position,
                "tmc_position_actual": critical.tmc_position_actual,
                "position_error": critical.position_error,
                "target_velocity": critical.target_velocity,
                "pid_velocity_actual": critical.pid_velocity_actual,
                "cached_pid_velocity_offset": critical.cached_pid_velocity_offset,
                "velocity_error": critical.velocity_error,
                "enable_and_direction": critical.enable_and_direction,
                "sample_flags": critical.sample_flags,
                "timer_queue_depth": critical.timer_queue_depth,
                "step_timer_jitter": critical.step_timer_jitter,
                "min_deadline_slack": critical.min_deadline_slack,
                "last_served_step_tick": critical.last_served_step_tick,
                "last_klipper_command_service_tick": critical.last_klipper_command_service_tick,
                "missed_or_deferred_step_counter": critical.missed_or_deferred_step_counter,
                "interim_foc_uq_ud": critical.interim_foc_uq_ud,
                "interim_foc_uq_ud_limited": critical.interim_foc_uq_ud_limited,
                "cached_accel_torque_offset": critical.cached_accel_torque_offset,
                "accel_feedforward_gain_permille": critical.accel_feedforward_gain_permille,
                "accel_feedforward_flags": critical.accel_feedforward_flags,
                "cached_velocity_transient_offset": critical.cached_velocity_transient_offset,
                "cached_velocity_clamped": critical.cached_velocity_clamped,
            });
            if let Some(v) = critical.interim_pidin_target_torque {
                obj["interim_pidin_target_torque"] = json!(v);
            }
            if let Some(v) = critical.interim_pid_torque_target_actual {
                obj["interim_pid_torque_target_actual"] = json!(v);
            }
            if let Some(v) = critical.pid_torque_flux_target {
                obj["pid_torque_flux_target"] = json!(v);
            }
            if let Some(v) = critical.pid_torque_flux_actual {
                obj["pid_torque_flux_actual"] = json!(v);
            }
            if let Some(v) = critical.interim_foc_iq_id {
                obj["interim_foc_iq_id"] = json!(v);
            }
            if let Some(v) = critical.interim_foc_iwy_iux {
                obj["interim_foc_iwy_iux"] = json!(v);
            }
            if let Some(v) = critical.interim_adc_i1_i0 {
                obj["interim_adc_i1_i0"] = json!(v);
            }
            writeln!(output, "{}", obj)?;
        }
        FrameBody::CurrentPath(current_path) => {
            let mut obj = base_obj();
            obj["kind"] = json!("current_path");
            // Flatten current_path fields into the frame object
            let payload_json = serde_json::to_value(current_path)?;
            if let Some(payload_obj) = payload_json.as_object() {
                for (k, v) in payload_obj {
                    obj[k] = v.clone();
                }
            }
            writeln!(output, "{}", obj)?;
        }
        FrameBody::ControlDetail(control_detail) => {
            let mut obj = base_obj();
            obj["kind"] = json!("control_detail");
            let payload_json = serde_json::to_value(control_detail)?;
            if let Some(payload_obj) = payload_json.as_object() {
                for (k, v) in payload_obj {
                    obj[k] = v.clone();
                }
            }
            writeln!(output, "{}", obj)?;
        }
        FrameBody::Status(status) => {
            let mut obj = base_obj();
            obj["kind"] = json!("status");
            let payload_json = serde_json::to_value(status)?;
            if let Some(payload_obj) = payload_json.as_object() {
                for (k, v) in payload_obj {
                    obj[k] = v.clone();
                }
            }
            writeln!(output, "{}", obj)?;
        }
        FrameBody::Event(event) => {
            let mut obj = base_obj();
            obj["kind"] = json!("event");
            let payload_json = serde_json::to_value(event)?;
            if let Some(payload_obj) = payload_json.as_object() {
                for (k, v) in payload_obj {
                    obj[k] = v.clone();
                }
            }
            // Manually add args array with only arg_count elements (Python behavior)
            let arg_count = usize::from(event.arg_count).min(4);
            obj["args"] = json!(&event.args[0..arg_count]);
            writeln!(output, "{}", obj)?;
        }
        FrameBody::Metadata(metadata) => {
            let mut obj = base_obj();
            obj["kind"] = json!("metadata");
            let payload_json = serde_json::to_value(metadata)?;
            if let Some(payload_obj) = payload_json.as_object() {
                for (k, v) in payload_obj {
                    obj[k] = v.clone();
                }
            }
            writeln!(output, "{}", obj)?;
        }
        FrameBody::ControlState(control_state) => {
            let mut obj = base_obj();
            obj["kind"] = json!("control_state");
            let payload_json = serde_json::to_value(control_state)?;
            if let Some(payload_obj) = payload_json.as_object() {
                for (k, v) in payload_obj {
                    obj[k] = v.clone();
                }
            }
            writeln!(output, "{}", obj)?;
        }
        FrameBody::Opaque { reason, payload } => {
            let reason_str = match reason {
                OpaqueReason::UnknownFrameType => "unknown_frame_type",
                OpaqueReason::UnsupportedVersion => "unsupported_version",
            };
            writeln!(
                output,
                "{}",
                json!({
                    "t": "opaque",
                    "device": device_index,
                    "host_ns": host_recv_ns,
                    "reason": reason_str,
                    "protocol_version": header.protocol_version,
                    "header_len": header.header_len,
                    "payload_len": header.payload_len,
                    "frame_type": header.frame_type,
                    "flags": header.flags,
                    "source_kind": header.source_kind,
                    "source_index": header.source_index,
                    "sequence": header.sequence,
                    "timestamp_ticks": header.timestamp_ticks,
                    "boot_id": header.boot_id,
                    "payload_hex": hex::encode(payload.as_ref()),
                })
            )?;
        }
    }

    Ok(())
}
