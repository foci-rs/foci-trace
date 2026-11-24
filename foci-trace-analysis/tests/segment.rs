//! Motion segmentation, driven through ingest and `analyze`.

use foci_trace_analysis::ingest::ingest;
use foci_trace_analysis::segment::{MotionGroup, device_motion_groups, source_samples};
use foci_trace_analysis::test_support::{
    ControlDetailFields, CriticalFields, FRAME_TYPE_CONTROL_DETAIL, FRAME_TYPE_CRITICAL,
    FrameBuilder, control_detail, critical,
};
use foci_trace_analysis::{CaptureEvent, Config, DeviceReport, analyze};
use foci_trace_proto::decode_frame;

const PROTOCOL: u8 = 20;
const TICKS_PER_SAMPLE: u64 = 1_000;
/// 84_000 ticks at the default 84 MHz clock.
const GAP_S: f64 = 0.001;
const SOURCE_A: (u8, u8) = (1, 0);
const SOURCE_B: (u8, u8) = (1, 1);

/// `(source, boot id, ticks, step position)`.
type Sample = ((u8, u8), u32, u64, i32);

fn config() -> Config {
    Config {
        motion_gap_s: GAP_S,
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

fn critical_event(arrival: u64, sample: &Sample) -> CaptureEvent {
    let &(source, boot_id, ticks, step_position) = sample;
    let builder = FrameBuilder::new(PROTOCOL, FRAME_TYPE_CRITICAL)
        .source(source.0, source.1)
        .sequence(arrival as u32)
        .boot_id(boot_id)
        .ticks(ticks)
        .payload(critical(&CriticalFields {
            step_position,
            ..CriticalFields::default()
        }));
    event(arrival, &builder)
}

fn detail_event(arrival: u64, source: (u8, u8), ticks: u64) -> CaptureEvent {
    detail_event_on_boot(arrival, source, 1, ticks)
}

fn detail_event_on_boot(arrival: u64, source: (u8, u8), boot_id: u32, ticks: u64) -> CaptureEvent {
    let builder = FrameBuilder::new(PROTOCOL, FRAME_TYPE_CONTROL_DETAIL)
        .source(source.0, source.1)
        .sequence(arrival as u32)
        .boot_id(boot_id)
        .ticks(ticks)
        .payload(control_detail(&ControlDetailFields::default()));
    event(arrival, &builder)
}

/// Samples on one source and boot, one per [`TICKS_PER_SAMPLE`], at the given positions.
fn run(source: (u8, u8), boot_id: u32, positions: &[i32]) -> Vec<Sample> {
    positions
        .iter()
        .enumerate()
        .map(|(i, &position)| (source, boot_id, i as u64 * TICKS_PER_SAMPLE, position))
        .collect()
}

fn events_of(samples: &[Sample]) -> Vec<CaptureEvent> {
    samples
        .iter()
        .enumerate()
        .map(|(i, sample)| critical_event(i as u64, sample))
        .collect()
}

fn groups_of(samples: &[Sample]) -> Vec<MotionGroup> {
    let ingested = ingest(events_of(samples), &config()).expect("ingest");
    device_motion_groups(&ingested.devices[&0], &config())
}

fn only_device(events: Vec<CaptureEvent>) -> DeviceReport {
    let report = analyze(events, &config()).expect("analysis succeeds");
    report.devices.into_iter().next().expect("one device")
}

/// Positions of a stroke from 0 to 2000 in five steps, then at rest, with `idle` rest samples.
fn stroke(from: i32, idle: usize) -> Vec<i32> {
    let mut positions: Vec<i32> = (0..=4).map(|i| from + i * 500).collect();
    positions.extend(std::iter::repeat_n(from + 2000, idle));
    positions
}

#[test]
fn single_stroke_is_one_group() {
    let mut positions = vec![0];
    positions.extend(stroke(0, 2));
    let groups = groups_of(&run(SOURCE_A, 1, &positions));
    // Changes at sample indices 2..=5; the group opens one sample earlier.
    assert_eq!(groups.len(), 1);
    assert_eq!(groups[0].range, 1..6);
    assert_eq!(groups[0].source, SOURCE_A);
    assert_eq!(groups[0].next_start_tick, None);
}

#[test]
fn gap_above_threshold_splits_groups() {
    let mut positions = stroke(0, 100);
    positions.extend(stroke(2000, 0)[1..].iter().copied());
    let groups = groups_of(&run(SOURCE_A, 1, &positions));
    assert_eq!(groups.len(), 2);
    assert_eq!(groups[0].range, 0..5);
    assert_eq!(groups[1].range, 104..109);
    assert_eq!(groups[0].next_start_tick, Some(104 * TICKS_PER_SAMPLE));
}

#[test]
fn gap_exactly_at_threshold_does_not_split() {
    // 84 samples of 1000 ticks is exactly the 84_000-tick gap: not above it.
    let mut positions = stroke(0, 83);
    positions.extend(stroke(2000, 0)[1..].iter().copied());
    assert_eq!(groups_of(&run(SOURCE_A, 1, &positions)).len(), 1);
}

#[test]
fn tick_jump_on_a_changed_sample_is_not_a_group_start() {
    // Python quirk: a position change right after a gap closes the open group but does not
    // open the next one; the next change does, with the jump sample as its lead-in.
    let mut samples = run(SOURCE_A, 1, &stroke(0, 0));
    let jump_tick = 4 * TICKS_PER_SAMPLE + 200_000;
    for (i, position) in [2500, 3000, 3500, 4000].into_iter().enumerate() {
        samples.push((
            SOURCE_A,
            1,
            jump_tick + i as u64 * TICKS_PER_SAMPLE,
            position,
        ));
    }
    let groups = groups_of(&samples);
    assert_eq!(groups.len(), 2);
    assert_eq!(groups[0].range, 0..5);
    assert_eq!(groups[1].range, 5..9);
}

#[test]
fn stroke_below_min_steps_is_dropped() {
    let groups = groups_of(&run(SOURCE_A, 1, &[0, 0, 300, 600, 900, 900]));
    assert!(groups.is_empty());
}

#[test]
fn travel_equal_to_min_steps_is_kept() {
    let groups = groups_of(&run(SOURCE_A, 1, &[0, 500, 1000, 1000]));
    assert_eq!(groups.len(), 1);
}

#[test]
fn negative_travel_counts_by_magnitude() {
    let groups = groups_of(&run(SOURCE_A, 1, &[0, -500, -1000, -1500]));
    assert_eq!(groups.len(), 1);
    assert_eq!(groups[0].range, 0..4);
}

#[test]
fn two_sources_are_grouped_independently() {
    let mut samples = run(SOURCE_A, 1, &stroke(0, 0));
    samples.extend(run(SOURCE_B, 1, &[0, 0, 0, 0, 0, 0, 100, 700, 1300, 1900]));
    let groups = groups_of(&samples);
    assert_eq!(groups.len(), 2);
    assert_eq!(
        (groups[0].source, groups[0].range.clone()),
        (SOURCE_A, 0..5)
    );
    assert_eq!(
        (groups[1].source, groups[1].range.clone()),
        (SOURCE_B, 5..10)
    );
}

#[test]
fn simultaneous_groups_order_by_source() {
    let mut samples = run(SOURCE_B, 1, &stroke(0, 0));
    samples.extend(run(SOURCE_A, 1, &stroke(0, 0)));
    let sources: Vec<_> = groups_of(&samples)
        .iter()
        .map(|group| group.source)
        .collect();
    assert_eq!(sources, [SOURCE_A, SOURCE_B]);
}

#[test]
fn unsorted_arrival_is_ordered_by_tick_per_source() {
    let mut samples = run(SOURCE_A, 1, &stroke(0, 0));
    samples.reverse();
    let ingested = ingest(events_of(&samples), &config()).expect("ingest");
    let device = &ingested.devices[&0];
    let ticks: Vec<u64> = source_samples(&device.boots[0], SOURCE_A)
        .iter()
        .map(|obs| obs.timestamp_ticks)
        .collect();
    assert!(ticks.is_sorted());
    assert_eq!(device_motion_groups(device, &config()).len(), 1);
}

#[test]
fn segments_never_span_boots() {
    // Each boot alone travels 800 steps; stitched together they would reach 1600.
    let mut samples = run(SOURCE_A, 1, &[0, 400, 800]);
    samples.extend(run(SOURCE_A, 2, &[800, 1200, 1600]));
    assert!(groups_of(&samples).is_empty());
}

#[test]
fn each_boot_gets_its_own_segments_in_first_arrival_order() {
    let mut samples = run(SOURCE_A, 9, &stroke(0, 0));
    samples.extend(run(SOURCE_A, 3, &stroke(0, 0)));
    let groups = groups_of(&samples);
    assert_eq!(groups.len(), 2);
    let ingested = ingest(events_of(&samples), &config()).expect("ingest");
    let boot_ids: Vec<u32> = groups
        .iter()
        .map(|group| ingested.devices[&0].boots[group.boot_index].boot_id)
        .collect();
    assert_eq!(boot_ids, [9, 3]);
}

fn boot_ids_of_groups(events: Vec<CaptureEvent>) -> Vec<u32> {
    let ingested = ingest(events, &config()).expect("ingest");
    let device = &ingested.devices[&0];
    device_motion_groups(device, &config())
        .iter()
        .map(|group| device.boots[group.boot_index].boot_id)
        .collect()
}

#[test]
fn boot_order_follows_first_critical_frame_not_first_frame_of_any_type() {
    // Boot 2 appears first via a non-critical frame; every host_ns is equal.
    let mut events = vec![detail_event_on_boot(5, SOURCE_A, 2, 0)];
    for sample in run(SOURCE_A, 1, &stroke(0, 0)) {
        events.push(critical_event(5, &sample));
    }
    for sample in run(SOURCE_A, 2, &stroke(0, 0)) {
        events.push(critical_event(5, &sample));
    }
    assert_eq!(boot_ids_of_groups(events), [1, 2]);
}

#[test]
fn boot_order_ignores_non_monotonic_host_ns() {
    let mut events = Vec::new();
    for (i, sample) in run(SOURCE_A, 7, &stroke(0, 0)).iter().enumerate() {
        events.push(critical_event(1_000 + i as u64, sample));
    }
    for (i, sample) in run(SOURCE_A, 4, &stroke(0, 0)).iter().enumerate() {
        events.push(critical_event(i as u64, sample));
    }
    assert_eq!(boot_ids_of_groups(events), [7, 4]);
}

#[test]
fn fewer_than_two_samples_yields_no_group() {
    assert!(groups_of(&run(SOURCE_A, 1, &[5000])).is_empty());
}

#[test]
fn constant_position_yields_no_group() {
    assert!(groups_of(&run(SOURCE_A, 1, &[700; 50])).is_empty());
}

#[test]
fn change_at_second_sample_opens_at_first_sample() {
    let groups = groups_of(&run(SOURCE_A, 1, &[0, 1000]));
    assert_eq!(groups[0].range, 0..2);
}

#[test]
fn analyze_reports_segment_fields() {
    let mut samples = run(SOURCE_A, 1, &stroke(0, 100));
    samples.extend(
        run(SOURCE_A, 1, &stroke(2000, 0))
            .into_iter()
            .skip(1)
            .enumerate()
            .map(|(i, (source, boot, _, position))| {
                (source, boot, (105 + i as u64) * TICKS_PER_SAMPLE, position)
            }),
    );
    // A nonzero first tick, so start_s is measured from the first frame.
    for sample in &mut samples {
        sample.2 += TICKS_PER_SAMPLE;
    }
    let mut events = events_of(&samples);
    let base = events.len() as u64;
    events.push(detail_event(base, SOURCE_A, 2 * TICKS_PER_SAMPLE));
    events.push(detail_event(base + 1, SOURCE_A, 3 * TICKS_PER_SAMPLE));
    events.push(detail_event(base + 2, SOURCE_A, 50 * TICKS_PER_SAMPLE));
    events.push(detail_event(base + 3, SOURCE_B, 2 * TICKS_PER_SAMPLE));

    let device = only_device(events);

    assert_eq!(device.motion_segments.len(), 2);
    let first = &device.motion_segments[0];
    assert_eq!(first.segment_index, 0);
    assert_eq!(first.source_key, SOURCE_A);
    assert_eq!(first.start_s, 0.0);
    assert_eq!(first.duration_s, 4_000.0 / 84_000_000.0);
    assert_eq!(first.step_delta, 2000);
    assert_eq!(first.critical_samples, 5);
    assert_eq!(first.control_detail_samples, 2);
    let second = &device.motion_segments[1];
    assert_eq!(second.segment_index, 1);
    assert_eq!(second.start_s, 104_000.0 / 84_000_000.0);
    assert_eq!(second.critical_samples, 5);
    assert_eq!(second.control_detail_samples, 0);
}

#[test]
fn analyze_indexes_segments_across_boots() {
    let mut samples = run(SOURCE_A, 1, &stroke(0, 0));
    samples.extend(run(SOURCE_A, 2, &stroke(0, 0)));
    let device = only_device(events_of(&samples));
    let indexes: Vec<usize> = device
        .motion_segments
        .iter()
        .map(|s| s.segment_index)
        .collect();
    assert_eq!(indexes, [0, 1]);
    assert!(device.motion_segments.iter().all(|s| s.duration_s >= 0.0));
}

#[test]
fn capture_without_critical_frames_has_no_segments() {
    let device = only_device(vec![detail_event(0, SOURCE_A, 0)]);
    assert!(device.motion_segments.is_empty());
}

#[test]
fn start_is_relative_to_first_frame_unless_its_tick_is_zero() {
    let mut positions = vec![0, 0];
    positions.extend(stroke(0, 0));
    let from_zero = only_device(events_of(&run(SOURCE_A, 1, &positions)));
    let shifted: Vec<Sample> = run(SOURCE_A, 1, &positions)
        .into_iter()
        .map(|(source, boot, ticks, position)| (source, boot, ticks + 500, position))
        .collect();
    let from_nonzero = only_device(events_of(&shifted));
    // Python treats a first tick of zero as unset and measures from the segment start.
    assert_eq!(from_zero.motion_segments[0].start_s, 0.0);
    assert_eq!(
        from_nonzero.motion_segments[0].start_s,
        2_000.0 / 84_000_000.0
    );
}
