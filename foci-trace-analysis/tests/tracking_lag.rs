//! Tracking lag and the sampler budget, driven through `analyze`.

use foci_trace_analysis::test_support::{
    CriticalFields, FLAG_DROP_GAP_BEFORE_THIS_FRAME, FRAME_TYPE_CRITICAL, FRAME_TYPE_STATUS,
    FrameBuilder, SOURCE_INDEX_NA, SOURCE_KIND_BOARD, SOURCE_KIND_FOCI, StatusFields, critical,
    status,
};
use foci_trace_analysis::tracking_lag::{SkipReason, UnbracketedReason};
use foci_trace_analysis::{CaptureEvent, Config, TrackingLagReport, analyze};
use foci_trace_proto::decode_frame;

/// Ticks per millisecond at the default 84 MHz clock.
const TICKS_PER_MS: u64 = 84_000;
const CRUISE_RPM: i32 = 100;
const CRUISE_ERROR_UNITS: i32 = 42;
const SPI_ERROR: u8 = 1;

/// Builds one device's capture, numbering sequences in push order unless overridden.
struct Capture {
    protocol: u8,
    events: Vec<CaptureEvent>,
    next_sequence: u32,
}

impl Capture {
    fn new(protocol: u8) -> Self {
        Self {
            protocol,
            events: Vec::new(),
            next_sequence: 1,
        }
    }

    fn push(&mut self, builder: FrameBuilder, sequence: Option<u32>) {
        let sequence = sequence.unwrap_or(self.next_sequence);
        self.next_sequence = sequence.wrapping_add(1);
        let bytes = builder.sequence(sequence).build();
        self.events.push(CaptureEvent::Frame {
            device: 0,
            host_ns: 0,
            frame: decode_frame(&bytes).expect("builder output decodes"),
        });
    }

    fn critical_with(
        &mut self,
        boot_id: u32,
        ms: u64,
        velocity: i32,
        sample_flags: u8,
        sequence: Option<u32>,
    ) {
        let builder = FrameBuilder::new(self.protocol, FRAME_TYPE_CRITICAL)
            .boot_id(boot_id)
            .ticks(ms * TICKS_PER_MS)
            .payload(critical(&CriticalFields {
                pid_velocity_actual: velocity,
                position_error: CRUISE_ERROR_UNITS,
                cached_pid_velocity_offset: 10,
                sample_flags,
                ..CriticalFields::default()
            }));
        self.push(builder, sequence);
    }

    /// Cruise frames every 2 ms from `from_ms` for `frames` frames; returns the next free ms.
    fn cruise(&mut self, boot_id: u32, from_ms: u64, frames: u64) -> u64 {
        for index in 0..frames {
            self.critical_with(boot_id, from_ms + 2 * index, CRUISE_RPM, 0, None);
        }
        from_ms + 2 * frames
    }

    /// Frames every `step_ms` from ms 0 with the given chip velocity, error and clamp flag.
    fn shaped_cruise(
        &mut self,
        frames: u64,
        step_ms: u64,
        velocity: i32,
        error: i32,
        clamped: bool,
    ) {
        for index in 0..frames {
            let builder = FrameBuilder::new(self.protocol, FRAME_TYPE_CRITICAL)
                .boot_id(1)
                .ticks(index * step_ms * TICKS_PER_MS)
                .payload(critical(&CriticalFields {
                    pid_velocity_actual: velocity,
                    position_error: error,
                    cached_pid_velocity_offset: 10,
                    cached_velocity_clamped: clamped,
                    ..CriticalFields::default()
                }));
            self.push(builder, None);
        }
    }

    fn board_status(&mut self, boot_id: u32, ms: u64, pressure: u32, cycles: u32, flags: u8) {
        let builder = FrameBuilder::new(self.protocol, FRAME_TYPE_STATUS)
            .source(SOURCE_KIND_BOARD, SOURCE_INDEX_NA)
            .boot_id(boot_id)
            .ticks(ms * TICKS_PER_MS)
            .flags(flags)
            .payload(status(
                self.protocol,
                &StatusFields {
                    trace_deadline_pressure_count: pressure,
                    max_spi_sample_cycles: cycles,
                    ..StatusFields::default()
                },
            ));
        self.push(builder, None);
    }

