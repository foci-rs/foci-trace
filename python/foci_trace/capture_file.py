"""Read and write FOCI trace capture files."""

from __future__ import annotations

import io
import json
import os
import shutil
import struct
import subprocess
from collections.abc import Iterator
from dataclasses import dataclass
from typing import TYPE_CHECKING, Any, BinaryIO

from ._vocabulary_generated import (
    COMMISSIONING_EVENT_NAMES,
    EVENT_PHASE_BOUNDARY,
    LEVEL_NAMES,
    SUBSYSTEM_COMMISSIONING,
    SUBSYSTEM_NAMES,
    SUBSYSTEM_STEP_TIMER,
)

if TYPE_CHECKING:
    from .protocol import Frame

FILE_MAGIC = 0x46525446
RECORD_MAGIC = 0x52525446
FILE_VERSION = 1
RECORD_VERSION = 1
FILE_HEADER_LEN = 32
RECORD_HEADER_LEN = 32
RECORD_TYPE_DEVICE_TABLE = 1
RECORD_TYPE_FIRMWARE_FRAME = 2


@dataclass(frozen=True)
class CaptureRecord:
    """One record from a capture file."""

    record_type: int
    device_index: int
    host_recv_ns: int
    payload: bytes


class CaptureWriter:
    """Write an FTRF capture file."""

    def __init__(
        self, output: io.BufferedIOBase | io.BytesIO, start_unix_ns: int, start_mono_ns: int
    ):
        self._output = output
        self._output.write(
            struct.pack(
                "<IHHQQQ",
                FILE_MAGIC,
                FILE_VERSION,
                FILE_HEADER_LEN,
                start_unix_ns,
                start_mono_ns,
                0,
            )
        )

    def write_device_table(
        self,
        device_index: int,
        host_recv_ns: int,
        usb_path: str,
        product: str,
        serial: str,
        first_metadata: bytes,
    ) -> None:
        """Write a device table record."""
        payload = bytearray()
        for value in (usb_path, product, serial):
            encoded = value.encode("utf-8")
            payload += struct.pack("<H", len(encoded))
            payload += encoded
        payload += struct.pack("<I", len(first_metadata))
        payload += first_metadata
        self._write_record(RECORD_TYPE_DEVICE_TABLE, device_index, host_recv_ns, bytes(payload))

    def write_firmware_frame(self, device_index: int, host_recv_ns: int, frame: bytes) -> None:
        """Write one complete firmware frame record."""
        self._write_record(RECORD_TYPE_FIRMWARE_FRAME, device_index, host_recv_ns, frame)

    def _write_record(
        self,
        record_type: int,
        device_index: int,
        host_recv_ns: int,
        payload: bytes,
    ) -> None:
        self._output.write(
            struct.pack(
                "<IBBH HH Q I Q".replace(" ", ""),
                RECORD_MAGIC,
                RECORD_VERSION,
                record_type,
                RECORD_HEADER_LEN,
                device_index,
                0,
                host_recv_ns,
                len(payload),
                0,
            )
        )
        self._output.write(payload)


class CaptureReader:
    """Read an FTRF capture file."""

    def __init__(self, source: io.BufferedIOBase | io.BytesIO):
        self._source = source
        self.truncated_tail_bytes = 0
        header = self._source.read(FILE_HEADER_LEN)
        magic, version, header_len, _unix_ns, _mono_ns, _reserved = struct.unpack("<IHHQQQ", header)
        if magic != FILE_MAGIC:
            raise ValueError("bad capture magic")
        if version != FILE_VERSION:
            raise ValueError(f"unsupported capture file version {version}")
        if header_len != FILE_HEADER_LEN:
            raise ValueError(f"unsupported capture header length {header_len}")

    def records(self) -> Iterator[CaptureRecord]:
        """Yield known records, skipping unknown record types."""
        while True:
            header = self._source.read(RECORD_HEADER_LEN)
            if header == b"":
                return
            if len(header) != RECORD_HEADER_LEN:
                self.truncated_tail_bytes = len(header)
                return
            (
                magic,
                version,
                record_type,
                header_len,
                device_index,
                flags,
                host_recv_ns,
                payload_len,
                _reserved,
            ) = struct.unpack("<IBBH HH Q I Q".replace(" ", ""), header)
            if magic != RECORD_MAGIC:
                raise ValueError("bad record magic")
            payload = self._source.read(payload_len)
            if len(payload) != payload_len:
                self.truncated_tail_bytes = len(header) + len(payload)
                return
            if version != RECORD_VERSION or flags != 0:
                continue
            if header_len != RECORD_HEADER_LEN:
                continue
            if record_type not in (RECORD_TYPE_DEVICE_TABLE, RECORD_TYPE_FIRMWARE_FRAME):
                continue
            yield CaptureRecord(record_type, device_index, host_recv_ns, payload)


