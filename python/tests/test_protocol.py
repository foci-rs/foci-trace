import struct

import pytest

from foci_trace.protocol import (
    COMMISSION_STATUS_NAMES,
    FRAME_TYPE_CONTROL_DETAIL,
    FRAME_TYPE_CONTROL_STATE,
    FRAME_TYPE_CRITICAL,
    FRAME_TYPE_CURRENT_PATH,
    FRAME_TYPE_EVENT,
    FRAME_TYPE_METADATA,
    PHASE_NAMES,
    PROTOCOL_VERSION,
    SUPPORTED_PROTOCOL_VERSIONS,
    DecodeError,
    FrameAssembler,
    IncompleteControlState,
    _decode_payload,
    control_state_baseline,
    decode_frame,
)


def _header(
    frame_type: int, payload: bytes, seq: int = 1, version: int = PROTOCOL_VERSION
) -> bytes:
    return struct.pack(
        "<IBBBBHBBI Q I I".replace(" ", ""),
        0x43525446,
        version,
        32,
        frame_type,
        0,
        len(payload),
        1,
        0,
        seq,
        123,
        456,
        0,
    )


def _metadata_source(kind: int, index: int, label: str) -> bytes:
    label_bytes = label.encode("ascii")
    return bytes([kind, index, len(label_bytes)]) + label_bytes


def test_decode_critical_offsets() -> None:
    payload = bytearray(88)
    payload[0:4] = struct.pack("<i", -1)
    payload[28] = 0x81
    payload[29] = 0x02
    payload[30:32] = struct.pack("<H", 9)
    payload[40:48] = struct.pack("<Q", 12)
    payload[48:56] = struct.pack("<Q", 13)
    payload[76:80] = struct.pack("<i", -19)
    payload[80:82] = struct.pack("<H", 2000)
    payload[82] = 0x03

    frame = decode_frame(_header(FRAME_TYPE_CRITICAL, payload) + payload)

    assert frame.header.frame_type == FRAME_TYPE_CRITICAL
    assert frame.payload["step_position"] == -1
    assert frame.payload["enable_and_direction"] == 0x81
    assert frame.payload["timer_queue_depth"] == 9
    assert frame.payload["last_served_step_tick"] == 12
    assert frame.payload["last_klipper_command_service_tick"] == 13
    assert frame.payload["cached_accel_torque_offset"] == -19
    assert frame.payload["accel_feedforward_gain_permille"] == 2000
    assert frame.payload["accel_feedforward_flags"] == 0x03
    assert frame.payload["cached_velocity_transient_offset"] == 0
    assert "interim_foc_iq_id" not in frame.payload


def test_decode_v3_critical_current_tracking_fields() -> None:
    payload = bytearray(84)
    payload[60:64] = struct.pack("<i", -1234)
    payload[64:68] = struct.pack("<I", 0x0ABC_FEDC)

    frame = decode_frame(_header(FRAME_TYPE_CRITICAL, payload, version=3) + payload)

    assert frame.payload["interim_pidin_target_torque"] == -1234
    assert frame.payload["interim_pid_torque_target_actual"] == 0x0ABC_FEDC
    assert "pid_torque_flux_target" not in frame.payload


def test_decode_v4_critical_current_signal_path_fields() -> None:
    payload = bytearray(96)
    payload[60:64] = struct.pack("<i", -1234)
    payload[64:68] = struct.pack("<I", 0x0ABC_FEDC)
    payload[84:88] = struct.pack("<I", 0x1122_3344)
    payload[88:92] = struct.pack("<I", 0x5566_7788)
    payload[92:96] = struct.pack("<I", 0x99AA_BBCC)

    frame = decode_frame(_header(FRAME_TYPE_CRITICAL, payload, version=4) + payload)

    assert frame.payload["interim_pidin_target_torque"] == -1234
    assert frame.payload["interim_pid_torque_target_actual"] == 0x0ABC_FEDC
    assert frame.payload["interim_foc_iq_id"] == 0x1122_3344
    assert frame.payload["interim_foc_iwy_iux"] == 0x5566_7788
    assert frame.payload["interim_adc_i1_i0"] == 0x99AA_BBCC


def test_decode_v23_critical_reserved_slot_from_archived_capture() -> None:
    payload = bytearray(88)
    payload[84:88] = struct.pack("<i", -321)

    frame = decode_frame(_header(FRAME_TYPE_CRITICAL, payload, version=23) + payload)

    assert frame.payload["cached_velocity_transient_offset"] == -321


