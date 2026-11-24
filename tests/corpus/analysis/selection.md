# Real-capture selection

Python baseline `fbc8ee5`, decoder built from the same commit. Source captures are in the primary
checkout, `docs/artifacts/trace-captures/` (20 GB, 244 `.cap` files: 235 protocol v20, 7 protocol v22 and
2 without a frame). Every one of the 244 was dumped to `/tmp` without a crash (one JSON each, about
4.5 minutes with 14 parallel processes); nine fixtures were chosen from 8 captures.

## Fixtures

| fixture | source (under `docs/artifacts/trace-captures/`) | slice | why | size | sha256 of the slice |
|---|---|---|---|---|---|
| `empty-header-only` | 2026-09-02-postfix318-sweeplog-n20-take3/run-15/trace.cap | whole file (128 bytes) | Capture with a header and device table but no firmware frame: zero segments, device listed, renders and exits 0 (review focus 1). | 128 | `e485ed76faf5a4f0` |
| `v20-no-metadata` | 2026-08-30-foci-309-followups/run-17/trace.cap | whole file | Device whose metadata frame never arrived: default 84 MHz clock, no divide-by-zero (review focus 2); no motion, so no segments; tracking lag refused for protocol 20. | 136268 | `dcdaa4701b197f09` |
| `v20-autotune-run15` | 2026-09-02-autotune-recapture-n20/run-15/trace.cap | whole file | Smallest v20 capture with motion plus a complete and a partial commissioning run (engine start missing), events, kinematic phase bounds (no firmware markers), velocity tracking, trace-gap-suspect segments. | 1366115 | `e95727db83d89c5d` |
| `v20-offset-fix-run07` | 2026-09-03-offset-fix-validation-n20/run-07/trace.cap | whole file | v20 with a complete commissioning run only and current-authority (near-limit) reports on its segments. | 1443906 | `ccdeceda6465bfec` |
| `v20-truncated-tail` | 2026-09-03-foci322-recenter-pilot-n5/run-1/run-1.cap (byte-identical to take2/run-1/trace.cap) | windows 0:15 s and 6349:6360 s plus the partial final record | Truncated tail (122 bytes) from a real interrupted capture; head window keeps the commissioning runs and motion, so the cut loses none of the full capture's outcomes. The window junction leaves one real-looking sequence gap (6610437 missing); sequence-gap fields are excluded. | 2450249 | `38c8eada5465e27d` |
| `v22-row1-skips-events` | 2026-09-17-foci339-validation/row-1/trace.cap | window 0:14 s | v22 two-source board (Ouroboros) with 58 skipped tracking runs, a bracketed budget, v22 events, a complete commissioning run, kinematic-degraded phases. | 3519409 | `91d6e7195fbeec4e` |
| `v22-row6-clean` | 2026-09-17-foci339-validation/row-6/trace.cap | window 0:6 s | v22 two-source board, two cruise segments, no skipped runs, bracketed budget. | 1829915 | `42e2f241e18facbc` |
| `v22-row5b-skips` | 2026-09-17-foci339-validation/row-5b/trace.cap | window 0:7 s | v22 two-source board, segments plus few_valid_frames and short_window skips. | 2157495 | `258fdd7be728950c` |
| `v22-row6-alt-config` | same slice as v22-row6-clean | none | Same slice with steady_after_s=2.0, motion_gap_s=0.05, motion_min_steps=500 and mm_per_rev=40.0: threshold plumbing and the text-only `mm` conclusion. | 1829915 | `42e2f241e18facbc` |

## Asserted-nonempty outcomes per fixture (`covers`)

- `empty-header-only`: none
- `v20-no-metadata`: `frame_v20_control_detail`, `frame_v20_critical`, `frame_v20_status`
- `v20-autotune-run15`: `commissioning_complete`, `commissioning_partial`, `frame_v20_control_detail`, `frame_v20_critical`, `frame_v20_event`, `frame_v20_metadata`, `frame_v20_status`, `velocity_tracking_present`
- `v20-offset-fix-run07`: `commissioning_complete`, `frame_v20_control_detail`, `frame_v20_critical`, `frame_v20_event`, `frame_v20_metadata`, `frame_v20_status`, `velocity_tracking_present`
- `v20-truncated-tail`: `commissioning_complete`, `commissioning_partial`, `frame_v20_control_detail`, `frame_v20_critical`, `frame_v20_event`, `frame_v20_metadata`, `frame_v20_status`, `truncated_tail`, `velocity_tracking_present`
- `v22-row1-skips-events`: `commissioning_complete`, `frame_v22_control_detail`, `frame_v22_critical`, `frame_v22_event`, `frame_v22_metadata`, `frame_v22_status`, `sampler_budget_bracketed`, `tracking_lag_segment`, `tracking_lag_skip_few_valid_frames`, `tracking_lag_skip_short_window`, `velocity_tracking_present`
- `v22-row6-clean`: `frame_v22_control_detail`, `frame_v22_critical`, `frame_v22_metadata`, `frame_v22_status`, `sampler_budget_bracketed`, `tracking_lag_segment`, `velocity_tracking_present`
- `v22-row5b-skips`: `frame_v22_control_detail`, `frame_v22_critical`, `frame_v22_metadata`, `frame_v22_status`, `sampler_budget_bracketed`, `tracking_lag_segment`, `tracking_lag_skip_few_valid_frames`, `tracking_lag_skip_short_window`, `velocity_tracking_present`
- `v22-row6-alt-config`: `frame_v22_control_detail`, `frame_v22_critical`, `frame_v22_metadata`, `frame_v22_status`, `sampler_budget_bracketed`, `tracking_lag_segment`, `velocity_tracking_present`

