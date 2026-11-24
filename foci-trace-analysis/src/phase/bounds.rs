//! Cruise bounds of a motion segment from firmware markers, with a kinematic fallback.
//!
//! Ports `_marker_based_phase_bounds`, `_event_log_lossless_across_window`,
//! `_segment_interval_speeds`, `_longest_plateau_run` and `_kinematic_phase_bounds`. The marker
//! checks run in the Python order, and the rejection names follow the reference dump.

use crate::ingest::traces::{CriticalObs, PhaseBoundaryObs, StatusObs};
use crate::phase::{PHASE_CRUISE_PLATEAU_FRACTION, PHASE_MIN_EDGE_SAMPLES, PhaseClass};

/// Status source kinds that report the dropped event-log count: board and USB.
const STATUS_SOURCE_KINDS_REPORTING_DROPPED_EVENT_LOG: [u8; 2] = [0, 2];

/// The first failing marker check, in the order Python runs them.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "snake_case")]
pub enum RejectionReason {
    /// A boundary names a class outside accel, cruise and decel.
    InvalidClass,
    /// A boundary leaves the class unchanged.
    SameClass,
    /// An event frame in the window was flagged as preceded by dropped frames.
    DropFlag,
    /// A boundary does not start from the class the previous one ended in.
    ChainGap,
    /// No board or USB status frame at or before the window start.
    NoStatusBefore,
    /// No board or USB status frame after the window end.
    NoStatusAfter,
    /// The dropped event-log count differs between the status frames around the window.
    DroppedCountChanged,
    /// The class sequence moves backwards.
    ClassRegression,
}

impl RejectionReason {
    /// The snake_case name used in reports.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::InvalidClass => "invalid_class",
            Self::SameClass => "same_class",
            Self::DropFlag => "drop_flag",
            Self::ChainGap => "chain_gap",
            Self::NoStatusBefore => "no_status_before",
            Self::NoStatusAfter => "no_status_after",
            Self::DroppedCountChanged => "dropped_count_changed",
            Self::ClassRegression => "class_regression",
        }
    }
}

/// Outcome of the marker-based boundary search for one segment.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BoundaryDecision {
    /// No marker of the channel lies in the window.
    NoMarkers,
    /// Cruise `(start, end)` ticks from the markers.
    Accepted((u64, u64)),
    /// Markers exist but failed a check.
    Rejected(RejectionReason),
}

impl std::fmt::Display for BoundaryDecision {
    /// `no_markers`, `accepted`, or `rejected(<reason>)`.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::NoMarkers => f.write_str("no_markers"),
            Self::Accepted(_) => f.write_str("accepted"),
            Self::Rejected(reason) => write!(f, "rejected({})", reason.as_str()),
        }
    }
}

/// JSON form: `{"outcome", "reason", "bounds"}` with unused members null.
impl serde::Serialize for BoundaryDecision {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        use serde::ser::SerializeStruct;
        let (outcome, reason, bounds) = match self {
            Self::NoMarkers => ("no_markers", None, None),
            Self::Accepted(bounds) => ("accepted", None, Some(*bounds)),
            Self::Rejected(reason) => ("rejected", Some(reason.as_str()), None),
        };
        let mut state = serializer.serialize_struct("BoundaryDecision", 3)?;
        state.serialize_field("outcome", outcome)?;
        state.serialize_field("reason", &reason)?;
        state.serialize_field("bounds", &bounds)?;
        state.end()
    }
}

impl BoundaryDecision {
    /// The event-log verdict of the checks, or `None` when they stopped before reaching it.
    pub fn event_log_lossless(self) -> Option<bool> {
        use RejectionReason::{
            ClassRegression, DroppedCountChanged, NoStatusAfter, NoStatusBefore,
        };
        match self {
            Self::Accepted(_) | Self::Rejected(ClassRegression) => Some(true),
            Self::Rejected(NoStatusBefore | NoStatusAfter | DroppedCountChanged) => Some(false),
            Self::NoMarkers | Self::Rejected(_) => None,
        }
    }
}

/// Whether no event-log drops are attributable to the window `[start, end]`.
///
/// Fails closed: false with no status frame at or before `start` (no baseline) or none after
/// `end` (nothing confirms the count). `Err` carries which one is missing.
fn event_log_lossless(
    statuses: &[StatusObs],
    start: u64,
    end: u64,
) -> Result<bool, RejectionReason> {
    let authoritative = || {
        statuses.iter().filter(|status| {
            STATUS_SOURCE_KINDS_REPORTING_DROPPED_EVENT_LOG.contains(&status.source_key.kind)
        })
    };
    // Ties resolve to the first frame in arrival order, as Python's stable sorts do.
    let baseline = authoritative()
        .filter(|status| status.timestamp_ticks <= start)
        .fold(None::<&StatusObs>, |best, status| match best {
            Some(held) if held.timestamp_ticks >= status.timestamp_ticks => Some(held),
            _ => Some(status),
        })
        .ok_or(RejectionReason::NoStatusBefore)?;
    let confirming = authoritative()
        .filter(|status| status.timestamp_ticks > end)
        .fold(None::<&StatusObs>, |best, status| match best {
            Some(held) if held.timestamp_ticks <= status.timestamp_ticks => Some(held),
            _ => Some(status),
        })
        .ok_or(RejectionReason::NoStatusAfter)?;
    Ok(confirming.dropped_event_log_count == baseline.dropped_event_log_count)
}

