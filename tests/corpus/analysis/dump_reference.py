#!/usr/bin/env python3
"""Dump the Python analyzer's report for one capture as a reference golden.

Usage:
    dump_reference.py CAPTURE OUT.json [--fixture NAME] [--steady-after-s S] [--motion-gap-s S]
        [--motion-min-steps N] [--corexy-plus SEL] [--corexy-minus SEL] [--mm-per-rev X]

With ``--fixture`` the thresholds and the expectation come from the entry of that name in
``fixtures.toml`` (beside this script); explicit options override nothing and are rejected.
``FOCI_TRACE_BIN`` must point at the ``foci-trace`` binary used to decode; ``--decoder-commit`` (or
``FOCI_TRACE_BIN_COMMIT``) names the commit that binary was built from, recorded as
``provenance.decoder_commit`` (``assumed:<repo HEAD>`` when absent). The Python analyzer
is imported from ``python/`` of the repository that holds this script.

Golden layout (top level keys):
    provenance   Python commit, decoder commit and SHA-256, capture SHA-256, invocation.
    outcomes     Non-empty counts per required outcome, as seen in this report.
    report       ``dataclasses.asdict`` of the analysis plus the derived fields listed in
                 ``inventory.md`` (``within_budget``, ``multiple_motion_sources``,
                 ``boundary_decision``, ``event_log_lossless``, ``mm``).
Non-finite floats are written as the strings ``"NaN"``, ``"Infinity"`` and ``"-Infinity"``.
Integer dictionary keys are written as decimal strings.

Throwaway tooling: removed together with the Python analyzer.
"""

from __future__ import annotations

import argparse
import dataclasses
import hashlib
import itertools
import json
import math
import os
import subprocess
import sys
import tomllib
from collections import Counter
from pathlib import Path

HERE = Path(__file__).resolve().parent
REPO = HERE.parents[2]
sys.path.insert(0, str(REPO / "python"))

from foci_trace import analyze as az  # noqa: E402
from foci_trace.tracking_lag import UNITS_PER_REV  # noqa: E402

FRAME_TYPE_NAMES = {
    1: "critical",
    2: "control_detail",
    3: "status",
    4: "event",
    5: "metadata",
    6: "current_path",
    10: "control_state",
}

MARKER_OUTCOME_BY_DECISION = {
    "accepted": "marker_accepted",
    "invalid_class": "marker_rejected_invalid_transition",
    "same_class": "marker_rejected_same_class",
    "chain_gap": "marker_rejected_chain_gap",
    "drop_flag": "marker_rejected_drop_flag",
    "no_status_before": "marker_rejected_no_status_before",
    "no_status_after": "marker_rejected_no_status_after",
    "dropped_count_changed": "marker_rejected_dropped_count_changed",
    "class_regression": "marker_rejected_class_regression",
}


def boundary_decision(markers, start_tick, end_tick):
    """Return the first failing check of ``_marker_based_phase_bounds`` in its own order.

    Returns a ``(decision, event_log_lossless)`` pair. ``event_log_lossless`` is the helper's own
    verdict for the window, or ``None`` when the checks stopped before it.
    """
    window = sorted(
        (
            obs
            for obs in markers.boundaries
            if obs.channel == markers.channel and start_tick <= obs.timestamp_ticks <= end_tick
        ),
        key=lambda obs: obs.timestamp_ticks,
    )
    if not window:
        return "no_markers", None
    valid = {phase.value for phase in az._PhaseClass}
    if any(o.old_class not in valid or o.new_class not in valid for o in window):
        return "invalid_class", None
    if any(o.old_class == o.new_class for o in window):
        return "same_class", None
    if any(start_tick <= tick <= end_tick for tick in markers.event_drop_gap_ticks):
        return "drop_flag", None
    for previous, current in itertools.pairwise(window):
        if previous.new_class != current.old_class:
            return "chain_gap", None

    lossless = az._event_log_lossless_across_window(markers.statuses, start_tick, end_tick)
    if not lossless:
        authoritative = [
            s
            for s in markers.statuses
            if s.source_key[0] in az._STATUS_SOURCE_KINDS_REPORTING_DROPPED_EVENT_LOG
        ]
        if not any(s.timestamp_ticks <= start_tick for s in authoritative):
            return "no_status_before", False
        if not any(s.timestamp_ticks > end_tick for s in authoritative):
            return "no_status_after", False
        return "dropped_count_changed", False

    classes = [window[0].old_class, *(o.new_class for o in window)]
    if not az._phase_classes_never_regress(classes):
        return "class_regression", True
    return "accepted", True


