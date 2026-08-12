use std::sync::Arc;

use acacia_rhi::{
    validation::{
        ensure_unique_bindings, validate_bind_group_layout, validate_bind_group_shape,
        validate_buffer_binding, validate_sampler_binding, validate_texture_binding,
        BoundBufferSizes, DynamicBinding,
    },
    BindGroupDescriptor, BindGroupEntry, BindGroupHandle, BindGroupLayoutDescriptor,
    BindGroupLayoutEntry, BindGroupLayoutHandle, BindingResource, BindingType, BufferBinding,
    BufferBindingType, BufferHandle, GraphicsFeatures, RhiError, RhiResult, ShaderStages,
};
use ash::vk;

use super::{
    device::{lock, DeviceOwner, VulkanDevice},
    error::resource_error,
    resources::{NativeBuffer, NativeSampler, NativeTextureView},
};

pub(super) struct NativeBindGroupLayout {
    pub value: vk::DescriptorSetLayout,
    pub descriptor: Arc<BindGroupLayoutDescriptor>,
    owner: Arc<DeviceOwner>,
}

pub(super) struct NativeBindGroup {
    pub _value: vk::DescriptorSet,
    pub _layout: BindGroupLayoutHandle,
    pub _entries: Arc<[BindGroupEntry]>,
    pub _buffers: Vec<BufferHandle>,
    pub _dynamic_bindings: Vec<DynamicBinding>,
    pub _buffer_sizes: Vec<BoundBufferSizes>,
    pool: vk::DescriptorPool,
    _resources: Vec<RetainedResource>,
    owner: Arc<DeviceOwner>,
}

enum RetainedResource {
    Buffer { _value: Arc<NativeBuffer> },
    Sampler { _value: Arc<NativeSampler> },
    TextureView { _value: Arc<NativeTextureView> },
}

impl Drop for NativeBindGroupLayout {
    fn drop(&mut self) {
        // SAFETY: this wrapper uniquely owns the layout and retains its logical device.
        unsafe {
            self.owner
                .raw()
                .destroy_descriptor_set_layout(self.value, None)
        };
    }
}

impl Drop for NativeBindGroup {
    fn drop(&mut self) {
        // SAFETY: this wrapper uniquely owns the pool; destroying it releases its one set.
        unsafe { self.owner.raw().destroy_descriptor_pool(self.pool, None) };
    }
}

impl VulkanDevice {
    pub(super) fn create_bind_group_layout_impl(
        &self,
        descriptor: &BindGroupLayoutDescriptor,
    ) -> RhiResult<BindGroupLayoutHandle> {
        validate_bind_group_layout(descriptor, &self.adapter().capabilities)?;
        let bindings = descriptor
            .entries
            .iter()
            .map(|entry| {
                Ok(vk::DescriptorSetLayoutBinding::default()
                    .binding(entry.binding)
                    .descriptor_type(descriptor_type(entry.ty))
                    .descriptor_count(entry.count.unwrap_or(1))
                    .stage_flags(shader_stages(entry.visibility)))
            })
            .collect::<RhiResult<Vec<_>>>()?;
        let partial = self
            .enabled_features()
            .contains(GraphicsFeatures::PARTIALLY_BOUND_BINDING_ARRAY);
        let binding_flags = descriptor
            .entries
            .iter()
            .map(|entry| {
                if partial && entry.count.is_some() {
                    vk::DescriptorBindingFlags::PARTIALLY_BOUND
                } else {
                    vk::DescriptorBindingFlags::empty()
                }
            })
            .collect::<Vec<_>>();
        let mut flags_info =
            vk::DescriptorSetLayoutBindingFlagsCreateInfo::default().binding_flags(&binding_flags);
        let mut create_info = vk::DescriptorSetLayoutCreateInfo::default().bindings(&bindings);
        if binding_flags.iter().any(|flags| !flags.is_empty()) {
            create_info = create_info.push_next(&mut flags_info);
        }
        // SAFETY: all borrowed arrays outlive this synchronous call and every binding passed shared
        // validation against the enabled device capabilities.
        let value = unsafe {
            self.owner
                .raw()
                .create_descriptor_set_layout(&create_info, None)
        }
        .map_err(|error| {
            resource_error("failed to create a Vulkan descriptor set layout", error)
        })?;
        Ok(
            lock(&self.bind_group_layouts).insert(NativeBindGroupLayout {
                value,
                descriptor: Arc::new(descriptor.clone()),
                owner: Arc::clone(&self.owner),
            }),
        )
    }

