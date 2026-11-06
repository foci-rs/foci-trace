"""Decode FOCI USB trace FTRC frames."""

from __future__ import annotations

import struct
from dataclasses import dataclass
from typing import Any

from ._vocabulary_generated import PHASE_NAMES

__all__ = ["PHASE_NAMES"]

FRAME_MAGIC = 0x43525446
PROTOCOL_VERSION_PHYSICAL_EXCURSION_PROBE = 15
PROTOCOL_VERSION_RAW_OBSERVATION_PID_OUTPUT_PEAK = 16
PROTOCOL_VERSION_CAMPAIGN_TERMINAL_ERROR_CODE = 19
PROTOCOL_VERSION_CRITICAL_FEEDFORWARD_CLAMP_FLAG = 20
PROTOCOL_VERSION_STATUS_DEADLINE_PRESSURE = 22
PROTOCOL_VERSION_PHASE_BOUNDARY_EVENT = 23
PROTOCOL_VERSION_DISCOVERY_RUNG_STEP_PEAK = 24
PROTOCOL_VERSION_CONTROL_STATE = 25
PROTOCOL_VERSION = PROTOCOL_VERSION_CONTROL_STATE
SUPPORTED_PROTOCOL_VERSIONS = (
    1,
    2,
    3,
    4,
    5,
    6,
    7,
    8,
    9,
    10,
    11,
    12,
    13,
    14,
    15,
    16,
    17,
    18,
    19,
    20,
    21,
    22,
    23,
    24,
    25,
)
HEADER_LEN = 32

FRAME_TYPE_CRITICAL = 1
FRAME_TYPE_CONTROL_DETAIL = 2
FRAME_TYPE_STATUS = 3
FRAME_TYPE_EVENT = 4
FRAME_TYPE_METADATA = 5
FRAME_TYPE_CURRENT_PATH = 6
FRAME_TYPE_CONTROL_STATE = 10

APPLIED_REQUEST_NAMES = {
    0: "none",
    1: "outer_gains",
    2: "inner_gains",
    3: "velocity_filter",
    4: "torque_filter",
    5: "position_filter",
    6: "flux_filter",
    7: "velocity_feedforward",
    8: "accel_feedforward",
    9: "run_current",
    10: "voltage_limit",
}

SOURCE_KIND_BOARD = 0
SOURCE_KIND_CHANNEL = 1
SOURCE_KIND_USB = 2

FLAG_DROP_GAP_BEFORE_THIS_FRAME = 1 << 0

SUBSYSTEM_COMMISSIONING = 7
SUBSYSTEM_STEP_TIMER = 2
SUBSYSTEM_TMC_CONTROL = 1

EVENT_COMMISSION_ENGINE_START = 100
EVENT_COMMISSION_PHASE_START = 101
EVENT_COMMISSION_PHASE_END = 102
EVENT_COMMISSION_ENGINE_TERMINAL = 103

EVENT_PHASE_BOUNDARY = 12
EVENT_SPI_SAMPLE_DURATION = 11

_LEVEL_NAMES = {
    1: "info",
    2: "warn",
    3: "error",
}

_PHASE_CLASS_NAMES = {0: "accel", 1: "cruise", 2: "decel"}

_SUBSYSTEM_NAMES = {
    SUBSYSTEM_COMMISSIONING: "commissioning",
    SUBSYSTEM_STEP_TIMER: "step_timer",
    SUBSYSTEM_TMC_CONTROL: "tmc_control",
}

_COMMISSIONING_EVENT_NAMES = {
    EVENT_COMMISSION_ENGINE_START: "commission_engine_start",
    EVENT_COMMISSION_PHASE_START: "commission_phase_start",
    EVENT_COMMISSION_PHASE_END: "commission_phase_end",
    EVENT_COMMISSION_ENGINE_TERMINAL: "commission_engine_terminal",
}

_ENGINE_KIND_NAMES = {
    1: "commission",
    2: "calibrate",
    3: "selftest",
}

COMMISSION_STATUS_NAMES = {
    0: "accepted",
    1: "accepted_with_warnings",
    2: "inner_only",
    3: "spi",
    4: "adc_fault",
    5: "coil_fault",
    6: "phase_fault",
    7: "encoder_fault",
    8: "electrical_id_failed",
    9: "current_validation_failed",
    10: "mechanical_id_failed",
    11: "velocity_validation_failed",
    12: "position_tune_failed",
    13: "encoder_not_aligned",
    14: "shutdown",
    15: "already_running",
    16: "queue_full",
    17: "safety_envelope_violation",
    18: "chip_reset_detected",
}