    fn lag(&self, config: &Config) -> TrackingLagReport {
        analyze(self.events.clone(), config)
            .expect("analysis succeeds")
            .tracking_lag
            .expect("frames produce a tracking-lag report")
    }
}

fn lag_of(capture: &Capture) -> TrackingLagReport {
    capture.lag(&Config::default())
}

#[test]
fn cruise_window_is_scored_from_the_chip_error() {
    let mut capture = Capture::new(22);
    capture.cruise(1, 0, 200);
    let report = lag_of(&capture);
    assert_eq!(report.refused, None);
    assert_eq!(report.segments.len(), 1);
    let segment = &report.segments[0];
    assert_eq!(segment.channel.boot_id, 1);
    assert_eq!((segment.start_ms, segment.end_ms), (50.0, 348.0));
    assert_eq!(segment.valid_frames, 150);
    assert_eq!(segment.excluded_frames, 0);
    assert_eq!(segment.speed_rpm, 100.0);
    assert_eq!(segment.offset_ratio, Some(0.1));
    assert_eq!(segment.error_median_units, 42.0);
    assert_eq!(segment.error_iqr_units, 0.0);
    assert!((segment.lag_ms - 0.384_521_484_375).abs() < 1e-12);
    assert_eq!(segment.interval_median_ms, 2.0);
    assert!(!segment.sparse);
    assert!(report.skipped.is_empty());
}

#[test]
fn channels_report_in_global_first_appearance_order_across_interleaved_boots() {
    let mut capture = Capture::new(22);
    let resume_ms = capture.cruise(2, 0, 200);
    capture.cruise(1, 0, 200);
    capture.critical_with(3, 0, CRUISE_RPM, 0, None);
    capture.cruise(2, resume_ms, 200);
    let report = lag_of(&capture);
    let segment_boots: Vec<u32> = report
        .segments
        .iter()
        .map(|segment| segment.channel.boot_id)
        .collect();
    let skipped_boots: Vec<u32> = report
        .skipped
        .iter()
        .map(|run| run.channel.boot_id)
        .collect();
    let mut segment_order = segment_boots.clone();
    segment_order.dedup();
    assert_eq!(segment_order, [2, 1], "segments {segment_boots:?}");
    assert_eq!(skipped_boots, [3]);
}

#[test]
fn reverse_cruise_reports_the_same_lag_with_the_sign_of_travel_removed() {
    let mut forward = Capture::new(22);
    forward.shaped_cruise(200, 2, CRUISE_RPM, CRUISE_ERROR_UNITS, false);
    let mut reverse = Capture::new(22);
    reverse.shaped_cruise(200, 2, -CRUISE_RPM, -CRUISE_ERROR_UNITS, false);
    let forward = lag_of(&forward).segments[0].clone();
    let reverse = lag_of(&reverse).segments[0].clone();
    assert_eq!(reverse.speed_rpm, -100.0);
    assert!(reverse.lag_ms > 0.0);
    assert!((reverse.lag_ms - forward.lag_ms).abs() < 1e-12);
}

#[test]
fn clamped_feedforward_marks_the_segment() {
    let mut capture = Capture::new(22);
    capture.shaped_cruise(200, 2, CRUISE_RPM, CRUISE_ERROR_UNITS, true);
    let report = lag_of(&capture);
    assert!(report.segments[0].clamped);
    assert!(!report.segments[0].sparse);
}

#[test]
fn slow_frame_cadence_marks_the_segment_sparse() {
    let mut capture = Capture::new(22);
    capture.shaped_cruise(100, 4, CRUISE_RPM, CRUISE_ERROR_UNITS, false);
    let report = lag_of(&capture);
    assert_eq!(report.segments.len(), 1);
    assert!(report.segments[0].sparse);
    assert_eq!(report.segments[0].interval_median_ms, 4.0);
}

