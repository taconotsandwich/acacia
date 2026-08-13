use std::sync::{Arc, Mutex};

use acacia_rhi::{
    validation::{
        validate_buffer_descriptor, validate_sampler_descriptor, validate_texture_descriptor,
        validate_texture_view,
    },
    BufferDescriptor, BufferHandle, BufferUsages, GraphicsFeatures, MemoryIntent, ObjectHandle,
    RhiError, RhiResult, SamplerDescriptor, SamplerHandle, SurfaceFrameHandle, TextureAspect,
    TextureDescriptor, TextureFormat, TextureHandle, TextureViewDescriptor, TextureViewDimension,
    TextureViewHandle,
};
use ash::vk;

use super::{
    device::{lock, DeviceOwner, VulkanDevice},
    error::resource_error,
    formats::native_texture_format,
    image, mappings,
    memory::{select_lazy_memory_type, select_memory_type, select_non_lazy_memory_type},
};

pub(super) struct NativeBuffer {
    pub value: vk::Buffer,
    pub memory: vk::DeviceMemory,
    pub descriptor: Arc<BufferDescriptor>,
    owner: Arc<DeviceOwner>,
}

pub(super) struct NativeTexture {
    pub value: vk::Image,
    pub memory: vk::DeviceMemory,
    pub format: vk::Format,
    pub descriptor: Arc<TextureDescriptor>,
    pub surface_frame: Mutex<Option<SurfaceFrameHandle>>,
    // Swapchain images must end recording in PRESENT_SRC_KHR. The future recording path reads
    // this tracked requirement and owns the transition; presentation must not inject it.
    pub required_final_layout: Option<vk::ImageLayout>,
    pub destroy_image: bool,
    pub(super) owner: Arc<DeviceOwner>,
}

pub(super) struct NativeTextureView {
    pub value: vk::ImageView,
    pub texture: TextureHandle,
    pub descriptor: Arc<TextureViewDescriptor>,
    pub texture_descriptor: Arc<TextureDescriptor>,
    pub format: TextureFormat,
    pub dimension: TextureViewDimension,
    pub aspect: TextureAspect,
    pub base_mip_level: u32,
    pub mip_level_count: u32,
    pub base_array_layer: u32,
    pub array_layer_count: u32,
    _source: Arc<NativeTexture>,
    owner: Arc<DeviceOwner>,
}

pub(super) struct NativeSampler {
    pub value: vk::Sampler,
    pub descriptor: Arc<SamplerDescriptor>,
    owner: Arc<DeviceOwner>,
}

impl Drop for NativeBuffer {
    fn drop(&mut self) {
        // SAFETY: this wrapper uniquely owns both handles. Vulkan requires the bound object to be
        // destroyed before its memory is freed.
        unsafe {
            self.owner.raw().destroy_buffer(self.value, None);
            if self.memory != vk::DeviceMemory::null() {
                self.owner.free_memory(self.memory);
            }
        }
    }
}

impl Drop for NativeTexture {
    fn drop(&mut self) {
        // SAFETY: dependent views are removed first by table order or destroy_impl, and this
        // wrapper uniquely owns the image and its dedicated memory.
        unsafe {
            if self.destroy_image {
                self.owner.raw().destroy_image(self.value, None);
            }
            if self.memory != vk::DeviceMemory::null() {
                self.owner.free_memory(self.memory);
            }
        }
    }
}

impl Drop for NativeTextureView {
    fn drop(&mut self) {
        // SAFETY: this wrapper uniquely owns the image view and retains the logical device.
        unsafe { self.owner.raw().destroy_image_view(self.value, None) };
    }
}

impl Drop for NativeSampler {
    fn drop(&mut self) {
        // SAFETY: this wrapper uniquely owns the sampler and retains the logical device.
        unsafe { self.owner.raw().destroy_sampler(self.value, None) };
        self.owner.release_sampler();
    }
}

