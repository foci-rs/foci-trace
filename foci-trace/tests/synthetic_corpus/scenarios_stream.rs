//! Synthetic captures about the frame stream: continuity, loss, decode failures, protocol
//! versions and commissioning across boots.

use foci_trace_capture::HostLoss;

use crate::scenario::Scenario;
use crate::stream::Stream;
use crate::stroke::{PERIOD, moving, sample};
use crate::support::{TestDevice, TestRecord, write_capture};

const BOARD: &str = "FOCI OpenFFBoard";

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
    wrap.metadata(0, BOARD, "SN-WRAP", &[0]);
    wrap.set_sequence(0xFFFF_FFFD);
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
