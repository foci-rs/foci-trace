//! Synthetic captures about the frame stream: continuity, loss, decode failures, protocol
//! versions and commissioning across boots.

use foci_trace_capture::HostLoss;

use crate::scenario::Scenario;
use crate::stream::Stream;
use crate::stroke::{PERIOD, idle, moving, sample};
use crate::support::{TestDevice, TestRecord, write_capture};

const BOARD: &str = "FOCI OpenFFBoard";
const FRAME_TYPE_CRITICAL: u8 = 1;
const FRAME_TYPE_STATUS: u8 = 3;
/// Commissioning subsystem and event ids of the firmware vocabulary.
const SUBSYSTEM_COMMISSIONING: u8 = 7;
const EVENT_ENGINE_START: u16 = 100;
const EVENT_PHASE_START: u16 = 101;
const EVENT_PHASE_END: u16 = 102;
const EVENT_ENGINE_TERMINAL: u16 = 103;
const ENGINE_COMMISSION: i32 = 1;

fn single(name: &'static str, serial: &str, stream: Stream) -> Scenario {
    let devices = [TestDevice::new(0, BOARD, serial)];
    Scenario::new(name, write_capture(&devices, &stream.into_records()))
}

/// A short v22 stream: metadata, then `count` moving frames.
fn short_run(serial: &str, count: usize) -> (Stream, u64) {
    let mut stream = Stream::new(0, 22);
    stream.metadata(0, BOARD, serial, &[0]);
    let (tick, _) = moving(&mut stream, 0, 4_000, count, (0, 10, 100));
    (stream, tick)
}

/// Sequence wrap, firmware drop flag, gap, duplicate, late frame and host loss.
pub fn continuity_scenarios() -> Vec<Scenario> {
    let mut wrap = Stream::new(0, 22);
    wrap.set_sequence(0xFFFF_FFFC);
    wrap.metadata(0, BOARD, "SN-WRAP", &[0]);
    moving(&mut wrap, 0, 4_000, 6, (0, 10, 100));

    let (mut flag, _) = short_run("SN-FLAG", 6);
    flag.flag_next(1);
    moving(&mut flag, 0, 4_000 + 6 * PERIOD, 6, (60, 10, 100));

    let (mut gap, _) = short_run("SN-GAP", 4);
    gap.skip_sequence(3);
    moving(&mut gap, 0, 4_000 + 4 * PERIOD, 4, (40, 10, 100));

    let (mut duplicate, _) = short_run("SN-DUP", 3);
    duplicate.set_sequence(3);
    duplicate.critical(0, 4_000 + 3 * PERIOD, &sample(3, 30, 100));
    duplicate.set_sequence(4);
    moving(&mut duplicate, 0, 4_000 + 4 * PERIOD, 3, (40, 10, 100));

    let (mut late, _) = short_run("SN-LATE", 4);
    late.set_sequence(2);
    late.critical(0, 4_000 + 4 * PERIOD, &sample(4, 40, 100));
    late.set_sequence(5);
    moving(&mut late, 0, 4_000 + 5 * PERIOD, 3, (50, 10, 100));

    let (loss, tick) = short_run("SN-LOSS", 6);
    let mut records = loss.into_records();
    let counts = HostLoss {
        channel_drops: 3,
        resync_bytes: 4,
        usb_errors: 5,
    };
    records.push(TestRecord::HostLoss {
        device: 0,
        interval_start_ns: 1_000_000_000,
        host_ns: 1_000_000_000 + tick * 1_000,
        counts,
    });

    let host_loss = Scenario::new(
        "synth-host-loss",
        write_capture(&[TestDevice::new(0, BOARD, "SN-LOSS")], &records),
    );
    vec![
        single("synth-seq-wrap", "SN-WRAP", wrap),
        single("synth-seq-firmware-flag", "SN-FLAG", flag),
        single("synth-seq-gap", "SN-GAP", gap),
        single("synth-seq-duplicate", "SN-DUP", duplicate),
        single("synth-seq-late", "SN-LATE", late),
        host_loss,
    ]
}

