use acacia_rhi::{
    AddressMode, BindGroupDescriptor, BindGroupLayoutDescriptor, BindingResource, BindingType,
    BufferDescriptor, BufferUsages, FilterMode, GraphicsCapabilities, GraphicsFeatures,
    MemoryIntent, MipmapFilterMode, RhiError, RhiResult, SamplerBorderColor, SamplerDescriptor,
    TextureDescriptor, TextureDimension, TextureFormat, TextureFormatFeatures, TextureUsages,
    TextureViewDescriptor, TextureViewDimension,
};

use crate::formats::texture_format;

pub(crate) fn validate_buffer_descriptor(
    descriptor: &BufferDescriptor,
    capabilities: &GraphicsCapabilities,
) -> RhiResult<()> {
    if descriptor.size == 0 || descriptor.usage.is_empty() {
        return Err(invalid("buffer", "size and usage must be nonzero"));
    }
    if descriptor.size > capabilities.limits.max_buffer_size {
        return Err(RhiError::LimitExceeded {
            name: "max_buffer_size",
            required: descriptor.size,
            supported: capabilities.limits.max_buffer_size,
        });
    }
    validate_mapped_buffer_descriptor(descriptor)?;
    if descriptor.memory == MemoryIntent::TransientAttachment {
        return Err(invalid(
            "buffer",
            "transient attachment memory is only valid for textures",
        ));
    }
    Ok(())
}

fn validate_mapped_buffer_descriptor(descriptor: &BufferDescriptor) -> RhiResult<()> {
    if !descriptor.usage.contains(BufferUsages::MAP_READ) {
        return Ok(());
    }
    if !(BufferUsages::MAP_READ | BufferUsages::COPY_DST).contains(descriptor.usage) {
        return Err(invalid(
            "buffer",
            "MAP_READ may only be combined with COPY_DST",
        ));
    }
    if descriptor.memory != MemoryIntent::CpuReadback {
        return Err(invalid(
            "buffer",
            "MAP_READ requires CpuReadback memory intent",
        ));
    }
    Ok(())
}

