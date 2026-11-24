//! CoreXY contour analysis, driven through `analyze` where the stage is wired in.

use foci_trace_analysis::contour::{
    ContourClass, MotorSample, PairedMotorSample, classify_path_shape, classify_phase, pair_groups,
    pair_samples, project_path_error,
};
use foci_trace_analysis::phase::PostDiscriminator;
use foci_trace_analysis::test_support::{
    CriticalFields, FRAME_TYPE_CRITICAL, FrameBuilder, critical,
};
use foci_trace_analysis::{AnalysisError, CaptureEvent, Config, CorexySelectors, analyze};
use foci_trace_proto::decode_frame;

const TICKS_PER_MS: u64 = 84_000;
const MS: u64 = 1_000_000;

fn selectors(plus: &str, minus: &str) -> Option<CorexySelectors> {
    Some(CorexySelectors {
        plus: plus.to_owned(),
        minus: minus.to_owned(),
    })
}

fn config(plus: &str, minus: &str) -> Config {
    Config {
        steady_after_s: 0.0,
        motion_gap_s: 0.05,
        motion_min_steps: 100,
        corexy: selectors(plus, minus),
        ..Config::default()
    }
}

fn device_event(device: u16, serial: &str) -> CaptureEvent {
    CaptureEvent::Device {
        device,
        usb_path: format!("usb{device}"),
        product: "FOCI".to_owned(),
        serial: serial.to_owned(),
    }
}

/// One critical frame: `(ms, step_position, actual position, tick offset in ms)`.
type Sample = (u64, i32, i32, u64);

fn motor_events(device: u16, samples: &[Sample]) -> Vec<CaptureEvent> {
    samples
        .iter()
        .enumerate()
        .map(|(sequence, &(ms, step, actual, tick_ms))| {
            let builder = FrameBuilder::new(22, FRAME_TYPE_CRITICAL)
                .source(1, 0)
                .sequence(sequence as u32)
                .boot_id(1)
                .ticks(tick_ms * TICKS_PER_MS)
                .payload(critical(&CriticalFields {
                    step_position: step,
                    tmc_position_actual: actual,
                    ..CriticalFields::default()
                }));
            CaptureEvent::Frame {
                device,
                host_ns: ms * MS,
                frame: decode_frame(&builder.build()).expect("builder output decodes"),
            }
        })
        .collect()
}

/// A 1 ms-spaced move of `count` samples stepping `step` per sample, actual trailing by `lag`.
fn ramp(count: u64, step: i32, lag: i32) -> Vec<Sample> {
    (0..count)
        .map(|i| (i, step * i as i32, step * i as i32 - lag, i))
        .collect()
}

fn pair_capture(plus: &[Sample], minus: &[Sample]) -> Vec<CaptureEvent> {
    let mut events = vec![device_event(0, "SN-PLUS"), device_event(1, "SN-MINUS")];
    events.extend(motor_events(0, plus));
    events.extend(motor_events(1, minus));
    events
}

fn sample(host_ns: u64, commanded: f64, actual: f64) -> MotorSample {
    MotorSample {
        host_ns,
        commanded,
        actual,
    }
}

fn pair(host_ns: u64, plus_commanded: f64, minus_commanded: f64) -> PairedMotorSample {
    PairedMotorSample {
        host_ns,
        plus: sample(host_ns, plus_commanded, 0.0),
        minus: sample(host_ns, minus_commanded, 0.0),
    }
}

#[test]
fn selector_matching_no_device_fails() {
    let events = pair_capture(&ramp(30, 10, 0), &ramp(30, 10, 0));
    let error = analyze(events, &config("SN-NOPE", "SN-MINUS")).unwrap_err();
    assert_eq!(error, AnalysisError::SelectorNoMatch("SN-NOPE".to_owned()));
}

#[test]
fn selector_matching_two_devices_fails() {
    let mut events = vec![device_event(0, "SN-DUP"), device_event(1, "SN-DUP")];
    events.extend(motor_events(0, &ramp(30, 10, 0)));
    events.extend(motor_events(1, &ramp(30, 10, 0)));
    let error = analyze(events, &config("SN-DUP", "dev1")).unwrap_err();
    assert_eq!(error, AnalysisError::SelectorAmbiguous("SN-DUP".to_owned()));
}

#[test]
fn device_index_selector_names_one_device() {
    let events = pair_capture(&ramp(30, 10, 0), &ramp(30, 10, 0));
    let report = analyze(events, &config("dev0", "dev1")).expect("analysis succeeds");
    assert_eq!(report.contour_segments.len(), 1);
    assert_eq!(report.corexy, selectors("dev0", "dev1"));
}

#[test]
fn analyze_without_selectors_has_no_contour() {
    let events = pair_capture(&ramp(30, 10, 0), &ramp(30, 10, 0));
    let report = analyze(events, &Config::default()).expect("analysis succeeds");
    assert!(report.contour_segments.is_empty());
    assert_eq!(report.corexy, None);
}

#[test]
fn pairing_respects_tolerance_ns() {
    let plus = [sample(1_000, 0.0, 0.0)];
    let minus = [sample(1_500, 0.0, 0.0)];
    assert_eq!(pair_samples(&plus, &minus, 500).len(), 1);
    assert!(pair_samples(&plus, &minus, 499).is_empty());
}

#[test]
fn pairing_midpoint_floors_and_uses_each_minus_once() {
    let plus = [sample(10, 0.0, 0.0), sample(11, 0.0, 0.0)];
    let minus = [sample(11, 0.0, 0.0)];
    let pairs = pair_samples(&plus, &minus, 5);
    assert_eq!(pairs.len(), 1);
    assert_eq!(pairs[0].host_ns, 10);
}

