//! Per-boot partition of one device's observations.
//!
//! The device tick clock restarts on every boot, so tick ranges are only comparable within a
//! single boot. Every observation is filed under the boot id of the frame that carries it.

use super::traces::{ControlDetailObs, CriticalObs, CurrentPathObs, PhaseBoundaryObs, StatusObs};

/// The observations of one boot of one device.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BootTrace {
    /// Boot id shared by every frame in this partition.
    pub boot_id: u32,
    /// Critical frames in arrival order.
    pub critical: Vec<CriticalObs>,
    /// Current-path frames, ordered by tick.
    pub current_path: Vec<CurrentPathObs>,
    /// Control-detail frames, ordered by tick.
    pub control_detail: Vec<ControlDetailObs>,
    /// Status frames in arrival order.
    pub status: Vec<StatusObs>,
    /// Firmware phase-boundary events in arrival order.
    pub phase_boundary_events: Vec<PhaseBoundaryObs>,
    /// Ticks of event frames the firmware flagged as preceded by dropped frames.
    pub event_drop_ticks: Vec<u64>,
}

impl BootTrace {
    /// An empty partition for `boot_id`.
    pub fn new(boot_id: u32) -> Self {
        Self {
            boot_id,
            critical: Vec::new(),
            current_path: Vec::new(),
            control_detail: Vec::new(),
            status: Vec::new(),
            phase_boundary_events: Vec::new(),
            event_drop_ticks: Vec::new(),
        }
    }

    /// Order the current-path and control-detail traces by tick, keeping arrival order for ties.
    pub fn sort_by_ticks(&mut self) {
        self.current_path.sort_by_key(|obs| obs.timestamp_ticks);
        self.control_detail.sort_by_key(|obs| obs.timestamp_ticks);
    }
}