    pub(super) fn create_bind_group_impl(
        &self,
        descriptor: &BindGroupDescriptor,
    ) -> RhiResult<BindGroupHandle> {
        ensure_unique_bindings(
            descriptor.entries.iter().map(|entry| entry.binding),
            "bind group",
        )?;
        let (layout_value, layout_descriptor) = {
            let layouts = lock(&self.bind_group_layouts);
            let layout = layouts.get(descriptor.layout)?;
            (layout.value, Arc::clone(&layout.descriptor))
        };
        validate_bind_group_shape(descriptor, &layout_descriptor, &self.adapter().capabilities)?;
        let prepared = descriptor
            .entries
            .iter()
            .map(|entry| {
                let expected = layout_descriptor
                    .entries
                    .iter()
                    .find(|expected| expected.binding == entry.binding)
                    .expect("bind group shape was validated");
                self.prepare_binding(entry, expected)
            })
            .collect::<RhiResult<Vec<_>>>()?;
        let pool_sizes = descriptor_pool_sizes(&layout_descriptor.entries)?;
        let pool_info = vk::DescriptorPoolCreateInfo::default()
            .max_sets(1)
            .pool_sizes(&pool_sizes);
        // SAFETY: the pool sizes are the exact aggregate for one validated layout.
        let pool = unsafe { self.owner.raw().create_descriptor_pool(&pool_info, None) }
            .map_err(|error| resource_error("failed to create a Vulkan descriptor pool", error))?;
        let layouts = [layout_value];
        let allocate_info = vk::DescriptorSetAllocateInfo::default()
            .descriptor_pool(pool)
            .set_layouts(&layouts);
        // SAFETY: pool and layout belong to this device and remain live for the allocation.
        let value = match unsafe { self.owner.raw().allocate_descriptor_sets(&allocate_info) } {
            Ok(sets) => sets[0],
            Err(error) => {
                // SAFETY: no descriptor set was returned, and this function still owns the pool.
                unsafe { self.owner.raw().destroy_descriptor_pool(pool, None) };
                return Err(resource_error(
                    "failed to allocate a Vulkan descriptor set",
                    error,
                ));
            }
        };
        let writes = prepared
            .iter()
            .filter(|entry| !entry.infos.is_empty())
            .map(|entry| entry.write(value))
            .collect::<Vec<_>>();
        // SAFETY: every write references stable prepared info through this synchronous call; all
        // handles belong to this device and match the allocated set's validated layout.
        unsafe { self.owner.raw().update_descriptor_sets(&writes, &[]) };

        let mut buffers = prepared
            .iter()
            .flat_map(|entry| entry.buffer_handles.iter().copied())
            .collect::<Vec<_>>();
        buffers.sort_unstable_by_key(|handle| handle.to_bits());
        buffers.dedup();
        let mut dynamic_bindings = prepared
            .iter()
            .filter_map(|entry| entry.dynamic_binding.clone())
            .collect::<Vec<_>>();
        dynamic_bindings.sort_unstable_by_key(|binding| binding.binding);
        let mut buffer_sizes = prepared
            .iter()
            .filter_map(|entry| {
                entry.buffer_sizes.as_ref().map(|sizes| BoundBufferSizes {
                    binding: entry.binding,
                    sizes: sizes.clone(),
                })
            })
            .collect::<Vec<_>>();
        buffer_sizes.sort_unstable_by_key(|binding| binding.binding);
        let resources = prepared
            .into_iter()
            .flat_map(|entry| entry.resources)
            .collect();
        Ok(lock(&self.bind_groups).insert(NativeBindGroup {
            _value: value,
            _layout: descriptor.layout,
            _entries: Arc::from(descriptor.entries.as_slice()),
            _buffers: buffers,
            _dynamic_bindings: dynamic_bindings,
            _buffer_sizes: buffer_sizes,
            pool,
            _resources: resources,
            owner: Arc::clone(&self.owner),
        }))
    }

    fn prepare_binding(
        &self,
        entry: &BindGroupEntry,
        expected: &BindGroupLayoutEntry,
    ) -> RhiResult<PreparedBinding> {
        match &entry.resource {
            BindingResource::Buffer(binding) => {
                self.prepare_buffers(entry.binding, expected, &[*binding])
            }
            BindingResource::BufferArray(bindings) => {
                self.prepare_buffers(entry.binding, expected, bindings)
            }
            BindingResource::Sampler(handle) => {
                self.prepare_samplers(entry.binding, expected, &[*handle])
            }
            BindingResource::SamplerArray(handles) => {
                self.prepare_samplers(entry.binding, expected, handles)
            }
            BindingResource::TextureView(handle) => {
                self.prepare_texture_views(entry.binding, expected, &[*handle])
            }
            BindingResource::TextureViewArray(handles) => {
                self.prepare_texture_views(entry.binding, expected, handles)
            }
        }
    }

