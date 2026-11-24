//! CoreXY contour lines.

use crate::Report;

/// Append the contour mapping and one line per paired contour segment.
pub fn render(report: &Report, lines: &mut Vec<String>) {
    if let Some(selectors) = &report.corexy {
        lines.push(format!(
            "contour_mapping plus={} minus={}",
            selectors.plus, selectors.minus
        ));
    }
    for segment in &report.contour_segments {
        lines.push(format!(
            "contour{} samples={} duration={:.3}s delta_xy={:.1},{:.1} along_rms={:.1} \
             along_peak={:.1} cross_rms={:.1} cross_peak={:.1} final={:.1},{:.1} \
             path_class={} class={} position_gap={} support_gap={} post={} pair_gap={:.3}ms",
            segment.segment_index,
            segment.samples,
            segment.duration_s,
            segment.delta_x,
            segment.delta_y,
            segment.along_rms,
            segment.along_peak,
            segment.cross_rms,
            segment.cross_peak,
            segment.final_along,
            segment.final_cross,
            segment.path_classification.as_str(),
            segment.classification.as_str(),
            u8::from(segment.position_trace_gap),
            u8::from(segment.support_trace_gap),
            segment
                .post_discriminator
                .map_or("n/a", |value| value.as_str()),
            segment.max_pair_delta_ms,
        ));
    }
}