pub(crate) fn validate_texture_descriptor(
    descriptor: &TextureDescriptor,
    capabilities: &GraphicsCapabilities,
) -> RhiResult<()> {
    if descriptor.size.width == 0
        || descriptor.size.height == 0
        || descriptor.size.depth_or_array_layers == 0
        || descriptor.mip_level_count == 0
        || descriptor.sample_count == 0
        || descriptor.usage.is_empty()
    {
        return Err(invalid(
            "texture",
            "extent, mip count, sample count, and usage must be nonzero",
        ));
    }
    let limits = &capabilities.limits;
    let extent_valid = match descriptor.dimension {
        TextureDimension::D1 => {
            descriptor.size.width <= limits.max_texture_dimension_1d
                && descriptor.size.height == 1
                && descriptor.size.depth_or_array_layers == 1
        }
        TextureDimension::D2 => {
            descriptor.size.width <= limits.max_texture_dimension_2d
                && descriptor.size.height <= limits.max_texture_dimension_2d
                && descriptor.size.depth_or_array_layers <= limits.max_texture_array_layers
        }
        TextureDimension::D3 => {
            descriptor.size.width <= limits.max_texture_dimension_3d
                && descriptor.size.height <= limits.max_texture_dimension_3d
                && descriptor.size.depth_or_array_layers <= limits.max_texture_dimension_3d
        }
    };
    if !extent_valid {
        return Err(invalid(
            "texture",
            "extent is invalid for the texture dimension or device limits",
        ));
    }
    let maximum_dimension = descriptor.size.width.max(descriptor.size.height).max(
        if descriptor.dimension == TextureDimension::D3 {
            descriptor.size.depth_or_array_layers
        } else {
            1
        },
    );
    let maximum_mips = u32::BITS - maximum_dimension.leading_zeros();
    if descriptor.mip_level_count > maximum_mips
        || (descriptor.sample_count > 1 && descriptor.mip_level_count != 1)
    {
        return Err(invalid("texture", "mip level count is invalid"));
    }
    if descriptor.sample_count > 1
        && (descriptor.dimension != TextureDimension::D2
            || descriptor.size.depth_or_array_layers != 1
            || descriptor.usage.intersects(
                TextureUsages::COPY_SRC | TextureUsages::COPY_DST | TextureUsages::STORAGE_BINDING,
            )
            || !descriptor.usage.contains(TextureUsages::RENDER_ATTACHMENT))
    {
        return Err(invalid(
            "texture",
            "multisampled textures must be single-layer 2D render attachments without copy or storage usage",
        ));
    }
    let format = capabilities
        .formats
        .iter()
        .find(|value| value.format == descriptor.format)
        .ok_or_else(|| invalid("texture", "format is not reported by the device"))?;
    if !format.allowed_usages.contains(descriptor.usage) {
        return Err(RhiError::UsageMismatch {
            reason: "texture format does not support every requested usage".into(),
        });
    }
    let sample_feature = match descriptor.sample_count {
        1 => None,
        2 => Some(TextureFormatFeatures::MULTISAMPLE_X2),
        4 => Some(TextureFormatFeatures::MULTISAMPLE_X4),
        8 => Some(TextureFormatFeatures::MULTISAMPLE_X8),
        16 => Some(TextureFormatFeatures::MULTISAMPLE_X16),
        _ => return Err(invalid("texture", "sample count is unsupported")),
    };
    if sample_feature.is_some_and(|feature| !format.features.contains(feature)) {
        return Err(invalid(
            "texture",
            "format does not support the requested sample count",
        ));
    }
    let base_format = texture_format(descriptor.format).remove_srgb_suffix();
    let native_format = texture_format(descriptor.format);
    let (width_multiple, height_multiple) = native_format.size_multiple_requirement();
    if !descriptor.size.width.is_multiple_of(width_multiple)
        || !descriptor.size.height.is_multiple_of(height_multiple)
    {
        return Err(invalid(
            "texture",
            "texture dimensions do not satisfy the format block-size requirements",
        ));
    }
    if native_format.is_compressed() && descriptor.dimension == TextureDimension::D3 {
        return Err(invalid(
            "texture",
            "compressed 3D textures require sliced-3D features outside the RHI contract",
        ));
    }
    if descriptor
        .view_formats
        .iter()
        .any(|format| texture_format(*format).remove_srgb_suffix() != base_format)
    {
        return Err(invalid(
            "texture",
            "view formats must be sRGB variants of the texture format",
        ));
    }
    Ok(())
}

pub(crate) fn validate_sampler_descriptor(
    descriptor: &SamplerDescriptor,
    features: GraphicsFeatures,
) -> RhiResult<()> {
    if !descriptor.lod_min_clamp.is_finite()
        || !descriptor.lod_max_clamp.is_finite()
        || descriptor.lod_min_clamp < 0.0
        || descriptor.lod_min_clamp > descriptor.lod_max_clamp
        || descriptor.max_anisotropy == 0
    {
        return Err(invalid("sampler", "LOD range or anisotropy is invalid"));
    }
    if descriptor.max_anisotropy != 1
        && (descriptor.mag_filter != FilterMode::Linear
            || descriptor.min_filter != FilterMode::Linear
            || descriptor.mipmap_filter != MipmapFilterMode::Linear)
    {
        return Err(invalid(
            "sampler",
            "anisotropic sampling requires every filter to be linear",
        ));
    }
    let uses_border = [
        descriptor.address_mode_u,
        descriptor.address_mode_v,
        descriptor.address_mode_w,
    ]
    .contains(&AddressMode::ClampToBorder);
    if uses_border && !features.contains(GraphicsFeatures::ADDRESS_MODE_CLAMP_TO_BORDER) {
        return Err(RhiError::RequiredFeatureMissing {
            feature: "ADDRESS_MODE_CLAMP_TO_BORDER",
        });
    }
    if descriptor.border_color == Some(SamplerBorderColor::Zero)
        && !features.contains(GraphicsFeatures::ADDRESS_MODE_CLAMP_TO_ZERO)
    {
        return Err(RhiError::RequiredFeatureMissing {
            feature: "ADDRESS_MODE_CLAMP_TO_ZERO",
        });
    }
    Ok(())
}

