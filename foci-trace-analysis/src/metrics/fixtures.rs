//! Observation builders for the metric unit tests.

use crate::ingest::traces::{CriticalObs, SourceKey};

const SOURCE: SourceKey = SourceKey { kind: 1, index: 0 };

/// A critical observation at `ticks` with every measurement zero.
pub fn critical_at(ticks: u64) -> CriticalObs {
    CriticalObs {
        timestamp_ticks: ticks,
        source_key: SOURCE,
        host_ns: 0,
        step_position: 0,
        tmc_position_actual: 0,
        torque_target: 0,
        actual_torque: 0,
        ud_requested: 0,
        uq_requested: 0,
        ud_limited: 0,
        uq_limited: 0,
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
