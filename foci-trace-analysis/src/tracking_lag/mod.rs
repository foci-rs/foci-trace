//! Cruise-phase tracking lag and the sampler-overrun budget.
//!
//! Steady cruise is segmented from the chip's own velocity reading and scored by the chip
//! position error as a direction-normalized time-equivalent lag. Runs end at every continuity
//! boundary (sequence gap, firmware drop flag, reboot; any frame type) and at a timestamp gap
//! between valid frames; host-loss intervals do not end a run. A late or duplicate frame is not
//! a boundary, so such a capture can differ from the Python analyzer, which split runs at any
//! sequence that was not exactly one past the previous frame.

mod runs;
mod sampler_budget;
mod window;

use crate::config::Config;
use crate::ingest::Ingested;
use crate::ingest::device::DeviceTrace;
use crate::ingest::traces::CriticalObs;

/// Slowest chip velocity in rpm that counts as motion.
pub const MIN_SPEED_RPM: f64 = 5.0;
/// Fraction of the reference speed that still counts as cruise.
pub const CRUISE_BAND: f64 = 0.05;
/// Milliseconds trimmed from both ends of the in-band span.
pub const TRIM_MS: f64 = 50.0;
/// Shortest cruise window in milliseconds.
pub const MIN_WINDOW_MS: f64 = 200.0;
/// Fewest valid frames a cruise window may hold.
pub const MIN_VALID_FRAMES: usize = 20;
/// Median frame interval in milliseconds above which a segment is sparse.
pub const SPARSE_INTERVAL_MS: f64 = 2.0;
/// Longest valid-to-valid gap in milliseconds inside one run.
pub const GAP_MS: f64 = 50.0;
/// A gap also ends a run above this multiple of the run's median interval.
pub const GAP_MULTIPLIER: f64 = 5.0;
/// Milliseconds after the last motion frame that the closing status frame must be at or past.
pub const BRACKET_MS: f64 = 200.0;
/// Position units per motor revolution.
pub const UNITS_PER_REV: u32 = 65_536;
/// Oldest protocol version whose critical frames carry the chip position error.
pub const MIN_TRACKING_LAG_PROTOCOL: u8 = 22;

/// Sampler-overrun threshold in cycles per board product string.
pub const BOARD_THRESHOLD_CYCLES: &[(&str, u32)] = &[
    ("FOCI OpenFFBoard", 120_000),
    ("FOCI Ouroboros", 372_000),
    ("FOCI OpenFFBoard (trace)", 120_000),
    ("FOCI Ouroboros (trace)", 372_000),
];

/// Identity of one servo channel within one device and boot.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, serde::Serialize)]
pub struct ChannelKey {
    /// Device index within the capture.
    pub device_index: u16,
    /// Source index of the channel.
    pub source_index: u8,
    /// Boot the channel's frames belong to.
    pub boot_id: u32,
}

/// One steady-cruise window and the tracking lag measured across it.
#[derive(Debug, Clone, PartialEq, serde::Serialize)]
pub struct CruiseSegment {
    /// Channel the window belongs to.
    pub channel: ChannelKey,
    /// Window start in device milliseconds.
    pub start_ms: f64,
    /// Window end in device milliseconds.
    pub end_ms: f64,
    /// Frames with a valid sample in the window.
    pub valid_frames: usize,
    /// Frames in the window whose SPI read failed.
    pub excluded_frames: usize,
    /// Median chip velocity in rpm.
    pub speed_rpm: f64,
    /// Median velocity feedforward offset over the median speed; `None` for a zero offset.
    pub offset_ratio: Option<f64>,
    /// Whether any valid frame had its velocity feedforward clamped.
    pub clamped: bool,
    /// Median position error in position units.
    pub error_median_units: f64,
    /// Inter-quartile range of the position error in position units.
    pub error_iqr_units: f64,
    /// Median position error as milliseconds of travel at the cruise speed, signed by direction.
    pub lag_ms: f64,
    /// Median interval between the window's frames in milliseconds.
    pub interval_median_ms: f64,
    /// Largest interval between the window's frames in milliseconds.
    pub interval_max_ms: f64,
    /// Whether the median interval exceeds [`SPARSE_INTERVAL_MS`].
    pub sparse: bool,
    /// Median position error in millimetres; present only when `mm_per_rev` is configured.
    pub mm: Option<f64>,
}

/// Why a motion run did not yield a cruise segment.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "snake_case")]
pub enum SkipReason {
    /// Fewer than two valid frames, or fewer than [`MIN_VALID_FRAMES`] in the window.
    FewValidFrames,
    /// The trimmed window is shorter than [`MIN_WINDOW_MS`] or empty.
    ShortWindow,
    /// A continuity boundary ended the run.
    Boundary,
    /// A timestamp gap ended the run.
    Gap,
}

impl SkipReason {
    /// The reason as the reference dump spells it.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::FewValidFrames => "few_valid_frames",
            Self::ShortWindow => "short_window",
            Self::Boundary => "boundary",
            Self::Gap => "gap",
        }
    }
}

/// A motion run that did not qualify as a measurable cruise window.
#[derive(Debug, Clone, PartialEq, serde::Serialize)]
pub struct SkippedRun {
    /// Channel the run belongs to.
    pub channel: ChannelKey,
    /// First frame of the run in device milliseconds.
    pub start_ms: f64,
    /// Last frame of the run in device milliseconds.
    pub end_ms: f64,
    /// Why the run was skipped.
    pub reason: SkipReason,
}

