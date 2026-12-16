use acacia_core::FilterMode;

use crate::{
    BindGroupDescriptor, BindGroupLayoutDescriptor, BindGroupLayoutEntry, BindingResource, BindingType,
    BufferBindingType, BufferDescriptor, BufferUsages, COPY_BUFFER_ALIGNMENT, DescriptorValidationError,
    GraphicsCapabilities, RhiError, RhiResult, SamplerBindingType, SamplerDescriptor, TextureAspect, TextureDescriptor,
    TextureFormat, TextureFormatFeatures, TextureSampleClass, TextureSampleType, TextureUsages, TextureViewDimension,
};

use super::{super::common::invalid_descriptor, super::common::limit, layout::storage_feature};

pub fn ensure_unique_bindings(values: impl Iterator<Item = u32>, object: &'static str) -> RhiResult<()> {
    let mut seen = std::collections::BTreeSet::new();
    for value in values {
        if !seen.insert(value) {
            return Err(invalid_descriptor(
                object,
                DescriptorValidationError::DuplicateBindingNumber { binding: value },
            ));
        }
    }
    Ok(())
}

pub fn validate_bind_group_shape(value: &BindGroupDescriptor, layout: &BindGroupLayoutDescriptor) -> RhiResult<()> {
    if value.entries.len() != layout.entries.len() {
        return Err(invalid_descriptor(
            "bind group",
            DescriptorValidationError::BindGroupEntryCountMismatch {
                actual: value.entries.len(),
                expected: layout.entries.len(),
            },
        ));
    }
    for entry in &value.entries {
        let expected = layout
            .entries
            .iter()
            .find(|candidate| candidate.binding == entry.binding)
            .ok_or(invalid_descriptor(
                "bind group",
                DescriptorValidationError::BindGroupEntryAbsentFromLayout { binding: entry.binding },
            ))?;
        let (actual_class, actual_count) = binding_resource_shape(&entry.resource);
        if binding_type_class(expected.ty) != actual_class {
            return Err(invalid_descriptor(
                "bind group",
                DescriptorValidationError::BindGroupResourceKindMismatch { binding: entry.binding },
            ));
        }
        if expected.count.map(|count| count as usize) != actual_count {
            return Err(invalid_descriptor(
                "bind group",
                DescriptorValidationError::BindGroupArrayShapeMismatch {
                    binding: entry.binding,
                    expected_count: expected.count,
                    actual_count,
                },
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
        ty, min_binding_size, ..
    } = entry.ty
    else {
        return Err(invalid_descriptor(
            "bind group",
            DescriptorValidationError::BindGroupResourceKindMismatch { binding: entry.binding },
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
            reason: crate::UsageMismatchError::BoundBufferMissingUsage {
                required: usage,
                actual: buffer.usage,
            },
        });
    }
    if !offset.is_multiple_of(alignment) {
        return Err(invalid_descriptor(
            "bind group",
            DescriptorValidationError::BufferBindingOffsetMisaligned {
                binding: entry.binding,
                offset,
                alignment,
            },
        ));
    }
    if size == 0 {
        return Err(invalid_descriptor(
            "bind group",
            DescriptorValidationError::ZeroBufferBindingSize { binding: entry.binding },
        ));
    }
    if size > maximum {
        let name = match ty {
            BufferBindingType::Uniform => "max_uniform_buffer_binding_size",
            BufferBindingType::Storage { .. } => "max_storage_buffer_binding_size",
        };
        return Err(limit(name, size, maximum));
    }
    if let Some(minimum) = min_binding_size
        && size < minimum
    {
        return Err(invalid_descriptor(
            "bind group",
            DescriptorValidationError::BufferBindingBelowMinimumSize {
                binding: entry.binding,
                size,
                minimum,
            },
        ));
    }
    if matches!(ty, BufferBindingType::Storage { .. }) && !size.is_multiple_of(COPY_BUFFER_ALIGNMENT) {
        return Err(invalid_descriptor(
            "bind group",
            DescriptorValidationError::StorageBufferBindingSizeMisaligned {
                binding: entry.binding,
                size,
                alignment: COPY_BUFFER_ALIGNMENT,
            },
        ));
    }
    Ok(())
}

pub fn validate_sampler_binding(entry: &BindGroupLayoutEntry, sampler: &SamplerDescriptor) -> RhiResult<()> {
    let BindingType::Sampler(ty) = entry.ty else {
        return Err(invalid_descriptor(
            "bind group",
            DescriptorValidationError::BindGroupResourceKindMismatch { binding: entry.binding },
        ));
    };
    match ty {
        SamplerBindingType::Comparison if sampler.compare.is_none() => Err(invalid_descriptor(
            "bind group",
            DescriptorValidationError::ComparisonBindingRequiresComparisonSampler { binding: entry.binding },
        )),
        SamplerBindingType::Filtering | SamplerBindingType::NonFiltering if sampler.compare.is_some() => {
            Err(invalid_descriptor(
                "bind group",
                DescriptorValidationError::NonComparisonBindingWithComparisonSampler { binding: entry.binding },
            ))
        }
        SamplerBindingType::NonFiltering
            if sampler.mag_filter != FilterMode::Nearest
                || sampler.min_filter != FilterMode::Nearest
                || sampler.mipmap_filter != FilterMode::Nearest
                || sampler.max_anisotropy != 1 =>
        {
            Err(invalid_descriptor(
                "bind group",
                DescriptorValidationError::NonFilteringBindingRequiresNearestSampler { binding: entry.binding },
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
                    reason: crate::UsageMismatchError::BoundTextureMissingUsage {
                        required: TextureUsages::TEXTURE_BINDING,
                        actual: texture.usage,
                    },
                });
            }
            let format = capabilities
                .formats
                .iter()
                .find(|candidate| candidate.format == view_format)
                .ok_or(invalid_descriptor(
                    "bind group",
                    DescriptorValidationError::FormatUnavailable { format: view_format },
                ))?;
            // A plane view already has its plane's own format, and samples
            // as a whole texel of it.
            let sampled_aspect = if texture.format.is_multi_planar() {
                TextureAspect::All
            } else {
                view_aspect
            };
            let sample_class = view_format.sample_class(sampled_aspect);
            let sample_type_matches = match (sample_type, sample_class) {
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
                    DescriptorValidationError::SampledTextureBindingMismatch {
                        binding: entry.binding,
                        view_format,
                        view_dimension,
                        sample_count: texture.sample_count,
                    },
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
                    DescriptorValidationError::StorageTextureBindingLacksUsage {
                        binding: entry.binding,
                        usage: texture.usage,
                    },
                ));
            }
            if !capabilities
                .formats
                .iter()
                .any(|candidate| candidate.format == view_format)
            {
                return Err(invalid_descriptor(
                    "bind group",
                    DescriptorValidationError::FormatUnavailable { format: view_format },
                ));
            }
            let supports_access = capabilities.formats.iter().any(|candidate| {
                candidate.format == format
                    && candidate.allowed_usages.contains(TextureUsages::STORAGE_BINDING)
                    && candidate.features.contains(storage_feature(access))
            });
            if !supports_access {
                return Err(invalid_descriptor(
                    "bind group",
                    DescriptorValidationError::StorageTextureUnsupportedAccess {
                        binding: entry.binding,
                        format,
                        access,
                    },
                ));
            }
            if view_format != format
                || view_dimension != expected_dimension
                || view_mip_level_count != 1
                || texture.sample_count != 1
            {
                return Err(invalid_descriptor(
                    "bind group",
                    DescriptorValidationError::StorageTextureBindingMismatch {
                        binding: entry.binding,
                        expected_format: format,
                        actual_format: view_format,
                        expected_dimension,
                        actual_dimension: view_dimension,
                        mip_level_count: view_mip_level_count,
                        sample_count: texture.sample_count,
                    },
                ));
            }
        }
        _ => {
            return Err(invalid_descriptor(
                "bind group",
                DescriptorValidationError::BindGroupResourceKindMismatch { binding: entry.binding },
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
        BindingType::Texture { .. } | BindingType::StorageTexture { .. } => ResourceClass::TextureView,
    }
}

fn binding_resource_shape(value: &BindingResource) -> (ResourceClass, Option<usize>) {
    match value {
        BindingResource::Buffer(_) => (ResourceClass::Buffer, None),
        BindingResource::BufferArray(values) => (ResourceClass::Buffer, Some(values.len())),
        BindingResource::Sampler(_) => (ResourceClass::Sampler, None),
        BindingResource::SamplerArray(values) => (ResourceClass::Sampler, Some(values.len())),
        BindingResource::TextureView(_) => (ResourceClass::TextureView, None),
        BindingResource::TextureViewArray(values) => (ResourceClass::TextureView, Some(values.len())),
    }
}
