//! Parity of the Rust analysis against the Python reference goldens.

#[path = "analysis_parity/compare.rs"]
mod compare;

use std::path::PathBuf;

fn rules_path() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../tests/corpus/analysis/rules.toml")
}
