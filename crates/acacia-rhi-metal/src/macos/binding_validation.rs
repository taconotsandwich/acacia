use std::collections::HashSet;

use acacia_rhi::{
    BindGroupEntry, BindGroupLayoutDescriptor, BindingType, BufferBindingType, FilterMode,
    MipmapFilterMode, RhiError, RhiResult, SamplerBindingType, SamplerDescriptor,
    StorageTextureAccess, TextureAspect, TextureFormat, TextureFormatFeatures, TextureSampleType,
    TextureUsages, TextureViewDimension,
};

use super::resources::NativeTextureView;

#[cfg(test)]
use super::resource_validation::validate_buffer_descriptor;

pub(super) fn validate_sampler_binding(
    ty: SamplerBindingType,
    descriptor: &SamplerDescriptor,
) -> RhiResult<()> {
    let compatible = match ty {
        SamplerBindingType::Filtering => descriptor.compare.is_none(),
        SamplerBindingType::NonFiltering => {
            descriptor.compare.is_none()
                && descriptor.mag_filter == FilterMode::Nearest
                && descriptor.min_filter == FilterMode::Nearest
                && descriptor.mipmap_filter == MipmapFilterMode::Nearest
                && descriptor.max_anisotropy == 1
        }
        SamplerBindingType::Comparison => descriptor.compare.is_some(),
    };
    if compatible {
        Ok(())
    } else {
        Err(RhiError::UsageMismatch {
            reason: format!("sampler is incompatible with {ty:?} binding type"),
        })
    }
}

pub(super) fn validate_sampled_texture_binding(
    view: &NativeTextureView,
    sample_type: TextureSampleType,
    dimension: TextureViewDimension,
    multisampled: bool,
    capabilities: &acacia_rhi::GraphicsCapabilities,
) -> RhiResult<()> {
    let format = capabilities
        .formats
        .iter()
        .find(|capability| capability.format == view.format)
        .ok_or_else(|| RhiError::UsageMismatch {
            reason: "texture view format is not advertised".to_string(),
        })?;
    let sample_type_matches = match sample_type {
        TextureSampleType::Float { filterable } => {
            !view.format.is_depth_stencil()
                && !is_signed_integer(view.format)
                && !is_unsigned_integer(view.format)
                && (!filterable || format.features.contains(TextureFormatFeatures::FILTERABLE))
        }
        TextureSampleType::Depth => {
            has_depth(view.format) && view.aspect != TextureAspect::StencilOnly
        }
        TextureSampleType::Sint => is_signed_integer(view.format),
        TextureSampleType::Uint => {
            view.aspect == TextureAspect::StencilOnly || is_unsigned_integer(view.format)
        }
    };
    if !view
        .descriptor
        .usage
        .contains(TextureUsages::TEXTURE_BINDING)
        || view.dimension != dimension
        || (view.descriptor.sample_count > 1) != multisampled
        || !sample_type_matches
    {
        return Err(RhiError::UsageMismatch {
            reason:
                "sampled texture usage, dimension, sample count, or sample type is incompatible"
                    .to_string(),
        });
    }
    Ok(())
}

pub(super) fn validate_storage_texture_binding(
    view: &NativeTextureView,
    access: StorageTextureAccess,
    format: TextureFormat,
    dimension: TextureViewDimension,
    capabilities: &acacia_rhi::GraphicsCapabilities,
) -> RhiResult<()> {
    let required = match access {
        StorageTextureAccess::WriteOnly => TextureFormatFeatures::STORAGE_WRITE_ONLY,
        StorageTextureAccess::ReadOnly => TextureFormatFeatures::STORAGE_READ_ONLY,
        StorageTextureAccess::ReadWrite => TextureFormatFeatures::STORAGE_READ_WRITE,
        StorageTextureAccess::Atomic => TextureFormatFeatures::STORAGE_ATOMIC,
    };
    let supports_access = capabilities
        .formats
        .iter()
        .any(|capability| capability.format == format && capability.features.contains(required));
    if !view
        .descriptor
        .usage
        .contains(TextureUsages::STORAGE_BINDING)
        || view.format != format
        || view.dimension != dimension
        || view.descriptor.sample_count != 1
        || !supports_access
    {
        return Err(RhiError::UsageMismatch {
            reason:
                "storage texture usage, access, format, dimension, or sample count is incompatible"
                    .to_string(),
        });
    }
    Ok(())
}

