"""CaptureWriter tests (CaptureReader tests replaced by Rust reader tests)."""

import io
import threading

from foci_trace.capture_file import CaptureWriter, iter_frames


def test_capture_writer_produces_valid_records() -> None:
    """Test that CaptureWriter produces valid FTRF records."""
    output = io.BytesIO()
    writer = CaptureWriter(output, start_unix_ns=10, start_mono_ns=20)
    writer.write_device_table(0, 100, "1-1", "FOCI OpenFFBoard (trace)", "ABC", b"meta")
    writer.write_firmware_frame(0, 120, b"frame")

    # Verify the output starts with the file header magic
    raw = output.getvalue()
    assert len(raw) > 32  # File header + device table + frame
    # File magic: 'FTRF' = 0x46525446 in little-endian
    assert raw[0:4] == b"FTRF"


def test_iter_frames_large_binaryio_completes_without_deadlock() -> None:
    """Test that large BinaryIO captures complete without deadlocking on stdin/stdout."""
    # Build a capture with many frames to exceed typical pipe buffer sizes (usually 64 KB)
    # Each frame record is roughly 32 (header) + 32 (payload) = 64 bytes
    # We want several MB, so let's create ~50,000 frames = ~3 MB
    output = io.BytesIO()
    writer = CaptureWriter(output, start_unix_ns=1000, start_mono_ns=2000)

    # Device table with minimal metadata frame (32 bytes of zeros)
    writer.write_device_table(0, 1000, "1-1", "Test", "SER", b"\x00" * 32)

    # Write many firmware frames with 32-byte payload
    frame_payload = b"\xaa" * 32
    num_frames = 50000
    for i in range(num_frames):
        writer.write_firmware_frame(0, 1000 + i, frame_payload)

    capture_data = output.getvalue()
    # Should be several MB
    assert len(capture_data) > 1_000_000, f"Capture size {len(capture_data)} too small"

    # Feed it to iter_frames as BinaryIO
    capture_io = io.BytesIO(capture_data)

    # Collect frames with a timeout to detect deadlock
    frames = []
    timeout_seconds = 10.0

    exception_holder = [None]

    def collect_frames():
        try:
            for frame in iter_frames(capture_io):
                frames.append(frame)
        except Exception as e:
            exception_holder[0] = e

    thread = threading.Thread(target=collect_frames)
    thread.start()
    thread.join(timeout=timeout_seconds)

    if thread.is_alive():
        raise AssertionError(
            f"iter_frames deadlocked or took longer than {timeout_seconds}s on "
            f"{len(capture_data)} byte capture"
        )

    if exception_holder[0] is not None:
        raise exception_holder[0]

    # Verify we got all records back: 1 device table + num_frames firmware records
    # The firmware records will be decode errors because we're using invalid frame data,
    # but that's fine - the point is to verify we got all records without deadlocking.
    device_frames = [f for f in frames if f.is_device_table]
    firmware_records = [f for f in frames if not f.is_device_table and not f.is_truncated]

    assert len(device_frames) == 1, f"Expected 1 device record, got {len(device_frames)}"
    assert len(firmware_records) == num_frames, (
        f"Expected {num_frames} firmware records, got {len(firmware_records)}"
    )


def test_unsupported_metadata_schema() -> None:
    """Test that iter_frames handles unsupported metadata schema versions correctly.

    When a metadata frame has an unsupported schema version, the Python adapter should
    receive a frame with an unsupported_metadata_schema_version field matching the old
    Python decoder behavior.
    """
    output = io.BytesIO()
    writer = CaptureWriter(output, start_unix_ns=1000, start_mono_ns=2000)

    # Build a metadata frame with schema version 2 (unsupported)
    metadata_payload = bytes(
        [
            0x02,  # payload_schema = 2 (unsupported)
            0x00,  # feature_revision
            0x00,  # source_count
            0x00,  # skipped_sample_counter_count
            0x00,
            0x00,
            0x00,
            0x00,  # clock_freq
            0x00,
            0x00,
            0x00,
            0x00,  # critical_hz
            0x00,
            0x00,
            0x00,
            0x00,  # control_detail_hz
            0x00,
            0x00,
            0x00,
            0x00,  # status_hz
            0x00,
            0x00,
            0x00,
            0x00,  # pre_configuration_elapsed_ms
            0x00,
            0x00,
            0x00,
            0x00,  # pre_configuration_skipped_critical
            0x00,
            0x00,
            0x00,
            0x00,  # pre_configuration_skipped_control_detail
            0x00,
            0x00,
            0x00,
            0x00,  # pre_configuration_skipped_status
            0x00,  # firmware_id length
            0x00,  # product length
            0x00,  # serial length
        ]
    )

    # Build the frame header (32 bytes)
    frame_header = b"FTRC"  # magic
    frame_header += bytes([25])  # protocol_version
    frame_header += bytes([32])  # header_len
    frame_header += bytes([5])  # frame_type (metadata)
    frame_header += bytes([0])  # flags
    frame_header += len(metadata_payload).to_bytes(2, "little")  # payload_len
    frame_header += bytes([1, 0])  # source_kind, source_index
    frame_header += (100).to_bytes(4, "little")  # sequence
    frame_header += (123456).to_bytes(8, "little")  # timestamp_ticks
    frame_header += (1).to_bytes(4, "little")  # boot_id
    frame_header += bytes([0] * 4)  # padding to 32 bytes

    full_frame = frame_header + metadata_payload

    writer.write_device_table(0, 1000, "1-1", "Test", "SER", b"\x00" * 32)
    writer.write_firmware_frame(0, 2000, full_frame)

    # Read it back through iter_frames
    capture_io = io.BytesIO(output.getvalue())
    frames = list(iter_frames(capture_io))

    # Should have device table + metadata frame
    assert len(frames) == 2
    metadata_frame = frames[1]
    assert metadata_frame.frame is not None
    assert metadata_frame.frame.header.frame_type == 5  # metadata

    # The payload should have unsupported_metadata_schema_version field
    assert "unsupported_metadata_schema_version" in metadata_frame.frame.payload
    assert metadata_frame.frame.payload["unsupported_metadata_schema_version"] == 2

    # Should NOT have other fields
    assert "clock_freq" not in metadata_frame.frame.payload
    assert "firmware_id" not in metadata_frame.frame.payload
    assert "sources" not in metadata_frame.frame.payload
