//! Parity of the Rust analysis against the Python reference goldens.
//!
//! Every fixture in `tests/corpus/analysis/fixtures.toml` is loaded through
//! `events::capture_events`, analyzed with its configuration, and either compared with its golden
//! under `rules.toml` or checked for the expected `AnalysisError`. Every golden field is compared
//! under its rule, a golden field without a rule fails, and the fixtures' `covers` lists must
//! jointly show every required outcome.

#[path = "analysis_parity/compare.rs"]
mod compare;
#[path = "analysis_parity/golden.rs"]
mod golden;
#[path = "analysis_parity/manifest.rs"]
mod manifest;
#[path = "analysis_parity/mapping.rs"]
mod mapping;
#[path = "analysis_parity/outcomes.rs"]
mod outcomes;

use std::collections::BTreeSet;
use std::fs::File;
use std::io::BufReader;
use std::path::PathBuf;

use compare::{Mismatch, Rules, diff};
use foci_trace::events::capture_events;
use foci_trace_analysis::{AnalysisError, CaptureEvent, Config, analyze};
use foci_trace_capture::CaptureReader;
use manifest::{Allow, Expect, Fixture, Manifest};
use outcomes::{REQUIRED_OUTCOMES, RustFacts};
use serde_json::Value;

fn corpus_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../tests/corpus/analysis")
}

fn rules_path() -> PathBuf {
    corpus_dir().join("rules.toml")
}

fn load_events(fixture: &Fixture) -> Vec<CaptureEvent> {
    let path = corpus_dir().join(&fixture.capture);
    let file = File::open(&path).unwrap_or_else(|e| panic!("open {}: {e}", path.display()));
    let reader = CaptureReader::new(BufReader::new(file)).expect("capture header");
    capture_events(reader)
        .collect::<Result<_, _>>()
        .unwrap_or_else(|e| panic!("read {}: {e}", path.display()))
}

fn load_golden(fixture: &Fixture) -> Value {
    let path = corpus_dir().join(fixture.golden_path());
    let text = std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
    serde_json::from_str(&text).expect("golden parses")
}

/// The manifest name of an analysis error, as `expect = { error = .. }` spells it.
fn error_kind(error: &AnalysisError) -> &'static str {
    match error {
        AnalysisError::UnsupportedProtocol { .. } => "unsupported_protocol",
        AnalysisError::SelectorNoMatch(_) => "selector_no_match",
        AnalysisError::SelectorAmbiguous(_) => "selector_ambiguous",
    }
}

/// Reject a `covers` name that is not in [`REQUIRED_OUTCOMES`].
fn validate_outcome_names(covers: &[String]) -> Result<(), String> {
    match covers
        .iter()
        .find(|name| !REQUIRED_OUTCOMES.contains(*name))
    {
        Some(name) => Err(format!("unknown outcome name {name:?}")),
        None => Ok(()),
    }
}

/// Failures of the union of all `covers` lists against [`REQUIRED_OUTCOMES`].
fn union_failures(manifest: &Manifest) -> Vec<String> {
    let union: BTreeSet<String> = manifest
        .fixture
        .iter()
        .flat_map(|f| f.covers.clone())
        .collect();
    let missing = REQUIRED_OUTCOMES
        .difference(&union)
        .cloned()
        .collect::<Vec<_>>();
    let extra = union
        .difference(&REQUIRED_OUTCOMES)
        .cloned()
        .collect::<Vec<_>>();
    let mut failures = Vec::new();
    if !missing.is_empty() {
        failures.push(format!("required outcomes no fixture covers: {missing:?}"));
    }
    if !extra.is_empty() {
        failures.push(format!(
            "covered outcomes outside the required set: {extra:?}"
        ));
    }
    failures
}

