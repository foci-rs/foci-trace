//! Phase windows and phase reports of one motion segment.

use foci_trace_analysis::PhaseReport;
use foci_trace_analysis::ingest::boot::BootTrace;
use foci_trace_analysis::ingest::traces::{
    CriticalObs, CurrentPathObs, PhaseBoundaryObs, SourceKey, StatusObs,
};
use foci_trace_analysis::phase::{
    BoundarySource, PhaseContext, PhaseName, PostDiscriminator, SegmentSamples, phase_reports,
};
use foci_trace_analysis::stats::FittedTransform;

const SOURCE: SourceKey = SourceKey { kind: 1, index: 0 };
const CLOCK_HZ: u32 = 1000;
/// Position-to-actual fit used by every test: `actual = 2 * step`.
const FIT: FittedTransform = FittedTransform {
    slope: 2.0,
    intercept: 0.0,
};

fn sample(tick: u64, step: i32, actual: i32) -> CriticalObs {
    CriticalObs {
        timestamp_ticks: tick,
        source_key: SOURCE,
        host_ns: 0,
        step_position: step,
        tmc_position_actual: actual,
        position_error: 0,
        sample_flags: 0,
        torque_target: 0,
        actual_torque: 0,
        ud_requested: 0,
        uq_requested: 0,
        ud_limited: 0,
        uq_limited: 0,
        foc_iq: None,
        accel_feedforward_offset: 0,
        accel_feedforward_gain: 0,
        accel_feedforward_flags: 0,
        target_velocity: 0,
        velocity_actual: 0,
        velocity_effective_target: 0,
        velocity_error: 0,
        cached_velocity_offset: 0,
        cached_velocity_clamped: false,
    }
}

/// A segment on the fit line, the samples of its source around it, and the boot's markers.
struct Capture {
    segment: Vec<CriticalObs>,
    observations: Vec<CriticalObs>,
    boot: BootTrace,
}

fn capture(segment_end: u64, last_observation: u64) -> Capture {
    let on_fit = |tick: u64| sample(tick, tick as i32, 2 * tick as i32);
    let segment: Vec<CriticalObs> = (0..=segment_end).step_by(10).map(on_fit).collect();
    let end_step = segment_end as i32;
    // Stopped samples: the step position moves on but the actual position stays 3 counts high.
    let stopped = |tick: u64| sample(tick, end_step + 50, 2 * end_step + 6);
    let mut observations = segment.clone();
    observations.extend(
        ((segment_end + 10)..=last_observation)
            .step_by(10)
            .map(stopped),
    );
    Capture {
        segment,
        observations,
        boot: BootTrace::new(1),
    }
}

fn with_markers(mut capture: Capture, markers: &[(u64, i32, i32)], end: u64) -> Capture {
    capture.boot.phase_boundary_events = markers
        .iter()
        .map(|&(tick, old_class, new_class)| PhaseBoundaryObs {
            timestamp_ticks: tick,
            channel: 0,
            old_class,
            new_class,
        })
        .collect();
    capture.boot.status = [0, end + 500]
        .map(|tick| StatusObs {
            timestamp_ticks: tick,
            source_key: SourceKey { kind: 0, index: 0 },
            dropped_event_log_count: 0,
            trace_deadline_pressure_count: None,
            max_spi_sample_cycles: None,
        })
        .to_vec();
    capture
}

fn context(next_segment_start_tick: Option<u64>) -> PhaseContext {
    PhaseContext {
        clock_hz: CLOCK_HZ,
        voltage_limit: 0,
        next_segment_start_tick,
        velocity_tracking_available: false,
    }
}

fn run(
    capture: &Capture,
    transform: Option<&FittedTransform>,
    context: &PhaseContext,
) -> Vec<PhaseReport> {
    let observations: Vec<&CriticalObs> = capture.observations.iter().collect();
    let segment: Vec<&CriticalObs> = capture.segment.iter().collect();
    phase_reports(
        SegmentSamples {
            segment: &segment,
            observations: &observations,
        },
        &capture.boot,
        transform,
        context,
    )
    .reports
}

fn named(reports: &[PhaseReport], name: PhaseName) -> &PhaseReport {
    reports
        .iter()
        .find(|report| report.name == name)
        .unwrap_or_else(|| panic!("no {} report", name.as_str()))
}

fn marked_capture(last_observation: u64) -> Capture {
    with_markers(
        capture(100, last_observation),
        &[(30, 0, 1), (70, 1, 2)],
        100,
    )
}

#[test]
fn phase_windows_partition_the_segment() {
    let reports = run(&marked_capture(100), Some(&FIT), &context(None));

    let counts: Vec<(PhaseName, usize)> = reports
        .iter()
        .map(|report| (report.name, report.critical_samples))
        .collect();
    assert_eq!(
        counts,
        [
            (PhaseName::Accel, 3),
            (PhaseName::Cruise, 4),
            (PhaseName::Decel, 4)
        ]
    );
    assert!(reports.iter().all(|report| !report.kinematic_fallback));
    assert!(
        reports
            .iter()
            .all(|report| report.phase_boundary_source == BoundarySource::FirmwareMarker)
    );
}

#[test]
fn degraded_fallback_uses_fixed_edge_windows() {
    let mut flat = capture(200, 200);
    flat.segment.iter_mut().for_each(|s| s.step_position = 0);
    flat.observations = flat.segment.clone();

    let reports = run(&flat, Some(&FIT), &context(None));

    let counts: Vec<usize> = reports.iter().map(|r| r.critical_samples).collect();
    assert_eq!(counts, [5, 10, 6]);
    assert!(reports.iter().all(|report| report.kinematic_fallback));
    assert!(
        reports
            .iter()
            .all(|report| report.phase_boundary_source == BoundarySource::Kinematic)
    );
}

