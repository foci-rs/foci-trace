//! Synthetic captures built around motion strokes: all frame types, phase markers, tracking lag,
//! sampler budget, velocity tracking, two sources and CoreXY pairs.

use foci_trace_analysis::test_support::{
    ControlDetailFields, ControlStateFields, CurrentPathFields, FLAG_DROP_GAP_BEFORE_THIS_FRAME,
};

use crate::scenario::Scenario;
use crate::stream::Stream;
use crate::stroke::{Stroke, idle, moving};
use crate::support::{TestDevice, write_capture};

const OUROBOROS: &str = "FOCI Ouroboros";
/// Step-timer subsystem and phase-boundary event id of the firmware vocabulary.
const SUBSYSTEM_STEP_TIMER: u8 = 2;
const EVENT_PHASE_BOUNDARY: u16 = 12;

/// The standard short stroke: 6 accel, 10 cruise and 6 decel samples starting at tick 10000.
pub fn short_stroke(steps: i32, rpm: i32) -> Stroke {
    Stroke {
        channel: 0,
        start_tick: 10_000,
        accel: 6,
        cruise: 10,
        decel: 6,
        steps,
        rpm,
        base_position: 0,
    }
}

fn single(name: &'static str, product: &str, serial: &str, stream: Stream) -> Scenario {
    let devices = [TestDevice::new(0, product, serial)];
    Scenario::new(name, write_capture(&devices, &stream.into_records()))
}

/// Phase-boundary marker events of one marker scenario: (sample index, old, new, drop flag).
type MarkerEvent = (usize, i32, i32, bool);

/// Builds a v25 capture with one short stroke, the marker events and board statuses around it.
fn marker_scenario(
    name: &'static str,
    events: &[MarkerEvent],
    before_dropped: Option<u32>,
    after_dropped: Option<u32>,
) -> Scenario {
    let mut stream = Stream::new(0, 25);
    stream.metadata(0, OUROBOROS, "SN-MARK", &[0]);
    if let Some(dropped) = before_dropped {
        stream.board_status(1_000, dropped, 0);
    }
    idle(&mut stream, 0, 4_000, 3, 0);
    let stroke = short_stroke(10, 100);
    let position = stroke.emit(&mut stream, |stream, index, tick| {
        for &(at, old, new, drop_flag) in events {
            if at == index {
                if drop_flag {
                    stream.flag_next(FLAG_DROP_GAP_BEFORE_THIS_FRAME);
                }
                stream.event(
                    tick - 500,
                    SUBSYSTEM_STEP_TIMER,
                    EVENT_PHASE_BOUNDARY,
                    &[0, old, new],
                );
            }
        }
    });
    idle(&mut stream, 0, stroke.end_tick(), 3, position);
    if let Some(dropped) = after_dropped {
        stream.board_status(stroke.end_tick() + 10_000, dropped, 0);
    }
    single(name, OUROBOROS, "SN-MARK", stream)
}

/// Accel to cruise at sample 6 and cruise to decel at sample 16.
const VALID_CHAIN: [MarkerEvent; 2] = [(6, 0, 1, false), (16, 1, 2, false)];

/// Marker windows: one accepted and one rejected for each cause, each isolating that cause.
pub fn marker_scenarios() -> Vec<Scenario> {
    let mut with_drop_flag = VALID_CHAIN;
    with_drop_flag[0].3 = true;
    vec![
        marker_scenario("synth-marker-accepted", &VALID_CHAIN, Some(0), Some(0)),
        marker_scenario(
            "synth-marker-invalid-class",
            &[(6, 0, 5, false)],
            Some(0),
            Some(0),
        ),
        marker_scenario(
            "synth-marker-same-class",
            &[(6, 1, 1, false)],
            Some(0),
            Some(0),
        ),
        marker_scenario("synth-marker-drop-flag", &with_drop_flag, Some(0), Some(0)),
        marker_scenario(
            "synth-marker-chain-gap",
            &[(6, 0, 1, false), (16, 0, 2, false)],
            Some(0),
            Some(0),
        ),
        marker_scenario(
            "synth-marker-class-regression",
            &[(6, 1, 2, false), (16, 2, 1, false)],
            Some(0),
            Some(0),
        ),
        marker_scenario("synth-marker-no-status-before", &VALID_CHAIN, None, Some(0)),
        marker_scenario("synth-marker-no-status-after", &VALID_CHAIN, Some(0), None),
        marker_scenario(
            "synth-marker-dropped-count-changed",
            &VALID_CHAIN,
            Some(0),
            Some(3),
        ),
    ]
}

