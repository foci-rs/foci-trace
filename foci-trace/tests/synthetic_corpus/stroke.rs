//! Motion-stroke generator for the synthetic corpus.

use foci_trace_analysis::test_support::CriticalFields;

use crate::stream::Stream;

/// Critical sample period: 2 ms.
pub const PERIOD: u64 = 2_000;

/// One motion stroke: accelerate, cruise, decelerate, as critical frames every `PERIOD`.
#[derive(Clone, Copy)]
pub struct Stroke {
    /// FOC channel (critical source index).
    pub channel: u8,
    /// Tick of the first stroke sample.
    pub start_tick: u64,
    /// Samples while accelerating.
    pub accel: usize,
    /// Samples at cruise speed.
    pub cruise: usize,
    /// Samples while decelerating.
    pub decel: usize,
    /// Step increment per cruise sample.
    pub steps: i32,
    /// Chip velocity reading at cruise speed (0 for no velocity tracking).
    pub rpm: i32,
    /// Step position before the stroke.
    pub base_position: i32,
}

impl Stroke {
    /// Total sample count.
    pub fn samples(&self) -> usize {
        self.accel + self.cruise + self.decel
    }

    /// Tick of sample `index`.
    pub fn tick(&self, index: usize) -> u64 {
        self.start_tick + index as u64 * PERIOD
    }

    /// Tick after the last sample.
    pub fn end_tick(&self) -> u64 {
        self.tick(self.samples())
    }

    /// Step increment of sample `index`.
    fn increment(&self, index: usize) -> i32 {
        let (accel, cruise) = (self.accel, self.cruise);
        let steps = self.steps;
        if index < accel {
            (steps * (index as i32 + 1) / (accel as i32 + 1)).max(1)
        } else if index < accel + cruise {
            steps
        } else {
            let remaining = (self.samples() - index) as i32;
            (steps * remaining / (self.decel as i32 + 1)).max(1)
        }
    }

    /// The critical sample at `index`; advances `position` by the sample's step increment.
    pub fn frame(&self, index: usize, position: &mut i32) -> CriticalFields {
        let increment = self.increment(index);
        *position += increment;
        let velocity = if self.steps == 0 {
            0
        } else {
            self.rpm * increment / self.steps
        };
        sample(index, *position, velocity)
    }

    /// Writes the stroke's critical frames; `extras(stream, index, tick)` runs before each one.
    /// Returns the step position after the stroke.
    pub fn emit(
        &self,
        stream: &mut Stream,
        mut extras: impl FnMut(&mut Stream, usize, u64),
    ) -> i32 {
        let mut position = self.base_position;
        for index in 0..self.samples() {
            let tick = self.tick(index);
            extras(stream, index, tick);
            let fields = self.frame(index, &mut position);
            stream.critical(self.channel, tick, &fields);
        }
        position
    }
}

/// A critical sample with plausible torque, voltage and tracking values.
pub fn sample(index: usize, position: i32, velocity: i32) -> CriticalFields {
    let wobble = (index % 7) as u32;
    CriticalFields {
        step_position: position,
        tmc_position_actual: position - 3,
        position_error: 40 + (index % 5) as i32,
        target_velocity: velocity,
        pid_velocity_actual: velocity,
        cached_pid_velocity_offset: 10,
        velocity_error: if velocity == 0 { 0 } else { 2 },
        enable_and_direction: 0x81,
        interim_pidin_target_torque: 120,
        interim_pid_torque_target_actual: (120 << 16) | (100 + wobble),
        interim_foc_uq_ud: (200 << 16) | (300 + wobble),
        interim_foc_uq_ud_limited: (200 << 16) | (300 + wobble),
        accel_feedforward_gain_permille: 1000,
        ..CriticalFields::default()
    }
}

/// Writes `count` idle critical frames (constant position) from `start_tick`; returns the next
/// free tick.
pub fn idle(stream: &mut Stream, channel: u8, start_tick: u64, count: usize, position: i32) -> u64 {
    for index in 0..count {
        let tick = start_tick + index as u64 * PERIOD;
        stream.critical(channel, tick, &sample(index, position, 0));
    }
    start_tick + count as u64 * PERIOD
}

/// Writes `count` moving critical frames (`steps` per frame at `rpm`); returns the next free tick
/// and the step position.
pub fn moving(
    stream: &mut Stream,
    channel: u8,
    start_tick: u64,
    count: usize,
    (position, steps, rpm): (i32, i32, i32),
) -> (u64, i32) {
    let mut position = position;
    for index in 0..count {
        position += steps;
        let tick = start_tick + index as u64 * PERIOD;
        stream.critical(channel, tick, &sample(index, position, rpm));
    }
    (start_tick + count as u64 * PERIOD, position)
}
