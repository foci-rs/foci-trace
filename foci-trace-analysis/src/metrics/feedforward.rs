//! Feedforward summaries: value ranges, flag union, sign agreement and clamp counts.

use crate::ingest::traces::CriticalObs;
use crate::stats::min_max;

/// Accel feedforward summary of one segment.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AccelSummary {
    /// Range of the cached torque offset.
    pub offset_range: (i64, i64),
    /// Range of the gain in permille.
    pub gain_range: (i64, i64),
    /// Union of all flag bits seen.
    pub flags: u8,
}

/// Accel feedforward summary of `samples`, which must not be empty.
pub fn accel_summary(samples: &[&CriticalObs]) -> AccelSummary {
    let offsets: Vec<i64> = samples
        .iter()
        .map(|s| i64::from(s.accel_feedforward_offset))
        .collect();
    let gains: Vec<i64> = samples
        .iter()
        .map(|s| i64::from(s.accel_feedforward_gain))
        .collect();
    AccelSummary {
        offset_range: min_max(&offsets).expect("segment has samples"),
        gain_range: min_max(&gains).expect("segment has samples"),
        flags: samples
            .iter()
            .fold(0, |flags, s| flags | s.accel_feedforward_flags),
    }
}

/// Whether both values are non-zero with the same sign.
fn same_nonzero_sign(left: i64, right: i64) -> bool {
    (left < 0 && right < 0) || (left > 0 && right > 0)
}

/// Pairs where both values are non-zero, and how many of those share a sign.
///
/// Returns `(agreeing, comparable)`; pairs with a zero on either side are ignored.
pub fn sign_agreement(pairs: impl IntoIterator<Item = (i64, i64)>) -> (usize, usize) {
    pairs
        .into_iter()
        .filter(|&(left, right)| left != 0 && right != 0)
        .fold((0, 0), |(agreeing, comparable), (left, right)| {
            (
                agreeing + usize::from(same_nonzero_sign(left, right)),
                comparable + 1,
            )
        })
}

/// Count of non-zero values.
pub fn nonzero_count(values: impl IntoIterator<Item = i64>) -> usize {
    values.into_iter().filter(|&value| value != 0).count()
}

/// Count of samples whose cached velocity feedforward was clamped.
pub fn clamp_engaged(samples: &[&CriticalObs]) -> usize {
    samples.iter().filter(|s| s.cached_velocity_clamped).count()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sign_agreement_ignores_zero_pairs() {
        let pairs = [(5, 3), (-2, -9), (4, -1), (0, 7), (3, 0), (0, 0)];
        assert_eq!(sign_agreement(pairs), (2, 3));
    }

    #[test]
    fn nonzero_count_skips_zeros() {
        assert_eq!(nonzero_count([0, 3, -1, 0]), 2);
    }
}
