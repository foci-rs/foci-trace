//! Ingest behaviour observed through `analyze`.

use foci_trace_analysis::test_support::{
    CriticalFields, FLAG_DROP_GAP_BEFORE_THIS_FRAME, FRAME_TYPE_CRITICAL, FRAME_TYPE_EVENT,
    FRAME_TYPE_METADATA, FrameBuilder, MetadataFields, StatusFields, critical, event, metadata,
    status,
};
use foci_trace_analysis::{AnalysisError, CaptureEvent, Config, DeviceReport, analyze};
use foci_trace_proto::{FrameBody, OpaqueReason, decode_frame};

const PROTOCOL: u8 = 20;
const FRAME_TYPE_STATUS: u8 = 3;

fn frame_event(device: u16, builder: &FrameBuilder) -> CaptureEvent {
    CaptureEvent::Frame {
        device,
        host_ns: 0,
        frame: decode_frame(&builder.build()).expect("builder output decodes"),
    }
}

fn critical_frame(sequence: u32, boot_id: u32, ticks: u64) -> CaptureEvent {
    let builder = FrameBuilder::new(PROTOCOL, FRAME_TYPE_CRITICAL)
        .sequence(sequence)
        .boot_id(boot_id)
        .ticks(ticks)
        .payload(critical(&CriticalFields::default()));
    frame_event(0, &builder)
}

fn only_device(events: Vec<CaptureEvent>) -> DeviceReport {
    let report = analyze(events, &Config::default()).expect("analysis succeeds");
    assert_eq!(report.devices.len(), 1);
    report.devices.into_iter().next().unwrap()
}

#[test]
fn frame_counts_and_gaps_reach_the_report() {
    let device = only_device(vec![
        critical_frame(1, 7, 0),
        critical_frame(2, 7, 10),
        critical_frame(5, 7, 20),
    ]);
    assert_eq!(device.frame_counts[&FRAME_TYPE_CRITICAL], 3);
    assert_eq!(device.missing_frames, 2);
    assert_eq!(device.sequence_gaps[&2], 1);
    assert_eq!(device.critical_source_keys, [(1, 0)]);
}

#[test]
fn firmware_drop_flag_recorded_with_frame_type() {
    let builder = FrameBuilder::new(PROTOCOL, FRAME_TYPE_EVENT)
        .sequence(1)
        .ticks(50)
        .flags(FLAG_DROP_GAP_BEFORE_THIS_FRAME)
        .payload(event(&Default::default()));
    let ingested =
        foci_trace_analysis::ingest::ingest(vec![frame_event(0, &builder)], &Config::default())
            .unwrap();
    let trace = &ingested.devices[&0];
    let boundary = trace.boundaries[0];
    assert_eq!(boundary.frame_type, FRAME_TYPE_EVENT);
    assert_eq!(boundary.tick, 50);
    assert_eq!(
        boundary.kind,
        foci_trace_analysis::ingest::continuity::BoundaryKind::DropFlag
    );
    assert_eq!(trace.boots[0].event_drop_ticks, [50]);
}

#[test]
fn protocol_19_device_is_refused_by_name() {
    let builder =
        FrameBuilder::new(19, FRAME_TYPE_STATUS).payload(status(19, &StatusFields::default()));
    let frame = decode_frame(&builder.build()).unwrap();
    let event = CaptureEvent::Frame {
        device: 3,
        host_ns: 0,
        frame,
    };
    let error = analyze(vec![event], &Config::default()).unwrap_err();
    assert_eq!(
        error,
        AnalysisError::UnsupportedProtocol {
            device: 3,
            version: 19
        }
    );
}

#[test]
fn opaque_and_decode_error_both_count_as_decode_errors() {
    let header = decode_frame(&critical_header_bytes()).unwrap().header;
    let events = vec![
        CaptureEvent::Opaque {
            device: 0,
            host_ns: 0,
            header,
            reason: format!("{:?}", OpaqueReason::UnsupportedVersion),
        },
        CaptureEvent::DecodeError {
            device: 0,
            host_ns: 0,
            reason: "bad".into(),
        },
    ];
    assert_eq!(only_device(events).decode_errors, 2);
}

#[test]
fn opaque_unsupported_version_below_floor_refuses_the_device_by_name() {
    for version in [0, 19] {
        let mut header = decode_frame(&critical_header_bytes()).unwrap().header;
        header.protocol_version = version;
        let events = vec![
            critical_frame(1, 1, 10),
            CaptureEvent::Opaque {
                device: 1,
                host_ns: 0,
                header,
                reason: format!("{:?}", OpaqueReason::UnsupportedVersion),
            },
        ];
        let error = analyze(events, &Config::default()).unwrap_err();
        assert_eq!(
            error,
            AnalysisError::UnsupportedProtocol { device: 1, version }
        );
    }
}

