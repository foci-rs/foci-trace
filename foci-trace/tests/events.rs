//! Tests for the capture-record to analysis-event adapter.

use foci_trace::events::capture_events;
use foci_trace_analysis::CaptureEvent;
use foci_trace_capture::{CaptureClock, CaptureReader, CaptureWriter, HostLoss};
use foci_trace_proto::FrameBody;

const DEVICE_PATH: &str = "/dev/bus/usb/001/002";

fn new_writer(buf: &mut Vec<u8>) -> CaptureWriter<&mut Vec<u8>> {
    let clock = CaptureClock::new().expect("create clock");
    CaptureWriter::new(buf, &clock).expect("write header")
}

fn write_device(writer: &mut CaptureWriter<&mut Vec<u8>>, device: u16) {
    writer
        .write_device_table(device, 100, DEVICE_PATH, "TestDevice", "ABC123", &[0x01])
        .expect("write device");
}

/// Build a protocol 25 frame of `frame_type` carrying `payload`.
fn build_frame(frame_type: u8, payload: &[u8]) -> Vec<u8> {
    let mut frame = Vec::new();
    frame.extend_from_slice(b"FTRC");
    frame.push(25);
    frame.push(32);
    frame.push(frame_type);
    frame.push(0);
    frame.extend_from_slice(&(payload.len() as u16).to_le_bytes());
    frame.push(1);
    frame.push(0);
    frame.extend_from_slice(&100u32.to_le_bytes());
    frame.extend_from_slice(&123_456u64.to_le_bytes());
    frame.extend_from_slice(&1u32.to_le_bytes());
    frame.extend_from_slice(&[0u8; 4]);
    frame.extend_from_slice(payload);
    frame
}

fn events_of(buf: &[u8]) -> Vec<CaptureEvent> {
    let reader = CaptureReader::new(buf).expect("open capture");
    capture_events(reader)
        .collect::<Result<Vec<_>, _>>()
        .expect("read events")
}

#[test]
fn device_table_frame_and_host_loss_become_events() {
    let mut buf = Vec::new();
    {
        let mut writer = new_writer(&mut buf);
        write_device(&mut writer, 0);
        writer
            .write_firmware_frame(0, 200, &build_frame(1, &[0u8; 88]))
            .expect("write frame");
        let loss = HostLoss {
            channel_drops: 3,
            resync_bytes: 4,
            usb_errors: 5,
        };
        writer
            .write_host_loss(0, 150, 300, loss)
            .expect("write loss");
    }

    let events = events_of(&buf);

    assert_eq!(events.len(), 3);
    assert_eq!(
        events[0],
        CaptureEvent::Device {
            device: 0,
            usb_path: DEVICE_PATH.into(),
            product: "TestDevice".into(),
            serial: "ABC123".into(),
        }
    );
    match &events[1] {
        CaptureEvent::Frame {
            device,
            host_ns,
            frame,
        } => {
            assert_eq!((*device, *host_ns), (0, 200));
            assert!(matches!(frame.body, FrameBody::Critical(_)));
            assert_eq!(frame.header.timestamp_ticks, 123_456);
        }
        other => panic!("expected frame, got {other:?}"),
    }
    assert_eq!(
        events[2],
        CaptureEvent::HostLoss {
            device: 0,
            interval_start_ns: 150,
            host_ns: 300,
            channel_drops: 3,
            resync_bytes: 4,
            usb_errors: 5,
        }
    );
}

#[test]
fn unknown_frame_type_becomes_opaque() {
    let mut buf = Vec::new();
    {
        let mut writer = new_writer(&mut buf);
        writer
            .write_firmware_frame(2, 500, &build_frame(0xFF, &[0xAA, 0xBB]))
            .expect("write frame");
    }

    let events = events_of(&buf);

    assert_eq!(events.len(), 1);
    match &events[0] {
        CaptureEvent::Opaque {
            device,
            host_ns,
            header,
            reason,
        } => {
            assert_eq!((*device, *host_ns), (2, 500));
            assert_eq!(header.frame_type, 0xFF);
            assert_eq!(reason, "unknown_frame_type");
        }
        other => panic!("expected opaque, got {other:?}"),
    }
}

#[test]
fn malformed_frame_becomes_decode_error_with_device() {
    let mut buf = Vec::new();
    {
        let mut writer = new_writer(&mut buf);
        writer
            .write_firmware_frame(1, 700, &[0xAA, 0xBB, 0xCC, 0xDD])
            .expect("write frame");
    }

    let events = events_of(&buf);

    assert_eq!(events.len(), 1);
    match &events[0] {
        CaptureEvent::DecodeError {
            device,
            host_ns,
            reason,
        } => {
            assert_eq!((*device, *host_ns), (1, 700));
            assert!(!reason.is_empty());
        }
        other => panic!("expected decode error, got {other:?}"),
    }
}

#[test]
fn truncated_tail_becomes_truncated_event() {
    let mut buf = Vec::new();
    {
        let mut writer = new_writer(&mut buf);
        write_device(&mut writer, 0);
        write_device(&mut writer, 1);
    }
    buf.truncate(buf.len() - 10);

    let events = events_of(&buf);

    assert_eq!(events.len(), 2);
    assert!(matches!(events[0], CaptureEvent::Device { device: 0, .. }));
    assert!(matches!(events[1], CaptureEvent::Truncated { tail_bytes } if tail_bytes > 0));
}
