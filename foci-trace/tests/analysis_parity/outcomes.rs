//! The required outcome set, the stage that owns each outcome, and the Rust-side predicates.

use std::collections::BTreeSet;
use std::sync::LazyLock;

use foci_trace_analysis::commissioning::CommissioningRun;
use foci_trace_analysis::phase::bounds::{BoundaryDecision, RejectionReason};
use foci_trace_analysis::tracking_lag::{SkipReason, UnbracketedReason};
use foci_trace_analysis::{CaptureEvent, Report, SegmentReport, TrackingLagReport};

/// Protocol versions whose frames the corpus must show (inclusive range).
const FRAME_VERSIONS: std::ops::RangeInclusive<u8> = 20..=25;

/// Frame type names and their wire type numbers, as the golden's `outcomes` spells them. Every
/// type decodes in every version of [`FRAME_VERSIONS`] (the `synth-v2N-all-types` fixtures show
/// each one).
const FRAME_TYPES: &[(&str, u8)] = &[
    ("critical", 1),
    ("control_detail", 2),
    ("status", 3),
    ("event", 4),
    ("metadata", 5),
    ("current_path", 6),
    ("control_state", 10),
];

/// Caveat prefix the Python dump counts as a partial capture.
const PARTIAL_CAPTURE: &str = "partial capture";

/// Outcomes that are not per-frame-type.
const FIXED_OUTCOMES: &[&str] = &[
    "marker_accepted",
    "marker_rejected_invalid_transition",
    "marker_rejected_same_class",
    "marker_rejected_chain_gap",
    "marker_rejected_drop_flag",
    "marker_rejected_no_status_before",
    "marker_rejected_no_status_after",
    "marker_rejected_dropped_count_changed",
    "marker_rejected_class_regression",
    "event_log_lossless",
    "event_log_lossy",
    "commissioning_complete",
    "commissioning_partial",
    "contour_paired",
    "tracking_lag_segment",
    "tracking_lag_skip_few_valid_frames",
    "tracking_lag_skip_short_window",
    "tracking_lag_skip_boundary",
    "tracking_lag_skip_gap",
    "sampler_budget_bracketed",
    "sampler_budget_unbracketed_reboot",
    "sampler_budget_unbracketed_no_status_before",
    "sampler_budget_unbracketed_no_status_after",
    "multi_boot",
    "velocity_tracking_present",
    "velocity_tracking_absent",
    "current_path",
    "decode_errors",
    "truncated_tail",
];

/// Every outcome the fixtures' `covers` lists must jointly show.
pub static REQUIRED_OUTCOMES: LazyLock<BTreeSet<String>> = LazyLock::new(|| {
    let frames = FRAME_VERSIONS.flat_map(|version| {
        FRAME_TYPES
            .iter()
            .map(move |(name, _)| format!("frame_v{version}_{name}"))
    });
    FIXED_OUTCOMES
        .iter()
        .map(|name| (*name).to_string())
        .chain(frames)
        .collect()
});

/// The task whose output an outcome depends on; an outcome is enforced once its stage is ported.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Stage {
    /// Ingest and device-level fields.
    Ingest,
    /// Segments, metrics, phase bounds and phase reports.
    Phases,
    /// Tracking lag and the sampler budget.
    TrackingLag,
    /// Commissioning runs.
    Commissioning,
    /// Paired CoreXY contours.
    Contour,
}

/// The stage that owns `outcome`, or `None` for a name outside [`REQUIRED_OUTCOMES`].
pub fn stage_of(outcome: &str) -> Option<Stage> {
    if !REQUIRED_OUTCOMES.contains(outcome) {
        return None;
    }
    Some(if outcome.starts_with("frame_v") {
        Stage::Ingest
    } else if outcome.starts_with("marker_")
        || outcome.starts_with("event_log_")
        || outcome.starts_with("velocity_tracking_")
    {
        Stage::Phases
    } else if outcome.starts_with("tracking_lag_") || outcome.starts_with("sampler_budget_") {
        Stage::TrackingLag
    } else if outcome.starts_with("commissioning_") {
        Stage::Commissioning
    } else if outcome == "contour_paired" {
        Stage::Contour
    } else {
        Stage::Ingest
    })
}

