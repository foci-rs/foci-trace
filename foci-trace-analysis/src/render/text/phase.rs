//! Phase report lines, including the feedforward audit.

use super::{optional_float_text, optional_range_text, optional_ratio_text, range_text};
use crate::PhaseReport;

/// Append the lines of one phase report.
pub fn render(phase: &PhaseReport, lines: &mut Vec<String>) {
    let samples = phase.critical_samples;
    lines.push(format!(
        "    phase {} samples={samples} source={}{} fit_rms={:.1} fit_peak={:.1} \
         residual_med={:.1} residual_final={:.1} torque={} torque_target={} actual/target={} \
         velocity_actual={} velocity_effective_target={} velocity_error_rms={} \
         velocity_error_peak={} velocity_actual/effective_target={} velocity_pidin={} \
         velocity_pidout={} uq/limit={}..{} rail={}/{samples}",
        phase.name.as_str(),
        phase.phase_boundary_source.as_str(),
        if phase.kinematic_fallback {
            " kinematic_fallback"
        } else {
            ""
        },
        phase.fitted_error_rms_steps,
        phase.fitted_error_peak_steps,
        phase.fitted_error_median_steps,
        phase.fitted_error_final_steps,
        range_text(phase.actual_torque_range),
        range_text(phase.torque_target_range),
        optional_ratio_text(phase.actual_to_target_abs_median),
        optional_range_text(phase.velocity_actual_range),
        optional_range_text(phase.velocity_effective_target_range),
        optional_float_text(phase.velocity_error_rms),
        optional_float_text(phase.velocity_error_peak),
        optional_ratio_text(phase.velocity_actual_to_effective_target_abs_median),
        optional_range_text(phase.velocity_pidin_target_range),
        optional_range_text(phase.velocity_pidout_target_range),
        optional_ratio_text(phase.uq_to_limit_abs_median),
        optional_ratio_text(phase.uq_to_limit_abs_peak),
        phase.voltage_rail_samples,
    ));
    lines.push(format!(
        "      ff_audit accel_ff={} nonzero={}/{samples} accel_sign={}/{} velocity_ff={} \
         velocity_nonzero={}/{samples} velocity_sign={}/{} clamp_engaged={}/{samples} \
         iq/torque={} uq_limited={} post_discriminator={}",
        range_text(phase.accel_feedforward_offset_range),
        phase.accel_feedforward_nonzero_samples,
        phase.accel_feedforward_sign_agreement_samples,
        phase.accel_feedforward_sign_comparable_samples,
        range_text(phase.velocity_feedforward_offset_range),
        phase.velocity_feedforward_nonzero_samples,
        phase.velocity_feedforward_sign_agreement_samples,
        phase.velocity_feedforward_sign_comparable_samples,
        phase.velocity_ff_clamp_engaged_samples,
        optional_ratio_text(phase.iq_to_actual_abs_median),
        range_text(phase.uq_limited_range),
        phase
            .post_discriminator
            .map_or("n/a", |value| value.as_str()),
    ));
}
