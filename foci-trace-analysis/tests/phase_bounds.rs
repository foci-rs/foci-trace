//! Phase bounds: marker acceptance and rejection, and the kinematic fallback.

use foci_trace_analysis::ingest::traces::{CriticalObs, PhaseBoundaryObs, SourceKey, StatusObs};
use foci_trace_analysis::phase::bounds::BoundaryDecision::{Accepted, NoMarkers, Rejected};
use foci_trace_analysis::phase::bounds::{
    BoundaryDecision, RejectionReason, kinematic_bounds, marker_bounds,
};

const BOARD: u8 = 0;
const FOCI: u8 = 1;

fn marker(tick: u64, old: i32, new: i32) -> PhaseBoundaryObs {
    PhaseBoundaryObs {
        timestamp_ticks: tick,
        channel: 0,
        old_class: old,
        new_class: new,
    }
}

fn status(tick: u64, kind: u8, dropped: u32) -> StatusObs {
    StatusObs {
        timestamp_ticks: tick,
        source_key: SourceKey { kind, index: 0 },
        dropped_event_log_count: dropped,
        trace_deadline_pressure_count: None,
        max_spi_sample_cycles: None,
    }
}

fn sample(tick: u64, position: i32) -> CriticalObs {
    CriticalObs {
        timestamp_ticks: tick,
        source_key: SourceKey {
            kind: FOCI,
            index: 0,
        },
        host_ns: 0,
        step_position: position,
        tmc_position_actual: 0,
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

fn good_statuses() -> Vec<StatusObs> {
    vec![status(50, BOARD, 4), status(500, BOARD, 4)]
}

fn decide(markers: &[PhaseBoundaryObs], statuses: &[StatusObs], drops: &[u64]) -> BoundaryDecision {
    marker_bounds(markers, statuses, drops, 0, 100, 400)
}

fn accel_cruise_decel() -> Vec<PhaseBoundaryObs> {
    vec![marker(150, 0, 1), marker(300, 1, 2)]
}

#[test]
fn accepts_valid_marker_window() {
    assert_eq!(
        decide(&accel_cruise_decel(), &good_statuses(), &[]),
        Accepted((150, 300))
    );
}

#[test]
fn window_starting_in_cruise_uses_segment_start() {
    assert_eq!(
        decide(&[marker(300, 1, 2)], &good_statuses(), &[]),
        Accepted((100, 300))
    );
}

#[test]
fn window_without_decel_ends_at_segment_end() {
    assert_eq!(
        decide(&[marker(150, 0, 1)], &good_statuses(), &[]),
        Accepted((150, 400))
    );
}

#[test]
fn no_markers_in_window_is_its_own_outcome() {
    let outside = [marker(50, 0, 1), marker(450, 1, 2)];
    assert_eq!(decide(&outside, &good_statuses(), &[]), NoMarkers);
}

#[test]
fn rejects_invalid_class() {
    assert_eq!(
        decide(&[marker(150, 0, 7)], &good_statuses(), &[]),
        Rejected(RejectionReason::InvalidClass)
    );
}

#[test]
fn rejects_same_class_transition() {
    assert_eq!(
        decide(&[marker(150, 1, 1)], &good_statuses(), &[]),
        Rejected(RejectionReason::SameClass)
    );
}

#[test]
fn rejects_gap_in_transition_chain() {
    let gap = [marker(150, 0, 1), marker(300, 0, 2)];
    assert_eq!(
        decide(&gap, &good_statuses(), &[]),
        Rejected(RejectionReason::ChainGap)
    );
}

#[test]
fn rejects_class_regression() {
    let regress = [marker(150, 1, 2), marker(300, 2, 0)];
    assert_eq!(
        decide(&regress, &good_statuses(), &[]),
        Rejected(RejectionReason::ClassRegression)
    );
}

#[test]
fn rejects_drop_flag_from_an_event_frame_in_window() {
    assert_eq!(
        decide(&accel_cruise_decel(), &good_statuses(), &[200]),
        Rejected(RejectionReason::DropFlag)
    );
}

#[test]
fn drop_flag_on_a_non_event_frame_does_not_reject_markers() {
    // Only event frames contribute drop ticks, so a flagged critical frame leaves the list empty.
    assert_eq!(
        decide(&accel_cruise_decel(), &good_statuses(), &[]),
        Accepted((150, 300))
    );
    assert_eq!(
        decide(&accel_cruise_decel(), &good_statuses(), &[99, 401]),
        Accepted((150, 300))
    );
}

#[test]
fn rejects_when_no_status_before_window() {
    assert_eq!(
        decide(&accel_cruise_decel(), &[status(500, BOARD, 4)], &[]),
        Rejected(RejectionReason::NoStatusBefore)
    );
}

#[test]
fn rejects_when_no_status_after_window() {
    assert_eq!(
        decide(&accel_cruise_decel(), &[status(50, BOARD, 4)], &[]),
        Rejected(RejectionReason::NoStatusAfter)
    );
}

#[test]
fn rejects_when_dropped_count_changed() {
    let changed = [status(50, BOARD, 4), status(500, BOARD, 5)];
    assert_eq!(
        decide(&accel_cruise_decel(), &changed, &[]),
        Rejected(RejectionReason::DroppedCountChanged)
    );
}

#[test]
fn status_from_a_foci_source_is_not_authoritative() {
    let foci_only = [status(50, FOCI, 4), status(500, FOCI, 4)];
    assert_eq!(
        decide(&accel_cruise_decel(), &foci_only, &[]),
        Rejected(RejectionReason::NoStatusBefore)
    );
}

#[test]
fn status_at_window_start_is_the_baseline() {
    let at_start = [status(100, BOARD, 4), status(401, BOARD, 4)];
    assert_eq!(
        decide(&accel_cruise_decel(), &at_start, &[]),
        Accepted((150, 300))
    );
}

#[test]
fn checks_run_in_python_order() {
    // Invalid class beats a drop flag and a missing status.
    assert_eq!(
        decide(&[marker(150, 0, 7)], &[], &[200]),
        Rejected(RejectionReason::InvalidClass)
    );
    // A drop flag beats a chain gap, and a chain gap beats a missing status.
    let gap = [marker(150, 0, 1), marker(300, 0, 2)];
    assert_eq!(
        decide(&gap, &[], &[200]),
        Rejected(RejectionReason::DropFlag)
    );
    assert_eq!(decide(&gap, &[], &[]), Rejected(RejectionReason::ChainGap));
    // A missing status beats a class regression.
    let regress = [marker(150, 1, 2), marker(300, 2, 0)];
    assert_eq!(
        decide(&regress, &[], &[]),
        Rejected(RejectionReason::NoStatusBefore)
    );
}

fn profile(positions: &[i32]) -> Vec<CriticalObs> {
    positions
        .iter()
        .enumerate()
        .map(|(i, p)| sample(i as u64 * 10, *p))
        .collect()
}

fn kinematic(positions: &[i32]) -> (u64, u64, bool) {
    let samples = profile(positions);
    let refs: Vec<&CriticalObs> = samples.iter().collect();
    kinematic_bounds(&refs, 0, (positions.len() as u64 - 1) * 10)
}

#[test]
fn kinematic_plateau_found_at_90_percent_of_peak() {
    // Interval speeds (per 10 ticks) 1, 1, 5, 10, 10, 9.5, 9.0, 5, 1, 1: the plateau is the
    // intervals from 9.0 up to the peak; 9.0 sits exactly on the threshold and is included.
    let positions = [0, 10, 20, 70, 170, 270, 365, 455, 505, 515, 525];
    assert_eq!(kinematic(&positions), (30, 70, false));
}

#[test]
fn kinematic_degraded_when_fewer_than_three_edge_samples() {
    let positions = [0, 10, 110, 210, 310, 410, 420, 430];
    assert_eq!(kinematic(&positions), (10, 50, true));
}

#[test]
fn zero_peak_speed_is_degraded() {
    assert_eq!(kinematic(&[5, 5, 5, 5]), (0, 30, true));
}

#[test]
fn boundary_decision_has_uniform_json_and_plain_text_forms() {
    let accepted = Accepted((10, 20));
    let rejected = Rejected(RejectionReason::ChainGap);

    assert_eq!(
        serde_json::to_value(accepted).unwrap(),
        serde_json::json!({"outcome": "accepted", "reason": null, "bounds": [10, 20]})
    );
    assert_eq!(
        serde_json::to_value(rejected).unwrap(),
        serde_json::json!({"outcome": "rejected", "reason": "chain_gap", "bounds": null})
    );
    assert_eq!(
        serde_json::to_value(NoMarkers).unwrap(),
        serde_json::json!({"outcome": "no_markers", "reason": null, "bounds": null})
    );
    assert_eq!(
        [
            accepted.to_string(),
            rejected.to_string(),
            NoMarkers.to_string()
        ],
        ["accepted", "rejected(chain_gap)", "no_markers"]
    );
}
