//! Typed per-frame observations with the packed register pairs split at ingest.

use std::collections::BTreeMap;

use foci_trace_proto::vocabulary_generated::{
    EVENT_PHASE_BOUNDARY, SUBSYSTEM_COMMISSIONING, SUBSYSTEM_STEP_TIMER,
};
use foci_trace_proto::{ControlDetail, Critical, CurrentPath, Event, FrameHeader, Status};

/// Frame source: the kind and index fields of the frame header.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct SourceKey {
    /// Source kind (board, FOCI channel, USB, Klipper).
    pub kind: u8,
    /// Source index within the kind.
    pub index: u8,
}

impl SourceKey {
    /// Source named by `header`.
    pub fn of(header: &FrameHeader) -> Self {
        Self {
            kind: header.source_kind,
            index: header.source_index,
        }
    }
}

/// Low and high signed halves of a packed register: `(low, high)`.
fn i16_pair(value: u32) -> (i16, i16) {
    (value as u16 as i16, (value >> 16) as u16 as i16)
}

/// Low and high unsigned halves of a packed register: `(low, high)`.
fn u16_pair(value: u32) -> (u16, u16) {
    (value as u16, (value >> 16) as u16)
}

/// Absolute value of the larger-magnitude half of a packed signed limit register.
fn limit_magnitude(value: u32) -> i32 {
    let (low, high) = i16_pair(value);
    i32::from(low).abs().max(i32::from(high).abs())
}

/// One critical frame.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CriticalObs {
    /// Device tick of the frame.
    pub timestamp_ticks: u64,
    /// Frame source.
    pub source_key: SourceKey,
    /// Host receive time in nanoseconds.
    pub host_ns: u64,
    /// Stepper position in steps.
    pub step_position: i32,
    /// TMC4671 actual position.
    pub tmc_position_actual: i32,
    /// Chip position error in position units.
    pub position_error: i32,
    /// Sample flag bits; bit 0 marks a failed SPI read.
    pub sample_flags: u8,
    /// Torque target (high half of the interim torque register).
    pub torque_target: i16,
    /// Actual torque (low half of the interim torque register).
    pub actual_torque: i16,
    /// Requested d voltage.
    pub ud_requested: i16,
    /// Requested q voltage.
    pub uq_requested: i16,
    /// Limited d voltage.
    pub ud_limited: i16,
    /// Limited q voltage.
    pub uq_limited: i16,
    /// Q-axis current carried by the critical frame itself (protocol 4 only).
    pub foc_iq: Option<i16>,
    /// Cached acceleration feedforward torque offset.
    pub accel_feedforward_offset: i32,
    /// Acceleration feedforward gain in permille.
    pub accel_feedforward_gain: u16,
    /// Acceleration feedforward flag bits.
    pub accel_feedforward_flags: u8,
    /// Target velocity.
    pub target_velocity: i32,
    /// Actual PID velocity.
    pub velocity_actual: i32,
    /// Actual velocity plus velocity error.
    pub velocity_effective_target: i64,
    /// Velocity error.
    pub velocity_error: i32,
    /// Cached velocity feedforward offset.
    pub cached_velocity_offset: i32,
    /// Whether the cached velocity feedforward was clamped.
    pub cached_velocity_clamped: bool,
}

impl CriticalObs {
    /// Build the observation from a decoded critical frame.
    ///
    /// Protocols 20 and later carry the torque pair in `interim_pid_torque_target_actual`; the
    /// protocol 4 current-path fields are read only for `foc_iq`.
    pub fn new(header: &FrameHeader, host_ns: u64, critical: &Critical) -> Self {
        let (actual_torque, torque_target) =
            i16_pair(critical.interim_pid_torque_target_actual.unwrap_or(0));
        let (ud_requested, uq_requested) = i16_pair(critical.interim_foc_uq_ud);
        let (ud_limited, uq_limited) = i16_pair(critical.interim_foc_uq_ud_limited);
        Self {
            timestamp_ticks: header.timestamp_ticks,
            source_key: SourceKey::of(header),
            host_ns,
            step_position: critical.step_position,
            tmc_position_actual: critical.tmc_position_actual,
            position_error: critical.position_error,
            sample_flags: critical.sample_flags,
            torque_target,
            actual_torque,
            ud_requested,
            uq_requested,
            ud_limited,
            uq_limited,
            foc_iq: critical.interim_foc_iq_id.map(|packed| i16_pair(packed).1),
            accel_feedforward_offset: critical.cached_accel_torque_offset,
            accel_feedforward_gain: critical.accel_feedforward_gain_permille,
            accel_feedforward_flags: critical.accel_feedforward_flags,
            target_velocity: critical.target_velocity,
            velocity_actual: critical.pid_velocity_actual,
            velocity_effective_target: i64::from(critical.pid_velocity_actual)
                + i64::from(critical.velocity_error),
            velocity_error: critical.velocity_error,
            cached_velocity_offset: critical.cached_pid_velocity_offset,
            cached_velocity_clamped: critical.cached_velocity_clamped,
        }
    }
}

