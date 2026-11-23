"""Test that the legacy capture reader skips host loss records."""

import io
import struct

from tests.legacy_capture_reader import CaptureReader, CaptureWriter

FILE_MAGIC = 0x46525446
RECORD_MAGIC = 0x52525446
FILE_VERSION = 1
RECORD_VERSION = 1
FILE_HEADER_LEN = 32
RECORD_HEADER_LEN = 32
RECORD_TYPE_DEVICE_TABLE = 1
RECORD_TYPE_FIRMWARE_FRAME = 2
RECORD_TYPE_HOST_LOSS = 3


def test_legacy_reader_skips_host_loss():
    """Legacy reader should skip type-3 host_loss records and read surrounding frames."""
    # Create a capture with device table, firmware frame, host loss, and another frame
    buf = io.BytesIO()
    writer = CaptureWriter(buf, 1000, 2000)

    # Write device table
    writer.write_device_table(0, 3000, "1-50", "TestDevice", "SN123", b"")

    # Write a firmware frame before host loss
    frame1 = build_minimal_frame()
    writer.write_firmware_frame(0, 4000, frame1)

    # Manually write a host loss record (the legacy writer doesn't have this method)
    write_host_loss_record(buf, 0, 5000, 1000, 10, 20, 30)

    # Write a firmware frame after host loss
    frame2 = build_minimal_frame()
    writer.write_firmware_frame(0, 6000, frame2)

    # Read with legacy reader
    buf.seek(0)
    reader = CaptureReader(buf)
    records = list(reader.records())

    # Should have device table and two firmware frames, skipping the host_loss record
    assert len(records) == 3, f"Expected 3 records, got {len(records)}"
    assert records[0].record_type == RECORD_TYPE_DEVICE_TABLE
    assert records[1].record_type == RECORD_TYPE_FIRMWARE_FRAME
    assert records[1].host_recv_ns == 4000
    assert records[2].record_type == RECORD_TYPE_FIRMWARE_FRAME
    assert records[2].host_recv_ns == 6000


def write_host_loss_record(
    buf: io.BytesIO,
    device_index: int,
    host_recv_ns: int,
    interval_start_ns: int,
    channel_drops: int,
    resync_bytes: int,
    usb_errors: int,
) -> None:
    """Manually write a host loss record."""
    # Build payload (32 bytes)
    payload = bytearray()
    payload += struct.pack("<Q", interval_start_ns)
    payload += struct.pack("<Q", channel_drops)
    payload += struct.pack("<Q", resync_bytes)
    payload += struct.pack("<Q", usb_errors)

    # Write record header
    buf.write(struct.pack("<I", RECORD_MAGIC))
    buf.write(struct.pack("<BB", RECORD_VERSION, RECORD_TYPE_HOST_LOSS))
    buf.write(struct.pack("<H", RECORD_HEADER_LEN))
    buf.write(struct.pack("<H", device_index))
    buf.write(struct.pack("<H", 0))  # flags
    buf.write(struct.pack("<Q", host_recv_ns))
    buf.write(struct.pack("<I", len(payload)))
    buf.write(struct.pack("<Q", 0))  # reserved
    buf.write(payload)


def build_minimal_frame() -> bytes:
    """Build a minimal valid firmware frame."""
    frame = bytearray()
    frame += b"FTRC"  # magic
    frame += struct.pack("<B", 25)  # protocol_version
    frame += struct.pack("<B", 32)  # header_len
    frame += struct.pack("<B", 1)  # frame_type (CRITICAL)
    frame += struct.pack("<B", 0)  # flags
    frame += struct.pack("<H", 88)  # payload_len (protocol 25 Critical size)
    frame += struct.pack("<B", 1)  # source_kind
    frame += struct.pack("<B", 0)  # source_index
    frame += struct.pack("<I", 100)  # sequence
    frame += struct.pack("<Q", 123456)  # timestamp_ticks
    frame += struct.pack("<I", 1)  # boot_id
    frame += b"\x00" * 4  # padding to 32
    frame += b"\x00" * 88  # payload
    return bytes(frame)
