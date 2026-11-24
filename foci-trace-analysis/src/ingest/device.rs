//! One device's accumulated trace: identity, clock, continuity counters and per-boot traces.

use std::collections::BTreeMap;

use foci_trace_proto::{FrameHeader, Metadata, MetadataSource};

use crate::report::{DeviceReport, HostLossReport};

use super::boot::BootTrace;
use super::continuity::{
    Boundary, BoundaryKind, FLAG_DROP_GAP_BEFORE_THIS_FRAME, SequenceStep, SequenceTracker,
};
use super::steady::SteadyStats;
use super::traces::{CriticalObs, SourceKey, StatusCounters};

/// Clock frequency assumed when the device never sent usable metadata.
pub const DEFAULT_CLOCK_HZ: u32 = 84_000_000;

/// Source of the preferred status counters, in order of preference.
const PREFERRED_STATUS_SOURCES: [SourceKey; 3] = [
    SourceKey {
        kind: 2,
        index: 255,
    },
    SourceKey {
        kind: 0,
        index: 255,
    },
    SourceKey { kind: 1, index: 0 },
];

/// Identity strings from the capture's device table.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct DeviceInfo {
    /// USB path.
    pub usb_path: String,
    /// Product string.
    pub product: String,
    /// Serial number string.
    pub serial: String,
}

/// Host-side loss counters summed over a device's loss records.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct HostLossTotals {
    /// Frames dropped by channel overflow.
    pub channel_drops: u64,
    /// Bytes discarded while resynchronizing.
    pub resync_bytes: u64,
    /// USB read errors.
    pub usb_errors: u64,
}

/// One host-loss record. Reported only; it does not split any analysis window.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct HostLossInterval {
    /// Interval start in host nanoseconds.
    pub start_ns: u64,
    /// Interval end in host nanoseconds.
    pub end_ns: u64,
    /// Counters for the interval.
    pub totals: HostLossTotals,
}

/// Everything ingest learned about one device.
#[derive(Debug, Clone, PartialEq)]
pub struct DeviceTrace {
    /// Device index within the capture.
    pub index: u16,
    /// Device table identity.
    pub info: DeviceInfo,
    /// Serial number from the metadata frame; empty when none arrived.
    pub metadata_serial: String,
    /// Source labels from the metadata frame.
    pub source_labels: Vec<String>,
    /// Device tick frequency.
    pub clock_hz: u32,
    /// True when no usable metadata frame set the clock and [`DEFAULT_CLOCK_HZ`] applies.
    pub clock_defaulted: bool,
    /// Protocol version of the first frame.
    pub protocol_version: Option<u8>,
    /// Steady-state start in seconds; zero until the first frame arrives.
    pub steady_after_s: f64,
    /// Tick of the first frame, the origin of relative time.
    pub first_timestamp_ticks: Option<u64>,
    /// Observations partitioned by boot, in order of first appearance.
    pub boots: Vec<BootTrace>,
    /// Frames seen per frame type.
    pub frame_counts: BTreeMap<u8, u64>,
    /// Indices into `boots` of boots holding critical frames, in order of first critical arrival.
    pub critical_boot_order: Vec<usize>,
    /// Sources that sent critical frames, in order of first appearance.
    pub critical_source_keys: Vec<SourceKey>,
    /// First status counters per source.
    pub status_first: BTreeMap<SourceKey, StatusCounters>,
    /// Last status counters per source.
    pub status_last: BTreeMap<SourceKey, StatusCounters>,
    /// Steady-state counters and ranges.
    pub steady: SteadyStats,
    /// Records that failed to decode, plus frames of an unsupported protocol version.
    pub decode_errors: u64,
    /// Host-side loss totals.
    pub host_loss: HostLossTotals,
    /// Individual host-loss records in arrival order.
    pub host_loss_intervals: Vec<HostLossInterval>,
    /// Frames missing according to the sequence rule.
    pub missing_frames: u64,
    /// Number of gaps per gap size (missing frames).
    pub sequence_gaps: BTreeMap<u32, u64>,
    /// Frames repeating the previous sequence number.
    pub duplicate_frames: u64,
    /// Continuity breaks in arrival order.
    pub boundaries: Vec<Boundary>,
    sequence: SequenceTracker,
}