/// One capture per protocol 20 to 25 carrying all seven frame types around one stroke.
pub fn all_types_scenarios() -> Vec<Scenario> {
    [
        ("synth-v20-all-types", 20),
        ("synth-v21-all-types", 21),
        ("synth-v22-all-types", 22),
        ("synth-v23-all-types", 23),
        ("synth-v24-all-types", 24),
        ("synth-v25-all-types", 25),
    ]
    .into_iter()
    .map(|(name, version)| all_types(name, version))
    .collect()
}

fn all_types(name: &'static str, version: u8) -> Scenario {
    let mut stream = Stream::new(0, version);
    stream.metadata(0, OUROBOROS, "SN-ALL", &[0]);
    stream.board_status(1_000, 0, 0);
    let control = ControlStateFields {
        change_sequence: 1,
        applied_tick: 1_200,
        applied_request: 1,
        encoder_counts_per_rev: 4096,
        pwm_frequency_hz: 20_000,
        velocity_p: 300,
        run_current: 1_500,
        voltage_limit: 2_000,
        ..ControlStateFields::default()
    };
    stream.control_state(0, 1_500, &control);
    idle(&mut stream, 0, 4_000, 3, 0);
    let detail = ControlDetailFields {
        interim_pidout_target_torque: 80,
        interim_pidin_target_velocity: 100,
        interim_pidout_target_velocity: 100,
        pidout_uq_ud_limits: 2_000 << 16,
        pid_torque_flux_limits: (1_500 << 16) | 1_500,
        pid_velocity_limit: 1_000,
        ..ControlDetailFields::default()
    };
    let path = CurrentPathFields {
        interim_foc_iq_id: 90 << 16,
        interim_foc_iwy_iux: (10 << 16) | 20,
        interim_adc_i1_i0: (2_048 << 16) | 2_050,
        ..CurrentPathFields::default()
    };
    let stroke = short_stroke(10, 100);
    let position = stroke.emit(&mut stream, |stream, index, tick| {
        if index % 3 == 0 {
            stream.control_detail(0, tick - 300, &detail);
            stream.current_path(0, tick - 200, &path);
        }
        if index == 4 {
            stream.event(tick - 500, 1, 1, &[1]);
        }
    });
    idle(&mut stream, 0, stroke.end_tick(), 3, position);
    stream.board_status(stroke.end_tick() + 10_000, 0, 0);
    single(name, OUROBOROS, "SN-ALL", stream)
}

/// Velocity readings stay zero, so phase reports carry no velocity tracking; current-path
/// frames are present.
pub fn no_velocity() -> Scenario {
    let mut stream = Stream::new(0, 22);
    stream.metadata(0, OUROBOROS, "SN-NOVEL", &[0]);
    stream.board_status(1_000, 0, 0);
    idle(&mut stream, 0, 4_000, 3, 0);
    let path = CurrentPathFields {
        interim_foc_iq_id: 70 << 16,
        interim_adc_i1_i0: (2_048 << 16) | 2_049,
        ..CurrentPathFields::default()
    };
    let stroke = short_stroke(10, 0);
    let position = stroke.emit(&mut stream, |stream, index, tick| {
        if index % 4 == 0 {
            stream.current_path(0, tick - 200, &path);
        }
    });
    idle(&mut stream, 0, stroke.end_tick(), 3, position);
    stream.board_status(stroke.end_tick() + 10_000, 0, 0);
    single("synth-no-velocity", OUROBOROS, "SN-NOVEL", stream)
}

/// A v22 device with two critical sources moving together.
pub fn two_source() -> Scenario {
    let mut stream = Stream::new(0, 22);
    stream.metadata(0, OUROBOROS, "SN-TWO", &[0, 1]);
    stream.board_status(1_000, 0, 0);
    idle(&mut stream, 0, 4_000, 3, 0);
    idle(&mut stream, 1, 4_500, 3, 0);
    let first = short_stroke(10, 100);
    let second = Stroke {
        channel: 1,
        start_tick: 10_500,
        steps: 6,
        ..first
    };
    let (mut first_position, mut second_position) = (0, 0);
    for index in 0..first.samples() {
        let frame = first.frame(index, &mut first_position);
        stream.critical(0, first.tick(index), &frame);
        let frame = second.frame(index, &mut second_position);
        stream.critical(1, second.tick(index), &frame);
    }
    stream.board_status(first.end_tick() + 10_000, 0, 0);
    single("synth-two-source", OUROBOROS, "SN-TWO", stream)
}

