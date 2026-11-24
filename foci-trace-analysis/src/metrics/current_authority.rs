//! Near-limit current authority, voltage-rail and torque-command saturation of a segment.
//!
//! Ports `_current_authority_report`, `_select_near_limit_samples`, `_current_path_deltas`,
//! `_near_limit_longest_run_s`, `_nearest_critical`, `_nearest_control_detail` and `_sign_matches`
//! from the Python analyzer.

use std::collections::BTreeSet;

use crate::ingest::traces::{ControlDetailObs, CriticalObs, CurrentPathObs};
use crate::report::CurrentAuthority;
use crate::stats::{median, min_max, rounded_median};

/// Fraction of the torque limit at which a torque target counts as near the limit.
const NEAR_LIMIT_FRACTION: f64 = 0.8;
/// Fraction of a limit at which a value counts as on the rail or saturated.
const RAIL_FRACTION: f64 = 0.98;

/// Largest torque limit among `details`; zero when there are none.
pub fn torque_limit(details: &[&ControlDetailObs]) -> i32 {
    details.iter().map(|d| d.torque_limit).max().unwrap_or(0)
}

/// Largest voltage limit among `details`, falling back to the largest `|uq_limited|` of
/// `samples` when no detail carries one.
pub fn voltage_limit_with_fallback(details: &[&ControlDetailObs], samples: &[&CriticalObs]) -> i32 {
    let limit = details.iter().map(|d| d.voltage_limit).max().unwrap_or(0);
    if limit != 0 {
        return limit;
    }
    samples
        .iter()
        .map(|s| i32::from(s.uq_limited).abs())
        .max()
        .unwrap_or(0)
}

/// Integer threshold `limit * fraction`, truncated toward zero.
fn threshold(limit: i32, fraction: f64) -> i32 {
    (f64::from(limit) * fraction) as i32
}

/// Samples whose limited q voltage is on the rail for `voltage_limit`.
pub fn voltage_rail_samples(samples: &[&CriticalObs], voltage_limit: i32) -> usize {
    let rail = threshold(voltage_limit, RAIL_FRACTION);
    if rail <= 0 {
        return 0;
    }
    samples
        .iter()
        .filter(|s| i32::from(s.uq_limited).abs() >= rail)
        .count()
}

/// The critical sample closest in time to `ticks`; the first one wins a tie.
pub(crate) fn nearest_critical<'a>(samples: &[&'a CriticalObs], ticks: u64) -> &'a CriticalObs {
    samples
        .iter()
        .min_by_key(|s| s.timestamp_ticks.abs_diff(ticks))
        .expect("segment has samples")
}

/// The control detail closest in time to `ticks`; the first one wins a tie.
fn nearest_control_detail<'a>(
    details: &[&'a ControlDetailObs],
    ticks: u64,
) -> Option<&'a ControlDetailObs> {
    details
        .iter()
        .min_by_key(|d| d.timestamp_ticks.abs_diff(ticks))
        .copied()
}

/// Torque-command saturation of a segment.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CommandSaturation {
    /// Range of the torque commands; `None` without control details.
    pub command_range: Option<(i64, i64)>,
    /// Control details whose command magnitude reaches 98 percent of the torque limit.
    pub saturated_samples: usize,
    /// Median `|actual| / |command|` over the saturated details with a non-zero command.
    pub actual_to_command_abs_median: Option<f64>,
}

/// Torque-command saturation of `details` against the nearest actual torque in `samples`.
pub fn command_saturation(
    samples: &[&CriticalObs],
    details: &[&ControlDetailObs],
) -> CommandSaturation {
    let commands: Vec<i64> = details
        .iter()
        .map(|d| i64::from(d.torque_command))
        .collect();
    let saturation_threshold = threshold(torque_limit(details), RAIL_FRACTION);
    let saturated: Vec<&&ControlDetailObs> = details
        .iter()
        .filter(|d| saturation_threshold > 0 && d.torque_command.abs() >= saturation_threshold)
        .collect();
    let ratios: Vec<f64> = saturated
        .iter()
        .filter(|d| d.torque_command != 0)
        .map(|d| {
            let actual = nearest_critical(samples, d.timestamp_ticks).actual_torque;
            f64::from(actual).abs() / f64::from(d.torque_command).abs()
        })
        .collect();
    CommandSaturation {
        command_range: min_max(&commands),
        saturated_samples: saturated.len(),
        actual_to_command_abs_median: median(&ratios),
    }
}

