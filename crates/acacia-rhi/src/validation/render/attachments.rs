use std::collections::HashSet;

use crate::{
    AttachmentOps, Color, GraphicsCapabilities, GraphicsFeatures, LoadOp, MemoryIntent,
    RenderPassDescriptor, RenderPassPacket, RhiError, RhiResult, StoreOp, TextureFormat,
    TextureFormatFeatures, TextureUsages, TextureViewDimension,
};

use super::super::{
    common::{invalid_descriptor, limit, validate_timestamps},
    resolver::{ResolvedTexture, ResolvedTextureView, ValidationResolver},
};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ResolvedRenderPassAttachments {
    pub colors: Vec<Option<TextureFormat>>,
    pub depth_stencil: Option<TextureFormat>,
    pub sample_count: u32,
    pub extent: [u32; 2],
    pub layers: u32,
    pub multiview_mask: Option<u32>,
}

#[derive(Clone)]
struct AttachmentInfo {
    view: ResolvedTextureView,
    texture: ResolvedTexture,
    extent: [u32; 2],
    sample_count: u32,
    layers: u32,
}

pub fn validate_render_pass_attachments(
    descriptor: &RenderPassDescriptor,
    capabilities: &GraphicsCapabilities,
    resolver: &dyn ValidationResolver,
) -> RhiResult<ResolvedRenderPassAttachments> {
    if descriptor.color_attachments.len() > capabilities.limits.max_color_attachments as usize {
        return Err(limit(
            "max_color_attachments",
            descriptor.color_attachments.len() as u64,
            u64::from(capabilities.limits.max_color_attachments),
        ));
    }

    let mut common: Option<([u32; 2], u32, u32)> = None;
    let mut used = HashSet::new();
    let mut colors = Vec::with_capacity(descriptor.color_attachments.len());
    for attachment in &descriptor.color_attachments {
        let Some(attachment) = attachment else {
            colors.push(None);
            continue;
        };
        validate_color_clear(attachment.ops)?;
        let source = attachment_info(resolver, attachment.view, "color attachment")?;
        validate_color_format(capabilities, &source)?;
        validate_transient_ops(&source.texture, attachment.ops, "color attachment")?;
        register_attachment(&source, &mut used)?;
        merge_common(&mut common, &source)?;
        if let Some(resolve_handle) = attachment.resolve_target {
            let resolve = attachment_info(resolver, resolve_handle, "resolve target")?;
            validate_color_format(capabilities, &resolve)?;
            validate_resolve(capabilities, &source, &resolve)?;
            register_attachment(&resolve, &mut used)?;
        }
        colors.push(Some(source.view.format));
    }

    let depth_stencil = descriptor
        .depth_stencil_attachment
        .map(|attachment| {
            let info = attachment_info(resolver, attachment.view, "depth/stencil attachment")?;
            validate_depth_stencil(&info, attachment.depth_ops, attachment.stencil_ops)?;
            register_attachment(&info, &mut used)?;
            merge_common(&mut common, &info)?;
            Ok::<_, RhiError>(info.view.format)
        })
        .transpose()?;
    let (extent, sample_count, layers) =
        common.ok_or_else(|| invalid("render pass has no attachments"))?;
    validate_multiview(descriptor.multiview_mask, layers, capabilities)?;
    Ok(ResolvedRenderPassAttachments {
        colors,
        depth_stencil,
        sample_count,
        extent,
        layers,
        multiview_mask: descriptor.multiview_mask,
    })
}

pub(super) fn validate_attachments(
    operation: usize,
    packet: &RenderPassPacket,
    capabilities: &GraphicsCapabilities,
    resolver: &dyn ValidationResolver,
) -> RhiResult<ResolvedRenderPassAttachments> {
    let attachments = validate_render_pass_attachments(&packet.descriptor, capabilities, resolver)?;
    validate_timestamps(
        operation,
        packet.descriptor.timestamp_writes,
        capabilities.features,
        resolver,
    )?;
    Ok(attachments)
}

fn attachment_info(
    resolver: &dyn ValidationResolver,
    handle: crate::TextureViewHandle,
    object: &'static str,
) -> RhiResult<AttachmentInfo> {
    let view = resolver.resolve_texture_view(handle)?;
    if view.range.mip_level_count != 1 {
        return Err(invalid(format!(
            "{object} must select exactly one mip level"
        )));
    }
    if !matches!(
        view.dimension,
        TextureViewDimension::D2 | TextureViewDimension::D2Array
    ) {
        return Err(invalid(format!(
            "{object} must use a 2D or 2D-array texture view"
        )));
    }
    let texture = resolver.resolve_texture(view.texture)?;
    if !texture
        .descriptor
        .usage
        .contains(TextureUsages::RENDER_ATTACHMENT)
    {
        return Err(RhiError::UsageMismatch {
            reason: format!("{object} texture lacks RENDER_ATTACHMENT usage"),
        });
    }
    let extent = [view.extent.width, view.extent.height];
    let sample_count = texture.descriptor.sample_count;
    let layers = view.range.array_layer_count;
    Ok(AttachmentInfo {
        view,
        texture,
        extent,
        sample_count,
        layers,
    })
}

fn validate_color_format(
    capabilities: &GraphicsCapabilities,
    info: &AttachmentInfo,
) -> RhiResult<()> {
    let format = capabilities
        .formats
        .iter()
        .find(|candidate| candidate.format == info.view.format)
        .ok_or_else(|| invalid("color attachment format is unavailable"))?;
    if info.view.format.is_depth_stencil()
        || !format
            .allowed_usages
            .contains(TextureUsages::RENDER_ATTACHMENT)
    {
        return Err(invalid("color attachment format is not color-renderable"));
    }
    Ok(())
}