Outcome predicates used by `dump_reference.py` (the Rust harness defines its own in Task 5; where they
disagree the golden is authoritative for the Python side):

- `commissioning_complete`: a run with a result code and a terminal tick; `commissioning_partial`: a run or
  phase caveat starting with `partial capture`. A run can be both.
- `velocity_tracking_present` / `_absent`: a segment with phase reports where any phase has / none has
  `velocity_actual_range`.
- `tracking_lag_skip_<reason>` and `sampler_budget_unbracketed_*`: the skip reason and budget reason strings
  (`reboot during capture`, `no status before motion`, `no status 200 ms after motion`).
- `marker_*`, `event_log_lossless`, `event_log_lossy`: from the per-segment `boundary_decision` and
  `event_log_lossless` (Step 3b); the lossless verdict is only evaluated when a marker window passes the
  earlier checks.
- `frame_v<version>_<type>`: decoded `frame` lines per protocol version and frame type name.
- `decode_errors`: sum of `decode_errors` over devices (Python counts opaque records except unknown frame
  types, which it rebuilds as frames; the v20 captures carry many type 9 frames that way).

## Cut acceptance

A slice is accepted when every required outcome the full capture shows is still non-empty in the slice's
golden. Checked for the four cut slices against the full-capture dump: no outcome lost.

## Gaps: required outcomes no real capture supplies

Task 3 covers each of these with synthetic fixtures and sets `covers` on them.

- Phase markers (no v20/v22 capture contains a step-timer phase-boundary event): `marker_accepted`,
  `marker_rejected_invalid_transition`, `marker_rejected_same_class`, `marker_rejected_chain_gap`,
  `marker_rejected_drop_flag`, `marker_rejected_no_status_before`, `marker_rejected_no_status_after`,
  `marker_rejected_dropped_count_changed`, `marker_rejected_class_regression`; with them `event_log_lossless`
  and `event_log_lossy` (only evaluated for marker windows).
- `contour_paired`: every capture has one device; a CoreXY pair needs two.
- `tracking_lag_skip_boundary`, `tracking_lag_skip_gap`: no real capture has a sequence gap, drop flag or reboot inside a
  run (`missing_frames` is 0 in all 244 dumps).
- `sampler_budget_unbracketed_reboot`, `sampler_budget_unbracketed_no_status_before`,
  `sampler_budget_unbracketed_no_status_after`: all 7 v22 captures are bracketed.
- `multi_boot`: every capture has one boot id per device.
- `velocity_tracking_absent`: every capture with phase reports has velocity tracking.
- `current_path`: no v20/v22 capture has a current-path frame (type 6).
- `decode_errors`: none of the 244 captures yields a decode error.
- `frame_v20_current_path`, `frame_v20_control_state`, `frame_v22_current_path`, `frame_v22_control_state`,
  and every `frame_v21_*`, `frame_v23_*`, `frame_v24_*`, `frame_v25_*` outcome that exists in that
  version (v21 and v23 to v25 captures exist only as `.bin` files and out of scope here).
- Also not covered by a real capture: unsupported-protocol device, a v19 device mixed with a v20 device,
  selector errors, sequence wrap, duplicate and late frames, host loss, multi-boot commissioning.

## Captures with no frame

The brief expects nine; with the decoder at `fbc8ee5` only two of the 244 `.cap` files yield no frame line:

- `2026-09-02-postfix318-sweeplog-n20-take3/run-15/trace.cap` (128 bytes) and
  `2026-09-03-foci305-foci322-combined-gate-n20-take2/run-04/trace.cap` (127 bytes).

Both are a valid 32-byte file header plus one device-table record and nothing else: the capture was stopped
before the first firmware frame (the second is one byte shorter because its USB path is `001-7` instead of `001-24`).
`foci-trace decode` exits 0 on both; they are readable, not corrupt. Two more `.bin`-named FTRF files
(`foc207-paired-stepper-x-bfwiring-20260812-191018.bin` with 224 bytes and
`check1-dormant-quiet-silent-disarm-build.bin` with 118 bytes) behave the same (647 FTRF-magic `.bin` files exist besides the 244 `.cap` files; they are mostly other
protocol versions and were not selected). The other 5 of the nine are not reproduced; the spec's figure
probably counted a different set or an earlier decoder. No capture in the
archive is unreadable, so nothing needs fixing in `capture`.

## Synthetic coverage of the gaps

Every gap above is covered by `synthetic/` (union of `covers` equals the required set; checked when the
fixtures were added). Phase markers: `synth-marker-*` (one accepted, one per rejection cause, each
isolating its cause). Contour: `synth-corexy-pair`. Tracking-lag boundary and gap skips:
`synth-tracking-skips`, `synth-seq-firmware-flag`. Budget not bracketed: `synth-budget-no-status-*`,
`synth-multi-boot-motion`. Velocity tracking absent and current path: `synth-no-velocity`. Every frame type
for protocols 20 to 25: `synth-v2N-all-types`. Decode errors and an unsupported protocol:
`synth-decode-errors`. Also covered: unsupported-protocol mix `synth-mixed-v19-v20`, selector errors
(`synth-selector-no-match`, `synth-selector-ambiguous`), sequence wrap, duplicate, late frame, gap, host loss
(`synth-seq-*`, `synth-host-loss`), two sources (`synth-two-source`) and multi-boot commissioning
(`synth-multi-boot-commissioning`). Commissioning complete and partial, and the truncated tail, stay with
the real captures (`synth-commissioning-partial-loss` adds a partial run with frame loss).