/// Whether two values are both negative, both positive or both zero.
fn sign_matches(left: i16, right: i16) -> bool {
    left.signum() == right.signum()
}

/// Seconds of the longest run of consecutive near-limit samples; zero without a clock.
///
/// A run's length is the tick span between its first and last sample, and only a strictly
/// longer run replaces the current longest.
fn near_limit_longest_run_s(
    samples: &[&CriticalObs],
    near_limit_ticks: &BTreeSet<u64>,
    clock_hz: u32,
) -> f64 {
    if clock_hz == 0 {
        return 0.0;
    }
    let mut longest: Option<(u64, u64)> = None;
    let mut current: Option<(u64, u64)> = None;
    let close = |run: Option<(u64, u64)>, longest: &mut Option<(u64, u64)>| {
        if let Some((start, end)) = run
            && longest.is_none_or(|(l_start, l_end)| end - start > l_end - l_start)
        {
            *longest = Some((start, end));
        }
    };
    for sample in samples {
        let ticks = sample.timestamp_ticks;
        if near_limit_ticks.contains(&ticks) {
            current = Some((current.map_or(ticks, |(start, _)| start), ticks));
        } else {
            close(current.take(), &mut longest);
        }
    }
    close(current, &mut longest);
    longest.map_or(0.0, |(start, end)| {
        (end - start) as f64 / f64::from(clock_hz)
    })
}

/// Median of integer values rounded half to even, as Python's `round(median(ints))`.
fn median_int(values: impl Iterator<Item = i64>) -> Option<i64> {
    let floats: Vec<f64> = values.map(|v| v as f64).collect();
    median(&floats).map(|m| m.round_ties_even() as i64)
}

/// Current-path ratios and ADC deltas for the near-limit samples.
struct PathDeltas {
    iq_to_actual: Vec<f64>,
    adc_i0: Vec<i64>,
    adc_i1: Vec<i64>,
}

/// Current-path frames whose nearest critical sample is near the limit.
fn current_path_deltas(
    samples: &[&CriticalObs],
    paths: &[&CurrentPathObs],
    near_limit_ticks: &BTreeSet<u64>,
) -> PathDeltas {
    let baseline_i0 = median_int(paths.iter().map(|p| i64::from(p.adc_i0_raw)));
    let baseline_i1 = median_int(paths.iter().map(|p| i64::from(p.adc_i1_raw)));
    let mut deltas = PathDeltas {
        iq_to_actual: Vec::new(),
        adc_i0: Vec::new(),
        adc_i1: Vec::new(),
    };
    for path in paths {
        let critical = nearest_critical(samples, path.timestamp_ticks);
        if !near_limit_ticks.contains(&critical.timestamp_ticks) {
            continue;
        }
        if critical.actual_torque != 0 {
            deltas
                .iq_to_actual
                .push(f64::from(path.foc_iq).abs() / f64::from(critical.actual_torque).abs());
        }
        if let Some(baseline) = baseline_i0 {
            deltas.adc_i0.push(i64::from(path.adc_i0_raw) - baseline);
        }
        if let Some(baseline) = baseline_i1 {
            deltas.adc_i1.push(i64::from(path.adc_i1_raw) - baseline);
        }
    }
    deltas
}