    fn prepare_buffers(
        &self,
        binding_number: u32,
        expected: &BindGroupLayoutEntry,
        bindings: &[BufferBinding],
    ) -> RhiResult<PreparedBinding> {
        let mut infos = Vec::with_capacity(bindings.len());
        let mut resources = Vec::with_capacity(bindings.len());
        let mut handles = Vec::with_capacity(bindings.len());
        let mut sizes = Vec::with_capacity(bindings.len());
        for binding in bindings {
            let buffer = Arc::clone(lock(&self.buffers).get(binding.buffer)?);
            let end = binding
                .offset
                .checked_add(
                    binding
                        .size
                        .unwrap_or(buffer.descriptor.size.saturating_sub(binding.offset)),
                )
                .ok_or_else(|| invalid("buffer binding range overflows"))?;
            if binding.offset >= buffer.descriptor.size || end > buffer.descriptor.size {
                return Err(invalid("buffer binding range is empty or out of bounds"));
            }
            let size = end - binding.offset;
            validate_buffer_binding(
                expected,
                &buffer.descriptor,
                binding.offset,
                size,
                &self.adapter().capabilities,
            )?;
            infos.push(
                vk::DescriptorBufferInfo::default()
                    .buffer(buffer.value)
                    .offset(binding.offset)
                    .range(size),
            );
            resources.push(RetainedResource::Buffer {
                _value: Arc::clone(&buffer),
            });
            handles.push(binding.buffer);
            sizes.push(size);
        }
        let dynamic_binding = if matches!(
            expected.ty,
            BindingType::Buffer {
                has_dynamic_offset: true,
                ..
            }
        ) {
            let BindingType::Buffer { ty, .. } = expected.ty else {
                unreachable!("the pattern above established a buffer binding")
            };
            let alignment = match ty {
                BufferBindingType::Uniform => u64::from(
                    self.adapter()
                        .capabilities
                        .limits
                        .min_uniform_buffer_offset_alignment,
                ),
                BufferBindingType::Storage { .. } => u64::from(
                    self.adapter()
                        .capabilities
                        .limits
                        .min_storage_buffer_offset_alignment,
                ),
            };
            let binding = bindings[0];
            let buffer_size = {
                let buffers = lock(&self.buffers);
                buffers.get(binding.buffer)?.descriptor.size
            };
            Some(DynamicBinding {
                binding: binding_number,
                base_offset: binding.offset,
                binding_size: sizes[0],
                buffer_size,
                alignment,
            })
        } else {
            None
        };
        Ok(PreparedBinding {
            binding: binding_number,
            descriptor_type: descriptor_type(expected.ty),
            infos: PreparedInfos::Buffers(infos),
            resources,
            buffer_handles: handles,
            buffer_sizes: Some(sizes),
            dynamic_binding,
        })
    }

    fn prepare_samplers(
        &self,
        binding_number: u32,
        expected: &BindGroupLayoutEntry,
        handles: &[acacia_rhi::SamplerHandle],
    ) -> RhiResult<PreparedBinding> {
        let mut infos = Vec::with_capacity(handles.len());
        let mut resources = Vec::with_capacity(handles.len());
        for handle in handles {
            let sampler = Arc::clone(lock(&self.samplers).get(*handle)?);
            validate_sampler_binding(expected, &sampler.descriptor)?;
            infos.push(vk::DescriptorImageInfo::default().sampler(sampler.value));
            resources.push(RetainedResource::Sampler { _value: sampler });
        }
        Ok(PreparedBinding {
            binding: binding_number,
            descriptor_type: descriptor_type(expected.ty),
            infos: PreparedInfos::Images(infos),
            resources,
            buffer_handles: Vec::new(),
            buffer_sizes: None,
            dynamic_binding: None,
        })
    }

    fn prepare_texture_views(
        &self,
        binding_number: u32,
        expected: &BindGroupLayoutEntry,
        handles: &[acacia_rhi::TextureViewHandle],
    ) -> RhiResult<PreparedBinding> {
        let mut infos = Vec::with_capacity(handles.len());
        let mut resources = Vec::with_capacity(handles.len());
        for handle in handles {
            let view = Arc::clone(lock(&self.texture_views).get(*handle)?);
            validate_texture_binding(
                expected,
                &view.texture_descriptor,
                view.format,
                view.dimension,
                view.aspect,
                view.mip_level_count,
                &self.adapter().capabilities,
            )?;
            let image_layout = match expected.ty {
                BindingType::Texture { .. } => vk::ImageLayout::SHADER_READ_ONLY_OPTIMAL,
                BindingType::StorageTexture { .. } => vk::ImageLayout::GENERAL,
                _ => unreachable!("bind group shape established a texture binding"),
            };
            infos.push(
                vk::DescriptorImageInfo::default()
                    .image_view(view.value)
                    .image_layout(image_layout),
            );
            resources.push(RetainedResource::TextureView { _value: view });
        }
        Ok(PreparedBinding {
            binding: binding_number,
            descriptor_type: descriptor_type(expected.ty),
            infos: PreparedInfos::Images(infos),
            resources,
            buffer_handles: Vec::new(),
            buffer_sizes: None,
            dynamic_binding: None,
        })
    }
}

