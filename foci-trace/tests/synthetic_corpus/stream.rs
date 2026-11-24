//! A per-device frame stream and a motion-stroke generator for the synthetic corpus.

use foci_trace_analysis::test_support::{
    ControlDetailFields, ControlStateFields, CriticalFields, CurrentPathFields, EventFields,
    FRAME_TYPE_CONTROL_DETAIL, FRAME_TYPE_CONTROL_STATE, FRAME_TYPE_CRITICAL,
    FRAME_TYPE_CURRENT_PATH, FRAME_TYPE_EVENT, FRAME_TYPE_METADATA, FRAME_TYPE_STATUS,
    FrameBuilder, MetadataFields, MetadataSourceFields, SOURCE_INDEX_NA, SOURCE_KIND_BOARD,
    SOURCE_KIND_FOCI, StatusFields, control_detail, control_state, critical, current_path, event,
    metadata, status,
};

use crate::support::TestRecord;

/// Device clock of the synthetic captures (1 MHz keeps tick values small).
pub const CLOCK_HZ: u32 = 1_000_000;
/// Host nanoseconds per device tick at `CLOCK_HZ`.
const NS_PER_TICK: u64 = 1_000;

/// Frames of one device in capture order, with the sequence, boot and host clock kept for it.
pub struct Stream {
    device: u16,
    version: u8,
    boot_id: u32,
    sequence: u32,
    next_flags: u8,
    host_base_ns: u64,
    records: Vec<TestRecord>,
}

impl Stream {
    /// Starts a stream for `device` at protocol `version`, boot 1, sequence 0.
    pub fn new(device: u16, version: u8) -> Self {
        Self {
            device,
            version,
            boot_id: 1,
            sequence: 0,
            next_flags: 0,
            host_base_ns: 1_000_000_000,
            records: Vec::new(),
        }
    }

    /// The records written so far.
    pub fn into_records(self) -> Vec<TestRecord> {
        self.records
    }

    /// Host receive time of a frame stamped `ticks`, within the current boot.
    pub fn host_ns(&self, ticks: u64) -> u64 {
        self.host_base_ns + ticks * NS_PER_TICK
    }

    fn push_frame(&mut self, frame_type: u8, source: (u8, u8), ticks: u64, payload: Vec<u8>) {
        let bytes = FrameBuilder::new(self.version, frame_type)
            .source(source.0, source.1)
            .sequence(self.sequence)
            .ticks(ticks)
            .boot_id(self.boot_id)
            .flags(self.next_flags)
            .payload(payload)
            .build();
        self.next_flags = 0;
        self.sequence = self.sequence.wrapping_add(1);
        self.records.push(TestRecord::Frame {
            device: self.device,
            host_ns: self.host_ns(ticks),
            bytes,
        });
    }

    /// Sets the header flags of the next frame only.
    pub fn flag_next(&mut self, flags: u8) {
        self.next_flags = flags;
    }

    /// Sets the sequence number of the next frame.
    pub fn set_sequence(&mut self, sequence: u32) {
        self.sequence = sequence;
    }

    /// Advances the sequence number, leaving `missing` frames absent.
    pub fn skip_sequence(&mut self, missing: u32) {
        self.sequence = self.sequence.wrapping_add(missing);
    }

    /// Starts a new boot: next boot id, sequence 0, host clock after everything so far.
    pub fn reboot(&mut self, last_ticks: u64) {
        self.host_base_ns = self.host_ns(last_ticks) + 1_000_000_000;
        self.boot_id += 1;
        self.sequence = 0;
    }

