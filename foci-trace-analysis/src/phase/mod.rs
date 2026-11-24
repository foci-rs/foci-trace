//! Phase splitting of motion segments: where the cruise plateau starts and ends.

pub mod bounds;
pub mod report;
pub mod split;

pub use report::{PhaseContext, PhaseOutcome, phase_reports};
pub use split::SegmentSamples;

/// Firmware phase-class wire values, ordered by progression through a stroke.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum PhaseClass {
    /// Speeding up.
    Accel = 0,
    /// Holding the plateau speed.
    Cruise = 1,
    /// Slowing down.
    Decel = 2,
}

impl PhaseClass {
    /// The class for a wire value, or `None` when the value names no class.
    pub fn from_wire(value: i32) -> Option<Self> {
        match value {
            0 => Some(Self::Accel),
            1 => Some(Self::Cruise),
            2 => Some(Self::Decel),
            _ => None,
        }
    }
}

/// Where a segment's cruise bounds came from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "snake_case")]
pub enum BoundarySource {
    /// Firmware phase-boundary events accepted by every check.
    FirmwareMarker,
    /// The longest run of intervals near peak speed.
    Kinematic,
}

impl BoundarySource {
    /// The name the reports use.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::FirmwareMarker => "firmware_marker",
            Self::Kinematic => "kinematic",
        }
    }
}

/// The time bucket of a motion segment a phase report covers.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "snake_case")]
pub enum PhaseName {
    /// From the segment start to the cruise start.
    Accel,
    /// The cruise plateau.
    Cruise,
    /// From the cruise end to the segment end.
    Decel,
    /// The 500 ms after the segment end.
    #[serde(rename = "post_0_500ms")]
    Post,
}

impl PhaseName {
    /// The name the reports use.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Accel => "accel",
            Self::Cruise => "cruise",
            Self::Decel => "decel",
            Self::Post => "post_0_500ms",
        }
    }
}

/// What the post-move window says about the control loop.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "snake_case")]
pub enum PostDiscriminator {
    /// Torque or voltage stayed active after the move.
    LoopActive,
    /// The loop was quiet, so settling is possible.
    SettlingPossible,
}

impl PostDiscriminator {
    /// The name the reports use.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::LoopActive => "loop_active",
            Self::SettlingPossible => "settling_possible",
        }
    }
}

/// Window length in seconds that replaces a degraded cruise bound on each edge.
pub const PHASE_EDGE_WINDOW_S: f64 = 0.050;

/// Length in seconds of the post-move window.
pub const PHASE_POST_WINDOW_S: f64 = 0.500;

/// Smallest `|torque target|` or `|actual torque|` that counts as a real command.
pub const PHASE_TARGET_MIN_ABS: i64 = 100;

/// Smallest `|uq limited|` that marks the loop as still active after a move.
pub const PHASE_POST_ACTIVE_UQ: i64 = 500;

/// Fraction of peak interval speed an interval needs to belong to the cruise plateau.
pub const PHASE_CRUISE_PLATEAU_FRACTION: f64 = 0.90;

/// Samples needed before and after the plateau for the kinematic split to count as reliable.
pub const PHASE_MIN_EDGE_SAMPLES: usize = 3;