/// Cruise bounds from the firmware markers of `channel` inside `[start, end]`.
///
/// `drop_ticks` are the ticks of event frames flagged as preceded by dropped frames.
pub fn marker_bounds(
    markers: &[PhaseBoundaryObs],
    statuses: &[StatusObs],
    drop_ticks: &[u64],
    channel: i32,
    start: u64,
    end: u64,
) -> BoundaryDecision {
    use BoundaryDecision::{Accepted, NoMarkers, Rejected};

    let mut window: Vec<&PhaseBoundaryObs> = markers
        .iter()
        .filter(|obs| obs.channel == channel && (start..=end).contains(&obs.timestamp_ticks))
        .collect();
    window.sort_by_key(|obs| obs.timestamp_ticks);
    if window.is_empty() {
        return NoMarkers;
    }
    let classes: Option<Vec<(PhaseClass, PhaseClass)>> = window
        .iter()
        .map(|obs| {
            Some((
                PhaseClass::from_wire(obs.old_class)?,
                PhaseClass::from_wire(obs.new_class)?,
            ))
        })
        .collect();
    let Some(transitions) = classes else {
        return Rejected(RejectionReason::InvalidClass);
    };
    if transitions.iter().any(|(old, new)| old == new) {
        return Rejected(RejectionReason::SameClass);
    }
    if drop_ticks.iter().any(|tick| (start..=end).contains(tick)) {
        return Rejected(RejectionReason::DropFlag);
    }
    if transitions.windows(2).any(|pair| pair[0].1 != pair[1].0) {
        return Rejected(RejectionReason::ChainGap);
    }
    match event_log_lossless(statuses, start, end) {
        Err(reason) => return Rejected(reason),
        Ok(false) => return Rejected(RejectionReason::DroppedCountChanged),
        Ok(true) => {}
    }
    let sequence: Vec<PhaseClass> = std::iter::once(transitions[0].0)
        .chain(transitions.iter().map(|(_, new)| *new))
        .collect();
    if sequence.windows(2).any(|pair| pair[0] > pair[1]) {
        return Rejected(RejectionReason::ClassRegression);
    }
    // With a strictly increasing class sequence each class is entered at most once.
    let entered = |class: PhaseClass| {
        window
            .iter()
            .zip(&transitions)
            .find(|(_, (_, new))| *new == class)
            .map(|(obs, _)| obs.timestamp_ticks)
    };
    let cruise_start = if sequence[0] == PhaseClass::Cruise {
        start
    } else {
        entered(PhaseClass::Cruise)
            .or_else(|| entered(PhaseClass::Decel))
            .expect("a strictly increasing sequence not starting in cruise enters cruise or decel")
    };
    Accepted((cruise_start, entered(PhaseClass::Decel).unwrap_or(end)))
}

/// `(start tick, end tick, speed)` of every forward interval between consecutive samples.
fn interval_speeds(samples: &[&CriticalObs]) -> Vec<(u64, u64, f64)> {
    samples
        .windows(2)
        .filter(|pair| pair[1].timestamp_ticks > pair[0].timestamp_ticks)
        .map(|pair| {
            let dt = (pair[1].timestamp_ticks - pair[0].timestamp_ticks) as f64;
            let steps = (i64::from(pair[1].step_position) - i64::from(pair[0].step_position)).abs();
            (
                pair[0].timestamp_ticks,
                pair[1].timestamp_ticks,
                steps as f64 / dt,
            )
        })
        .collect()
}

/// Tick span of the first longest run of intervals at or above `threshold`.
fn longest_plateau_run(speeds: &[(u64, u64, f64)], threshold: f64) -> Option<(u64, u64)> {
    let mut longest: Option<(u64, u64)> = None;
    let mut longest_len = 0;
    let mut run: Option<(u64, u64)> = None;
    let mut run_len = 0;
    for &(from, to, speed) in speeds {
        if speed >= threshold {
            run = Some((run.map_or(from, |(first, _)| first), to));
            run_len += 1;
            continue;
        }
        if run_len > longest_len {
            longest = run;
            longest_len = run_len;
        }
        run = None;
        run_len = 0;
    }
    if run_len > longest_len {
        longest = run;
    }
    longest
}

/// Cruise bounds from the speed profile of `samples`: `(start, end, degraded)`.
///
/// Degraded (and the whole segment `[start, end]`) when no speed exceeds zero, or fewer than
/// [`PHASE_MIN_EDGE_SAMPLES`] samples lie before or after the plateau.
pub fn kinematic_bounds(samples: &[&CriticalObs], start: u64, end: u64) -> (u64, u64, bool) {
    let speeds = interval_speeds(samples);
    let peak = speeds
        .iter()
        .map(|&(_, _, speed)| speed)
        .fold(0.0, f64::max);
    if peak <= 0.0 {
        return (start, end, true);
    }
    let Some((cruise_start, cruise_end)) =
        longest_plateau_run(&speeds, peak * PHASE_CRUISE_PLATEAU_FRACTION)
    else {
        return (start, end, true);
    };
    let accel = samples
        .iter()
        .filter(|s| s.timestamp_ticks < cruise_start)
        .count();
    let decel = samples
        .iter()
        .filter(|s| s.timestamp_ticks >= cruise_end)
        .count();
    let degraded = accel < PHASE_MIN_EDGE_SAMPLES || decel < PHASE_MIN_EDGE_SAMPLES;
    (cruise_start, cruise_end, degraded)
}