struct PreparedBinding {
    binding: u32,
    descriptor_type: vk::DescriptorType,
    infos: PreparedInfos,
    resources: Vec<RetainedResource>,
    buffer_handles: Vec<BufferHandle>,
    buffer_sizes: Option<Vec<u64>>,
    dynamic_binding: Option<DynamicBinding>,
}

enum PreparedInfos {
    Buffers(Vec<vk::DescriptorBufferInfo>),
    Images(Vec<vk::DescriptorImageInfo>),
}

impl PreparedInfos {
    fn is_empty(&self) -> bool {
        match self {
            Self::Buffers(infos) => infos.is_empty(),
            Self::Images(infos) => infos.is_empty(),
        }
    }
}

impl PreparedBinding {
    fn write(&self, set: vk::DescriptorSet) -> vk::WriteDescriptorSet<'_> {
        let write = vk::WriteDescriptorSet::default()
            .dst_set(set)
            .dst_binding(self.binding)
            .descriptor_type(self.descriptor_type);
        match &self.infos {
            PreparedInfos::Buffers(infos) => write.buffer_info(infos),
            PreparedInfos::Images(infos) => write.image_info(infos),
        }
    }
}

fn descriptor_pool_sizes(
    entries: &[BindGroupLayoutEntry],
) -> RhiResult<Vec<vk::DescriptorPoolSize>> {
    let mut sizes = Vec::<vk::DescriptorPoolSize>::new();
    for entry in entries {
        let ty = descriptor_type(entry.ty);
        let count = entry.count.unwrap_or(1);
        if let Some(size) = sizes.iter_mut().find(|size| size.ty == ty) {
            size.descriptor_count = size
                .descriptor_count
                .checked_add(count)
                .ok_or_else(|| invalid("descriptor pool size overflows u32"))?;
        } else {
            sizes.push(vk::DescriptorPoolSize {
                ty,
                descriptor_count: count,
            });
        }
    }
    sizes.sort_unstable_by_key(|size| size.ty.as_raw());
    Ok(sizes)
}

fn descriptor_type(value: BindingType) -> vk::DescriptorType {
    match value {
        BindingType::Buffer {
            ty: BufferBindingType::Uniform,
            has_dynamic_offset: false,
            ..
        } => vk::DescriptorType::UNIFORM_BUFFER,
        BindingType::Buffer {
            ty: BufferBindingType::Uniform,
            has_dynamic_offset: true,
            ..
        } => vk::DescriptorType::UNIFORM_BUFFER_DYNAMIC,
        BindingType::Buffer {
            ty: BufferBindingType::Storage { .. },
            has_dynamic_offset: false,
            ..
        } => vk::DescriptorType::STORAGE_BUFFER,
        BindingType::Buffer {
            ty: BufferBindingType::Storage { .. },
            has_dynamic_offset: true,
            ..
        } => vk::DescriptorType::STORAGE_BUFFER_DYNAMIC,
        BindingType::Sampler(_) => vk::DescriptorType::SAMPLER,
        BindingType::Texture { .. } => vk::DescriptorType::SAMPLED_IMAGE,
        BindingType::StorageTexture { .. } => vk::DescriptorType::STORAGE_IMAGE,
    }
}

fn shader_stages(value: ShaderStages) -> vk::ShaderStageFlags {
    let mut stages = vk::ShaderStageFlags::empty();
    if value.contains(ShaderStages::VERTEX) {
        stages |= vk::ShaderStageFlags::VERTEX;
    }
    if value.contains(ShaderStages::FRAGMENT) {
        stages |= vk::ShaderStageFlags::FRAGMENT;
    }
    if value.contains(ShaderStages::COMPUTE) {
        stages |= vk::ShaderStageFlags::COMPUTE;
    }
    stages
}

fn invalid(reason: impl Into<String>) -> RhiError {
    RhiError::InvalidDescriptor {
        object: "bind group",
        reason: reason.into(),
    }
}

#[cfg(test)]
#[path = "bindings_tests.rs"]
mod tests;
