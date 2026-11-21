use crate::{
    BindGroupLayoutDescriptor, BindGroupLayoutEntry, BindingType, BufferBindingType,
    GraphicsCapabilities, GraphicsFeatures, RhiError, RhiResult, SamplerBindingType, ShaderStages,
    StorageTextureAccess, TextureFormatFeatures, TextureUsages,
};

use super::super::common::limit;
use super::{super::common::invalid_descriptor, group::ensure_unique_bindings};

pub fn validate_bind_group_layout(
    descriptor: &BindGroupLayoutDescriptor,
    capabilities: &GraphicsCapabilities,
) -> RhiResult<()> {
    ensure_unique_bindings(
        descriptor.entries.iter().map(|entry| entry.binding),
        "bind group layout",
    )?;
    let limits = &capabilities.limits;
    if descriptor.entries.len() > limits.max_bindings_per_bind_group as usize {
        return Err(limit(
            "max_bindings_per_bind_group",
            descriptor.entries.len() as u64,
            u64::from(limits.max_bindings_per_bind_group),
        ));
    }
    for entry in &descriptor.entries {
        if entry.binding >= limits.max_bindings_per_bind_group {
            return Err(limit(
                "max_bindings_per_bind_group",
                u64::from(entry.binding) + 1,
                u64::from(limits.max_bindings_per_bind_group),
            ));
        }
        if entry.visibility.is_empty() {
            return Err(invalid_descriptor(
                "bind group layout",
                "binding visibility must not be empty",
            ));
        }
        if !ShaderStages::all().contains(entry.visibility) {
            return Err(invalid_descriptor(
                "bind group layout",
                "binding numbers must be unique and visibility nonempty",
            ));
        }
        validate_layout_entry(entry, capabilities)?;
    }
    let has_binding_array = descriptor.entries.iter().any(|entry| entry.count.is_some());
    let has_dynamic_buffer = descriptor.entries.iter().any(|entry| {
        matches!(
            entry.ty,
            BindingType::Buffer {
                has_dynamic_offset: true,
                ..
            }
        )
    });
    if has_binding_array && has_dynamic_buffer {
        return Err(invalid_descriptor(
            "bind group layout",
            "a layout cannot mix binding arrays with dynamic buffer offsets",
        ));
    }
    let dynamic_uniforms = descriptor
        .entries
        .iter()
        .filter(|entry| {
            matches!(
                entry.ty,
                BindingType::Buffer {
                    ty: BufferBindingType::Uniform,
                    has_dynamic_offset: true,
                    ..
                }
            )
        })
        .count() as u64;
    if dynamic_uniforms
        > u64::from(
            capabilities
                .limits
                .max_dynamic_uniform_buffers_per_pipeline_layout,
        )
    {
        return Err(limit(
            "max_dynamic_uniform_buffers_per_pipeline_layout",
            dynamic_uniforms,
            u64::from(
                capabilities
                    .limits
                    .max_dynamic_uniform_buffers_per_pipeline_layout,
            ),
        ));
    }
    let dynamic_storage = descriptor
        .entries
        .iter()
        .filter(|entry| {
            matches!(
                entry.ty,
                BindingType::Buffer {
                    ty: BufferBindingType::Storage { .. },
                    has_dynamic_offset: true,
                    ..
                }
            )
        })
        .count() as u64;
    if dynamic_storage
        > u64::from(
            capabilities
                .limits
                .max_dynamic_storage_buffers_per_pipeline_layout,
        )
    {
        return Err(limit(
            "max_dynamic_storage_buffers_per_pipeline_layout",
            dynamic_storage,
            u64::from(
                capabilities
                    .limits
                    .max_dynamic_storage_buffers_per_pipeline_layout,
            ),
        ));
    }
    Ok(())
}