class DecodeError(ValueError):
    """Raised when a trace frame cannot be decoded."""


class IncompleteControlState(ValueError):
    """Raised when the control-state record around a window has a sequence gap."""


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


class FrameAssembler:
    """Reassemble complete FTRC frames from 64-byte USB bulk packets."""

    def __init__(self) -> None:
        self._buffer = bytearray()

    def feed(self, data: bytes) -> list[bytes]:
        """Append bytes and return all complete frame byte strings."""
        self._buffer.extend(data)
        frames: list[bytes] = []
        while True:
            if len(self._buffer) < HEADER_LEN:
                return frames
            magic = struct.unpack_from("<I", self._buffer, 0)[0]
            if magic != FRAME_MAGIC:
                next_magic = self._buffer.find(struct.pack("<I", FRAME_MAGIC), 1)
                del self._buffer[: next_magic if next_magic != -1 else len(self._buffer)]
                continue
            _magic, version, header_len, _frame_type, _flags, payload_len = struct.unpack_from(
                "<IBBBBH", self._buffer, 0
            )
            if version not in SUPPORTED_PROTOCOL_VERSIONS or header_len != HEADER_LEN:
                raise DecodeError("unsupported frame header while assembling")
            frame_len = header_len + payload_len
            if len(self._buffer) < frame_len:
                return frames
            frames.append(bytes(self._buffer[:frame_len]))
            del self._buffer[:frame_len]


def decode_frame(data: bytes) -> Frame:
    """Decode one complete firmware trace frame."""
    if len(data) < HEADER_LEN:
        raise DecodeError("frame shorter than header")
    (
        magic,
        version,
        header_len,
        frame_type,
        flags,
        payload_len,
        source_kind,
        source_index,
        sequence,
        timestamp_ticks,
        boot_id,
        _reserved,
    ) = struct.unpack_from("<IBBBBHBBIQII", data, 0)
    if magic != FRAME_MAGIC:
        raise DecodeError("bad magic")
    if version not in SUPPORTED_PROTOCOL_VERSIONS:
        raise DecodeError(f"unsupported protocol version {version}")
    if header_len != HEADER_LEN:
        raise DecodeError(f"unsupported header length {header_len}")
    end = header_len + payload_len
    if len(data) < end:
        raise DecodeError("incomplete frame payload")
    raw_payload = data[header_len:end]
    header = FrameHeader(
        protocol_version=version,
        header_len=header_len,
        frame_type=frame_type,
        flags=flags,
        payload_len=payload_len,
        source_kind=source_kind,
        source_index=source_index,
        sequence=sequence,
        timestamp_ticks=timestamp_ticks,
        boot_id=boot_id,
    )
    return Frame(
        header=header,
        payload=_decode_payload(version, frame_type, raw_payload),
        raw_payload=raw_payload,
    )


def _decode_payload(version: int, frame_type: int, payload: bytes) -> dict[str, Any]:
    if frame_type == FRAME_TYPE_CRITICAL:
        return _decode_critical(version, payload)
    if frame_type == FRAME_TYPE_CONTROL_DETAIL:
        return _decode_control_detail(payload)
    if frame_type == FRAME_TYPE_STATUS:
        return _decode_status(version, payload)
    if frame_type == FRAME_TYPE_EVENT:
        return _decode_event(payload)
    if frame_type == FRAME_TYPE_METADATA:
        return _decode_metadata(payload)
    if frame_type == FRAME_TYPE_CURRENT_PATH:
        return _decode_current_path(payload)
    if frame_type == FRAME_TYPE_CONTROL_STATE:
        return _decode_control_state(payload)
    return {"raw": payload}


def _require(payload: bytes, size: int, name: str) -> None:
    if len(payload) < size:
        raise DecodeError(f"{name} payload too short")


def _i32(value: int) -> int:
    value &= 0xFFFF_FFFF
    return value - 0x1_0000_0000 if value & 0x8000_0000 else value


