//! Validation of the test-support frame builders against the decoder and the firmware layouts.

use foci_trace_analysis::test_support::{
    ControlDetailFields, ControlStateFields, CriticalFields, CurrentPathFields, EventFields,
    FLAG_DROP_GAP_BEFORE_THIS_FRAME, FRAME_TYPE_CONTROL_DETAIL, FRAME_TYPE_CONTROL_STATE,
    FRAME_TYPE_CRITICAL, FRAME_TYPE_CURRENT_PATH, FRAME_TYPE_EVENT, FRAME_TYPE_METADATA,
    FRAME_TYPE_STATUS, FrameBuilder, MetadataFields, MetadataSourceFields, SOURCE_INDEX_NA,
    SOURCE_KIND_BOARD, SOURCE_KIND_FOCI, StatusFields, control_detail, control_state, critical,
    current_path, event, metadata, status,
};
use foci_trace_proto::{FrameBody, Metadata, decode_frame};

const PROTOCOLS: std::ops::RangeInclusive<u8> = 20..=25;

fn sample_critical() -> CriticalFields {
    CriticalFields {
        step_position: -1,
        tmc_position_actual: 2,
        position_error: -3,
        target_velocity: 4,
        pid_velocity_actual: -5,
        cached_pid_velocity_offset: 6,
        velocity_error: -7,
        enable_and_direction: 0x81,
        sample_flags: 0x02,
        timer_queue_depth: 9,
        step_timer_jitter: 10,
        min_deadline_slack: -11,
        last_served_step_tick: 12,
        last_klipper_command_service_tick: 13,
        missed_or_deferred_step_counter: 14,
        interim_pidin_target_torque: -15,
        interim_pid_torque_target_actual: 16,
        interim_foc_uq_ud: 17,
        interim_foc_uq_ud_limited: 18,
        cached_accel_torque_offset: -19,
        accel_feedforward_gain_permille: 2000,
        accel_feedforward_flags: 0x03,
        cached_velocity_clamped: true,
        cached_velocity_transient_offset: -21,
    }
}

fn sample_status() -> StatusFields {
    StatusFields {
        status_flags: 1,
        status_interrupt_count: 2,
        clipping_flags: 3,
        spi_error_count: 4,
        watchdog_or_step_overrun_count: 5,
        klipper_rx_queue_depth: 6,
        usb_trace_queue_high_water: 7,
        dropped_motion_sample_count: 8,
        dropped_event_log_count: 9,
        endpoint_not_ready_count: 10,
        suppressed_status_change_count: 11,
        trace_deadline_pressure_count: 12,
        max_spi_sample_cycles: 99_999,
    }
}

fn sample_metadata() -> MetadataFields {
    MetadataFields {
        feature_revision: 3,
        skipped_sample_counter_count: 2,
        clock_freq: 168_000_000,
        critical_hz: 1000,
        control_detail_hz: 500,
        status_hz: 10,
        pre_configuration_elapsed_ms: 40,
        pre_configuration_skipped_critical: 1,
        pre_configuration_skipped_control_detail: 2,
        pre_configuration_skipped_status: 3,
        firmware_id: "foci-test".into(),
        product: "FOCI Ouroboros".into(),
        serial: "SN-42".into(),
        sources: vec![
            MetadataSourceFields {
                source_kind: SOURCE_KIND_BOARD,
                source_index: SOURCE_INDEX_NA,
                label: "board".into(),
            },
            MetadataSourceFields {
                source_kind: SOURCE_KIND_FOCI,
                source_index: 1,
                label: "channel1".into(),
            },
        ],
    }
}

fn envelope(version: u8, frame_type: u8, payload: Vec<u8>) -> Vec<u8> {
    FrameBuilder::new(version, frame_type)
        .source(SOURCE_KIND_FOCI, 1)
        .sequence(0x0102_0304)
        .ticks(0x1112_1314_1516_1718)
        .boot_id(0x2122_2324)
        .flags(FLAG_DROP_GAP_BEFORE_THIS_FRAME)
        .payload(payload)
        .build()
}

