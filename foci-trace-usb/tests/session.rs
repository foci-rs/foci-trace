use std::collections::{HashSet, VecDeque};
use std::io;
use std::sync::atomic::AtomicBool;
use std::time::Duration;

use bytes::Bytes;
use foci_trace_usb::session::{Backoff, FrameSource, PumpEnd, pump_source, serials_to_open};

const SERIAL: &str = "2600abcd";

fn frame(frame_type: u8, payload: &[u8], source_index: u8, seq: u32, ts: u64) -> Vec<u8> {
    let mut v = Vec::new();
    v.extend_from_slice(&0x4352_5446u32.to_le_bytes());
    v.extend_from_slice(&[25, 32, frame_type, 0]);
    v.extend_from_slice(&(payload.len() as u16).to_le_bytes());
    v.extend_from_slice(&[1, source_index]);
    v.extend_from_slice(&seq.to_le_bytes());
    v.extend_from_slice(&ts.to_le_bytes());
    v.extend_from_slice(&7u32.to_le_bytes());
    v.extend_from_slice(&0u32.to_le_bytes());
    v.extend_from_slice(payload);
    v
}

fn control_state_payload(velocity_p: i32) -> Vec<u8> {
    let mut p = vec![0u8; 88];
    p[36..40].copy_from_slice(&velocity_p.to_le_bytes());
    p
}

struct FakeSource {
    chunks: VecDeque<Vec<u8>>,
}

impl FrameSource for FakeSource {
    fn serial(&self) -> &str {
        SERIAL
    }

    fn read_chunk(&mut self, buf: &mut [u8]) -> io::Result<Option<usize>> {
        match self.chunks.pop_front() {
            Some(chunk) => {
                buf[..chunk.len()].copy_from_slice(&chunk);
                Ok(Some(chunk.len()))
            }
            None => Err(io::Error::other("unplugged")),
        }
    }
}

#[test]
fn rescan_opens_every_candidate_not_already_active() {
    let candidates: Vec<String> = ["A", "B", "C", "C"].map(String::from).to_vec();
    let active: HashSet<String> = HashSet::from(["A".to_owned()]);

    let wanted = serials_to_open(&candidates, &active);

    assert_eq!(wanted, vec!["B".to_owned(), "C".to_owned()]);
    assert!(serials_to_open(&candidates[..1], &active).is_empty());
}

#[test]
fn backoff_doubles_until_max_then_resets_on_success() {
    let mut backoff = Backoff::new();

    let first = backoff.next(false);
    assert_eq!(first, Duration::from_millis(500));

    let doubled = backoff.next(false);
    assert_eq!(doubled, Duration::from_secs(1));

    let capped_1 = backoff.next(false);
    assert_eq!(capped_1, Duration::from_secs(2));

    let capped_2 = backoff.next(false);
    assert_eq!(capped_2, Duration::from_secs(4));

    let capped_3 = backoff.next(false);
    assert_eq!(capped_3, Duration::from_secs(5));

    let capped_4 = backoff.next(false);
    assert_eq!(capped_4, Duration::from_secs(5));

    let reset = backoff.next(true);
    assert_eq!(reset, Duration::from_millis(500));
}

#[test]
fn garbage_does_not_stop_later_frames_and_loss_closes_the_pump() {
    let mut bad_header = b"FTRC".to_vec();
    bad_header.extend_from_slice(&[25, 7]);
    bad_header.resize(40, 0xEE);
    let good = frame(10, &control_state_payload(841), 0, 1, 1);
    let mut source = FakeSource {
        chunks: VecDeque::from([
            vec![0xDE, 0xAD, 0xBE, 0xEF, 0x00, 0x11],
            bad_header,
            good[..20].to_vec(),
            good[20..].to_vec(),
            frame(10, &control_state_payload(900), 1, 2, 2),
        ]),
    };
    let mut collected = Vec::new();
    let mut sink = |serial: &str, frame: Bytes| {
        collected.push((serial.to_owned(), frame));
    };

    let outcome = pump_source(&mut source, &mut sink, &AtomicBool::new(false));

    assert!(matches!(outcome.end, PumpEnd::Lost(_)));
    assert!(
        outcome.stats.discarded_bytes > 0,
        "garbage bytes should be discarded"
    );
    assert_eq!(collected.len(), 2);
    let (serial, first) = &collected[0];
    assert_eq!((serial.as_str(), first.as_ref()), (SERIAL, good.as_slice()));
}

#[test]
fn pump_stops_when_stop_flag_is_set() {
    let good = frame(10, &control_state_payload(841), 0, 1, 1);
    let mut source = FakeSource {
        chunks: VecDeque::from([good.clone(), good.clone()]),
    };
    let stop = AtomicBool::new(true);
    let mut collected = Vec::new();
    let mut sink = |serial: &str, frame: Bytes| {
        collected.push((serial.to_owned(), frame));
    };

    let outcome = pump_source(&mut source, &mut sink, &stop);

    assert!(matches!(outcome.end, PumpEnd::Stopped));
    assert!(collected.is_empty());
}

#[test]
fn pump_delivers_frames_across_chunk_boundaries() {
    let frame1 = frame(10, &control_state_payload(100), 0, 1, 1);
    let frame2 = frame(10, &control_state_payload(200), 1, 2, 2);
    let frame3 = frame(10, &control_state_payload(300), 0, 3, 3);
    let all_frames = [frame1.clone(), frame2.clone(), frame3.clone()].concat();
    let split_point_1 = 50;
    let split_point_2 = 150;
    let mut source = FakeSource {
        chunks: VecDeque::from([
            all_frames[..split_point_1].to_vec(),
            all_frames[split_point_1..split_point_2].to_vec(),
            all_frames[split_point_2..].to_vec(),
        ]),
    };
    let mut collected = Vec::new();
    let mut sink = |_serial: &str, frame: Bytes| {
        collected.push(frame);
    };

    let outcome = pump_source(&mut source, &mut sink, &AtomicBool::new(false));

    assert!(matches!(outcome.end, PumpEnd::Lost(_)));
    assert_eq!(collected.len(), 3);
    assert_eq!(collected[0].as_ref(), &frame1[..]);
    assert_eq!(collected[1].as_ref(), &frame2[..]);
    assert_eq!(collected[2].as_ref(), &frame3[..]);
}

#[test]
fn pump_counts_read_timeouts_but_does_not_error() {
    struct TimeoutSource {
        timeout_count: usize,
        then_error: bool,
        frame: Vec<u8>,
    }

    impl FrameSource for TimeoutSource {
        fn serial(&self) -> &str {
            SERIAL
        }

        fn read_chunk(&mut self, buf: &mut [u8]) -> io::Result<Option<usize>> {
            if self.timeout_count > 0 {
                self.timeout_count -= 1;
                Ok(None)
            } else if self.then_error {
                Err(io::Error::other("done"))
            } else {
                buf[..self.frame.len()].copy_from_slice(&self.frame);
                self.then_error = true;
                Ok(Some(self.frame.len()))
            }
        }
    }

    let mut source = TimeoutSource {
        timeout_count: 5,
        then_error: false,
        frame: frame(10, &control_state_payload(999), 0, 1, 1),
    };
    let mut collected = Vec::new();
    let mut sink = |_serial: &str, frame: Bytes| {
        collected.push(frame);
    };

    let outcome = pump_source(&mut source, &mut sink, &AtomicBool::new(false));

    assert!(matches!(outcome.end, PumpEnd::Lost(_)));
    assert_eq!(collected.len(), 1);
}
