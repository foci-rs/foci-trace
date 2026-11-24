//! Commissioning engine runs, their phase spans and the samples that fall inside them.
//!
//! Runs are keyed by device, boot, source and engine kind. The device tick clock restarts on
//! every boot, so a run that a reboot cut short is closed as incomplete and its phases count only
//! the samples of its own boot.

mod caveats;
mod spans;

use std::collections::HashMap;

use foci_trace_proto::vocabulary_generated::{
    EVENT_COMMISSION_ENGINE_START, EVENT_COMMISSION_ENGINE_TERMINAL, EVENT_COMMISSION_PHASE_END,
    EVENT_COMMISSION_PHASE_START, commission_error_name, commissioning_event_name, level_name,
    phase_name,
};

use crate::ingest::Ingested;
use crate::ingest::traces::CommissioningEventObs;
use caveats::{add_caveat, finalize_run_caveats, missing_engine_start, missing_phase_start};
use spans::{boundary_tolerance_ticks, correlate};

pub use spans::CommissioningPhaseSpan;

/// Seconds of slack either side of a phase span when the device clock is unknown.
pub const DEFAULT_BOUNDARY_TOLERANCE_S: f64 = 0.002;
/// Critical frame rate of the firmware in Hz.
pub const CRITICAL_HZ: u64 = 1000;
/// Control-detail frame rate of the firmware in Hz.
pub const CONTROL_DETAIL_HZ: u64 = 500;

/// Engine kind code of the commissioning engine.
const ENGINE_COMMISSION: i32 = 1;
/// Engine kind code of the calibration engine.
const ENGINE_CALIBRATE: i32 = 2;
/// Engine kind code of the selftest engine.
const ENGINE_SELFTEST: i32 = 3;

/// Status code for a run or phase that finished cleanly.
const STATUS_ACCEPTED: i32 = 0;
/// Status code for a run or phase that finished with warnings.
const STATUS_ACCEPTED_WITH_WARNINGS: i32 = 1;
/// Status code for a run that completed only its inner loop.
const STATUS_INNER_ONLY: i32 = 2;

/// One decoded commissioning event frame.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct CommissioningEvent {
    /// Device index within the capture.
    pub device_index: u16,
    /// Boot id of the frame.
    pub boot_id: u32,
    /// Device tick of the frame.
    pub timestamp_ticks: u64,
    /// Source index, the first event argument.
    pub source_index: i32,
    /// Engine kind code, the second event argument.
    pub engine_kind: i32,
    /// Engine kind name, or `unknown_<code>`.
    pub engine_kind_name: String,
    /// Firmware event id.
    pub event_id: u16,
    /// Event name, or `commission_unknown_<id>`.
    pub event_name: String,
    /// Severity name, or `unknown_<code>`.
    pub level_name: String,
    /// Event arguments.
    pub args: Vec<i32>,
}

/// One commissioning, calibration or selftest engine run.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct CommissioningRun {
    /// Device index within the capture.
    pub device_index: u16,
    /// Boot id the run's events carry.
    pub boot_id: u32,
    /// Source index of the engine.
    pub source_index: i32,
    /// Engine kind code.
    pub engine_kind: i32,
    /// Engine kind name, or `unknown_<code>`.
    pub engine_kind_name: String,
    /// Engine sequence number from the start event.
    pub engine_seq: Option<i32>,
    /// Device tick of the engine start, when seen.
    pub start_ticks: Option<u64>,
    /// Device tick of the engine terminal event, when seen.
    pub terminal_ticks: Option<u64>,
    /// Result code of the terminal event.
    pub result_code: Option<i32>,
    /// Result name, or `status_<code>`.
    pub result: Option<String>,
    /// Events of the run in capture order.
    pub events: Vec<CommissioningEvent>,
    /// Phase spans in start order.
    pub phases: Vec<CommissioningPhaseSpan>,
    /// Caveats about the run.
    pub caveats: Vec<String>,
}

/// Commissioning analysis of a whole capture.
#[derive(Debug, Clone, PartialEq, Eq, Default, serde::Serialize)]
pub struct CommissioningReport {
    /// Runs in order of first appearance.
    pub runs: Vec<CommissioningRun>,
    /// Every run's caveats in run order.
    pub caveats: Vec<String>,
}