def _decode_critical(version: int, payload: bytes) -> dict[str, Any]:
    critical_len = 96 if version == 4 else 88 if version >= 6 else 84
    _require(payload, critical_len, "critical")
    values = struct.unpack_from("<iiiiiiiBBHIiQQIIIII", payload, 0)
    accel_offset = 0
    accel_gain = 0
    accel_flags = 0
    if version >= 2:
        accel_offset, accel_gain, accel_flags, _reserved = struct.unpack_from("<iHBB", payload, 76)
    decoded = {
        "step_position": values[0],
        "tmc_position_actual": values[1],
        "position_error": values[2],
        "target_velocity": values[3],
        "pid_velocity_actual": values[4],
        "cached_pid_velocity_offset": values[5],
        "velocity_error": values[6],
        "enable_and_direction": values[7],
        "sample_flags": values[8],
        "timer_queue_depth": values[9],
        "step_timer_jitter": values[10],
        "min_deadline_slack": values[11],
        "last_served_step_tick": values[12],
        "last_klipper_command_service_tick": values[13],
        "missed_or_deferred_step_counter": values[14],
        "interim_foc_uq_ud": values[17],
        "interim_foc_uq_ud_limited": values[18],
        "cached_accel_torque_offset": accel_offset,
        "accel_feedforward_gain_permille": accel_gain,
        "accel_feedforward_flags": accel_flags,
        "cached_velocity_transient_offset": 0,
        "cached_velocity_clamped": False,
    }
    if version >= 3:
        decoded["interim_pidin_target_torque"] = _i32(values[15])
        decoded["interim_pid_torque_target_actual"] = values[16]
    else:
        decoded["pid_torque_flux_target"] = values[15]
        decoded["pid_torque_flux_actual"] = values[16]
    if version == 4:
        (
            decoded["interim_foc_iq_id"],
            decoded["interim_foc_iwy_iux"],
            decoded["interim_adc_i1_i0"],
        ) = struct.unpack_from("<III", payload, 84)
    if version >= 6:
        decoded["cached_velocity_transient_offset"] = struct.unpack_from("<i", payload, 84)[0]
    if version >= PROTOCOL_VERSION_CRITICAL_FEEDFORWARD_CLAMP_FLAG:
        decoded["cached_velocity_clamped"] = bool(payload[83] & 0x01)
    return decoded


def _decode_current_path(payload: bytes) -> dict[str, Any]:
    _require(payload, 16, "current-path")
    sample_flags, _r0, _r1, _r2, foc_iq_id, foc_iwy_iux, adc_i1_i0 = struct.unpack_from(
        "<BBBBIII", payload, 0
    )
    return {
        "sample_flags": sample_flags,
        "interim_foc_iq_id": foc_iq_id,
        "interim_foc_iwy_iux": foc_iwy_iux,
        "interim_adc_i1_i0": adc_i1_i0,
    }


def _decode_control_detail(payload: bytes) -> dict[str, Any]:
    _require(payload, 28, "control-detail")
    fields = struct.unpack_from("<IIiiIII", payload, 0)
    names = (
        "interim_pidout_target_torque",
        "interim_pidout_target_flux",
        "interim_pidin_target_velocity",
        "interim_pidout_target_velocity",
        "pidout_uq_ud_limits",
        "pid_torque_flux_limits",
        "pid_velocity_limit",
    )
    return dict(zip(names, fields, strict=True))


def _decode_status(version: int, payload: bytes) -> dict[str, Any]:
    _require(payload, 40, "status")
    fields = struct.unpack_from("<IIIIIHHIIII", payload, 0)
    names = (
        "status_flags",
        "status_interrupt_count",
        "clipping_flags",
        "spi_error_count",
        "watchdog_or_step_overrun_count",
        "klipper_rx_queue_depth",
        "usb_trace_queue_high_water",
        "dropped_motion_sample_count",
        "dropped_event_log_count",
        "endpoint_not_ready_count",
        "suppressed_status_change_count",
    )
    decoded = dict(zip(names, fields, strict=True))
    if version >= PROTOCOL_VERSION_STATUS_DEADLINE_PRESSURE:
        _require(payload, 48, "status")
        pressure, max_cycles = struct.unpack_from("<II", payload, 40)
        decoded["trace_deadline_pressure_count"] = pressure
        decoded["max_spi_sample_cycles"] = max_cycles
    return decoded