/// Resolve parity mismatches against the allowances of one fixture.
///
/// An allowance removes the mismatches of its field only when the Rust value equals its
/// `rust_expected` exactly; an allowance that matches nothing is stale and fails.
fn apply_allows(fixture: &str, mismatches: Vec<Mismatch>, allows: &[Allow]) -> Vec<String> {
    let mine: Vec<&Allow> = allows
        .iter()
        .filter(|allow| allow.fixture == fixture)
        .collect();
    let mut used = vec![false; mine.len()];
    let mut failures = Vec::new();
    for mismatch in mismatches {
        match mine.iter().position(|allow| allow.field == mismatch.path) {
            Some(index) if mine[index].rust_expected == mismatch.rust => used[index] = true,
            Some(index) => {
                used[index] = true;
                failures.push(format!(
                    "{fixture}: {} allowed as {} ({}) but Rust has {}",
                    mismatch.path, mine[index].rust_expected, mine[index].reason, mismatch.rust
                ));
            }
            None => failures.push(format!("{fixture}: {}: {}", mismatch.path, mismatch.detail)),
        }
    }
    for (allow, used) in mine.iter().zip(used) {
        if !used {
            failures.push(format!("{fixture}: stale allowance for {}", allow.field));
        }
    }
    failures
}

fn coverage_failures(fixture: &Fixture, golden: &Value, facts: Option<&RustFacts>) -> Vec<String> {
    let mut failures = Vec::new();
    if let Err(message) = validate_outcome_names(&fixture.covers) {
        return vec![format!("{}: {message}", fixture.name)];
    }
    for name in &fixture.covers {
        if golden["outcomes"].is_object() && golden["outcomes"][name].as_u64().unwrap_or(0) == 0 {
            failures.push(format!("{}: golden shows no {name}", fixture.name));
        }
        let shown = facts.and_then(|facts| outcomes::rust_shows(name, facts));
        match shown {
            Some(true) => {}
            Some(false) => failures.push(format!("{}: Rust report shows no {name}", fixture.name)),
            None => failures.push(format!("{}: no Rust predicate for {name}", fixture.name)),
        }
    }
    failures
}

fn fixture_failures(fixture: &Fixture, rules: &Rules, manifest: &Manifest) -> Vec<String> {
    let golden = load_golden(fixture);
    let events = load_events(fixture);
    let result = analyze(events.clone(), &fixture.config());
    let mut failures = Vec::new();
    match (&fixture.expect, &result) {
        (Expect::Error { error }, Err(actual)) => {
            if error_kind(actual) != error {
                failures.push(format!("{}: expected {error}, got {actual}", fixture.name));
            }
        }
        (Expect::Error { error }, Ok(_)) => {
            failures.push(format!(
                "{}: expected error {error}, analysis succeeded",
                fixture.name
            ));
        }
        (Expect::Report(_), Err(actual)) => {
            failures.push(format!("{}: analysis failed: {actual}", fixture.name));
        }
        (Expect::Report(_), Ok(report)) => {
            failures.extend(report_failures(fixture, &golden, report, rules, manifest));
        }
    }
    if let Expect::Error { error } = &fixture.expect
        && golden["expected_error"] != error.as_str()
    {
        failures.push(format!(
            "{}: golden expected_error disagrees with manifest",
            fixture.name
        ));
    }
    if !fixture.hand_written {
        failures.extend(
            golden::unruled_paths(&golden, rules)
                .into_iter()
                .map(|path| format!("{}: golden field {path} has no rule", fixture.name)),
        );
    }
    let facts = result
        .as_ref()
        .ok()
        .map(|report| RustFacts::new(report, &events));
    failures.extend(coverage_failures(fixture, &golden, facts.as_ref()));
    failures
}

fn report_failures(
    fixture: &Fixture,
    golden: &Value,
    report: &foci_trace_analysis::Report,
    rules: &Rules,
    manifest: &Manifest,
) -> Vec<String> {
    if fixture.hand_written {
        let rust = mapping::to_expectation_shape(report);
        return golden::check_expectations(golden, &rust)
            .into_iter()
            .map(|failure| format!("{}: {failure}", fixture.name))
            .collect();
    }
    // `outcomes`, `provenance` and `expected_error` are checked on their own; `unruled_paths`
    // still demands a rule for every top-level key.
    let compared = serde_json::json!({ "report": golden["report"] });
    let mismatches = diff(&compared, &mapping::to_python_shape(report), rules);
    apply_allows(&fixture.name, mismatches, &manifest.allow)
}

