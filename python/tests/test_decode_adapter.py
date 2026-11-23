"""Tests for the foci-trace decode --jsonl adapter."""

import io
import struct

import pytest
from foci_trace.capture_file import CaptureWriter, iter_frames


def test_iter_frames_basic() -> None:
    """Test iter_frames with a simple capture."""
    # Create a test capture
    output = io.BytesIO()
    writer = CaptureWriter(output, start_unix_ns=1000000000, start_mono_ns=2000000000)
    writer.write_device_table(
        0, 100, "1-1", "FOCI OpenFFBoard (trace)", "ABC123", b"\x09\x00\x00\x00"
    )

    # Create a valid critical frame
    magic = 0x43525446
    version = 9
    header_len = 32
    frame_type = 1  # CRITICAL
    flags = 0
    payload_len = 88
    source_kind = 1  # channel
    source_index = 0
    sequence = 1
    timestamp_ticks = 1000
    boot_id = 1
    reserved = 0

    header = struct.pack(
        "<IBBBBHBBIQII",
        magic,
        version,
        header_len,
        frame_type,
        flags,
        payload_len,
        source_kind,
        source_index,
        sequence,
        timestamp_ticks,
        boot_id,
        reserved,
    )

    # Critical payload
    part1 = struct.pack(
        "<iiiiiiiBBHIiQQIIIII",
        100,
        200,
        10,
        50,
        45,
        5,
        -3,
        0x01,
        0x02,
        10,
        1000,
        -50,
        5000000,
        6000000,
        0,
        0,
        0,
        0,
        0,
    )
    part2 = struct.pack("<iHBB", 0, 0, 0, 0)
    part3 = struct.pack("<i", 0)
    critical_payload = part1 + part2 + part3

    frame = header + critical_payload
    writer.write_firmware_frame(0, 120, frame)

    # Test iter_frames
    capture_frames = list(iter_frames(io.BytesIO(output.getvalue())))

    assert len(capture_frames) == 2  # device table + frame
    # First should be device table
    dev = capture_frames[0]
    assert dev.is_device_table
    assert dev.device_index == 0
    assert dev.usb_path == "1-1"
    assert dev.product == "FOCI OpenFFBoard (trace)"
    assert dev.serial == "ABC123"
    # Second should be the frame
    cf = capture_frames[1]
    assert cf.device_index == 0
    assert cf.host_recv_ns == 120
    assert not cf.is_decode_error
    assert not cf.is_device_table
    assert cf.frame is not None
    assert cf.frame.header.frame_type == 1
    assert cf.frame.header.protocol_version == 9
    assert cf.frame.header.sequence == 1
    assert cf.frame.payload["step_position"] == 100
    assert cf.frame.payload["tmc_position_actual"] == 200


def test_iter_frames_decode_error() -> None:
    """Test iter_frames with a malformed frame."""
    output = io.BytesIO()
    writer = CaptureWriter(output, start_unix_ns=1000000000, start_mono_ns=2000000000)
    writer.write_device_table(
        0, 100, "1-1", "FOCI OpenFFBoard (trace)", "ABC123", b"\x09\x00\x00\x00"
    )
    # Write a truncated frame
    writer.write_firmware_frame(0, 120, b"\x46\x54\x52\x43\x09\x00\x14\x00")

    capture_frames = list(iter_frames(io.BytesIO(output.getvalue())))

    assert len(capture_frames) == 2  # device table + decode error
    dev = capture_frames[0]
    assert dev.is_device_table
    cf = capture_frames[1]
    assert cf.device_index == 0
    assert cf.host_recv_ns == 120
    assert cf.is_decode_error
    assert cf.frame is None


def test_iter_frames_empty_capture() -> None:
    """Test iter_frames with a zero-byte capture."""
    # Empty capture means zero bytes, not just file header
    with pytest.raises(RuntimeError, match="empty capture"):
        list(iter_frames(io.BytesIO(b"")))


