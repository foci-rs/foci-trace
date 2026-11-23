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
