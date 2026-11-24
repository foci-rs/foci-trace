//! Per-segment metrics: fitted error, trace gaps, current authority and feedforward.

pub mod feedforward;
pub mod fit_error;
pub mod gaps;

#[cfg(test)]
mod fixtures;
