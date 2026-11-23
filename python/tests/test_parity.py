"""Parity tests: adapter output equals legacy Python decoder output."""

import dataclasses
import json
from pathlib import Path

from foci_trace.analyze import analyze_capture

# Test captures under docs/artifacts/trace-captures
_CAPTURE_1 = (
    Path(__file__).parents[5]
    / "docs/artifacts/trace-captures/2026-07-20-foc-183-velocity-integral-response"
    / "foc-183-stepper-x-schema8-stagec6-restart-reproduction-20260725-215914-20260725-215920.bin"
)
_CAPTURE_2 = (
    Path(__file__).parents[5]
    / "docs/artifacts/trace-captures/2026-07-20-foc-183-velocity-integral-response"
    / "foc-183-stepper-x-composite-20260720-205724.bin"
)
_CAPTURE_3 = (
    Path(__file__).parents[5]
    / "docs/artifacts/trace-captures/2026-07-15-foc-181-characterization"
    / "foc181-4cpms-x-run01-rejected-velocity-envelope-20260716-154236.bin"
)


def _load_expected_json(fixture_name: str) -> dict:
    """Load expected JSON from fixtures directory."""
    fixture_path = Path(__file__).parent / "fixtures" / fixture_name
    with open(fixture_path) as f:
        return json.load(f)


def test_parity_capture_1() -> None:
    """Test parity with legacy decoder on capture 1 (374K)."""
    # Use file path directly (not BinaryIO) to avoid stdin mode complexity
    result = analyze_capture(str(_CAPTURE_1))

    # Normalize through JSON serialization to match types (string dict keys, lists not tuples)
    result_dict = json.loads(json.dumps(dataclasses.asdict(result)))
    expected = _load_expected_json("parity_1.json")

    # Compare JSON representations (deep equality)
    assert result_dict == expected, (
        f"Adapter output differs from legacy decoder.\n"
        f"Differences: {_diff_summary(expected, result_dict)}"
    )


def test_parity_capture_2() -> None:
    """Test parity with legacy decoder on capture 2 (390K)."""
    # Use file path directly (not BinaryIO) to avoid stdin mode complexity
    result = analyze_capture(str(_CAPTURE_2))

    # Normalize through JSON serialization to match types (string dict keys, lists not tuples)
    result_dict = json.loads(json.dumps(dataclasses.asdict(result)))
    expected = _load_expected_json("parity_2.json")

    assert result_dict == expected, (
        f"Adapter output differs from legacy decoder.\n"
        f"Differences: {_diff_summary(expected, result_dict)}"
    )


def test_parity_capture_3() -> None:
    """Test parity with legacy decoder on capture 3 (437K)."""
    # Use file path directly (not BinaryIO) to avoid stdin mode complexity
    result = analyze_capture(str(_CAPTURE_3))

    # Normalize through JSON serialization to match types (string dict keys, lists not tuples)
    result_dict = json.loads(json.dumps(dataclasses.asdict(result)))
    expected = _load_expected_json("parity_3.json")

    assert result_dict == expected, (
        f"Adapter output differs from legacy decoder.\n"
        f"Differences: {_diff_summary(expected, result_dict)}"
    )


def _diff_summary(expected: dict, actual: dict) -> str:
    """Generate a summary of differences between two dicts."""
    differences = []

    def compare_dicts(exp, act, path=""):
        if not isinstance(exp, type(act)):
            differences.append(
                f"{path}: type mismatch ({type(exp).__name__} vs {type(act).__name__})"
            )
            return

        if isinstance(exp, dict):
            all_keys = set(exp.keys()) | set(act.keys())
            for key in all_keys:
                new_path = f"{path}.{key}" if path else str(key)
                if key not in exp:
                    differences.append(f"{new_path}: missing in expected")
                elif key not in act:
                    differences.append(f"{new_path}: missing in actual")
                else:
                    compare_dicts(exp[key], act[key], new_path)
        elif isinstance(exp, list):
            if len(exp) != len(act):
                differences.append(f"{path}: length mismatch ({len(exp)} vs {len(act)})")
            else:
                for i, (e, a) in enumerate(zip(exp, act, strict=False)):
                    compare_dicts(e, a, f"{path}[{i}]")
        elif exp != act:
            differences.append(f"{path}: {exp!r} != {act!r}")

    compare_dicts(expected, actual)
    return "\n".join(differences[:20])  # Limit to first 20 differences