fn validate_depth_stencil(
    info: &AttachmentInfo,
    depth_ops: Option<AttachmentOps<f32>>,
    stencil_ops: Option<AttachmentOps<u32>>,
) -> RhiResult<()> {
    let format = info.view.format;
    if !format.is_depth_stencil() {
        return Err(invalid(
            "depth/stencil attachment format is not depth/stencil",
        ));
    }
    let selected_depth =
        format.has_depth_aspect() && info.view.aspect != crate::TextureAspect::StencilOnly;
    let selected_stencil =
        format.has_stencil_aspect() && info.view.aspect != crate::TextureAspect::DepthOnly;
    if depth_ops.is_none() && stencil_ops.is_none() {
        return Err(invalid("depth/stencil attachment has no operations"));
    }
    if (depth_ops.is_some() && !selected_depth) || (stencil_ops.is_some() && !selected_stencil) {
        return Err(invalid(
            "depth/stencil operations target an aspect absent from the selected view",
        ));
    }
    if info.texture.descriptor.memory == MemoryIntent::TransientAttachment
        && ((selected_depth && depth_ops.is_none()) || (selected_stencil && stencil_ops.is_none()))
    {
        return Err(RhiError::UsageMismatch {
            reason: "transient depth/stencil attachments cannot leave an aspect read-only".into(),
        });
    }
    if let Some(ops) = depth_ops {
        if let LoadOp::Clear(value) = ops.load {
            if !value.is_finite() || !(0.0..=1.0).contains(&value) {
                return Err(invalid(
                    "depth clear value must be finite and between zero and one",
                ));
            }
        }
        validate_transient_ops(&info.texture, ops, "depth attachment")?;
    }
    if let Some(ops) = stencil_ops {
        validate_transient_ops(&info.texture, ops, "stencil attachment")?;
    }
    Ok(())
}

fn validate_resolve(
    capabilities: &GraphicsCapabilities,
    source: &AttachmentInfo,
    destination: &AttachmentInfo,
) -> RhiResult<()> {
    let format = capabilities
        .formats
        .iter()
        .find(|candidate| candidate.format == destination.view.format)
        .ok_or_else(|| invalid("resolve target format is unavailable"))?;
    if source.sample_count <= 1
        || destination.sample_count != 1
        || source.view.format != destination.view.format
        || source.extent != destination.extent
        || source.layers != destination.layers
        || !format
            .features
            .contains(TextureFormatFeatures::MULTISAMPLE_RESOLVE)
    {
        return Err(invalid(
            "resolve source and target formats, extents, layers, or sample counts are incompatible",
        ));
    }
    if destination.texture.descriptor.memory == MemoryIntent::TransientAttachment {
        return Err(RhiError::UsageMismatch {
            reason: "a transient attachment cannot be a resolve target".into(),
        });
    }
    Ok(())
}

fn merge_common(common: &mut Option<([u32; 2], u32, u32)>, info: &AttachmentInfo) -> RhiResult<()> {
    let value = (info.extent, info.sample_count, info.layers);
    if common.is_some_and(|expected| expected != value) {
        return Err(invalid(
            "render attachments must have identical extents, sample counts, and layer counts",
        ));
    }
    *common = Some(value);
    Ok(())
}

fn register_attachment(
    info: &AttachmentInfo,
    used: &mut HashSet<(u64, u32, u32)>,
) -> RhiResult<()> {
    let base_layer = info.view.range.base_array_layer;
    for layer in base_layer..base_layer.saturating_add(info.layers) {
        let key = (
            info.view.texture.to_bits(),
            info.view.range.base_mip_level,
            layer,
        );
        if !used.insert(key) {
            return Err(invalid("render attachment subresources overlap"));
        }
    }
    Ok(())
}

fn validate_multiview(
    mask: Option<u32>,
    layers: u32,
    capabilities: &GraphicsCapabilities,
) -> RhiResult<()> {
    match mask {
        None if layers == 1 => Ok(()),
        None => Err(invalid("array-layer render attachments require multiview")),
        Some(mask) => {
            if !capabilities.features.contains(GraphicsFeatures::MULTIVIEW) {
                return Err(RhiError::RequiredFeatureMissing {
                    feature: "MULTIVIEW",
                });
            }
            let expected = full_multiview_mask(layers)
                .ok_or_else(|| invalid("render attachment layer count is invalid for multiview"))?;
            if mask != expected || layers > capabilities.limits.max_multiview_view_count {
                return Err(invalid(
                    "multiview mask must select every attachment layer within the device limit",
                ));
            }
            Ok(())
        }
    }
}

fn full_multiview_mask(layers: u32) -> Option<u32> {
    match layers {
        0 => None,
        32 => Some(u32::MAX),
        1..=31 => Some((1u32 << layers) - 1),
        _ => None,
    }
}

fn validate_color_clear(ops: AttachmentOps<Color>) -> RhiResult<()> {
    if let LoadOp::Clear(color) = ops.load {
        if ![color.r, color.g, color.b, color.a]
            .into_iter()
            .all(f64::is_finite)
        {
            return Err(invalid("color clear values must be finite"));
        }
    }
    Ok(())
}

fn validate_transient_ops<T: Copy>(
    texture: &ResolvedTexture,
    ops: AttachmentOps<T>,
    object: &'static str,
) -> RhiResult<()> {
    if texture.descriptor.memory == MemoryIntent::TransientAttachment
        && (!matches!(ops.load, LoadOp::Clear(_)) || ops.store != StoreOp::Discard)
    {
        return Err(RhiError::UsageMismatch {
            reason: format!("transient {object} requires clear-load and discard-store operations"),
        });
    }
    Ok(())
}

fn invalid(reason: impl Into<String>) -> RhiError {
    invalid_descriptor("render pass", reason)
}