#[test]
fn built_frames_round_trip_through_decode_frame() {
    for version in PROTOCOLS {
        let c = sample_critical();
        let frame = decode_frame(&envelope(version, FRAME_TYPE_CRITICAL, critical(&c))).unwrap();
        assert_eq!(frame.header.protocol_version, version);
        assert_eq!(frame.header.source_kind, SOURCE_KIND_FOCI);
        assert_eq!(frame.header.source_index, 1);
        assert_eq!(frame.header.sequence, 0x0102_0304);
        assert_eq!(frame.header.timestamp_ticks, 0x1112_1314_1516_1718);
        assert_eq!(frame.header.boot_id, 0x2122_2324);
        assert_eq!(frame.header.flags, FLAG_DROP_GAP_BEFORE_THIS_FRAME);
        let FrameBody::Critical(d) = frame.body else {
            panic!("critical expected")
        };
        assert_eq!(d.step_position, c.step_position);
        assert_eq!(d.tmc_position_actual, c.tmc_position_actual);
        assert_eq!(d.position_error, c.position_error);
        assert_eq!(d.target_velocity, c.target_velocity);
        assert_eq!(d.pid_velocity_actual, c.pid_velocity_actual);
        assert_eq!(d.cached_pid_velocity_offset, c.cached_pid_velocity_offset);
        assert_eq!(d.velocity_error, c.velocity_error);
        assert_eq!(d.enable_and_direction, c.enable_and_direction);
        assert_eq!(d.sample_flags, c.sample_flags);
        assert_eq!(d.timer_queue_depth, c.timer_queue_depth);
        assert_eq!(d.step_timer_jitter, c.step_timer_jitter);
        assert_eq!(d.min_deadline_slack, c.min_deadline_slack);
        assert_eq!(d.last_served_step_tick, c.last_served_step_tick);
        assert_eq!(
            d.last_klipper_command_service_tick,
            c.last_klipper_command_service_tick
        );
        assert_eq!(
            d.missed_or_deferred_step_counter,
            c.missed_or_deferred_step_counter
        );
        assert_eq!(
            d.interim_pidin_target_torque,
            Some(c.interim_pidin_target_torque)
        );
        assert_eq!(
            d.interim_pid_torque_target_actual,
            Some(c.interim_pid_torque_target_actual)
        );
        assert_eq!(d.interim_foc_uq_ud, c.interim_foc_uq_ud);
        assert_eq!(d.interim_foc_uq_ud_limited, c.interim_foc_uq_ud_limited);
        assert_eq!(d.cached_accel_torque_offset, c.cached_accel_torque_offset);
        assert_eq!(
            d.accel_feedforward_gain_permille,
            c.accel_feedforward_gain_permille
        );
        assert_eq!(d.accel_feedforward_flags, c.accel_feedforward_flags);
        assert!(d.cached_velocity_clamped);
        assert_eq!(
            d.cached_velocity_transient_offset,
            c.cached_velocity_transient_offset
        );

        let cd = ControlDetailFields {
            interim_pidout_target_torque: 1,
            interim_pidout_target_flux: 2,
            interim_pidin_target_velocity: -3,
            interim_pidout_target_velocity: -4,
            pidout_uq_ud_limits: 5,
            pid_torque_flux_limits: 6,
            pid_velocity_limit: 7,
        };
        let frame = decode_frame(&envelope(
            version,
            FRAME_TYPE_CONTROL_DETAIL,
            control_detail(&cd),
        ))
        .unwrap();
        let FrameBody::ControlDetail(d) = frame.body else {
            panic!("control detail expected")
        };
        assert_eq!(d.interim_pidout_target_torque, 1);
        assert_eq!(d.interim_pidout_target_flux, 2);
        assert_eq!(d.interim_pidin_target_velocity, -3);
        assert_eq!(d.interim_pidout_target_velocity, -4);
        assert_eq!(d.pidout_uq_ud_limits, 5);
        assert_eq!(d.pid_torque_flux_limits, 6);
        assert_eq!(d.pid_velocity_limit, 7);

        let cp = CurrentPathFields {
            sample_flags: 2,
            interim_foc_iq_id: 20,
            interim_foc_iwy_iux: 21,
            interim_adc_i1_i0: 22,
        };
        let frame = decode_frame(&envelope(
            version,
            FRAME_TYPE_CURRENT_PATH,
            current_path(&cp),
        ))
        .unwrap();
        let FrameBody::CurrentPath(d) = frame.body else {
            panic!("current path expected")
        };
        assert_eq!(
            (
                d.sample_flags,
                d.interim_foc_iq_id,
                d.interim_foc_iwy_iux,
                d.interim_adc_i1_i0
            ),
            (2, 20, 21, 22)
        );

        let s = sample_status();
        let frame =
            decode_frame(&envelope(version, FRAME_TYPE_STATUS, status(version, &s))).unwrap();
        let FrameBody::Status(d) = frame.body else {
            panic!("status expected")
        };
        assert_eq!(d.status_flags, s.status_flags);
        assert_eq!(d.status_interrupt_count, s.status_interrupt_count);
        assert_eq!(d.clipping_flags, s.clipping_flags);
        assert_eq!(d.spi_error_count, s.spi_error_count);
        assert_eq!(
            d.watchdog_or_step_overrun_count,
            s.watchdog_or_step_overrun_count
        );
        assert_eq!(d.klipper_rx_queue_depth, s.klipper_rx_queue_depth);
        assert_eq!(d.usb_trace_queue_high_water, s.usb_trace_queue_high_water);
        assert_eq!(d.dropped_motion_sample_count, s.dropped_motion_sample_count);
        assert_eq!(d.dropped_event_log_count, s.dropped_event_log_count);
        assert_eq!(d.endpoint_not_ready_count, s.endpoint_not_ready_count);
        assert_eq!(
            d.suppressed_status_change_count,
            s.suppressed_status_change_count
        );
        let budget = version >= 22;
        assert_eq!(d.trace_deadline_pressure_count, budget.then_some(12));
        assert_eq!(d.max_spi_sample_cycles, budget.then_some(99_999));

        let e = EventFields {
            level: 1,
            subsystem_id: 2,
            event_id: 12,
            arg_count: 3,
            args: [1, -2, 3, 0],
        };
        let frame = decode_frame(&envelope(version, FRAME_TYPE_EVENT, event(&e))).unwrap();
        let FrameBody::Event(d) = frame.body else {
            panic!("event expected")
        };
        assert_eq!(
            (d.level, d.subsystem_id, d.event_id, d.arg_count),
            (1, 2, 12, 3)
        );
        assert_eq!(d.args, [1, -2, 3, 0]);

        let m = sample_metadata();
        let frame = decode_frame(&envelope(version, FRAME_TYPE_METADATA, metadata(&m))).unwrap();
        let FrameBody::Metadata(Metadata::Supported(d)) = frame.body else {
            panic!("supported metadata expected")
        };
        assert_eq!(d.payload_schema, 1);
        assert_eq!(d.feature_revision, m.feature_revision);
        assert_eq!(d.source_count, 2);
        assert_eq!(
            d.skipped_sample_counter_count,
            m.skipped_sample_counter_count
        );
        assert_eq!(d.clock_freq, m.clock_freq);
        assert_eq!(d.critical_hz, m.critical_hz);
        assert_eq!(d.control_detail_hz, m.control_detail_hz);
        assert_eq!(d.status_hz, m.status_hz);
        assert_eq!(
            d.pre_configuration_elapsed_ms,
            m.pre_configuration_elapsed_ms
        );
        assert_eq!(d.pre_configuration_skipped_critical, 1);
        assert_eq!(d.pre_configuration_skipped_control_detail, 2);
        assert_eq!(d.pre_configuration_skipped_status, 3);
        assert_eq!(
            (d.firmware_id.as_str(), d.product.as_str()),
            ("foci-test", "FOCI Ouroboros")
        );
        assert_eq!(d.serial, "SN-42");
        let sources: Vec<_> = d
            .sources
            .iter()
            .map(|s| (s.source_kind, s.source_index, s.label.as_str()))
            .collect();
        assert_eq!(sources, [(0, 255, "board"), (1, 1, "channel1")]);

        let cs = ControlStateFields {
            change_sequence: 1,
            applied_tick: 2,
            applied_request: 3,
            encoder_counts_per_rev: 4,
            pwm_frequency_hz: 5,
            velocity_meter: 6,
            velocity_filter_hz: 7,
            torque_filter_hz: 8,
            position_filter_hz: 9,
            flux_filter_hz: 10,
            velocity_p: -11,
            velocity_i: 12,
            position_p: -13,
            position_i: 14,
            torque_p: -15,
            torque_i: 16,
            flux_p: -17,
            flux_i: 18,
            velocity_ff_enable: true,
            velocity_ff_permille: 19,
            accel_ff_enable: true,
            accel_ff_gain: 20,
            decel_ff_gain: 21,
            run_current: 22,
            voltage_limit: 23,
        };
        let frame = decode_frame(&envelope(
            version,
            FRAME_TYPE_CONTROL_STATE,
            control_state(&cs),
        ))
        .unwrap();
        let FrameBody::ControlState(d) = frame.body else {
            panic!("control state expected")
        };
        assert_eq!(
            (d.change_sequence, d.applied_tick, d.applied_request),
            (1, 2, 3)
        );
        assert_eq!(
            (
                d.encoder_counts_per_rev,
                d.pwm_frequency_hz,
                d.velocity_meter
            ),
            (4, 5, 6)
        );
        assert_eq!(
            (
                d.velocity_filter_hz,
                d.torque_filter_hz,
                d.position_filter_hz,
                d.flux_filter_hz
            ),
            (7, 8, 9, 10)
        );
        assert_eq!(
            [d.velocity_p, d.velocity_i, d.position_p, d.position_i],
            [-11, 12, -13, 14]
        );
        assert_eq!(
            [d.torque_p, d.torque_i, d.flux_p, d.flux_i],
            [-15, 16, -17, 18]
        );
        assert!(d.velocity_ff_enable && d.accel_ff_enable);
        assert_eq!(
            (d.velocity_ff_permille, d.accel_ff_gain, d.decel_ff_gain),
            (19, 20, 21)
        );
        assert_eq!((d.run_current, d.voltage_limit), (22, 23));
    }
}

