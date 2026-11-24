//! Fitted position error of a motion segment.
//!
//! Ports `_fitted_transform`, `_fitted_residual`, `_residual_stats` and `_fitted_error_stats`:
//! the TMC actual position is regressed on the step position, and the residual is the step
//! command minus the step position the fit infers from the actual position.

use crate::ingest::traces::CriticalObs;
use crate::stats::{FittedTransform, linear_fit, median, rms_peak};

/// Root-mean-square, peak, median and final fitted error of a sample set, in steps.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct FitStats {
    /// Root-mean-square residual.
    pub rms: f64,
    /// Largest absolute residual.
    pub peak: f64,
    /// Median signed residual.
    pub median: f64,
    /// Signed residual of the last sample.
    pub final_residual: f64,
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

/// Residual of `sample` under `transform` against `command` instead of its own step position.
pub fn residual_against(command: i32, sample: &CriticalObs, transform: &FittedTransform) -> f64 {
    f64::from(command)
        - (f64::from(sample.tmc_position_actual) - transform.intercept) / transform.slope
}

/// Residual of `sample` under `transform`, in steps.
pub fn residual(sample: &CriticalObs, transform: &FittedTransform) -> f64 {
    residual_against(sample.step_position, sample, transform)
}

/// Summary of `residuals`; all zero when empty.
pub fn residual_stats(residuals: &[f64]) -> FitStats {
    let (rms, peak) = rms_peak(residuals);
    FitStats {
        rms,
        peak,
        median: median(residuals).unwrap_or(0.0),
        final_residual: residuals.last().copied().unwrap_or(0.0),
    }
}

/// Fitted error of `samples`; zero when no fit exists.
pub fn fitted_error(samples: &[&CriticalObs]) -> FitStats {
    let Some(transform) = fit_segment(samples) else {
        return FitStats::default();
    };
    let residuals: Vec<f64> = samples.iter().map(|s| residual(s, &transform)).collect();
    residual_stats(&residuals)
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
    fn residual_stats_reports_median_and_final_residual() {
        let stats = residual_stats(&[3.0, -1.0, 2.0, 10.0]);
        assert_eq!(stats.median, 2.5);
        assert_eq!(stats.final_residual, 10.0);
        assert_eq!(stats.peak, 10.0);
    }

    #[test]
    fn outlier_sets_the_peak() {
        let samples = [sample(0, 0), sample(1, 10), sample(2, 20), sample(3, 40)];
        let refs: Vec<&CriticalObs> = samples.iter().collect();
        let stats = fitted_error(&refs);
        assert!(stats.peak > 0.0 && stats.rms > 0.0 && stats.rms <= stats.peak);
    }
}
