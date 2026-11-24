//! The `fixtures.toml` manifest: fixtures, expectations and parity allowances.

use std::path::Path;

use foci_trace_analysis::{Config, CorexySelectors};
use serde::Deserialize;
use serde_json::Value;

/// The only string `expect` accepts.
#[derive(Debug, Clone, Copy, Deserialize)]
pub enum ReportTag {
    /// `expect = "report"`.
    #[serde(rename = "report")]
    Report,
}

/// What a fixture expects from `analyze`.
#[derive(Debug, Clone, Deserialize)]
#[serde(untagged)]
pub enum Expect {
    /// `"report"`: a report to compare against the golden.
    Report(ReportTag),
    /// `{ error = "..." }`: the named `AnalysisError` variant.
    Error {
        /// Error kind as spelled in the manifest.
        error: String,
    },
}

/// One fixture entry.
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Fixture {
    /// Fixture name.
    pub name: String,
    /// Capture path relative to the corpus directory.
    pub capture: String,
    /// Golden path relative to the corpus directory; defaults to `<capture dir>/<name>.json`.
    pub golden: Option<String>,
    /// True when the golden holds hand-written expectations instead of a Python dump.
    #[serde(default)]
    pub hand_written: bool,
    steady_after_s: Option<f64>,
    motion_gap_s: Option<f64>,
    motion_min_steps: Option<i64>,
    corexy_plus: Option<String>,
    corexy_minus: Option<String>,
    mm_per_rev: Option<f64>,
    /// Expected outcome of the analysis.
    pub expect: Expect,
    /// Required outcomes this fixture shows non-empty.
    pub covers: Vec<String>,
}

/// One parity allowance: a field of one fixture whose Rust value is accepted as `rust_expected`.
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Allow {
    /// Fixture the allowance applies to.
    pub fixture: String,
    /// Normalized golden path of the field.
    pub field: String,
    /// Why the difference is accepted.
    pub reason: String,
    /// The exact Rust value the allowance accepts.
    pub rust_expected: Value,
}

/// The parsed manifest.
#[derive(Debug, Clone, Deserialize)]
pub struct Manifest {
    /// Fixture entries in file order.
    pub fixture: Vec<Fixture>,
    /// Parity allowances.
    #[serde(default)]
    pub allow: Vec<Allow>,
}

impl Manifest {
    /// Read `fixtures.toml` from the corpus directory.
    pub fn load(corpus: &Path) -> Self {
        let text = std::fs::read_to_string(corpus.join("fixtures.toml")).expect("fixtures.toml");
        toml::from_str(&text).expect("fixtures.toml parses")
    }
}

impl Fixture {
    /// The analysis configuration this fixture runs with.
    pub fn config(&self) -> Config {
        let defaults = Config::default();
        let corexy = match (&self.corexy_plus, &self.corexy_minus) {
            (Some(plus), Some(minus)) => Some(CorexySelectors {
                plus: plus.clone(),
                minus: minus.clone(),
            }),
            _ => None,
        };
        Config {
            steady_after_s: self.steady_after_s.unwrap_or(defaults.steady_after_s),
            motion_gap_s: self.motion_gap_s.unwrap_or(defaults.motion_gap_s),
            motion_min_steps: self.motion_min_steps.unwrap_or(defaults.motion_min_steps),
            corexy,
            mm_per_rev: self.mm_per_rev,
            ..defaults
        }
    }

    /// Golden path relative to the corpus directory.
    pub fn golden_path(&self) -> String {
        self.golden.clone().unwrap_or_else(|| {
            let dir = self.capture.rsplit_once('/').map_or("", |(dir, _)| dir);
            format!("{dir}/{}.json", self.name)
        })
    }
}