#[test]
fn pairing_handles_timestamps_beyond_i64_range() {
    for base in [i64::MAX as u64 / 2 + 7, i64::MAX as u64 + 10, u64::MAX - 5] {
        let plus = [sample(base, 0.0, 0.0)];
        let minus = [sample(base + 3, 0.0, 0.0)];
        let pairs = pair_samples(&plus, &minus, 5);
        assert_eq!(pairs.len(), 1);
        assert_eq!(pairs[0].host_ns, base + 1);
    }
    let plus = [sample(u64::MAX, 0.0, 0.0)];
    let minus = [sample(u64::MAX - 1, 0.0, 0.0)];
    assert_eq!(pair_samples(&plus, &minus, 5)[0].host_ns, u64::MAX - 1);
    let far = [sample(0, 0.0, 0.0)];
    assert!(pair_samples(&plus, &far, u64::MAX - 1).is_empty());
}

#[test]
fn pair_groups_split_on_gaps_above_i64_range() {
    let base = i64::MAX as u64 + 1_000;
    let mut pairs: Vec<PairedMotorSample> = (0..4)
        .map(|i| pair(base + i * 10, i as f64 * 100.0, 0.0))
        .collect();
    pairs.extend((0..4).map(|i| pair(u64::MAX - 100 + i * 10, i as f64 * 100.0, 0.0)));
    assert_eq!(pair_groups(&pairs, 100, 100.0).len(), 2);
}

#[test]
fn projection_of_pure_x_move_has_zero_cross_error() {
    let (along, cross) = project_path_error((0.0, 0.0), (100.0, 0.0), (50.0, 0.0), (47.0, 0.0));
    assert_eq!((along, cross), (3.0, 0.0));
    assert_eq!(
        project_path_error((1.0, 1.0), (1.0, 1.0), (5.0, 0.0), (0.0, 0.0)),
        (0.0, 0.0)
    );
}

#[test]
fn classification_boundaries_for_along_and_cross_rms() {
    assert_eq!(classify_path_shape(4.0, 1.0), ContourClass::AlongPathLag);
    assert_eq!(classify_path_shape(4.0, 1.5), ContourClass::Mixed);
    assert_eq!(
        classify_path_shape(4.0, 2.0),
        ContourClass::CrossPathContour
    );
    assert_eq!(
        classify_path_shape(0.0, 0.1),
        ContourClass::CrossPathContour
    );
    assert_eq!(classify_path_shape(0.0, 0.0), ContourClass::Mixed);
}

#[test]
fn phase_classification_applies_gap_and_post_move_caveats() {
    let settling = Some(PostDiscriminator::SettlingPossible);
    let active = Some(PostDiscriminator::LoopActive);
    assert_eq!(
        classify_phase(4.0, 1.0, true, active),
        ContourClass::Inconclusive
    );
    assert_eq!(
        classify_phase(4.0, 1.0, false, active),
        ContourClass::EndpointLoopActive
    );
    assert_eq!(
        classify_phase(4.0, 1.0, false, settling),
        ContourClass::AlongPathLag
    );
    assert_eq!(
        classify_phase(4.0, 1.5, false, settling),
        ContourClass::PassiveSettlingPlausible
    );
    assert_eq!(classify_phase(4.0, 1.5, false, None), ContourClass::Mixed);
}

#[test]
fn pair_group_split_on_gap() {
    let moving = |start: u64| -> Vec<PairedMotorSample> {
        (0..4)
            .map(|i| pair(start + i * 10, 100.0 * i as f64, 100.0 * i as f64))
            .collect()
    };
    let mut pairs = moving(0);
    pairs.extend(moving(1_000));
    assert_eq!(pair_groups(&pairs, 100, 100.0).len(), 2);
    assert_eq!(pair_groups(&pairs, 10_000, 100.0).len(), 1);
}

#[test]
fn pair_group_needs_travel_and_two_samples() {
    let short: Vec<PairedMotorSample> = (0..4).map(|i| pair(i * 10, i as f64, i as f64)).collect();
    assert!(pair_groups(&short, 100, 100.0).is_empty());
    assert!(pair_groups(&short[..1], 100, 0.0).is_empty());
    assert_eq!(pair_groups(&short, 100, 1.0).len(), 1);
}

#[test]
fn identical_motors_with_lag_report_along_path_error() {
    let events = pair_capture(&ramp(30, 10, 3), &ramp(30, 10, 3));
    let report = analyze(events, &config("SN-PLUS", "SN-MINUS")).expect("analysis succeeds");
    let segment = &report.contour_segments[0];
    assert_eq!(segment.samples, 30);
    assert_eq!(segment.delta_x, 290.0);
    assert_eq!(segment.delta_y, 0.0);
    assert!((segment.along_rms - 3.0).abs() < 1e-9);
    assert!(segment.cross_rms.abs() < 1e-9);
    assert_eq!(segment.path_classification, ContourClass::AlongPathLag);
    assert_eq!(segment.max_pair_delta_ms, 0.0);
    assert!(!segment.position_trace_gap);
}

#[test]
fn contour_segment_flags_trace_gap_from_overlapping_segments() {
    // A 10 ms tick gap mid-move on the plus motor exceeds the 5 ms critical-gap threshold.
    let mut plus = ramp(30, 10, 3);
    for sample in plus.iter_mut().skip(15) {
        sample.3 += 10;
    }
    let events = pair_capture(&plus, &ramp(30, 10, 3));
    let report = analyze(events, &config("SN-PLUS", "SN-MINUS")).expect("analysis succeeds");
    let segment = &report.contour_segments[0];
    assert!(segment.position_trace_gap);
    assert_eq!(segment.classification, ContourClass::Inconclusive);
    assert_eq!(segment.path_classification, ContourClass::AlongPathLag);
}
