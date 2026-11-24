//! Per-segment metrics: fitted error, trace gaps, current authority and feedforward.
//!
//! Ports `_finalize_motion_segments`; the phase reports come from the phase stage.

pub mod current_authority;
pub mod feedforward;
pub mod fit_error;
pub mod gaps;

#[cfg(test)]
mod fixtures;

use crate::config::Config;
use crate::ingest::device::DeviceTrace;
use crate::ingest::traces::{ControlDetailObs, CriticalObs, CurrentPathObs};
use crate::phase::report::velocity_tracking_available;
use crate::phase::{self, PhaseContext, SegmentSamples};
use crate::report::SegmentReport;
use crate::segment::{MotionGroup, device_motion_groups, device_segments, source_samples};
use crate::stats::min_max;

/// Range of the values the function yields; `None` when it yields nothing.
fn range_of<T, I>(items: &[&T], value: impl Fn(&T) -> I) -> Option<(i64, i64)>
where
    I: Into<i64>,
{
    let values: Vec<i64> = items.iter().map(|item| value(item).into()).collect();
    min_max(&values)
}

/// Metrics of one motion group, merged over the segment `base` that segmentation produced.
fn segment_metrics(
    device: &DeviceTrace,
    group: &MotionGroup,
    base: SegmentReport,
) -> SegmentReport {
    let boot = &device.boots[group.boot_index];
    let all_samples = source_samples(boot, group.source);
    let samples = &all_samples[group.range.clone()];
    let first_tick = samples[0].timestamp_ticks;
    let last_tick = samples[samples.len() - 1].timestamp_ticks;
    let in_segment = |ticks: u64, key: crate::ingest::traces::SourceKey| {
        (key.kind, key.index) == group.source && (first_tick..=last_tick).contains(&ticks)
    };
    let details: Vec<&ControlDetailObs> = boot
        .control_detail
        .iter()
        .filter(|d| in_segment(d.timestamp_ticks, d.source_key))
        .collect();
    let paths: Vec<&CurrentPathObs> = boot
        .current_path
        .iter()
        .filter(|p| in_segment(p.timestamp_ticks, p.source_key))
        .collect();

    let critical_gap_s =
        gaps::max_gap_s(samples.iter().map(|s| s.timestamp_ticks), device.clock_hz);
    let control_detail_max_gap_s =
        gaps::max_gap_s(details.iter().map(|d| d.timestamp_ticks), device.clock_hz);
    let current_path_max_gap_s =
        gaps::max_gap_s(paths.iter().map(|p| p.timestamp_ticks), device.clock_hz);
    let critical_max_gap_s = critical_gap_s.unwrap_or(0.0);
    let fit = fit_error::fitted_error(samples);
    let voltage_limit = current_authority::voltage_limit_with_fallback(&details, samples);
    let saturation = current_authority::command_saturation(samples, &details);
    let accel = feedforward::accel_summary(samples);
    let outcome = phase::phase_reports(
        SegmentSamples {
            segment: samples,
            observations: &all_samples,
        },
        boot,
        fit_error::fit_segment(samples).as_ref(),
        &PhaseContext {
            clock_hz: device.clock_hz,
            voltage_limit,
            next_segment_start_tick: group.next_start_tick,
            velocity_tracking_available: velocity_tracking_available(samples, &details),
        },
    );
    let segment_range =
        |value: fn(&CriticalObs) -> i64| range_of(samples, value).expect("segment has samples");
    SegmentReport {
        critical_max_gap_s,
        control_detail_max_gap_s,
        current_path_max_gap_s,
        trace_gap_suspect: gaps::is_trace_gap_suspect(
            critical_max_gap_s,
            control_detail_max_gap_s,
            current_path_max_gap_s,
        ),
        fitted_error_rms_steps: fit.rms,
        fitted_error_peak_steps: fit.peak,
        actual_torque_range: segment_range(|s| i64::from(s.actual_torque)),
        torque_target_range: segment_range(|s| i64::from(s.torque_target)),
        uq_limited_range: segment_range(|s| i64::from(s.uq_limited)),
        voltage_rail_samples: current_authority::voltage_rail_samples(samples, voltage_limit),
        torque_command_range: saturation.command_range,
        torque_command_saturated_samples: saturation.saturated_samples,
        actual_to_command_abs_median: saturation.actual_to_command_abs_median,
        foc_iq_range: range_of(&paths, |p| p.foc_iq),
        foc_id_range: range_of(&paths, |p| p.foc_id),
        foc_iux_range: range_of(&paths, |p| p.foc_iux),
        foc_iwy_range: range_of(&paths, |p| p.foc_iwy),
        adc_i0_raw_range: range_of(&paths, |p| p.adc_i0_raw),
        adc_i1_raw_range: range_of(&paths, |p| p.adc_i1_raw),
        current_authority: current_authority::report(samples, &details, &paths, device.clock_hz),
        accel_feedforward_offset_range: accel.offset_range,
        accel_feedforward_gain_range: accel.gain_range,
        accel_feedforward_flags: accel.flags,
        phase_reports: outcome.reports,
        boundary_decision: outcome.boundary_decision,
        ..base
    }
}

/// The complete segment reports of `device`, indexed across all boots.
pub fn segment_reports(device: &DeviceTrace, config: &Config) -> Vec<SegmentReport> {
    let groups = device_motion_groups(device, config);
    groups
        .iter()
        .zip(device_segments(device, config))
        .map(|(group, base)| segment_metrics(device, group, base))
        .collect()
}
