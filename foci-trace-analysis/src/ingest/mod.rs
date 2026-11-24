//! Ingest of capture events into typed per-device traces.

pub mod boot;
pub mod continuity;
pub mod device;
pub mod steady;
pub mod traces;

use std::collections::BTreeMap;

use foci_trace_proto::{Frame, FrameBody, FrameHeader, OpaqueReason};

use crate::MIN_PROTOCOL_VERSION;
use crate::config::Config;
use crate::error::AnalysisError;
use crate::input::CaptureEvent;
use continuity::FLAG_DROP_GAP_BEFORE_THIS_FRAME;
use device::{DeviceTrace, HostLossInterval, HostLossTotals};
use traces::{
    CommissioningEventObs, ControlDetailObs, CriticalObs, CurrentPathObs, PhaseBoundaryObs,
    SourceKey, StatusObs, status_counters,
};

/// `CaptureEvent::Opaque` reason for a frame type the decoder does not interpret.
const OPAQUE_UNKNOWN_FRAME_TYPE: &str = "unknown_frame_type";

/// Result of ingesting a capture.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Ingested {
    /// Per-device traces by device index.
    pub devices: BTreeMap<u16, DeviceTrace>,
    /// Bytes of an incomplete trailing record, or zero.
    pub truncated_tail_bytes: usize,
    /// Protocol versions of firmware frames in order of first appearance across the capture.
    pub protocol_versions_seen: Vec<u8>,
    /// Critical channels as (device index, source index, boot id) in order of first appearance
    /// across the whole capture.
    pub critical_channel_order: Vec<(u16, u8, u32)>,
    /// Commissioning-subsystem events across all devices in capture order.
    pub commissioning_events: Vec<CommissioningEventObs>,
}

/// Fold capture events into per-device typed traces.
///
/// Opaque frames of an unknown type count as frames, as the decoder left them; opaque frames of
/// an unsupported protocol version count as decode errors.
///
/// # Errors
///
/// [`AnalysisError::UnsupportedProtocol`] for the first frame whose protocol version is below
/// [`MIN_PROTOCOL_VERSION`]; no partial result is returned.
pub fn ingest(
    events: impl IntoIterator<Item = CaptureEvent>,
    config: &Config,
) -> Result<Ingested, AnalysisError> {
    let mut ingested = Ingested::default();
    for event in events {
        match event {
            CaptureEvent::Device {
                device,
                usb_path,
                product,
                serial,
            } => {
                ingested.device(device).info = device::DeviceInfo {
                    usb_path,
                    product,
                    serial,
                };
            }
            CaptureEvent::Frame {
                device,
                host_ns,
                frame,
            } => {
                if let FrameBody::Opaque { reason, .. } = &frame.body {
                    ingested.opaque(
                        device,
                        &frame.header,
                        *reason == OpaqueReason::UnknownFrameType,
                        config,
                    )?;
                    continue;
                }
                require_supported_protocol(device, &frame.header)?;
                ingested.note_protocol(frame.header.protocol_version);
                if matches!(frame.body, FrameBody::Critical(_)) {
                    ingested.note_critical_channel(device, &frame.header);
                }
                if let FrameBody::Event(event) = &frame.body {
                    ingested
                        .commissioning_events
                        .extend(CommissioningEventObs::from_event(
                            device,
                            &frame.header,
                            event,
                        ));
                }
                observe_frame(ingested.device(device), host_ns, &frame, config);
            }
            CaptureEvent::Opaque {
                device,
                header,
                reason,
                ..
            } => {
                ingested.opaque(device, &header, reason == OPAQUE_UNKNOWN_FRAME_TYPE, config)?;
            }
            CaptureEvent::DecodeError { device, .. } => ingested.device(device).decode_errors += 1,
            CaptureEvent::HostLoss {
                device,
                interval_start_ns,
                host_ns,
                channel_drops,
                resync_bytes,
                usb_errors,
            } => {
                let totals = HostLossTotals {
                    channel_drops,
                    resync_bytes,
                    usb_errors,
                };
                let trace = ingested.device(device);
                trace.host_loss.channel_drops += channel_drops;
                trace.host_loss.resync_bytes += resync_bytes;
                trace.host_loss.usb_errors += usb_errors;
                trace.host_loss_intervals.push(HostLossInterval {
                    start_ns: interval_start_ns,
                    end_ns: host_ns,
                    totals,
                });
            }
            CaptureEvent::Truncated { tail_bytes } => ingested.truncated_tail_bytes = tail_bytes,
        }
    }
    for trace in ingested.devices.values_mut() {
        trace
            .boots
            .iter_mut()
            .for_each(boot::BootTrace::sort_by_ticks);
    }
    Ok(ingested)
}

