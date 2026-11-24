//! Phase splitting of motion segments: where the cruise plateau starts and ends.

pub mod bounds;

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
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BoundarySource {
    /// Firmware phase-boundary events accepted by every check.
    FirmwareMarker,
    /// The longest run of intervals near peak speed.
    Kinematic,
}

/// Fraction of peak interval speed an interval needs to belong to the cruise plateau.
pub const PHASE_CRUISE_PLATEAU_FRACTION: f64 = 0.90;

/// Samples needed before and after the plateau for the kinematic split to count as reliable.
pub const PHASE_MIN_EDGE_SAMPLES: usize = 3;