def test_iter_frames_truncated_tail() -> None:
    """Test iter_frames with a truncated tail still yields frames before truncation."""
    output = io.BytesIO()
    writer = CaptureWriter(output, start_unix_ns=1000000000, start_mono_ns=2000000000)
    writer.write_device_table(
        0, 100, "1-1", "FOCI OpenFFBoard (trace)", "ABC123", b"\x09\x00\x00\x00"
    )

    # Create TWO valid frames
    for seq in [1, 2]:
        magic = 0x43525446
        version = 9
        header_len = 32
        frame_type = 1
        flags = 0
        payload_len = 88
        source_kind = 1
        source_index = 0
        sequence = seq
        timestamp_ticks = 1000 * seq
        boot_id = 1
        reserved = 0

        header = struct.pack(
            "<IBBBBHBBIQII",
            magic,
            version,
            header_len,
            frame_type,
            flags,
            payload_len,
            source_kind,
            source_index,
            sequence,
            timestamp_ticks,
            boot_id,
            reserved,
        )

        part1 = struct.pack(
            "<iiiiiiiBBHIiQQIIIII",
            100,
            200,
            10,
            50,
            45,
            5,
            -3,
            0x01,
            0x02,
            10,
            1000,
            -50,
            5000000,
            6000000,
            0,
            0,
            0,
            0,
            0,
        )
        part2 = struct.pack("<iHBB", 0, 0, 0, 0)
        part3 = struct.pack("<i", 0)
        critical_payload = part1 + part2 + part3

        frame = header + critical_payload
        writer.write_firmware_frame(0, 120 + seq * 10, frame)

    # Truncate the second frame
    raw = bytearray(output.getvalue())
    raw = raw[:-80]  # Remove part of the second frame

    # Should yield device table + first frame + truncation marker
    capture_frames = list(iter_frames(io.BytesIO(raw)))

    assert len(capture_frames) == 3  # device table + frame + truncation marker
    dev = capture_frames[0]
    assert dev.is_device_table
    cf = capture_frames[1]
    assert cf.device_index == 0
    assert cf.frame.header.sequence == 1
    assert not cf.is_decode_error
    trunc = capture_frames[2]
    assert trunc.is_truncated
    assert trunc.truncated_tail_bytes > 0  # Truncated bytes from incomplete second frame


def test_iter_frames_multiple_devices() -> None:
    """Test iter_frames with multiple devices."""
    output = io.BytesIO()
    writer = CaptureWriter(output, start_unix_ns=1000000000, start_mono_ns=2000000000)
    writer.write_device_table(
        0, 100, "1-1", "FOCI OpenFFBoard (trace)", "ABC123", b"\x09\x00\x00\x00"
    )
    writer.write_device_table(
        1, 110, "1-2", "FOCI OpenFFBoard (trace)", "DEF456", b"\x09\x00\x00\x00"
    )

    # Create frames for both devices
    for device_index in [0, 1]:
        magic = 0x43525446
        version = 9
        header_len = 32
        frame_type = 1
        flags = 0
        payload_len = 88
        source_kind = 1
        source_index = 0
        sequence = 1 + device_index
        timestamp_ticks = 1000
        boot_id = 1
        reserved = 0

        header = struct.pack(
            "<IBBBBHBBIQII",
            magic,
            version,
            header_len,
            frame_type,
            flags,
            payload_len,
            source_kind,
            source_index,
            sequence,
            timestamp_ticks,
            boot_id,
            reserved,
        )

        part1 = struct.pack(
            "<iiiiiiiBBHIiQQIIIII",
            100 + device_index * 10,
            200,
            10,
            50,
            45,
            5,
            -3,
            0x01,
            0x02,
            10,
            1000,
            -50,
            5000000,
            6000000,
            0,
            0,
            0,
            0,
            0,
        )
        part2 = struct.pack("<iHBB", 0, 0, 0, 0)
        part3 = struct.pack("<i", 0)
        critical_payload = part1 + part2 + part3

        frame = header + critical_payload
        writer.write_firmware_frame(device_index, 120 + device_index * 10, frame)

    capture_frames = list(iter_frames(io.BytesIO(output.getvalue())))

    assert len(capture_frames) == 4  # 2 device tables + 2 frames
    # Device tables
    assert capture_frames[0].is_device_table
    assert capture_frames[0].device_index == 0
    assert capture_frames[1].is_device_table
    assert capture_frames[1].device_index == 1
    # Frames
    assert capture_frames[2].device_index == 0
    assert capture_frames[2].frame.payload["step_position"] == 100
    assert capture_frames[3].device_index == 1
    assert capture_frames[3].frame.payload["step_position"] == 110


