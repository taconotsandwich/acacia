use std::sync::Arc;

use acacia_rhi::{
    ArtifactFormatId, BackendId, BindGroupDescriptor, BindGroupEntry, BindGroupHandle,
    BindGroupLayoutDescriptor, BindGroupLayoutHandle, BindingResource, BindingType,
    BufferBindingType, BufferDescriptor, BufferHandle, BufferUsages, MemoryIntent, ObjectHandle,
    QuerySetDescriptor, QuerySetHandle, QueryType, RhiError, RhiResult, SamplerDescriptor,
    SamplerHandle, ShaderDescriptor, ShaderHandle, TextureDescriptor, TextureHandle,
    TextureViewDescriptor, TextureViewHandle,
    validation::{
        BoundBufferSizes, DynamicBinding, ensure_unique_bindings, validate_bind_group_layout,
        validate_bind_group_shape, validate_buffer_binding, validate_buffer_descriptor,
        validate_query_set_descriptor, validate_sampler_binding, validate_sampler_descriptor,
        validate_texture_binding, validate_texture_descriptor, validate_texture_view,
    },
};
use dispatch2::DispatchData;
use objc2_foundation::{NSOperatingSystemVersion, NSProcessInfo, NSRange, NSString};
use objc2_metal::{
    MTLCompareFunction, MTLDevice, MTLLibrary, MTLResource, MTLResourceOptions,
    MTLSamplerDescriptor, MTLTexture, MTLTextureDescriptor,
};

use crate::{
    MetalBackendAbi, MetalTarget, MetalTargetEnvironment, MetalTargetPlatform,
    decode_metal_backend_abi,
};

use super::{
    device::MetalDevice,
    formats::{metal_pixel_format, metal_view_pixel_format},
    resource_validation::*,
    resources::{
        DeferredObject, DeferredResource, NativeBindGroup, NativeBindGroupLayout, NativeBinding,
        NativeBindingResource, NativeBuffer, NativeQuerySet, NativeQueryStorage, NativeSampler,
        NativeShader, NativeTexture, NativeTextureView,
    },
};

fn validate_shader_identity(descriptor: &ShaderDescriptor, abi: &MetalBackendAbi) -> RhiResult<()> {
    if descriptor.package_digest == [0; 32]
        || descriptor.artifact_digest == [0; 32]
        || descriptor.interface_digest == [0; 32]
    {
        return Err(RhiError::ShaderRejected {
            reason: "shader package, artifact, and interface digests must be nonzero".to_string(),
        });
    }
    if descriptor.interface_digest != abi.shader.interface_digest {
        return Err(RhiError::ShaderRejected {
            reason: "Metal ABI was built for a different shader interface digest".to_string(),
        });
    }
    Ok(())
}

fn validate_metal_target(target: MetalTarget) -> RhiResult<()> {
    if target.platform != MetalTargetPlatform::MacOs
        || target.environment != MetalTargetEnvironment::Native
    {
        return Err(RhiError::ShaderRejected {
            reason: "Metal artifact does not target native macOS".to_string(),
        });
    }
    let [major, minor, patch] = target.minimum_os_version;
    let required = NSOperatingSystemVersion {
        majorVersion: major as isize,
        minorVersion: minor as isize,
        patchVersion: patch as isize,
    };
    if !NSProcessInfo::processInfo().isOperatingSystemAtLeastVersion(required) {
        return Err(RhiError::ShaderRejected {
            reason: format!("Metal artifact requires macOS {major}.{minor}.{patch} or newer"),
        });
    }
    Ok(())
}

struct BufferBindingMetadata {
    handle: BufferHandle,
    binding: u32,
    base_offset: u64,
    binding_size: u64,
    buffer_size: u64,
    alignment: Option<u64>,
}

impl MetalDevice {
    pub(crate) fn create_buffer_impl(
        &self,
        descriptor: &BufferDescriptor,
    ) -> RhiResult<BufferHandle> {
        validate_buffer_descriptor(descriptor, &self.info.capabilities)?;
        let address_space = self.info.address_space.value().copied();
        let options = buffer_resource_options(descriptor.memory, address_space);
        let value = self
            .native
            .newBufferWithLength_options(descriptor.size as usize, options)
            .ok_or_else(|| RhiError::ResourceExhausted {
                reason: format!("Metal could not allocate a {} byte buffer", descriptor.size),
            })?;
        if let Some(label) = descriptor.label.as_deref() {
            value.setLabel(Some(&NSString::from_str(label)));
        }
        Ok(self.buffers.lock().insert(NativeBuffer {
            value,
            descriptor: Arc::new(descriptor.clone()),
            last_submission: None,
        }))
    }