pub(crate) struct ValidatedTextureView {
    pub(crate) format: TextureFormat,
    pub(crate) dimension: TextureViewDimension,
    pub(crate) mip_level_count: u32,
    pub(crate) array_layer_count: u32,
}

pub(crate) fn validate_texture_view(
    view: &TextureViewDescriptor,
    texture: &TextureDescriptor,
) -> RhiResult<ValidatedTextureView> {
    let mip_count = view
        .mip_level_count
        .unwrap_or(texture.mip_level_count.saturating_sub(view.base_mip_level));
    let layer_count = if texture.dimension == TextureDimension::D3 {
        1
    } else {
        view.array_layer_count.unwrap_or(
            texture
                .size
                .depth_or_array_layers
                .saturating_sub(view.base_array_layer),
        )
    };
    if mip_count == 0
        || layer_count == 0
        || view
            .base_mip_level
            .checked_add(mip_count)
            .is_none_or(|end| end > texture.mip_level_count)
        || view
            .base_array_layer
            .checked_add(layer_count)
            .is_none_or(|end| end > texture.size.depth_or_array_layers)
    {
        return Err(invalid(
            "texture view",
            "mip or array-layer range is out of bounds",
        ));
    }
    let format = view.format.unwrap_or(texture.format);
    if format != texture.format && !texture.view_formats.contains(&format) {
        return Err(invalid(
            "texture view",
            "format is not declared by the texture",
        ));
    }
    if texture_format(format)
        .aspect_specific_format(crate::formats::texture_aspect(view.aspect))
        .is_none()
    {
        return Err(invalid(
            "texture view",
            "aspect is invalid for the view format",
        ));
    }
    let dimension = view.dimension.unwrap_or(match texture.dimension {
        TextureDimension::D1 => TextureViewDimension::D1,
        TextureDimension::D2 if layer_count == 1 => TextureViewDimension::D2,
        TextureDimension::D2 => TextureViewDimension::D2Array,
        TextureDimension::D3 => TextureViewDimension::D3,
    });
    let dimension_valid = match (texture.dimension, dimension) {
        (TextureDimension::D1, TextureViewDimension::D1) => {
            view.base_array_layer == 0 && layer_count == 1
        }
        (TextureDimension::D2, TextureViewDimension::D2) => layer_count == 1,
        (TextureDimension::D2, TextureViewDimension::D2Array) => true,
        (TextureDimension::D2, TextureViewDimension::Cube) => {
            layer_count == 6 && texture.size.width == texture.size.height
        }
        (TextureDimension::D2, TextureViewDimension::CubeArray) => {
            layer_count.is_multiple_of(6) && texture.size.width == texture.size.height
        }
        (TextureDimension::D3, TextureViewDimension::D3) => {
            view.base_array_layer == 0 && view.array_layer_count.is_none()
        }
        _ => false,
    };
    if !dimension_valid {
        return Err(invalid(
            "texture view",
            "view dimension or array-layer range is incompatible with the texture",
        ));
    }
    Ok(ValidatedTextureView {
        format,
        dimension,
        mip_level_count: mip_count,
        array_layer_count: layer_count,
    })
}