impl VulkanDevice {
    pub(super) fn create_buffer_impl(
        &self,
        descriptor: &BufferDescriptor,
    ) -> RhiResult<BufferHandle> {
        validate_buffer_descriptor(descriptor, &self.adapter().capabilities)?;

        let create_info = vk::BufferCreateInfo::default()
            .size(descriptor.size)
            .usage(mappings::buffer_usage(descriptor.usage))
            .sharing_mode(vk::SharingMode::EXCLUSIVE);
        // SAFETY: create_info contains no dangling pointers and the retained owner keeps the
        // logical device alive.
        let value = unsafe { self.owner.raw().create_buffer(&create_info, None) }
            .map_err(|error| resource_error("failed to create a Vulkan buffer", error))?;
        let mut native = NativeBuffer {
            value,
            memory: vk::DeviceMemory::null(),
            descriptor: Arc::new(descriptor.clone()),
            owner: Arc::clone(&self.owner),
        };
        // SAFETY: value was created by this logical device and remains alive in native.
        let requirements = unsafe { self.owner.raw().get_buffer_memory_requirements(value) };
        let memory = allocate_memory(
            &self.owner,
            requirements,
            descriptor.memory,
            descriptor.usage.contains(BufferUsages::MAP_READ),
            false,
            DedicatedResource::Buffer(value),
        )?;
        native.memory = memory;
        // SAFETY: the allocation uses a compatible memory type, is large enough for the queried
        // requirements, and offset zero satisfies every alignment.
        unsafe { self.owner.raw().bind_buffer_memory(value, memory, 0) }
            .map_err(|error| resource_error("failed to bind Vulkan buffer memory", error))?;

        Ok(lock(&self.buffers).insert(Arc::new(native)))
    }

    pub(super) fn create_texture_impl(
        &self,
        descriptor: &TextureDescriptor,
    ) -> RhiResult<TextureHandle> {
        validate_texture_descriptor(descriptor, &self.adapter().capabilities)?;
        let format = native_format(&self.owner, descriptor.format, "texture")?;
        let transient = descriptor.memory == MemoryIntent::TransientAttachment;
        let native = if transient {
            match self.create_texture_attempt(descriptor, format, true) {
                Ok(native) => native,
                Err(error) if should_retry_transient(&error) => {
                    self.create_texture_attempt(descriptor, format, false)?
                }
                Err(error) => return Err(error),
            }
        } else {
            self.create_texture_attempt(descriptor, format, false)?
        };

        Ok(lock(&self.textures).insert(Arc::new(native)))
    }

    fn create_texture_attempt(
        &self,
        descriptor: &TextureDescriptor,
        format: vk::Format,
        transient: bool,
    ) -> RhiResult<NativeTexture> {
        let create_info = image::create_info(descriptor, format, transient);
        let format_properties = self
            .owner
            .image_format_properties(
                create_info.format,
                create_info.image_type,
                create_info.tiling,
                create_info.usage,
                create_info.flags,
            )
            .map_err(|error| {
                resource_error("failed to query exact Vulkan image format support", error)
            })?;
        image::validate_format_properties(
            descriptor,
            &create_info,
            format_properties,
            self.owner.physical_limits(),
        )?;
        // SAFETY: create_info contains only by-value image parameters and no dangling pointers.
        let value = unsafe { self.owner.raw().create_image(&create_info, None) }
            .map_err(|error| resource_error("failed to create a Vulkan image", error))?;
        let mut native = NativeTexture {
            value,
            memory: vk::DeviceMemory::null(),
            format,
            descriptor: Arc::new(descriptor.clone()),
            surface_frame: Mutex::new(None),
            required_final_layout: None,
            destroy_image: true,
            owner: Arc::clone(&self.owner),
        };
        // SAFETY: value was created by this logical device and remains alive in native.
        let requirements = unsafe { self.owner.raw().get_image_memory_requirements(value) };
        image::validate_resource_size(requirements.size, format_properties.max_resource_size)?;
        let memory = allocate_memory(
            &self.owner,
            requirements,
            descriptor.memory,
            false,
            transient,
            DedicatedResource::Image(value),
        )?;
        native.memory = memory;
        // SAFETY: the allocation satisfies the queried requirements and is dedicated to value.
        unsafe { self.owner.raw().bind_image_memory(value, memory, 0) }
            .map_err(|error| resource_error("failed to bind Vulkan image memory", error))?;

        Ok(native)
    }