#[test]
fn post_window_is_clipped_at_next_segment() {
    let capture = marked_capture(800);

    let unclipped = run(&capture, Some(&FIT), &context(None));
    let clipped = run(&capture, Some(&FIT), &context(Some(300)));

    assert_eq!(named(&unclipped, PhaseName::Post).critical_samples, 50);
    assert_eq!(named(&clipped, PhaseName::Post).critical_samples, 19);
}

#[test]
fn post_residuals_use_final_step_position_as_command() {
    let reports = run(&marked_capture(200), Some(&FIT), &context(None));

    let post = named(&reports, PhaseName::Post);

    // Command 100 against actual 206 on a slope-2 fit: 100 - 103.
    assert_eq!(post.fitted_error_final_steps, -3.0);
    assert_eq!(post.fitted_error_median_steps, -3.0);
    assert_eq!(post.fitted_error_peak_steps, 3.0);
    assert_eq!(post.phase_boundary_source, BoundarySource::Kinematic);
    assert!(!post.kinematic_fallback);
}

#[test]
fn velocity_tracking_absent_yields_none_fields() {
    let mut tracked = marked_capture(100);
    tracked.segment[2].velocity_actual = 40;
    tracked.segment[2].velocity_error = 4;
    tracked.segment[2].velocity_effective_target = 44;
    tracked.observations[2] = tracked.segment[2].clone();

    let absent = run(&tracked, Some(&FIT), &context(None));
    let present = run(
        &tracked,
        Some(&FIT),
        &PhaseContext {
            velocity_tracking_available: true,
            ..context(None)
        },
    );

    let accel = named(&absent, PhaseName::Accel);
    assert_eq!(accel.velocity_actual_range, None);
    assert_eq!(accel.velocity_effective_target_range, None);
    assert_eq!(accel.velocity_error_rms, None);
    assert_eq!(accel.velocity_error_peak, None);
    assert_eq!(accel.velocity_actual_to_effective_target_abs_median, None);
    let accel = named(&present, PhaseName::Accel);
    assert_eq!(accel.velocity_actual_range, Some((0, 40)));
    assert_eq!(accel.velocity_error_peak, Some(4.0));
    assert_eq!(accel.velocity_effective_target_range, Some((0, 44)));
}

#[test]
fn iq_to_actual_falls_back_to_nearest_current_path() {
    let mut capture = marked_capture(100);
    for obs in capture.observations.iter_mut().chain(&mut capture.segment) {
        obs.actual_torque = 10;
    }
    capture.boot.current_path = [5, 15]
        .map(|tick| CurrentPathObs {
            timestamp_ticks: tick,
            source_key: SOURCE,
            foc_iq: if tick == 5 { 5 } else { -20 },
            foc_id: 0,
            foc_iux: 0,
            foc_iwy: 0,
            adc_i0_raw: 0,
            adc_i1_raw: 0,
        })
        .to_vec();

    let reports = run(&capture, Some(&FIT), &context(None));

    // Ratios 0.5 and 2.0: the median of two is their mean.
    assert_eq!(
        named(&reports, PhaseName::Accel).iq_to_actual_abs_median,
        Some(1.25)
    );
    assert_eq!(
        named(&reports, PhaseName::Cruise).iq_to_actual_abs_median,
        None
    );
}

#[test]
fn post_discriminator_loop_active_when_torque_present() {
    let mut active = marked_capture(200);
    active.observations[12].actual_torque = -100;
    let quiet = marked_capture(200);

    let active_reports = run(&active, Some(&FIT), &context(None));
    let quiet_reports = run(&quiet, Some(&FIT), &context(None));

    assert_eq!(
        named(&active_reports, PhaseName::Post).post_discriminator,
        Some(PostDiscriminator::LoopActive)
    );
    assert_eq!(
        named(&quiet_reports, PhaseName::Post).post_discriminator,
        Some(PostDiscriminator::SettlingPossible)
    );
    assert_eq!(
        named(&quiet_reports, PhaseName::Accel).post_discriminator,
        None
    );
}

#[test]
fn segment_without_fit_has_no_phase_reports() {
    let capture = marked_capture(200);
    let observations: Vec<&CriticalObs> = capture.observations.iter().collect();
    let segment: Vec<&CriticalObs> = capture.segment.iter().collect();
    let samples = SegmentSamples {
        segment: &segment,
        observations: &observations,
    };

    let no_fit = phase_reports(samples, &capture.boot, None, &context(None));
    let no_clock = phase_reports(
        samples,
        &capture.boot,
        Some(&FIT),
        &PhaseContext {
            clock_hz: 0,
            ..context(None)
        },
    );

    assert!(no_fit.reports.is_empty() && no_fit.boundary_decision.is_none());
    assert!(no_clock.reports.is_empty() && no_clock.boundary_decision.is_none());
}

#[test]
fn inverted_window_is_skipped() {
    let capture = marked_capture(200);

    // The next segment starts right after this one, leaving the post window inverted.
    let reports = run(&capture, Some(&FIT), &context(Some(101)));

    let names: Vec<PhaseName> = reports.iter().map(|report| report.name).collect();
    assert_eq!(
        names,
        [PhaseName::Accel, PhaseName::Cruise, PhaseName::Decel]
    );
}

#[test]
fn empty_window_is_skipped() {
    let between_samples = with_markers(capture(100, 100), &[(31, 0, 1), (39, 1, 2)], 100);

    let reports = run(&between_samples, Some(&FIT), &context(None));

    // No sample lies in [31, 39), and nothing follows the segment for the post window.
    let names: Vec<PhaseName> = reports.iter().map(|report| report.name).collect();
    assert_eq!(names, [PhaseName::Accel, PhaseName::Decel]);
}