pub(crate) fn validate_bind_group_shape(
    value: &BindGroupDescriptor,
    layout: &BindGroupLayoutDescriptor,
) -> RhiResult<()> {
    if value.entries.len() != layout.entries.len() {
        return Err(invalid("bind group", "entry count differs from its layout"));
    }
    for entry in &value.entries {
        let expected = layout
            .entries
            .iter()
            .find(|candidate| candidate.binding == entry.binding)
            .ok_or_else(|| invalid("bind group", "entry binding is absent from its layout"))?;
        let (actual_class, actual_count) = binding_resource_shape(&entry.resource);
        if binding_type_class(expected.ty) != actual_class {
            return Err(invalid(
                "bind group",
                "resource kind differs from its layout binding type",
            ));
        }
        if expected.count.map(|count| count as usize) != actual_count {
            return Err(invalid(
                "bind group",
                "resource array shape differs from its layout",
            ));
        }
    }
    Ok(())
}

pub(crate) fn ensure_unique_bindings(
    values: impl Iterator<Item = u32>,
    object: &'static str,
) -> RhiResult<()> {
    let mut seen = std::collections::BTreeSet::new();
    if values.into_iter().all(|value| seen.insert(value)) {
        Ok(())
    } else {
        Err(invalid(object, "binding numbers must be unique"))
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum ResourceClass {
    Buffer,
    Sampler,
    TextureView,
}

fn binding_type_class(value: BindingType) -> ResourceClass {
    match value {
        BindingType::Buffer { .. } => ResourceClass::Buffer,
        BindingType::Sampler(_) => ResourceClass::Sampler,
        BindingType::Texture { .. } | BindingType::StorageTexture { .. } => {
            ResourceClass::TextureView
        }
    }
}

fn binding_resource_shape(value: &BindingResource) -> (ResourceClass, Option<usize>) {
    match value {
        BindingResource::Buffer(_) => (ResourceClass::Buffer, None),
        BindingResource::BufferArray(values) => (ResourceClass::Buffer, Some(values.len())),
        BindingResource::Sampler(_) => (ResourceClass::Sampler, None),
        BindingResource::SamplerArray(values) => (ResourceClass::Sampler, Some(values.len())),
        BindingResource::TextureView(_) => (ResourceClass::TextureView, None),
        BindingResource::TextureViewArray(values) => {
            (ResourceClass::TextureView, Some(values.len()))
        }
    }
}

fn invalid(object: &'static str, reason: impl Into<String>) -> RhiError {
    RhiError::InvalidDescriptor {
        object,
        reason: reason.into(),
    }
}

#[cfg(test)]
mod tests {
    use acacia_rhi::{
        BufferDescriptor, BufferUsages, Extent3d, Fact, GraphicsCapabilities, GraphicsFeatures,
        GraphicsLimits, MemoryIntent, TextureDescriptor, TextureDimension, TextureFormat,
        TextureFormatCapabilities, TextureFormatFeatures, TextureUsages, TextureViewDescriptor,
    };

    use super::{
        validate_mapped_buffer_descriptor, validate_texture_descriptor, validate_texture_view,
    };

    fn descriptor(usage: BufferUsages, memory: MemoryIntent) -> BufferDescriptor {
        BufferDescriptor {
            label: None,
            size: 16,
            usage,
            memory,
        }
    }

    fn texture_descriptor(dimension: TextureDimension) -> TextureDescriptor {
        TextureDescriptor {
            label: None,
            size: Extent3d {
                width: 8,
                height: 8,
                depth_or_array_layers: if dimension == TextureDimension::D3 {
                    8
                } else {
                    1
                },
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension,
            format: TextureFormat::Rgba8Unorm,
            usage: TextureUsages::TEXTURE_BINDING,
            memory: MemoryIntent::GpuOnly,
            view_formats: Vec::new(),
        }
    }

    fn texture_capabilities() -> GraphicsCapabilities {
        GraphicsCapabilities {
            features: GraphicsFeatures::empty(),
            limits: GraphicsLimits::default(),
            formats: vec![TextureFormatCapabilities {
                format: TextureFormat::Rgba8Unorm,
                allowed_usages: TextureUsages::COPY_SRC
                    | TextureUsages::COPY_DST
                    | TextureUsages::TEXTURE_BINDING
                    | TextureUsages::STORAGE_BINDING
                    | TextureUsages::RENDER_ATTACHMENT,
                features: TextureFormatFeatures::MULTISAMPLE_X4,
            }],
            timestamp_period_picoseconds: Fact::unavailable(),
        }
    }

    #[test]
    fn mapped_read_buffer_regression_requires_copy_dst_and_cpu_readback() {
        // Old wgpu enforced the usage subset but ignored intent; old Metal rejected only
        // GpuOnly intent and allowed any mapped usage combination.
        assert!(validate_mapped_buffer_descriptor(&descriptor(
            BufferUsages::MAP_READ | BufferUsages::COPY_DST,
            MemoryIntent::CpuReadback,
        ))
        .is_ok());
        assert!(validate_mapped_buffer_descriptor(&descriptor(
            BufferUsages::MAP_READ | BufferUsages::COPY_DST,
            MemoryIntent::CpuWriteOften,
        ))
        .is_err());
        assert!(validate_mapped_buffer_descriptor(&descriptor(
            BufferUsages::MAP_READ | BufferUsages::VERTEX,
            MemoryIntent::CpuReadback,
        ))
        .is_err());
    }

    #[test]
    fn multisampled_texture_regression_uses_strict_portable_usage() {
        // Old wgpu result: COPY_SRC and COPY_DST were accepted on otherwise-valid multisampled
        // textures; old Metal result: copy usages were rejected, but arrays and textures without
        // RENDER_ATTACHMENT were accepted.
        let capabilities = texture_capabilities();
        let mut descriptor = texture_descriptor(TextureDimension::D2);
        descriptor.sample_count = 4;
        descriptor.usage = TextureUsages::RENDER_ATTACHMENT | TextureUsages::TEXTURE_BINDING;
        assert!(validate_texture_descriptor(&descriptor, &capabilities).is_ok());

        for forbidden_usage in [
            TextureUsages::COPY_SRC,
            TextureUsages::COPY_DST,
            TextureUsages::STORAGE_BINDING,
        ] {
            let mut rejected = descriptor.clone();
            rejected.usage |= forbidden_usage;
            assert!(
                validate_texture_descriptor(&rejected, &capabilities).is_err(),
                "multisampled texture accepted forbidden usage {forbidden_usage:?}"
            );
        }

        let mut missing_render_attachment = descriptor.clone();
        missing_render_attachment.usage = TextureUsages::TEXTURE_BINDING;
        assert!(validate_texture_descriptor(&missing_render_attachment, &capabilities).is_err());

        let mut array = descriptor.clone();
        array.size.depth_or_array_layers = 2;
        assert!(validate_texture_descriptor(&array, &capabilities).is_err());

        let mut three_dimensional = descriptor.clone();
        three_dimensional.dimension = TextureDimension::D3;
        assert!(validate_texture_descriptor(&three_dimensional, &capabilities).is_err());

        let mut mipmapped = descriptor;
        mipmapped.mip_level_count = 2;
        assert!(validate_texture_descriptor(&mipmapped, &capabilities).is_err());
    }

    #[test]
    fn d3_texture_view_regression_has_no_array_layers() {
        // Old wgpu result: None was required but normalized to the texture depth; old Metal
        // result: None and Some(1) were both accepted as D3 views.
        let texture = texture_descriptor(TextureDimension::D3);
        let view = TextureViewDescriptor::default();
        let validated = validate_texture_view(&view, &texture).unwrap();
        assert_eq!(validated.array_layer_count, 1);

        let explicit_layer_count = TextureViewDescriptor {
            array_layer_count: Some(1),
            ..view.clone()
        };
        assert!(validate_texture_view(&explicit_layer_count, &texture).is_err());

        let nonzero_base_layer = TextureViewDescriptor {
            base_array_layer: 1,
            ..view
        };
        assert!(validate_texture_view(&nonzero_base_layer, &texture).is_err());
    }
}
