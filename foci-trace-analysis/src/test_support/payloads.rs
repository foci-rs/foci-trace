//! Typed payload builders for protocols 20 to 25.
//!
//! Each `*Fields` struct holds the decoded values of one frame type; its builder function writes
//! the payload bytes at the offsets `foci-trace-proto` reads. Critical, control-detail,
//! current-path, event, metadata and control-state layouts are identical across protocols 20 to
//! 25; only the status layout depends on the version (the sampler-budget fields appear at 22).

/// First protocol version whose status payload carries the sampler-budget fields.
const STATUS_BUDGET_VERSION: u8 = 22;

/// Values of a critical frame payload (88 bytes).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct CriticalFields {
    pub step_position: i32,
    pub tmc_position_actual: i32,
    pub position_error: i32,
    pub target_velocity: i32,
    pub pid_velocity_actual: i32,
    pub cached_pid_velocity_offset: i32,
    pub velocity_error: i32,
    pub enable_and_direction: u8,
    pub sample_flags: u8,
    pub timer_queue_depth: u16,
    pub step_timer_jitter: u32,
    pub min_deadline_slack: i32,
    pub last_served_step_tick: u64,
    pub last_klipper_command_service_tick: u64,
    pub missed_or_deferred_step_counter: u32,
    pub interim_pidin_target_torque: i32,
    pub interim_pid_torque_target_actual: u32,
    pub interim_foc_uq_ud: u32,
    pub interim_foc_uq_ud_limited: u32,
    pub cached_accel_torque_offset: i32,
    pub accel_feedforward_gain_permille: u16,
    pub accel_feedforward_flags: u8,
    pub cached_velocity_clamped: bool,
    pub cached_velocity_transient_offset: i32,
}

/// Values of a control-detail frame payload (28 bytes).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ControlDetailFields {
    pub interim_pidout_target_torque: u32,
    pub interim_pidout_target_flux: u32,
    pub interim_pidin_target_velocity: i32,
    pub interim_pidout_target_velocity: i32,
    pub pidout_uq_ud_limits: u32,
    pub pid_torque_flux_limits: u32,
    pub pid_velocity_limit: u32,
}

/// Values of a current-path frame payload (16 bytes).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct CurrentPathFields {
    pub sample_flags: u8,
    pub interim_foc_iq_id: u32,
    pub interim_foc_iwy_iux: u32,
    pub interim_adc_i1_i0: u32,
}

/// Values of a status frame payload (40 bytes below protocol 22, 48 from 22).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct StatusFields {
    pub status_flags: u32,
    pub status_interrupt_count: u32,
    pub clipping_flags: u32,
    pub spi_error_count: u32,
    pub watchdog_or_step_overrun_count: u32,
    pub klipper_rx_queue_depth: u16,
    pub usb_trace_queue_high_water: u16,
    pub dropped_motion_sample_count: u32,
    pub dropped_event_log_count: u32,
    pub endpoint_not_ready_count: u32,
    pub suppressed_status_change_count: u32,
    /// Written from protocol 22 on.
    pub trace_deadline_pressure_count: u32,
    /// Written from protocol 22 on.
    pub max_spi_sample_cycles: u32,
}

/// Values of an event frame payload (24 bytes).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct EventFields {
    pub level: u8,
    pub subsystem_id: u8,
    pub event_id: u16,
    pub arg_count: u8,
    pub args: [i32; 4],
}

/// One source descriptor of a metadata payload.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct MetadataSourceFields {
    pub source_kind: u8,
    pub source_index: u8,
    pub label: String,
}

/// Values of a schema 1 metadata frame payload; `source_count` follows `sources`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct MetadataFields {
    pub feature_revision: u8,
    pub skipped_sample_counter_count: u8,
    pub clock_freq: u32,
    pub critical_hz: u32,
    pub control_detail_hz: u32,
    pub status_hz: u32,
    pub pre_configuration_elapsed_ms: u32,
    pub pre_configuration_skipped_critical: u32,
    pub pre_configuration_skipped_control_detail: u32,
    pub pre_configuration_skipped_status: u32,
    pub firmware_id: String,
    pub product: String,
    pub serial: String,
    pub sources: Vec<MetadataSourceFields>,
}

/// Values of a control-state frame payload (88 bytes).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ControlStateFields {
    pub change_sequence: u32,
    pub applied_tick: u64,
    pub applied_request: u8,
    pub encoder_counts_per_rev: u32,
    pub pwm_frequency_hz: u32,
    pub velocity_meter: u8,
    pub velocity_filter_hz: u16,
    pub torque_filter_hz: u16,
    pub position_filter_hz: u16,
    pub flux_filter_hz: u16,
    pub velocity_p: i32,
    pub velocity_i: i32,
    pub position_p: i32,
    pub position_i: i32,
    pub torque_p: i32,
    pub torque_i: i32,
    pub flux_p: i32,
    pub flux_i: i32,
    pub velocity_ff_enable: bool,
    pub velocity_ff_permille: u16,
    pub accel_ff_enable: bool,
    pub accel_ff_gain: u16,
    pub decel_ff_gain: u16,
    pub run_current: u32,
    pub voltage_limit: u16,
}

