//! Commissioning runs, driven through `analyze`.

use foci_trace_analysis::test_support::{
    ControlDetailFields, CriticalFields, EventFields, FRAME_TYPE_CONTROL_DETAIL,
    FRAME_TYPE_CRITICAL, FRAME_TYPE_EVENT, FrameBuilder, control_detail, critical, event,
};
use foci_trace_analysis::{CaptureEvent, CommissioningReport, Config, analyze};
use foci_trace_proto::decode_frame;

const PROTOCOL: u8 = 25;
const SUBSYSTEM_COMMISSIONING: u8 = 7;
const ENGINE_START: u16 = 100;
const PHASE_START: u16 = 101;
const PHASE_END: u16 = 102;
const ENGINE_TERMINAL: u16 = 103;
const ENGINE_COMMISSION: i32 = 1;
/// Boundary tolerance at the 84 MHz default clock: two critical periods.
const TOLERANCE: u64 = 168_000;

/// Builds the frames of one device with a running sequence number.
struct Capture {
    events: Vec<CaptureEvent>,
    boot_id: u32,
    sequence: u32,
}

impl Capture {
    fn new() -> Self {
        Self {
            events: Vec::new(),
            boot_id: 1,
            sequence: 0,
        }
    }

    fn reboot(&mut self) {
        self.boot_id += 1;
        self.sequence = 0;
    }

    fn push(&mut self, builder: FrameBuilder, ticks: u64) {
        let builder = builder
            .boot_id(self.boot_id)
            .sequence(self.sequence)
            .ticks(ticks);
        self.sequence += 1;
        self.events.push(CaptureEvent::Frame {
            device: 0,
            host_ns: ticks,
            frame: decode_frame(&builder.build()).expect("builder output decodes"),
        });
    }

    fn event(&mut self, ticks: u64, event_id: u16, args: &[i32]) {
        let mut padded = [0; 4];
        padded[..args.len()].copy_from_slice(args);
        let payload = event(&EventFields {
            level: 1,
            subsystem_id: SUBSYSTEM_COMMISSIONING,
            event_id,
            arg_count: args.len() as u8,
            args: padded,
        });
        self.push(
            FrameBuilder::new(PROTOCOL, FRAME_TYPE_EVENT)
                .source(0, 0)
                .payload(payload),
            ticks,
        );
    }

    /// Engine event of source 0 and the commissioning engine: `[0, kind, a, b]`.
    fn engine(&mut self, ticks: u64, event_id: u16, a: i32, b: i32) {
        self.event(ticks, event_id, &[0, ENGINE_COMMISSION, a, b]);
    }

    fn critical(&mut self, ticks: u64) {
        let payload = critical(&CriticalFields::default());
        self.push(
            FrameBuilder::new(PROTOCOL, FRAME_TYPE_CRITICAL)
                .source(1, 0)
                .payload(payload),
            ticks,
        );
    }

    fn control_detail(&mut self, ticks: u64) {
        let payload = control_detail(&ControlDetailFields::default());
        self.push(
            FrameBuilder::new(PROTOCOL, FRAME_TYPE_CONTROL_DETAIL)
                .source(1, 0)
                .payload(payload),
            ticks,
        );
    }

    fn report(self) -> CommissioningReport {
        analyze(self.events, &Config::default())
            .expect("capture analyzes")
            .commissioning
            .expect("capture holds a commissioning run")
    }
}

#[test]
fn complete_run_has_terminal_status_and_no_caveat() {
    let mut capture = Capture::new();
    capture.engine(1_000, ENGINE_START, 0, 7);
    capture.engine(2_000, PHASE_START, 1, 1);
    capture.engine(3_000, PHASE_END, 1, 0);
    capture.engine(4_000, ENGINE_TERMINAL, 1, 7);

    let report = capture.report();

    let run = &report.runs[0];
    assert_eq!(run.engine_kind_name, "commission");
    assert_eq!(run.engine_seq, Some(7));
    assert_eq!(run.terminal_ticks, Some(4_000));
    assert_eq!(
        (run.result_code, run.result.as_deref()),
        (Some(1), Some("accepted_with_warnings"))
    );
    assert_eq!(run.phases[0].phase_name, "AdcCalibrate");
    assert_eq!(run.phases[0].status_name.as_deref(), Some("accepted"));
    assert_eq!(run.events.len(), 4);
    assert!(run.caveats.is_empty() && report.caveats.is_empty());
    assert!(run.phases[0].caveats.is_empty());
}

#[test]
fn partial_run_reports_a_caveat() {
    let mut capture = Capture::new();
    capture.engine(1_000, ENGINE_START, 0, 1);
    capture.engine(2_000, PHASE_START, 1, 1);

    let report = capture.report();

    let run = &report.runs[0];
    assert_eq!(
        run.caveats,
        [
            "partial capture: missing engine_terminal",
            "missing phase_end for AdcCalibrate"
        ]
    );
    assert_eq!(
        run.phases[0].caveats,
        ["partial capture: missing phase_end for AdcCalibrate"]
    );
    assert_eq!(report.caveats, run.caveats);
}