/// Decode errors (short payloads) on one device and an unsupported protocol on another.
pub fn decode_errors() -> Scenario {
    let mut ok = Stream::new(0, 22);
    ok.metadata(0, BOARD, "SN-DEC", &[0]);
    let (tick, _) = moving(&mut ok, 0, 4_000, 4, (0, 10, 100));
    ok.custom(FRAME_TYPE_CRITICAL, (1, 0), tick, vec![0; 10]);
    ok.custom(FRAME_TYPE_STATUS, (0, 255), tick + PERIOD, vec![0; 4]);
    moving(&mut ok, 0, tick + 2 * PERIOD, 2, (40, 10, 100));

    let mut future = Stream::new(1, 99);
    idle(&mut future, 0, 4_000, 3, 0);

    let mut records = ok.into_records();
    records.extend(future.into_records());
    let devices = [
        TestDevice::new(0, BOARD, "SN-DEC"),
        TestDevice::new(1, BOARD, "SN-FUT"),
    ];
    Scenario::new("synth-decode-errors", write_capture(&devices, &records))
}

/// A v20 device with motion next to a v19 device: the mixed file must be refused as a whole.
pub fn mixed_v19_v20() -> Scenario {
    let mut current = Stream::new(0, 20);
    current.metadata(0, BOARD, "SN-V20", &[0]);
    moving(&mut current, 0, 4_000, 6, (0, 10, 100));
    let mut old = Stream::new(1, 19);
    moving(&mut old, 0, 4_000, 6, (0, 10, 100));
    let mut records = current.into_records();
    records.extend(old.into_records());
    let devices = [
        TestDevice::new(0, BOARD, "SN-V20"),
        TestDevice::new(1, BOARD, "SN-V19"),
    ];
    Scenario::new("synth-mixed-v19-v20", write_capture(&devices, &records))
}

fn engine(stream: &mut Stream, tick: u64, event_id: u16, args: [i32; 2]) {
    stream.event(
        tick,
        SUBSYSTEM_COMMISSIONING,
        event_id,
        &[0, ENGINE_COMMISSION, args[0], args[1]],
    );
}

/// A commissioning run that loses frames and never ends, plus a phase end without its start.
pub fn commissioning_partial_loss() -> Scenario {
    let mut stream = Stream::new(0, 25);
    stream.metadata(0, BOARD, "SN-PART", &[0]);
    engine(&mut stream, 3_000, EVENT_ENGINE_START, [0, 1]);
    engine(&mut stream, 3_500, EVENT_PHASE_START, [1, 1]);
    let tick = idle(&mut stream, 0, 4_000, 4, 0);
    stream.skip_sequence(4);
    engine(&mut stream, tick, EVENT_PHASE_END, [1, 0]);
    engine(&mut stream, tick + 500, EVENT_PHASE_START, [2, 2]);
    let tick = idle(&mut stream, 0, tick + PERIOD, 4, 0);
    engine(&mut stream, tick, EVENT_PHASE_END, [9, 0]);
    single("synth-commissioning-partial-loss", "SN-PART", stream)
}

/// Commissioning interrupted by a reboot, then a complete run in the next boot; boot 2 reuses
/// the tick range of boot 1.
pub fn multi_boot_commissioning() -> Scenario {
    let mut stream = Stream::new(0, 25);
    stream.metadata(0, BOARD, "SN-BOOT", &[0]);
    engine(&mut stream, 3_000, EVENT_ENGINE_START, [0, 1]);
    engine(&mut stream, 4_000, EVENT_PHASE_START, [1, 1]);
    let tick = idle(&mut stream, 0, 5_000, 5, 0);
    stream.reboot(tick);
    stream.metadata(0, BOARD, "SN-BOOT", &[0]);
    engine(&mut stream, 3_000, EVENT_ENGINE_START, [0, 2]);
    engine(&mut stream, 4_000, EVENT_PHASE_START, [1, 1]);
    idle(&mut stream, 0, 5_000, 8, 0);
    engine(&mut stream, 20_000, EVENT_PHASE_END, [1, 0]);
    engine(&mut stream, 21_000, EVENT_ENGINE_TERMINAL, [0, 2]);
    single("synth-multi-boot-commissioning", "SN-BOOT", stream)
}
