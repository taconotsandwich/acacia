use std::{
    borrow::Cow,
    num::{NonZeroU32, NonZeroU64},
};

use acacia_rhi::{
    ArtifactFormatId, BackendId, BindGroupDescriptor, BindGroupEntry, BindGroupHandle,
    BindGroupLayoutDescriptor, BindGroupLayoutHandle, BindingResource, BindingType, BufferBinding,
    BufferBindingType, BufferDescriptor, BufferHandle, MemoryIntent, QuerySetDescriptor,
    QuerySetHandle, QueryType, RhiError, RhiResult, SamplerDescriptor, SamplerHandle,
    ShaderDescriptor, ShaderHandle, TextureDescriptor, TextureHandle, TextureUsages,
    TextureViewDescriptor, TextureViewHandle,
};

use crate::{
    binding_map::{address_mode, binding_type, border_color, filter_mode, mipmap_filter_mode},
    binding_validation::{
        validate_bind_group_layout, validate_buffer_binding, validate_sampler_binding,
        validate_texture_binding,
    },
    descriptor_map::{compare_function, extent, shader_stages},
    device::{
        NativeBindGroup, NativeBindGroupLayout, NativeBoundBufferSizes, NativeBuffer,
        NativeDynamicBinding, NativeQuerySet, NativeSampler, NativeShader, NativeTexture,
        NativeTextureView, WgpuDevice,
    },
    formats::{
        buffer_usages, texture_aspect, texture_dimension, texture_format, texture_usages,
        texture_view_dimension,
    },
    resource_validation::{
        ensure_unique_bindings, validate_bind_group_shape, validate_buffer_descriptor,
        validate_sampler_descriptor, validate_texture_descriptor, validate_texture_view,
    },
    shader_artifact::{enabled_naga_capabilities, validate_shader_artifact},
};

impl WgpuDevice {
    pub(crate) fn create_buffer_impl(
        &self,
        descriptor: &BufferDescriptor,
    ) -> RhiResult<BufferHandle> {
        self.check_lost()?;
        validate_buffer_descriptor(descriptor, &self.info.capabilities)?;
        let value = self.device.create_buffer(&wgpu::BufferDescriptor {
            label: descriptor.label.as_deref(),
            size: descriptor.size,
            usage: buffer_usages(descriptor.usage),
            mapped_at_creation: false,
        });
        Ok(self.buffers.lock().insert(NativeBuffer {
            value,
            descriptor: descriptor.clone(),
        }))
    }

    pub(crate) fn create_texture_impl(
        &self,
        descriptor: &TextureDescriptor,
    ) -> RhiResult<TextureHandle> {
        self.check_lost()?;
        validate_texture_descriptor(descriptor, &self.info.capabilities)?;
        if descriptor
            .view_formats
            .iter()
            .any(|format| *format != descriptor.format)
            && !self
                .adapter
                .get_downlevel_capabilities()
                .flags
                .contains(wgpu::DownlevelFlags::VIEW_FORMATS)
        {
            return Err(RhiError::Unsupported {
                operation: "alternate texture view formats on this adapter",
            });
        }
        let mut usage = texture_usages(descriptor.usage);
        let format_capabilities = self
            .info
            .capabilities
            .formats
            .iter()
            .find(|capabilities| capabilities.format == descriptor.format)
            .ok_or_else(|| invalid("texture", "texture format is unavailable"))?;
        if descriptor.usage.contains(TextureUsages::STORAGE_BINDING)
            && self
                .device
                .features()
                .contains(wgpu::Features::TEXTURE_ATOMIC)
            && format_capabilities
                .features
                .contains(acacia_rhi::TextureFormatFeatures::STORAGE_ATOMIC)
        {
            usage |= wgpu::TextureUsages::STORAGE_ATOMIC;
        }
        if descriptor.memory == MemoryIntent::TransientAttachment {
            if descriptor.usage != TextureUsages::RENDER_ATTACHMENT {
                return Err(invalid(
                    "texture",
                    "transient attachments may only use RENDER_ATTACHMENT",
                ));
            }
            usage |= wgpu::TextureUsages::TRANSIENT;
        }
        let view_formats: Vec<_> = descriptor
            .view_formats
            .iter()
            .copied()
            .map(texture_format)
            .collect();
        let value = self.device.create_texture(&wgpu::TextureDescriptor {
            label: descriptor.label.as_deref(),
            size: extent(descriptor.size),
            mip_level_count: descriptor.mip_level_count,
            sample_count: descriptor.sample_count,
            dimension: texture_dimension(descriptor.dimension),
            format: texture_format(descriptor.format),
            usage,
            view_formats: &view_formats,
        });
        Ok(self.textures.lock().insert(NativeTexture {
            value,
            descriptor: descriptor.clone(),
            surface_frame: None,
        }))
    }