    pub(super) fn create_texture_view_impl(
        &self,
        texture: TextureHandle,
        descriptor: &TextureViewDescriptor,
    ) -> RhiResult<TextureViewHandle> {
        let (source, image, source_format, texture_descriptor) = {
            let textures = lock(&self.textures);
            let source = textures.get(texture)?;
            (
                Arc::clone(source),
                source.value,
                source.format,
                Arc::clone(&source.descriptor),
            )
        };
        let validated = validate_texture_view(descriptor, &texture_descriptor)?;
        if validated.dimension == TextureViewDimension::CubeArray
            && !self
                .enabled_features()
                .contains(GraphicsFeatures::CUBE_ARRAY_TEXTURES)
        {
            return Err(RhiError::RequiredFeatureMissing {
                feature: "CUBE_ARRAY_TEXTURES",
            });
        }
        let format = if validated.format == texture_descriptor.format {
            source_format
        } else {
            native_format(&self.owner, validated.format, "texture view")?
        };
        let format_capabilities = self
            .adapter()
            .capabilities
            .formats
            .iter()
            .find(|capabilities| capabilities.format == validated.format)
            .ok_or_else(|| RhiError::InvalidDescriptor {
                object: "texture view",
                reason: "view format is not advertised by the Vulkan adapter".to_string(),
            })?;
        let native_view_usage = mappings::image_view_usage(
            texture_descriptor.usage,
            format_capabilities.allowed_usages,
            validated.format,
        );
        if native_view_usage.is_empty() {
            return Err(RhiError::UsageMismatch {
                reason: "texture view format has no view-capable usage requested by its parent"
                    .to_string(),
            });
        }
        let subresource_range = vk::ImageSubresourceRange::default()
            .aspect_mask(mappings::image_aspects(validated.format, descriptor.aspect))
            .base_mip_level(descriptor.base_mip_level)
            .level_count(validated.mip_level_count)
            .base_array_layer(descriptor.base_array_layer)
            .layer_count(validated.array_layer_count);
        let mut usage_info = vk::ImageViewUsageCreateInfo::default().usage(native_view_usage);
        let create_info = vk::ImageViewCreateInfo::default()
            .image(image)
            .view_type(mappings::image_view_type(validated.dimension))
            .format(format)
            .subresource_range(subresource_range)
            .push_next(&mut usage_info);
        // SAFETY: the serialized API gate keeps image live for this call; the validated range,
        // aspect, dimension, and format all belong to that image.
        let value = unsafe { self.owner.raw().create_image_view(&create_info, None) }
            .map_err(|error| resource_error("failed to create a Vulkan image view", error))?;
        let native = NativeTextureView {
            value,
            texture,
            descriptor: Arc::new(descriptor.clone()),
            texture_descriptor,
            format: validated.format,
            dimension: validated.dimension,
            aspect: descriptor.aspect,
            base_mip_level: descriptor.base_mip_level,
            mip_level_count: validated.mip_level_count,
            base_array_layer: descriptor.base_array_layer,
            array_layer_count: validated.array_layer_count,
            _source: source,
            owner: Arc::clone(&self.owner),
        };

        Ok(lock(&self.texture_views).insert(Arc::new(native)))
    }

    pub(super) fn create_sampler_impl(
        &self,
        descriptor: &SamplerDescriptor,
    ) -> RhiResult<SamplerHandle> {
        validate_sampler_descriptor(descriptor, &self.adapter().capabilities)?;
        let anisotropic = descriptor.max_anisotropy > 1;
        if anisotropic && !self.owner.sampler_anisotropy() {
            return Err(RhiError::Unsupported {
                operation: "anisotropic Vulkan samplers on this device",
            });
        }
        if f32::from(descriptor.max_anisotropy) > self.owner.max_sampler_anisotropy() {
            return Err(RhiError::InvalidDescriptor {
                object: "sampler",
                reason: format!(
                    "max_anisotropy {} exceeds the Vulkan device limit {}",
                    descriptor.max_anisotropy,
                    self.owner.max_sampler_anisotropy()
                ),
            });
        }
        let create_info = vk::SamplerCreateInfo::default()
            .mag_filter(mappings::filter(descriptor.mag_filter))
            .min_filter(mappings::filter(descriptor.min_filter))
            .mipmap_mode(mappings::mipmap_mode(descriptor.mipmap_filter))
            .address_mode_u(mappings::address_mode(descriptor.address_mode_u))
            .address_mode_v(mappings::address_mode(descriptor.address_mode_v))
            .address_mode_w(mappings::address_mode(descriptor.address_mode_w))
            .anisotropy_enable(anisotropic)
            .max_anisotropy(f32::from(descriptor.max_anisotropy))
            .compare_enable(descriptor.compare.is_some())
            .compare_op(
                descriptor
                    .compare
                    .map_or(vk::CompareOp::NEVER, mappings::compare_op),
            )
            .min_lod(descriptor.lod_min_clamp)
            .max_lod(descriptor.lod_max_clamp)
            .border_color(descriptor.border_color.map_or(
                vk::BorderColor::FLOAT_TRANSPARENT_BLACK,
                mappings::border_color,
            ));
        self.owner.reserve_sampler()?;
        // SAFETY: every enum and numeric field has passed shared and Vulkan-specific validation.
        let value = match unsafe { self.owner.raw().create_sampler(&create_info, None) } {
            Ok(value) => value,
            Err(error) => {
                self.owner.release_sampler();
                return Err(resource_error("failed to create a Vulkan sampler", error));
            }
        };
        let native = NativeSampler {
            value,
            descriptor: Arc::new(descriptor.clone()),
            owner: Arc::clone(&self.owner),
        };

        Ok(lock(&self.samplers).insert(Arc::new(native)))
    }

