#!/usr/bin/env python3
"""Generate golden vectors for foci-trace-proto Rust decode tests.

Scans stored capture files, extracts one example of each (protocol_version, frame_type) pair
for critical-family frames (Critical, CurrentPath, ControlDetail), and writes paired .bin/.json
files for Rust integration tests. Also generates synthetic frames for Status, Event, Metadata,
and ControlState types that may not appear in real captures or only in specific protocol
versions.
"""

import argparse
import json
import struct
import sys
from pathlib import Path

# Add parent directory to path for imports
sys.path.insert(0, str(Path(__file__).parent.parent))

from foci_trace.capture_file import RECORD_TYPE_FIRMWARE_FRAME, CaptureReader
from foci_trace.protocol import (
    FRAME_MAGIC,
    FRAME_TYPE_CONTROL_DETAIL,
    FRAME_TYPE_CONTROL_STATE,
    FRAME_TYPE_CRITICAL,
    FRAME_TYPE_CURRENT_PATH,
    FRAME_TYPE_EVENT,
    FRAME_TYPE_METADATA,
    FRAME_TYPE_STATUS,
    HEADER_LEN,
    decode_frame,
)


def build_header(protocol_version: int, frame_type: int, payload_len: int) -> bytes:
    """Build a 32-byte FTRC frame header."""
    return struct.pack(
        "<IBBBBHBBIQII",
        0x43525446,  # FRAME_MAGIC
        protocol_version,
        32,  # header_len
        frame_type,
        0,  # flags
        payload_len,
        0,  # source_kind (board)
        0,  # source_index
        1,  # sequence
        1000,  # timestamp_ticks
        42,  # boot_id
        0,  # reserved
    )


def build_status_payload(protocol_version: int) -> bytes:
    """Build a synthetic status frame payload."""
    # Base fields: 40 bytes
    payload = struct.pack(
        "<IIIIIHHIIII",
        0x0F,  # status_flags
        12345,  # status_interrupt_count
        0x03,  # clipping_flags
        10,  # spi_error_count
        2,  # watchdog_or_step_overrun_count
        5,  # klipper_rx_queue_depth
        20,  # usb_trace_queue_high_water
        1,  # dropped_motion_sample_count
        0,  # dropped_event_log_count
        3,  # endpoint_not_ready_count
        0,  # suppressed_status_change_count
    )
    # Version 22+ adds deadline pressure and max cycles: +8 bytes
    if protocol_version >= 22:
        payload += struct.pack(
            "<II",
            7,  # trace_deadline_pressure_count
            1500,  # max_spi_sample_cycles
        )
    return payload


def build_event_payload() -> bytes:
    """Build a synthetic event frame payload (phase boundary event)."""
    # Event: 24 bytes
    return struct.pack(
        "<BBHB3xiiii",
        1,  # level (info)
        0,  # subsystem_id (step_timer)
        1,  # event_id (phase_boundary)
        3,  # arg_count
        0,  # arg0: channel
        1,  # arg1: old_phase_class (cruise)
        2,  # arg2: new_phase_class (decel)
        0,  # arg3: unused
    )


def push_string(payload: list[int], s: str) -> None:
    """Append a length-prefixed string to the payload."""
    if len(s) > 31:
        raise ValueError(f"string too long: {len(s)}")
    payload.append(len(s))
    payload.extend(s.encode("utf-8"))


def build_metadata_payload() -> bytes:
    """Build a synthetic metadata frame payload."""
    # Fixed header: 36 bytes
    payload = bytearray(
        struct.pack(
            "<BBBBIIIIIIII",
            1,  # metadata_schema_version
            0,  # feature_revision
            2,  # source_count
            0,  # skipped_sample_counter_count
            168_000_000,  # clock_freq
            1000,  # critical_hz
            100,  # control_detail_hz
            10,  # status_hz
            0,  # pre_configuration_elapsed_ms
            0,  # pre_configuration_skipped_critical
            0,  # pre_configuration_skipped_control_detail
            0,  # pre_configuration_skipped_status
        )
    )
    # Strings
    push_string(payload, "v2.5")
    push_string(payload, "FOCI Test")
    push_string(payload, "abc123")
    # Sources
    for idx, label in enumerate(["ch0", "ch1"]):
        payload.extend([1, idx, len(label)])  # source_kind=channel, source_index, label_len
        payload.extend(label.encode("utf-8"))
    return bytes(payload)


