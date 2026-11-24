//! Phase reports of a motion segment.
//!
//! Ports `_motion_phase_reports`, `_select_phase_samples`, `_phase_iq_to_actual` and
//! `_build_phase_report`.

use std::collections::BTreeSet;

use crate::ingest::boot::BootTrace;
use crate::ingest::traces::{ControlDetailObs, CriticalObs, CurrentPathObs, SourceKey};
use crate::metrics::current_authority::{nearest_critical, voltage_rail_samples};
use crate::metrics::feedforward::{clamp_engaged, nonzero_count, sign_agreement};
use crate::metrics::fit_error::{residual_against, residual_stats};
use crate::phase::bounds::BoundaryDecision;
use crate::phase::split::{PhaseSplit, PhaseWindow, SegmentSamples, split_windows};
use crate::phase::{PHASE_POST_ACTIVE_UQ, PHASE_TARGET_MIN_ABS, PhaseName, PostDiscriminator};
use crate::report::PhaseReport;
use crate::stats::{FittedTransform, min_max, rms_peak, rounded_median};

/// Segment-level inputs the phase reports share.
#[derive(Debug, Clone, Copy)]
pub struct PhaseContext {
    /// Device tick frequency.
    pub clock_hz: u32,
    /// Voltage limit of the whole segment.
    pub voltage_limit: i32,
    /// Start tick of the next segment of the same source in the boot.
    pub next_segment_start_tick: Option<u64>,
    /// Whether the segment carries any velocity tracking data.
    pub velocity_tracking_available: bool,
}

/// Phase reports of one segment plus the marker decision that bounded them.
#[derive(Debug, Clone, PartialEq)]
pub struct PhaseOutcome {
    /// The marker decision; `None` when no phase split ran.
    pub boundary_decision: Option<BoundaryDecision>,
    /// Reports for every window that has samples.
    pub reports: Vec<PhaseReport>,
}

/// The samples and companion traces one window selects.
struct Selection<'a> {
    samples: Vec<&'a CriticalObs>,
    current_paths: Vec<&'a CurrentPathObs>,
    control_details: Vec<&'a ControlDetailObs>,
}

/// Whether the segment shows any velocity tracking.
pub fn velocity_tracking_available(
    samples: &[&CriticalObs],
    details: &[&ControlDetailObs],
) -> bool {
    samples
        .iter()
        .any(|s| s.velocity_actual != 0 || s.velocity_error != 0)
        || details
            .iter()
            .any(|d| d.velocity_pidin_target != 0 || d.velocity_pidout_target != 0)
}

fn select<'a>(window: &PhaseWindow<'a>, boot: &'a BootTrace) -> Option<Selection<'a>> {
    let (start, end) = (window.start, window.end);
    let inside =
        |ticks: u64| ticks >= start && (ticks < end || (window.include_end && ticks == end));
    let samples: Vec<&CriticalObs> = window
        .source_samples
        .iter()
        .copied()
        .filter(|s| inside(s.timestamp_ticks))
        .collect();
    let (first, last) = (samples.first()?, samples.last()?);
    let (sample_start, sample_end) = (first.timestamp_ticks, last.timestamp_ticks);
    let sources: BTreeSet<SourceKey> = samples.iter().map(|s| s.source_key).collect();
    let current_paths = boot
        .current_path
        .iter()
        .filter(|p| inside(p.timestamp_ticks) && sources.contains(&p.source_key))
        .collect();
    let control_details = boot
        .control_detail
        .iter()
        .filter(|d| {
            (sample_start..=sample_end).contains(&d.timestamp_ticks)
                && sources.contains(&d.source_key)
        })
        .collect();
    Some(Selection {
        samples,
        current_paths,
        control_details,
    })
}

/// Ratios `|iq| / |actual torque|`: from the critical frames, else from the nearest critical
/// sample of each current-path frame.
fn iq_to_actual(selection: &Selection) -> Vec<f64> {
    let direct: Vec<f64> = selection
        .samples
        .iter()
        .filter_map(|s| {
            let iq = s.foc_iq?;
            (s.actual_torque != 0).then(|| f64::from(iq).abs() / f64::from(s.actual_torque).abs())
        })
        .collect();
    if !direct.is_empty() {
        return direct;
    }
    selection
        .current_paths
        .iter()
        .filter_map(|path| {
            let same_source: Vec<&CriticalObs> = selection
                .samples
                .iter()
                .copied()
                .filter(|s| s.source_key == path.source_key)
                .collect();
            if same_source.is_empty() {
                return None;
            }
            let critical = nearest_critical(&same_source, path.timestamp_ticks);
            (critical.actual_torque != 0)
                .then(|| f64::from(path.foc_iq).abs() / f64::from(critical.actual_torque).abs())
        })
        .collect()
}

fn post_discriminator(samples: &[&CriticalObs]) -> PostDiscriminator {
    let active = samples.iter().any(|s| {
        i64::from(s.actual_torque).abs() >= PHASE_TARGET_MIN_ABS
            || i64::from(s.uq_limited).abs() >= PHASE_POST_ACTIVE_UQ
    });
    if active {
        PostDiscriminator::LoopActive
    } else {
        PostDiscriminator::SettlingPossible
    }
}

fn range_i64(values: impl Iterator<Item = i64>) -> Option<(i64, i64)> {
    min_max(&values.collect::<Vec<_>>())
}