/// Two devices moving in step (a CoreXY pair): `plus` moves 10 steps per sample, `minus` 4.
pub fn corexy_pair(name: &'static str, plus_serial: &str, minus_serial: &str) -> Scenario {
    let mut records = Vec::new();
    for (device, serial, steps) in [(0, plus_serial, 10), (1, minus_serial, 4)] {
        let mut stream = Stream::new(device, 22);
        stream.metadata(0, OUROBOROS, serial, &[0]);
        stream.board_status(1_000, 0, 0);
        idle(&mut stream, 0, 4_000, 3, 0);
        let stroke = short_stroke(steps, 100);
        let position = stroke.emit(&mut stream, |_, _, _| {});
        idle(&mut stream, 0, stroke.end_tick(), 3, position);
        stream.board_status(stroke.end_tick() + 10_000, 0, 0);
        records.extend(stream.into_records());
    }
    let devices = [
        TestDevice::new(0, OUROBOROS, plus_serial),
        TestDevice::new(1, OUROBOROS, minus_serial),
    ];
    Scenario::new(name, write_capture(&devices, &records))
}

/// A cruise segment, a run cut by a timestamp gap, a run cut by a sequence gap, bracketed by
/// board statuses.
pub fn tracking_skips() -> Scenario {
    let mut stream = Stream::new(0, 22);
    stream.metadata(0, OUROBOROS, "SN-TRACK", &[0]);
    stream.board_status(1_000, 0, 0);
    let mut tick = idle(&mut stream, 0, 4_000, 3, 0);
    let cruise = Stroke {
        channel: 0,
        start_tick: tick,
        accel: 5,
        cruise: 170,
        decel: 5,
        steps: 10,
        rpm: 100,
        base_position: 0,
    };
    let mut position = cruise.emit(&mut stream, |_, _, _| {});
    tick = idle(&mut stream, 0, cruise.end_tick(), 3, position);

    (tick, position) = moving(&mut stream, 0, tick, 12, (position, 10, 100));
    tick += 60_000;
    (tick, position) = moving(&mut stream, 0, tick, 12, (position, 10, 100));
    tick = idle(&mut stream, 0, tick, 3, position);

    (tick, position) = moving(&mut stream, 0, tick, 12, (position, 10, 100));
    stream.skip_sequence(3);
    (tick, position) = moving(&mut stream, 0, tick, 12, (position, 10, 100));
    tick = idle(&mut stream, 0, tick, 3, position);
    stream.board_status(tick + 300_000, 0, 0);
    single("synth-tracking-skips", OUROBOROS, "SN-TRACK", stream)
}

/// A short motion run with the board status frames given by `before` and `after_ticks`.
fn budget_scenario(name: &'static str, before: bool, after_offset: Option<u64>) -> Scenario {
    let mut stream = Stream::new(0, 22);
    stream.metadata(0, OUROBOROS, "SN-BUDGET", &[0]);
    if before {
        stream.board_status(1_000, 0, 0);
    }
    let tick = idle(&mut stream, 0, 4_000, 3, 0);
    let (tick, position) = moving(&mut stream, 0, tick, 12, (0, 10, 100));
    let tick = idle(&mut stream, 0, tick, 3, position);
    if let Some(offset) = after_offset {
        stream.board_status(tick + offset, 0, 0);
    }
    single(name, OUROBOROS, "SN-BUDGET", stream)
}

/// Board status missing before motion, missing 200 ms after motion, and a reboot between runs.
pub fn budget_scenarios() -> Vec<Scenario> {
    let mut stream = Stream::new(0, 22);
    for boot in 0..2 {
        stream.metadata(0, OUROBOROS, "SN-REBOOT", &[0]);
        stream.board_status(1_000, 0, 0);
        let tick = idle(&mut stream, 0, 4_000, 3, 0);
        let (tick, position) = moving(&mut stream, 0, tick, 12, (0, 10, 100));
        let tick = idle(&mut stream, 0, tick, 3, position);
        let last = tick + 300_000;
        stream.board_status(last, 0, 0);
        if boot == 0 {
            stream.reboot(last);
        }
    }
    vec![
        budget_scenario("synth-budget-no-status-before", false, Some(300_000)),
        budget_scenario("synth-budget-no-status-after", true, Some(100_000)),
        single("synth-multi-boot-motion", OUROBOROS, "SN-REBOOT", stream),
    ]
}