def build_control_state_payload() -> bytes:
    """Build a synthetic control-state frame payload (88 bytes)."""
    payload = struct.pack(
        "<IQB3xIIB3xHHHH",
        9,  # change_sequence
        123_456,  # applied_tick
        1,  # applied_request (outer_gains)
        4000,  # encoder_counts_per_rev
        50_000,  # pwm_frequency_hz
        2,  # velocity_meter
        11,  # velocity_filter_hz
        22,  # torque_filter_hz
        33,  # position_filter_hz
        44,  # flux_filter_hz
    )
    # PID gains: 8 i32 values
    for gain in [841, 256, 141, 0, 1200, 300, 1200, 300]:
        payload += struct.pack("<i", gain)
    # Feedforward settings
    payload += struct.pack(
        "<BxHBxHH",
        1,  # velocity_ff_enable
        1000,  # velocity_ff_permille
        1,  # accel_ff_enable
        77,  # accel_ff_gain
        88,  # decel_ff_gain
    )
    # Current and voltage limits
    payload += struct.pack(
        "<IH",
        1500,  # run_current
        0x5A81,  # voltage_limit
    )
    # Pad to 88 bytes
    payload += bytes(88 - len(payload))
    return payload


def generate_synthetic_frames(output_dir: Path) -> dict[tuple[int, int], tuple[bytes, dict]]:
    """Generate synthetic frames for Status, Event, Metadata, and ControlState.

    Returns the same (version, frame_type) -> (raw_bytes, payload_dict) mapping as the corpus
    scanner.
    """
    synthetic = {}

    # Status: v22 (with deadline pressure), v23, v25
    for version in [22, 23, 25]:
        payload = build_status_payload(version)
        header = build_header(version, FRAME_TYPE_STATUS, len(payload))
        raw = header + payload
        frame = decode_frame(raw)
        synthetic[(version, FRAME_TYPE_STATUS)] = (raw, frame.payload)
        print(f"  Generated synthetic status_v{version}")

    # Event: v22, v23 (phase boundary event handling changed), v25
    for version in [22, 23, 25]:
        payload = build_event_payload()
        header = build_header(version, FRAME_TYPE_EVENT, len(payload))
        raw = header + payload
        frame = decode_frame(raw)
        synthetic[(version, FRAME_TYPE_EVENT)] = (raw, frame.payload)
        print(f"  Generated synthetic event_v{version}")

    # Metadata: v22, v23, v25
    for version in [22, 23, 25]:
        payload = build_metadata_payload()
        header = build_header(version, FRAME_TYPE_METADATA, len(payload))
        raw = header + payload
        frame = decode_frame(raw)
        synthetic[(version, FRAME_TYPE_METADATA)] = (raw, frame.payload)
        print(f"  Generated synthetic metadata_v{version}")

    # ControlState: v25 only (introduced at protocol v25)
    payload = build_control_state_payload()
    header = build_header(25, FRAME_TYPE_CONTROL_STATE, len(payload))
    raw = header + payload
    frame = decode_frame(raw)
    synthetic[(25, FRAME_TYPE_CONTROL_STATE)] = (raw, frame.payload)
    print("  Generated synthetic control_state_v25")

    return synthetic


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument(
        "capture_dir",
        type=Path,
        help="Root directory of stored captures (docs/artifacts/trace-captures)",
    )
    parser.add_argument(
        "output_dir",
        type=Path,
        help="Output directory for golden vectors (foci-trace-proto/tests/golden)",
    )
    args = parser.parse_args()

    # Map (protocol_version, frame_type) -> (raw_bytes, decoded_dict)
    seen: dict[tuple[int, int], tuple[bytes, dict]] = {}
    critical_family_types = {
        FRAME_TYPE_CRITICAL: "critical",
        FRAME_TYPE_CURRENT_PATH: "current_path",
        FRAME_TYPE_CONTROL_DETAIL: "control_detail",
    }
    all_frame_types = {
        FRAME_TYPE_CRITICAL: "critical",
        FRAME_TYPE_CURRENT_PATH: "current_path",
        FRAME_TYPE_CONTROL_DETAIL: "control_detail",
        FRAME_TYPE_STATUS: "status",
        FRAME_TYPE_EVENT: "event",
        FRAME_TYPE_METADATA: "metadata",
        FRAME_TYPE_CONTROL_STATE: "control_state",
    }

    # Scan all .bin files recursively
    capture_files = list(args.capture_dir.rglob("*.bin"))
    print(f"Scanning {len(capture_files)} capture files...")

    # We need at most 3 types * ~25 versions = ~75 vectors, so stop early
    max_vectors = 100

    for capture_path in sorted(capture_files):
        if len(seen) >= max_vectors:
            break

        try:
            with open(capture_path, "rb") as f:
                reader = CaptureReader(f)
                frames_checked = 0
                for record in reader.records():
                    if record.record_type != RECORD_TYPE_FIRMWARE_FRAME:
                        continue
                    
                    frames_checked += 1
                    # Sample only every 100th frame for speed
                    if frames_checked % 100 != 0:
                        continue
                    
                    # Decode frame to get header info
                    try:
                        frame = decode_frame(record.payload)
                    except Exception:
                        continue

                    # Accept all frame types now
                    if frame.header.frame_type not in all_frame_types:
                        continue

                    key = (frame.header.protocol_version, frame.header.frame_type)
                    if key not in seen:
                        seen[key] = (record.payload, frame.payload)
                        type_name = all_frame_types[frame.header.frame_type]
                        print(
                            f"  Found {type_name} v{frame.header.protocol_version} "
                            f"in {capture_path.name}"
                        )
        except Exception as e:
            print(f"  Warning: failed to read {capture_path.name}: {e}")
            continue

    # Generate synthetic frames for types unlikely to appear in corpus
    print("\nGenerating synthetic frames...")
    synthetic = generate_synthetic_frames(args.output_dir)
    # Merge synthetic into seen, preferring real frames
    for key, value in synthetic.items():
        if key not in seen:
            seen[key] = value

    # Write golden vectors
    args.output_dir.mkdir(parents=True, exist_ok=True)
    total_size = 0

    for (version, frame_type), (raw_bytes, payload) in sorted(seen.items()):
        type_name = all_frame_types[frame_type]
        base_name = f"{type_name}_v{version}"
        
        # Write raw frame bytes
        bin_path = args.output_dir / f"{base_name}.bin"
        bin_path.write_bytes(raw_bytes)
        total_size += len(raw_bytes)

        # Re-decode to get header for JSON
        frame = decode_frame(raw_bytes)
        expected = {
            "header": {
                "protocol_version": frame.header.protocol_version,
                "header_len": frame.header.header_len,
                "frame_type": frame.header.frame_type,
                "flags": frame.header.flags,
                "payload_len": frame.header.payload_len,
                "source_kind": frame.header.source_kind,
                "source_index": frame.header.source_index,
                "sequence": frame.header.sequence,
                "timestamp_ticks": frame.header.timestamp_ticks,
                "boot_id": frame.header.boot_id,
            },
            "payload": payload,
        }
        
        json_path = args.output_dir / f"{base_name}.json"
        json_path.write_text(json.dumps(expected, indent=2) + "\n")
        total_size += json_path.stat().st_size

        print(f"Wrote {base_name}.{{bin,json}}")

    print(f"\nTotal: {len(seen)} golden vectors, {total_size} bytes")
    if total_size > 200_000:
        print(f"WARNING: Total size {total_size} exceeds 200 KB limit")
        sys.exit(1)


if __name__ == "__main__":
    main()