#[test]
fn every_fixture_matches_its_golden() {
    let manifest = Manifest::load(&corpus_dir());
    let rules = Rules::load(&std::fs::read_to_string(rules_path()).expect("rules.toml"));
    let failures: Vec<String> = manifest
        .fixture
        .iter()
        .flat_map(|fixture| fixture_failures(fixture, &rules, &manifest))
        .collect();
    assert!(
        failures.is_empty(),
        "{} failures:\n{}",
        failures.len(),
        failures.join("\n")
    );
}

#[test]
fn covers_union_equals_required_outcomes() {
    let manifest = Manifest::load(&corpus_dir());
    assert_eq!(union_failures(&manifest), Vec::<String>::new());
}

#[test]
fn unknown_outcome_name_is_rejected() {
    let covers = vec![
        "frame_v20_critical".to_string(),
        "frame_v26_critical".to_string(),
    ];
    assert!(validate_outcome_names(&covers).is_err());
    assert!(validate_outcome_names(&covers[..1]).is_ok());
}

#[test]
fn golden_field_without_a_rule_fails() {
    let rules = Rules::load(&std::fs::read_to_string(rules_path()).expect("rules.toml"));
    let golden = serde_json::json!({
        "report": {"truncated_tail_bytes": 0, "invented_field": 1, "devices": []},
    });
    assert_eq!(
        golden::unruled_paths(&golden, &rules),
        vec!["report.invented_field".to_string()]
    );
}

#[test]
fn allowance_requires_the_exact_rust_value() {
    let allows = vec![Allow {
        fixture: "f".into(),
        field: "report.steady_samples".into(),
        reason: "test".into(),
        rust_expected: serde_json::json!(7),
    }];
    let mismatch = |rust: Value| Mismatch {
        path: "report.steady_samples".into(),
        detail: String::new(),
        rust,
    };
    assert!(apply_allows("f", vec![mismatch(serde_json::json!(7))], &allows).is_empty());
    assert_eq!(
        apply_allows("f", vec![mismatch(serde_json::json!(8))], &allows).len(),
        1
    );
    assert_eq!(apply_allows("f", vec![], &allows).len(), 1);
    assert_eq!(
        apply_allows("g", vec![mismatch(serde_json::json!(7))], &allows).len(),
        1
    );
}

/// Allowances for the full-corpus run, read from `FULL_CORPUS_DIR/allow.toml`.
#[derive(serde::Deserialize, Default)]
struct FullCorpusAllow {
    #[serde(default)]
    allow: Vec<Allow>,
}

/// Compare one full-corpus capture with its dump.
///
/// `Ok(None)` only when the capture is listed in `skips`; a missing or unreadable dump is an
/// error otherwise.
fn full_corpus_failures(
    capture: &std::path::Path,
    rules: &Rules,
    allows: &[Allow],
    skips: &[String],
) -> Result<Option<Vec<String>>, String> {
    let name = capture
        .file_stem()
        .and_then(|stem| stem.to_str())
        .ok_or("capture name is not UTF-8")?
        .to_string();
    let golden_path = capture.with_extension("json");
    if skips.contains(&name) {
        return Ok(None);
    }
    let text = std::fs::read_to_string(&golden_path)
        .map_err(|e| format!("{name}: reference dump {}: {e}", golden_path.display()))?;
    let golden: Value = serde_json::from_str(&text).map_err(|e| format!("{name}: golden: {e}"))?;
    let file = File::open(capture).map_err(|e| format!("{name}: open: {e}"))?;
    let reader = CaptureReader::new(BufReader::new(file)).map_err(|e| format!("{name}: {e}"))?;
    let mut read_error = None;
    let events = capture_events(reader).map_while(|event| match event {
        Ok(event) => Some(event),
        Err(error) => {
            read_error = Some(error);
            None
        }
    });
    let result = analyze(events, &Config::default());
    if let Some(error) = read_error {
        return Err(format!("{name}: read: {error}"));
    }
    let report = result.map_err(|e| format!("{name}: analysis failed: {e}"))?;
    let compared = serde_json::json!({ "report": golden["report"] });
    let mismatches = diff(&compared, &mapping::to_python_shape(&report), rules);
    let mut failures = apply_allows(&name, mismatches, allows);
    failures.extend(
        golden::unruled_paths(&golden, rules)
            .into_iter()
            .map(|path| format!("{name}: golden field {path} has no rule")),
    );
    Ok(Some(failures))
}

