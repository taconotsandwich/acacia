use crate::{GraphicsCapabilities, GraphicsFeatures, ObjectKind, RenderPassPacket, RhiResult};

use super::super::common::{invalid, require_feature, require_live, validate_timestamps};

pub(super) fn validate_attachments(
    operation: usize,
    packet: &RenderPassPacket,
    capabilities: &GraphicsCapabilities,
) -> RhiResult<()> {
    if packet.descriptor.color_attachments.len()
        > capabilities.limits.max_color_attachments as usize
    {
        return Err(invalid(
            operation,
            None,
            "color attachment count exceeds the device limit",
        ));
    }
    validate_timestamps(
        operation,
        packet.descriptor.timestamp_writes,
        capabilities.features,
    )?;
    if let Some(mask) = packet.descriptor.multiview_mask {
        require_feature(
            operation,
            None,
            capabilities.features,
            GraphicsFeatures::MULTIVIEW,
            "MULTIVIEW",
        )?;
        if mask == 0 || mask.count_ones() > capabilities.limits.max_multiview_view_count {
            return Err(invalid(operation, None, "multiview mask is invalid"));
        }
    }
    for attachment in packet.descriptor.color_attachments.iter().flatten() {
        require_live(operation, None, ObjectKind::TextureView, attachment.view)?;
        if let Some(resolve) = attachment.resolve_target {
            require_live(operation, None, ObjectKind::TextureView, resolve)?;
        }
    }
    if let Some(attachment) = packet.descriptor.depth_stencil_attachment {
        require_live(operation, None, ObjectKind::TextureView, attachment.view)?;
    }
    if let Some(query_set) = packet.descriptor.occlusion_query_set {
        require_live(operation, None, ObjectKind::QuerySet, query_set)?;
    }
    Ok(())
}
