//! Parity of the Rust analysis against the Python reference goldens.
//!
//! Every fixture in `tests/corpus/analysis/fixtures.toml` is loaded through
//! `events::capture_events`, analyzed with its configuration, and either compared with its golden
//! under `rules.toml` or checked for the expected `AnalysisError`. Sections and outcomes that a
//! later stage has not ported yet are skipped through [`PORTED_SECTIONS`] and
//! [`PORTED_OUTCOME_STAGES`]; each stage task extends them, and the final task deletes both.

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
use foci_trace_analysis::{AnalysisError, CaptureEvent, analyze};
use foci_trace_capture::CaptureReader;
use manifest::{Allow, Expect, Fixture, Manifest};
use outcomes::{REQUIRED_OUTCOMES, RustFacts, Stage};
use serde_json::Value;

/// Golden path patterns (from `rules.toml`) that the Rust report already produces. A golden
/// field outside these is checked for a rule but not compared.
const PORTED_SECTIONS: &[&str] = &[
    "report.truncated_tail_bytes",
    "report.devices[].device_index",
    "report.devices[].usb_path",
    "report.devices[].product",
    "report.devices[].serial",
    "report.devices[].metadata_serial",
    "report.devices[].source_labels",
    "report.devices[].critical_source_keys",
    "report.devices[].multiple_motion_sources",
    "report.devices[].frame_counts.*",
    "report.devices[].missing_frames",
    "report.devices[].sequence_gaps.*",
    "report.devices[].status_deltas.*",
    "report.devices[].steady_after_s",
    "report.devices[].steady_samples",
    "report.devices[].voltage_limited_samples",
    "report.devices[].ranges.*",
    "report.devices[].decode_errors",
    "report.devices[].motion_segments[].segment_index",
    "report.devices[].motion_segments[].source_key",
    "report.devices[].motion_segments[].start_s",
    "report.devices[].motion_segments[].duration_s",
    "report.devices[].motion_segments[].step_delta",
    "report.devices[].motion_segments[].critical_samples",
    "report.devices[].motion_segments[].control_detail_samples",
    "report.devices[].motion_segments[].critical_max_gap_s",
    "report.devices[].motion_segments[].control_detail_max_gap_s",
    "report.devices[].motion_segments[].current_path_max_gap_s",
    "report.devices[].motion_segments[].trace_gap_suspect",
    "report.devices[].motion_segments[].fitted_error_rms_steps",
    "report.devices[].motion_segments[].fitted_error_peak_steps",
    "report.devices[].motion_segments[].actual_torque_range",
    "report.devices[].motion_segments[].torque_target_range",
    "report.devices[].motion_segments[].uq_limited_range",
    "report.devices[].motion_segments[].voltage_rail_samples",
    "report.devices[].motion_segments[].torque_command_range",
    "report.devices[].motion_segments[].torque_command_saturated_samples",
    "report.devices[].motion_segments[].actual_to_command_abs_median",
    "report.devices[].motion_segments[].foc_iq_range",
    "report.devices[].motion_segments[].foc_id_range",
    "report.devices[].motion_segments[].foc_iux_range",
    "report.devices[].motion_segments[].foc_iwy_range",
    "report.devices[].motion_segments[].adc_i0_raw_range",
    "report.devices[].motion_segments[].adc_i1_raw_range",
    "report.devices[].motion_segments[].current_authority",
    "report.devices[].motion_segments[].current_authority.near_limit_samples",
    "report.devices[].motion_segments[].current_authority.near_limit_sample_coverage",
    "report.devices[].motion_segments[].current_authority.near_limit_longest_run_s",
    "report.devices[].motion_segments[].current_authority.sign_agreement_samples",
    "report.devices[].motion_segments[].current_authority.actual_to_command_abs_median",
    "report.devices[].motion_segments[].current_authority.target_to_command_abs_median",
    "report.devices[].motion_segments[].current_authority.actual_to_target_abs_median",
    "report.devices[].motion_segments[].current_authority.iq_to_actual_abs_median",
    "report.devices[].motion_segments[].current_authority.uq_limited_range",
    "report.devices[].motion_segments[].current_authority.uq_delta_range",
    "report.devices[].motion_segments[].current_authority.uq_to_limit_abs_median",
    "report.devices[].motion_segments[].current_authority.voltage_rail_samples",
    "report.devices[].motion_segments[].current_authority.adc_i0_delta_range",
    "report.devices[].motion_segments[].current_authority.adc_i1_delta_range",
    "report.devices[].motion_segments[].accel_feedforward_offset_range",
    "report.devices[].motion_segments[].accel_feedforward_gain_range",
    "report.devices[].motion_segments[].accel_feedforward_flags",
    "report.devices[].motion_segments[].phase_reports[]",
    "report.devices[].motion_segments[].phase_reports[].name",
    "report.devices[].motion_segments[].phase_reports[].critical_samples",
    "report.devices[].motion_segments[].phase_reports[].fitted_error_rms_steps",
    "report.devices[].motion_segments[].phase_reports[].fitted_error_peak_steps",
    "report.devices[].motion_segments[].phase_reports[].fitted_error_median_steps",
    "report.devices[].motion_segments[].phase_reports[].fitted_error_final_steps",
    "report.devices[].motion_segments[].phase_reports[].actual_torque_range",
    "report.devices[].motion_segments[].phase_reports[].torque_target_range",
    "report.devices[].motion_segments[].phase_reports[].actual_to_target_abs_median",
    "report.devices[].motion_segments[].phase_reports[].uq_to_limit_abs_median",
    "report.devices[].motion_segments[].phase_reports[].uq_to_limit_abs_peak",
    "report.devices[].motion_segments[].phase_reports[].voltage_rail_samples",
    "report.devices[].motion_segments[].phase_reports[].accel_feedforward_offset_range",
    "report.devices[].motion_segments[].phase_reports[].accel_feedforward_nonzero_samples",
    "report.devices[].motion_segments[].phase_reports[].accel_feedforward_sign_agreement_samples",
    "report.devices[].motion_segments[].phase_reports[].accel_feedforward_sign_comparable_samples",
    "report.devices[].motion_segments[].phase_reports[].velocity_feedforward_offset_range",
    "report.devices[].motion_segments[].phase_reports[].velocity_feedforward_nonzero_samples",
    "report.devices[].motion_segments[].phase_reports[].velocity_feedforward_sign_agreement_samples",
    "report.devices[].motion_segments[].phase_reports[].velocity_feedforward_sign_comparable_samples",
    "report.devices[].motion_segments[].phase_reports[].velocity_ff_clamp_engaged_samples",
    "report.devices[].motion_segments[].phase_reports[].target_velocity_range",
    "report.devices[].motion_segments[].phase_reports[].velocity_actual_range",
    "report.devices[].motion_segments[].phase_reports[].velocity_effective_target_range",
    "report.devices[].motion_segments[].phase_reports[].velocity_error_rms",
    "report.devices[].motion_segments[].phase_reports[].velocity_error_peak",
    "report.devices[].motion_segments[].phase_reports[].velocity_actual_to_effective_target_abs_median",
    "report.devices[].motion_segments[].phase_reports[].velocity_pidin_target_range",
    "report.devices[].motion_segments[].phase_reports[].velocity_pidout_target_range",
    "report.devices[].motion_segments[].phase_reports[].iq_to_actual_abs_median",
    "report.devices[].motion_segments[].phase_reports[].uq_limited_range",
    "report.devices[].motion_segments[].phase_reports[].post_discriminator",
    "report.devices[].motion_segments[].phase_reports[].kinematic_fallback",
    "report.devices[].motion_segments[].phase_reports[].phase_boundary_source",
    "report.devices[].motion_segments[].boundary_decision",
    "report.devices[].motion_segments[].event_log_lossless",
    "report.commissioning",
    "report.commissioning.runs[]",
    "report.commissioning.runs[].device_index",
    "report.commissioning.runs[].source_index",
    "report.commissioning.runs[].engine_kind",
    "report.commissioning.runs[].engine_kind_name",
    "report.commissioning.runs[].engine_seq",
    "report.commissioning.runs[].start_ticks",
    "report.commissioning.runs[].terminal_ticks",
    "report.commissioning.runs[].result_code",
    "report.commissioning.runs[].result",
    "report.commissioning.runs[].events[]",
    "report.commissioning.runs[].events[].device_index",
    "report.commissioning.runs[].events[].timestamp_ticks",
    "report.commissioning.runs[].events[].source_index",
    "report.commissioning.runs[].events[].engine_kind",
    "report.commissioning.runs[].events[].engine_kind_name",
    "report.commissioning.runs[].events[].event_id",
    "report.commissioning.runs[].events[].event_name",
    "report.commissioning.runs[].events[].level_name",
    "report.commissioning.runs[].events[].args",
    "report.commissioning.runs[].phases[]",
    "report.commissioning.runs[].phases[].phase_id",
    "report.commissioning.runs[].phases[].phase_name",
    "report.commissioning.runs[].phases[].phase_seq",
    "report.commissioning.runs[].phases[].start_ticks",
    "report.commissioning.runs[].phases[].end_ticks",
    "report.commissioning.runs[].phases[].status_code",
    "report.commissioning.runs[].phases[].status_name",
    "report.commissioning.runs[].phases[].critical_samples",
    "report.commissioning.runs[].phases[].control_detail_samples",
    "report.commissioning.runs[].phases[].caveats",
    "report.commissioning.runs[].caveats",
    "report.commissioning.caveats",
    "report.corexy_plus",
    "report.corexy_minus",
    "report.contour_segments[]",
    "report.contour_segments[].segment_index",
    "report.contour_segments[].samples",
    "report.contour_segments[].duration_s",
    "report.contour_segments[].delta_x",
    "report.contour_segments[].delta_y",
    "report.contour_segments[].along_rms",
    "report.contour_segments[].along_peak",
    "report.contour_segments[].cross_rms",
    "report.contour_segments[].cross_peak",
    "report.contour_segments[].final_along",
    "report.contour_segments[].final_cross",
    "report.contour_segments[].path_classification",
    "report.contour_segments[].classification",
    "report.contour_segments[].position_trace_gap",
    "report.contour_segments[].support_trace_gap",
    "report.contour_segments[].post_discriminator",
    "report.contour_segments[].max_pair_delta_ms",
    "report.tracking_lag",
    "report.tracking_lag.refused",
    "report.tracking_lag.segments[]",
    "report.tracking_lag.segments[].channel",
    "report.tracking_lag.segments[].channel.device_index",
    "report.tracking_lag.segments[].channel.source_index",
    "report.tracking_lag.segments[].channel.boot_id",
    "report.tracking_lag.segments[].start_ms",
    "report.tracking_lag.segments[].end_ms",
    "report.tracking_lag.segments[].valid_frames",
    "report.tracking_lag.segments[].excluded_frames",
    "report.tracking_lag.segments[].speed_rpm",
    "report.tracking_lag.segments[].offset_ratio",
    "report.tracking_lag.segments[].clamped",
    "report.tracking_lag.segments[].error_median_units",
    "report.tracking_lag.segments[].error_iqr_units",
    "report.tracking_lag.segments[].lag_ms",
    "report.tracking_lag.segments[].interval_median_ms",
    "report.tracking_lag.segments[].interval_max_ms",
    "report.tracking_lag.segments[].sparse",
    "report.tracking_lag.segments[].mm",
    "report.tracking_lag.skipped[]",
    "report.tracking_lag.skipped[].channel",
    "report.tracking_lag.skipped[].channel.device_index",
    "report.tracking_lag.skipped[].channel.source_index",
    "report.tracking_lag.skipped[].channel.boot_id",
    "report.tracking_lag.skipped[].start_ms",
    "report.tracking_lag.skipped[].end_ms",
    "report.tracking_lag.skipped[].reason",
    "report.tracking_lag.budgets[]",
    "report.tracking_lag.budgets[].device_index",
    "report.tracking_lag.budgets[].bracketed",
    "report.tracking_lag.budgets[].reason",
    "report.tracking_lag.budgets[].max_spi_sample_cycles",
    "report.tracking_lag.budgets[].pressure_delta",
    "report.tracking_lag.budgets[].threshold_cycles",
    "report.tracking_lag.budgets[].max_before_motion",
    "report.tracking_lag.budgets[].within_budget",
];