    pub(crate) fn create_texture_view_impl(
        &self,
        texture: TextureHandle,
        descriptor: &TextureViewDescriptor,
    ) -> RhiResult<TextureViewHandle> {
        self.check_lost()?;
        let texture_native = self.textures.lock().get_cloned(texture)?;
        let validated = validate_texture_view(descriptor, &texture_native.descriptor)?;
        if validated.dimension == acacia_rhi::TextureViewDimension::CubeArray
            && !self
                .info
                .capabilities
                .features
                .contains(acacia_rhi::GraphicsFeatures::CUBE_ARRAY_TEXTURES)
        {
            return Err(RhiError::RequiredFeatureMissing {
                feature: "CUBE_ARRAY_TEXTURES",
            });
        }
        let value = texture_native
            .value
            .create_view(&wgpu::TextureViewDescriptor {
                label: descriptor.label.as_deref(),
                format: descriptor.format.map(texture_format),
                dimension: descriptor.dimension.map(texture_view_dimension),
                usage: None,
                aspect: texture_aspect(descriptor.aspect),
                base_mip_level: descriptor.base_mip_level,
                mip_level_count: descriptor.mip_level_count,
                base_array_layer: descriptor.base_array_layer,
                array_layer_count: descriptor.array_layer_count,
            });
        Ok(self.texture_views.lock().insert(NativeTextureView {
            value,
            texture,
            descriptor: descriptor.clone(),
            format: validated.format,
            dimension: validated.dimension,
            mip_level_count: validated.mip_level_count,
            array_layer_count: validated.array_layer_count,
        }))
    }

    pub(crate) fn create_sampler_impl(
        &self,
        descriptor: &SamplerDescriptor,
    ) -> RhiResult<SamplerHandle> {
        self.check_lost()?;
        validate_sampler_descriptor(descriptor, self.info.capabilities.features)?;
        let value = self.device.create_sampler(&wgpu::SamplerDescriptor {
            label: descriptor.label.as_deref(),
            address_mode_u: address_mode(descriptor.address_mode_u),
            address_mode_v: address_mode(descriptor.address_mode_v),
            address_mode_w: address_mode(descriptor.address_mode_w),
            mag_filter: filter_mode(descriptor.mag_filter),
            min_filter: filter_mode(descriptor.min_filter),
            mipmap_filter: mipmap_filter_mode(descriptor.mipmap_filter),
            lod_min_clamp: descriptor.lod_min_clamp,
            lod_max_clamp: descriptor.lod_max_clamp,
            compare: descriptor.compare.map(compare_function),
            anisotropy_clamp: descriptor.max_anisotropy,
            border_color: descriptor.border_color.map(border_color),
        });
        Ok(self.samplers.lock().insert(NativeSampler {
            value,
            descriptor: descriptor.clone(),
        }))
    }

    pub(crate) fn create_shader_impl(
        &self,
        descriptor: &ShaderDescriptor,
    ) -> RhiResult<ShaderHandle> {
        self.check_lost()?;
        if descriptor.artifact.backend != BackendId::WGPU {
            return Err(RhiError::ShaderRejected {
                reason: format!(
                    "artifact targets backend {:?}, not wgpu",
                    descriptor.artifact.backend
                ),
            });
        }
        if descriptor.artifact.format != ArtifactFormatId::WGPU_WGSL {
            return Err(RhiError::ShaderRejected {
                reason: format!(
                    "unsupported wgpu artifact format {:?}",
                    descriptor.artifact.format
                ),
            });
        }
        let source = std::str::from_utf8(&descriptor.artifact.payload).map_err(|error| {
            RhiError::ShaderRejected {
                reason: format!("WGSL payload is not UTF-8: {error}"),
            }
        })?;
        let metadata = validate_shader_artifact(
            descriptor,
            source,
            enabled_naga_capabilities(
                self.device.features(),
                self.adapter.get_downlevel_capabilities().flags,
            ),
        )?;
        let value = self
            .device
            .create_shader_module(wgpu::ShaderModuleDescriptor {
                label: descriptor.label.as_deref(),
                source: wgpu::ShaderSource::Wgsl(Cow::Borrowed(source)),
            });
        Ok(self.shaders.lock().insert(NativeShader { value, metadata }))
    }

