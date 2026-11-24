//! Generates and verifies the synthetic analysis corpus under `tests/corpus/analysis/synthetic`.
//!
//! The test rebuilds every capture from the scenarios in `synthetic_corpus/` and compares it with
//! the committed `.cap` file, so the corpus cannot drift from its generator. Set
//! `FOCI_REGENERATE_SYNTHETIC=1` to rewrite the files.

#[path = "synthetic_corpus/scenario.rs"]
mod scenario;
#[path = "synthetic_corpus/scenarios_motion.rs"]
mod scenarios_motion;
#[path = "synthetic_corpus/scenarios_stream.rs"]
mod scenarios_stream;
#[path = "synthetic_corpus/stream.rs"]
mod stream;
#[path = "synthetic_corpus/stroke.rs"]
mod stroke;
mod support;

use std::collections::BTreeSet;
use std::fs;
use std::path::PathBuf;

use scenario::Scenario;

fn corpus_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../tests/corpus/analysis/synthetic")
}

fn scenarios() -> Vec<Scenario> {
    let mut all = Vec::new();
    all.extend(scenarios_motion::marker_scenarios());
    all.extend(scenarios_motion::all_types_scenarios());
    all.push(scenarios_motion::no_velocity());
    all.push(scenarios_motion::two_source());
    all.push(scenarios_motion::corexy_pair(
        "synth-corexy-pair",
        "SN-PLUS",
        "SN-MINUS",
    ));
    all.push(scenarios_motion::corexy_pair(
        "synth-selector-ambiguous",
        "SN-DUP",
        "SN-DUP",
    ));
    all.push(scenarios_motion::tracking_skips());
    all.extend(scenarios_motion::budget_scenarios());
    all.extend(scenarios_stream::continuity_scenarios());
    all.push(scenarios_stream::decode_errors());
    all.push(scenarios_stream::mixed_v19_v20());
    all.push(scenarios_stream::commissioning_partial_loss());
    all.push(scenarios_stream::multi_boot_commissioning());
    all
}

#[test]
fn committed_captures_match_their_scenarios() {
    let dir = corpus_dir();
    let regenerate = std::env::var_os("FOCI_REGENERATE_SYNTHETIC").is_some();
    let all = scenarios();
    let names: BTreeSet<_> = all.iter().map(|scenario| scenario.name).collect();
    assert_eq!(names.len(), all.len(), "scenario names are unique");

    for scenario in &all {
        let path = dir.join(format!("{}.cap", scenario.name));
        if regenerate {
            fs::create_dir_all(&dir).expect("create corpus dir");
            fs::write(&path, &scenario.bytes).expect("write capture");
        }
        let committed = fs::read(&path).unwrap_or_else(|_| panic!("missing {}", path.display()));
        assert!(
            committed == scenario.bytes,
            "{} differs from its scenario",
            scenario.name
        );
    }

    let on_disk: BTreeSet<String> = fs::read_dir(&dir)
        .expect("read corpus dir")
        .filter_map(|entry| entry.ok()?.file_name().into_string().ok())
        .filter_map(|file| file.strip_suffix(".cap").map(str::to_string))
        .collect();
    let expected: BTreeSet<String> = names.iter().map(|name| name.to_string()).collect();
    assert_eq!(on_disk, expected, "every committed capture has a scenario");
}