fn build(
    window: &PhaseWindow,
    selection: &Selection,
    transform: &FittedTransform,
    context: &PhaseContext,
) -> PhaseReport {
    let samples = &selection.samples;
    let tracked = context.velocity_tracking_available;
    let range_of = |value: fn(&CriticalObs) -> i64| {
        range_i64(samples.iter().map(|s| value(s))).expect("window has samples")
    };
    let residuals: Vec<f64> = samples
        .iter()
        .map(|s| {
            let command = window.command_position.unwrap_or(s.step_position);
            residual_against(command, s, transform)
        })
        .collect();
    let fit = residual_stats(&residuals);
    let actual_to_target: Vec<f64> = samples
        .iter()
        .filter(|s| i64::from(s.torque_target).abs() >= PHASE_TARGET_MIN_ABS)
        .map(|s| f64::from(s.actual_torque).abs() / f64::from(s.torque_target).abs())
        .collect();
    let uq_to_limit: Vec<f64> = if context.voltage_limit > 0 {
        samples
            .iter()
            .map(|s| f64::from(s.uq_limited).abs() / f64::from(context.voltage_limit))
            .collect()
    } else {
        Vec::new()
    };
    let accel_signs = sign_agreement(samples.iter().map(|s| {
        (
            i64::from(s.accel_feedforward_offset),
            i64::from(s.torque_target),
        )
    }));
    let velocity_signs = sign_agreement(samples.iter().map(|s| {
        (
            i64::from(s.cached_velocity_offset),
            i64::from(s.target_velocity),
        )
    }));
    let velocity_errors: Vec<f64> = samples
        .iter()
        .map(|s| f64::from(s.velocity_error))
        .collect();
    let (velocity_error_rms, velocity_error_peak) = if tracked {
        let (rms, peak) = rms_peak(&velocity_errors);
        (Some(rms), Some(peak))
    } else {
        (None, None)
    };
    let actual_to_effective: Vec<f64> = if tracked {
        samples
            .iter()
            .filter(|s| s.velocity_effective_target != 0)
            .map(|s| {
                f64::from(s.velocity_actual).abs() / (s.velocity_effective_target as f64).abs()
            })
            .collect()
    } else {
        Vec::new()
    };
    let when_tracked = |range: Option<(i64, i64)>| if tracked { range } else { None };
    let detail_range = |value: fn(&ControlDetailObs) -> i32| {
        when_tracked(range_i64(
            selection
                .control_details
                .iter()
                .map(|d| i64::from(value(d))),
        ))
    };
    PhaseReport {
        name: window.name,
        critical_samples: samples.len(),
        fitted_error_rms_steps: fit.rms,
        fitted_error_peak_steps: fit.peak,
        fitted_error_median_steps: fit.median,
        fitted_error_final_steps: fit.final_residual,
        actual_torque_range: range_of(|s| i64::from(s.actual_torque)),
        torque_target_range: range_of(|s| i64::from(s.torque_target)),
        actual_to_target_abs_median: rounded_median(&actual_to_target),
        uq_to_limit_abs_median: rounded_median(&uq_to_limit),
        uq_to_limit_abs_peak: uq_to_limit.iter().copied().reduce(f64::max),
        voltage_rail_samples: voltage_rail_samples(samples, context.voltage_limit),
        accel_feedforward_offset_range: range_of(|s| i64::from(s.accel_feedforward_offset)),
        accel_feedforward_nonzero_samples: nonzero_count(
            samples
                .iter()
                .map(|s| i64::from(s.accel_feedforward_offset)),
        ),
        accel_feedforward_sign_agreement_samples: accel_signs.0,
        accel_feedforward_sign_comparable_samples: accel_signs.1,
        velocity_feedforward_offset_range: range_of(|s| i64::from(s.cached_velocity_offset)),
        velocity_feedforward_nonzero_samples: nonzero_count(
            samples.iter().map(|s| i64::from(s.cached_velocity_offset)),
        ),
        velocity_feedforward_sign_agreement_samples: velocity_signs.0,
        velocity_feedforward_sign_comparable_samples: velocity_signs.1,
        velocity_ff_clamp_engaged_samples: clamp_engaged(samples),
        target_velocity_range: range_of(|s| i64::from(s.target_velocity)),
        velocity_actual_range: when_tracked(Some(range_of(|s| i64::from(s.velocity_actual)))),
        velocity_effective_target_range: when_tracked(Some(range_of(|s| {
            s.velocity_effective_target
        }))),
        velocity_error_rms,
        velocity_error_peak,
        velocity_actual_to_effective_target_abs_median: rounded_median(&actual_to_effective),
        velocity_pidin_target_range: detail_range(|d| d.velocity_pidin_target),
        velocity_pidout_target_range: detail_range(|d| d.velocity_pidout_target),
        iq_to_actual_abs_median: rounded_median(&iq_to_actual(selection)),
        uq_limited_range: range_of(|s| i64::from(s.uq_limited)),
        post_discriminator: (window.name == PhaseName::Post).then(|| post_discriminator(samples)),
        kinematic_fallback: window.kinematic_fallback,
        phase_boundary_source: window.boundary_source,
    }
}

/// Phase reports of one segment.
///
/// Empty (and no boundary decision) without a fit or a positive clock; windows that end before
/// they start or select no samples are skipped.
pub fn phase_reports(
    samples: SegmentSamples,
    boot: &BootTrace,
    transform: Option<&FittedTransform>,
    context: &PhaseContext,
) -> PhaseOutcome {
    let Some(transform) = transform.filter(|_| context.clock_hz > 0) else {
        return PhaseOutcome {
            boundary_decision: None,
            reports: Vec::new(),
        };
    };
    let PhaseSplit { decision, windows } = split_windows(
        samples,
        boot,
        context.clock_hz,
        context.next_segment_start_tick,
    );
    let reports = windows
        .iter()
        .filter(|window| window.end >= window.start)
        .filter_map(|window| {
            select(window, boot).map(|selection| build(window, &selection, transform, context))
        })
        .collect();
    PhaseOutcome {
        boundary_decision: Some(decision),
        reports,
    }
}
