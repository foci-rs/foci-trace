//! Commissioning run lines.

use crate::CommissioningReport;

/// Append the lines of every commissioning run.
pub fn render(report: &CommissioningReport, lines: &mut Vec<String>) {
    for run in &report.runs {
        let seq = run
            .engine_seq
            .map_or_else(|| "n/a".to_owned(), |seq| seq.to_string());
        let result = run.result.as_deref().unwrap_or("unknown");
        lines.push(format!(
            "commissioning dev{} boot={} source={} engine={} seq={seq} result={result}",
            run.device_index, run.boot_id, run.source_index, run.engine_kind_name
        ));
        if let Some(ticks) = run.start_ticks {
            lines.push(format!("  engine_start t={ticks}"));
        }
        for phase in &run.phases {
            let end = phase
                .end_ticks
                .map_or_else(|| "open".to_owned(), |ticks| ticks.to_string());
            lines.push(format!(
                "  phase {} phase_start={} phase_end={end} status={} samples={} control_detail={}",
                phase.phase_name,
                phase.start_ticks,
                phase.status_name.as_deref().unwrap_or("unknown"),
                phase.critical_samples,
                phase.control_detail_samples,
            ));
            if let Some(ticks) = phase.end_ticks {
                lines.push(format!("    phase_end t={ticks}"));
            }
            for caveat in &phase.caveats {
                lines.push(format!("    caveat {caveat}"));
            }
        }
        if let Some(ticks) = run.terminal_ticks {
            lines.push(format!("  engine_terminal t={ticks} result={result}"));
        }
        for caveat in &run.caveats {
            lines.push(format!("  caveat {caveat}"));
        }
    }
}