@dataclass(frozen=True)
class CaptureFrame:
    """Decoded frame from iter_frames adapter.

    Combines capture record metadata (device_index, host_recv_ns) with the decoded frame.
    When the JSONL line is an opaque or decode_error, this structure maps it to the
    accounting that analyze.py expects: opaque and decode_error both increment
    decode_errors per device.

    When is_device_table is True, this represents a device table entry with usb_path,
    product, and serial populated; frame is None in this case.

    When is_truncated is True, this represents a truncation marker with truncated_tail_bytes
    populated; all other fields except truncated_tail_bytes should be ignored.
    """

    device_index: int
    host_recv_ns: int
    frame: Frame | None  # None for decode_error, opaque, device_table, or truncated
    is_decode_error: bool  # True for both decode_error and opaque lines
    is_device_table: bool = False
    is_truncated: bool = False
    usb_path: str = ""
    product: str = ""
    serial: str = ""
    truncated_tail_bytes: int = 0


# Event subsystem and event IDs (from vocabulary at top of file)
_PHASE_CLASS_NAMES = {0: "accel", 1: "cruise", 2: "decel"}
_ENGINE_KIND_NAMES = {1: "commission", 2: "calibrate", 3: "selftest"}


def _enrich_event_payload(payload: dict[str, Any]) -> None:
    """Add synthetic fields to event payloads to match Python decoder behavior.

    The Python decoder added helper fields like event_name, level_name, subsystem_name,
    and phase_boundary_channel based on raw event fields. The Rust decoder emits only
    the raw protocol fields, so we add the synthetic presentation-layer fields here
    for backward compatibility with analyzer code.
    """
    level = payload.get("level")
    subsystem_id = payload.get("subsystem_id")
    event_id = payload.get("event_id")
    args = payload.get("args", [])

    # Add level_name and subsystem_name for all events
    payload["level_name"] = LEVEL_NAMES.get(level, f"unknown_{level}")
    payload["subsystem_name"] = SUBSYSTEM_NAMES.get(subsystem_id, f"unknown_{subsystem_id}")

    # Add commissioning-specific synthetic fields
    if subsystem_id == SUBSYSTEM_COMMISSIONING:
        payload["event_name"] = COMMISSIONING_EVENT_NAMES.get(
            event_id, f"commission_unknown_{event_id}"
        )
        if len(args) >= 2:
            engine_kind = args[1]
            payload["engine_kind_name"] = _ENGINE_KIND_NAMES.get(
                engine_kind, f"unknown_{engine_kind}"
            )

    # Add step-timer phase boundary synthetic fields
    elif subsystem_id == SUBSYSTEM_STEP_TIMER and event_id == EVENT_PHASE_BOUNDARY:
        payload["event_name"] = "phase_boundary"
        if len(args) >= 3:
            payload["phase_boundary_channel"] = args[0]
            payload["phase_boundary_old_class_name"] = _PHASE_CLASS_NAMES.get(
                args[1], f"unknown_{args[1]}"
            )
            payload["phase_boundary_new_class_name"] = _PHASE_CLASS_NAMES.get(
                args[2], f"unknown_{args[2]}"
            )


