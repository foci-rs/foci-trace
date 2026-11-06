"""Frozen commissioning vocabulary retained for the offline analyzers and old captures.

This module is hand-maintained and intentionally decoupled from the firmware vocabulary
manifest. The firmware removed the outer tuning phases and the breakaway workflow and
renumbered the surviving phase codes; the analyzers and archived captures still describe
that older wire format, so its tables are kept here unchanged. The generator
(`tools/gen_commissioning_vocabulary.py`) never reads or writes this file, and nothing here
tracks later manifest changes.

`LEGACY_PHASE_NAMES` is the pre-renumbering phase table. It collides with the live
`PHASE_NAMES` table on codes 16, 17 and 26 (live codes 9, 10 and 11 carry those names now),
so the two tables are separate and a code is never remapped between them.
"""

LEGACY_PHASE_NAMES: dict[int, str] = {
    1: "AdcCalibrate",
    2: "CoilCheck",
    3: "PhaseWiringCheck",
    4: "EncoderCheck",
    5: "ElectricalIdentification",
    6: "CurrentTune",
    7: "CurrentValidate",
    8: "InnerDone",
    16: "EncoderAlign",
    17: "ClosedLoopActivation",
    18: "BreakawayProportionalAcquisition",
    19: "IntegralGainResponseCharacterization",
    21: "ReversalStandstillRobustnessGate",
    26: "GainFloorMeasurement",
    27: "PositionTune",
}

BREAKAWAY_PHASE_NAMES: dict[int, str] = {
    0: "breakaway_probe",
    1: "proportional_response_discovery",
    2: "proportional_band_confirmation",
}