    pub(super) fn destroy_impl(&self, object: ObjectHandle) -> RhiResult<()> {
        match object {
            ObjectHandle::Buffer(handle) => {
                drop(lock(&self.buffers).remove(handle)?);
                self.barrier_state.remove_buffer(handle);
            }
            ObjectHandle::Texture(handle) => {
                {
                    let textures = lock(&self.textures);
                    let texture = textures.get(handle)?;
                    if lock(&texture.surface_frame).is_some() {
                        return Err(RhiError::Unsupported {
                            operation: "destroying an acquired Vulkan surface texture directly",
                        });
                    }
                }
                let views = lock(&self.texture_views).remove_where(|view| view.texture == handle);
                drop(views);
                drop(lock(&self.textures).remove(handle)?);
                self.barrier_state.remove_texture(handle);
            }
            ObjectHandle::TextureView(handle) => {
                drop(lock(&self.texture_views).remove(handle)?);
            }
            ObjectHandle::Sampler(handle) => drop(lock(&self.samplers).remove(handle)?),
            ObjectHandle::Surface(handle) => return self.destroy_surface_impl(handle),
            ObjectHandle::Shader(handle) => drop(lock(&self.shaders).remove(handle)?),
            ObjectHandle::RenderPipeline(handle) => {
                drop(lock(&self.render_pipelines).remove(handle)?);
            }
            ObjectHandle::ComputePipeline(handle) => {
                drop(lock(&self.compute_pipelines).remove(handle)?);
            }
            ObjectHandle::BindGroup(handle) => drop(lock(&self.bind_groups).remove(handle)?),
            ObjectHandle::BindGroupLayout(handle) => {
                drop(lock(&self.bind_group_layouts).remove(handle)?);
            }
            _ => {
                return Err(RhiError::Unsupported {
                    operation: "destroying this Vulkan object type",
                });
            }
        }
        Ok(())
    }
}

#[derive(Clone, Copy)]
enum DedicatedResource {
    Buffer(vk::Buffer),
    Image(vk::Image),
}

fn allocate_memory(
    owner: &DeviceOwner,
    requirements: vk::MemoryRequirements,
    intent: MemoryIntent,
    map_read: bool,
    require_lazy: bool,
    resource: DedicatedResource,
) -> RhiResult<vk::DeviceMemory> {
    let memory_type_index = if require_lazy {
        select_lazy_memory_type(
            requirements.memory_type_bits,
            requirements.size,
            owner.memory_properties(),
            intent,
            map_read,
        )
    } else if intent == MemoryIntent::TransientAttachment {
        select_non_lazy_memory_type(
            requirements.memory_type_bits,
            requirements.size,
            owner.memory_properties(),
            intent,
            map_read,
        )
    } else {
        select_memory_type(
            requirements.memory_type_bits,
            requirements.size,
            owner.memory_properties(),
            intent,
            map_read,
        )
    }
    .ok_or_else(|| RhiError::ResourceExhausted {
        reason: format!(
            "Vulkan has no compatible memory type for {intent:?} (mask {:#010x})",
            requirements.memory_type_bits
        ),
    })?;
    allocate_dedicated(owner, requirements.size, memory_type_index, resource)
}

