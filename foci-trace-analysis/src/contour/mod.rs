//! CoreXY contour error: the two motors' samples are paired, grouped into moves, projected onto
//! the commanded path and classified.
//!
//! Ports `contour.py` and the `_contour_*` helpers of `analyze.py`.

pub mod classify;
pub mod pairing;
pub mod projection;

pub use classify::{ContourClass, classify_path_shape, classify_phase};
pub use pairing::{MotorSample, PairedMotorSample, pair_groups, pair_samples};
pub use projection::{corexy_to_xy, project_path_error, rms};

use crate::config::{Config, CorexySelectors};
use crate::error::AnalysisError;
use crate::ingest::Ingested;
use crate::ingest::device::DeviceTrace;
use crate::metrics::gaps::{
    CONTROL_DETAIL_GAP_SUSPECT_S, CRITICAL_GAP_SUSPECT_S, CURRENT_PATH_GAP_SUSPECT_S,
};
use crate::metrics::segment_reports;
use crate::phase::PostDiscriminator;
use crate::report::{ContourSegment, SegmentReport};
use crate::segment::{device_motion_groups, source_samples};

/// Nanoseconds per millisecond.
const NS_PER_MS: f64 = 1_000_000.0;
/// Nanoseconds per second.
const NS_PER_S: f64 = 1_000_000_000.0;

/// A motion segment's host-time extent with its report.
struct SegmentSpan {
    start_ns: i64,
    end_ns: i64,
    report: SegmentReport,
}

/// The device a selector names: `dev<N>`, its USB serial or its metadata serial.
///
/// # Errors
///
/// [`AnalysisError::SelectorNoMatch`] when no device matches,
/// [`AnalysisError::SelectorAmbiguous`] when several do.
pub fn select_device<'a>(
    ingested: &'a Ingested,
    selector: &str,
) -> Result<&'a DeviceTrace, AnalysisError> {
    let mut matches = ingested.devices.values().filter(|device| {
        selector == format!("dev{}", device.index)
            || selector == device.info.serial
            || selector == device.metadata_serial
    });
    let first = matches
        .next()
        .ok_or_else(|| AnalysisError::SelectorNoMatch(selector.to_owned()))?;
    match matches.next() {
        Some(_) => Err(AnalysisError::SelectorAmbiguous(selector.to_owned())),
        None => Ok(first),
    }
}

/// Every critical sample of `device` as a motor sample, ordered by host receive time.
fn motor_samples(device: &DeviceTrace) -> Vec<MotorSample> {
    let mut samples: Vec<MotorSample> = device
        .critical_boot_order
        .iter()
        .flat_map(|&boot| device.boots[boot].critical.iter())
        .map(|obs| MotorSample {
            host_ns: obs.host_ns as i64,
            commanded: f64::from(obs.step_position),
            actual: f64::from(obs.tmc_position_actual),
        })
        .collect();
    samples.sort_by_key(|sample| sample.host_ns);
    samples
}

/// The host-time extent and report of each motion segment of `device`.
fn segment_spans(device: &DeviceTrace, config: &Config) -> Vec<SegmentSpan> {
    device_motion_groups(device, config)
        .into_iter()
        .zip(segment_reports(device, config))
        .map(|(group, report)| {
            let samples = source_samples(&device.boots[group.boot_index], group.source);
            let hosts = samples[group.range].iter().map(|obs| obs.host_ns as i64);
            SegmentSpan {
                start_ns: hosts.clone().min().expect("a motion group has samples"),
                end_ns: hosts.max().expect("a motion group has samples"),
                report,
            }
        })
        .collect()
}

/// Reports of the segments whose host-time extent overlaps the pair group's.
fn overlapping_segments<'a>(
    pairs: &[PairedMotorSample],
    spans: &'a [SegmentSpan],
) -> Vec<&'a SegmentReport> {
    let hosts = || {
        pairs
            .iter()
            .flat_map(|pair| [pair.plus.host_ns, pair.minus.host_ns])
    };
    let group_start = hosts().min().expect("a pair group has pairs");
    let group_end = hosts().max().expect("a pair group has pairs");
    spans
        .iter()
        .filter(|span| span.start_ns <= group_end && span.end_ns >= group_start)
        .map(|span| &span.report)
        .collect()
}

