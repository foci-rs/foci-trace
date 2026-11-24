//! Fitted position error of a motion segment.
//!
//! Ports `_fitted_transform`, `_fitted_residual`, `_residual_stats` and `_fitted_error_stats`:
//! the TMC actual position is regressed on the step position, and the residual is the step
//! command minus the step position the fit infers from the actual position.

use crate::ingest::traces::CriticalObs;
use crate::stats::{FittedTransform, linear_fit, rms_peak};

/// Root-mean-square and peak fitted error of a segment, in steps.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct FitStats {
    /// Root-mean-square residual.
    pub rms: f64,
    /// Largest absolute residual.
    pub peak: f64,
}

/// Least-squares fit of the actual position against the step position.
///
/// `None` for fewer than two samples, a constant step position, or a near-zero slope.
pub fn fit_segment(samples: &[&CriticalObs]) -> Option<FittedTransform> {
    let steps: Vec<f64> = samples.iter().map(|s| f64::from(s.step_position)).collect();
    let actuals: Vec<f64> = samples
        .iter()
        .map(|s| f64::from(s.tmc_position_actual))
        .collect();
    linear_fit(&steps, &actuals)
}

/// Residual of `sample` under `transform`, in steps.
pub fn residual(sample: &CriticalObs, transform: &FittedTransform) -> f64 {
    f64::from(sample.step_position)
        - (f64::from(sample.tmc_position_actual) - transform.intercept) / transform.slope
}

/// Fitted error of `samples`; zero when no fit exists.
pub fn fitted_error(samples: &[&CriticalObs]) -> FitStats {
    let Some(transform) = fit_segment(samples) else {
        return FitStats::default();
    };
    let residuals: Vec<f64> = samples.iter().map(|s| residual(s, &transform)).collect();
    let (rms, peak) = rms_peak(&residuals);
    FitStats { rms, peak }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::metrics::fixtures::critical_at;

    fn sample(step_position: i32, tmc_position_actual: i32) -> CriticalObs {
        CriticalObs {
            step_position,
            tmc_position_actual,
            ..critical_at(0)
        }
    }

    #[test]
    fn fit_error_of_perfect_line_is_zero() {
        let samples = [sample(0, 100), sample(10, 300), sample(20, 500)];
        let refs: Vec<&CriticalObs> = samples.iter().collect();
        let stats = fitted_error(&refs);
        assert!(stats.rms < 1e-9 && stats.peak < 1e-9);
    }

    #[test]
    fn fit_with_one_sample_is_none() {
        let only = sample(5, 50);
        assert_eq!(fit_segment(&[&only]), None);
        assert_eq!(fitted_error(&[&only]), FitStats::default());
    }

    #[test]
    fn constant_step_position_has_no_fit_and_zero_error() {
        let samples = [sample(7, 1), sample(7, 9)];
        let refs: Vec<&CriticalObs> = samples.iter().collect();
        assert_eq!(fit_segment(&refs), None);
        assert_eq!(fitted_error(&refs), FitStats::default());
    }

    #[test]
    fn outlier_sets_the_peak() {
        let samples = [sample(0, 0), sample(1, 10), sample(2, 20), sample(3, 40)];
        let refs: Vec<&CriticalObs> = samples.iter().collect();
        let stats = fitted_error(&refs);
        assert!(stats.peak > 0.0 && stats.rms > 0.0 && stats.rms <= stats.peak);
    }
}