def test_decode_v20_critical_velocity_clamp_flag_engaged() -> None:
    payload = bytearray(88)
    payload[83] = 0x01

    frame = decode_frame(_header(FRAME_TYPE_CRITICAL, payload, version=20) + payload)

    assert frame.payload["cached_velocity_clamped"] is True


def test_decode_v20_critical_velocity_clamp_flag_not_engaged() -> None:
    payload = bytearray(88)

    frame = decode_frame(_header(FRAME_TYPE_CRITICAL, payload, version=20) + payload)

    assert frame.payload["cached_velocity_clamped"] is False


def test_decode_v6_critical_ignores_the_clamp_flag_byte_before_version_20() -> None:
    payload = bytearray(88)
    payload[83] = 0x01

    frame = decode_frame(_header(FRAME_TYPE_CRITICAL, payload, version=6) + payload)

    assert frame.payload["cached_velocity_clamped"] is False


def test_decode_control_detail_velocity_targets_as_signed_values() -> None:
    payload = struct.pack(
        "<IIiiIII",
        0xFFFF_FFFF,
        0x8000_0000,
        -1234,
        -5678,
        0xFFFF_FFFE,
        0x8000_0001,
        0xFFFF_FFFD,
    )

    frame = decode_frame(_header(FRAME_TYPE_CONTROL_DETAIL, payload) + payload)

    assert frame.payload == {
        "interim_pidout_target_torque": 0xFFFF_FFFF,
        "interim_pidout_target_flux": 0x8000_0000,
        "interim_pidin_target_velocity": -1234,
        "interim_pidout_target_velocity": -5678,
        "pidout_uq_ud_limits": 0xFFFF_FFFE,
        "pid_torque_flux_limits": 0x8000_0001,
        "pid_velocity_limit": 0xFFFF_FFFD,
    }


def test_decode_v5_current_path_fields() -> None:
    payload = bytearray(16)
    payload[0] = 0x02
    payload[4:8] = struct.pack("<I", 0x1122_3344)
    payload[8:12] = struct.pack("<I", 0x5566_7788)
    payload[12:16] = struct.pack("<I", 0x99AA_BBCC)

    frame = decode_frame(_header(FRAME_TYPE_CURRENT_PATH, payload, version=5) + payload)

    assert frame.payload["sample_flags"] == 0x02
    assert frame.payload["interim_foc_iq_id"] == 0x1122_3344
    assert frame.payload["interim_foc_iwy_iux"] == 0x5566_7788
    assert frame.payload["interim_adc_i1_i0"] == 0x99AA_BBCC


def test_decode_frame_rejects_a_version_beyond_the_supported_range() -> None:
    payload = bytes(88)
    with pytest.raises(DecodeError, match="unsupported protocol version 26"):
        decode_frame(_header(FRAME_TYPE_CRITICAL, payload, version=26) + payload)


def test_decode_v2_critical_keeps_legacy_torque_fields() -> None:
    payload = bytearray(84)
    payload[60:64] = struct.pack("<I", 0x1122_3344)
    payload[64:68] = struct.pack("<I", 0x5566_7788)

    frame = decode_frame(_header(FRAME_TYPE_CRITICAL, payload, version=2) + payload)

    assert frame.payload["pid_torque_flux_target"] == 0x1122_3344
    assert frame.payload["pid_torque_flux_actual"] == 0x5566_7788


def test_decode_v1_critical_treats_accel_feedforward_fields_as_zero() -> None:
    payload = bytearray(84)
    payload[0:4] = struct.pack("<i", 5)
    payload[76:84] = b"\xaa" * 8

    frame = decode_frame(_header(FRAME_TYPE_CRITICAL, payload, version=1) + payload)

    assert frame.payload["step_position"] == 5
    assert frame.payload["cached_accel_torque_offset"] == 0
    assert frame.payload["accel_feedforward_gain_permille"] == 0
    assert frame.payload["accel_feedforward_flags"] == 0