/// One current-path measurement, from a current-path frame.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CurrentPathObs {
    /// Device tick of the frame.
    pub timestamp_ticks: u64,
    /// Frame source.
    pub source_key: SourceKey,
    /// Q-axis current (high half of the iq/id register).
    pub foc_iq: i16,
    /// D-axis current (low half of the iq/id register).
    pub foc_id: i16,
    /// Phase U current (low half of the iwy/iux register).
    pub foc_iux: i16,
    /// Phase W current (high half of the iwy/iux register).
    pub foc_iwy: i16,
    /// Raw ADC channel 0 (low half of the adc register).
    pub adc_i0_raw: u16,
    /// Raw ADC channel 1 (high half of the adc register).
    pub adc_i1_raw: u16,
}

impl CurrentPathObs {
    /// Build the observation from a decoded current-path frame.
    pub fn new(header: &FrameHeader, frame: &CurrentPath) -> Self {
        let (foc_id, foc_iq) = i16_pair(frame.interim_foc_iq_id);
        let (foc_iux, foc_iwy) = i16_pair(frame.interim_foc_iwy_iux);
        let (adc_i0_raw, adc_i1_raw) = u16_pair(frame.interim_adc_i1_i0);
        Self {
            timestamp_ticks: header.timestamp_ticks,
            source_key: SourceKey::of(header),
            foc_iq,
            foc_id,
            foc_iux,
            foc_iwy,
            adc_i0_raw,
            adc_i1_raw,
        }
    }
}

/// One control-detail frame.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ControlDetailObs {
    /// Device tick of the frame.
    pub timestamp_ticks: u64,
    /// Frame source.
    pub source_key: SourceKey,
    /// Torque command, signed.
    pub torque_command: i32,
    /// Velocity PID input target.
    pub velocity_pidin_target: i32,
    /// Velocity PID output target.
    pub velocity_pidout_target: i32,
    /// Larger magnitude of the d and q voltage limits.
    pub voltage_limit: i32,
    /// Larger magnitude of the torque and flux limits.
    pub torque_limit: i32,
}

impl ControlDetailObs {
    /// Build the observation from a decoded control-detail frame.
    pub fn new(header: &FrameHeader, frame: &ControlDetail) -> Self {
        Self {
            timestamp_ticks: header.timestamp_ticks,
            source_key: SourceKey::of(header),
            torque_command: frame.interim_pidout_target_torque as i32,
            velocity_pidin_target: frame.interim_pidin_target_velocity,
            velocity_pidout_target: frame.interim_pidout_target_velocity,
            voltage_limit: limit_magnitude(frame.pidout_uq_ud_limits),
            torque_limit: limit_magnitude(frame.pid_torque_flux_limits),
        }
    }
}

/// A firmware phase-boundary event: the step timer moved a channel to a new phase class.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PhaseBoundaryObs {
    /// Device tick of the frame.
    pub timestamp_ticks: u64,
    /// Channel the boundary belongs to.
    pub channel: i32,
    /// Phase class before the boundary.
    pub old_class: i32,
    /// Phase class after the boundary.
    pub new_class: i32,
}

impl PhaseBoundaryObs {
    /// The phase boundary carried by `event`, or `None` for any other event.
    ///
    /// The step-timer phase-boundary event needs at least three arguments: channel, old class and
    /// new class.
    pub fn from_event(header: &FrameHeader, event: &Event) -> Option<Self> {
        let is_boundary =
            event.subsystem_id == SUBSYSTEM_STEP_TIMER && event.event_id == EVENT_PHASE_BOUNDARY;
        (is_boundary && event.arg_count >= 3).then(|| Self {
            timestamp_ticks: header.timestamp_ticks,
            channel: event.args[0],
            old_class: event.args[1],
            new_class: event.args[2],
        })
    }
}

