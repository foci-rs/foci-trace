//! Tracking-lag lines: cruise windows, skipped runs and sampler budgets.

use crate::TrackingLagReport;

/// Append the lines of the tracking-lag report.
pub fn render(report: &TrackingLagReport, lines: &mut Vec<String>) {
    if let Some(reason) = &report.refused {
        lines.push(format!("tracking refused: {reason}"));
        return;
    }
    for segment in &report.segments {
        let mut line = format!(
            "tracking dev{} ch{} boot={} {:.0}-{:.0}ms speed={:+.1}rpm ff={:.2}{} err={:+.0}u \
             iqr={:.0}u lag={:+.2}ms frames={}/{} interval={:.2}/{:.2}ms{}",
            segment.channel.device_index,
            segment.channel.source_index,
            segment.channel.boot_id,
            segment.start_ms,
            segment.end_ms,
            segment.speed_rpm,
            segment.offset_ratio.unwrap_or(0.0),
            if segment.clamped { " clamped" } else { "" },
            segment.error_median_units,
            segment.error_iqr_units,
            segment.lag_ms,
            segment.valid_frames,
            segment.excluded_frames,
            segment.interval_median_ms,
            segment.interval_max_ms,
            if segment.sparse { " sparse" } else { "" },
        );
        if let Some(mm) = segment.mm {
            line.push_str(&format!(" mm={mm:+.3}"));
        }
        lines.push(line);
    }
    for skipped in &report.skipped {
        lines.push(format!(
            "skipped dev{} ch{} boot={} {:.0}-{:.0}ms {}",
            skipped.channel.device_index,
            skipped.channel.source_index,
            skipped.channel.boot_id,
            skipped.start_ms,
            skipped.end_ms,
            skipped.reason.as_str(),
        ));
    }
    for budget in &report.budgets {
        let device = budget.device_index;
        if let Some(reason) = budget.reason {
            lines.push(format!(
                "budget dev{device} bracketed=False {}",
                reason.as_str()
            ));
            continue;
        }
        lines.push(format!(
            "budget dev{device} bracketed=True max_cycles={} max_at_start={} \
             threshold={} pressure_delta={} within_budget={}",
            OrNotAvailable(budget.max_spi_sample_cycles),
            OrNotAvailable(budget.max_before_motion),
            OrNotAvailable(budget.threshold_cycles),
            OrNotAvailable(budget.pressure_delta),
            OrNotAvailable(budget.within_budget().map(python_bool)),
        ));
    }
}

/// An optional value printed bare, or `n/a` when absent.
struct OrNotAvailable<T>(Option<T>);

impl<T: std::fmt::Display> std::fmt::Display for OrNotAvailable<T> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match &self.0 {
            Some(value) => value.fmt(f),
            None => f.write_str("n/a"),
        }
    }
}

/// A flag in the `True`/`False` form of the Python report.
fn python_bool(flag: bool) -> &'static str {
    if flag { "True" } else { "False" }
}