/// Run identity: device, boot, source index and engine kind.
type RunKey = (u16, u32, i32, i32);

fn engine_kind_name(kind: i32) -> String {
    match kind {
        ENGINE_COMMISSION => "commission".to_owned(),
        ENGINE_CALIBRATE => "calibrate".to_owned(),
        ENGINE_SELFTEST => "selftest".to_owned(),
        other => format!("unknown_{other}"),
    }
}

fn phase_display_name(phase_id: i32) -> String {
    u8::try_from(phase_id)
        .ok()
        .and_then(phase_name)
        .map_or_else(|| format!("Phase{phase_id}"), str::to_owned)
}

fn status_display_name(code: i32) -> String {
    match code {
        STATUS_ACCEPTED => Some("accepted"),
        STATUS_ACCEPTED_WITH_WARNINGS => Some("accepted_with_warnings"),
        STATUS_INNER_ONLY => Some("inner_only"),
        _ => u8::try_from(code).ok().and_then(commission_error_name),
    }
    .map_or_else(|| format!("status_{code}"), str::to_owned)
}

impl CommissioningEvent {
    /// The decoded event, or `None` when it lacks the source and engine kind arguments.
    fn from_obs(obs: &CommissioningEventObs) -> Option<Self> {
        let (&source_index, &engine_kind) = (obs.args.first()?, obs.args.get(1)?);
        Some(Self {
            device_index: obs.device,
            boot_id: obs.boot_id,
            timestamp_ticks: obs.timestamp_ticks,
            source_index,
            engine_kind,
            engine_kind_name: engine_kind_name(engine_kind),
            event_id: obs.event_id,
            event_name: commissioning_event_name(obs.event_id).map_or_else(
                || format!("commission_unknown_{}", obs.event_id),
                str::to_owned,
            ),
            level_name: level_name(obs.level)
                .map_or_else(|| format!("unknown_{}", obs.level), str::to_owned),
            args: obs.args.clone(),
        })
    }

    fn key(&self) -> RunKey {
        (
            self.device_index,
            self.boot_id,
            self.source_index,
            self.engine_kind,
        )
    }
}

/// Position of a phase: run index, then phase index within the run.
type PhasePosition = (usize, usize);

#[derive(Default)]
struct RunBuilder {
    runs: Vec<CommissioningRun>,
    active: HashMap<RunKey, usize>,
    by_seq: HashMap<(RunKey, i32), usize>,
    open_phases: HashMap<(RunKey, i32), PhasePosition>,
}

impl RunBuilder {
    fn observe(&mut self, event: CommissioningEvent) {
        match event.event_id {
            EVENT_COMMISSION_ENGINE_START => self.engine_start(event),
            EVENT_COMMISSION_PHASE_START if event.args.len() >= 4 => self.phase_start(event),
            EVENT_COMMISSION_PHASE_END if event.args.len() >= 4 => self.phase_end(event),
            EVENT_COMMISSION_ENGINE_TERMINAL if event.args.len() >= 4 => {
                self.engine_terminal(event);
            }
            _ => {}
        }
    }

    fn new_run(event: &CommissioningEvent, engine_seq: Option<i32>) -> CommissioningRun {
        CommissioningRun {
            device_index: event.device_index,
            boot_id: event.boot_id,
            source_index: event.source_index,
            engine_kind: event.engine_kind,
            engine_kind_name: event.engine_kind_name.clone(),
            engine_seq,
            start_ticks: None,
            terminal_ticks: None,
            result_code: None,
            result: None,
            events: Vec::new(),
            phases: Vec::new(),
            caveats: Vec::new(),
        }
    }

    fn engine_start(&mut self, event: CommissioningEvent) {
        let engine_seq = event.args.get(3).copied();
        let mut run = Self::new_run(&event, engine_seq);
        run.start_ticks = Some(event.timestamp_ticks);
        let key = event.key();
        run.events.push(event);
        self.runs.push(run);
        self.active.insert(key, self.runs.len() - 1);
        if let Some(seq) = engine_seq {
            self.by_seq.insert((key, seq), self.runs.len() - 1);
        }
    }

