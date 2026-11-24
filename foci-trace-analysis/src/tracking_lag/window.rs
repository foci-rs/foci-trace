//! The trimmed in-band cruise window of a run and its scoring.

use crate::stats::median;

use super::runs::{Run, is_valid, velocity};
use super::{
    CRUISE_BAND, ChannelKey, CruiseSegment, MIN_VALID_FRAMES, MIN_WINDOW_MS, SPARSE_INTERVAL_MS,
    SkipReason, SkippedRun, TRIM_MS, UNITS_PER_REV,
};
use crate::ingest::traces::CriticalObs;

/// The trimmed cruise window of one run.
struct Window<'a> {
    /// Every frame of the run inside the window, SPI-failed ones included.
    all: Vec<&'a CriticalObs>,
    /// The frames of `all` whose sample is valid.
    valid: Vec<&'a CriticalObs>,
    start_ms: f64,
    end_ms: f64,
}

fn sign(value: f64) -> f64 {
    f64::from(i8::from(value > 0.0) - i8::from(value < 0.0))
}

/// The linearly interpolated `quantile` of `values`.
fn percentile(values: &[f64], quantile: f64) -> f64 {
    let mut ordered = values.to_vec();
    ordered.sort_by(f64::total_cmp);
    if ordered.len() == 1 {
        return ordered[0];
    }
    let position = (ordered.len() - 1) as f64 * quantile;
    let low = position.floor() as usize;
    let high = (low + 1).min(ordered.len() - 1);
    ordered[low] + (ordered[high] - ordered[low]) * (position - low as f64)
}

/// The value at which half the total weight has accumulated, in ascending value order.
fn weighted_median(values: &[f64], weights: &[f64]) -> f64 {
    let mut pairs: Vec<(f64, f64)> = values
        .iter()
        .copied()
        .zip(weights.iter().copied())
        .collect();
    pairs.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.total_cmp(&b.1)));
    let half = weights.iter().sum::<f64>() / 2.0;
    let mut running = 0.0;
    for &(value, weight) in &pairs {
        running += weight;
        if running >= half {
            return value;
        }
    }
    pairs[pairs.len() - 1].0
}

/// Inclusive bounds of the longest true run, earliest on a tie.
fn longest_true_span(flags: &[bool]) -> Option<(usize, usize)> {
    let mut best: Option<(usize, usize)> = None;
    let mut best_length = 0;
    let mut start: Option<usize> = None;
    for (index, flag) in flags.iter().copied().chain([false]).enumerate() {
        if flag {
            start.get_or_insert(index);
        } else if let Some(begin) = start.take()
            && index - begin > best_length
        {
            best_length = index - begin;
            best = Some((begin, index - 1));
        }
    }
    best
}

fn time_ms(frame: &CriticalObs, ticks_per_ms: f64) -> f64 {
    frame.timestamp_ticks as f64 / ticks_per_ms
}

/// Weight each valid frame by the time until the next one, the median gap for the last.
fn valid_weights(valid: &[&CriticalObs], ticks_per_ms: f64) -> Vec<f64> {
    let mut gaps: Vec<f64> = valid
        .windows(2)
        .map(|pair| {
            let elapsed = i128::from(pair[1].timestamp_ticks) - i128::from(pair[0].timestamp_ticks);
            elapsed as f64 / ticks_per_ms
        })
        .collect();
    let last = median(&gaps).expect("a run with two valid frames has a gap");
    gaps.push(last);
    gaps
}