    pub(crate) fn create_bind_group_layout_impl(
        &self,
        descriptor: &BindGroupLayoutDescriptor,
    ) -> RhiResult<BindGroupLayoutHandle> {
        self.check_lost()?;
        ensure_unique_bindings(
            descriptor.entries.iter().map(|entry| entry.binding),
            "bind group layout",
        )?;
        validate_bind_group_layout(descriptor, &self.info.capabilities)?;
        let entries: RhiResult<Vec<_>> = descriptor
            .entries
            .iter()
            .map(|entry| {
                Ok(wgpu::BindGroupLayoutEntry {
                    binding: entry.binding,
                    visibility: shader_stages(entry.visibility),
                    ty: binding_type(entry.ty)?,
                    count: match entry.count {
                        Some(0) => {
                            return Err(invalid(
                                "bind group layout",
                                "binding array count is zero",
                            ));
                        }
                        Some(count) => NonZeroU32::new(count),
                        None => None,
                    },
                })
            })
            .collect();
        let value = self
            .device
            .create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
                label: descriptor.label.as_deref(),
                entries: &entries?,
            });
        Ok(self
            .bind_group_layouts
            .lock()
            .insert(NativeBindGroupLayout {
                value,
                descriptor: descriptor.clone(),
            }))
    }

    pub(crate) fn create_bind_group_impl(
        &self,
        descriptor: &BindGroupDescriptor,
    ) -> RhiResult<BindGroupHandle> {
        self.check_lost()?;
        ensure_unique_bindings(
            descriptor.entries.iter().map(|entry| entry.binding),
            "bind group",
        )?;
        let layout = self
            .bind_group_layouts
            .lock()
            .get_cloned(descriptor.layout)?;
        validate_bind_group_shape(descriptor, &layout.descriptor)?;
        let prepared: RhiResult<Vec<_>> = descriptor
            .entries
            .iter()
            .map(|entry| {
                let expected = layout
                    .descriptor
                    .entries
                    .iter()
                    .find(|expected| expected.binding == entry.binding)
                    .ok_or_else(|| {
                        invalid(
                            "bind group",
                            format!("binding {} is absent from its layout", entry.binding),
                        )
                    })?;
                self.prepare_entry(entry, expected)
            })
            .collect();
        let prepared = prepared?;
        let buffer_arrays: Vec<_> = prepared
            .iter()
            .map(PreparedResource::buffer_array)
            .collect();
        let sampler_arrays: Vec<_> = prepared
            .iter()
            .map(PreparedResource::sampler_array)
            .collect();
        let view_arrays: Vec<_> = prepared.iter().map(PreparedResource::view_array).collect();
        let entries: RhiResult<Vec<_>> = descriptor
            .entries
            .iter()
            .zip(&prepared)
            .enumerate()
            .map(|(index, (entry, resource))| {
                Ok(wgpu::BindGroupEntry {
                    binding: entry.binding,
                    resource: resource.as_binding_resource(
                        buffer_arrays.get(index).and_then(Option::as_deref),
                        sampler_arrays.get(index).and_then(Option::as_deref),
                        view_arrays.get(index).and_then(Option::as_deref),
                    )?,
                })
            })
            .collect();
        let entries = entries?;
        let value = self.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: descriptor.label.as_deref(),
            layout: &layout.value,
            entries: &entries,
        });
        let mut dynamic_bindings = Vec::new();
        let mut buffer_sizes = Vec::new();
        for layout_entry in &layout.descriptor.entries {
            let index = descriptor
                .entries
                .iter()
                .position(|entry| entry.binding == layout_entry.binding)
                .ok_or_else(|| {
                    invalid(
                        "bind group",
                        format!("binding {} is absent", layout_entry.binding),
                    )
                })?;
            if let Some(sizes) = prepared[index].buffer_sizes() {
                buffer_sizes.push(NativeBoundBufferSizes {
                    binding: layout_entry.binding,
                    sizes,
                });
            }
            if matches!(
                layout_entry.ty,
                BindingType::Buffer {
                    has_dynamic_offset: true,
                    ..
                }
            ) {
                dynamic_bindings
                    .push(prepared[index].dynamic_binding(layout_entry, &self.info.capabilities)?);
            }
        }
        dynamic_bindings.sort_unstable_by_key(|binding| binding.binding);
        buffer_sizes.sort_unstable_by_key(|binding| binding.binding);
        Ok(self.bind_groups.lock().insert(NativeBindGroup {
            value,
            layout: descriptor.layout,
            dynamic_bindings,
            buffer_sizes,
        }))
    }

    pub(crate) fn create_query_set_impl(
        &self,
        descriptor: &QuerySetDescriptor,
    ) -> RhiResult<QuerySetHandle> {
        self.check_lost()?;
        if descriptor.count == 0 || descriptor.count > wgpu::QUERY_SET_MAX_QUERIES {
            return Err(invalid(
                "query set",
                format!(
                    "query count must be between 1 and {}",
                    wgpu::QUERY_SET_MAX_QUERIES
                ),
            ));
        }
        if descriptor.ty == QueryType::Timestamp
            && !self
                .info
                .capabilities
                .features
                .contains(acacia_rhi::GraphicsFeatures::TIMESTAMP_QUERY)
        {
            return Err(RhiError::RequiredFeatureMissing {
                feature: "TIMESTAMP_QUERY",
            });
        }
        let ty = match descriptor.ty {
            QueryType::Occlusion => wgpu::QueryType::Occlusion,
            QueryType::Timestamp => wgpu::QueryType::Timestamp,
        };
        let value = self.device.create_query_set(&wgpu::QuerySetDescriptor {
            label: descriptor.label.as_deref(),
            ty,
            count: descriptor.count,
        });
        Ok(self.query_sets.lock().insert(NativeQuerySet {
            value,
            descriptor: descriptor.clone(),
        }))
    }

    fn prepare_entry(
        &self,
        entry: &BindGroupEntry,
        expected: &acacia_rhi::BindGroupLayoutEntry,
    ) -> RhiResult<PreparedResource> {
        match &entry.resource {
            BindingResource::Buffer(binding) => Ok(PreparedResource::Buffer(
                self.resolve_buffer(*binding, expected)?,
            )),
            BindingResource::BufferArray(bindings) => bindings
                .iter()
                .copied()
                .map(|binding| self.resolve_buffer(binding, expected))
                .collect::<RhiResult<_>>()
                .map(PreparedResource::BufferArray),
            BindingResource::Sampler(handle) => {
                let sampler = self.samplers.lock().get_cloned(*handle)?;
                validate_sampler_binding(expected, &sampler.descriptor)?;
                Ok(PreparedResource::Sampler(sampler))
            }
            BindingResource::SamplerArray(handles) => handles
                .iter()
                .map(|handle| {
                    let sampler = self.samplers.lock().get_cloned(*handle)?;
                    validate_sampler_binding(expected, &sampler.descriptor)?;
                    Ok(sampler)
                })
                .collect::<RhiResult<_>>()
                .map(PreparedResource::SamplerArray),
            BindingResource::TextureView(handle) => Ok(PreparedResource::TextureView(
                self.resolve_texture_binding(*handle, expected)?,
            )),
            BindingResource::TextureViewArray(handles) => handles
                .iter()
                .map(|handle| self.resolve_texture_binding(*handle, expected))
                .collect::<RhiResult<_>>()
                .map(PreparedResource::TextureViewArray),
        }
    }

    fn resolve_buffer(
        &self,
        binding: BufferBinding,
        expected: &acacia_rhi::BindGroupLayoutEntry,
    ) -> RhiResult<PreparedBuffer> {
        let buffer = self.buffers.lock().get_cloned(binding.buffer)?;
        let size = match binding.size {
            Some(0) => return Err(invalid("bind group", "buffer binding size is zero")),
            Some(size) => NonZeroU64::new(size),
            None => None,
        };
        let end = binding
            .offset
            .checked_add(
                binding
                    .size
                    .unwrap_or(buffer.descriptor.size.saturating_sub(binding.offset)),
            )
            .ok_or_else(|| invalid("bind group", "buffer binding range overflows"))?;
        if binding.offset >= buffer.descriptor.size || end > buffer.descriptor.size {
            return Err(invalid(
                "bind group",
                "buffer binding range is out of bounds",
            ));
        }
        let effective_size = end - binding.offset;
        validate_buffer_binding(
            expected,
            &buffer.descriptor,
            binding.offset,
            effective_size,
            &self.info.capabilities,
        )?;
        Ok(PreparedBuffer {
            buffer,
            offset: binding.offset,
            size,
            effective_size,
        })
    }

    fn resolve_texture_binding(
        &self,
        handle: TextureViewHandle,
        expected: &acacia_rhi::BindGroupLayoutEntry,
    ) -> RhiResult<NativeTextureView> {
        let view = self.texture_views.lock().get_cloned(handle)?;
        let texture = self.textures.lock().get_cloned(view.texture)?;
        validate_texture_binding(expected, &view, &texture, self.device.features())?;
        Ok(view)
    }
}

