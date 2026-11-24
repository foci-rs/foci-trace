//! Join capture records and decoded frames into analysis events.

use std::io::Read;

use foci_trace_analysis::CaptureEvent;
use foci_trace_capture::reader::CaptureRecord;
use foci_trace_capture::{
    CaptureError, CaptureReader, RECORD_TYPE_DEVICE_TABLE, RECORD_TYPE_FIRMWARE_FRAME,
    RECORD_TYPE_HOST_LOSS,
};
use foci_trace_proto::{FrameBody, OpaqueReason, decode_frame};

/// Length of a host loss payload: four little-endian `u64` counters.
const HOST_LOSS_PAYLOAD_LEN: usize = 32;

/// Iterate a capture as analysis events, ending with a truncation event when the file was cut.
///
/// Unknown record types are skipped by the reader. Frames the decoder rejects become
/// [`CaptureEvent::DecodeError`] and frames it preserves uninterpreted become
/// [`CaptureEvent::Opaque`].
pub fn capture_events<R: Read>(
    reader: CaptureReader<R>,
) -> impl Iterator<Item = Result<CaptureEvent, CaptureError>> {
    CaptureEvents {
        reader,
        finished: false,
    }
}

struct CaptureEvents<R> {
    reader: CaptureReader<R>,
    finished: bool,
}

impl<R: Read> Iterator for CaptureEvents<R> {
    type Item = Result<CaptureEvent, CaptureError>;

    fn next(&mut self) -> Option<Self::Item> {
        loop {
            if self.finished {
                return None;
            }
            match self.reader.records().next() {
                Some(Ok(record)) => {
                    if let Some(event) = record_event(&record) {
                        return Some(Ok(event));
                    }
                }
                Some(Err(error)) => {
                    self.finished = true;
                    return Some(Err(error));
                }
                None => {
                    self.finished = true;
                    let tail_bytes = self.reader.truncated_tail_bytes();
                    return (tail_bytes > 0).then_some(Ok(CaptureEvent::Truncated { tail_bytes }));
                }
            }
        }
    }
}

fn record_event(record: &CaptureRecord) -> Option<CaptureEvent> {
    let device = record.device_index;
    let host_ns = record.host_recv_ns;
    match record.record_type {
        RECORD_TYPE_DEVICE_TABLE => Some(device_event(device, &record.payload)),
        RECORD_TYPE_FIRMWARE_FRAME => Some(frame_event(device, host_ns, &record.payload)),
        RECORD_TYPE_HOST_LOSS => Some(host_loss_event(device, host_ns, &record.payload)),
        _ => None,
    }
}

fn device_event(device: u16, payload: &[u8]) -> CaptureEvent {
    let mut offset = 0;
    let usb_path = read_string(payload, &mut offset);
    let product = read_string(payload, &mut offset);
    let serial = read_string(payload, &mut offset);
    CaptureEvent::Device {
        device,
        usb_path,
        product,
        serial,
    }
}

/// Read a `u16`-length-prefixed string, yielding an empty string when the payload runs out.
fn read_string(payload: &[u8], offset: &mut usize) -> String {
    let Some(len_bytes) = payload.get(*offset..*offset + 2) else {
        return String::new();
    };
    let len = usize::from(u16::from_le_bytes([len_bytes[0], len_bytes[1]]));
    let start = *offset + 2;
    let Some(bytes) = payload.get(start..start + len) else {
        return String::new();
    };
    *offset = start + len;
    String::from_utf8_lossy(bytes).into_owned()
}

fn frame_event(device: u16, host_ns: u64, payload: &[u8]) -> CaptureEvent {
    match decode_frame(payload) {
        Ok(frame) => match &frame.body {
            FrameBody::Opaque { reason, .. } => CaptureEvent::Opaque {
                device,
                host_ns,
                header: frame.header.clone(),
                reason: match reason {
                    OpaqueReason::UnknownFrameType => "unknown_frame_type",
                    OpaqueReason::UnsupportedVersion => "unsupported_version",
                }
                .to_string(),
            },
            _ => CaptureEvent::Frame {
                device,
                host_ns,
                frame,
            },
        },
        Err(error) => CaptureEvent::DecodeError {
            device,
            host_ns,
            reason: error.to_string(),
        },
    }
}

fn host_loss_event(device: u16, host_ns: u64, payload: &[u8]) -> CaptureEvent {
    if payload.len() < HOST_LOSS_PAYLOAD_LEN {
        return CaptureEvent::DecodeError {
            device,
            host_ns,
            reason: "host loss payload too short".to_string(),
        };
    }
    let counter = |index: usize| {
        let start = index * 8;
        u64::from_le_bytes(payload[start..start + 8].try_into().expect("8-byte slice"))
    };
    CaptureEvent::HostLoss {
        device,
        interval_start_ns: counter(0),
        host_ns,
        channel_drops: counter(1),
        resync_bytes: counter(2),
        usb_errors: counter(3),
    }
}