#[test]
fn run_interrupted_by_reboot_closes_incomplete_with_caveat() {
    let mut capture = Capture::new();
    capture.engine(1_000, ENGINE_START, 0, 1);
    capture.engine(2_000, PHASE_START, 1, 1);
    capture.reboot();
    capture.engine(1_000, ENGINE_START, 0, 2);
    capture.engine(2_000, PHASE_START, 1, 1);
    capture.engine(3_000, PHASE_END, 1, 0);
    capture.engine(4_000, ENGINE_TERMINAL, 0, 2);

    let report = capture.report();

    assert_eq!(report.runs.len(), 2);
    let interrupted = &report.runs[0];
    assert!(interrupted.terminal_ticks.is_none() && interrupted.result.is_none());
    assert!(interrupted.caveats.iter().any(|c| c.contains("reboot")));
    assert!(report.runs[1].caveats.is_empty());
    assert_eq!(report.runs[1].result.as_deref(), Some("accepted"));
}

#[test]
fn samples_are_not_correlated_across_boots() {
    let mut capture = Capture::new();
    capture.engine(1_000_000, ENGINE_START, 0, 1);
    capture.engine(1_100_000, PHASE_START, 1, 1);
    capture.engine(1_200_000, PHASE_END, 1, 0);
    capture.engine(1_300_000, ENGINE_TERMINAL, 0, 1);
    for tick in [1_150_000, 1_160_000] {
        capture.critical(tick);
        capture.control_detail(tick);
    }
    capture.reboot();
    capture.engine(1_000_000, ENGINE_START, 0, 1);
    capture.engine(1_100_000, PHASE_START, 1, 1);
    capture.engine(1_200_000, PHASE_END, 1, 0);
    capture.engine(1_300_000, ENGINE_TERMINAL, 0, 1);
    for tick in [1_150_000, 1_160_000, 1_170_000] {
        capture.critical(tick);
    }

    let report = capture.report();

    let counts: Vec<_> = report
        .runs
        .iter()
        .map(|run| {
            (
                run.phases[0].critical_samples,
                run.phases[0].control_detail_samples,
            )
        })
        .collect();
    assert_eq!(counts, [(2, 2), (3, 0)]);
}

#[test]
fn phase_span_sample_counts_use_boundary_tolerance() {
    let (start, end) = (1_000_000, 2_000_000);
    let mut capture = Capture::new();
    capture.engine(start, ENGINE_START, 0, 1);
    capture.engine(start, PHASE_START, 1, 1);
    capture.engine(end, PHASE_END, 1, 0);
    for tick in [
        start - TOLERANCE - 1,
        start - TOLERANCE,
        start,
        end + TOLERANCE,
        end + TOLERANCE + 1,
    ] {
        capture.critical(tick);
        capture.control_detail(tick);
    }

    let report = capture.report();

    let phase = &report.runs[0].phases[0];
    assert_eq!(phase.critical_samples, 3);
    assert_eq!(phase.control_detail_samples, 3);
}

#[test]
fn open_phase_counts_every_sample_after_its_lower_bound() {
    let mut capture = Capture::new();
    capture.engine(1_000_000, ENGINE_START, 0, 1);
    capture.engine(1_000_000, PHASE_START, 1, 1);
    capture.critical(1_000_000 - TOLERANCE - 1);
    capture.critical(1_000_000);
    capture.critical(900_000_000);

    let report = capture.report();

    assert_eq!(report.runs[0].phases[0].critical_samples, 2);
}

#[test]
fn unknown_status_code_renders_numeric_name() {
    let mut capture = Capture::new();
    capture.engine(1_000, ENGINE_START, 0, 1);
    capture.engine(2_000, PHASE_START, 99, 1);
    capture.engine(3_000, PHASE_END, 99, 250);
    capture.engine(4_000, PHASE_START, 2, 2);
    capture.engine(5_000, PHASE_END, 2, 3);
    capture.engine(6_000, ENGINE_TERMINAL, 250, 1);

    let report = capture.report();

    let run = &report.runs[0];
    assert_eq!(run.phases[0].phase_name, "Phase99");
    assert_eq!(run.phases[0].status_name.as_deref(), Some("status_250"));
    assert_eq!(run.phases[1].status_name.as_deref(), Some("spi"));
    assert_eq!(run.result.as_deref(), Some("status_250"));
}

#[test]
fn phase_end_without_start_and_terminal_without_engine_start_are_caveated() {
    let mut capture = Capture::new();
    capture.engine(2_000, PHASE_END, 5, 0);
    capture.engine(3_000, ENGINE_TERMINAL, 0, 4);

    let report = capture.report();

    let run = &report.runs[0];
    assert_eq!(run.start_ticks, None);
    assert_eq!(run.phases[0].phase_seq, -1);
    assert_eq!(run.phases[0].start_ticks, 2_000);
    assert_eq!(
        run.caveats,
        [
            "partial capture: missing engine_start",
            "partial capture: missing phase_start for ElectricalIdentification"
        ]
    );
    assert_eq!(run.terminal_ticks, Some(3_000));
}

#[test]
fn restarted_engine_leaves_the_earlier_run_incomplete() {
    let mut capture = Capture::new();
    capture.engine(1_000, ENGINE_START, 0, 1);
    capture.engine(2_000, ENGINE_START, 0, 2);
    capture.engine(3_000, ENGINE_TERMINAL, 0, 2);

    let report = capture.report();

    assert_eq!(report.runs.len(), 2);
    assert_eq!(
        report.runs[0].caveats,
        ["partial capture: missing engine_terminal"]
    );
    assert!(report.runs[1].caveats.is_empty());
}

#[test]
fn events_without_source_and_engine_arguments_are_ignored() {
    let mut capture = Capture::new();
    capture.event(1_000, ENGINE_START, &[0]);
    capture.event(2_000, PHASE_START, &[0, ENGINE_COMMISSION, 1]);

    let report = analyze(capture.events, &Config::default()).expect("capture analyzes");

    assert!(report.commissioning.is_none());
}
