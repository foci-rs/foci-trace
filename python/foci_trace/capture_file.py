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

    binary_path = os.environ.get("FOCI_TRACE_BIN")
    if binary_path is None:
        binary_path = shutil.which("foci-trace")
    if binary_path is None:
        raise RuntimeError(
            "foci-trace binary not found. Set FOCI_TRACE_BIN or add foci-trace to PATH."
        )

    if isinstance(source, (str, os.PathLike)):
        args = [binary_path, "decode", "--jsonl", str(source)]
        stdin_data = None
    else:
        stdin_data = source.read()
        args = [binary_path, "decode", "--jsonl", "-"]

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

    import threading

    # Feed stdin from a thread to avoid deadlock on large captures
    if stdin_data is not None:

        def write_stdin():
            try:
                # Write in chunks to avoid blocking
                chunk_size = 65536
                for i in range(0, len(stdin_data), chunk_size):
                    process.stdin.write(stdin_data[i : i + chunk_size])
                process.stdin.close()
            except BrokenPipeError:
                # Subprocess closed stdin early (e.g., due to an error)
                pass

        stdin_thread = threading.Thread(target=write_stdin, daemon=True)
        stdin_thread.start()

    # Drain stderr in a thread to avoid blocking the subprocess if stderr fills up
    stderr_data = []

    def drain_stderr():
        stderr_data.append(process.stderr.read())

    stderr_thread = threading.Thread(target=drain_stderr, daemon=True)
    stderr_thread.start()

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
            continue

        if t == "device":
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
            device_index = obj["device"]
            host_recv_ns = obj["host_ns"]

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

        if t == "opaque":
            device_index = obj["device"]
            host_recv_ns = obj["host_ns"]
            reason = obj.get("reason", "")

            # Opaque records with unknown_frame_type are reconstructed as frames
            # (like the old decoder's fallthrough return {"raw": payload})
            if reason == "unknown_frame_type":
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
                raw_payload = bytes.fromhex(obj["payload_hex"])
                payload = {"raw": raw_payload}
                frame = Frame(header=header, payload=payload, raw_payload=raw_payload)
                yield CaptureFrame(
                    device_index=device_index,
                    host_recv_ns=host_recv_ns,
                    frame=frame,
                    is_decode_error=False,
                )
            else:
                # Opaque records with other reasons (e.g., unsupported_version) remain decode errors
                yield CaptureFrame(
                    device_index=device_index,
                    host_recv_ns=host_recv_ns,
                    frame=None,
                    is_decode_error=True,
                )
            continue

        if t == "decode_error":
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

    process.stdout.close()
    return_code = process.wait()

    # Wait for stderr thread to finish
    stderr_thread.join()
    stderr = stderr_data[0].decode("utf-8").strip() if stderr_data else ""

    if return_code != 0:
        if "empty capture" in stderr:
            raise RuntimeError("empty capture")
        raise RuntimeError(f"foci-trace decode failed (exit {return_code}): {stderr}")

    # Clean up stdin thread if it's still running (shouldn't happen, but be safe)
    if stdin_data is not None:
        stdin_thread.join(timeout=1.0)