def _decode_event(payload: bytes) -> dict[str, Any]:
    _require(payload, 24, "event")
    level, subsystem_id, event_id, arg_count = struct.unpack_from("<BBHB", payload, 0)
    args = struct.unpack_from("<iiii", payload, 8)
    decoded_args = list(args[: min(arg_count, 4)])
    decoded = {
        "level": level,
        "level_name": _LEVEL_NAMES.get(level, f"unknown_{level}"),
        "subsystem_id": subsystem_id,
        "subsystem_name": _SUBSYSTEM_NAMES.get(subsystem_id, f"unknown_{subsystem_id}"),
        "event_id": event_id,
        "arg_count": min(arg_count, 4),
        "args": decoded_args,
    }
    if subsystem_id == SUBSYSTEM_COMMISSIONING:
        decoded["event_name"] = _COMMISSIONING_EVENT_NAMES.get(
            event_id, f"commission_unknown_{event_id}"
        )
        if len(decoded_args) >= 2:
            engine_kind = decoded_args[1]
            decoded["engine_kind_name"] = _ENGINE_KIND_NAMES.get(
                engine_kind, f"unknown_{engine_kind}"
            )
    elif subsystem_id == SUBSYSTEM_STEP_TIMER and event_id == EVENT_PHASE_BOUNDARY:
        decoded["event_name"] = "phase_boundary"
        if len(decoded_args) >= 3:
            decoded["phase_boundary_channel"] = decoded_args[0]
            decoded["phase_boundary_old_class_name"] = _PHASE_CLASS_NAMES.get(
                decoded_args[1], f"unknown_{decoded_args[1]}"
            )
            decoded["phase_boundary_new_class_name"] = _PHASE_CLASS_NAMES.get(
                decoded_args[2], f"unknown_{decoded_args[2]}"
            )
    elif subsystem_id == SUBSYSTEM_TMC_CONTROL and event_id == EVENT_SPI_SAMPLE_DURATION:
        decoded["event_name"] = "spi_sample_duration"
        if len(decoded_args) >= 2:
            decoded["spi_sample_cycles"] = decoded_args[0]
            decoded["max_spi_sample_cycles"] = decoded_args[1]
    else:
        decoded["event_name"] = f"unknown_{event_id}"
    return {
        **decoded,
    }


def _read_string(payload: bytes, offset: int) -> tuple[str, int]:
    if offset >= len(payload):
        raise DecodeError("metadata string length missing")
    size = payload[offset]
    offset += 1
    if size > 31:
        raise DecodeError("metadata string exceeds 31 bytes")
    end = offset + size
    if end > len(payload):
        raise DecodeError("metadata string truncated")
    return payload[offset:end].decode("utf-8"), end


CONTROL_STATE_PAYLOAD_LEN = 88


def _decode_control_state(payload: bytes) -> dict[str, Any]:
    _require(payload, CONTROL_STATE_PAYLOAD_LEN, "control state")
    (
        change_sequence,
        applied_tick,
        applied_request,
        encoder_counts_per_rev,
        pwm_frequency_hz,
        velocity_meter,
        velocity_filter_hz,
        torque_filter_hz,
        position_filter_hz,
        flux_filter_hz,
        velocity_p,
        velocity_i,
        position_p,
        position_i,
        torque_p,
        torque_i,
        flux_p,
        flux_i,
        velocity_ff_enable,
        velocity_ff_permille,
        accel_ff_enable,
        accel_ff_gain,
        decel_ff_gain,
    ) = struct.unpack_from("<IQB3xIIB3xHHHHiiiiiiiiBxHBxHH", payload, 0)
    run_current, voltage_limit = struct.unpack_from("<IH", payload, 78)
    return {
        "change_sequence": change_sequence,
        "applied_tick": applied_tick,
        "applied_request": applied_request,
        "applied_request_name": APPLIED_REQUEST_NAMES.get(applied_request, "unknown"),
        "encoder_counts_per_rev": encoder_counts_per_rev,
        "pwm_frequency_hz": pwm_frequency_hz,
        "velocity_meter": velocity_meter,
        "velocity_filter_hz": velocity_filter_hz,
        "torque_filter_hz": torque_filter_hz,
        "position_filter_hz": position_filter_hz,
        "flux_filter_hz": flux_filter_hz,
        "velocity_p": velocity_p,
        "velocity_i": velocity_i,
        "position_p": position_p,
        "position_i": position_i,
        "torque_p": torque_p,
        "torque_i": torque_i,
        "flux_p": flux_p,
        "flux_i": flux_i,
        "velocity_ff_enable": velocity_ff_enable,
        "velocity_ff_permille": velocity_ff_permille,
        "accel_ff_enable": accel_ff_enable,
        "accel_ff_gain": accel_ff_gain,
        "decel_ff_gain": decel_ff_gain,
        "run_current": run_current,
        "voltage_limit": voltage_limit,
    }