impl DeviceTrace {
    /// An empty trace for device `index` with the default clock.
    pub fn new(index: u16) -> Self {
        Self {
            index,
            info: DeviceInfo::default(),
            metadata_serial: String::new(),
            source_labels: Vec::new(),
            clock_hz: DEFAULT_CLOCK_HZ,
            clock_defaulted: true,
            protocol_version: None,
            steady_after_s: 0.0,
            first_timestamp_ticks: None,
            boots: Vec::new(),
            frame_counts: BTreeMap::new(),
            critical_boot_order: Vec::new(),
            critical_source_keys: Vec::new(),
            status_first: BTreeMap::new(),
            status_last: BTreeMap::new(),
            steady: SteadyStats::default(),
            decode_errors: 0,
            host_loss: HostLossTotals::default(),
            host_loss_intervals: Vec::new(),
            missing_frames: 0,
            sequence_gaps: BTreeMap::new(),
            duplicate_frames: 0,
            boundaries: Vec::new(),
            sequence: SequenceTracker::default(),
        }
    }

    /// Seconds from the first frame to `ticks` at the current clock; negative when earlier.
    pub fn relative_seconds(&self, ticks: u64) -> f64 {
        let origin = self.first_timestamp_ticks.unwrap_or(ticks);
        (i128::from(ticks) - i128::from(origin)) as f64 / f64::from(self.clock_hz)
    }

    /// Whether a frame at `ticks` is at or after the steady-state start.
    pub fn is_steady(&self, ticks: u64) -> bool {
        self.relative_seconds(ticks) >= self.steady_after_s
    }

    /// The partition for `boot_id`, created on first use.
    pub fn boot_mut(&mut self, boot_id: u32) -> &mut BootTrace {
        let position = match self.boots.iter().position(|boot| boot.boot_id == boot_id) {
            Some(position) => position,
            None => {
                self.boots.push(BootTrace::new(boot_id));
                self.boots.len() - 1
            }
        };
        &mut self.boots[position]
    }

    /// Store a critical observation on its boot, noting the boot's first critical arrival.
    pub fn push_critical(&mut self, boot_id: u32, obs: CriticalObs) {
        let boot = self.boot_mut(boot_id);
        let first = boot.critical.is_empty();
        boot.critical.push(obs);
        if first {
            let position = self
                .boots
                .iter()
                .position(|boot| boot.boot_id == boot_id)
                .expect("boot_mut created the boot");
            self.critical_boot_order.push(position);
        }
    }

    /// Account for one firmware frame header: protocol, counts, origin and continuity.
    pub fn observe_header(&mut self, header: &FrameHeader, steady_after_s: f64) {
        self.protocol_version.get_or_insert(header.protocol_version);
        *self.frame_counts.entry(header.frame_type).or_default() += 1;
        self.steady_after_s = steady_after_s;
        self.first_timestamp_ticks
            .get_or_insert(header.timestamp_ticks);
        let step = self.sequence.observe(header.sequence, header.boot_id);
        let mut boundary = |kind| {
            self.boundaries.push(Boundary {
                tick: header.timestamp_ticks,
                boot_id: header.boot_id,
                frame_type: header.frame_type,
                kind,
            });
        };
        if header.flags & FLAG_DROP_GAP_BEFORE_THIS_FRAME != 0 {
            boundary(BoundaryKind::DropFlag);
        }
        match step {
            SequenceStep::Gap { missing } => {
                boundary(BoundaryKind::SequenceGap { missing });
                self.missing_frames += u64::from(missing);
                *self.sequence_gaps.entry(missing).or_default() += 1;
            }
            SequenceStep::BootChange => boundary(BoundaryKind::BootChange),
            SequenceStep::Duplicate => self.duplicate_frames += 1,
            SequenceStep::Start | SequenceStep::Next | SequenceStep::Late => {}
        }
    }