def iter_frames(source: str | os.PathLike | BinaryIO) -> Iterator[CaptureFrame]:  # noqa: PLR0912, PLR0915
    """Decode capture frames via foci-trace decode --jsonl.

    Args:
        source: Path to capture file, or a BinaryIO stream (uses stdin mode).

    Yields:
        CaptureFrame objects with device_index, host_recv_ns, and either a decoded Frame
        or a decode_error marker.

    Raises:
        RuntimeError: If foci-trace binary is not found or exits with nonzero status.
        FileNotFoundError: If the specified path does not exist.

    The function finds the foci-trace binary via FOCI_TRACE_BIN environment variable,
    then PATH. It runs `foci-trace decode --jsonl <path>` or with stdin for BinaryIO.
    JSONL output is streamed line-by-line. Schema and header lines are skipped.
    Device lines update internal device table state. Frame lines are reconstructed as
    Frame objects. Opaque and decode_error lines yield CaptureFrame with is_decode_error=True
    and frame=None, so the analyzer can count decode errors per device.

    Empty captures raise RuntimeError with stderr message "empty capture".
    Truncated captures yield all successfully decoded frames before the truncation point.
    Invalid UTF-8 in device strings is handled by the Rust decoder.
    """
    from .protocol import Frame, FrameHeader

    # Find the binary
    binary_path = os.environ.get("FOCI_TRACE_BIN")
    if binary_path is None:
        binary_path = shutil.which("foci-trace")
    if binary_path is None:
        raise RuntimeError(
            "foci-trace binary not found. Set FOCI_TRACE_BIN or add foci-trace to PATH."
        )

    # Determine input mode
    if isinstance(source, (str, os.PathLike)):
        # Path mode: pass path as argument
        args = [binary_path, "decode", "--jsonl", str(source)]
        stdin_data = None
    else:
        # BinaryIO mode: read all data and pass via stdin
        stdin_data = source.read()
        args = [binary_path, "decode", "--jsonl", "-"]

    # Run the subprocess
    try:
        process = subprocess.Popen(
            args,
            stdin=subprocess.PIPE if stdin_data is not None else None,
            stdout=subprocess.PIPE,
            stderr=subprocess.PIPE,
            text=False,  # We'll decode lines ourselves
        )
    except FileNotFoundError as e:
        raise RuntimeError(f"Failed to execute {binary_path}: {e}") from e

    # Write stdin if needed
    if stdin_data is not None:
        process.stdin.write(stdin_data)
        process.stdin.close()

    # Stream output lines
    for line in process.stdout:
        line = line.decode("utf-8").strip()
        if not line:
            continue

        try:
            obj = json.loads(line)
        except json.JSONDecodeError as e:
            raise RuntimeError(f"Invalid JSONL from foci-trace: {e}") from e

        t = obj.get("t")

        if t in ("schema", "header"):
            # Skip metadata lines
            continue

        if t == "device":
            # Yield device table info
            device_index = obj["device"]
            yield CaptureFrame(
                device_index=device_index,
                host_recv_ns=obj["host_ns"],
                frame=None,
                is_decode_error=False,
                is_device_table=True,
                usb_path=obj["usb_path"],
                product=obj["product"],
                serial=obj["serial"],
            )
            continue

        if t == "frame":
            # Reconstruct Frame from JSON
            device_index = obj["device"]
            host_recv_ns = obj["host_ns"]

            # Build FrameHeader from flattened fields
            header = FrameHeader(
                protocol_version=obj["protocol_version"],
                header_len=obj["header_len"],
                frame_type=obj["frame_type"],
                flags=obj["flags"],
                payload_len=obj["payload_len"],
                source_kind=obj["source_kind"],
                source_index=obj["source_index"],
                sequence=obj["sequence"],
                timestamp_ticks=obj["timestamp_ticks"],
                boot_id=obj["boot_id"],
            )

            # Build payload dict (all fields except header fields, device, host_ns, t, kind)
            # Filter out None values (from optional Rust fields) to match Python decoder behavior
            excluded_keys = {
                "protocol_version",
                "header_len",
                "frame_type",
                "flags",
                "payload_len",
                "source_kind",
                "source_index",
                "sequence",
                "timestamp_ticks",
                "boot_id",
                "device",
                "host_ns",
                "t",
                "kind",
            }
            payload = {k: v for k, v in obj.items() if k not in excluded_keys and v is not None}

            # Add synthetic fields for events to match Python decoder behavior
            if obj["frame_type"] == 4:  # FRAME_TYPE_EVENT
                _enrich_event_payload(payload)

            # Frame.raw_payload is not available from JSONL; set to empty bytes
            frame = Frame(header=header, payload=payload, raw_payload=b"")

            yield CaptureFrame(
                device_index=device_index,
                host_recv_ns=host_recv_ns,
                frame=frame,
                is_decode_error=False,
            )
            continue

        if t in ("opaque", "decode_error"):
            # Both map to decode_error accounting
            device_index = obj["device"]
            host_recv_ns = obj["host_ns"]
            yield CaptureFrame(
                device_index=device_index,
                host_recv_ns=host_recv_ns,
                frame=None,
                is_decode_error=True,
            )
            continue

        if t == "truncated":
            # Yield truncation marker with byte count
            tail_bytes = obj.get("tail_bytes", 0)
            yield CaptureFrame(
                device_index=0,  # Not associated with a specific device
                host_recv_ns=0,
                frame=None,
                is_decode_error=False,
                is_truncated=True,
                truncated_tail_bytes=tail_bytes,
            )
            break

        # host_loss or other unknown record types: skip

    # Wait for process to complete
    process.stdout.close()
    return_code = process.wait()

    if return_code != 0:
        stderr = process.stderr.read().decode("utf-8").strip()
        # Check for empty capture
        if "empty capture" in stderr:
            raise RuntimeError("empty capture")
        raise RuntimeError(f"foci-trace decode failed (exit {return_code}): {stderr}")
