use std::path::PathBuf;

use clap::{Args, Parser, Subcommand};

#[derive(Debug, Parser)]
#[command(name = "foci-trace")]
#[command(about = "Capture FOCI USB trace streams")]
pub struct Cli {
    #[command(subcommand)]
    pub command: Command,
}

#[derive(Debug, Subcommand)]
pub enum Command {
    List(ListArgs),
    Record(RecordArgs),
    Decode(DecodeArgs),
    Analyze(AnalyzeArgs),
}

#[derive(Debug, Args)]
pub struct ListArgs {
    #[arg(long)]
    pub serial: Vec<String>,
}

#[derive(Debug, Args)]
pub struct RecordArgs {
    #[arg(long)]
    pub output: PathBuf,

    /// Recording duration in seconds. 0 means run until stopped with
    /// SIGINT/SIGTERM (Ctrl-C or `kill`), which stops the capture cleanly
    /// at the next frame boundary and flushes it.
    #[arg(long, default_value_t = 0.0, value_parser = parse_finite_nonnegative_f64)]
    pub duration_s: f64,

    #[arg(long, default_value_t = 2.0, value_parser = parse_finite_nonnegative_f64)]
    pub warmup_s: f64,

    /// Seconds to keep reading past a stop signal (SIGINT/SIGTERM) before
    /// actually stopping. The firmware's trace queue can still have frames
    /// in flight over USB at the instant a caller signals this process
    /// (e.g. right when a wrapped command's response returns); draining a
    /// short grace period catches them instead of truncating the capture.
    #[arg(long, default_value_t = 0.5, value_parser = parse_finite_nonnegative_f64)]
    pub drain_s: f64,

    #[arg(long, default_value_t = 4096, value_parser = parse_nonzero_usize)]
    pub packet_size: usize,

    #[arg(long)]
    pub ready_file: Option<PathBuf>,

    #[arg(long)]
    pub serial: Vec<String>,
}

fn parse_nonzero_usize(value: &str) -> Result<usize, String> {
    let parsed = value
        .parse::<usize>()
        .map_err(|err| format!("invalid positive integer: {err}"))?;
    if parsed == 0 {
        return Err("value must be greater than zero".to_string());
    }
    Ok(parsed)
}

fn parse_nonnegative_i64(value: &str) -> Result<i64, String> {
    let parsed = value
        .parse::<i64>()
        .map_err(|err| format!("invalid integer: {err}"))?;
    if parsed < 0 {
        return Err("value must be non-negative".to_string());
    }
    Ok(parsed)
}

fn parse_finite_nonnegative_f64(value: &str) -> Result<f64, String> {
    let parsed = value
        .parse::<f64>()
        .map_err(|err| format!("invalid number: {err}"))?;
    if !parsed.is_finite() {
        return Err("value must be finite (not NaN or infinity)".to_string());
    }
    if parsed < 0.0 {
        return Err("value must be non-negative".to_string());
    }
    Ok(parsed)
}

#[derive(Debug, Args)]
pub struct DecodeArgs {
    /// Input capture file. Use '-' or omit for stdin.
    pub input: Option<PathBuf>,

    /// Output JSONL format (required).
    #[arg(long, required = true)]
    pub jsonl: bool,
}

#[derive(Debug, Args)]
pub struct AnalyzeArgs {
    /// Capture file to analyze, plain or zstd-compressed.
    pub input: PathBuf,

    /// Print the report as schema-versioned JSON instead of text.
    #[arg(long)]
    pub json: bool,

    /// Seconds after motion start before steady-state statistics begin (default 10.0).
    #[arg(long, value_parser = parse_finite_nonnegative_f64)]
    pub steady_after_s: Option<f64>,

    /// Idle gap in seconds that splits two motion segments (default 0.08).
    #[arg(long, value_parser = parse_finite_nonnegative_f64)]
    pub motion_gap_s: Option<f64>,

    /// Minimum step travel for a segment to count as motion (default 1000).
    #[arg(long, value_parser = parse_nonnegative_i64)]
    pub motion_min_steps: Option<i64>,

    /// Selector (`dev<N>`, USB serial or metadata serial) of the CoreXY A motor.
    #[arg(long, requires = "corexy_minus")]
    pub corexy_plus: Option<String>,

    /// Selector (`dev<N>`, USB serial or metadata serial) of the CoreXY B motor.
    #[arg(long, requires = "corexy_plus")]
    pub corexy_minus: Option<String>,

    /// Maximum start-time difference in milliseconds for pairing contour segments (default 5.0).
    #[arg(long, value_parser = parse_finite_nonnegative_f64)]
    pub contour_pair_tolerance_ms: Option<f64>,

    /// Millimetres of travel per motor revolution; adds a millimetre error to tracking lag.
    #[arg(long, value_parser = parse_finite_nonnegative_f64)]
    pub mm_per_rev: Option<f64>,
}
