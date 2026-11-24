//! Per-segment metrics observed through `analyze`.

use foci_trace_analysis::test_support::{
    ControlDetailFields, CriticalFields, CurrentPathFields, FRAME_TYPE_CONTROL_DETAIL,
    FRAME_TYPE_CRITICAL, FRAME_TYPE_CURRENT_PATH, FrameBuilder, control_detail, critical,
    current_path,
};
use foci_trace_analysis::{CaptureEvent, Config, SegmentReport, analyze};
use foci_trace_proto::decode_frame;

const PROTOCOL: u8 = 20;
/// Ticks per critical sample; 0.001 s at the default 84 MHz clock is 84_000.
const TICKS_PER_SAMPLE: u64 = 1_000;

fn config() -> Config {
    Config {
        motion_gap_s: 0.001,
        motion_min_steps: 1000,
        ..Config::default()
    }
}

fn event(arrival: u64, builder: &FrameBuilder) -> CaptureEvent {
    CaptureEvent::Frame {
        device: 0,
        host_ns: arrival,
        frame: decode_frame(&builder.build()).expect("builder output decodes"),
    }
}

fn frame(frame_type: u8, arrival: u64, ticks: u64, payload: Vec<u8>) -> CaptureEvent {
    let builder = FrameBuilder::new(PROTOCOL, frame_type)
        .source(1, 0)
        .sequence(arrival as u32)
        .boot_id(1)
        .ticks(ticks)
        .payload(payload);
    event(arrival, &builder)
}

/// Five samples stepping 500 apiece; `fields(i)` adjusts the i-th sample.
fn stroke(fields: impl Fn(usize) -> CriticalFields) -> Vec<CaptureEvent> {
    (0..5)
        .map(|i| {
            let payload = critical(&CriticalFields {
                step_position: i as i32 * 500,
                tmc_position_actual: i as i32 * 1000,
                ..fields(i)
            });
            frame(
                FRAME_TYPE_CRITICAL,
                i as u64,
                i as u64 * TICKS_PER_SAMPLE,
                payload,
            )
        })
        .collect()
}

fn only_segment(events: Vec<CaptureEvent>) -> SegmentReport {
    let report = analyze(events, &config()).expect("analysis succeeds");
    let mut segments = report.devices.into_iter().next().unwrap().motion_segments;
    assert_eq!(segments.len(), 1);
    segments.remove(0)
}

/// Torque pair register: actual in the low half, target in the high half.
fn torque(actual: i16, target: i16) -> u32 {
    u32::from(actual as u16) | (u32::from(target as u16) << 16)
}

#[test]
fn linear_segment_without_side_streams_has_a_clean_summary() {
    let segment = only_segment(stroke(|_| CriticalFields::default()));
    assert!(segment.fitted_error_rms_steps < 1e-9);
    assert_eq!(segment.critical_max_gap_s, 1_000.0 / 84_000_000.0);
    assert_eq!(segment.control_detail_max_gap_s, None);
    assert_eq!(segment.current_path_max_gap_s, None);
    assert!(!segment.trace_gap_suspect);
    assert_eq!(segment.torque_command_range, None);
    assert_eq!(segment.foc_iq_range, None);
    assert_eq!(segment.current_authority, None);
    assert_eq!(segment.accel_feedforward_offset_range, (0, 0));
}

#[test]
fn feedforward_ranges_and_flag_union_cover_every_sample() {
    let segment = only_segment(stroke(|i| CriticalFields {
        cached_accel_torque_offset: [5, -3, 0, 9, 2][i],
        accel_feedforward_gain_permille: 500 + i as u16,
        accel_feedforward_flags: if i == 1 {
            0b01
        } else if i == 3 {
            0b10
        } else {
            0
        },
        ..CriticalFields::default()
    }));
    assert_eq!(segment.accel_feedforward_offset_range, (-3, 9));
    assert_eq!(segment.accel_feedforward_gain_range, (500, 504));
    assert_eq!(segment.accel_feedforward_flags, 0b11);
}

#[test]
fn voltage_limit_falls_back_to_max_abs_uq_without_control_detail() {
    let segment = only_segment(stroke(|i| CriticalFields {
        interim_foc_uq_ud_limited: u32::from([-1000i16, 400, 990, 1000, 0][i] as u16) << 16,
        ..CriticalFields::default()
    }));
    assert_eq!(segment.uq_limited_range, (-1000, 1000));
    // Limit falls back to 1000, rail at 980: samples -1000, 990 and 1000.
    assert_eq!(segment.voltage_rail_samples, 3);
}

#[test]
fn control_detail_and_current_path_feed_command_saturation_and_authority() {
    let mut events = stroke(|i| CriticalFields {
        interim_pid_torque_target_actual: torque(450, 900 * if i == 4 { -1 } else { 1 }),
        ..CriticalFields::default()
    });
    let detail = control_detail(&ControlDetailFields {
        interim_pidout_target_torque: 1000,
        pid_torque_flux_limits: 1000 | (1000 << 16),
        pidout_uq_ud_limits: 2000,
        ..ControlDetailFields::default()
    });
    events.push(frame(
        FRAME_TYPE_CONTROL_DETAIL,
        10,
        2 * TICKS_PER_SAMPLE,
        detail,
    ));
    events.push(frame(
        FRAME_TYPE_CURRENT_PATH,
        11,
        TICKS_PER_SAMPLE,
        current_path(&CurrentPathFields {
            interim_foc_iq_id: 300 << 16,
            interim_adc_i1_i0: 2048,
            ..CurrentPathFields::default()
        }),
    ));
    let segment = only_segment(events);
    assert_eq!(segment.control_detail_samples, 1);
    assert_eq!(segment.torque_command_range, Some((1000, 1000)));
    assert_eq!(segment.torque_command_saturated_samples, 1);
    assert_eq!(segment.actual_to_command_abs_median, Some(0.45));
    assert_eq!(segment.foc_iq_range, Some((300, 300)));
    assert_eq!(segment.adc_i0_raw_range, Some((2048, 2048)));
    let authority = segment.current_authority.expect("near-limit samples");
    assert_eq!(authority.near_limit_samples, 5);
    assert_eq!(authority.near_limit_sample_coverage, 1.0);
    assert_eq!(authority.sign_agreement_samples, 4);
    assert_eq!(authority.iq_to_actual_abs_median, Some(0.667));
    assert_eq!(authority.adc_i0_delta_range, Some((0, 0)));
}

#[test]
fn control_detail_gap_below_threshold_is_not_suspect() {
    let mut events = stroke(|_| CriticalFields::default());
    for (arrival, ticks) in [(10, 0), (11, 4 * TICKS_PER_SAMPLE)] {
        events.push(frame(
            FRAME_TYPE_CONTROL_DETAIL,
            arrival,
            ticks,
            control_detail(&ControlDetailFields::default()),
        ));
    }
    let segment = only_segment(events);
    // 4000 ticks is 0.0000476 s: below the 20 ms threshold.
    assert_eq!(
        segment.control_detail_max_gap_s,
        Some(4_000.0 / 84_000_000.0)
    );
    assert!(!segment.trace_gap_suspect);
}
