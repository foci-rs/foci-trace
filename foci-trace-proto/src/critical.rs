//! Critical-family trace frame payloads.
//!
//! This module defines the decoded payload structures for the critical motion-control family:
//! Critical, CurrentPath, and ControlDetail frames.

use crate::header::FrameHeader;

/// Protocol version at which the critical frame added the velocity clamp flag.
pub const PROTOCOL_VERSION_CRITICAL_FEEDFORWARD_CLAMP_FLAG: u8 = 20;

/// Decoded Critical frame payload.
///
/// Critical frames capture the step-timer, motion-control, and FOC state at the moment a motion
/// sample is captured. They are the highest-frequency trace record and dominate captured data.
#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize))]
pub struct Critical {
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
    pub interim_foc_uq_ud: u32,
    pub interim_foc_uq_ud_limited: u32,
    pub cached_accel_torque_offset: i32,
    pub accel_feedforward_gain_permille: u16,
    pub accel_feedforward_flags: u8,
    pub cached_velocity_transient_offset: i32,
    pub cached_velocity_clamped: bool,

    // Version-dependent fields
    /// Present in protocol version >= 3.
    pub interim_pidin_target_torque: Option<i32>,
    /// Present in protocol version >= 3.
    pub interim_pid_torque_target_actual: Option<u32>,
    /// Present in protocol version < 3.
    pub pid_torque_flux_target: Option<u32>,
    /// Present in protocol version < 3.
    pub pid_torque_flux_actual: Option<u32>,
    /// Present only in protocol version 4.
    pub interim_foc_iq_id: Option<u32>,
    /// Present only in protocol version 4.
    pub interim_foc_iwy_iux: Option<u32>,
    /// Present only in protocol version 4.
    pub interim_adc_i1_i0: Option<u32>,
}

impl Critical {
    /// Decode a Critical frame payload.
    ///
    /// Returns an error if the payload is too short for the declared protocol version.
    pub(crate) fn decode(header: &FrameHeader, payload: &[u8]) -> Result<Self, DecodeError> {
        let version = header.protocol_version;
        let critical_len = if version == 4 {
            96
        } else if version >= 6 {
            88
        } else {
            84
        };

        if payload.len() < critical_len {
            return Err(DecodeError::PayloadTooShort {
                frame_type: header.frame_type,
                need: critical_len,
                got: payload.len(),
            });
        }

        // Common fields (all versions)
        let step_position = i32::from_le_bytes(payload[0..4].try_into().unwrap());
        let tmc_position_actual = i32::from_le_bytes(payload[4..8].try_into().unwrap());
        let position_error = i32::from_le_bytes(payload[8..12].try_into().unwrap());
        let target_velocity = i32::from_le_bytes(payload[12..16].try_into().unwrap());
        let pid_velocity_actual = i32::from_le_bytes(payload[16..20].try_into().unwrap());
        let cached_pid_velocity_offset = i32::from_le_bytes(payload[20..24].try_into().unwrap());
        let velocity_error = i32::from_le_bytes(payload[24..28].try_into().unwrap());
        let enable_and_direction = payload[28];
        let sample_flags = payload[29];
        let timer_queue_depth = u16::from_le_bytes(payload[30..32].try_into().unwrap());
        let step_timer_jitter = u32::from_le_bytes(payload[32..36].try_into().unwrap());
        let min_deadline_slack = i32::from_le_bytes(payload[36..40].try_into().unwrap());
        let last_served_step_tick = u64::from_le_bytes(payload[40..48].try_into().unwrap());
        let last_klipper_command_service_tick =
            u64::from_le_bytes(payload[48..56].try_into().unwrap());
        let missed_or_deferred_step_counter =
            u32::from_le_bytes(payload[56..60].try_into().unwrap());

        // Fields at offset 60 and 64 are version-dependent
        let (interim_pidin_target_torque, interim_pid_torque_target_actual) = if version >= 3 {
            let torque_raw = u32::from_le_bytes(payload[60..64].try_into().unwrap());
            let torque = sign_extend_i32(torque_raw);
            let actual = u32::from_le_bytes(payload[64..68].try_into().unwrap());
            (Some(torque), Some(actual))
        } else {
            (None, None)
        };

        let (pid_torque_flux_target, pid_torque_flux_actual) = if version < 3 {
            let target = u32::from_le_bytes(payload[60..64].try_into().unwrap());
            let actual = u32::from_le_bytes(payload[64..68].try_into().unwrap());
            (Some(target), Some(actual))
        } else {
            (None, None)
        };

        let interim_foc_uq_ud = u32::from_le_bytes(payload[68..72].try_into().unwrap());
        let interim_foc_uq_ud_limited = u32::from_le_bytes(payload[72..76].try_into().unwrap());

        // Accel feedforward fields (version >= 2)
        let (cached_accel_torque_offset, accel_feedforward_gain_permille, accel_feedforward_flags) =
            if version >= 2 {
                let offset = i32::from_le_bytes(payload[76..80].try_into().unwrap());
                let gain = u16::from_le_bytes(payload[80..82].try_into().unwrap());
                let flags = payload[82];
                (offset, gain, flags)
            } else {
                (0, 0, 0)
            };

        // Velocity transient offset and clamp flag (version >= 6)
        let cached_velocity_transient_offset = if version >= 6 {
            i32::from_le_bytes(payload[84..88].try_into().unwrap())
        } else {
            0
        };

        let cached_velocity_clamped = if version >= PROTOCOL_VERSION_CRITICAL_FEEDFORWARD_CLAMP_FLAG
        {
            payload[83] & 0x01 != 0
        } else {
            false
        };

        // Version 4 current-path fields
        let (interim_foc_iq_id, interim_foc_iwy_iux, interim_adc_i1_i0) = if version == 4 {
            let iq_id = u32::from_le_bytes(payload[84..88].try_into().unwrap());
            let iwy_iux = u32::from_le_bytes(payload[88..92].try_into().unwrap());
            let i1_i0 = u32::from_le_bytes(payload[92..96].try_into().unwrap());
            (Some(iq_id), Some(iwy_iux), Some(i1_i0))
        } else {
            (None, None, None)
        };

        Ok(Self {
            step_position,
            tmc_position_actual,
            position_error,
            target_velocity,
            pid_velocity_actual,
            cached_pid_velocity_offset,
            velocity_error,
            enable_and_direction,
            sample_flags,
            timer_queue_depth,
            step_timer_jitter,
            min_deadline_slack,
            last_served_step_tick,
            last_klipper_command_service_tick,
            missed_or_deferred_step_counter,
            interim_foc_uq_ud,
            interim_foc_uq_ud_limited,
            cached_accel_torque_offset,
            accel_feedforward_gain_permille,
            accel_feedforward_flags,
            cached_velocity_transient_offset,
            cached_velocity_clamped,
            interim_pidin_target_torque,
            interim_pid_torque_target_actual,
            pid_torque_flux_target,
            pid_torque_flux_actual,
            interim_foc_iq_id,
            interim_foc_iwy_iux,
            interim_adc_i1_i0,
        })
    }
}

