//! Device rescan, backoff, and frame pump for trace interfaces.

use std::collections::HashSet;
use std::io;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use bytes::Bytes;
use foci_trace_proto::FrameAssembler;

const BACKOFF_START: Duration = Duration::from_millis(500);
const BACKOFF_MAX: Duration = Duration::from_secs(5);
const TRANSFER_SIZE: usize = 4096;

/// A source of raw trace bytes for one board.
pub trait FrameSource: Send {
    /// USB serial of the board.
    fn serial(&self) -> &str;

    /// Reads the next chunk into `buf`: `Ok(Some(n))` for data, `Ok(None)` when the read
    /// timed out with nothing to deliver.
    ///
    /// # Errors
    ///
    /// Any error means the interface is lost.
    fn read_chunk(&mut self, buf: &mut [u8]) -> io::Result<Option<usize>>;
}

/// Exponential backoff timer for device rescans.
pub struct Backoff {
    current: Duration,
}

impl Backoff {
    /// Create a new backoff timer starting at 500ms.
    pub fn new() -> Self {
        Self {
            current: BACKOFF_START,
        }
    }

    /// Return the next backoff duration and update internal state.
    ///
    /// When `found` is `false`, the duration doubles until reaching 5s.
    /// When `found` is `true`, the duration resets to 500ms immediately and returns the new value.
    pub fn next(&mut self, found: bool) -> Duration {
        if found {
            self.current = BACKOFF_START;
            self.current
        } else {
            let current = self.current;
            self.current = (self.current * 2).min(BACKOFF_MAX);
            current
        }
    }
}

impl Default for Backoff {
    fn default() -> Self {
        Self::new()
    }
}

/// Why [`pump_source`] returned.
#[derive(Debug)]
pub enum PumpEnd {
    /// The stop flag was set.
    Stopped,
    /// The source failed; the interface is gone.
    Lost(io::Error),
}

/// Statistics collected during a pump run.
#[derive(Debug, Default)]
pub struct PumpStats {
    /// Bytes discarded during frame resyncing.
    pub discarded_bytes: u64,
    /// Number of read errors (timeouts excluded).
    pub read_errors: u64,
    /// Number of parse errors that required clearing the assembler.
    pub parse_errors: u64,
}

/// Result of running [`pump_source`].
#[derive(Debug)]
pub struct PumpOutcome {
    /// Why the pump stopped.
    pub end: PumpEnd,
    /// Counters collected during the run.
    pub stats: PumpStats,
}

/// Reads `source` until it fails or `stop` is set, calling `sink` with each assembled frame.
///
/// Garbage bytes never end the loop: the assembler resyncs, and a header it cannot
/// parse drops its buffer and increments `parse_errors`. Read timeouts (`Ok(None)`) continue
/// the loop without error. Any read error ends the pump with `PumpEnd::Lost`.
///
/// The `sink` closure receives `(serial, frame)` for each complete frame.
pub fn pump_source(
    source: &mut dyn FrameSource,
    sink: &mut dyn FnMut(&str, Bytes),
    stop: &AtomicBool,
) -> PumpOutcome {
    let serial = source.serial().to_owned();
    let mut assembler = FrameAssembler::new();
    let mut buf = vec![0u8; TRANSFER_SIZE];
    let mut stats = PumpStats::default();

    let end = loop {
        if stop.load(Ordering::Relaxed) {
            break PumpEnd::Stopped;
        }
        let n = match source.read_chunk(&mut buf) {
            Ok(Some(n)) => n,
            Ok(None) => continue,
            Err(e) => {
                stats.read_errors += 1;
                break PumpEnd::Lost(e);
            }
        };
        let frames = match assembler.push(&buf[..n]) {
            Ok(frames) => frames,
            Err(_) => {
                stats.parse_errors += 1;
                assembler.clear();
                continue;
            }
        };
        stats.discarded_bytes += assembler.take_discarded_bytes();

        for frame in frames {
            sink(&serial, frame);
        }
    };

    stats.discarded_bytes += assembler.take_discarded_bytes();

    PumpOutcome { end, stats }
}

/// Serials to open on a rescan: every candidate not currently being read.
///
/// A board that was lost and a board never seen before are treated alike.
/// Returns a sorted, deduplicated list.
pub fn serials_to_open(candidates: &[String], active: &HashSet<String>) -> Vec<String> {
    let mut wanted: Vec<String> = candidates
        .iter()
        .filter(|serial| !active.contains(*serial))
        .cloned()
        .collect();
    wanted.sort();
    wanted.dedup();
    wanted
}

/// Serials of attached FOCI trace devices, listed without claiming any interface.
///
/// # Errors
///
/// Returns `nusb::Error` if device enumeration fails.
pub fn candidate_serials() -> Result<Vec<String>, nusb::Error> {
    use crate::{TRACE_INTERFACE_CLASS, TRACE_PRODUCT_ID, TRACE_VENDOR_ID};
    use nusb::MaybeFuture;

    Ok(nusb::list_devices()
        .wait()?
        .filter(|d| {
            d.vendor_id() == TRACE_VENDOR_ID
                && d.product_id() == TRACE_PRODUCT_ID
                && d.product_string().unwrap_or_default().starts_with("FOCI ")
                && d.interfaces().any(|i| i.class() == TRACE_INTERFACE_CLASS)
        })
        .map(|d| d.serial_number().unwrap_or_default().to_owned())
        .collect())
}
