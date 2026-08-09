use acacia_rhi::{
    BindGroupLayoutDescriptor, BindGroupLayoutEntry, BindingType, BufferBindingType,
    BufferDescriptor, BufferUsages, FilterMode, GraphicsCapabilities, GraphicsFeatures,
    MipmapFilterMode, RhiError, RhiResult, SamplerBindingType, SamplerDescriptor, ShaderStages,
    StorageTextureAccess, TextureAspect, TextureDescriptor, TextureFormat, TextureFormatFeatures,
    TextureSampleClass, TextureSampleType, TextureUsages, TextureViewDimension,
    COPY_BUFFER_ALIGNMENT,
};

pub(crate) fn validate_bind_group_layout(
    descriptor: &BindGroupLayoutDescriptor,
    capabilities: &GraphicsCapabilities,
) -> RhiResult<()> {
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
            return Err(invalid(
                "bind group layout",
                "binding visibility must not be empty",
            ));
        }
        if !ShaderStages::all().contains(entry.visibility) {
            return Err(invalid(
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
        return Err(invalid(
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

fn validate_layout_entry(
    entry: &BindGroupLayoutEntry,
    capabilities: &GraphicsCapabilities,
) -> RhiResult<()> {
    if let Some(count) = entry.count {
        if count == 0 {
            return Err(invalid("bind group layout", "binding array count is zero"));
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
                "max_binding_array_elements_per_shader_stage",
                capabilities
                    .limits
                    .max_binding_array_elements_per_shader_stage,
            ),
            BindingType::Buffer {
                ty: BufferBindingType::Uniform,
                ..
            } => (
                GraphicsFeatures::BUFFER_BINDING_ARRAY,
                "BUFFER_BINDING_ARRAY",
                "max_binding_array_elements_per_shader_stage",
                capabilities
                    .limits
                    .max_binding_array_elements_per_shader_stage,
            ),
            BindingType::Buffer { .. } => (
                GraphicsFeatures::BUFFER_BINDING_ARRAY
                    | GraphicsFeatures::STORAGE_RESOURCE_BINDING_ARRAY,
                "BUFFER_BINDING_ARRAY and STORAGE_RESOURCE_BINDING_ARRAY",
                "max_binding_array_elements_per_shader_stage",
                capabilities
                    .limits
                    .max_binding_array_elements_per_shader_stage,
            ),
            BindingType::StorageTexture { .. } => (
                GraphicsFeatures::TEXTURE_BINDING_ARRAY
                    | GraphicsFeatures::STORAGE_RESOURCE_BINDING_ARRAY,
                "TEXTURE_BINDING_ARRAY and STORAGE_RESOURCE_BINDING_ARRAY",
                "max_binding_array_elements_per_shader_stage",
                capabilities
                    .limits
                    .max_binding_array_elements_per_shader_stage,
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
            return Err(invalid(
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
                return Err(invalid(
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
            let capabilities = format_capabilities(format, capabilities)?;
            if !capabilities
                .allowed_usages
                .contains(TextureUsages::STORAGE_BINDING)
                || !capabilities.features.contains(storage_feature(access))
            {
                return Err(invalid(
                    "bind group layout",
                    "storage texture format does not support the declared access",
                ));
            }
        }
        _ => {}
    }
    Ok(())
}

pub(crate) fn validate_buffer_binding(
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
        return Err(invalid(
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
        return Err(invalid(
            "bind group",
            "buffer binding offset does not satisfy the device alignment",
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
        return Err(invalid(
            "bind group",
            "buffer binding size violates its layout or device limit",
        ));
    }
    if matches!(ty, BufferBindingType::Storage { .. })
        && !size.is_multiple_of(COPY_BUFFER_ALIGNMENT)
    {
        return Err(invalid(
            "bind group",
            "storage buffer binding size is not four-byte aligned",
        ));
    }
    Ok(())
}

pub(crate) fn validate_sampler_binding(
    entry: &BindGroupLayoutEntry,
    sampler: &SamplerDescriptor,
) -> RhiResult<()> {
    let BindingType::Sampler(ty) = entry.ty else {
        return Err(invalid(
            "bind group",
            "sampler bound to a non-sampler binding",
        ));
    };
    match ty {
        SamplerBindingType::Comparison if sampler.compare.is_none() => Err(invalid(
            "bind group",
            "comparison binding requires a comparison sampler",
        )),
        SamplerBindingType::Filtering | SamplerBindingType::NonFiltering
            if sampler.compare.is_some() =>
        {
            Err(invalid(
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
            Err(invalid(
                "bind group",
                "non-filtering binding requires nearest filtering without anisotropy",
            ))
        }
        _ => Ok(()),
    }
}

pub(crate) fn validate_texture_binding(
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
                .ok_or_else(|| invalid("bind group", "texture view format is not advertised"))?;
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
                return Err(invalid(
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
                return Err(invalid(
                    "bind group",
                    "bound texture lacks STORAGE_BINDING usage",
                ));
            }
            if !capabilities
                .formats
                .iter()
                .any(|candidate| candidate.format == view_format)
            {
                return Err(invalid(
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
                return Err(invalid(
                    "bind group",
                    "storage texture format does not support the declared access",
                ));
            }
            if view_format != format
                || view_dimension != expected_dimension
                || view_mip_level_count != 1
                || texture.sample_count != 1
            {
                return Err(invalid(
                    "bind group",
                    "texture view does not match its storage-texture binding",
                ));
            }
        }
        _ => {
            return Err(invalid(
                "bind group",
                "texture bound to a non-texture binding",
            ))
        }
    }
    Ok(())
}

fn storage_feature(access: StorageTextureAccess) -> TextureFormatFeatures {
    match access {
        StorageTextureAccess::ReadOnly => TextureFormatFeatures::STORAGE_READ_ONLY,
        StorageTextureAccess::WriteOnly => TextureFormatFeatures::STORAGE_WRITE_ONLY,
        StorageTextureAccess::ReadWrite => TextureFormatFeatures::STORAGE_READ_WRITE,
        StorageTextureAccess::Atomic => TextureFormatFeatures::STORAGE_ATOMIC,
    }
}

fn format_capabilities(
    format: acacia_rhi::TextureFormat,
    capabilities: &GraphicsCapabilities,
) -> RhiResult<&acacia_rhi::TextureFormatCapabilities> {
    capabilities
        .formats
        .iter()
        .find(|candidate| candidate.format == format)
        .ok_or_else(|| invalid("bind group layout", "texture format is unavailable"))
}

fn limit(name: &'static str, required: u64, supported: u64) -> RhiError {
    RhiError::LimitExceeded {
        name,
        required,
        supported,
    }
}

fn invalid(object: &'static str, reason: impl Into<String>) -> RhiError {
    RhiError::InvalidDescriptor {
        object,
        reason: reason.into(),
    }
}

#[cfg(test)]
#[path = "binding_validation_tests.rs"]
mod tests;
