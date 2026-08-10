use std::collections::HashSet;

use acacia_rhi::{
    AttachmentOps, Color, LoadOp, MemoryIntent, RenderPassDescriptor, RhiError, RhiResult, StoreOp,
    TextureFormat, TextureFormatFeatures, TextureUsages, TextureViewDimension,
};

use crate::{
    device::{NativeTexture, NativeTextureView, WgpuDevice},
    formats::texture_format,
};

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct RenderPassSignature {
    pub(crate) colors: Vec<Option<TextureFormat>>,
    pub(crate) depth_stencil: Option<TextureFormat>,
    pub(crate) sample_count: u32,
    pub(crate) multiview_mask: Option<u32>,
    pub(crate) extent: [u32; 2],
}

#[derive(Clone)]
struct AttachmentInfo {
    view: NativeTextureView,
    texture: NativeTexture,
    extent: [u32; 2],
    sample_count: u32,
    layers: u32,
}

pub(crate) fn validate_render_pass_attachments(
    owner: &WgpuDevice,
    descriptor: &RenderPassDescriptor,
) -> RhiResult<RenderPassSignature> {
    if descriptor.color_attachments.len()
        > owner.info.capabilities.limits.max_color_attachments as usize
    {
        return Err(RhiError::LimitExceeded {
            name: "max_color_attachments",
            required: descriptor.color_attachments.len() as u64,
            supported: u64::from(owner.info.capabilities.limits.max_color_attachments),
        });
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
        let source = attachment_info(owner, attachment.view, "color attachment")?;
        validate_color_format(owner, &source)?;
        validate_transient_ops(&source.texture, attachment.ops, "color attachment")?;
        register_attachment(&source, &mut used)?;
        merge_common(&mut common, &source)?;
        if let Some(resolve_handle) = attachment.resolve_target {
            let resolve = attachment_info(owner, resolve_handle, "resolve target")?;
            validate_color_format(owner, &resolve)?;
            validate_resolve(owner, &source, &resolve)?;
            register_attachment(&resolve, &mut used)?;
        }
        colors.push(Some(source.view.format));
    }

    let depth_stencil = descriptor
        .depth_stencil_attachment
        .map(|attachment| {
            let info = attachment_info(owner, attachment.view, "depth/stencil attachment")?;
            validate_depth_stencil(&info, attachment.depth_ops, attachment.stencil_ops)?;
            register_attachment(&info, &mut used)?;
            merge_common(&mut common, &info)?;
            Ok::<_, RhiError>(info.view.format)
        })
        .transpose()?;
    let (extent, sample_count, layers) =
        common.ok_or_else(|| invalid("render pass has no attachments"))?;
    validate_multiview(owner, descriptor.multiview_mask, layers)?;
    Ok(RenderPassSignature {
        colors,
        depth_stencil,
        sample_count,
        multiview_mask: descriptor.multiview_mask,
        extent,
    })
}

fn attachment_info(
    owner: &WgpuDevice,
    handle: acacia_rhi::TextureViewHandle,
    object: &'static str,
) -> RhiResult<AttachmentInfo> {
    let view = owner.texture_views.lock().get_cloned(handle)?;
    let texture = owner.textures.lock().get_cloned(view.texture)?;
    if view.mip_level_count != 1 {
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
    if !texture
        .descriptor
        .usage
        .contains(TextureUsages::RENDER_ATTACHMENT)
    {
        return Err(RhiError::UsageMismatch {
            reason: format!("{object} texture lacks RENDER_ATTACHMENT usage"),
        });
    }
    let mip = view.descriptor.base_mip_level;
    Ok(AttachmentInfo {
        extent: [
            (texture.descriptor.size.width >> mip).max(1),
            (texture.descriptor.size.height >> mip).max(1),
        ],
        sample_count: texture.descriptor.sample_count,
        layers: view.array_layer_count,
        view,
        texture,
    })
}

fn validate_color_format(owner: &WgpuDevice, info: &AttachmentInfo) -> RhiResult<()> {
    let native = texture_format(info.view.format);
    let capabilities = owner
        .info
        .capabilities
        .formats
        .iter()
        .find(|candidate| candidate.format == info.view.format)
        .ok_or_else(|| invalid("color attachment format is unavailable"))?;
    if native.is_depth_stencil_format()
        || !capabilities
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
    let format = texture_format(info.view.format);
    if !format.is_depth_stencil_format() {
        return Err(invalid(
            "depth/stencil attachment format is not depth/stencil",
        ));
    }
    let selected_depth = format.has_depth_aspect()
        && info.view.descriptor.aspect != acacia_rhi::TextureAspect::StencilOnly;
    let selected_stencil = format.has_stencil_aspect()
        && info.view.descriptor.aspect != acacia_rhi::TextureAspect::DepthOnly;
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
    owner: &WgpuDevice,
    source: &AttachmentInfo,
    destination: &AttachmentInfo,
) -> RhiResult<()> {
    let format = owner
        .info
        .capabilities
        .formats
        .iter()
        .find(|candidate| candidate.format == destination.view.format)
        .ok_or_else(|| invalid("resolve target format is unavailable"))?;
    if source.sample_count == 1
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
    let base_layer = info.view.descriptor.base_array_layer;
    for layer in base_layer..base_layer.saturating_add(info.layers) {
        let key = (
            info.view.texture.to_bits(),
            info.view.descriptor.base_mip_level,
            layer,
        );
        if !used.insert(key) {
            return Err(invalid("render attachment subresources overlap"));
        }
    }
    Ok(())
}

fn validate_multiview(owner: &WgpuDevice, mask: Option<u32>, layers: u32) -> RhiResult<()> {
    match mask {
        None if layers == 1 => Ok(()),
        None => Err(invalid("array-layer render attachments require multiview")),
        Some(mask) => {
            if !owner
                .info
                .capabilities
                .features
                .contains(acacia_rhi::GraphicsFeatures::MULTIVIEW)
            {
                return Err(RhiError::RequiredFeatureMissing {
                    feature: "MULTIVIEW",
                });
            }
            let expected = full_multiview_mask(layers)
                .ok_or_else(|| invalid("render attachment layer count is invalid for multiview"))?;
            if mask != expected || layers > owner.info.capabilities.limits.max_multiview_view_count
            {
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
    texture: &NativeTexture,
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
    RhiError::InvalidDescriptor {
        object: "render pass",
        reason: reason.into(),
    }
}

#[cfg(test)]
mod tests {
    use super::full_multiview_mask;

    #[test]
    fn multiview_masks_are_full_and_bounded() {
        assert_eq!(full_multiview_mask(1), Some(1));
        assert_eq!(full_multiview_mask(4), Some(15));
        assert_eq!(full_multiview_mask(32), Some(u32::MAX));
        assert_eq!(full_multiview_mask(33), None);
    }
}