def control_state_baseline(
    frames: list[Frame], channel: int, window_start_tick: int, window_end_tick: int
) -> dict[str, Any] | None:
    """Pick the control state in force at the start of a measured window.

    Returns the payload of the last control-state frame for `channel` with
    timestamp before `window_start_tick`, or None when there is none. `frames`
    must be in capture (chronological) order. Raises `IncompleteControlState`
    when any two consecutive control-state frames for the channel, from the
    baseline's predecessor through the first frame after `window_end_tick`
    inclusive, differ in `change_sequence` by anything other than zero or one.
    """
    states = [
        frame
        for frame in frames
        if frame.header.frame_type == FRAME_TYPE_CONTROL_STATE
        and frame.header.source_kind == SOURCE_KIND_CHANNEL
        and frame.header.source_index == channel
    ]
    baseline_index = None
    for index, frame in enumerate(states):
        if frame.header.timestamp_ticks < window_start_tick:
            baseline_index = index
    if baseline_index is None:
        return None
    last_index = len(states) - 1
    for index in range(baseline_index + 1, len(states)):
        if states[index].header.timestamp_ticks > window_end_tick:
            last_index = index
            break
    first_index = max(baseline_index - 1, 0)
    for previous, current in zip(
        states[first_index:last_index], states[first_index + 1 : last_index + 1], strict=True
    ):
        step = current.payload["change_sequence"] - previous.payload["change_sequence"]
        if step < 0 or step > 1:
            raise IncompleteControlState(
                f"control-state sequence steps from {previous.payload['change_sequence']} "
                f"to {current.payload['change_sequence']} on channel {channel}"
            )
    return states[baseline_index].payload


def _decode_metadata(payload: bytes) -> dict[str, Any]:
    _require(payload, 36, "metadata")
    (
        version,
        feature_revision,
        source_count,
        skipped_count,
        clock_freq,
        critical_hz,
        detail_hz,
        status_hz,
        pre_ms,
        skipped_critical,
        skipped_detail,
        skipped_status,
    ) = struct.unpack_from("<BBBBIIIIIIII", payload, 0)
    if version != 1:
        return {"unsupported_metadata_schema_version": version}
    if source_count > 16:
        raise DecodeError("metadata source count exceeds 16")
    offset = 36
    firmware_id, offset = _read_string(payload, offset)
    product, offset = _read_string(payload, offset)
    serial, offset = _read_string(payload, offset)
    sources: list[dict[str, Any]] = []
    for _ in range(source_count):
        if offset + 3 > len(payload):
            raise DecodeError("source label truncated")
        source_kind = payload[offset]
        source_index = payload[offset + 1]
        label_len = payload[offset + 2]
        offset += 3
        if label_len > 31:
            raise DecodeError("source label exceeds 31 bytes")
        end = offset + label_len
        if end > len(payload):
            raise DecodeError("source label bytes truncated")
        sources.append(
            {
                "source_kind": source_kind,
                "source_index": source_index,
                "label": payload[offset:end].decode("utf-8"),
            }
        )
        offset = end
    return {
        "metadata_schema_version": version,
        "feature_revision": feature_revision,
        "source_count": source_count,
        "skipped_sample_counter_count": skipped_count,
        "clock_freq": clock_freq,
        "critical_hz": critical_hz,
        "trace_mode": "dormant" if critical_hz == 0 else "critical",
        "control_detail_hz": detail_hz,
        "status_hz": status_hz,
        "pre_configuration_elapsed_ms": pre_ms,
        "pre_configuration_skipped_critical": skipped_critical,
        "pre_configuration_skipped_control_detail": skipped_detail,
        "pre_configuration_skipped_status": skipped_status,
        "firmware_id": firmware_id,
        "product": product,
        "serial": serial,
        "sources": sources,
    }
