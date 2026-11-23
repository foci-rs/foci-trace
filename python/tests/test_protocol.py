"""Protocol vocabulary and constant tests (decode tests replaced by Rust golden tests)."""

from foci_trace.protocol import (
    EVENT_COMMISSION_ENGINE_START,
    EVENT_COMMISSION_ENGINE_TERMINAL,
    EVENT_COMMISSION_PHASE_END,
    EVENT_COMMISSION_PHASE_START,
    EVENT_PHASE_BOUNDARY,
    PHASE_NAMES,
    SUBSYSTEM_STEP_TIMER,
)


def test_phase_boundary_constants_match_the_firmware_trace_events_table() -> None:
    """Verify step-timer subsystem and phase boundary event IDs."""
    assert SUBSYSTEM_STEP_TIMER == 2
    assert EVENT_PHASE_BOUNDARY == 12


def test_commission_phase_names_cover_live_wire_codes_only() -> None:
    """The live table carries exactly the contiguous phase codes 1-11 of the
    current firmware manifest."""
    assert PHASE_NAMES == {
        1: "AdcCalibrate",
        2: "CoilCheck",
        3: "PhaseWiringCheck",
        4: "EncoderCheck",
        5: "ElectricalIdentification",
        6: "CurrentTune",
        7: "CurrentValidate",
        8: "InnerDone",
        9: "EncoderAlign",
        10: "ClosedLoopActivation",
        11: "GainFloorMeasurement",
    }


def test_commissioning_event_constants() -> None:
    """Verify commissioning event ID constants."""
    assert EVENT_COMMISSION_ENGINE_START == 100
    assert EVENT_COMMISSION_PHASE_START == 101
    assert EVENT_COMMISSION_PHASE_END == 102
    assert EVENT_COMMISSION_ENGINE_TERMINAL == 103