def test_decode_metadata_strings_and_labels() -> None:
    sources = b"".join(
        [
            _metadata_source(0, 255, "board"),
            _metadata_source(2, 255, "usb"),
            _metadata_source(3, 255, "klipper"),
            _metadata_source(1, 0, "channel0"),
            _metadata_source(1, 1, "channel1"),
        ]
    )
    fixed = struct.pack(
        "<BBBBIIIIIIII",
        1,
        1,
        5,
        3,
        84_000_000,
        1000,
        500,
        10,
        7,
        7000,
        3500,
        70,
    )
    strings = b"\x08fw 1.2.3\x18FOCI OpenFFBoard (trace)\x08ABCDEF12"
    payload = fixed + strings + sources
    frame = decode_frame(_header(FRAME_TYPE_METADATA, payload) + payload)

    assert frame.payload["metadata_schema_version"] == 1
    assert frame.payload["source_count"] == 5
    assert frame.payload["firmware_id"] == "fw 1.2.3"
    assert frame.payload["product"] == "FOCI OpenFFBoard (trace)"
    assert frame.payload["sources"] == [
        {"source_kind": 0, "source_index": 255, "label": "board"},
        {"source_kind": 2, "source_index": 255, "label": "usb"},
        {"source_kind": 3, "source_index": 255, "label": "klipper"},
        {"source_kind": 1, "source_index": 0, "label": "channel0"},
        {"source_kind": 1, "source_index": 1, "label": "channel1"},
    ]


def test_decode_commissioning_event_names() -> None:
    payload = struct.pack("<BBHBxxxiiii", 1, 7, 101, 4, 0, 1, 17, 3)

    frame = decode_frame(_header(FRAME_TYPE_EVENT, payload) + payload)

    assert frame.payload["subsystem_name"] == "commissioning"
    assert frame.payload["event_name"] == "commission_phase_start"
    assert frame.payload["level_name"] == "info"
    assert frame.payload["engine_kind_name"] == "commission"
    assert frame.payload["args"] == [0, 1, 17, 3]


def test_decode_phase_boundary_event() -> None:
    payload = struct.pack("<BBHBxxxiiii", 1, 2, 12, 3, 1, 0, 2, 0)

    frame = decode_frame(_header(FRAME_TYPE_EVENT, payload) + payload)

    assert frame.payload["subsystem_name"] == "step_timer"
    assert frame.payload["event_name"] == "phase_boundary"
    assert frame.payload["args"] == [1, 0, 2]
    assert frame.payload["phase_boundary_channel"] == 1
    assert frame.payload["phase_boundary_old_class_name"] == "accel"
    assert frame.payload["phase_boundary_new_class_name"] == "decel"


def test_decode_spi_sample_duration_event() -> None:
    payload = struct.pack("<BBHBxxxiiii", 1, 1, 11, 2, 840, 1_210, 0, 0)

    frame = decode_frame(_header(FRAME_TYPE_EVENT, payload) + payload)

    assert frame.payload["subsystem_name"] == "tmc_control"
    assert frame.payload["event_name"] == "spi_sample_duration"
    assert frame.payload["spi_sample_cycles"] == 840
    assert frame.payload["max_spi_sample_cycles"] == 1_210


def test_decode_names_every_trace_subsystem_including_retired_and_previously_unnamed() -> None:
    expected = {
        1: "tmc_control",
        2: "step_timer",
        3: "usb_trace",
        4: "klipper",
        5: "homing_endstop",
        6: "safety_shutdown",
        7: "commissioning",
    }
    for subsystem_id, name in expected.items():
        payload = struct.pack("<BBHBxxxiiii", 1, subsystem_id, 9999, 0, 0, 0, 0, 0)

        frame = decode_frame(_header(FRAME_TYPE_EVENT, payload) + payload)

        assert frame.payload["subsystem_name"] == name


def test_decode_names_every_level_and_keeps_unknown_codes_readable() -> None:
    for level, name in ((1, "info"), (2, "warn"), (3, "error"), (9, "unknown_9")):
        payload = struct.pack("<BBHBxxxiiii", level, 1, 9999, 0, 0, 0, 0, 0)

        frame = decode_frame(_header(FRAME_TYPE_EVENT, payload) + payload)

        assert frame.payload["level_name"] == name


def test_decode_marks_an_unassigned_subsystem_unknown() -> None:
    payload = struct.pack("<BBHBxxxiiii", 1, 8, 9999, 0, 0, 0, 0, 0)

    frame = decode_frame(_header(FRAME_TYPE_EVENT, payload) + payload)

    assert frame.payload["subsystem_name"] == "unknown_8"


def test_phase_boundary_constants_match_the_firmware_trace_events_table() -> None:
    from foci_trace.protocol import EVENT_PHASE_BOUNDARY, SUBSYSTEM_STEP_TIMER

    assert SUBSYSTEM_STEP_TIMER == 2
    assert EVENT_PHASE_BOUNDARY == 12


