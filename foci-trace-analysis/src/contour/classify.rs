//! Contour error classification from along-path and cross-path RMS.

use crate::phase::PostDiscriminator;

/// Share of the along-path RMS at or below which cross error is negligible.
pub const ALONG_DOMINANT_CROSS_RATIO: f64 = 0.25;
/// Share of the along-path RMS at or above which cross error dominates the contour.
pub const CROSS_DOMINANT_CROSS_RATIO: f64 = 0.5;

/// What a contour segment's error looks like.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ContourClass {
    /// Trace gaps make the segment unusable.
    Inconclusive,
    /// The loop was still active after the move.
    EndpointLoopActive,
    /// Error is mostly along the path.
    AlongPathLag,
    /// Error is mostly across the path.
    CrossPathContour,
    /// Neither dominates.
    Mixed,
    /// Mixed error, but the loop was quiet after the move.
    PassiveSettlingPlausible,
}

impl ContourClass {
    /// The name the reports use.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Inconclusive => "inconclusive",
            Self::EndpointLoopActive => "endpoint_loop_active",
            Self::AlongPathLag => "along_path_lag",
            Self::CrossPathContour => "cross_path_contour",
            Self::Mixed => "mixed",
            Self::PassiveSettlingPlausible => "passive_settling_plausible",
        }
    }
}

/// Classify geometric path error without trace-quality or settling caveats.
///
/// Returns one of `AlongPathLag`, `CrossPathContour` or `Mixed`.
pub fn classify_path_shape(along_rms: f64, cross_rms: f64) -> ContourClass {
    if along_rms != 0.0 && cross_rms <= along_rms * ALONG_DOMINANT_CROSS_RATIO {
        ContourClass::AlongPathLag
    } else if (along_rms == 0.0 && cross_rms != 0.0)
        || (along_rms != 0.0 && cross_rms >= along_rms * CROSS_DOMINANT_CROSS_RATIO)
    {
        ContourClass::CrossPathContour
    } else {
        ContourClass::Mixed
    }
}

/// Classify a contour phase from its RMS errors, trace-gap flag and post-move loop state.
pub fn classify_phase(
    along_rms: f64,
    cross_rms: f64,
    trace_gap: bool,
    post_discriminator: Option<PostDiscriminator>,
) -> ContourClass {
    if trace_gap {
        return ContourClass::Inconclusive;
    }
    if post_discriminator == Some(PostDiscriminator::LoopActive) {
        return ContourClass::EndpointLoopActive;
    }
    let shape = classify_path_shape(along_rms, cross_rms);
    if shape != ContourClass::Mixed {
        return shape;
    }
    if post_discriminator == Some(PostDiscriminator::SettlingPossible) {
        return ContourClass::PassiveSettlingPlausible;
    }
    shape
}