    pub(crate) fn create_texture_impl(
        &self,
        descriptor: &TextureDescriptor,
    ) -> RhiResult<TextureHandle> {
        validate_texture_descriptor(descriptor, &self.info.capabilities)?;
        let native = MTLTextureDescriptor::new();
        native.setPixelFormat(metal_pixel_format(descriptor.format));
        native.setTextureType(texture_type(descriptor));
        // SAFETY: texture validation bounded the extent, layer count, mip count and sample count by
        // the device's limits.
        unsafe {
            native.setWidth(descriptor.size.width as usize);
            native.setHeight(descriptor.size.height as usize);
            native.setDepth(texture_depth(descriptor));
            native.setArrayLength(texture_array_length(descriptor));
            native.setMipmapLevelCount(descriptor.mip_level_count as usize);
            native.setSampleCount(descriptor.sample_count as usize);
        }
        let address_space = self.info.address_space.value().copied();
        native.setStorageMode(texture_storage_mode(descriptor.memory, address_space));
        native.setUsage(texture_usage(descriptor));
        let value = self
            .native
            .newTextureWithDescriptor(&native)
            .ok_or_else(|| RhiError::ResourceExhausted {
                reason: format!(
                    "Metal could not allocate texture {}x{}x{}",
                    descriptor.size.width,
                    descriptor.size.height,
                    descriptor.size.depth_or_array_layers
                ),
            })?;
        if let Some(label) = descriptor.label.as_deref() {
            value.setLabel(Some(&NSString::from_str(label)));
        }
        Ok(self.textures.lock().insert(NativeTexture {
            value,
            descriptor: Arc::new(descriptor.clone()),
            surface_frame: None,
        }))
    }

    pub(crate) fn create_texture_view_impl(
        &self,
        texture: TextureHandle,
        descriptor: &TextureViewDescriptor,
    ) -> RhiResult<TextureViewHandle> {
        let source = self.textures.lock().get(texture)?.clone();
        let validated = validate_texture_view(descriptor, &source.descriptor)?;
        // SAFETY: validate_texture_view proved the format, dimension and mip and layer ranges
        // against the source texture.
        let value = unsafe {
            source
                .value
                .newTextureViewWithPixelFormat_textureType_levels_slices(
                    metal_view_pixel_format(validated.format, descriptor.aspect),
                    view_texture_type(validated.dimension, source.descriptor.sample_count),
                    NSRange::new(
                        descriptor.base_mip_level as usize,
                        validated.mip_level_count as usize,
                    ),
                    NSRange::new(
                        descriptor.base_array_layer as usize,
                        validated.array_layer_count as usize,
                    ),
                )
        }
        .ok_or_else(|| RhiError::InvalidDescriptor {
            object: "texture view",
            reason: "Metal rejected the selected format, dimension, or subresource range"
                .to_string(),
        })?;
        if let Some(label) = descriptor.label.as_deref() {
            value.setLabel(Some(&NSString::from_str(label)));
        }
        Ok(self.texture_views.lock().insert(NativeTextureView {
            value,
            texture,
            descriptor: Arc::new(descriptor.clone()),
            texture_descriptor: source.descriptor,
            format: validated.format,
            dimension: validated.dimension,
            aspect: descriptor.aspect,
            base_mip_level: descriptor.base_mip_level,
            mip_level_count: validated.mip_level_count,
            base_array_layer: descriptor.base_array_layer,
            array_layer_count: validated.array_layer_count,
        }))
    }