/// One commissioning-subsystem event frame, kept in capture order.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CommissioningEventObs {
    /// Device index within the capture.
    pub device: u16,
    /// Boot id of the frame.
    pub boot_id: u32,
    /// Device tick of the frame.
    pub timestamp_ticks: u64,
    /// Event severity level code.
    pub level: u8,
    /// Firmware event id.
    pub event_id: u16,
    /// The event's arguments, trimmed to the frame's argument count.
    pub args: Vec<i32>,
}

impl CommissioningEventObs {
    /// The commissioning event carried by `event`, or `None` for another subsystem.
    pub fn from_event(device: u16, header: &FrameHeader, event: &Event) -> Option<Self> {
        (event.subsystem_id == SUBSYSTEM_COMMISSIONING).then(|| Self {
            device,
            boot_id: header.boot_id,
            timestamp_ticks: header.timestamp_ticks,
            level: event.level,
            event_id: event.event_id,
            args: event.args[..usize::from(event.arg_count).min(event.args.len())].to_vec(),
        })
    }
}

/// One status frame's event-log drop counter and sampler-budget counters.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct StatusObs {
    /// Device tick of the frame.
    pub timestamp_ticks: u64,
    /// Frame source.
    pub source_key: SourceKey,
    /// Cumulative count of dropped event-log entries.
    pub dropped_event_log_count: u32,
    /// Cumulative trace deadline pressure count; protocol 22 and later.
    pub trace_deadline_pressure_count: Option<u32>,
    /// Boot-lifetime maximum SPI sample cycles; protocol 22 and later.
    pub max_spi_sample_cycles: Option<u32>,
}

impl StatusObs {
    /// Build the observation from a decoded status frame.
    pub fn new(header: &FrameHeader, status: &Status) -> Self {
        Self {
            timestamp_ticks: header.timestamp_ticks,
            source_key: SourceKey::of(header),
            dropped_event_log_count: status.dropped_event_log_count,
            trace_deadline_pressure_count: status.trace_deadline_pressure_count,
            max_spi_sample_cycles: status.max_spi_sample_cycles,
        }
    }
}

/// Every counter of a status frame by field name; version-gated fields appear only when present.
pub type StatusCounters = BTreeMap<&'static str, i64>;

/// The counters of `status` by field name.
pub fn status_counters(status: &Status) -> StatusCounters {
    let mut counters: StatusCounters = [
        ("status_flags", status.status_flags),
        ("status_interrupt_count", status.status_interrupt_count),
        ("clipping_flags", status.clipping_flags),
        ("spi_error_count", status.spi_error_count),
        (
            "watchdog_or_step_overrun_count",
            status.watchdog_or_step_overrun_count,
        ),
        (
            "klipper_rx_queue_depth",
            u32::from(status.klipper_rx_queue_depth),
        ),
        (
            "usb_trace_queue_high_water",
            u32::from(status.usb_trace_queue_high_water),
        ),
        (
            "dropped_motion_sample_count",
            status.dropped_motion_sample_count,
        ),
        ("dropped_event_log_count", status.dropped_event_log_count),
        ("endpoint_not_ready_count", status.endpoint_not_ready_count),
        (
            "suppressed_status_change_count",
            status.suppressed_status_change_count,
        ),
    ]
    .into_iter()
    .map(|(name, value)| (name, i64::from(value)))
    .collect();
    if let Some(value) = status.trace_deadline_pressure_count {
        counters.insert("trace_deadline_pressure_count", i64::from(value));
    }
    if let Some(value) = status.max_spi_sample_cycles {
        counters.insert("max_spi_sample_cycles", i64::from(value));
    }
    counters
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn i16_pair_splits_signed_halves_low_first() {
        assert_eq!(i16_pair(0xFFFE_0003), (3, -2));
    }

    #[test]
    fn u16_pair_keeps_unsigned_halves_low_first() {
        assert_eq!(u16_pair(0xFFFE_0003), (3, 0xFFFE));
    }

    #[test]
    fn limit_magnitude_takes_larger_absolute_half() {
        assert_eq!(limit_magnitude(0x0005_FFF0), 16);
        assert_eq!(limit_magnitude(0x8000_0001), 32768);
    }
}
