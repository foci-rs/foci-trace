//! Observation builders for the metric unit tests.

use crate::ingest::traces::{ControlDetailObs, CriticalObs, CurrentPathObs, SourceKey};

const SOURCE: SourceKey = SourceKey { kind: 1, index: 0 };

/// A critical observation at `ticks` with every measurement zero.
pub fn critical_at(ticks: u64) -> CriticalObs {
    CriticalObs {
        timestamp_ticks: ticks,
        source_key: SOURCE,
        host_ns: 0,
        step_position: 0,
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

/// A control detail at `ticks` with the given command and limits.
pub fn detail_at(
    ticks: u64,
    torque_command: i32,
    voltage_limit: i32,
    torque_limit: i32,
) -> ControlDetailObs {
    ControlDetailObs {
        timestamp_ticks: ticks,
        source_key: SOURCE,
        torque_command,
        velocity_pidin_target: 0,
        velocity_pidout_target: 0,
        voltage_limit,
        torque_limit,
    }
}

/// A current-path observation at `ticks` with the given q current and raw channel-0 ADC.
pub fn path_at(ticks: u64, foc_iq: i16, adc_i0_raw: u16) -> CurrentPathObs {
    CurrentPathObs {
        timestamp_ticks: ticks,
        source_key: SOURCE,
        foc_iq,
        foc_id: 0,
        foc_iux: 0,
        foc_iwy: 0,
        adc_i0_raw,
        adc_i1_raw: 0,
    }
}