/// Why a device's sampler budget could not be bracketed.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "snake_case")]
pub enum UnbracketedReason {
    /// No board status frame carried the sampler counters.
    NoBoardStatusSource,
    /// No valid frame moved at or above the minimum speed.
    NoMotion,
    /// The device rebooted during the capture.
    RebootDuringCapture,
    /// No board status frame precedes the motion.
    NoStatusBeforeMotion,
    /// No board status frame follows the motion by [`BRACKET_MS`].
    NoStatusAfterMotion,
}

impl UnbracketedReason {
    /// The reason as the reference dump spells it.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::NoBoardStatusSource => "no board status source",
            Self::NoMotion => "no motion",
            Self::RebootDuringCapture => "reboot during capture",
            Self::NoStatusBeforeMotion => "no status before motion",
            Self::NoStatusAfterMotion => "no status 200 ms after motion",
        }
    }
}

/// Sampler-overrun verdict for one device.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct SamplerBudget {
    /// Device index within the capture.
    pub device_index: u16,
    /// Why the budget is unbracketed; `None` when bracketed.
    pub reason: Option<UnbracketedReason>,
    /// Boot-lifetime maximum SPI sample cycles at the closing status frame.
    pub max_spi_sample_cycles: Option<u32>,
    /// Deadline-pressure count growth across the bracket.
    pub pressure_delta: Option<i64>,
    /// Overrun threshold of the device's board, when the product is known.
    pub threshold_cycles: Option<u32>,
    /// Boot-lifetime maximum SPI sample cycles at the opening status frame.
    pub max_before_motion: Option<u32>,
}

impl SamplerBudget {
    /// Whether the status frames bracket the device's motion.
    pub fn bracketed(&self) -> bool {
        self.reason.is_none()
    }

    /// Whether no sample crossed the threshold during this capture.
    ///
    /// `max_spi_sample_cycles` is a boot-lifetime maximum, so it can carry an earlier capture's
    /// overrun; only the pressure-count delta is scoped to this capture.
    pub fn within_budget(&self) -> Option<bool> {
        if !self.bracketed() {
            return None;
        }
        self.pressure_delta.map(|delta| delta == 0)
    }
}

/// Everything the tracking-lag pass derived from one capture.
#[derive(Debug, Clone, PartialEq, Default, serde::Serialize)]
pub struct TrackingLagReport {
    /// Why tracking lag is unavailable, when a frame predates [`MIN_TRACKING_LAG_PROTOCOL`].
    pub refused: Option<String>,
    /// Measured cruise windows in channel order.
    pub segments: Vec<CruiseSegment>,
    /// Runs that were not measurable, in channel order.
    pub skipped: Vec<SkippedRun>,
    /// One sampler budget per device that sent frames, by device index.
    pub budgets: Vec<SamplerBudget>,
}

/// Critical frames of every channel, channels in order of first appearance in the capture.
fn channel_streams(ingested: &Ingested) -> Vec<(ChannelKey, Vec<&CriticalObs>)> {
    ingested
        .critical_channel_order
        .iter()
        .map(|&(device_index, source_index, boot_id)| {
            let key = ChannelKey {
                device_index,
                source_index,
                boot_id,
            };
            let frames = ingested.devices[&device_index]
                .boots
                .iter()
                .filter(|boot| boot.boot_id == boot_id)
                .flat_map(|boot| &boot.critical)
                .filter(|frame| frame.source_key.index == source_index)
                .collect();
            (key, frames)
        })
        .collect()
}

/// Sorted ticks of the continuity boundaries filed under `boot_id`.
fn boundary_ticks(device: &DeviceTrace, boot_id: u32) -> Vec<u64> {
    let mut ticks: Vec<u64> = device
        .boundaries
        .iter()
        .filter(|boundary| boundary.boot_id == boot_id)
        .map(|boundary| boundary.tick)
        .collect();
    ticks.sort_unstable();
    ticks
}

/// Measure cruise tracking lag and the sampler budget across an ingested capture.
pub fn tracking_lag(ingested: &Ingested, config: &Config) -> TrackingLagReport {
    let old_version = ingested
        .protocol_versions_seen
        .iter()
        .copied()
        .find(|&version| version < MIN_TRACKING_LAG_PROTOCOL);
    if let Some(version) = old_version {
        return TrackingLagReport {
            refused: Some(format!(
                "protocol {version} predates the chip position error"
            )),
            ..TrackingLagReport::default()
        };
    }

    let mut report = TrackingLagReport::default();
    for (channel, stream) in channel_streams(ingested) {
        let device = &ingested.devices[&channel.device_index];
        let ticks_per_ms = f64::from(device.clock_hz) / 1000.0;
        let boundaries = boundary_ticks(device, channel.boot_id);
        for run in runs::motion_runs(&stream, &boundaries, ticks_per_ms) {
            match window::run_outcome(channel, &run, ticks_per_ms, config.mm_per_rev) {
                Ok(segment) => report.segments.push(segment),
                Err(skipped) => report.skipped.push(skipped),
            }
        }
    }
    report.budgets = ingested
        .devices
        .values()
        .filter(|device| !device.frame_counts.is_empty())
        .map(|device| sampler_budget::sampler_budget(device, f64::from(device.clock_hz) / 1000.0))
        .collect();
    report
}
