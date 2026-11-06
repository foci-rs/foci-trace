import importlib

import pytest

from foci_trace import _legacy_vocabulary, protocol

ANALYZER_MODULES = (
    "analyze",
    "capture_file",
    "commissioning",
    "contour",
    "robustness_late_tracking",
    "scored_rest",
    "tracking_lag",
    "velocity_integral",
    "velocity_measurement",
)


@pytest.mark.parametrize("module_name", ANALYZER_MODULES)
def test_analyzer_module_imports_without_dangling_vocabulary_symbols(module_name: str) -> None:
    importlib.import_module(f"foci_trace.{module_name}")


def test_protocol_reexports_the_frozen_legacy_tables_unchanged() -> None:
    assert protocol.BREAKAWAY_PHASE_NAMES is _legacy_vocabulary.BREAKAWAY_PHASE_NAMES
    assert protocol.LEGACY_PHASE_NAMES is _legacy_vocabulary.LEGACY_PHASE_NAMES