/// The trimmed in-band window of a run, or `None` when trimming empties it.
fn plateau_window<'a>(run: &Run<'a>, ticks_per_ms: f64) -> Option<Window<'a>> {
    let valid: Vec<&CriticalObs> = run.frames.iter().copied().filter(|f| is_valid(f)).collect();
    let speeds: Vec<f64> = valid.iter().map(|frame| velocity(frame).abs()).collect();
    let reference = weighted_median(&speeds, &valid_weights(&valid, ticks_per_ms));
    let band = CRUISE_BAND * reference;
    let in_band: Vec<bool> = speeds
        .iter()
        .map(|s| (s - reference).abs() <= band)
        .collect();
    let (first, last) = longest_true_span(&in_band)?;

    let start_ms = time_ms(valid[first], ticks_per_ms) + TRIM_MS;
    let end_ms = time_ms(valid[last], ticks_per_ms) - TRIM_MS;
    let inside = |frame: &&CriticalObs| {
        let t = time_ms(frame, ticks_per_ms);
        start_ms <= t && t <= end_ms
    };
    let window_valid: Vec<&CriticalObs> =
        valid[first..=last].iter().copied().filter(inside).collect();
    if window_valid.is_empty() {
        return None;
    }
    let all = run.frames.iter().copied().filter(inside).collect();
    Some(Window {
        all,
        valid: window_valid,
        start_ms,
        end_ms,
    })
}

fn segment_stats(
    channel: ChannelKey,
    window: &Window,
    ticks_per_ms: f64,
    mm_per_rev: Option<f64>,
) -> CruiseSegment {
    let speeds: Vec<f64> = window.valid.iter().map(|f| velocity(f)).collect();
    let speed_rpm = median(&speeds).expect("window has valid frames");
    let errors: Vec<f64> = window
        .valid
        .iter()
        .map(|f| f64::from(f.position_error))
        .collect();
    let error_median = median(&errors).expect("window has valid frames");
    let units_per_ms = speed_rpm.abs() * f64::from(UNITS_PER_REV) / 60_000.0;
    let offsets: Vec<f64> = window
        .valid
        .iter()
        .map(|f| f64::from(f.cached_velocity_offset))
        .collect();
    let offset_median = median(&offsets).expect("window has valid frames");
    let times: Vec<f64> = window
        .all
        .iter()
        .map(|f| time_ms(f, ticks_per_ms))
        .collect();
    let gaps: Vec<f64> = times.windows(2).map(|pair| pair[1] - pair[0]).collect();
    let interval_median = median(&gaps).expect("window holds at least two frames");
    CruiseSegment {
        channel,
        start_ms: window.start_ms,
        end_ms: window.end_ms,
        valid_frames: window.valid.len(),
        excluded_frames: window.all.len() - window.valid.len(),
        speed_rpm,
        offset_ratio: (offset_median != 0.0).then(|| offset_median / speed_rpm),
        clamped: window.valid.iter().any(|f| f.cached_velocity_clamped),
        error_median_units: error_median,
        error_iqr_units: percentile(&errors, 0.75) - percentile(&errors, 0.25),
        lag_ms: sign(speed_rpm) * error_median / units_per_ms,
        interval_median_ms: interval_median,
        interval_max_ms: gaps.iter().copied().fold(f64::NEG_INFINITY, f64::max),
        sparse: interval_median > SPARSE_INTERVAL_MS,
        mm: mm_per_rev.map(|mm| error_median / f64::from(UNITS_PER_REV) * mm),
    }
}

/// Score one motion run, or explain why it is not measurable.
pub(super) fn run_outcome(
    channel: ChannelKey,
    run: &Run,
    ticks_per_ms: f64,
    mm_per_rev: Option<f64>,
) -> Result<CruiseSegment, SkippedRun> {
    let skip = |reason: SkipReason| SkippedRun {
        channel,
        start_ms: time_ms(run.frames[0], ticks_per_ms),
        end_ms: time_ms(run.frames[run.frames.len() - 1], ticks_per_ms),
        reason,
    };
    if run.frames.iter().filter(|f| is_valid(f)).count() < 2 {
        return Err(skip(SkipReason::FewValidFrames));
    }
    let Some(window) = plateau_window(run, ticks_per_ms) else {
        return Err(skip(run.end_cause.unwrap_or(SkipReason::ShortWindow)));
    };
    if window.end_ms - window.start_ms < MIN_WINDOW_MS {
        return Err(skip(run.end_cause.unwrap_or(SkipReason::ShortWindow)));
    }
    if window.valid.len() < MIN_VALID_FRAMES {
        return Err(skip(run.end_cause.unwrap_or(SkipReason::FewValidFrames)));
    }
    Ok(segment_stats(channel, &window, ticks_per_ms, mm_per_rev))
}
