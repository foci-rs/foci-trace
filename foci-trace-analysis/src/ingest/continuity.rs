//! Per-device stream continuity: the sequence rule and the boundaries it yields.

/// Forward sequence deltas above this value mark a late frame rather than a gap (2^31).
pub const LATE_FRAME_DELTA: u32 = 1 << 31;

/// Header flag bit: the firmware dropped frames before this one.
pub const FLAG_DROP_GAP_BEFORE_THIS_FRAME: u8 = 1;

/// What one frame's sequence number says about the device stream.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SequenceStep {
    /// First frame of the device.
    Start,
    /// Exactly the next sequence number, wrap included.
    Next,
    /// Same sequence number as the last accepted frame.
    Duplicate,
    /// A forward jump; `missing` frames never arrived.
    Gap {
        /// Number of frames skipped between the last accepted frame and this one.
        missing: u32,
    },
    /// An older frame arriving after newer ones.
    Late,
    /// The boot id changed, so the sequence restarts.
    BootChange,
}

/// Tracks the last accepted sequence number of one device.
///
/// The rule is per device (not per source): forward delta modulo 2^32, delta 0 is a duplicate,
/// delta 1 is normal (including the u32 wrap), delta 2 up to 2^31 is `delta - 1` missing frames,
/// and a larger delta is a late frame. Duplicate and late frames do not move the last sequence;
/// a boot id change resets it.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SequenceTracker {
    last: Option<(u32, u32)>,
}

impl SequenceTracker {
    /// Classify `sequence` of boot `boot_id` and update the tracked state.
    pub fn observe(&mut self, sequence: u32, boot_id: u32) -> SequenceStep {
        let Some((last_sequence, last_boot)) = self.last else {
            self.last = Some((sequence, boot_id));
            return SequenceStep::Start;
        };
        if boot_id != last_boot {
            self.last = Some((sequence, boot_id));
            return SequenceStep::BootChange;
        }
        let delta = sequence.wrapping_sub(last_sequence);
        match delta {
            0 => SequenceStep::Duplicate,
            1 => {
                self.last = Some((sequence, boot_id));
                SequenceStep::Next
            }
            2..=LATE_FRAME_DELTA => {
                self.last = Some((sequence, boot_id));
                SequenceStep::Gap { missing: delta - 1 }
            }
            _ => SequenceStep::Late,
        }
    }
}

/// Why a boundary was recorded.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BoundaryKind {
    /// Frames are missing before this one.
    SequenceGap {
        /// Number of missing frames.
        missing: u32,
    },
    /// The firmware flagged that it dropped frames before this one.
    DropFlag,
    /// The device rebooted: this is the first frame of a new boot.
    BootChange,
}

/// A point where stream continuity broke, filed under the boot of the frame that carries it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Boundary {
    /// Device tick of the frame that carries the boundary.
    pub tick: u64,
    /// Boot id of that frame; ticks are only comparable within one boot.
    pub boot_id: u32,
    /// Frame type of that frame. Phase-marker validity only honours event frames.
    pub frame_type: u8,
    /// What broke.
    pub kind: BoundaryKind,
}

#[cfg(test)]
mod tests {
    use super::*;

    fn steps(sequences: &[u32]) -> Vec<SequenceStep> {
        let mut tracker = SequenceTracker::default();
        sequences.iter().map(|&s| tracker.observe(s, 1)).collect()
    }

    #[test]
    fn sequence_wraps_at_u32_without_gap() {
        let result = steps(&[u32::MAX - 1, u32::MAX, 0, 1]);
        assert_eq!(
            result,
            [
                SequenceStep::Start,
                SequenceStep::Next,
                SequenceStep::Next,
                SequenceStep::Next
            ]
        );
    }

    #[test]
    fn delta_zero_is_duplicate_not_gap_and_does_not_move_last() {
        let result = steps(&[5, 5, 6]);
        assert_eq!(result[1], SequenceStep::Duplicate);
        assert_eq!(result[2], SequenceStep::Next);
    }

    #[test]
    fn delta_two_counts_one_missing() {
        assert_eq!(steps(&[5, 7])[1], SequenceStep::Gap { missing: 1 });
    }

    #[test]
    fn gap_of_exactly_two_to_the_31_is_a_gap() {
        let result = steps(&[10, 10 + LATE_FRAME_DELTA]);
        assert_eq!(
            result[1],
            SequenceStep::Gap {
                missing: LATE_FRAME_DELTA - 1
            }
        );
    }

    #[test]
    fn delta_above_two_to_the_31_is_late_and_does_not_move_last() {
        let result = steps(&[10, 10 + LATE_FRAME_DELTA + 1, 11]);
        assert_eq!(result[1], SequenceStep::Late);
        assert_eq!(result[2], SequenceStep::Next);
    }

    #[test]
    fn late_frame_is_not_gap_and_does_not_move_last() {
        let result = steps(&[3, 4, 2, 5]);
        assert_eq!(result[2], SequenceStep::Late);
        assert_eq!(result[3], SequenceStep::Next);
    }

    #[test]
    fn boot_change_resets_last() {
        let mut tracker = SequenceTracker::default();
        tracker.observe(100, 1);
        assert_eq!(tracker.observe(0, 2), SequenceStep::BootChange);
        assert_eq!(tracker.observe(1, 2), SequenceStep::Next);
    }
}
