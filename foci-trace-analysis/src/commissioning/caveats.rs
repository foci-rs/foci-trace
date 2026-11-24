//! Caveats attached to runs and phase spans of an incomplete capture.

use super::CommissioningRun;
use super::spans::CommissioningPhaseSpan;

/// Append `caveat` unless an identical one is already listed.
pub fn add_caveat(caveats: &mut Vec<String>, caveat: String) {
    if !caveats.contains(&caveat) {
        caveats.push(caveat);
    }
}

/// Caveat for a run that never reported its terminal event.
pub fn missing_terminal() -> String {
    "partial capture: missing engine_terminal".to_owned()
}

/// Caveat for a run that never reported its start event.
pub fn missing_engine_start() -> String {
    "partial capture: missing engine_start".to_owned()
}

/// Caveat for a phase end whose phase start was not captured.
pub fn missing_phase_start(phase_name: &str) -> String {
    format!("partial capture: missing phase_start for {phase_name}")
}

/// Caveat for a run cut short by a reboot of its device.
pub fn interrupted_by_reboot() -> String {
    "partial capture: run interrupted by reboot before engine_terminal".to_owned()
}

/// Add the end-of-capture caveats of `run`: a missing terminal, and per phase a missing end.
///
/// `interrupted` marks a run whose device booted again after the run's boot.
pub fn finalize_run_caveats(run: &mut CommissioningRun, interrupted: bool) {
    if run.terminal_ticks.is_none() {
        if interrupted {
            add_caveat(&mut run.caveats, interrupted_by_reboot());
        }
        add_caveat(&mut run.caveats, missing_terminal());
    }
    for phase in &mut run.phases {
        if phase.end_ticks.is_none() {
            add_phase_end_missing(&mut run.caveats, phase);
        }
    }
}

fn add_phase_end_missing(run_caveats: &mut Vec<String>, phase: &mut CommissioningPhaseSpan) {
    add_caveat(
        &mut phase.caveats,
        format!(
            "partial capture: missing phase_end for {}",
            phase.phase_name
        ),
    );
    add_caveat(
        run_caveats,
        format!("missing phase_end for {}", phase.phase_name),
    );
}