/// The same header and reason as an `Opaque` event and as a `Frame` event with an opaque body.
fn opaque_event_pair(version: u8, reason: OpaqueReason) -> [CaptureEvent; 2] {
    let mut frame = decode_frame(&critical_header_bytes()).unwrap();
    frame.header.protocol_version = version;
    let reason_text = match reason {
        OpaqueReason::UnknownFrameType => "unknown_frame_type",
        OpaqueReason::UnsupportedVersion => "unsupported_version",
    }
    .to_string();
    frame.body = FrameBody::Opaque {
        reason,
        payload: Vec::new().into(),
    };
    [
        CaptureEvent::Opaque {
            device: 0,
            host_ns: 0,
            header: frame.header.clone(),
            reason: reason_text,
        },
        CaptureEvent::Frame {
            device: 0,
            host_ns: 0,
            frame,
        },
    ]
}

#[test]
fn opaque_frame_body_is_accounted_like_the_opaque_event() {
    for (version, reason) in [
        (PROTOCOL, OpaqueReason::UnknownFrameType),
        (PROTOCOL + 1, OpaqueReason::UnsupportedVersion),
    ] {
        let [as_event, as_frame] = opaque_event_pair(version, reason.clone());
        let by_event = only_device(vec![as_event]);
        let by_frame = only_device(vec![as_frame]);
        assert_eq!(by_frame.decode_errors, by_event.decode_errors, "{reason:?}");
        assert_eq!(by_frame.frame_counts, by_event.frame_counts, "{reason:?}");
    }
}

#[test]
fn opaque_frame_body_below_floor_refuses_the_device_by_name() {
    let [_, as_frame] = opaque_event_pair(19, OpaqueReason::UnknownFrameType);
    let error = analyze(vec![as_frame], &Config::default()).unwrap_err();
    assert_eq!(
        error,
        AnalysisError::UnsupportedProtocol {
            device: 0,
            version: 19
        }
    );
}

fn critical_header_bytes() -> Vec<u8> {
    FrameBuilder::new(PROTOCOL, FRAME_TYPE_CRITICAL)
        .payload(critical(&CriticalFields::default()))
        .build()
}

#[test]
fn missing_metadata_uses_default_clock_and_marks_it() {
    let device = only_device(vec![critical_frame(1, 1, 0)]);
    assert_eq!(device.clock_hz, 84_000_000);
    assert!(device.clock_defaulted);
}

#[test]
fn metadata_sets_the_clock_and_labels() {
    let fields = MetadataFields {
        clock_freq: 168_000_000,
        serial: "SN-1".into(),
        ..MetadataFields::default()
    };
    let builder = FrameBuilder::new(PROTOCOL, FRAME_TYPE_METADATA).payload(metadata(&fields));
    let device = only_device(vec![frame_event(0, &builder)]);
    assert_eq!(device.clock_hz, 168_000_000);
    assert!(!device.clock_defaulted);
    assert_eq!(device.metadata_serial, "SN-1");
}

#[test]
fn timestamps_going_backwards_stay_in_their_boot() {
    let events = vec![
        critical_frame(1, 1, 1000),
        critical_frame(2, 1, 500),
        critical_frame(3, 2, 10),
    ];
    let ingested = foci_trace_analysis::ingest::ingest(events, &Config::default()).unwrap();
    let boots = &ingested.devices[&0].boots;
    assert_eq!(boots.len(), 2);
    assert_eq!(boots[0].critical.len(), 2);
    assert_eq!(boots[1].critical.len(), 1);
    assert_eq!(boots[1].critical[0].timestamp_ticks, 10);
}

#[test]
fn host_loss_totals_sum_per_device() {
    let loss = |channel_drops| CaptureEvent::HostLoss {
        device: 0,
        interval_start_ns: 0,
        host_ns: 1,
        channel_drops,
        resync_bytes: 4,
        usb_errors: 5,
    };
    let device = only_device(vec![loss(1), loss(2)]);
    assert_eq!(device.host_loss.channel_drops, 3);
    assert_eq!(device.host_loss.resync_bytes, 8);
}

#[test]
fn critical_and_status_observations_keep_the_tracking_lag_fields() {
    let critical_builder = FrameBuilder::new(22, FRAME_TYPE_CRITICAL)
        .sequence(1)
        .boot_id(3)
        .ticks(10)
        .payload(critical(&CriticalFields {
            position_error: -42,
            sample_flags: 1,
            ..CriticalFields::default()
        }));
    let status_builder = FrameBuilder::new(22, FRAME_TYPE_STATUS)
        .source(0, 255)
        .sequence(2)
        .boot_id(3)
        .ticks(20)
        .payload(status(
            22,
            &StatusFields {
                trace_deadline_pressure_count: 5,
                max_spi_sample_cycles: 90_000,
                ..StatusFields::default()
            },
        ));
    let ingested = foci_trace_analysis::ingest::ingest(
        vec![
            frame_event(0, &critical_builder),
            frame_event(0, &status_builder),
        ],
        &Config::default(),
    )
    .unwrap();
    let boot = &ingested.devices[&0].boots[0];
    assert_eq!(boot.critical[0].position_error, -42);
    assert_eq!(boot.critical[0].sample_flags, 1);
    assert_eq!(boot.status[0].trace_deadline_pressure_count, Some(5));
    assert_eq!(boot.status[0].max_spi_sample_cycles, Some(90_000));
    assert_eq!(ingested.protocol_versions_seen, [22]);
}