struct PreparedBuffer {
    buffer: NativeBuffer,
    offset: u64,
    size: Option<NonZeroU64>,
    effective_size: u64,
}
enum PreparedResource {
    Buffer(PreparedBuffer),
    BufferArray(Vec<PreparedBuffer>),
    Sampler(NativeSampler),
    SamplerArray(Vec<NativeSampler>),
    TextureView(NativeTextureView),
    TextureViewArray(Vec<NativeTextureView>),
}

impl PreparedResource {
    fn buffer_sizes(&self) -> Option<Vec<u64>> {
        match self {
            Self::Buffer(value) => Some(vec![value.effective_size]),
            Self::BufferArray(values) => {
                Some(values.iter().map(|value| value.effective_size).collect())
            }
            _ => None,
        }
    }

    fn dynamic_binding(
        &self,
        layout: &acacia_rhi::BindGroupLayoutEntry,
        capabilities: &acacia_rhi::GraphicsCapabilities,
    ) -> RhiResult<NativeDynamicBinding> {
        let Self::Buffer(value) = self else {
            return Err(invalid(
                "bind group",
                "dynamic buffer binding must be singular",
            ));
        };
        let BindingType::Buffer { ty, .. } = layout.ty else {
            return Err(invalid("bind group", "dynamic binding is not a buffer"));
        };
        let alignment = match ty {
            BufferBindingType::Uniform => {
                u64::from(capabilities.limits.min_uniform_buffer_offset_alignment)
            }
            BufferBindingType::Storage { .. } => {
                u64::from(capabilities.limits.min_storage_buffer_offset_alignment)
            }
        };
        Ok(NativeDynamicBinding {
            binding: layout.binding,
            base_offset: value.offset,
            binding_size: value.effective_size,
            buffer_size: value.buffer.descriptor.size,
            alignment,
        })
    }
    fn buffer_array(&self) -> Option<Vec<wgpu::BufferBinding<'_>>> {
        let Self::BufferArray(values) = self else {
            return None;
        };
        Some(values.iter().map(PreparedBuffer::binding).collect())
    }
    fn sampler_array(&self) -> Option<Vec<&wgpu::Sampler>> {
        let Self::SamplerArray(values) = self else {
            return None;
        };
        Some(values.iter().map(|value| &value.value).collect())
    }
    fn view_array(&self) -> Option<Vec<&wgpu::TextureView>> {
        let Self::TextureViewArray(values) = self else {
            return None;
        };
        Some(values.iter().map(|value| &value.value).collect())
    }
    fn as_binding_resource<'a>(
        &'a self,
        buffers: Option<&'a [wgpu::BufferBinding<'a>]>,
        samplers: Option<&'a [&'a wgpu::Sampler]>,
        views: Option<&'a [&'a wgpu::TextureView]>,
    ) -> RhiResult<wgpu::BindingResource<'a>> {
        Ok(match self {
            Self::Buffer(value) => wgpu::BindingResource::Buffer(value.binding()),
            Self::BufferArray(_) => wgpu::BindingResource::BufferArray(
                buffers.ok_or_else(|| invalid("bind group", "buffer array was not prepared"))?,
            ),
            Self::Sampler(value) => wgpu::BindingResource::Sampler(&value.value),
            Self::SamplerArray(_) => wgpu::BindingResource::SamplerArray(
                samplers.ok_or_else(|| invalid("bind group", "sampler array was not prepared"))?,
            ),
            Self::TextureView(value) => wgpu::BindingResource::TextureView(&value.value),
            Self::TextureViewArray(_) => wgpu::BindingResource::TextureViewArray(
                views.ok_or_else(|| invalid("bind group", "texture array was not prepared"))?,
            ),
        })
    }
}
impl PreparedBuffer {
    fn binding(&self) -> wgpu::BufferBinding<'_> {
        wgpu::BufferBinding {
            buffer: &self.buffer.value,
            offset: self.offset,
            size: self.size,
        }
    }
}

fn invalid(object: &'static str, reason: impl Into<String>) -> RhiError {
    RhiError::InvalidDescriptor {
        object,
        reason: reason.into(),
    }
}