/// `LoopActive` if any phase says so, else `SettlingPossible` if any does, else none.
fn post_discriminator(segments: &[&SegmentReport]) -> Option<PostDiscriminator> {
    let found: Vec<PostDiscriminator> = segments
        .iter()
        .flat_map(|segment| segment.phase_reports.iter())
        .filter_map(|phase| phase.post_discriminator)
        .collect();
    [
        PostDiscriminator::LoopActive,
        PostDiscriminator::SettlingPossible,
    ]
    .into_iter()
    .find(|wanted| found.contains(wanted))
}

fn position_trace_gap(segments: &[&SegmentReport]) -> bool {
    segments
        .iter()
        .any(|segment| segment.critical_max_gap_s > CRITICAL_GAP_SUSPECT_S)
}

fn support_trace_gap(segments: &[&SegmentReport]) -> bool {
    segments.iter().any(|segment| {
        segment
            .control_detail_max_gap_s
            .is_some_and(|gap| gap > CONTROL_DETAIL_GAP_SUSPECT_S)
            || segment
                .current_path_max_gap_s
                .is_some_and(|gap| gap > CURRENT_PATH_GAP_SUSPECT_S)
    })
}

/// Summarize one paired group (at least two pairs) against its overlapping segments.
fn contour_segment(
    segment_index: usize,
    pairs: &[PairedMotorSample],
    overlapping: &[&SegmentReport],
) -> ContourSegment {
    let commanded: Vec<(f64, f64)> = pairs.iter().map(PairedMotorSample::commanded_xy).collect();
    let start = commanded[0];
    let end = commanded[commanded.len() - 1];
    let (along, cross): (Vec<f64>, Vec<f64>) = pairs
        .iter()
        .zip(&commanded)
        .map(|(pair, &commanded)| project_path_error(start, end, commanded, pair.actual_xy()))
        .unzip();
    let peak = |values: &[f64]| values.iter().map(|value| value.abs()).fold(0.0, f64::max);
    let (along_rms, cross_rms) = (rms(&along), rms(&cross));
    let position_gap = position_trace_gap(overlapping);
    let post = post_discriminator(overlapping);
    let max_pair_delta_ns = pairs
        .iter()
        .map(|pair| (pair.plus.host_ns - pair.minus.host_ns).abs())
        .max()
        .unwrap_or(0);
    ContourSegment {
        segment_index,
        samples: pairs.len(),
        duration_s: (pairs[pairs.len() - 1].host_ns - pairs[0].host_ns) as f64 / NS_PER_S,
        delta_x: end.0 - start.0,
        delta_y: end.1 - start.1,
        along_rms,
        along_peak: peak(&along),
        cross_rms,
        cross_peak: peak(&cross),
        final_along: along[along.len() - 1],
        final_cross: cross[cross.len() - 1],
        path_classification: classify_path_shape(along_rms, cross_rms),
        classification: classify_phase(along_rms, cross_rms, position_gap, post),
        position_trace_gap: position_gap,
        support_trace_gap: support_trace_gap(overlapping),
        post_discriminator: post,
        max_pair_delta_ms: max_pair_delta_ns as f64 / NS_PER_MS,
    }
}

/// Contour segments of the two CoreXY motors named by `selectors`.
///
/// # Errors
///
/// The selector error of the plus motor, else of the minus motor.
pub fn contour(
    ingested: &Ingested,
    selectors: &CorexySelectors,
    config: &Config,
) -> Result<Vec<ContourSegment>, AnalysisError> {
    let plus = select_device(ingested, &selectors.plus)?;
    let minus = select_device(ingested, &selectors.minus)?;
    let tolerance_ns = (config.contour_pair_tolerance_ms * NS_PER_MS) as i64;
    let pairs = pair_samples(&motor_samples(plus), &motor_samples(minus), tolerance_ns);
    let gap_ns = (config.motion_gap_s * NS_PER_S) as i64;
    let groups = pair_groups(&pairs, gap_ns, config.motion_min_steps as f64);
    let mut spans = segment_spans(plus, config);
    spans.extend(segment_spans(minus, config));
    Ok(groups
        .iter()
        .enumerate()
        .map(|(index, group)| contour_segment(index, group, &overlapping_segments(group, &spans)))
        .collect())
}