pub fn validate_layout_entry(
    entry: &BindGroupLayoutEntry,
    capabilities: &GraphicsCapabilities,
) -> RhiResult<()> {
    if let Some(count) = entry.count {
        if count == 0 {
            return Err(invalid_descriptor(
                "bind group layout",
                "binding array count is zero",
            ));
        }
        let (feature, supported, limit_name, limit_value) = match entry.ty {
            BindingType::Sampler(_) => (
                GraphicsFeatures::TEXTURE_BINDING_ARRAY,
                "TEXTURE_BINDING_ARRAY",
                "max_binding_array_sampler_elements_per_shader_stage",
                capabilities
                    .limits
                    .max_binding_array_sampler_elements_per_shader_stage,
            ),
            BindingType::Texture { .. } => (
                GraphicsFeatures::TEXTURE_BINDING_ARRAY,
                "TEXTURE_BINDING_ARRAY",
                "max_binding_array_sampled_image_elements_per_shader_stage",
                capabilities
                    .limits
                    .max_binding_array_sampled_image_elements_per_shader_stage,
            ),
            BindingType::Buffer {
                ty: BufferBindingType::Uniform,
                ..
            } => (
                GraphicsFeatures::BUFFER_BINDING_ARRAY,
                "BUFFER_BINDING_ARRAY",
                "max_binding_array_uniform_buffer_elements_per_shader_stage",
                capabilities
                    .limits
                    .max_binding_array_uniform_buffer_elements_per_shader_stage,
            ),
            BindingType::Buffer { .. } => (
                GraphicsFeatures::BUFFER_BINDING_ARRAY
                    | GraphicsFeatures::STORAGE_RESOURCE_BINDING_ARRAY,
                "BUFFER_BINDING_ARRAY and STORAGE_RESOURCE_BINDING_ARRAY",
                "max_binding_array_storage_buffer_elements_per_shader_stage",
                capabilities
                    .limits
                    .max_binding_array_storage_buffer_elements_per_shader_stage,
            ),
            BindingType::StorageTexture { .. } => (
                GraphicsFeatures::TEXTURE_BINDING_ARRAY
                    | GraphicsFeatures::STORAGE_RESOURCE_BINDING_ARRAY,
                "TEXTURE_BINDING_ARRAY and STORAGE_RESOURCE_BINDING_ARRAY",
                "max_binding_array_storage_image_elements_per_shader_stage",
                capabilities
                    .limits
                    .max_binding_array_storage_image_elements_per_shader_stage,
            ),
        };
        if !capabilities.features.contains(feature) {
            return Err(RhiError::RequiredFeatureMissing { feature: supported });
        }
        if count > limit_value {
            return Err(limit(limit_name, u64::from(count), u64::from(limit_value)));
        }
        if matches!(
            entry.ty,
            BindingType::Buffer {
                has_dynamic_offset: true,
                ..
            }
        ) {
            return Err(invalid_descriptor(
                "bind group layout",
                "binding arrays cannot use dynamic buffer offsets",
            ));
        }
    }

    match entry.ty {
        BindingType::Buffer {
            ty,
            min_binding_size,
            ..
        } => {
            let maximum = match ty {
                BufferBindingType::Uniform => capabilities.limits.max_uniform_buffer_binding_size,
                BufferBindingType::Storage { .. } => {
                    capabilities.limits.max_storage_buffer_binding_size
                }
            };
            if min_binding_size == Some(0) {
                return Err(invalid_descriptor(
                    "bind group layout",
                    "minimum buffer binding size is zero or exceeds the device limit",
                ));
            }
            if let Some(required) = min_binding_size.filter(|size| *size > maximum) {
                let name = match ty {
                    BufferBindingType::Uniform => "max_uniform_buffer_binding_size",
                    BufferBindingType::Storage { .. } => "max_storage_buffer_binding_size",
                };
                return Err(limit(name, required, maximum));
            }
        }
        BindingType::Sampler(SamplerBindingType::Comparison)
            if !capabilities
                .features
                .contains(GraphicsFeatures::COMPARISON_SAMPLERS) =>
        {
            return Err(RhiError::RequiredFeatureMissing {
                feature: "COMPARISON_SAMPLERS",
            });
        }
        BindingType::StorageTexture { access, format, .. } => {
            let format = capabilities
                .formats
                .iter()
                .find(|candidate| candidate.format == format)
                .ok_or_else(|| {
                    invalid_descriptor("bind group layout", "texture format is unavailable")
                })?;
            if !format
                .allowed_usages
                .contains(TextureUsages::STORAGE_BINDING)
                || !format.features.contains(storage_feature(access))
            {
                return Err(invalid_descriptor(
                    "bind group layout",
                    "storage texture format does not support the declared access",
                ));
            }
        }
        _ => {}
    }
    Ok(())
}

pub(super) fn storage_feature(access: StorageTextureAccess) -> TextureFormatFeatures {
    match access {
        StorageTextureAccess::ReadOnly => TextureFormatFeatures::STORAGE_READ_ONLY,
        StorageTextureAccess::WriteOnly => TextureFormatFeatures::STORAGE_WRITE_ONLY,
        StorageTextureAccess::ReadWrite => TextureFormatFeatures::STORAGE_READ_WRITE,
        StorageTextureAccess::Atomic => TextureFormatFeatures::STORAGE_ATOMIC,
    }
}