fn put(out: &mut [u8], offset: usize, bytes: &[u8]) {
    out[offset..offset + bytes.len()].copy_from_slice(bytes);
}

/// Builds the 88-byte critical payload.
pub fn critical(fields: &CriticalFields) -> Vec<u8> {
    let mut out = vec![0; 88];
    put(&mut out, 0, &fields.step_position.to_le_bytes());
    put(&mut out, 4, &fields.tmc_position_actual.to_le_bytes());
    put(&mut out, 8, &fields.position_error.to_le_bytes());
    put(&mut out, 12, &fields.target_velocity.to_le_bytes());
    put(&mut out, 16, &fields.pid_velocity_actual.to_le_bytes());
    put(
        &mut out,
        20,
        &fields.cached_pid_velocity_offset.to_le_bytes(),
    );
    put(&mut out, 24, &fields.velocity_error.to_le_bytes());
    out[28] = fields.enable_and_direction;
    out[29] = fields.sample_flags;
    put(&mut out, 30, &fields.timer_queue_depth.to_le_bytes());
    put(&mut out, 32, &fields.step_timer_jitter.to_le_bytes());
    put(&mut out, 36, &fields.min_deadline_slack.to_le_bytes());
    put(&mut out, 40, &fields.last_served_step_tick.to_le_bytes());
    put(
        &mut out,
        48,
        &fields.last_klipper_command_service_tick.to_le_bytes(),
    );
    put(
        &mut out,
        56,
        &fields.missed_or_deferred_step_counter.to_le_bytes(),
    );
    put(
        &mut out,
        60,
        &fields.interim_pidin_target_torque.to_le_bytes(),
    );
    put(
        &mut out,
        64,
        &fields.interim_pid_torque_target_actual.to_le_bytes(),
    );
    put(&mut out, 68, &fields.interim_foc_uq_ud.to_le_bytes());
    put(
        &mut out,
        72,
        &fields.interim_foc_uq_ud_limited.to_le_bytes(),
    );
    put(
        &mut out,
        76,
        &fields.cached_accel_torque_offset.to_le_bytes(),
    );
    put(
        &mut out,
        80,
        &fields.accel_feedforward_gain_permille.to_le_bytes(),
    );
    out[82] = fields.accel_feedforward_flags;
    out[83] = u8::from(fields.cached_velocity_clamped);
    put(
        &mut out,
        84,
        &fields.cached_velocity_transient_offset.to_le_bytes(),
    );
    out
}

/// Builds the 28-byte control-detail payload.
pub fn control_detail(fields: &ControlDetailFields) -> Vec<u8> {
    let mut out = vec![0; 28];
    put(
        &mut out,
        0,
        &fields.interim_pidout_target_torque.to_le_bytes(),
    );
    put(
        &mut out,
        4,
        &fields.interim_pidout_target_flux.to_le_bytes(),
    );
    put(
        &mut out,
        8,
        &fields.interim_pidin_target_velocity.to_le_bytes(),
    );
    put(
        &mut out,
        12,
        &fields.interim_pidout_target_velocity.to_le_bytes(),
    );
    put(&mut out, 16, &fields.pidout_uq_ud_limits.to_le_bytes());
    put(&mut out, 20, &fields.pid_torque_flux_limits.to_le_bytes());
    put(&mut out, 24, &fields.pid_velocity_limit.to_le_bytes());
    out
}

/// Builds the 16-byte current-path payload.
pub fn current_path(fields: &CurrentPathFields) -> Vec<u8> {
    let mut out = vec![0; 16];
    out[0] = fields.sample_flags;
    put(&mut out, 4, &fields.interim_foc_iq_id.to_le_bytes());
    put(&mut out, 8, &fields.interim_foc_iwy_iux.to_le_bytes());
    put(&mut out, 12, &fields.interim_adc_i1_i0.to_le_bytes());
    out
}

/// Builds the status payload for `protocol_version`: 40 bytes below 22, 48 bytes from 22.
pub fn status(protocol_version: u8, fields: &StatusFields) -> Vec<u8> {
    let len = if protocol_version >= STATUS_BUDGET_VERSION {
        48
    } else {
        40
    };
    let mut out = vec![0; len];
    put(&mut out, 0, &fields.status_flags.to_le_bytes());
    put(&mut out, 4, &fields.status_interrupt_count.to_le_bytes());
    put(&mut out, 8, &fields.clipping_flags.to_le_bytes());
    put(&mut out, 12, &fields.spi_error_count.to_le_bytes());
    put(
        &mut out,
        16,
        &fields.watchdog_or_step_overrun_count.to_le_bytes(),
    );
    put(&mut out, 20, &fields.klipper_rx_queue_depth.to_le_bytes());
    put(
        &mut out,
        22,
        &fields.usb_trace_queue_high_water.to_le_bytes(),
    );
    put(
        &mut out,
        24,
        &fields.dropped_motion_sample_count.to_le_bytes(),
    );
    put(&mut out, 28, &fields.dropped_event_log_count.to_le_bytes());
    put(&mut out, 32, &fields.endpoint_not_ready_count.to_le_bytes());
    put(
        &mut out,
        36,
        &fields.suppressed_status_change_count.to_le_bytes(),
    );
    if protocol_version >= STATUS_BUDGET_VERSION {
        put(
            &mut out,
            40,
            &fields.trace_deadline_pressure_count.to_le_bytes(),
        );
        put(&mut out, 44, &fields.max_spi_sample_cycles.to_le_bytes());
    }
    out
}