#[test]
fn spi_failed_frames_are_excluded_without_breaking_the_run() {
    let mut capture = Capture::new(22);
    for index in 0..200 {
        let flags = if index % 50 == 25 { SPI_ERROR } else { 0 };
        capture.critical_with(1, 2 * index, CRUISE_RPM, flags, None);
    }
    let segment = &lag_of(&capture).segments[0];
    assert_eq!(segment.excluded_frames, 3);
    assert_eq!(segment.valid_frames, 147);
}

#[test]
fn single_moving_frame_skips_as_few_valid_frames() {
    let mut capture = Capture::new(22);
    capture.critical_with(1, 0, CRUISE_RPM, 0, None);
    capture.critical_with(1, 2, 0, 0, None);
    let report = lag_of(&capture);
    assert_eq!(report.skipped.len(), 1);
    assert_eq!(report.skipped[0].reason, SkipReason::FewValidFrames);
}

#[test]
fn sparse_window_below_the_valid_frame_minimum_skips_as_few_valid_frames() {
    let mut capture = Capture::new(22);
    for index in 0..17 {
        capture.critical_with(1, 20 * index, CRUISE_RPM, 0, None);
    }
    let report = lag_of(&capture);
    assert!(report.segments.is_empty());
    assert_eq!(report.skipped.len(), 1);
    assert_eq!(report.skipped[0].reason, SkipReason::FewValidFrames);
}

#[test]
fn run_shorter_than_the_trim_skips_as_short_window() {
    let mut capture = Capture::new(22);
    capture.cruise(1, 0, 40);
    let report = lag_of(&capture);
    assert!(report.segments.is_empty());
    assert_eq!(report.skipped[0].reason, SkipReason::ShortWindow);
    assert_eq!(
        (report.skipped[0].start_ms, report.skipped[0].end_ms),
        (0.0, 78.0)
    );
}

#[test]
fn timestamp_gap_ends_a_run_with_the_gap_reason() {
    let mut capture = Capture::new(22);
    let end = capture.cruise(1, 0, 30);
    capture.cruise(1, end + 100, 200);
    let report = lag_of(&capture);
    assert_eq!(report.skipped.len(), 1);
    assert_eq!(report.skipped[0].reason, SkipReason::Gap);
    assert_eq!(report.segments.len(), 1);
}

#[test]
fn runs_split_at_sequence_gap() {
    let mut capture = Capture::new(22);
    let end = capture.cruise(1, 0, 30);
    capture.critical_with(1, end, CRUISE_RPM, 0, Some(1_000));
    capture.cruise(1, end + 2, 199);
    let report = lag_of(&capture);
    assert_eq!(report.skipped.len(), 1);
    assert_eq!(report.skipped[0].reason, SkipReason::Boundary);
    assert_eq!(report.segments.len(), 1);
}

#[test]
fn runs_split_at_firmware_drop_flag() {
    let mut capture = Capture::new(22);
    let end = capture.cruise(1, 0, 30);
    capture.board_status(1, end + 1, 0, 0, FLAG_DROP_GAP_BEFORE_THIS_FRAME);
    capture.cruise(1, end + 2, 200);
    let report = lag_of(&capture);
    assert_eq!(report.skipped.len(), 1);
    assert_eq!(report.skipped[0].reason, SkipReason::Boundary);
    assert_eq!(report.segments.len(), 1);
}

#[test]
fn runs_split_at_boot_change() {
    let mut capture = Capture::new(22);
    let end = capture.cruise(1, 0, 30);
    capture.board_status(2, end + 1, 0, 0, 0);
    capture.next_sequence = 1;
    capture.cruise(1, end + 2, 200);
    let report = lag_of(&capture);
    assert_eq!(report.skipped.len(), 1);
    assert_eq!(report.skipped[0].reason, SkipReason::Boundary);
    assert_eq!(report.segments.len(), 1);
}