/// Decoded CurrentPath frame payload.
///
/// CurrentPath frames capture intermediate current-measurement values at a motion sample. They
/// were separated from Critical frames to reduce per-sample overhead in protocol version 5+.
#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize))]
pub struct CurrentPath {
    pub sample_flags: u8,
    pub interim_foc_iq_id: u32,
    pub interim_foc_iwy_iux: u32,
    pub interim_adc_i1_i0: u32,
}

impl CurrentPath {
    /// Decode a CurrentPath frame payload.
    ///
    /// Returns an error if the payload is too short.
    pub(crate) fn decode(header: &FrameHeader, payload: &[u8]) -> Result<Self, DecodeError> {
        const CURRENT_PATH_LEN: usize = 16;
        if payload.len() < CURRENT_PATH_LEN {
            return Err(DecodeError::PayloadTooShort {
                frame_type: header.frame_type,
                need: CURRENT_PATH_LEN,
                got: payload.len(),
            });
        }

        Ok(Self {
            sample_flags: payload[0],
            interim_foc_iq_id: u32::from_le_bytes(payload[4..8].try_into().unwrap()),
            interim_foc_iwy_iux: u32::from_le_bytes(payload[8..12].try_into().unwrap()),
            interim_adc_i1_i0: u32::from_le_bytes(payload[12..16].try_into().unwrap()),
        })
    }
}

/// Decoded ControlDetail frame payload.
///
/// ControlDetail frames capture intermediate PID controller values at a motion sample. They are
/// emitted at a lower rate than Critical frames to reduce trace overhead.
#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize))]
pub struct ControlDetail {
    pub interim_pidout_target_torque: u32,
    pub interim_pidout_target_flux: u32,
    pub interim_pidin_target_velocity: i32,
    pub interim_pidout_target_velocity: i32,
    pub pidout_uq_ud_limits: u32,
    pub pid_torque_flux_limits: u32,
    pub pid_velocity_limit: u32,
}

impl ControlDetail {
    /// Decode a ControlDetail frame payload.
    ///
    /// Returns an error if the payload is too short.
    pub(crate) fn decode(header: &FrameHeader, payload: &[u8]) -> Result<Self, DecodeError> {
        const CONTROL_DETAIL_LEN: usize = 28;
        if payload.len() < CONTROL_DETAIL_LEN {
            return Err(DecodeError::PayloadTooShort {
                frame_type: header.frame_type,
                need: CONTROL_DETAIL_LEN,
                got: payload.len(),
            });
        }

        Ok(Self {
            interim_pidout_target_torque: u32::from_le_bytes(payload[0..4].try_into().unwrap()),
            interim_pidout_target_flux: u32::from_le_bytes(payload[4..8].try_into().unwrap()),
            interim_pidin_target_velocity: i32::from_le_bytes(payload[8..12].try_into().unwrap()),
            interim_pidout_target_velocity: i32::from_le_bytes(payload[12..16].try_into().unwrap()),
            pidout_uq_ud_limits: u32::from_le_bytes(payload[16..20].try_into().unwrap()),
            pid_torque_flux_limits: u32::from_le_bytes(payload[20..24].try_into().unwrap()),
            pid_velocity_limit: u32::from_le_bytes(payload[24..28].try_into().unwrap()),
        })
    }
}

/// Sign-extend a u32 to i32 (Python's _i32 helper).
fn sign_extend_i32(value: u32) -> i32 {
    value as i32
}

use crate::frame::DecodeError;