    /// Appends a metadata frame for the standard board and one FOC channel per entry of `channels`.
    pub fn metadata(&mut self, ticks: u64, product: &str, serial: &str, channels: &[u8]) {
        let mut sources = vec![MetadataSourceFields {
            source_kind: SOURCE_KIND_BOARD,
            source_index: SOURCE_INDEX_NA,
            label: "board".into(),
        }];
        sources.extend(channels.iter().map(|&index| MetadataSourceFields {
            source_kind: SOURCE_KIND_FOCI,
            source_index: index,
            label: format!("channel{index}"),
        }));
        let fields = MetadataFields {
            feature_revision: 1,
            clock_freq: CLOCK_HZ,
            critical_hz: 500,
            control_detail_hz: 100,
            status_hz: 10,
            firmware_id: "synthetic".into(),
            product: product.into(),
            serial: serial.into(),
            sources,
            ..MetadataFields::default()
        };
        let payload = metadata(&fields);
        self.push_frame(
            FRAME_TYPE_METADATA,
            (SOURCE_KIND_BOARD, SOURCE_INDEX_NA),
            ticks,
            payload,
        );
    }

    /// Appends a critical frame of FOC channel `channel`.
    pub fn critical(&mut self, channel: u8, ticks: u64, fields: &CriticalFields) {
        self.push_frame(
            FRAME_TYPE_CRITICAL,
            (SOURCE_KIND_FOCI, channel),
            ticks,
            critical(fields),
        );
    }

    /// Appends a control-detail frame of FOC channel `channel`.
    pub fn control_detail(&mut self, channel: u8, ticks: u64, fields: &ControlDetailFields) {
        let payload = control_detail(fields);
        self.push_frame(
            FRAME_TYPE_CONTROL_DETAIL,
            (SOURCE_KIND_FOCI, channel),
            ticks,
            payload,
        );
    }

    /// Appends a current-path frame of FOC channel `channel`.
    pub fn current_path(&mut self, channel: u8, ticks: u64, fields: &CurrentPathFields) {
        let payload = current_path(fields);
        self.push_frame(
            FRAME_TYPE_CURRENT_PATH,
            (SOURCE_KIND_FOCI, channel),
            ticks,
            payload,
        );
    }

    /// Appends a control-state frame of FOC channel `channel`.
    pub fn control_state(&mut self, channel: u8, ticks: u64, fields: &ControlStateFields) {
        let payload = control_state(fields);
        self.push_frame(
            FRAME_TYPE_CONTROL_STATE,
            (SOURCE_KIND_FOCI, channel),
            ticks,
            payload,
        );
    }

    /// Appends a status frame from `source` (kind, index).
    pub fn status(&mut self, source: (u8, u8), ticks: u64, fields: &StatusFields) {
        let payload = status(self.version, fields);
        self.push_frame(FRAME_TYPE_STATUS, source, ticks, payload);
    }

    /// Appends a board status frame (source board, index 255).
    pub fn board_status(&mut self, ticks: u64, dropped_events: u32, pressure: u32) {
        let fields = StatusFields {
            dropped_event_log_count: dropped_events,
            trace_deadline_pressure_count: pressure,
            max_spi_sample_cycles: 90_000,
            ..StatusFields::default()
        };
        self.status((SOURCE_KIND_BOARD, SOURCE_INDEX_NA), ticks, &fields);
    }

    /// Appends an event frame of `subsystem` and `event_id` with up to four arguments.
    pub fn event(&mut self, ticks: u64, subsystem: u8, event_id: u16, args: &[i32]) {
        let mut padded = [0; 4];
        padded[..args.len()].copy_from_slice(args);
        let fields = EventFields {
            level: 1,
            subsystem_id: subsystem,
            event_id,
            arg_count: args.len() as u8,
            args: padded,
        };
        self.push_frame(
            FRAME_TYPE_EVENT,
            (SOURCE_KIND_BOARD, SOURCE_INDEX_NA),
            ticks,
            event(&fields),
        );
    }

    /// Appends a frame of `frame_type` with an explicit payload (for malformed payloads).
    pub fn custom(&mut self, frame_type: u8, source: (u8, u8), ticks: u64, payload: Vec<u8>) {
        self.push_frame(frame_type, source, ticks, payload);
    }
}
