//! CoreXY coordinate conversion and path-error projection.

/// Convert CoreXY plus/minus motor coordinates to toolhead `(x, y)`.
pub fn corexy_to_xy(motor_plus: f64, motor_minus: f64) -> (f64, f64) {
    (
        (motor_plus + motor_minus) / 2.0,
        (motor_plus - motor_minus) / 2.0,
    )
}

/// Project commanded-minus-actual error onto the `start`-to-`end` path.
///
/// Returns `(along, cross)`; a zero-length path projects to `(0.0, 0.0)`.
pub fn project_path_error(
    start: (f64, f64),
    end: (f64, f64),
    commanded: (f64, f64),
    actual: (f64, f64),
) -> (f64, f64) {
    let path_x = end.0 - start.0;
    let path_y = end.1 - start.1;
    let path_len = path_x.hypot(path_y);
    if path_len == 0.0 {
        return (0.0, 0.0);
    }
    let unit_x = path_x / path_len;
    let unit_y = path_y / path_len;
    let error_x = commanded.0 - actual.0;
    let error_y = commanded.1 - actual.1;
    (
        error_x * unit_x + error_y * unit_y,
        error_x * -unit_y + error_y * unit_x,
    )
}

/// Root-mean-square magnitude; zero for no values.
pub fn rms(values: &[f64]) -> f64 {
    if values.is_empty() {
        return 0.0;
    }
    (values.iter().map(|value| value * value).sum::<f64>() / values.len() as f64).sqrt()
}