/// Builds the 24-byte event payload.
pub fn event(fields: &EventFields) -> Vec<u8> {
    let mut out = vec![0; 24];
    out[0] = fields.level;
    out[1] = fields.subsystem_id;
    put(&mut out, 2, &fields.event_id.to_le_bytes());
    out[4] = fields.arg_count;
    for (index, arg) in fields.args.iter().enumerate() {
        put(&mut out, 8 + 4 * index, &arg.to_le_bytes());
    }
    out
}

/// Appends a length-prefixed string; the decoder limits each string to 31 bytes.
fn push_string(out: &mut Vec<u8>, value: &str) {
    assert!(value.len() <= 31, "metadata strings are at most 31 bytes");
    out.push(value.len() as u8);
    out.extend_from_slice(value.as_bytes());
}

/// Builds a schema 1 metadata payload.
///
/// # Panics
///
/// Panics when a string or label exceeds 31 bytes or there are more than 255 sources.
pub fn metadata(fields: &MetadataFields) -> Vec<u8> {
    let mut out = vec![0; 36];
    out[0] = 1;
    out[1] = fields.feature_revision;
    out[2] = u8::try_from(fields.sources.len()).expect("at most 255 sources");
    out[3] = fields.skipped_sample_counter_count;
    put(&mut out, 4, &fields.clock_freq.to_le_bytes());
    put(&mut out, 8, &fields.critical_hz.to_le_bytes());
    put(&mut out, 12, &fields.control_detail_hz.to_le_bytes());
    put(&mut out, 16, &fields.status_hz.to_le_bytes());
    put(
        &mut out,
        20,
        &fields.pre_configuration_elapsed_ms.to_le_bytes(),
    );
    put(
        &mut out,
        24,
        &fields.pre_configuration_skipped_critical.to_le_bytes(),
    );
    put(
        &mut out,
        28,
        &fields
            .pre_configuration_skipped_control_detail
            .to_le_bytes(),
    );
    put(
        &mut out,
        32,
        &fields.pre_configuration_skipped_status.to_le_bytes(),
    );
    push_string(&mut out, &fields.firmware_id);
    push_string(&mut out, &fields.product);
    push_string(&mut out, &fields.serial);
    for source in &fields.sources {
        out.push(source.source_kind);
        out.push(source.source_index);
        push_string(&mut out, &source.label);
    }
    out
}

/// Builds the 88-byte control-state payload.
pub fn control_state(fields: &ControlStateFields) -> Vec<u8> {
    let mut out = vec![0; 88];
    put(&mut out, 0, &fields.change_sequence.to_le_bytes());
    put(&mut out, 4, &fields.applied_tick.to_le_bytes());
    out[12] = fields.applied_request;
    put(&mut out, 16, &fields.encoder_counts_per_rev.to_le_bytes());
    put(&mut out, 20, &fields.pwm_frequency_hz.to_le_bytes());
    out[24] = fields.velocity_meter;
    put(&mut out, 28, &fields.velocity_filter_hz.to_le_bytes());
    put(&mut out, 30, &fields.torque_filter_hz.to_le_bytes());
    put(&mut out, 32, &fields.position_filter_hz.to_le_bytes());
    put(&mut out, 34, &fields.flux_filter_hz.to_le_bytes());
    put(&mut out, 36, &fields.velocity_p.to_le_bytes());
    put(&mut out, 40, &fields.velocity_i.to_le_bytes());
    put(&mut out, 44, &fields.position_p.to_le_bytes());
    put(&mut out, 48, &fields.position_i.to_le_bytes());
    put(&mut out, 52, &fields.torque_p.to_le_bytes());
    put(&mut out, 56, &fields.torque_i.to_le_bytes());
    put(&mut out, 60, &fields.flux_p.to_le_bytes());
    put(&mut out, 64, &fields.flux_i.to_le_bytes());
    out[68] = u8::from(fields.velocity_ff_enable);
    put(&mut out, 70, &fields.velocity_ff_permille.to_le_bytes());
    out[72] = u8::from(fields.accel_ff_enable);
    put(&mut out, 74, &fields.accel_ff_gain.to_le_bytes());
    put(&mut out, 76, &fields.decel_ff_gain.to_le_bytes());
    put(&mut out, 78, &fields.run_current.to_le_bytes());
    put(&mut out, 82, &fields.voltage_limit.to_le_bytes());
    out
}
