//! Metadata trace frame payloads.
//!
//! Metadata frames describe the trace capture configuration, including protocol version, clock
//! frequency, capture rates, firmware identification strings, and source descriptors. They are
//! emitted once at the start of a capture session.

use crate::frame::DecodeError;
use crate::header::FrameHeader;

/// Decoded Metadata frame payload.
///
/// Metadata frames carry capture configuration and firmware identification. When the metadata
/// schema version is supported (currently only schema 1), the payload is fully decoded. When
/// the schema version is not supported, only the schema version itself is preserved.
#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize))]
#[cfg_attr(feature = "serde", serde(untagged))]
pub enum Metadata {
    /// Supported metadata schema (schema 1). Contains all configuration fields.
    Supported(SupportedMetadata),
    /// Unsupported metadata schema version. Only the schema version is preserved to match
    /// the old Python decoder's behavior.
    Unsupported {
        unsupported_metadata_schema_version: u8,
    },
}

/// Fully decoded metadata for supported schemas.
///
/// The fixed header includes clock frequency, capture rates, and skipped-frame counts. This is
/// followed by three variable-length strings (firmware_id, product, serial) and a list of source
/// descriptors, each with a kind, index, and label string.
#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize))]
pub struct SupportedMetadata {
    #[cfg_attr(feature = "serde", serde(rename = "metadata_schema_version"))]
    pub payload_schema: u8,
    pub feature_revision: u8,
    pub source_count: u8,
    pub skipped_sample_counter_count: u8,
    pub clock_freq: u32,
    pub critical_hz: u32,
    pub control_detail_hz: u32,
    pub status_hz: u32,
    pub pre_configuration_elapsed_ms: u32,
    pub pre_configuration_skipped_critical: u32,
    pub pre_configuration_skipped_control_detail: u32,
    pub pre_configuration_skipped_status: u32,
    pub firmware_id: String,
    pub product: String,
    pub serial: String,
    pub sources: Vec<MetadataSource>,
}

/// A source descriptor in a metadata frame.
///
/// Each source has a kind (board, channel, USB), an index within that kind, and a human-readable
/// label string.
#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize))]
pub struct MetadataSource {
    pub source_kind: u8,
    pub source_index: u8,
    pub label: String,
}

impl Metadata {
    /// Decode a Metadata frame payload.
    ///
    /// Returns an error if the payload is too short for the fixed header. If the metadata schema
    /// version is not 1, returns an `Unsupported` variant without attempting to decode the rest
    /// of the payload. For schema 1, decodes the full payload structure and returns an error if
    /// any string length exceeds 31 bytes, if the string data is truncated, or if the source
    /// descriptors are incomplete.
    pub(crate) fn decode(_header: &FrameHeader, payload: &[u8]) -> Result<Self, DecodeError> {
        const FIXED_HEADER_LEN: usize = 36;
        const SUPPORTED_SCHEMA_VERSION: u8 = 1;

        if payload.len() < FIXED_HEADER_LEN {
            return Err(DecodeError::PayloadTooShort {
                frame_type: _header.frame_type,
                need: FIXED_HEADER_LEN,
                got: payload.len(),
            });
        }

        // Check schema version first
        let payload_schema = payload[0];
        if payload_schema != SUPPORTED_SCHEMA_VERSION {
            return Ok(Self::Unsupported {
                unsupported_metadata_schema_version: payload_schema,
            });
        }

        // Decode schema 1 payload
        let feature_revision = payload[1];
        let source_count = payload[2];
        let skipped_sample_counter_count = payload[3];
        let clock_freq = u32::from_le_bytes(payload[4..8].try_into().unwrap());
        let critical_hz = u32::from_le_bytes(payload[8..12].try_into().unwrap());
        let control_detail_hz = u32::from_le_bytes(payload[12..16].try_into().unwrap());
        let status_hz = u32::from_le_bytes(payload[16..20].try_into().unwrap());
        let pre_configuration_elapsed_ms = u32::from_le_bytes(payload[20..24].try_into().unwrap());
        let pre_configuration_skipped_critical =
            u32::from_le_bytes(payload[24..28].try_into().unwrap());
        let pre_configuration_skipped_control_detail =
            u32::from_le_bytes(payload[28..32].try_into().unwrap());
        let pre_configuration_skipped_status =
            u32::from_le_bytes(payload[32..36].try_into().unwrap());

        // Variable-length strings
        let (firmware_id, offset) = read_string(payload, FIXED_HEADER_LEN)?;
        let (product, offset) = read_string(payload, offset)?;
        let (serial, mut offset) = read_string(payload, offset)?;

        // Source descriptors
        let mut sources = Vec::with_capacity(source_count as usize);
        for _ in 0..source_count {
            if offset + 3 > payload.len() {
                return Err(DecodeError::PayloadTooShort {
                    frame_type: _header.frame_type,
                    need: offset + 3,
                    got: payload.len(),
                });
            }

            let source_kind = payload[offset];
            let source_index = payload[offset + 1];
            let label_len = payload[offset + 2];
            offset += 3;

            if label_len > 31 {
                return Err(DecodeError::PayloadTooShort {
                    frame_type: _header.frame_type,
                    need: offset + label_len as usize,
                    got: payload.len(),
                });
            }

            let end = offset + label_len as usize;
            if end > payload.len() {
                return Err(DecodeError::PayloadTooShort {
                    frame_type: _header.frame_type,
                    need: end,
                    got: payload.len(),
                });
            }

            let label = String::from_utf8(payload[offset..end].to_vec()).map_err(|_| {
                DecodeError::PayloadTooShort {
                    frame_type: _header.frame_type,
                    need: end,
                    got: payload.len(),
                }
            })?;

            sources.push(MetadataSource {
                source_kind,
                source_index,
                label,
            });

            offset = end;
        }

        Ok(Self::Supported(SupportedMetadata {
            payload_schema,
            feature_revision,
            source_count,
            skipped_sample_counter_count,
            clock_freq,
            critical_hz,
            control_detail_hz,
            status_hz,
            pre_configuration_elapsed_ms,
            pre_configuration_skipped_critical,
            pre_configuration_skipped_control_detail,
            pre_configuration_skipped_status,
            firmware_id,
            product,
            serial,
            sources,
        }))
    }
}

/// Read a length-prefixed UTF-8 string from the payload.
///
/// Returns the decoded string and the offset immediately following the string data.
fn read_string(payload: &[u8], offset: usize) -> Result<(String, usize), DecodeError> {
    if offset >= payload.len() {
        return Err(DecodeError::PayloadTooShort {
            frame_type: 5, // FRAME_TYPE_METADATA
            need: offset + 1,
            got: payload.len(),
        });
    }

    let len = payload[offset] as usize;
    if len > 31 {
        return Err(DecodeError::PayloadTooShort {
            frame_type: 5,
            need: offset + 1 + len,
            got: payload.len(),
        });
    }

    let start = offset + 1;
    let end = start + len;

    if end > payload.len() {
        return Err(DecodeError::PayloadTooShort {
            frame_type: 5,
            need: end,
            got: payload.len(),
        });
    }

    let s = String::from_utf8(payload[start..end].to_vec()).map_err(|_| {
        DecodeError::PayloadTooShort {
            frame_type: 5,
            need: end,
            got: payload.len(),
        }
    })?;

    Ok((s, end))
}