def test_protocol_25_is_current_and_24_is_still_supported() -> None:
    assert PROTOCOL_VERSION == 25
    assert 25 in SUPPORTED_PROTOCOL_VERSIONS
    assert 24 in SUPPORTED_PROTOCOL_VERSIONS
    assert 1 in SUPPORTED_PROTOCOL_VERSIONS

    payload = struct.pack("<BBHBxxxiiii", 1, 7, 101, 4, 0, 1, 17, 3)
    frame = decode_frame(_header(FRAME_TYPE_EVENT, payload, version=22) + payload)
    assert frame.payload["event_name"] == "commission_phase_start"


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


def test_rejects_bad_magic() -> None:
    with pytest.raises(DecodeError, match="bad magic"):
        decode_frame(b"BAD!" + b"\x00" * 40)


def test_assembler_reconstructs_frame_from_usb_packets() -> None:
    payload = bytes(range(84))
    frame = _header(FRAME_TYPE_CRITICAL, payload) + payload
    assembler = FrameAssembler()

    assert assembler.feed(frame[:64]) == []
    assert assembler.feed(frame[64:]) == [frame]


def test_decode_v22_status_appends_sampler_budget_fields() -> None:
    from foci_trace import protocol

    payload = struct.pack("<IIIIIHHIIII", 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11)
    payload += struct.pack("<II", 12, 13)

    decoded = protocol._decode_status(22, payload)

    assert decoded["endpoint_not_ready_count"] == 10
    assert decoded["trace_deadline_pressure_count"] == 12
    assert decoded["max_spi_sample_cycles"] == 13


def test_decode_v21_status_is_unchanged() -> None:
    from foci_trace import protocol

    payload = struct.pack("<IIIIIHHIIII", 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11)

    decoded = protocol._decode_status(21, payload)

    assert "trace_deadline_pressure_count" not in decoded
    assert decoded["suppressed_status_change_count"] == 11


def test_decode_v22_critical_position_error_is_the_chip_read_verbatim() -> None:
    payload = bytearray(88)
    payload[8:12] = struct.pack("<i", -1234)

    frame = decode_frame(_header(FRAME_TYPE_CRITICAL, bytes(payload), version=22) + bytes(payload))

    assert frame.payload["position_error"] == -1234


def test_decode_v21_critical_position_error_is_unchanged() -> None:
    payload = bytearray(88)
    payload[8:12] = struct.pack("<i", 4321)

    frame = decode_frame(_header(FRAME_TYPE_CRITICAL, bytes(payload), version=21) + bytes(payload))

    assert frame.payload["position_error"] == 4321


def _control_state_payload(seq: int) -> bytes:
    payload = struct.pack(
        "<IQB3xIIB3xHHHHiiiiiiiiBxHBxHH",
        seq,
        0x1_0000_0002,
        4,
        4000,
        50_000,
        0,
        300,
        0,
        0,
        0,
        841,
        412,
        141,
        0,
        500,
        256,
        500,
        256,
        1,
        1300,
        0,
        0,
        0,
    )
    return payload + struct.pack("<IH", 1200, 0x5A81) + b"\x00" * 4


def _control_state_frame(channel: int, seq: int, ts: int):
    payload = _control_state_payload(seq)
    header = struct.pack(
        "<IBBBBHBBIQII",
        0x43525446,
        PROTOCOL_VERSION,
        32,
        FRAME_TYPE_CONTROL_STATE,
        0,
        len(payload),
        1,
        channel,
        seq,
        ts,
        456,
        0,
    )
    return decode_frame(header + payload)


def test_decode_control_state_matches_the_wire_table() -> None:
    payload = _control_state_payload(7)
    assert len(payload) == 88
    assert struct.unpack_from("<H", payload, 70)[0] == 1300
    assert struct.unpack_from("<I", payload, 78)[0] == 1200

    decoded = _decode_payload(25, FRAME_TYPE_CONTROL_STATE, payload)

    assert decoded["change_sequence"] == 7
    assert decoded["applied_tick"] == 0x1_0000_0002
    assert decoded["applied_request"] == 4
    assert decoded["applied_request_name"] == "torque_filter"
    assert decoded["encoder_counts_per_rev"] == 4000
    assert decoded["velocity_filter_hz"] == 300
    assert decoded["velocity_p"] == 841
    assert decoded["velocity_ff_permille"] == 1300
    assert decoded["run_current"] == 1200
    assert decoded["voltage_limit"] == 0x5A81