    pub(crate) fn create_sampler_impl(
        &self,
        descriptor: &SamplerDescriptor,
    ) -> RhiResult<SamplerHandle> {
        validate_sampler_descriptor(descriptor, &self.info.capabilities)?;
        let native = MTLSamplerDescriptor::new();
        native.setMinFilter(min_mag_filter(descriptor.min_filter));
        native.setMagFilter(min_mag_filter(descriptor.mag_filter));
        native.setMipFilter(mip_filter(descriptor.mipmap_filter));
        native.setSAddressMode(address_mode(
            descriptor.address_mode_u,
            descriptor.border_color,
        ));
        native.setTAddressMode(address_mode(
            descriptor.address_mode_v,
            descriptor.border_color,
        ));
        native.setRAddressMode(address_mode(
            descriptor.address_mode_w,
            descriptor.border_color,
        ));
        native.setMaxAnisotropy(descriptor.max_anisotropy as usize);
        native.setLodMinClamp(descriptor.lod_min_clamp);
        native.setLodMaxClamp(descriptor.lod_max_clamp);
        native.setCompareFunction(
            descriptor
                .compare
                .map_or(MTLCompareFunction::Never, compare_function),
        );
        if let Some(color) = descriptor.border_color {
            native.setBorderColor(border_color(color));
        }
        if let Some(label) = descriptor.label.as_deref() {
            native.setLabel(Some(&NSString::from_str(label)));
        }
        let value = self
            .native
            .newSamplerStateWithDescriptor(&native)
            .ok_or_else(|| RhiError::ResourceExhausted {
                reason: "Metal could not allocate a sampler".to_string(),
            })?;
        Ok(self.samplers.lock().insert(NativeSampler {
            value,
            descriptor: Arc::new(descriptor.clone()),
        }))
    }

    pub(crate) fn create_shader_impl(
        &self,
        descriptor: &ShaderDescriptor,
    ) -> RhiResult<ShaderHandle> {
        if descriptor.artifact.backend != BackendId::METAL
            || descriptor.artifact.format != ArtifactFormatId::METAL_LIBRARY
        {
            return Err(RhiError::ShaderRejected {
                reason: "the direct Metal backend accepts only Metal metallib artifacts"
                    .to_string(),
            });
        }
        let abi = decode_metal_backend_abi(&descriptor.artifact.backend_abi).map_err(|error| {
            RhiError::ShaderRejected {
                reason: format!("invalid Metal backend ABI: {error}"),
            }
        })?;
        validate_shader_identity(descriptor, &abi)?;
        validate_metal_target(abi.target)?;
        if descriptor.artifact.payload.is_empty() {
            return Err(RhiError::ShaderRejected {
                reason: "the precompiled Metal library is empty".to_string(),
            });
        }
        let bytes = DispatchData::from_bytes(&descriptor.artifact.payload);
        let library = self
            .native
            .newLibraryWithData_error(&bytes)
            .map_err(|error| RhiError::ShaderRejected {
                reason: error.to_string(),
            })?;
        if let Some(label) = descriptor.label.as_deref() {
            library.setLabel(Some(&NSString::from_str(label)));
        }
        Ok(self.shaders.lock().insert(NativeShader {
            library,
            entry_points: Arc::from(abi.shader.entry_points),
        }))
    }

    pub(crate) fn create_bind_group_layout_impl(
        &self,
        descriptor: &BindGroupLayoutDescriptor,
    ) -> RhiResult<BindGroupLayoutHandle> {
        validate_bind_group_layout(descriptor, &self.info.capabilities)?;
        Ok(self
            .bind_group_layouts
            .lock()
            .insert(NativeBindGroupLayout {
                descriptor: Arc::new(descriptor.clone()),
            }))
    }

