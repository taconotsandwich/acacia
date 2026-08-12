use crate::{
    BindGroupDescriptor, BindGroupLayoutDescriptor, BindGroupLayoutEntry, BindingResource,
    BindingType, BufferBindingType, BufferDescriptor, BufferUsages, FilterMode,
    GraphicsCapabilities, MipmapFilterMode, RhiError, RhiResult, SamplerBindingType,
    SamplerDescriptor, TextureAspect, TextureDescriptor, TextureFormat, TextureFormatFeatures,
    TextureSampleClass, TextureSampleType, TextureUsages, TextureViewDimension,
    COPY_BUFFER_ALIGNMENT,
};

use super::{super::common::invalid_descriptor, super::common::limit, layout::storage_feature};

pub fn ensure_unique_bindings(
    values: impl Iterator<Item = u32>,
    object: &'static str,
) -> RhiResult<()> {
    let mut seen = std::collections::BTreeSet::new();
    if values.into_iter().all(|value| seen.insert(value)) {
        Ok(())
    } else {
        Err(invalid_descriptor(object, "binding numbers must be unique"))
    }
}

pub fn validate_bind_group_shape(
    value: &BindGroupDescriptor,
    layout: &BindGroupLayoutDescriptor,
    capabilities: &GraphicsCapabilities,
) -> RhiResult<()> {
    if value.entries.len() != layout.entries.len() {
        return Err(invalid_descriptor(
            "bind group",
            "entry count differs from its layout",
        ));
    }
    for entry in &value.entries {
        let expected = layout
            .entries
            .iter()
            .find(|candidate| candidate.binding == entry.binding)
            .ok_or_else(|| {
                invalid_descriptor("bind group", "entry binding is absent from its layout")
            })?;
        let (actual_class, actual_count) = binding_resource_shape(&entry.resource);
        if binding_type_class(expected.ty) != actual_class {
            return Err(invalid_descriptor(
                "bind group",
                "resource kind differs from its layout binding type",
            ));
        }
        let exact_count = expected.count.map(|count| count as usize);
        let partially_bound = capabilities
            .features
            .contains(crate::GraphicsFeatures::PARTIALLY_BOUND_BINDING_ARRAY);
        let count_matches = exact_count == actual_count
            || (partially_bound
                && matches!((exact_count, actual_count), (Some(maximum), Some(actual)) if actual > 0 && actual <= maximum));
        if !count_matches {
            return Err(invalid_descriptor(
                "bind group",
                "resource array shape differs from its layout",
            ));
        }
    }
    Ok(())
}

pub fn validate_buffer_binding(
    entry: &BindGroupLayoutEntry,
    buffer: &BufferDescriptor,
    offset: u64,
    size: u64,
    capabilities: &GraphicsCapabilities,
) -> RhiResult<()> {
    let BindingType::Buffer {
        ty,
        min_binding_size,
        ..
    } = entry.ty
    else {
        return Err(invalid_descriptor(
            "bind group",
            "buffer bound to a non-buffer binding",
        ));
    };
    let (usage, alignment, maximum) = match ty {
        BufferBindingType::Uniform => (
            BufferUsages::UNIFORM,
            u64::from(capabilities.limits.min_uniform_buffer_offset_alignment),
            capabilities.limits.max_uniform_buffer_binding_size,
        ),
        BufferBindingType::Storage { .. } => (
            BufferUsages::STORAGE,
            u64::from(capabilities.limits.min_storage_buffer_offset_alignment),
            capabilities.limits.max_storage_buffer_binding_size,
        ),
    };
    if !buffer.usage.contains(usage) {
        return Err(RhiError::UsageMismatch {
            reason: "bound buffer lacks the usage required by its layout".into(),
        });
    }
    if !offset.is_multiple_of(alignment) {
        return Err(invalid_descriptor(
            "bind group",
            "buffer binding offset does not satisfy the device alignment",
        ));
    }
    if size == 0 {
        return Err(invalid_descriptor(
            "bind group",
            "buffer binding range is empty",
        ));
    }
    if size > maximum {
        let name = match ty {
            BufferBindingType::Uniform => "max_uniform_buffer_binding_size",
            BufferBindingType::Storage { .. } => "max_storage_buffer_binding_size",
        };
        return Err(limit(name, size, maximum));
    }
    if min_binding_size.is_some_and(|minimum| size < minimum) {
        return Err(invalid_descriptor(
            "bind group",
            "buffer binding size violates its layout or device limit",
        ));
    }
    if matches!(ty, BufferBindingType::Storage { .. })
        && !size.is_multiple_of(COPY_BUFFER_ALIGNMENT)
    {
        return Err(invalid_descriptor(
            "bind group",
            "storage buffer binding size is not four-byte aligned",
        ));
    }
    Ok(())
}

