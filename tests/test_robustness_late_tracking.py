import io
import struct

from foci_trace.analyze import analyze_capture, format_analysis
from foci_trace.capture_file import CaptureWriter
from foci_trace.protocol import (
    FRAME_TYPE_VELOCITY_SWEEP_EVIDENCE,
    PROTOCOL_VERSION,
    decode_frame,
)
from foci_trace.robustness_late_tracking import audit_late_tracking

# Copied from the foci-firmware golden test
# `trace_build_emits_one_record_per_filled_cycle_with_the_audit_tuple`: kind 41, run 0x01020304,
# direction 0, slot 0, 3 filled cycles, ppm 6250, delta 161, elapsed 16000 us, start 600000 us,
# target 10_000_000, median 6250.
FIRMWARE_FIRST_RECORD = bytes(
    [
        41,
        0x04, 0x03, 0x02, 0x01,
        0, 0, 3,
        0x6A, 0x18, 0x00, 0x00,
        0xA1, 0x00, 0x00, 0x00,
        0x80, 0x3E, 0x00, 0x00,
        0xC0, 0x27, 0x09, 0x00,
        0x80, 0x96, 0x98, 0x00, 0x00, 0x00, 0x00, 0x00,
        0x6A, 0x18, 0x00, 0x00,
    ]
)  # fmt: skip


def _record(
    *,
    direction: int,
    slot: int,
    filled_cycles: int,
    ppm: int,
    delta: int,
    elapsed_us: int,
    start_us: int,
    target_rate_q: int,
    median_ppm: int,
    run_sequence: int = 0x0102_0304,
) -> bytes:
    """Hand-encode one kind-41 record to the firmware layout (`<BIBBBIiIIqI`, 36 bytes)."""
    return struct.pack(
        "<BIBBBIiIIqI",
        41,
        run_sequence,
        direction,
        slot,
        filled_cycles,
        ppm,
        delta,
        elapsed_us,
        start_us,
        target_rate_q,
        median_ppm,
    )


def _campaign() -> list[bytes]:
    return [
        FIRMWARE_FIRST_RECORD,
        _record(
            direction=0,
            slot=1,
            filled_cycles=3,
            ppm=12_500,
            delta=158,
            elapsed_us=16_000,
            start_us=612_000,
            target_rate_q=10_000_000,
            median_ppm=6_250,
        ),
        _record(
            direction=0,
            slot=3,
            filled_cycles=3,
            ppm=187,
            delta=160,
            elapsed_us=16_003,
            start_us=684_000,
            target_rate_q=10_000_000,
            median_ppm=6_250,
        ),
        _record(
            direction=1,
            slot=2,
            filled_cycles=2,
            ppm=18_750,
            delta=-163,
            elapsed_us=16_000,
            start_us=650_000,
            target_rate_q=-10_000_000,
            median_ppm=9_437,
        ),
        _record(
            direction=1,
            slot=4,
            filled_cycles=2,
            ppm=125,
            delta=-160,
            elapsed_us=16_002,
            start_us=660_000,
            target_rate_q=-10_000_000,
            median_ppm=9_437,
        ),
    ]


def _header(payload: bytes, seq: int, ts: int) -> bytes:
    return struct.pack(
        "<IBBBBHBBIQII",
        0x43525446,
        PROTOCOL_VERSION,
        32,
        FRAME_TYPE_VELOCITY_SWEEP_EVIDENCE,
        0,
        len(payload),
        1,
        0,
        seq,
        ts,
        1234,
        0,
    )


def _decoded(records: list[bytes]) -> list[dict[str, object]]:
    return [
        decode_frame(_header(record, index, 1_000) + record).payload
        for index, record in enumerate(records)
    ]


def test_decoder_round_trips_the_firmware_late_tracking_record() -> None:
    frame = decode_frame(_header(FIRMWARE_FIRST_RECORD, 1, 1_000) + FIRMWARE_FIRST_RECORD)

    assert frame.payload == {
        "record_kind": "robustness_late_tracking",
        "run_sequence": 0x0102_0304,
        "direction": 0,
        "slot": 0,
        "filled_cycles": 3,
        "ppm": 6_250,
        "window_delta_counts": 161,
        "window_elapsed_us": 16_000,
        "window_start_us": 600_000,
        "target_rate_q": 10_000_000,
        "median_ppm": 6_250,
    }

    output = io.BytesIO()
    writer = CaptureWriter(output, start_unix_ns=10, start_mono_ns=20)
    writer.write_device_table(0, 100, "1-50", "FOCI Ouroboros (trace)", "ABC", b"")
    for index, record in enumerate(_campaign()):
        writer.write_firmware_frame(
            0, 1_000 + index, _header(record, index, 1_000 + index) + record
        )

    text = format_analysis(analyze_capture(io.BytesIO(output.getvalue()), steady_after_s=0))

    assert "robustness_late_tracking dev=0 matches_firmware=true" in text.splitlines()


def test_audit_recomputes_ppm_and_medians_from_the_tuples() -> None:
    report = audit_late_tracking(_decoded(_campaign()))

    assert report == {"matches_firmware": True, "mismatches": []}


def test_audit_flags_a_tampered_ppm() -> None:
    records = _decoded(_campaign())
    records[2]["ppm"] = 188

    report = audit_late_tracking(records)

    assert report["matches_firmware"] is False
    assert {(m["direction"], m["slot"], m["field"]) for m in report["mismatches"]} == {
        (0, 3, "ppm")
    }


def test_audit_flags_a_median_that_disagrees() -> None:
    records = _decoded(_campaign())
    for record in records:
        if record["direction"] == 1:
            record["median_ppm"] = 9_438

    report = audit_late_tracking(records)

    assert report["matches_firmware"] is False
    assert [(m["direction"], m["field"], m["recomputed"]) for m in report["mismatches"]] == [
        (1, "median_ppm", 9_437)
    ]