/// Vectors derived from the byte assertions in `foci-firmware`'s `trace/stream.rs` tests
/// (`envelope_is_32_bytes`, `critical_payload_has_exact_offsets`,
/// `status_payload_appends_sampler_budget_fields`, `current_path_payload_has_exact_offsets`).
#[test]
fn builder_bytes_match_firmware_vectors() {
    let envelope_vector: [u8; 32] = [
        b'F', b'T', b'R', b'C', 25, 32, 1, 1, 84, 0, 1, 0, 0x04, 0x03, 0x02, 0x01, 0x18, 0x17,
        0x16, 0x15, 0x14, 0x13, 0x12, 0x11, 0x24, 0x23, 0x22, 0x21, 0, 0, 0, 0,
    ];
    let frame = FrameBuilder::new(25, FRAME_TYPE_CRITICAL)
        .source(SOURCE_KIND_FOCI, 0)
        .flags(FLAG_DROP_GAP_BEFORE_THIS_FRAME)
        .sequence(0x0102_0304)
        .ticks(0x1112_1314_1516_1718)
        .boot_id(0x2122_2324)
        .payload(vec![0; 84])
        .build();
    assert_eq!(&frame[..32], &envelope_vector);

    let critical_vector: [u8; 88] = [
        0xFF, 0xFF, 0xFF, 0xFF, 2, 0, 0, 0, 0xFD, 0xFF, 0xFF, 0xFF, 4, 0, 0, 0, 0xFB, 0xFF, 0xFF,
        0xFF, 6, 0, 0, 0, 0xF9, 0xFF, 0xFF, 0xFF, 0x81, 0x02, 9, 0, 10, 0, 0, 0, 0xF5, 0xFF, 0xFF,
        0xFF, 12, 0, 0, 0, 0, 0, 0, 0, 13, 0, 0, 0, 0, 0, 0, 0, 14, 0, 0, 0, 15, 0, 0, 0, 16, 0, 0,
        0, 17, 0, 0, 0, 18, 0, 0, 0, 0xED, 0xFF, 0xFF, 0xFF, 0xD0, 0x07, 0x03, 0, 0, 0, 0, 0,
    ];
    let fields = CriticalFields {
        step_position: -1,
        tmc_position_actual: 2,
        position_error: -3,
        target_velocity: 4,
        pid_velocity_actual: -5,
        cached_pid_velocity_offset: 6,
        velocity_error: -7,
        enable_and_direction: 0x81,
        sample_flags: 0x02,
        timer_queue_depth: 9,
        step_timer_jitter: 10,
        min_deadline_slack: -11,
        last_served_step_tick: 12,
        last_klipper_command_service_tick: 13,
        missed_or_deferred_step_counter: 14,
        interim_pidin_target_torque: 15,
        interim_pid_torque_target_actual: 16,
        interim_foc_uq_ud: 17,
        interim_foc_uq_ud_limited: 18,
        cached_accel_torque_offset: -19,
        accel_feedforward_gain_permille: 2000,
        accel_feedforward_flags: 0x03,
        cached_velocity_clamped: false,
        cached_velocity_transient_offset: 0,
    };
    assert_eq!(critical(&fields), critical_vector);

    let mut status_vector = [0u8; 48];
    status_vector[40..44].copy_from_slice(&7u32.to_le_bytes());
    status_vector[44..48].copy_from_slice(&99_999u32.to_le_bytes());
    let budget = StatusFields {
        trace_deadline_pressure_count: 7,
        max_spi_sample_cycles: 99_999,
        ..StatusFields::default()
    };
    assert_eq!(status(25, &budget), status_vector);

    let current_path_vector: [u8; 16] = [0x02, 0, 0, 0, 20, 0, 0, 0, 21, 0, 0, 0, 22, 0, 0, 0];
    let path = CurrentPathFields {
        sample_flags: 0x02,
        interim_foc_iq_id: 20,
        interim_foc_iwy_iux: 21,
        interim_adc_i1_i0: 22,
    };
    assert_eq!(current_path(&path), current_path_vector);
}
