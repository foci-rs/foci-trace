//! Numeric helpers shared by the analysis stages.

/// Slope magnitude below which a fit is treated as degenerate (matches the Python reference).
const MIN_FIT_SLOPE: f64 = 1e-9;

/// Least-squares line `y = slope * x + intercept`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct FittedTransform {
    /// Change in `y` per unit `x`.
    pub slope: f64,
    /// Value of `y` at `x == 0`.
    pub intercept: f64,
}

/// Median of `values`, averaging the two middle values for even counts; `None` when empty.
pub fn median(values: &[f64]) -> Option<f64> {
    if values.is_empty() {
        return None;
    }
    let mut sorted = values.to_vec();
    sorted.sort_by(f64::total_cmp);
    let mid = sorted.len() / 2;
    if sorted.len() % 2 == 1 {
        Some(sorted[mid])
    } else {
        Some((sorted[mid - 1] + sorted[mid]) / 2.0)
    }
}

/// Median rounded to three decimals the way Python's `round(median, 3)` does.
///
/// Python rounds the exact binary value half-to-even; formatting with `{:.3}` does the same.
pub fn rounded_median(values: &[f64]) -> Option<f64> {
    let value = median(values)?;
    format!("{value:.3}").parse().ok()
}

/// Root-mean-square and peak absolute value of `residuals`; `(0.0, 0.0)` when empty.
pub fn rms_peak(residuals: &[f64]) -> (f64, f64) {
    if residuals.is_empty() {
        return (0.0, 0.0);
    }
    let mean_square = residuals.iter().map(|r| r * r).sum::<f64>() / residuals.len() as f64;
    let peak = residuals.iter().fold(0.0_f64, |acc, r| acc.max(r.abs()));
    (mean_square.sqrt(), peak)
}

/// Smallest and largest value of `values`; `None` when empty.
pub fn min_max<T: Copy + PartialOrd>(values: &[T]) -> Option<(T, T)> {
    let (&first, rest) = values.split_first()?;
    Some(rest.iter().fold((first, first), |(lo, hi), &v| {
        (if v < lo { v } else { lo }, if v > hi { v } else { hi })
    }))
}

/// Ordinary least-squares fit of `ys` against `xs`.
///
/// `xs` and `ys` must have equal length.
///
/// Returns `None` for fewer than two points, zero variance in `xs`, or a slope whose magnitude
/// is below `1e-9`.
pub fn linear_fit(xs: &[f64], ys: &[f64]) -> Option<FittedTransform> {
    if xs.len() < 2 {
        return None;
    }
    let n = xs.len() as f64;
    let mean_x = xs.iter().sum::<f64>() / n;
    let mean_y = ys.iter().sum::<f64>() / n;
    let variance: f64 = xs.iter().map(|x| (x - mean_x).powi(2)).sum();
    if variance == 0.0 {
        return None;
    }
    let covariance: f64 = xs
        .iter()
        .zip(ys)
        .map(|(x, y)| (x - mean_x) * (y - mean_y))
        .sum();
    let slope = covariance / variance;
    if slope.abs() < MIN_FIT_SLOPE {
        return None;
    }
    Some(FittedTransform {
        slope,
        intercept: mean_y - slope * mean_x,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn median_even_count_matches_python_statistics() {
        assert_eq!(median(&[4.0, 1.0, 3.0, 2.0]), Some(2.5));
        assert_eq!(median(&[5.0, 1.0, 3.0]), Some(3.0));
        assert_eq!(median(&[]), None);
    }

    #[test]
    fn rounded_median_rounds_to_three_places() {
        assert_eq!(rounded_median(&[1.23449, 1.23451]), Some(1.235));
        assert_eq!(rounded_median(&[0.0004]), Some(0.0));
        assert_eq!(rounded_median(&[2.0005]), Some(2.001));
        assert_eq!(rounded_median(&[1.0005]), Some(1.0));
        assert_eq!(rounded_median(&[1.2345]), Some(1.234));
        assert_eq!(rounded_median(&[0.0625]), Some(0.062));
        assert_eq!(rounded_median(&[]), None);
    }

    #[test]
    fn linear_fit_zero_variance_is_none() {
        assert_eq!(linear_fit(&[5.0, 5.0, 5.0], &[1.0, 2.0, 3.0]), None);
        assert_eq!(linear_fit(&[5.0], &[1.0]), None);
    }

    #[test]
    fn linear_fit_zero_slope_is_none() {
        assert_eq!(linear_fit(&[1.0, 2.0, 3.0], &[7.0, 7.0, 7.0]), None);
        assert_eq!(linear_fit(&[0.0, 1e9], &[0.0, 0.5]), None);
    }

    #[test]
    fn linear_fit_recovers_slope_and_intercept() {
        let fit = linear_fit(&[0.0, 1.0, 2.0], &[1.0, 3.0, 5.0]).expect("fit");
        assert!((fit.slope - 2.0).abs() < 1e-12);
        assert!((fit.intercept - 1.0).abs() < 1e-12);
    }

    #[test]
    fn rms_peak_empty_is_zero_zero() {
        assert_eq!(rms_peak(&[]), (0.0, 0.0));
        let (rms, peak) = rms_peak(&[3.0, -4.0]);
        assert!((rms - (12.5f64).sqrt()).abs() < 1e-12);
        assert_eq!(peak, 4.0);
    }

    #[test]
    fn min_max_of_empty_is_none() {
        assert_eq!(min_max::<i64>(&[]), None);
        assert_eq!(min_max(&[3, -1, 2]), Some((-1, 3)));
    }
}