pub(super) fn has_depth(format: TextureFormat) -> bool {
    matches!(
        format,
        TextureFormat::Depth16Unorm
            | TextureFormat::Depth24Plus
            | TextureFormat::Depth24PlusStencil8
            | TextureFormat::Depth32Float
            | TextureFormat::Depth32FloatStencil8
    )
}

pub(super) fn is_signed_integer(format: TextureFormat) -> bool {
    matches!(
        format,
        TextureFormat::R8Sint
            | TextureFormat::R16Sint
            | TextureFormat::Rg8Sint
            | TextureFormat::R32Sint
            | TextureFormat::Rg16Sint
            | TextureFormat::Rgba8Sint
            | TextureFormat::Rg32Sint
            | TextureFormat::Rgba16Sint
            | TextureFormat::Rgba32Sint
    )
}

pub(super) fn is_unsigned_integer(format: TextureFormat) -> bool {
    matches!(
        format,
        TextureFormat::R8Uint
            | TextureFormat::R16Uint
            | TextureFormat::Rg8Uint
            | TextureFormat::R32Uint
            | TextureFormat::Rg16Uint
            | TextureFormat::Rgba8Uint
            | TextureFormat::Rgb10a2Uint
            | TextureFormat::Rg32Uint
            | TextureFormat::Rgba16Uint
            | TextureFormat::Rgba32Uint
    )
}
pub(super) fn validate_bind_group_layout(
    descriptor: &BindGroupLayoutDescriptor,
    capabilities: &acacia_rhi::GraphicsCapabilities,
) -> RhiResult<()> {
    if descriptor.entries.len() > capabilities.limits.max_bindings_per_bind_group as usize {
        return Err(RhiError::InvalidDescriptor {
            object: "bind group layout",
            reason: "binding count exceeds the adapter limit".to_string(),
        });
    }
    let mut bindings = HashSet::with_capacity(descriptor.entries.len());
    let mut dynamic_uniforms = 0;
    let mut dynamic_storage = 0;
    for entry in &descriptor.entries {
        if !bindings.insert(entry.binding)
            || entry.visibility.is_empty()
            || !acacia_rhi::ShaderStages::all().contains(entry.visibility)
        {
            return Err(RhiError::InvalidDescriptor {
                object: "bind group layout",
                reason: "binding numbers must be unique and visibility nonempty".to_string(),
            });
        }
        if entry.count == Some(0) {
            return Err(RhiError::InvalidDescriptor {
                object: "bind group layout",
                reason: "binding array count must be nonzero".to_string(),
            });
        }
        if entry.count.is_some() {
            return Err(RhiError::Unsupported {
                operation:
                    "Metal binding arrays require an AOT argument-buffer ABI and are not advertised",
            });
        }
        match entry.ty {
            BindingType::Buffer {
                ty,
                has_dynamic_offset,
                min_binding_size,
            } => {
                let maximum = match ty {
                    BufferBindingType::Uniform => {
                        dynamic_uniforms += u32::from(has_dynamic_offset);
                        capabilities.limits.max_uniform_buffer_binding_size
                    }
                    BufferBindingType::Storage { .. } => {
                        dynamic_storage += u32::from(has_dynamic_offset);
                        capabilities.limits.max_storage_buffer_binding_size
                    }
                };
                if min_binding_size.is_some_and(|size| size == 0 || size > maximum) {
                    return Err(RhiError::InvalidDescriptor {
                        object: "bind group layout",
                        reason: format!("binding {} minimum buffer size is invalid", entry.binding),
                    });
                }
            }
            BindingType::Sampler(SamplerBindingType::Comparison)
                if !capabilities
                    .features
                    .contains(acacia_rhi::GraphicsFeatures::COMPARISON_SAMPLERS) =>
            {
                return Err(RhiError::Unsupported {
                    operation: "comparison samplers are not advertised",
                });
            }
            BindingType::StorageTexture { access, format, .. } => {
                let required = match access {
                    StorageTextureAccess::WriteOnly => TextureFormatFeatures::STORAGE_WRITE_ONLY,
                    StorageTextureAccess::ReadOnly => TextureFormatFeatures::STORAGE_READ_ONLY,
                    StorageTextureAccess::ReadWrite => TextureFormatFeatures::STORAGE_READ_WRITE,
                    StorageTextureAccess::Atomic => TextureFormatFeatures::STORAGE_ATOMIC,
                };
                if !capabilities.formats.iter().any(|capability| {
                    capability.format == format
                        && capability
                            .allowed_usages
                            .contains(TextureUsages::STORAGE_BINDING)
                        && capability.features.contains(required)
                }) {
                    return Err(RhiError::Unsupported {
                        operation: "storage texture layout format or access is not advertised",
                    });
                }
            }
            _ => {}
        }
    }
    if dynamic_uniforms
        > capabilities
            .limits
            .max_dynamic_uniform_buffers_per_pipeline_layout
        || dynamic_storage
            > capabilities
                .limits
                .max_dynamic_storage_buffers_per_pipeline_layout
    {
        return Err(RhiError::InvalidDescriptor {
            object: "bind group layout",
            reason: "dynamic buffer count exceeds the pipeline-layout limit".to_string(),
        });
    }
    Ok(())
}