class DecisionRecorder:
    """Patch the analyzer so every phase-split segment records its boundary decision."""

    def __init__(self):
        self.by_device: dict[int, list[dict]] = {}
        self._device = None
        self._finalize = az._finalize_motion_segments
        self._phases = az._motion_phase_reports

    def __enter__(self):
        recorder = self

        def finalize(state, motion_gap_s, motion_min_steps):
            recorder._device = state.report.device_index
            recorder.by_device.setdefault(recorder._device, [])
            return recorder._finalize(state, motion_gap_s, motion_min_steps)

        def phases(traces, segment_samples, transform, context, markers):
            entry = {"boundary_decision": None, "event_log_lossless": None}
            if transform is not None and context.clock_hz > 0:
                start = segment_samples[0].timestamp_ticks
                end = segment_samples[-1].timestamp_ticks
                decision, lossless = boundary_decision(markers, start, end)
                helper = az._marker_based_phase_bounds(
                    markers.boundaries,
                    markers.statuses,
                    markers.event_drop_gap_ticks,
                    markers.channel,
                    start,
                    end,
                )
                if (decision == "accepted") != (helper is not None):
                    raise AssertionError(f"decision {decision} disagrees with helper {helper}")
                entry = {"boundary_decision": decision, "event_log_lossless": lossless}
            recorder.by_device[recorder._device].append(entry)
            return recorder._phases(traces, segment_samples, transform, context, markers)

        az._finalize_motion_segments = finalize
        az._motion_phase_reports = phases
        return self

    def __exit__(self, *exc):
        az._finalize_motion_segments = self._finalize
        az._motion_phase_reports = self._phases


def jsonable(value):
    """Convert analyzer values to JSON data (tuples to lists, int keys to strings)."""
    if isinstance(value, float) and not math.isfinite(value):
        return "NaN" if math.isnan(value) else ("Infinity" if value > 0 else "-Infinity")
    if isinstance(value, dict):
        return {str(key): jsonable(item) for key, item in value.items()}
    if isinstance(value, (list, tuple)):
        return [jsonable(item) for item in value]
    return value


def sha256_file(path: Path) -> str:
    digest = hashlib.sha256()
    with open(path, "rb") as handle:
        for chunk in iter(lambda: handle.read(1 << 20), b""):
            digest.update(chunk)
    return digest.hexdigest()


def git_head(repo: Path) -> str:
    return subprocess.run(
        ["git", "rev-parse", "HEAD"], cwd=repo, check=True, capture_output=True, text=True
    ).stdout.strip()


def python_source_commit(repo: Path) -> str:
    """Last commit that touched ``python/``, so the value does not move with unrelated commits."""
    return subprocess.run(
        ["git", "log", "-1", "--format=%H", "--", "python"],
        cwd=repo,
        check=True,
        capture_output=True,
        text=True,
    ).stdout.strip()


def frame_inventory(capture: Path, binary: str):
    """Count decoded frame lines per (version, type), boots per device and opaque records."""
    process = subprocess.Popen(
        [binary, "decode", "--jsonl", str(capture)], stdout=subprocess.PIPE, text=True
    )
    counts: Counter = Counter()
    boots: dict[int, set] = {}
    for line in process.stdout:
        record = json.loads(line)
        if record.get("t") == "frame":
            name = FRAME_TYPE_NAMES.get(record["frame_type"], f"type{record['frame_type']}")
            counts[f"frame_v{record['protocol_version']}_{name}"] += 1
            boots.setdefault(record["device"], set()).add(record["boot_id"])
    process.wait()
    return counts, boots


def derive(analysis, decisions):
    """Build the report dictionary: asdict plus derived fields."""
    report = jsonable(dataclasses.asdict(analysis))
    for device, device_dict in zip(analysis.devices, report["devices"], strict=True):
        device_dict["multiple_motion_sources"] = len(device.critical_source_keys) > 1
        entries = decisions.get(device.device_index, [])
        assert len(entries) == len(device.motion_segments)
        for segment, entry in zip(device_dict["motion_segments"], entries, strict=True):
            segment.update(entry)
    lag = analysis.tracking_lag
    if lag is not None:
        for budget, budget_dict in zip(lag.budgets, report["tracking_lag"]["budgets"], strict=True):
            budget_dict["within_budget"] = budget.within_budget
    return report


def commissioning_outcomes(report, outcomes):
    for run in report["commissioning"]["runs"]:
        complete = run["result"] is not None and run["terminal_ticks"] is not None
        partial = any(c.startswith("partial capture") for c in run["caveats"]) or any(
            c.startswith("partial capture") for p in run["phases"] for c in p["caveats"]
        )
        outcomes["commissioning_complete"] += int(complete)
        outcomes["commissioning_partial"] += int(partial)


def tracking_outcomes(lag, outcomes):
    outcomes["tracking_lag_segment"] += len(lag["segments"])
    for skip in lag["skipped"]:
        outcomes[f"tracking_lag_skip_{skip['reason']}"] += 1
    for budget in lag["budgets"]:
        reason = budget["reason"]
        if budget["bracketed"]:
            outcomes["sampler_budget_bracketed"] += 1
        elif reason == "reboot during capture":
            outcomes["sampler_budget_unbracketed_reboot"] += 1
        elif reason == "no status before motion":
            outcomes["sampler_budget_unbracketed_no_status_before"] += 1
        elif reason.startswith("no status") and reason.endswith("after motion"):
            outcomes["sampler_budget_unbracketed_no_status_after"] += 1


