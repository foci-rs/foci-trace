use std::fs::{self, File, OpenOptions};
use std::io::{self, BufWriter, Read, Write};
use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::thread;
use std::time::{Duration, Instant};

use bytes::Bytes;
use crossbeam_channel::{Receiver, Sender};
use thiserror::Error;

use crate::args::{ListArgs, RecordArgs};
use foci_trace_capture::clock::{CaptureClock, ClockError};
use foci_trace_capture::writer::{CaptureWriter, HostLoss};
use foci_trace_proto::ProtocolError;
use foci_trace_usb::session::{FrameSource, pump_source};
use foci_trace_usb::{OpenTraceDevice, UsbTraceError, find_trace_devices};

#[derive(Debug, Error)]
pub enum RecordError {
    #[error("io error: {0}")]
    Io(#[from] io::Error),
    #[error("clock error: {0}")]
    Clock(#[from] ClockError),
    #[error("protocol error: {0}")]
    Protocol(#[from] ProtocolError),
    #[error("usb error: {0}")]
    Usb(#[from] UsbTraceError),
    #[error("no FOCI trace devices found")]
    NoTraceDevices,
    #[error("trace reader failed to start")]
    TraceReaderStartupFailed,
}

#[derive(Debug)]
pub struct CapturedFrame {
    pub device_index: u16,
    pub host_recv_ns: u64,
    pub frame: Bytes,
}

#[derive(Debug, Default)]
pub struct HostCounters {
    pub frames_written: u64,
    pub channel_drops: u64,
    pub parser_errors: u64,
    pub parser_resync_bytes: u64,
    pub io_errors: u64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReaderStartup {
    Started,
    Failed,
}

/// When a trace reader thread should stop reading.
#[derive(Debug, Clone)]
struct StopPolicy {
    /// Optional hard ceiling, independent of any stop signal.
    deadline: Option<Instant>,
    /// Grace period to keep reading past a stop signal, to drain frames
    /// still in flight over USB when the signal arrives.
    drain: Duration,
    /// Set by the writer thread when it encounters an I/O error.
    writer_failed: Arc<AtomicBool>,
}

#[derive(Debug, Default)]
struct ReaderCounters {
    channel_drops: u64,
    parser_errors: u64,
    parser_resync_bytes: u64,
    io_errors: u64,
}

pub fn run_list(args: ListArgs) -> Result<(), RecordError> {
    let devices = find_trace_devices(&args.serial)?;
    if devices.is_empty() {
        return Err(RecordError::NoTraceDevices);
    }

    for device in devices {
        println!(
            "{} product={} serial={} endpoint=0x{:02x} mps={}",
            device.info.path(),
            device.info.product,
            device.info.serial,
            device.endpoint_address,
            device.max_packet_size
        );
    }

    Ok(())
}

/// Set from `handle_stop_signal` when SIGINT or SIGTERM arrives. Reader
/// threads poll it every ~10ms (the USB read timeout already in place) and
/// stop at the next frame boundary, so the writer drains what's already
/// queued and flushes normally instead of the process dying mid-write. A
/// second signal at least `REPEAT_STOP_MIN_GAP_NS` later exits immediately,
/// for when that drain or flush is stuck.
static STOP_REQUESTED: AtomicBool = AtomicBool::new(false);
static FIRST_STOP_NS: AtomicU64 = AtomicU64::new(0);

/// `sudo` relays a signal sent to it by another process, so `pkill -f`
/// matching both `sudo` and the recorder delivers the same stop twice within
/// microseconds. Only a later repeat is an operator insisting.
const REPEAT_STOP_MIN_GAP_NS: u64 = 500_000_000;

fn monotonic_ns() -> u64 {
    let mut now = libc::timespec {
        tv_sec: 0,
        tv_nsec: 0,
    };
    // SAFETY: `clock_gettime` is async-signal-safe and only writes `now`.
    unsafe { libc::clock_gettime(libc::CLOCK_MONOTONIC, &mut now) };
    let secs = u64::try_from(now.tv_sec).unwrap_or(0);
    let nanos = u64::try_from(now.tv_nsec).unwrap_or(0);
    (secs * 1_000_000_000 + nanos).max(1)
}

extern "C" fn handle_stop_signal(signum: libc::c_int) {
    let now = monotonic_ns();
    match FIRST_STOP_NS.compare_exchange(0, now, Ordering::SeqCst, Ordering::SeqCst) {
        Ok(_) => STOP_REQUESTED.store(true, Ordering::SeqCst),
        Err(first) if now.saturating_sub(first) >= REPEAT_STOP_MIN_GAP_NS => {
            // SAFETY: `_exit` is async-signal-safe and skips every destructor,
            // so a stalled writer cannot block it.
            unsafe { libc::_exit(128 + signum) };
        }
        Err(_) => {}
    }
}

fn install_signal_handlers() {
    // SAFETY: the handler only reads the monotonic clock, updates atomics, and
    // may call `_exit`, all async-signal-safe; no allocation, locking, or I/O
    // happens in it.
    unsafe {
        libc::signal(
            libc::SIGINT,
            handle_stop_signal as *const () as libc::sighandler_t,
        );
        libc::signal(
            libc::SIGTERM,
            handle_stop_signal as *const () as libc::sighandler_t,
        );
    }
}

pub fn run_record(args: RecordArgs) -> Result<(), RecordError> {
    install_signal_handlers();

    let mut devices = find_trace_devices(&args.serial)?;
    if devices.is_empty() {
        return Err(RecordError::NoTraceDevices);
    }

    warmup(
        &mut devices,
        args.packet_size,
        args.warmup_s,
        &STOP_REQUESTED,
    );

    let clock = CaptureClock::new()?;
    let output = create_capture_output(&args.output)?;
    let mut writer = CaptureWriter::new(output, &clock)?;
    for (index, device) in devices.iter().enumerate() {
        writer.write_device_table(
            u16::try_from(index).expect("trace device index fits u16"),
            clock.host_recv_ns()?,
            device.info.path(),
            &device.info.product,
            &device.info.serial,
            b"",
        )?;
    }

    let (tx, rx) = crossbeam_channel::bounded(4096);
    let (startup_tx, startup_rx) = crossbeam_channel::bounded(devices.len());
    let writer_failed = Arc::new(AtomicBool::new(false));
    let stop_policy = StopPolicy {
        deadline: (args.duration_s > 0.0)
            .then(|| Instant::now() + Duration::from_secs_f64(args.duration_s)),
        drain: Duration::from_secs_f64(args.drain_s.max(0.0)),
        writer_failed: Arc::clone(&writer_failed),
    };
    let reader_count = devices.len();
    let mut handles = Vec::new();
    for (index, device) in devices.into_iter().enumerate() {
        let tx = tx.clone();
        let startup_tx = startup_tx.clone();
        let clock = clock.clone();
        let stop_policy = stop_policy.clone();
        let packet_size = args.packet_size.max(device.max_packet_size);
        handles.push(thread::spawn(move || {
            read_device_loop(
                u16::try_from(index).expect("trace device index fits u16"),
                device,
                packet_size,
                stop_policy,
                clock,
                tx,
                startup_tx,
            )
        }));
    }
    drop(tx);
    drop(startup_tx);

    wait_for_reader_startups_then_write_ready(
        startup_rx,
        reader_count,
        args.ready_file.as_deref(),
        &args.output,
        &STOP_REQUESTED,
    )?;

    let mut counters = HostCounters::default();
    let writer_result = drain_writer(rx, &mut writer, &mut counters, Arc::clone(&writer_failed));

    // Collect per-device counters from reader threads
    let mut per_device_counters = Vec::new();
    for handle in handles {
        if let Ok(reader) = handle.join() {
            per_device_counters.push(reader);
            counters.channel_drops += per_device_counters.last().unwrap().channel_drops;
            counters.parser_errors += per_device_counters.last().unwrap().parser_errors;
            counters.parser_resync_bytes += per_device_counters.last().unwrap().parser_resync_bytes;
            counters.io_errors += per_device_counters.last().unwrap().io_errors;
        }
    }

    // Write host loss records for devices with nonzero counters
    let interval_start_ns = clock.start_mono_ns();
    let interval_end_ns = clock.host_recv_ns()?;
    for (device_index, reader_counters) in per_device_counters.iter().enumerate() {
        if reader_counters.channel_drops > 0
            || reader_counters.parser_resync_bytes > 0
            || reader_counters.io_errors > 0
        {
            let loss = HostLoss {
                channel_drops: reader_counters.channel_drops,
                resync_bytes: reader_counters.parser_resync_bytes,
                usb_errors: reader_counters.io_errors,
            };
            writer.write_host_loss(
                u16::try_from(device_index).expect("device index fits u16"),
                interval_start_ns,
                interval_end_ns,
                loss,
            )?;
        }
    }

    writer.flush()?;
    writer_result?;
    eprintln!(
        "frames_written={} host_channel_drops={} parser_errors={} \
         parser_resync_bytes={} usb_io_errors={}",
        counters.frames_written,
        counters.channel_drops,
        counters.parser_errors,
        counters.parser_resync_bytes,
        counters.io_errors
    );

    Ok(())
}

pub fn create_capture_output(path: &Path) -> io::Result<BufWriter<File>> {
    create_parent_dir(path)?;
    OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(path)
        .map(BufWriter::new)
}

pub fn write_ready_file(ready_file: Option<&Path>, output: &Path) -> io::Result<()> {
    if let Some(path) = ready_file {
        create_parent_dir(path)?;
        let mut file = File::create(path)?;
        writeln!(file, "{}", output.display())?;
    }
    println!("recording started: {}", output.display());

    Ok(())
}

/// Wait for every reader to start, then announce the capture as live.
///
/// Nothing is announced when `stop_requested` is already set: a capture that
/// is stopping must not look live to a wrapper waiting on `ready_file`.
///
/// # Errors
///
/// Returns `TraceReaderStartupFailed` if any reader fails to start, or an I/O
/// error if the ready file cannot be written.
pub fn wait_for_reader_startups_then_write_ready(
    startup_rx: Receiver<ReaderStartup>,
    expected_readers: usize,
    ready_file: Option<&Path>,
    output: &Path,
    stop_requested: &AtomicBool,
) -> Result<(), RecordError> {
    for _ in 0..expected_readers {
        match startup_rx.recv() {
            Ok(ReaderStartup::Started) => {}
            Ok(ReaderStartup::Failed) | Err(_) => {
                return Err(RecordError::TraceReaderStartupFailed);
            }
        }
    }
    if !stop_requested.load(Ordering::SeqCst) {
        write_ready_file(ready_file, output)?;
    }
    Ok(())
}

fn create_parent_dir(path: &Path) -> io::Result<()> {
    if let Some(parent) = path.parent()
        && !parent.as_os_str().is_empty()
    {
        fs::create_dir_all(parent)?;
    }

    Ok(())
}

fn warmup(
    devices: &mut [OpenTraceDevice],
    packet_size: usize,
    warmup_s: f64,
    stop_requested: &AtomicBool,
) {
    if warmup_s <= 0.0 {
        return;
    }

    let deadline = Instant::now() + Duration::from_secs_f64(warmup_s);
    let mut scratch = vec![0u8; packet_size];
    while Instant::now() < deadline && !stop_requested.load(Ordering::SeqCst) {
        for device in devices.iter_mut() {
            if let Ok(mut reader) = device.bulk_reader(packet_size, Duration::from_millis(10)) {
                let _ = reader.read(&mut scratch);
            }
        }
    }
}

/// Decide whether a trace reader thread should stop this iteration.
///
/// A stop signal does not stop reading immediately: the firmware's trace
/// queue can still have frames in flight over USB at the instant a caller
/// signals this process (e.g. right when a wrapped command's response
/// returns), so reading continues for `drain` past the first observed stop
/// request to catch them, mirroring the pre-roll `warmup` on the other end
/// of a capture. A duration-based `deadline` stops reading regardless of any
/// stop signal.
fn should_stop_reading(
    stop_requested: bool,
    stop_observed_at: &mut Option<Instant>,
    deadline: Option<Instant>,
    drain: Duration,
    now: Instant,
) -> bool {
    if stop_requested && stop_observed_at.is_none() {
        *stop_observed_at = Some(now);
    }
    if let Some(observed) = *stop_observed_at
        && now >= observed + drain
    {
        return true;
    }
    deadline.is_some_and(|deadline| now >= deadline)
}

/// A [`FrameSource`] wrapper around a USB bulk reader that respects the recorder's
/// stop policy.
///
/// When `should_stop_reading` or `writer_failed` signals a stop, `read_chunk` sets
/// the shared `pump_stop` flag and returns `Ok(None)` so [`pump_source`] observes
/// the stop at its next iteration.
struct RecorderFrameSource<'a, R> {
    serial: String,
    reader: R,
    stop_policy: &'a StopPolicy,
    pump_stop: Arc<AtomicBool>,
    stop_observed_at: Option<Instant>,
}

impl<'a, R: Read + Send> FrameSource for RecorderFrameSource<'a, R> {
    fn serial(&self) -> &str {
        &self.serial
    }

    fn read_chunk(&mut self, buf: &mut [u8]) -> io::Result<Option<usize>> {
        if should_stop_reading(
            STOP_REQUESTED.load(Ordering::SeqCst),
            &mut self.stop_observed_at,
            self.stop_policy.deadline,
            self.stop_policy.drain,
            Instant::now(),
        ) || self.stop_policy.writer_failed.load(Ordering::SeqCst)
        {
            self.pump_stop.store(true, Ordering::SeqCst);
            return Ok(None);
        }

        match self.reader.read(buf) {
            Ok(n) => Ok(Some(n)),
            Err(e) if e.kind() == io::ErrorKind::TimedOut => Ok(None),
            Err(e) => Err(e),
        }
    }
}

fn read_device_loop(
    device_index: u16,
    device: OpenTraceDevice,
    packet_size: usize,
    stop_policy: StopPolicy,
    clock: CaptureClock,
    tx: Sender<CapturedFrame>,
    startup_tx: Sender<ReaderStartup>,
) -> ReaderCounters {
    let mut counters = ReaderCounters::default();
    let reader = match device.bulk_reader(packet_size, Duration::from_millis(10)) {
        Ok(reader) => {
            let _ = startup_tx.send(ReaderStartup::Started);
            reader
        }
        Err(_) => {
            let _ = startup_tx.send(ReaderStartup::Failed);
            counters.io_errors += 1;
            return counters;
        }
    };

    let pump_stop = Arc::new(AtomicBool::new(false));
    let mut source = RecorderFrameSource {
        serial: device.info.serial.clone(),
        reader,
        stop_policy: &stop_policy,
        pump_stop: Arc::clone(&pump_stop),
        stop_observed_at: None,
    };

    let mut sink = |_serial: &str, frame: Bytes| {
        let host_recv_ns = match clock.host_recv_ns() {
            Ok(value) => value,
            Err(_) => return,
        };
        if tx
            .try_send(CapturedFrame {
                device_index,
                host_recv_ns,
                frame,
            })
            .is_err()
        {
            counters.channel_drops += 1;
        }
    };

    let outcome = pump_source(&mut source, &mut sink, &pump_stop);
    counters.parser_resync_bytes += outcome.stats.discarded_bytes;
    counters.parser_errors += outcome.stats.parse_errors;
    counters.io_errors += outcome.stats.read_errors;

    counters
}

pub fn drain_writer<W: Write>(
    rx: Receiver<CapturedFrame>,
    writer: &mut CaptureWriter<W>,
    counters: &mut HostCounters,
    writer_failed: Arc<AtomicBool>,
) -> Result<(), RecordError> {
    for frame in rx {
        if let Err(err) =
            writer.write_firmware_frame(frame.device_index, frame.host_recv_ns, &frame.frame)
        {
            writer_failed.store(true, Ordering::SeqCst);
            return Err(err.into());
        }
        counters.frames_written += 1;
    }

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sigint_sets_stop_requested() {
        install_signal_handlers();
        unsafe {
            libc::raise(libc::SIGINT);
        }
        assert!(STOP_REQUESTED.load(Ordering::SeqCst));
    }

    fn child_exit_status_after_raising(gaps_between_signals: &[Duration]) -> libc::c_int {
        // SAFETY: the child only calls async-signal-safe functions (signal,
        // raise, nanosleep, _exit) and touches atomics before exiting, so
        // forking a multithreaded test process is sound here.
        unsafe {
            let pid = libc::fork();
            assert!(pid >= 0, "fork failed");
            if pid == 0 {
                STOP_REQUESTED.store(false, Ordering::SeqCst);
                FIRST_STOP_NS.store(0, Ordering::SeqCst);
                install_signal_handlers();
                libc::raise(libc::SIGINT);
                for gap in gaps_between_signals {
                    let pause = libc::timespec {
                        tv_sec: 0,
                        tv_nsec: libc::c_long::try_from(gap.as_nanos()).unwrap_or(0),
                    };
                    libc::nanosleep(&pause, std::ptr::null_mut());
                    libc::raise(libc::SIGINT);
                }
                libc::_exit(0);
            }
            let mut status = 0;
            assert_eq!(libc::waitpid(pid, &mut status, 0), pid);
            assert!(libc::WIFEXITED(status), "child did not exit normally");
            libc::WEXITSTATUS(status)
        }
    }

    #[test]
    fn first_stop_signal_lets_the_recorder_finish() {
        assert_eq!(child_exit_status_after_raising(&[]), 0);
    }

    #[test]
    fn immediate_duplicate_stop_signal_is_ignored() {
        assert_eq!(child_exit_status_after_raising(&[Duration::ZERO]), 0);
    }

    #[test]
    fn later_second_stop_signal_force_quits() {
        assert_eq!(
            child_exit_status_after_raising(&[Duration::from_millis(600)]),
            128 + libc::SIGINT
        );
    }

    #[test]
    fn should_stop_reading_drains_past_a_stop_signal_before_stopping() {
        let start = Instant::now();
        let drain = Duration::from_millis(300);
        let mut stop_observed_at = None;

        assert!(
            !should_stop_reading(false, &mut stop_observed_at, None, drain, start),
            "no stop requested and no deadline must keep reading"
        );

        assert!(
            !should_stop_reading(true, &mut stop_observed_at, None, drain, start),
            "a fresh stop request must not stop immediately"
        );
        assert!(
            !should_stop_reading(
                true,
                &mut stop_observed_at,
                None,
                drain,
                start + Duration::from_millis(299)
            ),
            "still inside the drain window"
        );
        assert!(
            should_stop_reading(
                true,
                &mut stop_observed_at,
                None,
                drain,
                start + Duration::from_millis(300)
            ),
            "drain window elapsed"
        );
    }

    #[test]
    fn should_stop_reading_still_honors_an_earlier_duration_deadline() {
        let start = Instant::now();
        let deadline = start + Duration::from_millis(50);
        let mut stop_observed_at = None;

        assert!(
            !should_stop_reading(
                false,
                &mut stop_observed_at,
                Some(deadline),
                Duration::from_secs(5),
                start
            ),
            "deadline not yet reached"
        );
        assert!(
            should_stop_reading(
                false,
                &mut stop_observed_at,
                Some(deadline),
                Duration::from_secs(5),
                start + Duration::from_millis(50)
            ),
            "duration deadline reached, independent of any stop signal"
        );
    }

    #[test]
    fn recorder_frame_source_maps_timeout_to_ok_none() {
        struct TimeoutReader;
        impl Read for TimeoutReader {
            fn read(&mut self, _buf: &mut [u8]) -> io::Result<usize> {
                Err(io::Error::from(io::ErrorKind::TimedOut))
            }
        }

        let stop_policy = StopPolicy {
            deadline: None,
            drain: Duration::from_secs(1),
            writer_failed: Arc::new(AtomicBool::new(false)),
        };
        let pump_stop = Arc::new(AtomicBool::new(false));
        let mut source = RecorderFrameSource {
            serial: "test".to_string(),
            reader: TimeoutReader,
            stop_policy: &stop_policy,
            pump_stop,
            stop_observed_at: None,
        };

        let mut buf = [0u8; 64];
        let result = source.read_chunk(&mut buf);
        assert!(result.is_ok());
        assert_eq!(result.unwrap(), None);
    }

    #[test]
    fn recorder_frame_source_surfaces_read_errors() {
        struct FailingReader;
        impl Read for FailingReader {
            fn read(&mut self, _buf: &mut [u8]) -> io::Result<usize> {
                Err(io::Error::other("device lost"))
            }
        }

        let stop_policy = StopPolicy {
            deadline: None,
            drain: Duration::from_secs(1),
            writer_failed: Arc::new(AtomicBool::new(false)),
        };
        let pump_stop = Arc::new(AtomicBool::new(false));
        let mut source = RecorderFrameSource {
            serial: "test".to_string(),
            reader: FailingReader,
            stop_policy: &stop_policy,
            pump_stop,
            stop_observed_at: None,
        };

        let mut buf = [0u8; 64];
        let result = source.read_chunk(&mut buf);
        assert!(result.is_err());
    }

    #[test]
    fn recorder_frame_source_sets_stop_flag_on_deadline() {
        struct SlowReader;
        impl Read for SlowReader {
            fn read(&mut self, _buf: &mut [u8]) -> io::Result<usize> {
                std::thread::sleep(Duration::from_millis(10));
                Ok(0)
            }
        }

        let deadline = Instant::now();
        let stop_policy = StopPolicy {
            deadline: Some(deadline),
            drain: Duration::from_secs(1),
            writer_failed: Arc::new(AtomicBool::new(false)),
        };
        let pump_stop = Arc::new(AtomicBool::new(false));
        let mut source = RecorderFrameSource {
            serial: "test".to_string(),
            reader: SlowReader,
            stop_policy: &stop_policy,
            pump_stop: Arc::clone(&pump_stop),
            stop_observed_at: None,
        };

        std::thread::sleep(Duration::from_millis(20));
        let mut buf = [0u8; 64];
        let result = source.read_chunk(&mut buf);
        assert!(result.is_ok());
        assert_eq!(result.unwrap(), None);
        assert!(pump_stop.load(Ordering::SeqCst));
    }

    #[test]
    fn recorder_frame_source_sets_stop_flag_on_writer_failure() {
        struct PassthroughReader;
        impl Read for PassthroughReader {
            fn read(&mut self, _buf: &mut [u8]) -> io::Result<usize> {
                Ok(0)
            }
        }

        let writer_failed = Arc::new(AtomicBool::new(false));
        let stop_policy = StopPolicy {
            deadline: None,
            drain: Duration::from_secs(1),
            writer_failed: Arc::clone(&writer_failed),
        };
        let pump_stop = Arc::new(AtomicBool::new(false));
        let mut source = RecorderFrameSource {
            serial: "test".to_string(),
            reader: PassthroughReader,
            stop_policy: &stop_policy,
            pump_stop: Arc::clone(&pump_stop),
            stop_observed_at: None,
        };

        writer_failed.store(true, Ordering::SeqCst);
        let mut buf = [0u8; 64];
        let result = source.read_chunk(&mut buf);
        assert!(result.is_ok());
        assert_eq!(result.unwrap(), None);
        assert!(pump_stop.load(Ordering::SeqCst));
    }
}