#[test]
fn late_frame_does_not_split_a_run() {
    let mut capture = Capture::new(22);
    capture.cruise(1, 0, 100);
    capture.critical_with(1, 200, CRUISE_RPM, 0, Some(95));
    capture.next_sequence = 101;
    capture.cruise(1, 202, 100);
    let report = lag_of(&capture);
    assert!(report.skipped.is_empty());
    assert_eq!(report.segments.len(), 1);
    assert_eq!(report.segments[0].valid_frames, 151);
}

#[test]
fn duplicate_frame_does_not_split_a_run() {
    let mut capture = Capture::new(22);
    capture.cruise(1, 0, 100);
    capture.critical_with(1, 200, CRUISE_RPM, 0, Some(100));
    capture.next_sequence = 101;
    capture.cruise(1, 202, 100);
    let report = lag_of(&capture);
    assert!(report.skipped.is_empty());
    assert_eq!(report.segments.len(), 1);
}

#[test]
fn host_loss_interval_does_not_split_a_run() {
    let mut capture = Capture::new(22);
    let end = capture.cruise(1, 0, 100);
    capture.events.push(CaptureEvent::HostLoss {
        device: 0,
        interval_start_ns: 0,
        host_ns: 1,
        channel_drops: 3,
        resync_bytes: 0,
        usb_errors: 0,
    });
    capture.cruise(1, end, 100);
    let report = lag_of(&capture);
    assert!(report.skipped.is_empty());
    assert_eq!(report.segments.len(), 1);
}

#[test]
fn protocol_below_22_reports_unavailable() {
    let mut capture = Capture::new(20);
    capture.cruise(1, 0, 200);
    let report = lag_of(&capture);
    assert_eq!(
        report.refused.as_deref(),
        Some("protocol 20 predates the chip position error")
    );
    assert!(report.segments.is_empty() && report.skipped.is_empty() && report.budgets.is_empty());
}

#[test]
fn capture_without_frames_has_no_tracking_lag() {
    let report = analyze(Vec::new(), &Config::default()).expect("analysis succeeds");
    assert_eq!(report.tracking_lag, None);
}

#[test]
fn mm_column_only_with_mm_per_rev() {
    let mut capture = Capture::new(22);
    capture.cruise(1, 0, 200);
    assert_eq!(lag_of(&capture).segments[0].mm, None);
    let config = Config {
        mm_per_rev: Some(40.0),
        ..Config::default()
    };
    let mm = capture.lag(&config).segments[0]
        .mm
        .expect("mm with mm_per_rev");
    assert!((mm - 42.0 / 65_536.0 * 40.0).abs() < 1e-12);
}

/// One 100 rpm frame of `source` on `device`, sequenced by the caller per device.
fn channel_frame(device: u16, source: u8, ms: u64, sequence: u32) -> CaptureEvent {
    let bytes = FrameBuilder::new(22, FRAME_TYPE_CRITICAL)
        .source(SOURCE_KIND_FOCI, source)
        .boot_id(1)
        .ticks(ms * TICKS_PER_MS)
        .sequence(sequence)
        .payload(critical(&CriticalFields {
            pid_velocity_actual: CRUISE_RPM,
            position_error: CRUISE_ERROR_UNITS,
            cached_pid_velocity_offset: 10,
            ..CriticalFields::default()
        }))
        .build();
    CaptureEvent::Frame {
        device,
        host_ns: 0,
        frame: decode_frame(&bytes).expect("builder output decodes"),
    }
}

fn channel_order(report: &TrackingLagReport) -> Vec<(u16, u8)> {
    report
        .segments
        .iter()
        .map(|segment| (segment.channel.device_index, segment.channel.source_index))
        .collect()
}

#[test]
fn channels_follow_first_appearance_across_devices() {
    let mut events = Vec::new();
    for index in 0..200_u32 {
        let ms = u64::from(index) * 2;
        events.push(channel_frame(1, 0, ms, index + 1));
        events.push(channel_frame(0, 0, ms, index + 1));
    }
    let report = analyze(events, &Config::default())
        .expect("analysis succeeds")
        .tracking_lag
        .expect("frames produce a tracking-lag report");
    assert_eq!(channel_order(&report), vec![(1, 0), (0, 0)]);
}

