//! Steady-state range tracking over the critical and current-path traces.

use std::collections::BTreeMap;

use foci_trace_proto::Critical;

use super::traces::{CriticalObs, CurrentPathObs};

/// Counters and value ranges over samples at or after the steady-state start.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SteadyStats {
    /// Critical samples counted.
    pub samples: u64,
    /// Critical samples whose requested and limited voltage registers differ.
    pub voltage_limited_samples: u64,
    /// Inclusive `(min, max)` per named quantity, keyed by the names the Python report used.
    pub ranges: BTreeMap<&'static str, (i64, i64)>,
}

impl SteadyStats {
    fn extend(&mut self, name: &'static str, value: i64) {
        self.ranges
            .entry(name)
            .and_modify(|(low, high)| {
                *low = (*low).min(value);
                *high = (*high).max(value);
            })
            .or_insert((value, value));
    }

    /// Count one steady critical sample and extend its ranges.
    pub fn observe_critical(&mut self, frame: &Critical, obs: &CriticalObs) {
        self.samples += 1;
        if frame.interim_foc_uq_ud != frame.interim_foc_uq_ud_limited {
            self.voltage_limited_samples += 1;
        }
        let ud = i64::from(obs.ud_requested);
        let uq = i64::from(obs.uq_requested);
        let ud_limited = i64::from(obs.ud_limited);
        let uq_limited = i64::from(obs.uq_limited);
        for (name, value) in [
            ("position_error", i64::from(frame.position_error)),
            ("velocity_error", i64::from(frame.velocity_error)),
            ("actual_torque", i64::from(obs.actual_torque)),
            ("torque_target", i64::from(obs.torque_target)),
            ("ud", ud),
            ("uq", uq),
            ("ud_limited", ud_limited),
            ("uq_limited", uq_limited),
            ("ud_delta", ud - ud_limited),
            ("uq_delta", uq - uq_limited),
            ("accel_ff_offset", i64::from(obs.accel_feedforward_offset)),
            ("accel_ff_gain", i64::from(obs.accel_feedforward_gain)),
            ("accel_ff_flags", i64::from(obs.accel_feedforward_flags)),
        ] {
            self.extend(name, value);
        }
    }

    /// Extend the current-path ranges with one steady current-path sample.
    pub fn observe_current_path(&mut self, obs: &CurrentPathObs) {
        for (name, value) in [
            ("foc_iq", i64::from(obs.foc_iq)),
            ("foc_id", i64::from(obs.foc_id)),
            ("foc_iux", i64::from(obs.foc_iux)),
            ("foc_iwy", i64::from(obs.foc_iwy)),
            ("adc_i0_raw", i64::from(obs.adc_i0_raw)),
            ("adc_i1_raw", i64::from(obs.adc_i1_raw)),
        ] {
            self.extend(name, value);
        }
    }
}