    pub(crate) fn create_bind_group_impl(
        &self,
        descriptor: &BindGroupDescriptor,
    ) -> RhiResult<BindGroupHandle> {
        ensure_unique_bindings(
            descriptor.entries.iter().map(|entry| entry.binding),
            "bind group",
        )?;
        let layout = self
            .bind_group_layouts
            .lock()
            .get(descriptor.layout)?
            .clone();
        validate_bind_group_shape(descriptor, &layout.descriptor)?;
        let resolved = descriptor
            .entries
            .iter()
            .map(|entry| self.resolve_binding(entry, &layout))
            .collect::<RhiResult<Vec<_>>>()?;
        let mut buffers = Vec::new();
        let mut dynamic_bindings = Vec::new();
        let mut buffer_sizes = Vec::new();
        for (_, metadata) in &resolved {
            let Some(metadata) = metadata else {
                continue;
            };
            buffers.push(metadata.handle);
            buffer_sizes.push(BoundBufferSizes {
                binding: metadata.binding,
                sizes: vec![metadata.binding_size],
            });
            if let Some(alignment) = metadata.alignment {
                dynamic_bindings.push(DynamicBinding {
                    binding: metadata.binding,
                    base_offset: metadata.base_offset,
                    binding_size: metadata.binding_size,
                    buffer_size: metadata.buffer_size,
                    alignment,
                });
            }
        }
        buffers.sort_unstable_by_key(|handle| handle.to_bits());
        buffers.dedup();
        dynamic_bindings.sort_unstable_by_key(|binding| binding.binding);
        buffer_sizes.sort_unstable_by_key(|binding| binding.binding);
        let native_entries = resolved
            .into_iter()
            .map(|(entry, _)| entry)
            .collect::<Vec<_>>();
        Ok(self.bind_groups.lock().insert(NativeBindGroup {
            layout: descriptor.layout,
            native_entries: Arc::from(native_entries),
            entries: Arc::from(descriptor.entries.as_slice()),
            buffers,
            dynamic_bindings,
            buffer_sizes,
        }))
    }

    fn resolve_binding(
        &self,
        entry: &BindGroupEntry,
        layout: &NativeBindGroupLayout,
    ) -> RhiResult<(NativeBinding, Option<BufferBindingMetadata>)> {
        let layout_entry = layout
            .descriptor
            .entries
            .iter()
            .find(|value| value.binding == entry.binding)
            .expect("bind group structure was validated");
        let mut buffer_metadata = None;
        let resource = match &entry.resource {
            BindingResource::Buffer(binding) => {
                let buffer = self.buffers.lock().get(binding.buffer)?.clone();
                let size = binding
                    .size
                    .unwrap_or(buffer.descriptor.size.saturating_sub(binding.offset));
                if binding
                    .offset
                    .checked_add(size)
                    .is_none_or(|end| end > buffer.descriptor.size)
                    || size == 0
                {
                    return Err(RhiError::InvalidDescriptor {
                        object: "bind group",
                        reason: format!("binding {} buffer range is invalid", entry.binding),
                    });
                }
                validate_buffer_binding(
                    layout_entry,
                    &buffer.descriptor,
                    binding.offset,
                    size,
                    &self.info.capabilities,
                )?;
                let alignment = match layout_entry.ty {
                    BindingType::Buffer {
                        ty,
                        has_dynamic_offset: true,
                        ..
                    } => Some(u64::from(match ty {
                        BufferBindingType::Uniform => {
                            self.info
                                .capabilities
                                .limits
                                .min_uniform_buffer_offset_alignment
                        }
                        BufferBindingType::Storage { .. } => {
                            self.info
                                .capabilities
                                .limits
                                .min_storage_buffer_offset_alignment
                        }
                    })),
                    _ => None,
                };
                buffer_metadata = Some(BufferBindingMetadata {
                    handle: binding.buffer,
                    binding: entry.binding,
                    base_offset: binding.offset,
                    binding_size: size,
                    buffer_size: buffer.descriptor.size,
                    alignment,
                });
                NativeBindingResource::Buffer {
                    value: buffer.value,
                    offset: binding.offset,
                    size,
                }
            }
            BindingResource::Sampler(handle) => {
                let sampler = self.samplers.lock().get(*handle)?.clone();
                validate_sampler_binding(layout_entry, &sampler.descriptor)?;
                NativeBindingResource::Sampler(sampler.value)
            }
            BindingResource::TextureView(handle) => {
                let view = self.texture_views.lock().get(*handle)?.clone();
                validate_texture_binding(
                    layout_entry,
                    &view.texture_descriptor,
                    view.format,
                    view.dimension,
                    view.aspect,
                    view.mip_level_count,
                    &self.info.capabilities,
                )?;
                NativeBindingResource::Texture(view.value)
            }
            BindingResource::BufferArray(_)
            | BindingResource::SamplerArray(_)
            | BindingResource::TextureViewArray(_) => {
                return Err(RhiError::InvalidDescriptor {
                    object: "bind group",
                    reason: format!("binding {} is a resource array", entry.binding),
                });
            }
        };
        Ok((
            NativeBinding {
                binding: entry.binding,
                resource,
            },
            buffer_metadata,
        ))
    }

