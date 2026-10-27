"""Offline audit of the reversal robustness gate's late-tracking evidence records."""

from __future__ import annotations

from collections.abc import Iterable, Mapping

from .velocity_measurement import RATE_Q_SCALE

_MICROS_PER_SECOND = 1_000_000
_PPM = 1_000_000
_I64_MIN = -(1 << 63)
_I64_MAX = (1 << 63) - 1
_U32_MAX = (1 << 32) - 1


def _trunc_div(numerator: int, denominator: int) -> int:
    quotient = abs(numerator) // abs(denominator)
    return -quotient if (numerator < 0) != (denominator < 0) else quotient


def window_rate_q(window_delta_counts: int, window_elapsed_us: int) -> int:
    """Rate of one window in rate-Q units, truncated toward zero like the firmware."""
    if window_elapsed_us == 0:
        return 0
    rate = _trunc_div(window_delta_counts * _MICROS_PER_SECOND * RATE_Q_SCALE, window_elapsed_us)
    return max(_I64_MIN, min(_I64_MAX, rate))


def late_tracking_ppm(window_delta_counts: int, window_elapsed_us: int, target_rate_q: int) -> int:
    """Deviation of a window's rate from the target, in parts per million of the target."""
    rate = window_rate_q(window_delta_counts, window_elapsed_us)
    return min(_U32_MAX, abs(rate - target_rate_q) * _PPM // abs(target_rate_q))


def ledger_median(values: list[int]) -> int:
    """Median with the firmware ledger's semantics: mean of the middle pair, toward zero."""
    if not values:
        return 0
    ordered = sorted(values)
    mid = len(ordered) // 2
    if len(ordered) % 2 == 1:
        return ordered[mid]
    return _trunc_div(ordered[mid - 1] + ordered[mid], 2)


def _mismatch(
    record: Mapping[str, object], field: str, firmware: object, recomputed: object
) -> dict[str, object]:
    return {
        "run_sequence": int(record["run_sequence"]),
        "direction": int(record["direction"]),
        "slot": int(record["slot"]) if field == "ppm" else None,
        "field": field,
        "firmware": firmware,
        "recomputed": recomputed,
    }


def audit_late_tracking(records: Iterable[Mapping[str, object]]) -> dict[str, object]:
    """Recompute every reported late-tracking ppm and per-direction median.

    Records are grouped by run sequence and direction; each group's records must agree on the
    target rate, median and filled-cycle count, and the group must hold exactly that many
    distinct slots.
    """
    groups: dict[tuple[int, int], list[Mapping[str, object]]] = {}
    for record in records:
        key = (int(record["run_sequence"]), int(record["direction"]))
        groups.setdefault(key, []).append(record)

    mismatches: list[dict[str, object]] = []
    for group in groups.values():
        first = group[0]
        for field in ("target_rate_q", "median_ppm", "filled_cycles"):
            values = sorted({int(record[field]) for record in group})
            if len(values) != 1:
                mismatches.append(_mismatch(first, field, values, None))
        slots = [int(record["slot"]) for record in group]
        if len(set(slots)) != len(slots) or len(slots) != int(first["filled_cycles"]):
            mismatches.append(_mismatch(first, "slots", slots, int(first["filled_cycles"])))

        target_rate_q = int(first["target_rate_q"])
        if target_rate_q == 0:
            mismatches.append(_mismatch(first, "target_rate_q", 0, None))
            continue
        recomputed: list[int] = []
        for record in group:
            ppm = late_tracking_ppm(
                int(record["window_delta_counts"]),
                int(record["window_elapsed_us"]),
                target_rate_q,
            )
            recomputed.append(ppm)
            if ppm != int(record["ppm"]):
                mismatches.append(_mismatch(record, "ppm", int(record["ppm"]), ppm))
        median_ppm = ledger_median(recomputed)
        if median_ppm != int(first["median_ppm"]):
            mismatches.append(_mismatch(first, "median_ppm", int(first["median_ppm"]), median_ppm))

    return {"matches_firmware": not mismatches, "mismatches": mismatches}
