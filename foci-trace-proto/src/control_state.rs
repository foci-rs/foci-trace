//! Control-state trace frame payloads.
//!
//! Control-state frames record the active control parameters for a channel at the moment they are
//! applied. They are emitted whenever a parameter change request is processed and serve as the
//! baseline for interpreting critical-frame motion data within a capture window.

use crate::frame::DecodeError;
use crate::header::FrameHeader;

/// Fixed payload length for control-state frames.
pub const CONTROL_STATE_PAYLOAD_LEN: usize = 88;

/// Decoded ControlState frame payload.
///
/// Control-state frames capture the active control parameters for a channel, including PID gains,
/// filter frequencies, feedforward settings, encoder configuration, and current/voltage limits.
/// These parameters define the control behavior for the motion window that follows.
#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize))]
pub struct ControlState {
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
    #[cfg_attr(feature = "serde", serde(serialize_with = "serialize_bool_as_u8"))]
    pub velocity_ff_enable: bool,
    pub velocity_ff_permille: u16,
    #[cfg_attr(feature = "serde", serde(serialize_with = "serialize_bool_as_u8"))]
    pub accel_ff_enable: bool,
    pub accel_ff_gain: u16,
    pub decel_ff_gain: u16,
    pub run_current: u32,
    pub voltage_limit: u16,
}

impl ControlState {
    /// Decode a ControlState frame payload.
    ///
    /// Returns an error if the payload is shorter than 88 bytes. Control-state frames are fixed at
    /// 88 bytes and were introduced in protocol version 25.
    pub(crate) fn decode(header: &FrameHeader, payload: &[u8]) -> Result<Self, DecodeError> {
        if payload.len() < CONTROL_STATE_PAYLOAD_LEN {
            return Err(DecodeError::PayloadTooShort {
                frame_type: header.frame_type,
                need: CONTROL_STATE_PAYLOAD_LEN,
                got: payload.len(),
            });
        }

        let change_sequence = u32::from_le_bytes(payload[0..4].try_into().unwrap());
        let applied_tick = u64::from_le_bytes(payload[4..12].try_into().unwrap());
        let applied_request = payload[12];
        // 3 bytes padding at offset 13-15
        let encoder_counts_per_rev = u32::from_le_bytes(payload[16..20].try_into().unwrap());
        let pwm_frequency_hz = u32::from_le_bytes(payload[20..24].try_into().unwrap());
        let velocity_meter = payload[24];
        // 3 bytes padding at offset 25-27
        let velocity_filter_hz = u16::from_le_bytes(payload[28..30].try_into().unwrap());
        let torque_filter_hz = u16::from_le_bytes(payload[30..32].try_into().unwrap());
        let position_filter_hz = u16::from_le_bytes(payload[32..34].try_into().unwrap());
        let flux_filter_hz = u16::from_le_bytes(payload[34..36].try_into().unwrap());

        // PID gains: 8 i32 values
        let velocity_p = i32::from_le_bytes(payload[36..40].try_into().unwrap());
        let velocity_i = i32::from_le_bytes(payload[40..44].try_into().unwrap());
        let position_p = i32::from_le_bytes(payload[44..48].try_into().unwrap());
        let position_i = i32::from_le_bytes(payload[48..52].try_into().unwrap());
        let torque_p = i32::from_le_bytes(payload[52..56].try_into().unwrap());
        let torque_i = i32::from_le_bytes(payload[56..60].try_into().unwrap());
        let flux_p = i32::from_le_bytes(payload[60..64].try_into().unwrap());
        let flux_i = i32::from_le_bytes(payload[64..68].try_into().unwrap());

        // Feedforward settings
        let velocity_ff_enable = payload[68] != 0;
        // 1 byte padding at offset 69
        let velocity_ff_permille = u16::from_le_bytes(payload[70..72].try_into().unwrap());
        let accel_ff_enable = payload[72] != 0;
        // 1 byte padding at offset 73
        let accel_ff_gain = u16::from_le_bytes(payload[74..76].try_into().unwrap());
        let decel_ff_gain = u16::from_le_bytes(payload[76..78].try_into().unwrap());

        // Current and voltage limits
        let run_current = u32::from_le_bytes(payload[78..82].try_into().unwrap());
        let voltage_limit = u16::from_le_bytes(payload[82..84].try_into().unwrap());
        // 4 bytes padding at offset 84-87

        Ok(Self {
            change_sequence,
            applied_tick,
            applied_request,
            encoder_counts_per_rev,
            pwm_frequency_hz,
            velocity_meter,
            velocity_filter_hz,
            torque_filter_hz,
            position_filter_hz,
            flux_filter_hz,
            velocity_p,
            velocity_i,
            position_p,
            position_i,
            torque_p,
            torque_i,
            flux_p,
            flux_i,
            velocity_ff_enable,
            velocity_ff_permille,
            accel_ff_enable,
            accel_ff_gain,
            decel_ff_gain,
            run_current,
            voltage_limit,
        })
    }
}

#[cfg(feature = "serde")]
fn serialize_bool_as_u8<S>(value: &bool, serializer: S) -> Result<S::Ok, S::Error>
where
    S: serde::Serializer,
{
    serializer.serialize_u8(if *value { 1 } else { 0 })
}
