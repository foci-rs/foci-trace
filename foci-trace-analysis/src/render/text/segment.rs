//! Motion segment lines: summary, trace gaps, current authority and phases.

use super::{
    optional_milliseconds_text, optional_range_text, optional_ratio_text, phase, range_text,
};
use crate::SegmentReport;

/// Append the lines of one motion segment.
pub fn render(segment: &SegmentReport, multiple_sources: bool, lines: &mut Vec<String>) {
    let source = if multiple_sources {
        format!(" source={}:{}", segment.source_key.0, segment.source_key.1)
    } else {
        String::new()
    };
    lines.push(format!(
        "  motion{}{source} start={:.3}s delta={} duration={:.3}s critical={} control_detail={} \
         fit_rms={:.1} fit_peak={:.1} torque={} torque_target={} uq_limited={} uq_rail={}/{} \
         detail_torque_cmd={} saturated={}/{} actual_cmd_median={} iq={} id={} iux={} iwy={} \
         adc0_raw={} adc1_raw={} accel_ff={} gain={} flags=0x{:02x}",
        segment.segment_index,
        segment.start_s,
        segment.step_delta,
        segment.duration_s,
        segment.critical_samples,
        segment.control_detail_samples,
        segment.fitted_error_rms_steps,
        segment.fitted_error_peak_steps,
        range_text(segment.actual_torque_range),
        range_text(segment.torque_target_range),
        range_text(segment.uq_limited_range),
        segment.voltage_rail_samples,
        segment.critical_samples,
        optional_range_text(segment.torque_command_range),
        segment.torque_command_saturated_samples,
        segment.control_detail_samples,
        optional_ratio_text(segment.actual_to_command_abs_median),
        optional_range_text(segment.foc_iq_range),
        optional_range_text(segment.foc_id_range),
        optional_range_text(segment.foc_iux_range),
        optional_range_text(segment.foc_iwy_range),
        optional_range_text(segment.adc_i0_raw_range),
        optional_range_text(segment.adc_i1_raw_range),
        range_text(segment.accel_feedforward_offset_range),
        range_text(segment.accel_feedforward_gain_range),
        segment.accel_feedforward_flags,
    ));
    if segment.trace_gap_suspect {
        lines.push(format!(
            "    trace_gap critical={} detail={} current={}",
            optional_milliseconds_text(Some(segment.critical_max_gap_s)),
            optional_milliseconds_text(segment.control_detail_max_gap_s),
            optional_milliseconds_text(segment.current_path_max_gap_s),
        ));
    }
    if let Some(authority) = &segment.current_authority {
        lines.push(format!(
            "    authority near_limit={} sign={}/{} coverage={:.1}% longest={} \
             actual/command={} target/command={} actual/target={} uq_lim={} uq_delta={} \
             uq/limit={} rail={}/{} iq/actual={} adc0_delta={} adc1_delta={}",
            authority.near_limit_samples,
            authority.sign_agreement_samples,
            authority.near_limit_samples,
            authority.near_limit_sample_coverage * 100.0,
            optional_milliseconds_text(Some(authority.near_limit_longest_run_s)),
            optional_ratio_text(authority.actual_to_command_abs_median),
            optional_ratio_text(authority.target_to_command_abs_median),
            optional_ratio_text(authority.actual_to_target_abs_median),
            range_text(authority.uq_limited_range),
            range_text(authority.uq_delta_range),
            optional_ratio_text(authority.uq_to_limit_abs_median),
            authority.voltage_rail_samples,
            authority.near_limit_samples,
            optional_ratio_text(authority.iq_to_actual_abs_median),
            optional_range_text(authority.adc_i0_delta_range),
            optional_range_text(authority.adc_i1_delta_range),
        ));
    }
    if let Some(decision) = &segment.boundary_decision {
        lines.push(format!("    boundary_decision {decision:?}"));
    }
    for report in &segment.phase_reports {
        phase::render(report, lines);
    }
}