def test_iter_frames_ignores_host_loss() -> None:  # noqa: PLR0915
    """Test that iter_frames ignores host_loss JSONL lines."""
    # Create a capture with device table and frames
    output1 = io.BytesIO()
    writer = CaptureWriter(output1, start_unix_ns=1000000000, start_mono_ns=2000000000)
    writer.write_device_table(
        0, 100, "1-1", "FOCI OpenFFBoard (trace)", "ABC123", b"\x09\x00\x00\x00"
    )

    # Create a valid critical frame
    magic = 0x43525446
    version = 9
    header_len = 32
    frame_type = 1  # CRITICAL
    flags = 0
    payload_len = 88
    source_kind = 1  # channel
    source_index = 0
    sequence = 1
    timestamp_ticks = 1000
    boot_id = 1
    reserved = 0

    header = struct.pack(
        "<IBBBBHBBIQII",
        magic,
        version,
        header_len,
        frame_type,
        flags,
        payload_len,
        source_kind,
        source_index,
        sequence,
        timestamp_ticks,
        boot_id,
        reserved,
    )

    # Critical payload
    part1 = struct.pack(
        "<iiiiiiiBBHIiQQIIIII",
        100,
        200,
        10,
        50,
        45,
        5,
        -3,
        0x01,
        0x02,
        10,
        1000,
        -50,
        5000000,
        6000000,
        0,
        0,
        0,
        0,
        0,
    )
    part2 = struct.pack("<iHBB", 0, 0, 0, 0)
    part3 = struct.pack("<i", 0)
    critical_payload = part1 + part2 + part3

    frame = header + critical_payload
    writer.write_firmware_frame(0, 120, frame)

    # Get bytes so far and build complete capture manually
    capture_bytes = bytearray(output1.getvalue())

    # Manually append a host_loss record (record type 3)
    # This simulates the new capture format that includes host loss records
    record_magic = 0x52525446
    record_version = 1
    record_type = 3  # RECORD_TYPE_HOST_LOSS
    record_header_len = 32
    device_index = 0
    record_flags = 0
    host_recv_ns = 150
    host_loss_payload_len = 32
    reserved = 0

    # Host loss payload: interval_start_ns, channel_drops, resync_bytes, usb_errors
    host_loss_payload = struct.pack("<QQQQ", 1000, 10, 20, 5)

    capture_bytes.extend(struct.pack("<I", record_magic))
    capture_bytes.extend(struct.pack("<BB", record_version, record_type))
    capture_bytes.extend(struct.pack("<H", record_header_len))
    capture_bytes.extend(struct.pack("<H", device_index))
    capture_bytes.extend(struct.pack("<H", record_flags))
    capture_bytes.extend(struct.pack("<Q", host_recv_ns))
    capture_bytes.extend(struct.pack("<I", host_loss_payload_len))
    capture_bytes.extend(struct.pack("<Q", reserved))
    capture_bytes.extend(host_loss_payload)

    # Manually write another frame record after the host_loss record
    sequence2 = 2
    timestamp_ticks2 = 2000
    header2 = struct.pack(
        "<IBBBBHBBIQII",
        magic,
        version,
        header_len,
        frame_type,
        flags,
        payload_len,
        source_kind,
        source_index,
        sequence2,
        timestamp_ticks2,
        boot_id,
        reserved,
    )
    frame2 = header2 + critical_payload

    # Write the frame record header and payload
    capture_bytes.extend(struct.pack("<I", record_magic))
    capture_bytes.extend(struct.pack("<BB", record_version, 2))  # RECORD_TYPE_FIRMWARE_FRAME
    capture_bytes.extend(struct.pack("<H", record_header_len))
    capture_bytes.extend(struct.pack("<H", device_index))
    capture_bytes.extend(struct.pack("<H", record_flags))
    capture_bytes.extend(struct.pack("<Q", 180))  # host_recv_ns
    capture_bytes.extend(struct.pack("<I", len(frame2)))
    capture_bytes.extend(struct.pack("<Q", reserved))
    capture_bytes.extend(frame2)

    # Test iter_frames - should skip the host_loss record
    capture_frames = list(iter_frames(io.BytesIO(bytes(capture_bytes))))

    # Should have device table + 2 frames, skipping the host_loss record
    assert len(capture_frames) == 3  # device table + frame1 + frame2 (host_loss skipped)
    assert capture_frames[0].is_device_table
    assert capture_frames[0].device_index == 0
    # First frame
    assert capture_frames[1].device_index == 0
    assert capture_frames[1].host_recv_ns == 120
    assert capture_frames[1].frame.header.sequence == 1
    assert not capture_frames[1].is_decode_error
    # Second frame (after host_loss was skipped)
    assert capture_frames[2].device_index == 0
    assert capture_frames[2].host_recv_ns == 180
    assert capture_frames[2].frame.header.sequence == 2
    assert not capture_frames[2].is_decode_error
