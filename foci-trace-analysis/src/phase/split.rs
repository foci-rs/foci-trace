//! Time windows of a motion segment: accel, cruise, decel and the post-move window.
//!
//! Ports `_phase_split_specs`: cruise bounds come from accepted firmware markers or the
//! kinematic profile, and degraded kinematic bounds fall back to fixed edge windows.

use crate::ingest::boot::BootTrace;
use crate::ingest::traces::CriticalObs;
use crate::phase::bounds::{BoundaryDecision, kinematic_bounds, marker_bounds};
use crate::phase::{BoundarySource, PHASE_EDGE_WINDOW_S, PHASE_POST_WINDOW_S, PhaseName};

/// The critical samples a phase split reads.
#[derive(Debug, Clone, Copy)]
pub struct SegmentSamples<'a> {
    /// Samples of the motion segment, in tick order; never empty.
    pub segment: &'a [&'a CriticalObs],
    /// Every sample of the segment's source in the boot, in tick order.
    pub observations: &'a [&'a CriticalObs],
}

/// One time window of a segment and how to measure it.
#[derive(Debug, Clone, Copy)]
pub struct PhaseWindow<'a> {
    /// Which bucket the window is.
    pub name: PhaseName,
    /// The samples the window selects from.
    pub source_samples: &'a [&'a CriticalObs],
    /// First tick of the window.
    pub start: u64,
    /// Last tick of the window; excluded unless `include_end`.
    pub end: u64,
    /// Command position the residuals are measured against; the sample's own when `None`.
    pub command_position: Option<i32>,
    /// Whether a sample at `end` belongs to the window.
    pub include_end: bool,
    /// True when degraded bounds were replaced by fixed edge windows.
    pub kinematic_fallback: bool,
    /// Where the cruise bounds came from.
    pub boundary_source: BoundarySource,
}

/// The windows of one segment together with the marker decision that shaped them.
#[derive(Debug, Clone)]
pub struct PhaseSplit<'a> {
    /// The marker-based bounds decision.
    pub decision: BoundaryDecision,
    /// Accel, cruise, decel and post windows, in that order.
    pub windows: Vec<PhaseWindow<'a>>,
}

/// Ticks in `seconds` of a clock running at `clock_hz`, truncated.
fn ticks_in(seconds: f64, clock_hz: u32) -> u64 {
    (seconds * f64::from(clock_hz)) as u64
}

/// Split `samples` into phase windows using the markers of `boot`.
///
/// `next_segment_start_tick` clips the post window one tick before the next segment of the
/// same source.
pub fn split_windows<'a>(
    samples: SegmentSamples<'a>,
    boot: &BootTrace,
    clock_hz: u32,
    next_segment_start_tick: Option<u64>,
) -> PhaseSplit<'a> {
    let first = samples.segment[0];
    let start = first.timestamp_ticks;
    let end = samples.segment[samples.segment.len() - 1].timestamp_ticks;
    let channel = i32::from(first.source_key.index);
    let decision = marker_bounds(
        &boot.phase_boundary_events,
        &boot.status,
        &boot.event_drop_ticks,
        channel,
        start,
        end,
    );
    let (mut cruise_start, mut cruise_end, degraded, boundary_source) = match decision {
        BoundaryDecision::Accepted((from, to)) => (from, to, false, BoundarySource::FirmwareMarker),
        _ => {
            let (from, to, degraded) = kinematic_bounds(samples.segment, start, end);
            (from, to, degraded, BoundarySource::Kinematic)
        }
    };
    if degraded {
        let edge = ticks_in(PHASE_EDGE_WINDOW_S, clock_hz);
        cruise_start = end.min(start.saturating_add(edge));
        cruise_end = start.max(end.saturating_sub(edge));
    }
    let edge_window = |name, from, to, include_end| PhaseWindow {
        name,
        source_samples: samples.segment,
        start: from,
        end: to,
        command_position: None,
        include_end,
        kinematic_fallback: degraded,
        boundary_source,
    };
    let mut post_end = end.saturating_add(ticks_in(PHASE_POST_WINDOW_S, clock_hz));
    if let Some(next) = next_segment_start_tick {
        post_end = post_end.min(next.saturating_sub(1));
    }
    let post = PhaseWindow {
        name: PhaseName::Post,
        source_samples: samples.observations,
        start: end.saturating_add(1),
        end: post_end,
        command_position: Some(samples.segment[samples.segment.len() - 1].step_position),
        include_end: true,
        kinematic_fallback: false,
        boundary_source: BoundarySource::Kinematic,
    };
    PhaseSplit {
        decision,
        windows: vec![
            edge_window(PhaseName::Accel, start, cruise_start, false),
            edge_window(PhaseName::Cruise, cruise_start, cruise_end, false),
            edge_window(PhaseName::Decel, cruise_end, end, true),
            post,
        ],
    }
}