/// Hand-written expectation pointers the Rust report already answers.
const PORTED_EXPECTATION_PREFIXES: &[&str] = &["/devices/", "/commissioning/"];

/// Stages whose outcomes are enforced in `covers`.
const PORTED_OUTCOME_STAGES: &[Stage] = &[
    Stage::Ingest,
    Stage::Phases,
    Stage::TrackingLag,
    Stage::Commissioning,
    Stage::Contour,
];

/// True once the selector errors are produced by `analyze` (the contour stage).
const SELECTOR_ERRORS_PORTED: bool = true;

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
fn apply_allows(
    fixture: &str,
    mismatches: Vec<Mismatch>,
    allows: &[Allow],
    ported: &Rules,
) -> Vec<String> {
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
        if !used && ported.lookup(&allow.field).is_some() {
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
        let stage = outcomes::stage_of(name).expect("validated name");
        if !PORTED_OUTCOME_STAGES.contains(&stage) {
            continue;
        }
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
        (Expect::Error { error }, Ok(_))
            if !error.starts_with("selector_") || SELECTOR_ERRORS_PORTED =>
        {
            failures.push(format!(
                "{}: expected error {error}, analysis succeeded",
                fixture.name
            ));
        }
        (Expect::Error { .. }, Ok(_)) => {}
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
        return golden::check_expectations(golden, &rust, PORTED_EXPECTATION_PREFIXES)
            .into_iter()
            .map(|failure| format!("{}: {failure}", fixture.name))
            .collect();
    }
    let ported = Rules::from_patterns(PORTED_SECTIONS);
    let python = golden::prune_to_ported(golden, &ported);
    let mismatches = diff(&python, &mapping::to_python_shape(report), rules);
    apply_allows(&fixture.name, mismatches, &manifest.allow, &ported)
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
    let ported = Rules::from_patterns(&["report.steady_samples"]);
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
    assert!(apply_allows("f", vec![mismatch(serde_json::json!(7))], &allows, &ported).is_empty());
    assert_eq!(
        apply_allows("f", vec![mismatch(serde_json::json!(8))], &allows, &ported).len(),
        1
    );
    assert_eq!(apply_allows("f", vec![], &allows, &ported).len(), 1);
    assert_eq!(
        apply_allows("g", vec![mismatch(serde_json::json!(7))], &allows, &ported).len(),
        1
    );
}
