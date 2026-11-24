//! Motion segmentation: groups of critical samples where the stepper actually moved.
//!
//! Ports `_motion_groups`, `_motion_groups_by_source`, `_ordered_motion_groups` and
//! `_boot_motion_groups` from the Python analyzer, including its group-splitting quirks.

use std::collections::BTreeSet;
use std::ops::Range;

use crate::config::Config;
use crate::ingest::boot::BootTrace;
use crate::ingest::device::DeviceTrace;
use crate::ingest::traces::{CriticalObs, SourceKey};
use crate::report::SegmentReport;

/// One run of motion on a single source within a single boot.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MotionGroup {
    /// `(source_kind, source_index)` of the samples in the group.
    pub source: (u8, u8),
    /// Index of the boot in the device's `boots` list; zero from [`motion_groups`], which sees
    /// one boot only.
    pub boot_index: usize,
    /// Sample indices into [`source_samples`] of that boot and source: one lead-in sample
    /// before the first position change through the last position change.
    pub range: Range<usize>,
    /// Tick of the first sample of the next group of the same source, when there is one.
    pub next_start_tick: Option<u64>,
}

/// The critical samples of `source` in `boot`, ordered by tick (arrival order breaks ties).
pub fn source_samples(boot: &BootTrace, source: (u8, u8)) -> Vec<&CriticalObs> {
    let mut samples: Vec<&CriticalObs> = boot
        .critical
        .iter()
        .filter(|obs| (obs.source_key.kind, obs.source_key.index) == source)
        .collect();
    samples.sort_by_key(|obs| obs.timestamp_ticks);
    samples
}

/// Close a group at `end` when its step travel from `start` reaches `min_steps`.
fn close_group(
    samples: &[&CriticalObs],
    group_start: usize,
    end: usize,
    min_steps: i64,
    groups: &mut Vec<Range<usize>>,
) {
    let start = group_start.saturating_sub(1);
    let travel = i64::from(samples[end].step_position) - i64::from(samples[start].step_position);
    if travel.abs() >= min_steps {
        groups.push(start..end + 1);
    }
}

/// Index ranges of the motion groups in tick-ordered `samples`.
fn groups_of_source(samples: &[&CriticalObs], clock_hz: u32, config: &Config) -> Vec<Range<usize>> {
    let mut groups = Vec::new();
    if samples.len() < 2 {
        return groups;
    }
    let gap_ticks = (config.motion_gap_s * f64::from(clock_hz)) as i128;
    let gap_exceeds = |from: u64, to: u64| i128::from(to) - i128::from(from) > gap_ticks;
    // The open group's first changed index and the most recent changed index.
    let mut open: Option<(usize, u64, usize)> = None;
    for idx in 1..samples.len() {
        if samples[idx].step_position == samples[idx - 1].step_position {
            continue;
        }
        let timestamp = samples[idx].timestamp_ticks;
        if gap_exceeds(samples[idx - 1].timestamp_ticks, timestamp) {
            if let Some((start, _, previous)) = open.take() {
                close_group(
                    samples,
                    start,
                    previous,
                    config.motion_min_steps,
                    &mut groups,
                );
            }
            continue;
        }
        match open {
            Some((start, previous_timestamp, previous))
                if gap_exceeds(previous_timestamp, timestamp) =>
            {
                close_group(
                    samples,
                    start,
                    previous,
                    config.motion_min_steps,
                    &mut groups,
                );
                open = Some((idx, timestamp, idx));
            }
            Some((start, _, _)) => open = Some((start, timestamp, idx)),
            None => open = Some((idx, timestamp, idx)),
        }
    }
    if let Some((start, _, previous)) = open {
        close_group(
            samples,
            start,
            previous,
            config.motion_min_steps,
            &mut groups,
        );
    }
    groups
}

/// The motion groups of one boot, ordered by start tick then source.
pub fn motion_groups(boot: &BootTrace, clock_hz: u32, config: &Config) -> Vec<MotionGroup> {
    let sources: BTreeSet<SourceKey> = boot.critical.iter().map(|obs| obs.source_key).collect();
    let mut keyed: Vec<(u64, MotionGroup)> = Vec::new();
    for source_key in sources {
        let source = (source_key.kind, source_key.index);
        let samples = source_samples(boot, source);
        let ranges = groups_of_source(&samples, clock_hz, config);
        for (position, range) in ranges.iter().enumerate() {
            let next_start_tick = ranges
                .get(position + 1)
                .map(|next| samples[next.start].timestamp_ticks);
            keyed.push((
                samples[range.start].timestamp_ticks,
                MotionGroup {
                    source,
                    boot_index: 0,
                    range: range.clone(),
                    next_start_tick,
                },
            ));
        }
    }
    keyed.sort_by_key(|(start_tick, group)| (*start_tick, group.source));
    keyed.into_iter().map(|(_, group)| group).collect()
}

/// Boot indices holding critical samples, in order of their first critical frame's arrival.
fn boots_in_critical_order(device: &DeviceTrace) -> Vec<usize> {
    let mut indices: Vec<usize> = (0..device.boots.len())
        .filter(|&index| !device.boots[index].critical.is_empty())
        .collect();
    indices.sort_by_key(|&index| device.boots[index].critical[0].host_ns);
    indices
}

/// The motion groups of every boot of `device`, boots in first-critical order.
pub fn device_motion_groups(device: &DeviceTrace, config: &Config) -> Vec<MotionGroup> {
    boots_in_critical_order(device)
        .into_iter()
        .flat_map(|boot_index| {
            motion_groups(&device.boots[boot_index], device.clock_hz, config)
                .into_iter()
                .map(move |group| MotionGroup {
                    boot_index,
                    ..group
                })
        })
        .collect()
}

/// The segment reports of `device`, indexed across all boots.
pub fn device_segments(device: &DeviceTrace, config: &Config) -> Vec<SegmentReport> {
    device_motion_groups(device, config)
        .into_iter()
        .enumerate()
        .map(|(segment_index, group)| {
            let boot = &device.boots[group.boot_index];
            let samples = source_samples(boot, group.source);
            let segment = &samples[group.range.clone()];
            let (first, last) = (segment[0], segment[segment.len() - 1]);
            let details = boot
                .control_detail
                .iter()
                .filter(|detail| {
                    (detail.source_key.kind, detail.source_key.index) == group.source
                        && (first.timestamp_ticks..=last.timestamp_ticks)
                            .contains(&detail.timestamp_ticks)
                })
                .count();
            // Python falls back to the segment start when the first tick is zero (falsy).
            let origin = device
                .first_timestamp_ticks
                .filter(|&ticks| ticks != 0)
                .unwrap_or(first.timestamp_ticks);
            SegmentReport {
                segment_index,
                source_key: group.source,
                start_s: (i128::from(first.timestamp_ticks) - i128::from(origin)) as f64
                    / f64::from(device.clock_hz),
                duration_s: (last.timestamp_ticks - first.timestamp_ticks) as f64
                    / f64::from(device.clock_hz),
                step_delta: i64::from(last.step_position) - i64::from(first.step_position),
                critical_samples: segment.len(),
                control_detail_samples: details,
            }
        })
        .collect()
}