#[test]
fn full_corpus_missing_dump_fails_unless_skip_listed() {
    let dir = std::env::temp_dir().join(format!("foci-trace-corpus-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let capture = dir.join("lonely.cap");
    let rules = Rules::load(&std::fs::read_to_string(rules_path()).expect("rules.toml"));
    let missing = full_corpus_failures(&capture, &rules, &[], &[]);
    assert!(missing.unwrap_err().contains("reference dump"));
    let skipped = full_corpus_failures(&capture, &rules, &[], &["lonely".to_string()]);
    assert_eq!(skipped, Ok(None));
    std::fs::remove_dir_all(&dir).unwrap();
}

/// Smoke run over every archived capture in `FULL_CORPUS_DIR`.
///
/// The directory holds `NAME.cap` files with a `NAME.json` produced by `dump_reference.py` (no
/// fixture, default thresholds) and an optional `allow.toml` of `[[allow]]` entries whose
/// `fixture` is the capture's `NAME`. A capture without a dump fails the run unless `skip.txt`
/// lists its `NAME` (one per line); at least one capture must be compared.
#[test]
#[ignore = "needs FULL_CORPUS_DIR with captures and Python dumps"]
fn full_corpus() {
    let dir = PathBuf::from(
        std::env::var("FULL_CORPUS_DIR").expect("FULL_CORPUS_DIR names the full-corpus directory"),
    );
    let rules = Rules::load(&std::fs::read_to_string(rules_path()).expect("rules.toml"));
    let allows = std::fs::read_to_string(dir.join("allow.toml")).map_or_else(
        |_| FullCorpusAllow::default(),
        |text| toml::from_str(&text).expect("allow.toml parses"),
    );
    let skips: Vec<String> = std::fs::read_to_string(dir.join("skip.txt")).map_or_else(
        |_| Vec::new(),
        |text| {
            text.lines()
                .map(str::trim)
                .filter(|line| !line.is_empty())
                .map(str::to_owned)
                .collect()
        },
    );
    let mut captures: Vec<PathBuf> = std::fs::read_dir(&dir)
        .expect("FULL_CORPUS_DIR is readable")
        .map(|entry| entry.expect("directory entry").path())
        .filter(|path| path.extension().is_some_and(|ext| ext == "cap"))
        .collect();
    captures.sort();
    let (mut matched, mut skipped) = (0, Vec::new());
    let mut failures = Vec::new();
    let mut failing_captures = 0;
    for capture in &captures {
        let started = std::time::Instant::now();
        match full_corpus_failures(capture, &rules, &allows.allow, &skips) {
            Ok(None) => skipped.push(capture.display().to_string()),
            Ok(Some(found)) if found.is_empty() => matched += 1,
            Ok(Some(found)) => {
                failing_captures += 1;
                failures.extend(found);
            }
            Err(message) => {
                failing_captures += 1;
                failures.push(message);
            }
        }
        eprintln!("{} done in {:.1?}", capture.display(), started.elapsed());
    }
    eprintln!(
        "{} captures: {matched} matched, {failing_captures} with mismatches, {} skipped by skip.txt",
        captures.len(),
        skipped.len()
    );
    for path in &skipped {
        eprintln!("skipped (skip.txt): {path}");
    }
    assert!(
        matched + failing_captures > 0,
        "no capture was compared in {}",
        dir.display()
    );
    assert!(
        failures.is_empty(),
        "{failing_captures} captures failed, {} mismatches:\n{}",
        failures.len(),
        failures.join("\n")
    );
}