impl Ingested {
    fn note_protocol(&mut self, version: u8) {
        if !self.protocol_versions_seen.contains(&version) {
            self.protocol_versions_seen.push(version);
        }
    }

    fn note_critical_channel(&mut self, device: u16, header: &FrameHeader) {
        let channel = (device, header.source_index, header.boot_id);
        if !self.critical_channel_order.contains(&channel) {
            self.critical_channel_order.push(channel);
        }
    }

    /// Account an opaque frame: an unknown frame type counts as a frame, any other reason as a
    /// decode error. Frames below the protocol floor are refused either way.
    fn opaque(
        &mut self,
        device: u16,
        header: &FrameHeader,
        unknown_frame_type: bool,
        config: &Config,
    ) -> Result<(), AnalysisError> {
        require_supported_protocol(device, header)?;
        if unknown_frame_type {
            self.note_protocol(header.protocol_version);
            self.device(device)
                .observe_header(header, config.steady_after_s);
        } else {
            self.device(device).decode_errors += 1;
        }
        Ok(())
    }

    fn device(&mut self, index: u16) -> &mut DeviceTrace {
        self.devices
            .entry(index)
            .or_insert_with(|| DeviceTrace::new(index))
    }
}

fn require_supported_protocol(device: u16, header: &FrameHeader) -> Result<(), AnalysisError> {
    if header.protocol_version < MIN_PROTOCOL_VERSION {
        return Err(AnalysisError::UnsupportedProtocol {
            device,
            version: header.protocol_version,
        });
    }
    Ok(())
}

fn observe_frame(trace: &mut DeviceTrace, host_ns: u64, frame: &Frame, config: &Config) {
    let header = &frame.header;
    trace.observe_header(header, config.steady_after_s);
    let source = SourceKey::of(header);
    match &frame.body {
        FrameBody::Metadata(metadata) => trace.apply_metadata(metadata),
        FrameBody::Status(status) => {
            trace.record_status(source, status_counters(status));
            trace
                .boot_mut(header.boot_id)
                .status
                .push(StatusObs::new(header, status));
        }
        FrameBody::Critical(critical) => {
            trace.note_critical_source(source);
            let obs = CriticalObs::new(header, host_ns, critical);
            if trace.is_steady(header.timestamp_ticks) {
                trace.steady.observe_critical(critical, &obs);
            }
            trace.push_critical(header.boot_id, obs);
        }
        FrameBody::CurrentPath(current_path) => {
            let obs = CurrentPathObs::new(header, current_path);
            if trace.is_steady(header.timestamp_ticks) {
                trace.steady.observe_current_path(&obs);
            }
            trace.boot_mut(header.boot_id).current_path.push(obs);
        }
        FrameBody::ControlDetail(detail) => {
            trace
                .boot_mut(header.boot_id)
                .control_detail
                .push(ControlDetailObs::new(header, detail));
        }
        FrameBody::Event(event) => {
            let boot = trace.boot_mut(header.boot_id);
            if header.flags & FLAG_DROP_GAP_BEFORE_THIS_FRAME != 0 {
                boot.event_drop_ticks.push(header.timestamp_ticks);
            }
            if let Some(boundary) = PhaseBoundaryObs::from_event(header, event) {
                boot.phase_boundary_events.push(boundary);
            }
        }
        FrameBody::ControlState(_) | FrameBody::Opaque { .. } => {}
    }
}
