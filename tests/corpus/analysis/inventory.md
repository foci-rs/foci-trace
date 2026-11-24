# Parity inventory

Every field of the Python reference dump (`real/*.json`, `report` subtree plus the dump-only top-level
keys) with its comparison rule. `gen_rules.py` turns this table into `rules.toml`; the parity harness
reads only `rules.toml`. A golden field that matches no row fails the harness.

Path syntax: `[]` is every list element, `*` is every key of a dictionary, a trailing `.**` covers a
whole subtree. Dictionary keys that are integers in Python are decimal strings in the golden.

Rules:

- `exact`: JSON equality (identities, counts, flags, classifications, ranges, strings, `None` versus
  value, non-finite values written as the strings `"NaN"`, `"Infinity"`, `"-Infinity"`).
- `tolerance`: pass when `|rust - python| <= max(abs_floor, 0.001 * |python|)`, Python as the reference,
  boundary inclusive. `None` versus a number is a mismatch. Floors are per unit: steps 0.001, seconds
  1e-6, milliseconds 0.001, ratios 1e-6, and 0.0005 for the ratios Python rounds with `round(median, 3)`
  (`_rounded_median`; the floor is at least half a thousandth).
- `excluded`: not compared, with the reason in the row.
- `structure`: container rows; the elements are covered by their own rows, list lengths and `None`
  presence are compared exactly.

Derived fields (not dataclass fields in the Python) are added by `dump_reference.py`: `within_budget`
(property of `SamplerBudget`), `mm` (text-only conclusion in `format_tracking_lag`),
`multiple_motion_sources` (text output shows the segment source only then), and the per-segment
`boundary_decision` and `event_log_lossless` (Step 3b: the Python report cannot say why a marker window
was rejected).

`boundary_decision` values and the helper check each corresponds to, in the helper's own order:
`no_markers` (empty marker window; kinematic bounds), `invalid_class`, `same_class`, `drop_flag`,
`chain_gap`, `no_status_before`, `no_status_after`, `dropped_count_changed`, `class_regression`,
`accepted`. The helper checks the drop flag before the transition chain, so `drop_flag` precedes
`chain_gap` here; the order in the plan's prose list differs and the helper is the oracle.

Continuity: `missing_frames` and `sequence_gaps` are excluded (Behaviour change 1). The continuity
boundaries that tracking lag consumes (`skipped[].reason == "boundary"` and the `gap` cause) are compared
exactly; no real capture has a sequence gap, drop flag or reboot, so they cannot diverge on the real
goldens, and the synthetic fixtures for the new rule carry hand-written expectations.