/// What the predicates read: the Rust report plus the decoded frames the report was built from.
pub struct RustFacts<'a> {
    /// The Rust report.
    pub report: &'a Report,
    /// `(protocol version, frame type)` of every decoded frame.
    pub frame_kinds: BTreeSet<(u8, u8)>,
    /// True when some device shows more than one boot id.
    pub multi_boot: bool,
}

impl<'a> RustFacts<'a> {
    /// Collect the facts from the events that produced `report`.
    pub fn new(report: &'a Report, events: &[CaptureEvent]) -> Self {
        let mut frame_kinds = BTreeSet::new();
        let mut boots: std::collections::BTreeMap<u16, BTreeSet<u32>> = Default::default();
        for event in events {
            if let CaptureEvent::Frame { device, frame, .. } = event {
                let header = &frame.header;
                frame_kinds.insert((header.protocol_version, header.frame_type));
                boots.entry(*device).or_default().insert(header.boot_id);
            }
        }
        let multi_boot = boots.values().any(|ids| ids.len() > 1);
        Self {
            report,
            frame_kinds,
            multi_boot,
        }
    }

    fn segments(&self) -> impl Iterator<Item = &SegmentReport> {
        self.report
            .devices
            .iter()
            .flat_map(|device| device.motion_segments.iter())
    }

    fn any_decision(&self, wanted: Decision) -> bool {
        self.segments()
            .filter_map(|segment| segment.boundary_decision)
            .any(|decision| match (wanted, decision) {
                (Decision::Accepted, BoundaryDecision::Accepted(_)) => true,
                (Decision::Rejected(want), BoundaryDecision::Rejected(got)) => want == got,
                _ => false,
            })
    }

    fn any_lossless_verdict(&self, verdict: bool) -> bool {
        self.segments()
            .filter_map(|segment| segment.boundary_decision?.event_log_lossless())
            .any(|lossless| lossless == verdict)
    }

    /// Whether some segment with phase reports has (or lacks) velocity tracking in all of them.
    fn any_velocity_tracking(&self, present: bool) -> bool {
        self.segments()
            .filter(|segment| !segment.phase_reports.is_empty())
            .any(|segment| {
                let tracked = segment
                    .phase_reports
                    .iter()
                    .any(|phase| phase.velocity_actual_range.is_some());
                tracked == present
            })
    }

    fn any_run(&self, predicate: impl Fn(&CommissioningRun) -> bool) -> bool {
        self.report
            .commissioning
            .as_ref()
            .is_some_and(|commissioning| commissioning.runs.iter().any(&predicate))
    }

    fn tracking_lag(&self) -> Option<&TrackingLagReport> {
        self.report.tracking_lag.as_ref()
    }

    fn any_skip(&self, reason: SkipReason) -> bool {
        self.tracking_lag()
            .is_some_and(|lag| lag.skipped.iter().any(|skipped| skipped.reason == reason))
    }

    fn any_budget(&self, wanted: Option<UnbracketedReason>) -> bool {
        self.tracking_lag()
            .is_some_and(|lag| lag.budgets.iter().any(|budget| budget.reason == wanted))
    }

    fn frames_of_type(&self, frame_type: u8) -> u64 {
        self.report
            .devices
            .iter()
            .map(|device| device.frame_counts.get(&frame_type).copied().unwrap_or(0))
            .sum()
    }
}

/// The marker decision an outcome name stands for.
#[derive(Clone, Copy)]
enum Decision {
    Accepted,
    Rejected(RejectionReason),
}

