//! Shared helpers that write deterministic capture files for tests.
#![allow(dead_code)]

use foci_trace_capture::{CaptureClock, CaptureWriter, HostLoss};

/// Offset of the start timestamps in the capture file header (16 bytes: unix then monotonic).
const FILE_HEADER_TIMESTAMPS: std::ops::Range<usize> = 8..24;

/// One entry of the capture's device table.
#[derive(Debug, Clone)]
pub struct TestDevice {
    /// Device index records refer to.
    pub index: u16,
    /// USB path string.
    pub usb_path: String,
    /// Product string.
    pub product: String,
    /// Serial string.
    pub serial: String,
}

impl TestDevice {
    /// A device with the USB path `001-<index + 2>`.
    pub fn new(index: u16, product: &str, serial: &str) -> Self {
        Self {
            index,
            usb_path: format!("001-{}", index + 2),
            product: product.to_string(),
            serial: serial.to_string(),
        }
    }
}

/// One record after the device tables.
#[derive(Debug, Clone)]
pub enum TestRecord {
    /// Firmware frame bytes received at `host_ns`.
    Frame {
        device: u16,
        host_ns: u64,
        bytes: Vec<u8>,
    },
    /// Host loss counters for an interval ending at `host_ns`.
    HostLoss {
        device: u16,
        interval_start_ns: u64,
        host_ns: u64,
        counts: HostLoss,
    },
}

/// Writes a capture file with `devices` followed by `records` and returns its bytes.
///
/// The file header's start timestamps are zeroed so the output is reproducible.
pub fn write_capture(devices: &[TestDevice], records: &[TestRecord]) -> Vec<u8> {
    let mut buf = Vec::new();
    {
        let clock = CaptureClock::new().expect("create clock");
        let mut writer = CaptureWriter::new(&mut buf, &clock).expect("write header");
        for device in devices {
            writer
                .write_device_table(
                    device.index,
                    1_000 + u64::from(device.index),
                    &device.usb_path,
                    &device.product,
                    &device.serial,
                    &[],
                )
                .expect("write device table");
        }
        for record in records {
            match record {
                TestRecord::Frame {
                    device,
                    host_ns,
                    bytes,
                } => writer
                    .write_firmware_frame(*device, *host_ns, bytes)
                    .expect("write frame"),
                TestRecord::HostLoss {
                    device,
                    interval_start_ns,
                    host_ns,
                    counts,
                } => writer
                    .write_host_loss(*device, *interval_start_ns, *host_ns, *counts)
                    .expect("write host loss"),
            }
        }
    }
    buf[FILE_HEADER_TIMESTAMPS].fill(0);
    buf
}
