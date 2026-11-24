#!/usr/bin/env python3
"""Cut a contiguous window out of an FTRF capture for a committed fixture slice.

Usage:
    cut_capture.py CAPTURE OUT.cap --window A:B [--window C:D ...] [--keep-tail]

The slice keeps the file header, every device table record, and the contiguous runs of firmware
records whose host receive time lies in each ``[A, B]`` window, in seconds after the first firmware
record. Sequence numbers stay contiguous inside a window; a second window leaves one sequence gap at
the junction, which is only wanted when one slice has to show outcomes from two distant parts of a
huge capture (the truncated-tail slice).
``--keep-tail`` appends the original file's partial final record, which keeps a truncated tail.
The slice must contain a metadata frame; the script refuses a window without one.

Throwaway tooling: removed together with the Python analyzer.
"""

from __future__ import annotations

import argparse
import struct
from pathlib import Path

FILE_HEADER_LEN = 32
RECORD_HEADER_LEN = 32
RECORD_MAGIC = 0x52525446
RECORD_TYPE_DEVICE_TABLE = 1
FRAME_TYPE_METADATA = 5


def records(data: bytes):
    """Yield ``(start, end, record_type, host_ns, frame_type)`` for each whole record."""
    pos = FILE_HEADER_LEN
    while pos + RECORD_HEADER_LEN <= len(data):
        magic, _ver, record_type, header_len, _dev, _res, host_ns, payload_len, _ = (
            struct.unpack_from("<IBBHHHQIQ", data, pos)
        )
        if magic != RECORD_MAGIC or header_len != RECORD_HEADER_LEN:
            raise SystemExit(f"bad record at {pos}")
        end = pos + header_len + payload_len
        if end > len(data):
            return
        frame_type = None
        if record_type != RECORD_TYPE_DEVICE_TABLE and payload_len >= 8:
            frame_type = data[pos + header_len + 6]
        yield pos, end, record_type, host_ns, frame_type
        pos = end


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    parser.add_argument("capture", type=Path)
    parser.add_argument("out", type=Path)
    parser.add_argument("--window", action="append", required=True, metavar="A:B")
    parser.add_argument("--keep-tail", action="store_true")
    args = parser.parse_args()

    data = args.capture.read_bytes()
    parsed = list(records(data))
    firmware = [r for r in parsed if r[2] != RECORD_TYPE_DEVICE_TABLE]
    origin_ns = firmware[0][3]
    chunks = [data[:FILE_HEADER_LEN]]
    chunks += [data[r[0] : r[1]] for r in parsed if r[2] == RECORD_TYPE_DEVICE_TABLE]
    windows = [tuple(float(part) for part in text.split(":")) for text in args.window]
    kept = [r for r in firmware if any(lo <= (r[3] - origin_ns) / 1e9 <= hi for lo, hi in windows)]
    if not any(r[4] == FRAME_TYPE_METADATA for r in kept):
        raise SystemExit("window has no metadata frame")
    chunks += [data[r[0] : r[1]] for r in kept]
    end_of_whole_records = parsed[-1][1]
    if args.keep_tail:
        chunks.append(data[end_of_whole_records:])
    args.out.parent.mkdir(parents=True, exist_ok=True)
    args.out.write_bytes(b"".join(chunks))
    print(f"kept {len(kept)} of {len(firmware)} firmware records, {sum(map(len, chunks))} bytes")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