    pub(crate) fn create_query_set_impl(
        &self,
        descriptor: &QuerySetDescriptor,
    ) -> RhiResult<QuerySetHandle> {
        validate_query_set_descriptor(descriptor, &self.info.capabilities)?;
        if descriptor.ty == QueryType::Timestamp {
            let query = self.create_timestamp_queries(descriptor)?;
            return Ok(self.query_sets.lock().insert(query));
        }
        let size = u64::from(descriptor.count).checked_mul(8).ok_or_else(|| {
            RhiError::InvalidDescriptor {
                object: "query set",
                reason: "query result storage size overflowed".to_string(),
            }
        })?;
        let value = self
            .native
            .newBufferWithLength_options(size as usize, MTLResourceOptions::StorageModeShared)
            .ok_or_else(|| RhiError::ResourceExhausted {
                reason: "Metal could not allocate query storage".to_string(),
            })?;
        let buffer = NativeBuffer {
            value,
            descriptor: Arc::new(BufferDescriptor {
                label: descriptor.label.clone(),
                size,
                usage: BufferUsages::QUERY_RESOLVE | BufferUsages::COPY_SRC,
                memory: MemoryIntent::CpuReadback,
            }),
            last_submission: None,
        };
        Ok(self.query_sets.lock().insert(NativeQuerySet {
            storage: NativeQueryStorage::Occlusion(buffer),
            descriptor: Arc::new(descriptor.clone()),
        }))
    }

    pub(crate) fn destroy_impl(&self, object: ObjectHandle) -> RhiResult<()> {
        let retire_after = self.submissions.lock().latest_submitted;
        let resource = match object {
            ObjectHandle::Buffer(handle) => {
                DeferredResource::Buffer(self.buffers.lock().remove(handle)?)
            }
            ObjectHandle::Texture(handle) => {
                let texture = self.textures.lock().get(handle)?.clone();
                if texture.surface_frame.is_some() {
                    return Err(RhiError::InvalidDescriptor {
                        object: "texture",
                        reason: "surface-frame textures are consumed only by present or discard"
                            .to_string(),
                    });
                }
                DeferredResource::Texture(self.textures.lock().remove(handle)?)
            }
            ObjectHandle::TextureView(handle) => {
                DeferredResource::TextureView(self.texture_views.lock().remove(handle)?)
            }
            ObjectHandle::Sampler(handle) => {
                DeferredResource::Sampler(self.samplers.lock().remove(handle)?)
            }
            ObjectHandle::Shader(handle) => {
                DeferredResource::Shader(self.shaders.lock().remove(handle)?)
            }
            ObjectHandle::RenderPipeline(handle) => DeferredResource::RenderPipeline(Box::new(
                self.render_pipelines.lock().remove(handle)?,
            )),
            ObjectHandle::ComputePipeline(handle) => DeferredResource::ComputePipeline(Box::new(
                self.compute_pipelines.lock().remove(handle)?,
            )),
            ObjectHandle::BindGroup(handle) => {
                DeferredResource::BindGroup(self.bind_groups.lock().remove(handle)?)
            }
            ObjectHandle::BindGroupLayout(handle) => {
                DeferredResource::BindGroupLayout(self.bind_group_layouts.lock().remove(handle)?)
            }
            ObjectHandle::QuerySet(handle) => {
                DeferredResource::QuerySet(self.query_sets.lock().remove(handle)?)
            }
            ObjectHandle::Surface(handle) => {
                if self
                    .surface_frames
                    .lock()
                    .any(|frame| frame.surface == handle)
                {
                    return Err(RhiError::InvalidDescriptor {
                        object: "surface",
                        reason: "surface has an acquired frame".to_string(),
                    });
                }
                let surface = self.surfaces.lock().remove(handle)?;
                surface.acquisition.stop();
                DeferredResource::Surface(surface)
            }
        };
        self.deferred.lock().push(DeferredObject {
            retire_after,
            _resource: resource,
        });
        Ok(())
    }
}

#[cfg(test)]
#[path = "../tests/macos/resource_creation/mod.rs"]
mod tests;