/// Near-limit current authority of one segment; `None` without a torque limit or near-limit
/// samples.
///
/// `samples` must not be empty.
pub fn report(
    samples: &[&CriticalObs],
    details: &[&ControlDetailObs],
    paths: &[&CurrentPathObs],
    clock_hz: u32,
) -> Option<CurrentAuthority> {
    let torque_limit = torque_limit(details);
    if torque_limit <= 0 {
        return None;
    }
    let near_threshold = threshold(torque_limit, NEAR_LIMIT_FRACTION);
    let near_limit: Vec<(&CriticalObs, Option<&ControlDetailObs>)> = samples
        .iter()
        .filter(|s| i32::from(s.torque_target).abs() >= near_threshold)
        .map(|s| (*s, nearest_control_detail(details, s.timestamp_ticks)))
        .collect();
    if near_limit.is_empty() {
        return None;
    }
    let near_limit_ticks: BTreeSet<u64> =
        near_limit.iter().map(|(s, _)| s.timestamp_ticks).collect();
    let voltage_limit = details.iter().map(|d| d.voltage_limit).max().unwrap_or(0);
    let voltage_rail = threshold(voltage_limit, RAIL_FRACTION);

    let mut actual_to_command = Vec::new();
    let mut target_to_command = Vec::new();
    let mut actual_to_target = Vec::new();
    let mut uq_to_limit = Vec::new();
    let mut uq_limited = Vec::new();
    let mut uq_delta = Vec::new();
    let mut sign_agreement = 0;
    let mut voltage_rail_samples = 0;
    for (critical, detail) in &near_limit {
        let command = detail.map_or(i32::from(critical.torque_target), |d| d.torque_command);
        let actual = f64::from(critical.actual_torque).abs();
        let target = f64::from(critical.torque_target).abs();
        uq_limited.push(i64::from(critical.uq_limited));
        uq_delta.push(i64::from(critical.uq_requested) - i64::from(critical.uq_limited));
        let uq_magnitude = i32::from(critical.uq_limited).abs();
        if voltage_limit > 0 {
            uq_to_limit.push(f64::from(uq_magnitude) / f64::from(voltage_limit));
        }
        if voltage_rail > 0 && uq_magnitude >= voltage_rail {
            voltage_rail_samples += 1;
        }
        if command != 0 {
            actual_to_command.push(actual / f64::from(command).abs());
            target_to_command.push(target / f64::from(command).abs());
        }
        if critical.torque_target != 0 {
            actual_to_target.push(actual / target);
        }
        if sign_matches(critical.actual_torque, critical.torque_target) {
            sign_agreement += 1;
        }
    }
    let deltas = current_path_deltas(samples, paths, &near_limit_ticks);
    Some(CurrentAuthority {
        near_limit_samples: near_limit.len(),
        near_limit_sample_coverage: near_limit.len() as f64 / samples.len() as f64,
        near_limit_longest_run_s: near_limit_longest_run_s(samples, &near_limit_ticks, clock_hz),
        sign_agreement_samples: sign_agreement,
        actual_to_command_abs_median: rounded_median(&actual_to_command),
        target_to_command_abs_median: rounded_median(&target_to_command),
        actual_to_target_abs_median: rounded_median(&actual_to_target),
        iq_to_actual_abs_median: rounded_median(&deltas.iq_to_actual),
        uq_limited_range: min_max(&uq_limited).expect("near-limit samples exist"),
        uq_delta_range: min_max(&uq_delta).expect("near-limit samples exist"),
        uq_to_limit_abs_median: rounded_median(&uq_to_limit),
        voltage_rail_samples,
        adc_i0_delta_range: min_max(&deltas.adc_i0),
        adc_i1_delta_range: min_max(&deltas.adc_i1),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::metrics::fixtures::{critical_at, detail_at, path_at};

    fn refs<T>(items: &[T]) -> Vec<&T> {
        items.iter().collect()
    }

    #[test]
    fn near_limit_longest_run_picks_longest_consecutive_span() {
        let samples: Vec<CriticalObs> = (0..8).map(|i| critical_at(i * 10)).collect();
        let near: BTreeSet<u64> = [10, 20, 40, 50, 60, 70].into();
        // Runs: 10..20 (10 ticks) and 40..70 (30 ticks).
        assert_eq!(near_limit_longest_run_s(&refs(&samples), &near, 100), 0.3);
        assert_eq!(near_limit_longest_run_s(&refs(&samples), &near, 0), 0.0);
        // A tie keeps the earlier run; a single-sample run spans zero ticks.
        let tie: BTreeSet<u64> = [0, 10, 40, 50].into();
        assert_eq!(near_limit_longest_run_s(&refs(&samples), &tie, 100), 0.1);
        let single: BTreeSet<u64> = [30].into();
        assert_eq!(near_limit_longest_run_s(&refs(&samples), &single, 100), 0.0);
    }

    #[test]
    fn no_torque_limit_means_no_current_authority() {
        let mut sample = critical_at(0);
        sample.torque_target = 500;
        let no_limit = detail_at(0, 100, 0, 0);
        assert!(report(&[&sample], &[], &[], 1000).is_none());
        assert!(report(&[&sample], &[&no_limit], &[], 1000).is_none());
    }

    #[test]
    fn no_near_limit_sample_means_no_current_authority() {
        let mut sample = critical_at(0);
        sample.torque_target = 700;
        let detail = detail_at(0, 100, 0, 1000);
        assert!(report(&[&sample], &[&detail], &[], 1000).is_none());
    }

    #[test]
    fn voltage_limit_falls_back_to_max_abs_uq_when_no_detail() {
        let mut low = critical_at(0);
        low.uq_limited = -300;
        let mut high = critical_at(10);
        high.uq_limited = 1000;
        let samples = [&low, &high];
        assert_eq!(voltage_limit_with_fallback(&[], &samples), 1000);
        assert_eq!(voltage_rail_samples(&samples, 1000), 1);
        let detail = detail_at(0, 0, 4000, 0);
        assert_eq!(voltage_limit_with_fallback(&[&detail], &samples), 4000);
        assert_eq!(voltage_rail_samples(&samples, 4000), 0);
        assert_eq!(voltage_rail_samples(&samples, 0), 0);
    }

    #[test]
    fn report_summarises_near_limit_samples_and_current_path() {
        let mut a = critical_at(0);
        (
            a.torque_target,
            a.actual_torque,
            a.uq_limited,
            a.uq_requested,
        ) = (900, 450, 980, 1100);
        let mut b = critical_at(10);
        (
            b.torque_target,
            b.actual_torque,
            b.uq_limited,
            b.uq_requested,
        ) = (-900, 900, 100, 100);
        let mut quiet = critical_at(20);
        quiet.torque_target = 100;
        let detail = detail_at(5, 600, 1000, 1000);
        let mut path = path_at(1, 200, 2000);
        path.adc_i1_raw = 40;
        let authority = report(&[&a, &b, &quiet], &[&detail], &[&path], 1000).expect("report");
        assert_eq!(authority.near_limit_samples, 2);
        assert!((authority.near_limit_sample_coverage - 2.0 / 3.0).abs() < 1e-12);
        assert_eq!(authority.near_limit_longest_run_s, 0.01);
        assert_eq!(authority.sign_agreement_samples, 1);
        // Both samples pair with the single detail (command 600).
        assert_eq!(authority.actual_to_command_abs_median, Some(1.125));
        assert_eq!(authority.target_to_command_abs_median, Some(1.5));
        assert_eq!(authority.actual_to_target_abs_median, Some(0.75));
        assert_eq!(authority.uq_limited_range, (100, 980));
        assert_eq!(authority.uq_delta_range, (0, 120));
        assert_eq!(authority.uq_to_limit_abs_median, Some(0.54));
        assert_eq!(authority.voltage_rail_samples, 1);
        // The path frame is nearest to `a`; a single path frame is its own baseline.
        assert_eq!(authority.iq_to_actual_abs_median, Some(0.444));
        assert_eq!(authority.adc_i0_delta_range, Some((0, 0)));
        assert_eq!(authority.adc_i1_delta_range, Some((0, 0)));
    }

    #[test]
    fn command_saturation_counts_commands_at_98_percent_of_the_limit() {
        let mut sample = critical_at(0);
        sample.actual_torque = -490;
        let at_rail = detail_at(0, -980, 0, 1000);
        let below = detail_at(10, 979, 0, 1000);
        let zero = detail_at(20, 0, 0, 1000);
        let saturation = command_saturation(&[&sample], &[&at_rail, &below, &zero]);
        assert_eq!(saturation.command_range, Some((-980, 979)));
        assert_eq!(saturation.saturated_samples, 1);
        assert_eq!(saturation.actual_to_command_abs_median, Some(0.5));
        let none = command_saturation(&[&sample], &[]);
        assert_eq!(none.command_range, None);
        assert_eq!(none.actual_to_command_abs_median, None);
    }

    #[test]
    fn nearest_lookups_prefer_the_first_on_a_tie() {
        let early = detail_at(0, 1, 0, 0);
        let late = detail_at(10, 2, 0, 0);
        assert_eq!(
            nearest_control_detail(&[&early, &late], 5)
                .unwrap()
                .torque_command,
            1
        );
        assert_eq!(nearest_control_detail(&[], 5), None);
    }

    #[test]
    fn median_int_rounds_half_to_even() {
        assert_eq!(median_int([1, 2].into_iter()), Some(2));
        assert_eq!(median_int([2, 3].into_iter()), Some(2));
        assert_eq!(median_int(std::iter::empty()), None);
    }
}