pub(super) fn validate_bind_group_entries(
    layout: &BindGroupLayoutDescriptor,
    entries: &[BindGroupEntry],
) -> RhiResult<()> {
    if entries.len() != layout.entries.len() {
        return Err(RhiError::InvalidDescriptor {
            object: "bind group",
            reason: "entries must exactly cover the layout".to_string(),
        });
    }
    let mut bindings = HashSet::with_capacity(entries.len());
    if entries.iter().any(|entry| {
        !bindings.insert(entry.binding)
            || !layout
                .entries
                .iter()
                .any(|layout| layout.binding == entry.binding)
    }) {
        return Err(RhiError::InvalidDescriptor {
            object: "bind group",
            reason: "entry bindings are duplicate or absent from the layout".to_string(),
        });
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use acacia_rhi::{BufferDescriptor, BufferUsages, MemoryIntent};

    #[test]
    fn private_mapped_buffer_is_rejected() {
        let descriptor = BufferDescriptor {
            label: None,
            size: 16,
            usage: BufferUsages::MAP_READ,
            memory: MemoryIntent::GpuOnly,
        };
        assert!(validate_buffer_descriptor(&descriptor, 1024).is_err());
    }

    #[test]
    fn binding_arrays_fail_instead_of_using_an_implicit_abi() {
        let descriptor = BindGroupLayoutDescriptor {
            label: None,
            entries: vec![acacia_rhi::BindGroupLayoutEntry {
                binding: 0,
                visibility: acacia_rhi::ShaderStages::VERTEX,
                ty: BindingType::Sampler(acacia_rhi::SamplerBindingType::Filtering),
                count: Some(4),
            }],
        };
        let limits = acacia_rhi::GraphicsLimits {
            max_bindings_per_bind_group: 16,
            ..Default::default()
        };
        let capabilities = acacia_rhi::GraphicsCapabilities {
            features: acacia_rhi::GraphicsFeatures::empty(),
            limits,
            formats: Vec::new(),
            timestamp_period_picoseconds: acacia_rhi::Fact::unavailable(),
        };
        assert!(matches!(
            validate_bind_group_layout(&descriptor, &capabilities),
            Err(RhiError::Unsupported { .. })
        ));
    }
}
