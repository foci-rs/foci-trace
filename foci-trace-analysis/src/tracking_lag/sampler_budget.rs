//! The sampler-overrun verdict of one device, read from board status frames around its motion.

use crate::ingest::boot::BootTrace;
use crate::ingest::continuity::BoundaryKind;
use crate::ingest::device::DeviceTrace;
use crate::ingest::traces::{SourceKey, StatusObs};

use super::runs::{is_valid, velocity};
use super::{BOARD_THRESHOLD_CYCLES, BRACKET_MS, MIN_SPEED_RPM, SamplerBudget, UnbracketedReason};

/// Source of the board status frames that carry the sampler counters.
const BOARD_STATUS_SOURCE: SourceKey = SourceKey {
    kind: 0,
    index: 255,
};

/// The sampler counters of a board status frame, when it carries them.
fn counters(status: &StatusObs) -> Option<(u32, u32)> {
    Some((
        status.trace_deadline_pressure_count?,
        status.max_spi_sample_cycles?,
    ))
}

fn unbracketed(device_index: u16, reason: UnbracketedReason) -> SamplerBudget {
    SamplerBudget {
        device_index,
        reason: Some(reason),
        max_spi_sample_cycles: None,
        pressure_delta: None,
        threshold_cycles: None,
        max_before_motion: None,
    }
}

/// The board threshold of `product`, when the product is known.
fn threshold_cycles(product: &str) -> Option<u32> {
    BOARD_THRESHOLD_CYCLES
        .iter()
        .find(|(name, _)| *name == product)
        .map(|&(_, cycles)| cycles)
}

/// Read the sampler-overrun budget from board status frames bracketing the device's motion.
///
/// The motion and both bracketing status frames must share one boot: the deadline-pressure and
/// cycle counters reset on reboot, so a bracket that spans one subtracts counters from different
/// epochs and can report a clean budget for a capture that actually overran.
pub(super) fn sampler_budget(device: &DeviceTrace, ticks_per_ms: f64) -> SamplerBudget {
    let index = device.index;
    let has_board_status = device
        .boots
        .iter()
        .flat_map(|boot| &boot.status)
        .any(|status| status.source_key == BOARD_STATUS_SOURCE && counters(status).is_some());
    if !has_board_status {
        return unbracketed(index, UnbracketedReason::NoBoardStatusSource);
    }

    let moving = |boot: &&BootTrace| {
        boot.critical
            .iter()
            .any(|frame| is_valid(frame) && velocity(frame).abs() >= MIN_SPEED_RPM)
    };
    let motion_boots: Vec<&BootTrace> = device.boots.iter().filter(moving).collect();
    let Some((&boot, rest)) = motion_boots.split_first() else {
        return unbracketed(index, UnbracketedReason::NoMotion);
    };
    if !rest.is_empty() {
        return unbracketed(index, UnbracketedReason::RebootDuringCapture);
    }

    let rebooted = device
        .boundaries
        .iter()
        .any(|boundary| boundary.kind == BoundaryKind::BootChange);
    let motion_ticks: Vec<u64> = boot
        .critical
        .iter()
        .filter(|frame| is_valid(frame) && velocity(frame).abs() >= MIN_SPEED_RPM)
        .map(|frame| frame.timestamp_ticks)
        .collect();
    let first_motion = *motion_ticks.iter().min().expect("motion boot has motion");
    let last_motion = *motion_ticks.iter().max().expect("motion boot has motion");
    let board_status = || {
        boot.status
            .iter()
            .filter(|status| status.source_key == BOARD_STATUS_SOURCE)
            .filter_map(|status| Some((status.timestamp_ticks, counters(status)?)))
    };

    let Some((_, (pressure_before, cycles_before))) =
        board_status().find(|&(tick, _)| tick < first_motion)
    else {
        let reason = if rebooted {
            UnbracketedReason::RebootDuringCapture
        } else {
            UnbracketedReason::NoStatusBeforeMotion
        };
        return unbracketed(index, reason);
    };
    let settled = last_motion as f64 + BRACKET_MS * ticks_per_ms;
    let Some((_, (pressure_after, cycles_after))) =
        board_status().rfind(|&(tick, _)| tick as f64 >= settled)
    else {
        let reason = if rebooted {
            UnbracketedReason::RebootDuringCapture
        } else {
            UnbracketedReason::NoStatusAfterMotion
        };
        return unbracketed(index, reason);
    };

    SamplerBudget {
        device_index: index,
        reason: None,
        max_spi_sample_cycles: Some(cycles_after),
        pressure_delta: Some(i64::from(pressure_after) - i64::from(pressure_before)),
        threshold_cycles: threshold_cycles(&device.info.product),
        max_before_motion: Some(cycles_before),
    }
}