pub fn validate_sampler_binding(
    entry: &BindGroupLayoutEntry,
    sampler: &SamplerDescriptor,
) -> RhiResult<()> {
    let BindingType::Sampler(ty) = entry.ty else {
        return Err(invalid_descriptor(
            "bind group",
            "sampler bound to a non-sampler binding",
        ));
    };
    match ty {
        SamplerBindingType::Comparison if sampler.compare.is_none() => Err(invalid_descriptor(
            "bind group",
            "comparison binding requires a comparison sampler",
        )),
        SamplerBindingType::Filtering | SamplerBindingType::NonFiltering
            if sampler.compare.is_some() =>
        {
            Err(invalid_descriptor(
                "bind group",
                "non-comparison binding cannot use a comparison sampler",
            ))
        }
        SamplerBindingType::NonFiltering
            if sampler.mag_filter != FilterMode::Nearest
                || sampler.min_filter != FilterMode::Nearest
                || sampler.mipmap_filter != MipmapFilterMode::Nearest
                || sampler.max_anisotropy != 1 =>
        {
            Err(invalid_descriptor(
                "bind group",
                "non-filtering binding requires nearest filtering without anisotropy",
            ))
        }
        _ => Ok(()),
    }
}

pub fn validate_texture_binding(
    entry: &BindGroupLayoutEntry,
    texture: &TextureDescriptor,
    view_format: TextureFormat,
    view_dimension: TextureViewDimension,
    view_aspect: TextureAspect,
    view_mip_level_count: u32,
    capabilities: &GraphicsCapabilities,
) -> RhiResult<()> {
    match entry.ty {
        BindingType::Texture {
            sample_type,
            view_dimension: expected_dimension,
            multisampled,
        } => {
            if !texture.usage.contains(TextureUsages::TEXTURE_BINDING) {
                return Err(RhiError::UsageMismatch {
                    reason: "bound texture lacks TEXTURE_BINDING usage".into(),
                });
            }
            let format = capabilities
                .formats
                .iter()
                .find(|candidate| candidate.format == view_format)
                .ok_or_else(|| {
                    invalid_descriptor("bind group", "texture view format is not advertised")
                })?;
            let sample_type_matches = match (sample_type, view_format.sample_class(view_aspect)) {
                (TextureSampleType::Float { filterable }, Some(TextureSampleClass::Float)) => {
                    !filterable || format.features.contains(TextureFormatFeatures::FILTERABLE)
                }
                (TextureSampleType::Depth, Some(TextureSampleClass::Depth))
                | (TextureSampleType::Sint, Some(TextureSampleClass::Sint))
                | (TextureSampleType::Uint, Some(TextureSampleClass::Uint)) => true,
                _ => false,
            };
            if !sample_type_matches
                || view_dimension != expected_dimension
                || (texture.sample_count > 1) != multisampled
            {
                return Err(invalid_descriptor(
                    "bind group",
                    "texture view type does not match its sampled-texture binding",
                ));
            }
        }
        BindingType::StorageTexture {
            access,
            format,
            view_dimension: expected_dimension,
        } => {
            if !texture.usage.contains(TextureUsages::STORAGE_BINDING) {
                return Err(invalid_descriptor(
                    "bind group",
                    "bound texture lacks STORAGE_BINDING usage",
                ));
            }
            if !capabilities
                .formats
                .iter()
                .any(|candidate| candidate.format == view_format)
            {
                return Err(invalid_descriptor(
                    "bind group",
                    "texture view format is not advertised",
                ));
            }
            let supports_access = capabilities.formats.iter().any(|candidate| {
                candidate.format == format
                    && candidate
                        .allowed_usages
                        .contains(TextureUsages::STORAGE_BINDING)
                    && candidate.features.contains(storage_feature(access))
            });
            if !supports_access {
                return Err(invalid_descriptor(
                    "bind group",
                    "storage texture format does not support the declared access",
                ));
            }
            if view_format != format
                || view_dimension != expected_dimension
                || view_mip_level_count != 1
                || texture.sample_count != 1
            {
                return Err(invalid_descriptor(
                    "bind group",
                    "texture view does not match its storage-texture binding",
                ));
            }
        }
        _ => {
            return Err(invalid_descriptor(
                "bind group",
                "texture bound to a non-texture binding",
            ));
        }
    }
    Ok(())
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