| path | type | rule | abs_floor | note |
|---|---|---|---|---|
| `report.truncated_tail_bytes` | int | exact |  |  |
| `report.corexy_plus` | str / None | exact |  | echo of the configuration |
| `report.corexy_minus` | str / None | exact |  | echo of the configuration |
| `report.devices[]` | list of DeviceReport | structure |  | compared element by element; length exact |
| `report.devices[].device_index` | int | exact |  |  |
| `report.devices[].usb_path` | str | exact |  |  |
| `report.devices[].product` | str | exact |  |  |
| `report.devices[].serial` | str | exact |  |  |
| `report.devices[].metadata_serial` | str | exact |  |  |
| `report.devices[].source_labels` | list[str] | exact |  |  |
| `report.devices[].critical_source_keys` | list[tuple[int, int]] | exact |  | int range or pair |
| `report.devices[].frame_counts.*` | dict[int, int] | exact |  | keys exact, values exact |
| `report.devices[].missing_frames` | int | excluded |  | Behaviour change 1: the Rust sequence rule (per device, forward delta modulo 2^32, duplicate and late frames are not gaps) replaces Python's `seq != last + 1`; covered by hand-written expectations. No real capture has a gap. |
| `report.devices[].sequence_gaps.*` | int per gap size | excluded |  | Behaviour change 1: the Rust sequence rule (per device, forward delta modulo 2^32, duplicate and late frames are not gaps) replaces Python's `seq != last + 1`; covered by hand-written expectations. No real capture has a gap. |
| `report.devices[].status_deltas.*` | dict[str, int] | exact |  | keys exact, values exact |
| `report.devices[].steady_after_s` | float | exact |  |  |
| `report.devices[].steady_samples` | int | exact |  |  |
| `report.devices[].voltage_limited_samples` | int | exact |  |  |
| `report.devices[].ranges.*` | [min, max] ints | exact |  |  |
| `report.devices[].motion_segments[]` | list of MotionSegmentReport | structure |  | compared element by element; length exact |
| `report.devices[].motion_segments[].segment_index` | int | exact |  |  |
| `report.devices[].motion_segments[].source_key` | tuple[int, int] | exact |  | int range or pair |
| `report.devices[].motion_segments[].start_s` | float | tolerance | 1e-6 | s |
| `report.devices[].motion_segments[].duration_s` | float | tolerance | 1e-6 | s |
| `report.devices[].motion_segments[].step_delta` | int | exact |  |  |
| `report.devices[].motion_segments[].critical_samples` | int | exact |  |  |
| `report.devices[].motion_segments[].control_detail_samples` | int | exact |  |  |
| `report.devices[].motion_segments[].critical_max_gap_s` | float | tolerance | 1e-6 | s |
| `report.devices[].motion_segments[].control_detail_max_gap_s` | float / None | tolerance | 1e-6 | s |
| `report.devices[].motion_segments[].current_path_max_gap_s` | float / None | tolerance | 1e-6 | s |
| `report.devices[].motion_segments[].trace_gap_suspect` | bool | exact |  |  |
| `report.devices[].motion_segments[].fitted_error_rms_steps` | float | tolerance | 0.001 | steps |
| `report.devices[].motion_segments[].fitted_error_peak_steps` | float | tolerance | 0.001 | steps |
| `report.devices[].motion_segments[].actual_torque_range` | tuple[int, int] | exact |  | int range or pair |
| `report.devices[].motion_segments[].torque_target_range` | tuple[int, int] | exact |  | int range or pair |
| `report.devices[].motion_segments[].uq_limited_range` | tuple[int, int] | exact |  | int range or pair |
| `report.devices[].motion_segments[].voltage_rail_samples` | int | exact |  |  |
| `report.devices[].motion_segments[].torque_command_range` | tuple[int, int] / None | exact |  | int range or pair |
| `report.devices[].motion_segments[].torque_command_saturated_samples` | int | exact |  |  |
| `report.devices[].motion_segments[].actual_to_command_abs_median` | float / None | tolerance | 0.0005 | ratio, Python rounds with round(median, 3) |
| `report.devices[].motion_segments[].foc_iq_range` | tuple[int, int] / None | exact |  | int range or pair |
| `report.devices[].motion_segments[].foc_id_range` | tuple[int, int] / None | exact |  | int range or pair |
| `report.devices[].motion_segments[].foc_iux_range` | tuple[int, int] / None | exact |  | int range or pair |
| `report.devices[].motion_segments[].foc_iwy_range` | tuple[int, int] / None | exact |  | int range or pair |
| `report.devices[].motion_segments[].adc_i0_raw_range` | tuple[int, int] / None | exact |  | int range or pair |
| `report.devices[].motion_segments[].adc_i1_raw_range` | tuple[int, int] / None | exact |  | int range or pair |
| `report.devices[].motion_segments[].current_authority` | optional CurrentAuthorityReport | structure |  | None versus value is exact |
| `report.devices[].motion_segments[].current_authority.near_limit_samples` | int | exact |  |  |
| `report.devices[].motion_segments[].current_authority.near_limit_sample_coverage` | float | tolerance | 1e-6 | ratio |
| `report.devices[].motion_segments[].current_authority.near_limit_longest_run_s` | float | tolerance | 1e-6 | s |
| `report.devices[].motion_segments[].current_authority.sign_agreement_samples` | int | exact |  |  |
| `report.devices[].motion_segments[].current_authority.actual_to_command_abs_median` | float / None | tolerance | 0.0005 | ratio, Python rounds with round(median, 3) |
| `report.devices[].motion_segments[].current_authority.target_to_command_abs_median` | float / None | tolerance | 0.0005 | ratio, Python rounds with round(median, 3) |
| `report.devices[].motion_segments[].current_authority.actual_to_target_abs_median` | float / None | tolerance | 0.0005 | ratio, Python rounds with round(median, 3) |
| `report.devices[].motion_segments[].current_authority.iq_to_actual_abs_median` | float / None | tolerance | 0.0005 | ratio, Python rounds with round(median, 3) |
| `report.devices[].motion_segments[].current_authority.uq_limited_range` | tuple[int, int] | exact |  | int range or pair |
| `report.devices[].motion_segments[].current_authority.uq_delta_range` | tuple[int, int] | exact |  | int range or pair |
| `report.devices[].motion_segments[].current_authority.uq_to_limit_abs_median` | float / None | tolerance | 0.0005 | ratio, Python rounds with round(median, 3) |
| `report.devices[].motion_segments[].current_authority.voltage_rail_samples` | int | exact |  |  |
| `report.devices[].motion_segments[].current_authority.adc_i0_delta_range` | tuple[int, int] / None | exact |  | int range or pair |
| `report.devices[].motion_segments[].current_authority.adc_i1_delta_range` | tuple[int, int] / None | exact |  | int range or pair |
| `report.devices[].motion_segments[].accel_feedforward_offset_range` | tuple[int, int] | exact |  | int range or pair |
| `report.devices[].motion_segments[].accel_feedforward_gain_range` | tuple[int, int] | exact |  | int range or pair |
| `report.devices[].motion_segments[].accel_feedforward_flags` | int | exact |  |  |
| `report.devices[].motion_segments[].phase_reports[]` | list of MotionPhaseReport | structure |  | compared element by element; length exact |
| `report.devices[].motion_segments[].phase_reports[].name` | str | exact |  |  |
| `report.devices[].motion_segments[].phase_reports[].critical_samples` | int | exact |  |  |
| `report.devices[].motion_segments[].phase_reports[].fitted_error_rms_steps` | float | tolerance | 0.001 | steps |
| `report.devices[].motion_segments[].phase_reports[].fitted_error_peak_steps` | float | tolerance | 0.001 | steps |
| `report.devices[].motion_segments[].phase_reports[].fitted_error_median_steps` | float | tolerance | 0.001 | steps |
| `report.devices[].motion_segments[].phase_reports[].fitted_error_final_steps` | float | tolerance | 0.001 | steps |
| `report.devices[].motion_segments[].phase_reports[].actual_torque_range` | tuple[int, int] | exact |  | int range or pair |
| `report.devices[].motion_segments[].phase_reports[].torque_target_range` | tuple[int, int] | exact |  | int range or pair |
| `report.devices[].motion_segments[].phase_reports[].actual_to_target_abs_median` | float / None | tolerance | 0.0005 | ratio, Python rounds with round(median, 3) |
| `report.devices[].motion_segments[].phase_reports[].uq_to_limit_abs_median` | float / None | tolerance | 0.0005 | ratio, Python rounds with round(median, 3) |
| `report.devices[].motion_segments[].phase_reports[].uq_to_limit_abs_peak` | float / None | tolerance | 1e-6 | ratio |
| `report.devices[].motion_segments[].phase_reports[].voltage_rail_samples` | int | exact |  |  |
| `report.devices[].motion_segments[].phase_reports[].accel_feedforward_offset_range` | tuple[int, int] | exact |  | int range or pair |
| `report.devices[].motion_segments[].phase_reports[].accel_feedforward_nonzero_samples` | int | exact |  |  |
| `report.devices[].motion_segments[].phase_reports[].accel_feedforward_sign_agreement_samples` | int | exact |  |  |
| `report.devices[].motion_segments[].phase_reports[].accel_feedforward_sign_comparable_samples` | int | exact |  |  |
| `report.devices[].motion_segments[].phase_reports[].velocity_feedforward_offset_range` | tuple[int, int] | exact |  | int range or pair |
| `report.devices[].motion_segments[].phase_reports[].velocity_feedforward_nonzero_samples` | int | exact |  |  |
| `report.devices[].motion_segments[].phase_reports[].velocity_feedforward_sign_agreement_samples` | int | exact |  |  |
| `report.devices[].motion_segments[].phase_reports[].velocity_feedforward_sign_comparable_samples` | int | exact |  |  |
| `report.devices[].motion_segments[].phase_reports[].velocity_ff_clamp_engaged_samples` | int | exact |  |  |
| `report.devices[].motion_segments[].phase_reports[].target_velocity_range` | tuple[int, int] | exact |  | int range or pair |
| `report.devices[].motion_segments[].phase_reports[].velocity_actual_range` | tuple[int, int] / None | exact |  | int range or pair |
| `report.devices[].motion_segments[].phase_reports[].velocity_effective_target_range` | tuple[int, int] / None | exact |  | int range or pair |
| `report.devices[].motion_segments[].phase_reports[].velocity_error_rms` | float / None | tolerance | 0.001 | velocity counts |
| `report.devices[].motion_segments[].phase_reports[].velocity_error_peak` | float / None | tolerance | 0.001 | velocity counts |
| `report.devices[].motion_segments[].phase_reports[].velocity_actual_to_effective_target_abs_median` | float / None | tolerance | 0.0005 | ratio, Python rounds with round(median, 3) |
| `report.devices[].motion_segments[].phase_reports[].velocity_pidin_target_range` | tuple[int, int] / None | exact |  | int range or pair |
| `report.devices[].motion_segments[].phase_reports[].velocity_pidout_target_range` | tuple[int, int] / None | exact |  | int range or pair |
| `report.devices[].motion_segments[].phase_reports[].iq_to_actual_abs_median` | float / None | tolerance | 0.0005 | ratio, Python rounds with round(median, 3) |
| `report.devices[].motion_segments[].phase_reports[].uq_limited_range` | tuple[int, int] | exact |  | int range or pair |
| `report.devices[].motion_segments[].phase_reports[].post_discriminator` | str / None | exact |  |  |
| `report.devices[].motion_segments[].phase_reports[].kinematic_fallback` | bool | exact |  |  |
| `report.devices[].motion_segments[].phase_reports[].phase_boundary_source` | str | exact |  |  |
| `report.devices[].motion_segments[].boundary_decision` | str / None | exact |  | derived by dump_reference.py: accepted, no_markers, or the first failing check; None when the segment has no fit |
| `report.devices[].motion_segments[].event_log_lossless` | bool / None | exact |  | derived: the helper's lossless verdict; None when the checks stopped before it |
| `report.devices[].decode_errors` | int | exact |  |  |
| `report.devices[].multiple_motion_sources` | bool | exact |  | derived: more than one critical source (text output shows the source only then) |
| `report.commissioning` | CommissioningCaptureReport | structure |  |  |
| `report.commissioning.runs[]` | list of CommissioningRun | structure |  | compared element by element; length exact |
| `report.commissioning.runs[].device_index` | int | exact |  |  |
| `report.commissioning.runs[].source_index` | int | exact |  |  |
| `report.commissioning.runs[].engine_kind` | int | exact |  |  |
| `report.commissioning.runs[].engine_kind_name` | str | exact |  |  |
| `report.commissioning.runs[].engine_seq` | int / None | exact |  |  |
| `report.commissioning.runs[].start_ticks` | int / None | exact |  |  |
| `report.commissioning.runs[].terminal_ticks` | int / None | exact |  |  |
| `report.commissioning.runs[].result_code` | int / None | exact |  |  |
| `report.commissioning.runs[].result` | str / None | exact |  |  |
| `report.commissioning.runs[].events[]` | list of CommissioningEvent | structure |  | compared element by element; length exact |
| `report.commissioning.runs[].events[].device_index` | int | exact |  |  |
| `report.commissioning.runs[].events[].timestamp_ticks` | int | exact |  |  |
| `report.commissioning.runs[].events[].source_index` | int | exact |  |  |
| `report.commissioning.runs[].events[].engine_kind` | int | exact |  |  |
| `report.commissioning.runs[].events[].engine_kind_name` | str | exact |  |  |
| `report.commissioning.runs[].events[].event_id` | int | exact |  |  |
| `report.commissioning.runs[].events[].event_name` | str | exact |  |  |
| `report.commissioning.runs[].events[].level_name` | str | exact |  |  |
| `report.commissioning.runs[].events[].args` | list[int] | exact |  |  |
| `report.commissioning.runs[].phases[]` | list of CommissioningPhaseSpan | structure |  | compared element by element; length exact |
| `report.commissioning.runs[].phases[].phase_id` | int | exact |  |  |
| `report.commissioning.runs[].phases[].phase_name` | str | exact |  |  |
| `report.commissioning.runs[].phases[].phase_seq` | int | exact |  |  |
| `report.commissioning.runs[].phases[].start_ticks` | int | exact |  |  |
| `report.commissioning.runs[].phases[].end_ticks` | int / None | exact |  |  |
| `report.commissioning.runs[].phases[].status_code` | int / None | exact |  |  |
| `report.commissioning.runs[].phases[].status_name` | str / None | exact |  |  |
| `report.commissioning.runs[].phases[].critical_samples` | int | exact |  |  |
| `report.commissioning.runs[].phases[].control_detail_samples` | int | exact |  |  |
| `report.commissioning.runs[].phases[].caveats` | list[str] | exact |  |  |
| `report.commissioning.runs[].caveats` | list[str] | exact |  |  |
| `report.commissioning.caveats` | list[str] | exact |  |  |
| `report.contour_segments[]` | list of ContourSegmentReport | structure |  | compared element by element; length exact |
| `report.contour_segments[].segment_index` | int | exact |  |  |
| `report.contour_segments[].samples` | int | exact |  |  |
| `report.contour_segments[].duration_s` | float | tolerance | 1e-6 | s |
| `report.contour_segments[].delta_x` | float | tolerance | 0.001 | steps |
| `report.contour_segments[].delta_y` | float | tolerance | 0.001 | steps |
| `report.contour_segments[].along_rms` | float | tolerance | 0.001 | steps |
| `report.contour_segments[].along_peak` | float | tolerance | 0.001 | steps |
| `report.contour_segments[].cross_rms` | float | tolerance | 0.001 | steps |
| `report.contour_segments[].cross_peak` | float | tolerance | 0.001 | steps |
| `report.contour_segments[].final_along` | float | tolerance | 0.001 | steps |
| `report.contour_segments[].final_cross` | float | tolerance | 0.001 | steps |
| `report.contour_segments[].path_classification` | str | exact |  |  |
| `report.contour_segments[].classification` | str | exact |  |  |
| `report.contour_segments[].position_trace_gap` | bool | exact |  |  |
| `report.contour_segments[].support_trace_gap` | bool | exact |  |  |
| `report.contour_segments[].post_discriminator` | str / None | exact |  |  |
| `report.contour_segments[].max_pair_delta_ms` | float | tolerance | 0.001 | ms |
| `report.tracking_lag` | optional TrackingLagReport | structure |  | None versus value is exact |
| `report.tracking_lag.refused` | str / None | exact |  |  |
| `report.tracking_lag.segments[]` | list of CruiseSegment | structure |  | compared element by element; length exact |
| `report.tracking_lag.segments[].channel` | ChannelKey | structure |  |  |
| `report.tracking_lag.segments[].channel.device_index` | int | exact |  |  |
| `report.tracking_lag.segments[].channel.source_index` | int | exact |  |  |
| `report.tracking_lag.segments[].channel.boot_id` | int | exact |  |  |
| `report.tracking_lag.segments[].start_ms` | float | tolerance | 0.001 | ms |
| `report.tracking_lag.segments[].end_ms` | float | tolerance | 0.001 | ms |
| `report.tracking_lag.segments[].valid_frames` | int | exact |  |  |
| `report.tracking_lag.segments[].excluded_frames` | int | exact |  |  |
| `report.tracking_lag.segments[].speed_rpm` | float | tolerance | 0.001 | rpm |
| `report.tracking_lag.segments[].offset_ratio` | float / None | tolerance | 1e-6 | ratio |
| `report.tracking_lag.segments[].clamped` | bool | exact |  |  |
| `report.tracking_lag.segments[].error_median_units` | float | tolerance | 0.01 | position units (1/65536 rev) |
| `report.tracking_lag.segments[].error_iqr_units` | float | tolerance | 0.01 | position units (1/65536 rev) |
| `report.tracking_lag.segments[].lag_ms` | float | tolerance | 0.001 | ms |
| `report.tracking_lag.segments[].interval_median_ms` | float | tolerance | 0.001 | ms |
| `report.tracking_lag.segments[].interval_max_ms` | float | tolerance | 0.001 | ms |
| `report.tracking_lag.segments[].sparse` | bool | exact |  |  |
| `report.tracking_lag.segments[].mm` | float (only with mm_per_rev) | tolerance | 1e-5 | mm; text-only conclusion: error_median_units / 65536 * mm_per_rev; key absent without mm_per_rev |
| `report.tracking_lag.skipped[]` | list of SkippedRun | structure |  | compared element by element; length exact |
| `report.tracking_lag.skipped[].channel` | ChannelKey | structure |  |  |
| `report.tracking_lag.skipped[].channel.device_index` | int | exact |  |  |
| `report.tracking_lag.skipped[].channel.source_index` | int | exact |  |  |
| `report.tracking_lag.skipped[].channel.boot_id` | int | exact |  |  |
| `report.tracking_lag.skipped[].start_ms` | float | tolerance | 0.001 | ms |
| `report.tracking_lag.skipped[].end_ms` | float | tolerance | 0.001 | ms |
| `report.tracking_lag.skipped[].reason` | str | exact |  |  |
| `report.tracking_lag.budgets[]` | list of SamplerBudget | structure |  | compared element by element; length exact |
| `report.tracking_lag.budgets[].device_index` | int | exact |  |  |
| `report.tracking_lag.budgets[].bracketed` | bool | exact |  |  |
| `report.tracking_lag.budgets[].reason` | str | exact |  |  |
| `report.tracking_lag.budgets[].max_spi_sample_cycles` | int / None | exact |  |  |
| `report.tracking_lag.budgets[].pressure_delta` | int / None | exact |  |  |
| `report.tracking_lag.budgets[].threshold_cycles` | int / None | exact |  |  |
| `report.tracking_lag.budgets[].max_before_motion` | int / None | exact |  |  |
| `report.tracking_lag.budgets[].within_budget` | bool / None | exact |  | computed property |
| `provenance.**` | object | excluded |  | Provenance of the dump (commits, hashes, invocation), not report content. |
| `outcomes.**` | object | excluded |  | Outcome counts derived by dump_reference.py for fixture selection; the harness computes its own predicates. |
| `expected_error` | str | excluded |  | Present only for expect = error fixtures, where the harness asserts the error variant instead of comparing a report. |
| `python_error` | str / None | excluded |  | Python's ValueError text for expect = error fixtures; informational. |
