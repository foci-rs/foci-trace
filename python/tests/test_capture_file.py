"""CaptureWriter tests (CaptureReader tests replaced by Rust reader tests)."""

import io

from foci_trace.capture_file import CaptureWriter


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
    assert raw[0:4] == b'FTRF'