#[test]
fn channels_follow_first_appearance_of_a_source_within_a_device() {
    let mut events = Vec::new();
    for index in 0..200_u32 {
        let ms = u64::from(index) * 2;
        events.push(channel_frame(0, 1, ms, index + 1));
    }
    for index in 0..200_u32 {
        let ms = u64::from(index) * 2 + 1;
        events.push(channel_frame(0, 0, ms, 201 + index));
    }
    let report = analyze(events, &Config::default())
        .expect("analysis succeeds")
        .tracking_lag
        .expect("frames produce a tracking-lag report");
    assert_eq!(channel_order(&report), vec![(0, 1), (0, 0)]);
}

fn budget_capture(closing_status_ms: Option<u64>, closing_pressure: u32) -> Capture {
    let mut capture = Capture::new(22);
    capture.board_status(1, 0, 5, 90_000, 0);
    capture.cruise(1, 10, 200);
    if let Some(ms) = closing_status_ms {
        capture.board_status(1, ms, closing_pressure, 95_000, 0);
    }
    capture
}

#[test]
fn sampler_budget_bracketed_by_status_frames() {
    let capture = budget_capture(Some(700), 7);
    let report = lag_of(&capture);
    let budget = &report.budgets[0];
    assert!(budget.bracketed());
    assert_eq!(budget.reason, None);
    assert_eq!(budget.pressure_delta, Some(2));
    assert_eq!(budget.max_before_motion, Some(90_000));
    assert_eq!(budget.max_spi_sample_cycles, Some(95_000));
    assert_eq!(budget.threshold_cycles, None);
    assert_eq!(budget.within_budget(), Some(false));
    let clean = lag_of(&budget_capture(Some(700), 5));
    assert_eq!(clean.budgets[0].within_budget(), Some(true));
}

#[test]
fn sampler_budget_not_bracketed() {
    let after = lag_of(&budget_capture(Some(300), 5));
    assert_eq!(
        after.budgets[0].reason,
        Some(UnbracketedReason::NoStatusAfterMotion)
    );
    assert_eq!(after.budgets[0].within_budget(), None);
    let none = lag_of(&budget_capture(None, 5));
    assert_eq!(
        none.budgets[0].reason,
        Some(UnbracketedReason::NoStatusAfterMotion)
    );

    let mut late_start = Capture::new(22);
    late_start.cruise(1, 0, 200);
    late_start.board_status(1, 700, 5, 90_000, 0);
    let report = lag_of(&late_start);
    assert_eq!(
        report.budgets[0].reason,
        Some(UnbracketedReason::NoStatusBeforeMotion)
    );
}

#[test]
fn sampler_budget_across_a_reboot_is_not_bracketed() {
    let mut capture = Capture::new(22);
    capture.board_status(1, 0, 5, 90_000, 0);
    capture.cruise(1, 10, 200);
    capture.next_sequence = 1;
    capture.board_status(2, 700, 0, 0, 0);
    let report = lag_of(&capture);
    assert_eq!(
        report.budgets[0].reason,
        Some(UnbracketedReason::RebootDuringCapture)
    );
}

#[test]
fn sampler_budget_without_board_status_names_the_missing_source() {
    let mut capture = Capture::new(22);
    capture.cruise(1, 0, 200);
    let report = lag_of(&capture);
    assert_eq!(
        report.budgets[0].reason,
        Some(UnbracketedReason::NoBoardStatusSource)
    );
}

#[test]
fn sampler_budget_without_motion_is_not_bracketed() {
    let mut capture = Capture::new(22);
    capture.board_status(1, 0, 0, 0, 0);
    capture.critical_with(1, 10, 0, 0, None);
    let report = lag_of(&capture);
    assert_eq!(report.budgets[0].reason, Some(UnbracketedReason::NoMotion));
}
