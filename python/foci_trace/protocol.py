"""FOCI USB trace FTRC frame types and constants."""

from __future__ import annotations

from dataclasses import dataclass
from typing import Any

from ._vocabulary_generated import (
    COMMISSION_ERROR_NAMES,
    EVENT_COMMISSION_ENGINE_START,
    EVENT_COMMISSION_ENGINE_TERMINAL,
    EVENT_COMMISSION_PHASE_END,
    EVENT_COMMISSION_PHASE_START,
    EVENT_PHASE_BOUNDARY,
    PHASE_NAMES,
    SUBSYSTEM_COMMISSIONING,
    SUBSYSTEM_STEP_TIMER,
)

# The commissioning event ids and vocabulary constants are re-exported for `commissioning.py` and
# the tests.
__all__ = [
    "EVENT_COMMISSION_ENGINE_START",
    "EVENT_COMMISSION_ENGINE_TERMINAL",
    "EVENT_COMMISSION_PHASE_END",
    "EVENT_COMMISSION_PHASE_START",
    "EVENT_PHASE_BOUNDARY",
    "PHASE_NAMES",
    "SUBSYSTEM_COMMISSIONING",
    "SUBSYSTEM_STEP_TIMER",
]

PROTOCOL_VERSION = 25

FRAME_TYPE_CRITICAL = 1
FRAME_TYPE_CONTROL_DETAIL = 2
FRAME_TYPE_STATUS = 3
FRAME_TYPE_EVENT = 4
FRAME_TYPE_METADATA = 5
FRAME_TYPE_CURRENT_PATH = 6

SOURCE_KIND_BOARD = 0
SOURCE_KIND_USB = 2

FLAG_DROP_GAP_BEFORE_THIS_FRAME = 1 << 0

COMMISSION_STATUS_NAMES = {
    **COMMISSION_ERROR_NAMES,
    0: "accepted",
    1: "accepted_with_warnings",
    2: "inner_only",
}


@dataclass(frozen=True)
class FrameHeader:
    """Decoded FTRC frame header."""

    protocol_version: int
    header_len: int
    frame_type: int
    flags: int
    payload_len: int
    source_kind: int
    source_index: int
    sequence: int
    timestamp_ticks: int
    boot_id: int


@dataclass(frozen=True)
class Frame:
    """Decoded FTRC frame."""

    header: FrameHeader
    payload: dict[str, Any]
    raw_payload: bytes
