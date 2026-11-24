//! Device header, counters and steady-state statistics.

use std::collections::BTreeMap;

use super::{range_text, segment};
use crate::DeviceReport;

/// `lo..hi` of the named steady-state range, or `n/a`.
fn named_range(ranges: &BTreeMap<String, (i64, i64)>, name: &str) -> String {
    ranges
        .get(name)
        .map_or_else(|| "n/a".to_owned(), |&range| range_text(range))
}

/// Append the lines of one device and its motion segments.
pub fn render(device: &DeviceReport, lines: &mut Vec<String>) {
    let or_question = |text: &str| if text.is_empty() { "?" } else { text }.to_owned();
    let labels = if device.source_labels.is_empty() {
        "unlabeled".to_owned()
    } else {
        device.source_labels.join(",")
    };
    lines.push(format!(
        "dev{} {} {} serial={} metadata_serial={} labels={labels} \
         decode_errors={}",
        device.device_index,
        or_question(&device.usb_path),
        or_question(&device.product),
        or_question(&device.serial),
        or_question(&device.metadata_serial),
        device.decode_errors,
    ));
    let defaulted = if device.clock_defaulted {
        " (default)"
    } else {
        ""
    };
    lines.push(format!(
        "  clock_hz={}{defaulted} duplicates={} host_loss channel_drops={} resync_bytes={} \
         usb_errors={}",
        device.clock_hz,
        device.duplicate_frames,
        device.host_loss.channel_drops,
        device.host_loss.resync_bytes,
        device.host_loss.usb_errors,
    ));
    lines.push(format!(
        "  frames={:?} missing={} gaps={:?}",
        device.frame_counts, device.missing_frames, device.sequence_gaps
    ));
    let delta = |name: &str| device.status_deltas.get(name).copied().unwrap_or(0);
    lines.push(format!(
        "  status_delta dropped={} endpoint={} spi={} watchdog={}",
        delta("dropped_motion_sample_count"),
        delta("endpoint_not_ready_count"),
        delta("spi_error_count"),
        delta("watchdog_or_step_overrun_count"),
    ));
    let ranges = &device.ranges;
    let flags = ranges.get("accel_ff_flags").map_or(0, |range| range.1);
    lines.push(format!(
        "  steady>={:.1}s samples={} voltage_diff={} pos={} vel={} torque={} flux={} ud={} uq={} \
         ud_delta={} uq_delta={} iq={} id={} iux={} iwy={} adc0_raw={} adc1_raw={} \
         accel_ff={} gain={} flags=0x{flags:02x}",
        device.steady_after_s,
        device.steady_samples,
        device.voltage_limited_samples,
        named_range(ranges, "position_error"),
        named_range(ranges, "velocity_error"),
        named_range(ranges, "actual_torque"),
        named_range(ranges, "actual_flux"),
        named_range(ranges, "ud"),
        named_range(ranges, "uq"),
        named_range(ranges, "ud_delta"),
        named_range(ranges, "uq_delta"),
        named_range(ranges, "foc_iq"),
        named_range(ranges, "foc_id"),
        named_range(ranges, "foc_iux"),
        named_range(ranges, "foc_iwy"),
        named_range(ranges, "adc_i0_raw"),
        named_range(ranges, "adc_i1_raw"),
        named_range(ranges, "accel_ff_offset"),
        named_range(ranges, "accel_ff_gain"),
    ));
    let multiple_sources = device.critical_source_keys.len() > 1;
    for motion in &device.motion_segments {
        segment::render(motion, multiple_sources, lines);
    }
}