def segment_outcomes(segment, outcomes):
    decision = segment["boundary_decision"]
    if decision in MARKER_OUTCOME_BY_DECISION:
        outcomes[MARKER_OUTCOME_BY_DECISION[decision]] += 1
    lossless = segment["event_log_lossless"]
    if lossless is not None:
        outcomes["event_log_lossless" if lossless else "event_log_lossy"] += 1
    phases = segment["phase_reports"]
    if phases:
        tracked = any(p["velocity_actual_range"] is not None for p in phases)
        outcomes["velocity_tracking_present" if tracked else "velocity_tracking_absent"] += 1


def outcomes_of(report, counts, boots):
    """Count each required outcome that this report shows."""
    outcomes: Counter = Counter()
    outcomes.update(counts)
    for device in report["devices"]:
        for segment in device["motion_segments"]:
            segment_outcomes(segment, outcomes)
        outcomes["decode_errors"] += device["decode_errors"]
        outcomes["current_path"] += device["frame_counts"].get("6", 0)
    commissioning_outcomes(report, outcomes)
    outcomes["contour_paired"] += len(report["contour_segments"])
    outcomes["truncated_tail"] += int(bool(report["truncated_tail_bytes"]))
    outcomes["multi_boot"] += int(any(len(device_boots) > 1 for device_boots in boots.values()))
    if report["tracking_lag"] is not None:
        tracking_outcomes(report["tracking_lag"], outcomes)
    return {name: count for name, count in sorted(outcomes.items()) if count}


def add_mm(analysis, report, mm_per_rev):
    if mm_per_rev is None or analysis.tracking_lag is None:
        return
    for segment, segment_dict in zip(
        analysis.tracking_lag.segments, report["tracking_lag"]["segments"], strict=True
    ):
        segment_dict["mm"] = segment.error_median_units / UNITS_PER_REV * mm_per_rev


def load_fixture(name: str) -> dict:
    manifest = tomllib.loads((HERE / "fixtures.toml").read_text())
    for entry in manifest["fixture"]:
        if entry["name"] == name:
            return entry
    raise SystemExit(f"no fixture named {name!r} in fixtures.toml")


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    parser.add_argument("capture", type=Path)
    parser.add_argument("out", type=Path)
    parser.add_argument("--fixture")
    parser.add_argument(
        "--decoder-commit",
        default=os.environ.get("FOCI_TRACE_BIN_COMMIT"),
        help="commit the foci-trace binary was built from (default: $FOCI_TRACE_BIN_COMMIT)",
    )
    parser.add_argument("--steady-after-s", type=float, default=10.0)
    parser.add_argument("--motion-gap-s", type=float, default=0.08)
    parser.add_argument("--motion-min-steps", type=int, default=1000)
    parser.add_argument("--corexy-plus")
    parser.add_argument("--corexy-minus")
    parser.add_argument("--mm-per-rev", type=float)
    args = parser.parse_args()

    binary = os.environ.get("FOCI_TRACE_BIN")
    if not binary:
        raise SystemExit("FOCI_TRACE_BIN must point at the foci-trace binary")
    config = {
        "steady_after_s": args.steady_after_s,
        "motion_gap_s": args.motion_gap_s,
        "motion_min_steps": args.motion_min_steps,
        "corexy_plus": args.corexy_plus,
        "corexy_minus": args.corexy_minus,
        "mm_per_rev": args.mm_per_rev,
    }
    expect = "report"
    if args.fixture:
        entry = load_fixture(args.fixture)
        for key in config:
            config[key] = entry.get(key, config[key])
        expect = entry.get("expect", "report")

    decoder_commit = args.decoder_commit or f"assumed:{git_head(REPO)}"
    provenance = {
        "python_commit": python_source_commit(REPO),
        "decoder_commit": decoder_commit,
        "decoder_sha256": sha256_file(Path(binary)),
        "capture": args.capture.name,
        "capture_sha256": sha256_file(args.capture),
        "invocation": [Path(sys.argv[0]).name, *sys.argv[1:]],
        "config": config,
        "expect": expect,
    }

    error_kind = expect["error"] if isinstance(expect, dict) else None
    result: dict = {"provenance": provenance}
    try:
        with DecisionRecorder() as recorder:
            analysis = az.analyze_capture(
                args.capture,
                steady_after_s=config["steady_after_s"],
                motion_gap_s=config["motion_gap_s"],
                motion_min_steps=config["motion_min_steps"],
                corexy_plus=config["corexy_plus"],
                corexy_minus=config["corexy_minus"],
                mm_per_rev=config["mm_per_rev"],
            )
    except ValueError as error:
        if error_kind is None:
            raise
        result["expected_error"] = error_kind
        result["python_error"] = str(error)
    else:
        if error_kind is not None:
            result["expected_error"] = error_kind
            result["python_error"] = None
        else:
            report = derive(analysis, recorder.by_device)
            add_mm(analysis, report, config["mm_per_rev"])
            counts, boots = frame_inventory(args.capture, binary)
            result["outcomes"] = outcomes_of(report, counts, boots)
            result["report"] = report
    args.out.parent.mkdir(parents=True, exist_ok=True)
    args.out.write_text(json.dumps(result, indent=1, sort_keys=True, allow_nan=False) + "\n")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
