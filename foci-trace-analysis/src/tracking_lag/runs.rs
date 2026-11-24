//! Splitting a channel's critical stream into single-direction motion runs.

use crate::ingest::traces::CriticalObs;
use crate::stats::median;

use super::{GAP_MS, GAP_MULTIPLIER, MIN_SPEED_RPM, SkipReason};

/// Sample flag bit set when the chip SPI read failed.
const SAMPLE_FLAG_SPI_ERROR: u8 = 1;

/// A contiguous single-direction motion run and what terminated it.
#[derive(Debug, Clone, PartialEq)]
pub(super) struct Run<'a> {
    /// Frames of the run in arrival order, SPI-failed ones included.
    pub frames: Vec<&'a CriticalObs>,
    /// `Boundary` or `Gap` when continuity ended the run, `None` otherwise.
    pub end_cause: Option<SkipReason>,
}

/// Whether the chip read behind `frame` survived.
pub(super) fn is_valid(frame: &CriticalObs) -> bool {
    frame.sample_flags & SAMPLE_FLAG_SPI_ERROR == 0
}

/// Chip velocity of `frame` in rpm.
pub(super) fn velocity(frame: &CriticalObs) -> f64 {
    f64::from(frame.velocity_actual)
}

/// Whether a boundary tick lies in `(low, high]`; `boundaries` is sorted.
fn boundary_between(boundaries: &[u64], low: u64, high: u64) -> bool {
    boundaries.partition_point(|&tick| tick <= low)
        < boundaries.partition_point(|&tick| tick <= high)
}

fn sign(value: f64) -> i8 {
    i8::from(value > 0.0) - i8::from(value < 0.0)
}

/// Split one channel stream into single-direction motion runs.
///
/// Frames whose sample failed the SPI read are carried along transparently: they neither start
/// nor end a run, and they cannot bridge a timestamp gap, because the gap test measures
/// valid-to-valid time only. A boundary between two consecutive frames of the stream closes the
/// run before the later frame.
pub(super) fn motion_runs<'a>(
    stream: &[&'a CriticalObs],
    boundaries: &[u64],
    ticks_per_ms: f64,
) -> Vec<Run<'a>> {
    let mut splitter = Splitter::default();
    let mut previous_ticks: Option<u64> = None;
    for &frame in stream {
        let ticks = frame.timestamp_ticks;
        if !splitter.current.is_empty()
            && previous_ticks.is_some_and(|low| boundary_between(boundaries, low, ticks))
        {
            splitter.close(Some(SkipReason::Boundary));
        }
        previous_ticks = Some(ticks);
        splitter.push(frame, ticks_per_ms);
    }
    splitter.close(None);
    splitter.runs
}

#[derive(Default)]
struct Splitter<'a> {
    runs: Vec<Run<'a>>,
    current: Vec<&'a CriticalObs>,
    run_sign: i8,
    last_valid_ticks: u64,
    intervals: Vec<f64>,
}

impl<'a> Splitter<'a> {
    fn close(&mut self, cause: Option<SkipReason>) {
        if !self.current.is_empty() {
            self.runs.push(Run {
                frames: std::mem::take(&mut self.current),
                end_cause: cause,
            });
        }
        self.run_sign = 0;
        self.last_valid_ticks = 0;
        self.intervals.clear();
    }

    fn start(&mut self, frame: &'a CriticalObs, speed: f64) {
        self.current = vec![frame];
        self.run_sign = sign(speed);
        self.last_valid_ticks = frame.timestamp_ticks;
        self.intervals.clear();
    }

    fn gap_threshold_ms(&self) -> f64 {
        if self.intervals.len() >= 2 {
            let typical = median(&self.intervals).expect("two intervals have a median");
            GAP_MS.min(GAP_MULTIPLIER * typical)
        } else {
            GAP_MS
        }
    }

    fn push(&mut self, frame: &'a CriticalObs, ticks_per_ms: f64) {
        if !is_valid(frame) {
            if !self.current.is_empty() {
                self.current.push(frame);
            }
            return;
        }
        let speed = velocity(frame);
        let moving = speed.abs() >= MIN_SPEED_RPM;
        if !self.current.is_empty() {
            if !moving || sign(speed) != self.run_sign {
                self.close(None);
            } else {
                let elapsed = i128::from(frame.timestamp_ticks) - i128::from(self.last_valid_ticks);
                let gap_ms = elapsed as f64 / ticks_per_ms;
                if gap_ms > self.gap_threshold_ms() {
                    self.close(Some(SkipReason::Gap));
                } else {
                    self.intervals.push(gap_ms);
                    self.current.push(frame);
                    self.last_valid_ticks = frame.timestamp_ticks;
                    return;
                }
            }
        }
        if moving {
            self.start(frame, speed);
        }
    }
}
