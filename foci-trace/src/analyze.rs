//! The `analyze` subcommand: read a capture, analyze it and print the report.

use std::fs::File;
use std::io::Write;

use foci_trace_analysis::render::{json, text};
use foci_trace_analysis::{AnalysisError, Config, CorexySelectors, analyze};
use foci_trace_capture::{CaptureError, CaptureReader, open_capture};

use crate::args::AnalyzeArgs;
use crate::events::capture_events;

/// Exit status for an analysis failure.
pub const EXIT_ANALYSIS_FAILURE: i32 = 1;
/// Exit status for unreadable input.
pub const EXIT_UNREADABLE_INPUT: i32 = 2;

/// Why the `analyze` command failed.
#[derive(Debug, thiserror::Error)]
pub enum AnalyzeError {
    /// The capture could not be opened or read.
    #[error("cannot read capture: {0}")]
    Input(String),

    /// The capture is empty.
    #[error("empty capture")]
    Empty,

    /// The analysis refused the capture or a selector.
    #[error("analysis failed: {0}")]
    Analysis(#[from] AnalysisError),

    /// The report could not be written.
    #[error("cannot write report: {0}")]
    Output(#[from] std::io::Error),
}

impl AnalyzeError {
    /// Process exit status for this failure.
    pub fn exit_code(&self) -> i32 {
        match self {
            Self::Analysis(_) => EXIT_ANALYSIS_FAILURE,
            Self::Input(_) | Self::Empty | Self::Output(_) => EXIT_UNREADABLE_INPUT,
        }
    }
}

impl From<CaptureError> for AnalyzeError {
    fn from(error: CaptureError) -> Self {
        match error {
            CaptureError::Empty => Self::Empty,
            other => Self::Input(other.to_string()),
        }
    }
}

/// The analysis configuration the arguments describe; unset knobs keep the [`Config`] defaults.
fn config_from(args: &AnalyzeArgs) -> Config {
    let defaults = Config::default();
    let corexy = match (&args.corexy_plus, &args.corexy_minus) {
        (Some(plus), Some(minus)) => Some(CorexySelectors {
            plus: plus.clone(),
            minus: minus.clone(),
        }),
        _ => None,
    };
    Config {
        steady_after_s: args.steady_after_s.unwrap_or(defaults.steady_after_s),
        motion_gap_s: args.motion_gap_s.unwrap_or(defaults.motion_gap_s),
        motion_min_steps: args.motion_min_steps.unwrap_or(defaults.motion_min_steps),
        corexy,
        contour_pair_tolerance_ms: args
            .contour_pair_tolerance_ms
            .unwrap_or(defaults.contour_pair_tolerance_ms),
        mm_per_rev: args.mm_per_rev,
    }
}

/// Run the analyze command, writing the report to `output`.
///
/// # Errors
///
/// Returns [`AnalyzeError`] when the capture cannot be read, the analysis fails or the report
/// cannot be written.
pub fn run_analyze<W: Write>(args: &AnalyzeArgs, mut output: W) -> Result<(), AnalyzeError> {
    let file = File::open(&args.input)
        .map_err(|error| AnalyzeError::Input(format!("{}: {error}", args.input.display())))?;
    let reader = CaptureReader::new(open_capture(file)?)?;
    let events = capture_events(reader).collect::<Result<Vec<_>, _>>()?;
    let report = analyze(events, &config_from(args))?;
    if args.json {
        serde_json::to_writer(&mut output, &json::to_value(&report))
            .map_err(|error| AnalyzeError::Output(error.into()))?;
        writeln!(output)?;
    } else {
        let rendered = text::render(&report);
        if !rendered.is_empty() {
            writeln!(output, "{rendered}")?;
        }
    }
    Ok(())
}
