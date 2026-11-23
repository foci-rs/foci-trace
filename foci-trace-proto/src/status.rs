//! Status trace frame payloads.
//!
//! Status frames capture periodic diagnostic counters and queue depths. They are emitted at a
//! lower rate than Critical frames and report firmware health indicators such as dropped frames,
//! SPI errors, and USB endpoint pressure.

use crate::frame::DecodeError;
use crate::header::FrameHeader;

/// Protocol version at which the status frame added deadline pressure fields.
pub const PROTOCOL_VERSION_STATUS_DEADLINE_PRESSURE: u8 = 22;

/// Decoded Status frame payload.
///
/// Status frames report diagnostic counters and queue depths for firmware health monitoring.
/// Protocol version 22 and later include additional deadline pressure and SPI cycle tracking.
#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize))]
pub struct Status {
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

    // Version-dependent fields
    /// Present in protocol version >= 22.
    pub trace_deadline_pressure_count: Option<u32>,
    /// Present in protocol version >= 22.
    pub max_spi_sample_cycles: Option<u32>,
}

impl Status {
    /// Decode a Status frame payload.
    ///
    /// Returns an error if the payload is too short for the declared protocol version.
    pub(crate) fn decode(header: &FrameHeader, payload: &[u8]) -> Result<Self, DecodeError> {
        let version = header.protocol_version;
        let base_len = 40;
        let extended_len = 48;

        let required_len = if version >= PROTOCOL_VERSION_STATUS_DEADLINE_PRESSURE {
            extended_len
        } else {
            base_len
        };

        if payload.len() < required_len {
            return Err(DecodeError::PayloadTooShort {
                frame_type: header.frame_type,
                need: required_len,
                got: payload.len(),
            });
        }

        // Base fields (all versions)
        let status_flags = u32::from_le_bytes(payload[0..4].try_into().unwrap());
        let status_interrupt_count = u32::from_le_bytes(payload[4..8].try_into().unwrap());
        let clipping_flags = u32::from_le_bytes(payload[8..12].try_into().unwrap());
        let spi_error_count = u32::from_le_bytes(payload[12..16].try_into().unwrap());
        let watchdog_or_step_overrun_count =
            u32::from_le_bytes(payload[16..20].try_into().unwrap());
        let klipper_rx_queue_depth = u16::from_le_bytes(payload[20..22].try_into().unwrap());
        let usb_trace_queue_high_water = u16::from_le_bytes(payload[22..24].try_into().unwrap());
        let dropped_motion_sample_count = u32::from_le_bytes(payload[24..28].try_into().unwrap());
        let dropped_event_log_count = u32::from_le_bytes(payload[28..32].try_into().unwrap());
        let endpoint_not_ready_count = u32::from_le_bytes(payload[32..36].try_into().unwrap());
        let suppressed_status_change_count =
            u32::from_le_bytes(payload[36..40].try_into().unwrap());

        // Extended fields (version >= 22)
        let (trace_deadline_pressure_count, max_spi_sample_cycles) =
            if version >= PROTOCOL_VERSION_STATUS_DEADLINE_PRESSURE {
                let pressure = u32::from_le_bytes(payload[40..44].try_into().unwrap());
                let cycles = u32::from_le_bytes(payload[44..48].try_into().unwrap());
                (Some(pressure), Some(cycles))
            } else {
                (None, None)
            };

        Ok(Self {
            status_flags,
            status_interrupt_count,
            clipping_flags,
            spi_error_count,
            watchdog_or_step_overrun_count,
            klipper_rx_queue_depth,
            usb_trace_queue_high_water,
            dropped_motion_sample_count,
            dropped_event_log_count,
            endpoint_not_ready_count,
            suppressed_status_change_count,
            trace_deadline_pressure_count,
            max_spi_sample_cycles,
        })
    }
}
