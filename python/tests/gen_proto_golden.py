#!/usr/bin/env python3
"""Generate golden vectors for foci-trace-proto Rust decode tests.

Scans stored capture files, extracts one example of each (protocol_version, frame_type) pair
for critical-family frames (Critical, CurrentPath, ControlDetail), and writes paired .bin/.json
files for Rust integration tests.
"""

import argparse
import json
import sys
from pathlib import Path

# Add parent directory to path for imports
sys.path.insert(0, str(Path(__file__).parent.parent))

from foci_trace.capture_file import RECORD_TYPE_FIRMWARE_FRAME, CaptureReader
from foci_trace.protocol import (
    FRAME_TYPE_CONTROL_DETAIL,
    FRAME_TYPE_CRITICAL,
    FRAME_TYPE_CURRENT_PATH,
    decode_frame,
)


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

                    # Only critical family types
                    if frame.header.frame_type not in critical_family_types:
                        continue

                    key = (frame.header.protocol_version, frame.header.frame_type)
                    if key not in seen:
                        seen[key] = (record.payload, frame.payload)
                        type_name = critical_family_types[frame.header.frame_type]
                        print(
                            f"  Found {type_name} v{frame.header.protocol_version} "
                            f"in {capture_path.name}"
                        )
        except Exception as e:
            print(f"  Warning: failed to read {capture_path.name}: {e}")
            continue

    # Write golden vectors
    args.output_dir.mkdir(parents=True, exist_ok=True)
    total_size = 0

    for (version, frame_type), (raw_bytes, payload) in sorted(seen.items()):
        type_name = critical_family_types[frame_type]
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