fn allocate_dedicated(
    owner: &DeviceOwner,
    size: vk::DeviceSize,
    memory_type_index: u32,
    resource: DedicatedResource,
) -> RhiResult<vk::DeviceMemory> {
    owner.reserve_memory_allocation()?;
    let mut dedicated = match resource {
        DedicatedResource::Buffer(buffer) => {
            vk::MemoryDedicatedAllocateInfo::default().buffer(buffer)
        }
        DedicatedResource::Image(image) => vk::MemoryDedicatedAllocateInfo::default().image(image),
    };
    let allocate_info = vk::MemoryAllocateInfo::default()
        .allocation_size(size)
        .memory_type_index(memory_type_index)
        .push_next(&mut dedicated);
    // SAFETY: the selected type is compatible with the resource requirements, and the dedicated
    // resource remains live until the allocation is either bound or cleaned up by its wrapper.
    match unsafe { owner.raw().allocate_memory(&allocate_info, None) } {
        Ok(memory) => Ok(memory),
        Err(error) => {
            owner.release_memory_allocation();
            Err(resource_error(
                "failed to allocate Vulkan resource memory",
                error,
            ))
        }
    }
}

fn native_format(
    owner: &DeviceOwner,
    format: TextureFormat,
    object: &'static str,
) -> RhiResult<vk::Format> {
    native_texture_format(format, |candidate| owner.format_properties(candidate)).ok_or_else(|| {
        RhiError::InvalidDescriptor {
            object,
            reason: format!("format {format:?} has no Vulkan representation on this device"),
        }
    })
}

fn should_retry_transient(error: &RhiError) -> bool {
    !matches!(error, RhiError::DeviceLost { .. })
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use acacia_rhi::{
        BufferDescriptor, BufferUsages, Extent3d, GraphicsFeatures, MemoryIntent, ObjectHandle,
        ObjectKind, RhiDevice, RhiError, SamplerDescriptor, TextureDescriptor, TextureDimension,
        TextureFormat, TextureUsages, TextureViewDescriptor,
    };

    use super::super::{device::VulkanDevice, instance::VulkanInstance};
    use super::should_retry_transient;

    #[test]
    fn transient_retry_preserves_device_loss() {
        assert!(!should_retry_transient(&RhiError::DeviceLost {
            reason: "lost".to_string(),
        }));
        assert!(should_retry_transient(&RhiError::ResourceExhausted {
            reason: "lazy allocation unavailable".to_string(),
        }));
    }

    // The default suite runs on machines without a Vulkan loader or physical device.
    #[test]
    #[ignore]
    fn live_resources_create_destroy_and_cascade_views() {
        let instance = Arc::new(VulkanInstance::new().expect("a Vulkan loader is available"));
        let Some((physical_device, adapter)) = instance
            .advertised_adapter(0)
            .expect("the Vulkan adapter query succeeds")
        else {
            return;
        };
        if !adapter.capabilities.formats.iter().any(|capabilities| {
            capabilities.format == TextureFormat::Rgba8Unorm
                && capabilities
                    .allowed_usages
                    .contains(TextureUsages::TEXTURE_BINDING)
        }) {
            return;
        }
        let device = VulkanDevice::new(
            Arc::clone(&instance),
            physical_device,
            adapter,
            GraphicsFeatures::empty(),
        )
        .expect("the Vulkan logical device is created");
        let buffer = device
            .create_buffer(&BufferDescriptor {
                label: Some("live buffer".into()),
                size: 64,
                usage: BufferUsages::COPY_DST,
                memory: MemoryIntent::GpuOnly,
            })
            .expect("buffer creation succeeds");
        let texture = device
            .create_texture(&TextureDescriptor {
                label: Some("live texture".into()),
                size: Extent3d {
                    width: 4,
                    height: 4,
                    depth_or_array_layers: 1,
                },
                mip_level_count: 1,
                sample_count: 1,
                dimension: TextureDimension::D2,
                format: TextureFormat::Rgba8Unorm,
                usage: TextureUsages::TEXTURE_BINDING,
                memory: MemoryIntent::GpuOnly,
                view_formats: Vec::new(),
            })
            .expect("texture creation succeeds");
        let view = device
            .create_texture_view(texture, &TextureViewDescriptor::default())
            .expect("texture-view creation succeeds");
        let sampler = device
            .create_sampler(&SamplerDescriptor::default())
            .expect("sampler creation succeeds");

        device.destroy(ObjectHandle::Texture(texture)).unwrap();
        assert!(matches!(
            device.destroy(ObjectHandle::TextureView(view)),
            Err(RhiError::InvalidHandle {
                kind: ObjectKind::TextureView,
                ..
            })
        ));
        device.destroy(ObjectHandle::Buffer(buffer)).unwrap();
        device.destroy(ObjectHandle::Sampler(sampler)).unwrap();
    }
}
