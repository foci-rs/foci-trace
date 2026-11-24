//! Nearest-neighbour pairing of the two CoreXY motors' samples and motion grouping.

use super::projection::corexy_to_xy;

/// Host-timestamped command and feedback sample of one motor.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct MotorSample {
    /// Host receive time in nanoseconds.
    pub host_ns: u64,
    /// Commanded step position.
    pub commanded: f64,
    /// Chip-reported actual position.
    pub actual: f64,
}

/// A plus-motor sample matched with the nearest minus-motor sample.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PairedMotorSample {
    /// Midpoint of the two host receive times (floored).
    pub host_ns: u64,
    /// Plus-motor sample.
    pub plus: MotorSample,
    /// Minus-motor sample.
    pub minus: MotorSample,
}

impl PairedMotorSample {
    /// Commanded toolhead position of the pair.
    pub fn commanded_xy(&self) -> (f64, f64) {
        corexy_to_xy(self.plus.commanded, self.minus.commanded)
    }

    /// Actual toolhead position of the pair.
    pub fn actual_xy(&self) -> (f64, f64) {
        corexy_to_xy(self.plus.actual, self.minus.actual)
    }
}

/// Floor of `(a + b) / 2` without overflowing `u64`.
fn midpoint_floor(a: u64, b: u64) -> u64 {
    ((u128::from(a) + u128::from(b)) / 2) as u64
}

/// Pair plus and minus samples by nearest host receive time within `tolerance_ns`.
///
/// Each minus sample is used at most once; inputs need not be sorted.
pub fn pair_samples(
    plus_samples: &[MotorSample],
    minus_samples: &[MotorSample],
    tolerance_ns: u64,
) -> Vec<PairedMotorSample> {
    let mut plus_sorted = plus_samples.to_vec();
    let mut minus_sorted = minus_samples.to_vec();
    plus_sorted.sort_by_key(|sample| sample.host_ns);
    minus_sorted.sort_by_key(|sample| sample.host_ns);
    let mut pairs = Vec::new();
    let mut minus_index = 0;
    for plus in plus_sorted {
        if minus_index >= minus_sorted.len() {
            break;
        }
        let distance = |index: usize| minus_sorted[index].host_ns.abs_diff(plus.host_ns);
        while minus_index + 1 < minus_sorted.len()
            && distance(minus_index + 1) <= distance(minus_index)
        {
            minus_index += 1;
        }
        let minus = minus_sorted[minus_index];
        if distance(minus_index) > tolerance_ns {
            if minus.host_ns < plus.host_ns {
                minus_index += 1;
            }
            continue;
        }
        pairs.push(PairedMotorSample {
            host_ns: midpoint_floor(plus.host_ns, minus.host_ns),
            plus,
            minus,
        });
        minus_index += 1;
    }
    pairs
}

/// Keep `pairs` as a group when it has two samples and enough commanded travel.
fn push_group(
    groups: &mut Vec<Vec<PairedMotorSample>>,
    pairs: Vec<PairedMotorSample>,
    min_delta: f64,
) {
    let (Some(first), Some(last)) = (pairs.first(), pairs.last()) else {
        return;
    };
    if pairs.len() < 2 {
        return;
    }
    let (start, end) = (first.commanded_xy(), last.commanded_xy());
    if (end.0 - start.0).hypot(end.1 - start.1) >= min_delta {
        groups.push(pairs);
    }
}

/// Group contiguous pairs whose commanded position changes, split at host-time gaps above
/// `gap_ns`, keeping groups that travel at least `min_delta` steps.
pub fn pair_groups(
    pairs: &[PairedMotorSample],
    gap_ns: u64,
    min_delta: f64,
) -> Vec<Vec<PairedMotorSample>> {
    let mut groups = Vec::new();
    let mut current: Vec<PairedMotorSample> = Vec::new();
    let Some(&first) = pairs.first() else {
        return groups;
    };
    let mut previous = first;
    for &pair in &pairs[1..] {
        if pair.host_ns.abs_diff(previous.host_ns) > gap_ns {
            push_group(&mut groups, std::mem::take(&mut current), min_delta);
        } else if previous.commanded_xy() != pair.commanded_xy() {
            if current.is_empty() {
                current.push(previous);
            }
            current.push(pair);
        } else if !current.is_empty() {
            push_group(&mut groups, std::mem::take(&mut current), min_delta);
        }
        previous = pair;
    }
    push_group(&mut groups, current, min_delta);
    groups
}