fn marker_decision(outcome: &str) -> Option<Decision> {
    Some(match outcome {
        "marker_accepted" => Decision::Accepted,
        "marker_rejected_invalid_transition" => Decision::Rejected(RejectionReason::InvalidClass),
        "marker_rejected_same_class" => Decision::Rejected(RejectionReason::SameClass),
        "marker_rejected_chain_gap" => Decision::Rejected(RejectionReason::ChainGap),
        "marker_rejected_drop_flag" => Decision::Rejected(RejectionReason::DropFlag),
        "marker_rejected_no_status_before" => Decision::Rejected(RejectionReason::NoStatusBefore),
        "marker_rejected_no_status_after" => Decision::Rejected(RejectionReason::NoStatusAfter),
        "marker_rejected_dropped_count_changed" => {
            Decision::Rejected(RejectionReason::DroppedCountChanged)
        }
        "marker_rejected_class_regression" => Decision::Rejected(RejectionReason::ClassRegression),
        _ => return None,
    })
}

/// Whether the Rust report shows `outcome`; `None` while no predicate exists for its stage.
pub fn rust_shows(outcome: &str, facts: &RustFacts) -> Option<bool> {
    if let Some(rest) = outcome.strip_prefix("frame_v") {
        let (version, name) = rest.split_once('_')?;
        let version: u8 = version.parse().ok()?;
        let (_, frame_type) = FRAME_TYPES.iter().find(|(known, _)| *known == name)?;
        return Some(
            facts.frame_kinds.contains(&(version, *frame_type))
                && facts.frames_of_type(*frame_type) > 0,
        );
    }
    match outcome {
        "current_path" => Some(facts.frames_of_type(6) > 0),
        "decode_errors" => Some(
            facts
                .report
                .devices
                .iter()
                .any(|device| device.decode_errors > 0),
        ),
        "commissioning_complete" => {
            Some(facts.any_run(|run| run.result.is_some() && run.terminal_ticks.is_some()))
        }
        "commissioning_partial" => Some(facts.any_run(|run| {
            run.caveats
                .iter()
                .any(|caveat| caveat.starts_with(PARTIAL_CAPTURE))
                || run.phases.iter().any(|phase| {
                    phase
                        .caveats
                        .iter()
                        .any(|caveat| caveat.starts_with(PARTIAL_CAPTURE))
                })
        })),
        "contour_paired" => Some(!facts.report.contour_segments.is_empty()),
        "truncated_tail" => Some(facts.report.truncated_tail_bytes > 0),
        "multi_boot" => Some(facts.multi_boot),
        "event_log_lossless" => Some(facts.any_lossless_verdict(true)),
        "event_log_lossy" => Some(facts.any_lossless_verdict(false)),
        "velocity_tracking_present" => Some(facts.any_velocity_tracking(true)),
        "velocity_tracking_absent" => Some(facts.any_velocity_tracking(false)),
        "tracking_lag_segment" => Some(
            facts
                .tracking_lag()
                .is_some_and(|lag| !lag.segments.is_empty()),
        ),
        "tracking_lag_skip_few_valid_frames" => Some(facts.any_skip(SkipReason::FewValidFrames)),
        "tracking_lag_skip_short_window" => Some(facts.any_skip(SkipReason::ShortWindow)),
        "tracking_lag_skip_boundary" => Some(facts.any_skip(SkipReason::Boundary)),
        "tracking_lag_skip_gap" => Some(facts.any_skip(SkipReason::Gap)),
        "sampler_budget_bracketed" => Some(facts.any_budget(None)),
        "sampler_budget_unbracketed_reboot" => {
            Some(facts.any_budget(Some(UnbracketedReason::RebootDuringCapture)))
        }
        "sampler_budget_unbracketed_no_status_before" => {
            Some(facts.any_budget(Some(UnbracketedReason::NoStatusBeforeMotion)))
        }
        "sampler_budget_unbracketed_no_status_after" => {
            Some(facts.any_budget(Some(UnbracketedReason::NoStatusAfterMotion)))
        }
        _ if outcome.starts_with("marker_") => {
            marker_decision(outcome).map(|d| facts.any_decision(d))
        }
        _ => None,
    }
}