    /// Index of the active run for `event`, opening a run without a start event if none exists.
    fn current_run(&mut self, event: &CommissioningEvent) -> usize {
        let key = event.key();
        if let Some(&index) = self.active.get(&key) {
            return index;
        }
        let mut run = Self::new_run(event, None);
        add_caveat(&mut run.caveats, missing_engine_start());
        self.runs.push(run);
        self.active.insert(key, self.runs.len() - 1);
        self.runs.len() - 1
    }

    fn phase_start(&mut self, event: CommissioningEvent) {
        let run_index = self.current_run(&event);
        let phase_id = event.args[2];
        let span = CommissioningPhaseSpan {
            phase_id,
            phase_name: phase_display_name(phase_id),
            phase_seq: event.args[3],
            start_ticks: event.timestamp_ticks,
            end_ticks: None,
            status_code: None,
            status_name: None,
            critical_samples: 0,
            control_detail_samples: 0,
            caveats: Vec::new(),
        };
        let key = (event.key(), phase_id);
        let run = &mut self.runs[run_index];
        run.phases.push(span);
        self.open_phases
            .insert(key, (run_index, run.phases.len() - 1));
        run.events.push(event);
    }

    fn phase_end(&mut self, event: CommissioningEvent) {
        let run_index = self.current_run(&event);
        let (phase_id, status_code) = (event.args[2], event.args[3]);
        let position = match self.open_phases.remove(&(event.key(), phase_id)) {
            Some(position) => position,
            None => {
                let run = &mut self.runs[run_index];
                let name = phase_display_name(phase_id);
                add_caveat(&mut run.caveats, missing_phase_start(&name));
                run.phases.push(CommissioningPhaseSpan {
                    phase_id,
                    phase_name: name,
                    phase_seq: -1,
                    start_ticks: event.timestamp_ticks,
                    end_ticks: None,
                    status_code: None,
                    status_name: None,
                    critical_samples: 0,
                    control_detail_samples: 0,
                    caveats: Vec::new(),
                });
                (run_index, run.phases.len() - 1)
            }
        };
        let span = &mut self.runs[position.0].phases[position.1];
        span.end_ticks = Some(event.timestamp_ticks);
        span.status_code = Some(status_code);
        span.status_name = Some(status_display_name(status_code));
        self.runs[run_index].events.push(event);
    }

    fn engine_terminal(&mut self, event: CommissioningEvent) {
        let key = event.key();
        let engine_seq = event.args[3];
        let run_index = match self.by_seq.get(&(key, engine_seq)) {
            Some(&index) => index,
            None => self.current_run(&event),
        };
        let run = &mut self.runs[run_index];
        run.terminal_ticks = Some(event.timestamp_ticks);
        run.result_code = Some(event.args[2]);
        run.result = Some(status_display_name(event.args[2]));
        run.events.push(event);
        self.active.remove(&key);
    }
}

/// Build the commissioning report: runs and phase spans from the event frames, then per-span
/// sample counts from the traces of each run's own boot.
pub fn commissioning(ingested: &Ingested) -> CommissioningReport {
    let mut builder = RunBuilder::default();
    for obs in &ingested.commissioning_events {
        if let Some(event) = CommissioningEvent::from_obs(obs) {
            builder.observe(event);
        }
    }
    let mut report = CommissioningReport::default();
    for mut run in builder.runs {
        let device = ingested.devices.get(&run.device_index);
        let boots = device.map_or(&[][..], |device| device.boots.as_slice());
        let own_boot = boots.iter().position(|boot| boot.boot_id == run.boot_id);
        let interrupted = own_boot.is_some_and(|position| position + 1 < boots.len());
        finalize_run_caveats(&mut run, interrupted);
        let tolerance = device.map_or(0, |device| boundary_tolerance_ticks(device.clock_hz));
        for phase in &mut run.phases {
            let boot = own_boot.map(|position| &boots[position]);
            (phase.critical_samples, phase.control_detail_samples) =
                correlate(boot, run.source_index, phase, tolerance);
        }
        report.caveats.extend(run.caveats.iter().cloned());
        report.runs.push(run);
    }
    report
}
