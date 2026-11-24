//! Test-only builders for FOCI trace frames.
//!
//! The builders construct header and payload bytes from the layouts in `foci-trace-proto` and the
//! firmware `trace/stream.rs`, so tests and the synthetic corpus do not depend on a capture.
//! Enabled by the `test-support` cargo feature.

mod header;
mod payloads;

pub use header::{
    FLAG_DROP_GAP_BEFORE_THIS_FRAME, FLAG_PAYLOAD_TRUNCATED, FRAME_TYPE_CONTROL_DETAIL,
    FRAME_TYPE_CONTROL_STATE, FRAME_TYPE_CRITICAL, FRAME_TYPE_CURRENT_PATH, FRAME_TYPE_EVENT,
    FRAME_TYPE_METADATA, FRAME_TYPE_STATUS, FrameBuilder, SOURCE_INDEX_NA, SOURCE_KIND_BOARD,
    SOURCE_KIND_FOCI, SOURCE_KIND_USB,
};
pub use payloads::{
    ControlDetailFields, ControlStateFields, CriticalFields, CurrentPathFields, EventFields,
    MetadataFields, MetadataSourceFields, StatusFields, control_detail, control_state, critical,
    current_path, event, metadata, status,
};