@pytest.mark.parametrize(("critical_hz", "mode"), ((0, "dormant"), (1000, "critical")))
def test_metadata_critical_hz_maps_to_trace_mode(critical_hz: int, mode: str) -> None:
    fixed = struct.pack("<BBBBIIIIIIII", 1, 1, 1, 0, 84_000_000, critical_hz, 500, 10, 7, 0, 0, 0)
    payload = fixed + b"\x02fw\x01p\x01s" + _metadata_source(0, 255, "board")

    frame = decode_frame(_header(FRAME_TYPE_METADATA, payload) + payload)

    assert frame.payload["trace_mode"] == mode


def test_control_state_baseline_returns_the_last_frame_before_the_window() -> None:
    frames = [
        _control_state_frame(channel=0, seq=1, ts=100),
        _control_state_frame(0, 2, 200),
        _control_state_frame(1, 1, 150),
        _control_state_frame(0, 3, 900),
    ]

    base = control_state_baseline(frames, channel=0, window_start_tick=500, window_end_tick=800)

    assert base["change_sequence"] == 2


def test_control_state_baseline_rejects_a_sequence_jump_across_the_window() -> None:
    frames = [_control_state_frame(0, 2, 200), _control_state_frame(0, 4, 900)]

    with pytest.raises(IncompleteControlState):
        control_state_baseline(frames, 0, 500, 800)


def test_control_state_baseline_rejects_a_jump_inside_the_window() -> None:
    frames = [
        _control_state_frame(0, 2, 200),
        _control_state_frame(0, 3, 600),
        _control_state_frame(0, 5, 700),
        _control_state_frame(0, 6, 900),
    ]

    with pytest.raises(IncompleteControlState):
        control_state_baseline(frames, 0, 500, 800)


def test_control_state_baseline_accepts_consecutive_frames_through_the_window() -> None:
    frames = [
        _control_state_frame(0, 2, 200),
        _control_state_frame(0, 3, 600),
        _control_state_frame(0, 4, 900),
    ]

    assert control_state_baseline(frames, 0, 500, 800)["change_sequence"] == 2


def test_control_state_baseline_rejects_a_jump_into_the_baseline_frame() -> None:
    frames = [_control_state_frame(0, 1, 100), _control_state_frame(0, 3, 200)]

    with pytest.raises(IncompleteControlState):
        control_state_baseline(frames, 0, 500, 800)


def test_control_state_baseline_rejects_a_sequence_reset_across_the_window() -> None:
    frames = [_control_state_frame(0, 5, 200), _control_state_frame(0, 1, 900)]

    with pytest.raises(IncompleteControlState):
        control_state_baseline(frames, 0, 500, 800)


def test_control_state_baseline_accepts_repeated_snapshot_sequences() -> None:
    frames = [
        _control_state_frame(0, 2, 200),
        _control_state_frame(0, 2, 400),
        _control_state_frame(0, 2, 600),
        _control_state_frame(0, 3, 900),
    ]

    base = control_state_baseline(frames, 0, 500, 800)

    assert base["change_sequence"] == 2


def test_control_state_baseline_is_none_without_a_frame() -> None:
    assert control_state_baseline([], 0, 500, 800) is None


def test_retired_frame_type_decodes_as_raw_payload() -> None:
    payload = bytes(range(16))

    frame = decode_frame(_header(9, payload) + payload)

    assert frame.header.frame_type == 9
    assert frame.payload == {"raw": payload}


def test_commission_status_names_keep_the_status_overlay_and_name_every_error_code() -> None:
    """Codes 0-2 are the run statuses; every other code, retired ones included, is an error name."""
    assert COMMISSION_STATUS_NAMES[0] == "accepted"
    assert COMMISSION_STATUS_NAMES[1] == "accepted_with_warnings"
    assert COMMISSION_STATUS_NAMES[2] == "inner_only"
    assert COMMISSION_STATUS_NAMES[3] == "spi"
    assert COMMISSION_STATUS_NAMES[8] == "electrical_id_failed"
    assert COMMISSION_STATUS_NAMES[17] == "safety_envelope_violation"
    assert COMMISSION_STATUS_NAMES[74] == "cancelled"
    assert COMMISSION_STATUS_NAMES[124] == "discovery_current_guard_status"
    assert 41 not in COMMISSION_STATUS_NAMES