    /// Record a source in the critical source list on first sight.
    pub fn note_critical_source(&mut self, source: SourceKey) {
        if !self.critical_source_keys.contains(&source) {
            self.critical_source_keys.push(source);
        }
    }

    /// Apply a metadata frame: clock, serial and source labels.
    ///
    /// A zero clock is ignored so the default stays in force and no division by zero can occur.
    pub fn apply_metadata(&mut self, metadata: &Metadata) {
        match metadata {
            Metadata::Supported(supported) => {
                if supported.clock_freq != 0 {
                    self.clock_hz = supported.clock_freq;
                    self.clock_defaulted = false;
                }
                self.metadata_serial.clone_from(&supported.serial);
                self.source_labels = supported.sources.iter().map(source_label).collect();
            }
            Metadata::Unsupported { .. } => {
                self.metadata_serial.clear();
                self.source_labels.clear();
            }
        }
    }

    /// The report fields this device's ingest determines.
    pub fn report(&self) -> DeviceReport {
        DeviceReport {
            device_index: self.index,
            usb_path: self.info.usb_path.clone(),
            product: self.info.product.clone(),
            serial: self.info.serial.clone(),
            metadata_serial: self.metadata_serial.clone(),
            source_labels: self.source_labels.clone(),
            clock_hz: self.clock_hz,
            clock_defaulted: self.clock_defaulted,
            critical_source_keys: self
                .critical_source_keys
                .iter()
                .map(|key| (key.kind, key.index))
                .collect(),
            frame_counts: self.frame_counts.clone(),
            missing_frames: self.missing_frames,
            sequence_gaps: self.sequence_gaps.clone(),
            duplicate_frames: self.duplicate_frames,
            status_deltas: self
                .status_deltas()
                .into_iter()
                .map(|(name, delta)| (name.to_string(), delta))
                .collect(),
            steady_after_s: self.steady_after_s,
            steady_samples: self.steady.samples,
            voltage_limited_samples: self.steady.voltage_limited_samples,
            ranges: self
                .steady
                .ranges
                .iter()
                .map(|(&name, &range)| (name.to_string(), range))
                .collect(),
            decode_errors: self.decode_errors,
            host_loss: HostLossReport {
                channel_drops: self.host_loss.channel_drops,
                resync_bytes: self.host_loss.resync_bytes,
                usb_errors: self.host_loss.usb_errors,
            },
            motion_segments: Vec::new(),
        }
    }

    /// Record status counters for `source`, keeping the first and the latest.
    pub fn record_status(&mut self, source: SourceKey, counters: StatusCounters) {
        self.status_first
            .entry(source)
            .or_insert_with(|| counters.clone());
        self.status_last.insert(source, counters);
    }

    /// Per-counter growth between the first and last status frame of the preferred source.
    ///
    /// The preferred source is USB, then board, then FOCI channel 0, then the lowest source seen.
    /// A counter absent from the first frame counts from zero. Empty without status frames.
    pub fn status_deltas(&self) -> BTreeMap<&'static str, i64> {
        let preferred = PREFERRED_STATUS_SOURCES
            .into_iter()
            .find(|source| self.status_last.contains_key(source))
            .or_else(|| self.status_last.keys().next().copied());
        let Some(source) = preferred else {
            return BTreeMap::new();
        };
        let first = &self.status_first[&source];
        self.status_last[&source]
            .iter()
            .map(|(&name, &last)| (name, last - first.get(name).copied().unwrap_or(0)))
            .collect()
    }
}

fn source_label(source: &MetadataSource) -> String {
    let kind = source.source_kind;
    let prefix = match kind {
        0 => "board".to_string(),
        1 => "FOCI".to_string(),
        2 => "USB".to_string(),
        3 => "Klipper".to_string(),
        other => format!("kind{other}"),
    };
    if matches!(kind, 0 | 2 | 3) {
        format!("{prefix}={}", source.label)
    } else {
        format!("{prefix}[{}]={}", source.source_index, source.label)
    }
}
