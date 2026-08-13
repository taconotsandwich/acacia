use std::{ptr, sync::Arc};

use acacia_rhi::{
    BindGroupHandle, BufferHandle, ComputePipelineHandle, MemoryIntent, QuerySetHandle,
    RenderPipelineHandle, RhiError, RhiResult, TextureHandle, TextureViewHandle,
};
use ash::vk;

use super::{
    bindings::NativeBindGroup,
    device::{lock, DeviceOwner, VulkanDevice},
    error::{backend_error, resource_error},
    memory::select_memory_type,
    pipelines::{NativeComputePipeline, NativeRenderPipeline},
    queries::NativeQuerySet,
    resources::{NativeBuffer, NativeTexture, NativeTextureView},
};

pub(super) struct OwnedCommandPool {
    value: vk::CommandPool,
    owner: Arc<DeviceOwner>,
}

impl OwnedCommandPool {
    pub fn new(owner: Arc<DeviceOwner>, queue_family_index: u32) -> RhiResult<Self> {
        let create_info = vk::CommandPoolCreateInfo::default()
            .flags(vk::CommandPoolCreateFlags::TRANSIENT)
            .queue_family_index(queue_family_index);
        // SAFETY: queue_family_index names the enabled queue family and no pointers outlive this
        // synchronous call.
        let value = unsafe { owner.raw().create_command_pool(&create_info, None) }
            .map_err(|error| resource_error("failed to create Vulkan command pool", error))?;
        Ok(Self { value, owner })
    }

    pub fn allocate_primary(&self) -> RhiResult<vk::CommandBuffer> {
        let allocate_info = vk::CommandBufferAllocateInfo::default()
            .command_pool(self.value)
            .level(vk::CommandBufferLevel::PRIMARY)
            .command_buffer_count(1);
        // SAFETY: the pool is live, externally synchronized by api_gate, and the returned buffer
        // remains owned by the pool.
        let buffers = unsafe { self.owner.raw().allocate_command_buffers(&allocate_info) }
            .map_err(|error| resource_error("failed to allocate Vulkan command buffer", error))?;
        buffers.first().copied().ok_or_else(|| RhiError::Backend {
            backend: acacia_rhi::BackendId::VULKAN,
            code: "EMPTY_COMMAND_BUFFER_ALLOCATION".to_string(),
            message: "Vulkan returned no command buffer for a one-buffer allocation".to_string(),
        })
    }
}

impl Drop for OwnedCommandPool {
    fn drop(&mut self) {
        // SAFETY: this wrapper uniquely owns the pool, and callers retire it only after its queue
        // submission fence completes or before the command buffer is submitted.
        unsafe { self.owner.raw().destroy_command_pool(self.value, None) };
    }
}

pub(super) struct OwnedFence {
    value: vk::Fence,
    owner: Arc<DeviceOwner>,
}

impl OwnedFence {
    pub fn new(owner: Arc<DeviceOwner>) -> RhiResult<Self> {
        let create_info = vk::FenceCreateInfo::default();
        // SAFETY: create_info is pointer-free and owner keeps the logical device alive.
        let value = unsafe { owner.raw().create_fence(&create_info, None) }
            .map_err(|error| resource_error("failed to create Vulkan submission fence", error))?;
        Ok(Self { value, owner })
    }

    pub fn value(&self) -> vk::Fence {
        self.value
    }
}

impl Drop for OwnedFence {
    fn drop(&mut self) {
        // SAFETY: this wrapper uniquely owns the fence, which is retired only after it signals or
        // after device idle during VulkanDevice destruction.
        unsafe { self.owner.raw().destroy_fence(self.value, None) };
    }
}

pub(super) struct StagingBuffer {
    pub value: vk::Buffer,
    memory: vk::DeviceMemory,
    owner: Arc<DeviceOwner>,
}

impl StagingBuffer {
    pub fn new(owner: Arc<DeviceOwner>, data: &[u8]) -> RhiResult<Self> {
        if data.is_empty() {
            return Err(RhiError::InvalidDescriptor {
                object: "Vulkan staging buffer",
                reason: "staging data must not be empty".to_string(),
            });
        }
        let size = u64::try_from(data.len()).map_err(|_| RhiError::ResourceExhausted {
            reason: "Vulkan staging data exceeds the device-size range".to_string(),
        })?;
        let create_info = vk::BufferCreateInfo::default()
            .size(size)
            .usage(vk::BufferUsageFlags::TRANSFER_SRC)
            .sharing_mode(vk::SharingMode::EXCLUSIVE);
        // SAFETY: create_info is fully owned for this call and owner retains the logical device.
        let value = unsafe { owner.raw().create_buffer(&create_info, None) }
            .map_err(|error| resource_error("failed to create Vulkan staging buffer", error))?;
        let mut staging = Self {
            value,
            memory: vk::DeviceMemory::null(),
            owner,
        };
        // SAFETY: value is a live buffer created by this logical device.
        let requirements = unsafe {
            staging
                .owner
                .raw()
                .get_buffer_memory_requirements(staging.value)
        };
        let memory_type_index = select_memory_type(
            requirements.memory_type_bits,
            requirements.size,
            staging.owner.memory_properties(),
            MemoryIntent::CpuWriteOnce,
            true,
        )
        .ok_or_else(|| RhiError::ResourceExhausted {
            reason: "Vulkan has no host-visible memory type for transfer staging".to_string(),
        })?;
        staging.owner.reserve_memory_allocation()?;
        let mut dedicated = vk::MemoryDedicatedAllocateInfo::default().buffer(staging.value);
        let allocate_info = vk::MemoryAllocateInfo::default()
            .allocation_size(requirements.size)
            .memory_type_index(memory_type_index)
            .push_next(&mut dedicated);
        // SAFETY: the chosen memory type satisfies the staging buffer requirements, and the
        // dedicated buffer remains live in staging.
        staging.memory = match unsafe { staging.owner.raw().allocate_memory(&allocate_info, None) }
        {
            Ok(memory) => memory,
            Err(error) => {
                staging.owner.release_memory_allocation();
                return Err(resource_error(
                    "failed to allocate Vulkan staging memory",
                    error,
                ));
            }
        };
        // SAFETY: memory satisfies the queried requirements and offset zero satisfies alignment.
        unsafe {
            staging
                .owner
                .raw()
                .bind_buffer_memory(staging.value, staging.memory, 0)
        }
        .map_err(|error| resource_error("failed to bind Vulkan staging memory", error))?;
        // SAFETY: the allocation is host visible and its whole mapped range covers every byte
        // copied below.
        let mapped = unsafe {
            staging.owner.raw().map_memory(
                staging.memory,
                0,
                vk::WHOLE_SIZE,
                vk::MemoryMapFlags::empty(),
            )
        }
        .map_err(|error| backend_error("failed to map Vulkan staging memory", error))?;
        // SAFETY: mapped addresses at least data.len() writable bytes and the source slice is
        // disjoint from the fresh Vulkan allocation.
        unsafe { ptr::copy_nonoverlapping(data.as_ptr(), mapped.cast::<u8>(), data.len()) };

        let flags = staging.owner.memory_properties().memory_types[memory_type_index as usize]
            .property_flags;
        let flush_result = if flags.contains(vk::MemoryPropertyFlags::HOST_COHERENT) {
            Ok(())
        } else {
            let range = vk::MappedMemoryRange::default()
                .memory(staging.memory)
                .offset(0)
                .size(vk::WHOLE_SIZE);
            // SAFETY: the mapped range begins at atom-aligned offset zero and WHOLE_SIZE covers
            // the remainder of this live mapped allocation.
            unsafe { staging.owner.raw().flush_mapped_memory_ranges(&[range]) }
        };
        // SAFETY: staging.memory is currently mapped exactly once by this function.
        unsafe { staging.owner.raw().unmap_memory(staging.memory) };
        flush_result
            .map_err(|error| backend_error("failed to flush Vulkan staging memory", error))?;
        Ok(staging)
    }
}

impl Drop for StagingBuffer {
    fn drop(&mut self) {
        // SAFETY: this wrapper uniquely owns both handles; submission retirement ensures the
        // buffer is not pending, and Vulkan requires buffer destruction before memory release.
        unsafe {
            self.owner.raw().destroy_buffer(self.value, None);
            if self.memory != vk::DeviceMemory::null() {
                self.owner.free_memory(self.memory);
            }
        }
    }
}

#[derive(Default)]
pub(super) struct RecordingResources {
    staging: Vec<StagingBuffer>,
    buffers: Vec<Arc<NativeBuffer>>,
    query_sets: Vec<Arc<NativeQuerySet>>,
    compute_pipelines: Vec<Arc<NativeComputePipeline>>,
    bind_groups: Vec<Arc<NativeBindGroup>>,
    render_pipelines: Vec<Arc<NativeRenderPipeline>>,
    textures: Vec<Arc<NativeTexture>>,
    texture_views: Vec<Arc<NativeTextureView>>,
}

impl RecordingResources {
    pub fn retain_buffer(
        &mut self,
        device: &VulkanDevice,
        handle: BufferHandle,
    ) -> RhiResult<Arc<NativeBuffer>> {
        let buffer = Arc::clone(lock(&device.buffers).get(handle)?);
        self.buffers.push(Arc::clone(&buffer));
        Ok(buffer)
    }

    pub fn retain_texture(
        &mut self,
        device: &VulkanDevice,
        handle: TextureHandle,
    ) -> RhiResult<Arc<NativeTexture>> {
        let texture = Arc::clone(lock(&device.textures).get(handle)?);
        self.textures.push(Arc::clone(&texture));
        Ok(texture)
    }

    pub fn retain_query_set(
        &mut self,
        device: &VulkanDevice,
        handle: QuerySetHandle,
    ) -> RhiResult<Arc<NativeQuerySet>> {
        let query_set = Arc::clone(lock(&device.query_sets).get(handle)?);
        self.query_sets.push(Arc::clone(&query_set));
        Ok(query_set)
    }

    pub fn retain_compute_pipeline(
        &mut self,
        device: &VulkanDevice,
        handle: ComputePipelineHandle,
    ) -> RhiResult<Arc<NativeComputePipeline>> {
        let pipeline = Arc::clone(lock(&device.compute_pipelines).get(handle)?);
        self.compute_pipelines.push(Arc::clone(&pipeline));
        Ok(pipeline)
    }

    pub fn retain_bind_group(
        &mut self,
        device: &VulkanDevice,
        handle: BindGroupHandle,
    ) -> RhiResult<Arc<NativeBindGroup>> {
        let group = Arc::clone(lock(&device.bind_groups).get(handle)?);
        self.bind_groups.push(Arc::clone(&group));
        Ok(group)
    }

    pub fn retain_render_pipeline(
        &mut self,
        device: &VulkanDevice,
        handle: RenderPipelineHandle,
    ) -> RhiResult<Arc<NativeRenderPipeline>> {
        let pipeline = Arc::clone(lock(&device.render_pipelines).get(handle)?);
        self.render_pipelines.push(Arc::clone(&pipeline));
        Ok(pipeline)
    }

    pub fn retain_texture_view(
        &mut self,
        device: &VulkanDevice,
        handle: TextureViewHandle,
    ) -> RhiResult<Arc<NativeTextureView>> {
        let view = Arc::clone(lock(&device.texture_views).get(handle)?);
        self.texture_views.push(Arc::clone(&view));
        Ok(view)
    }

    pub fn stage(&mut self, buffer: StagingBuffer) {
        self.staging.push(buffer);
    }

    fn retire(self) {
        let Self {
            staging,
            buffers,
            query_sets,
            compute_pipelines,
            bind_groups,
            render_pipelines,
            textures,
            texture_views,
        } = self;
        drop(staging);
        drop(buffers);
        drop(query_sets);
        drop(compute_pipelines);
        drop(bind_groups);
        drop(render_pipelines);
        drop(textures);
        drop(texture_views);
    }
}

pub(super) struct RecordedSubmission {
    command_pool: OwnedCommandPool,
    command_buffer: vk::CommandBuffer,
    resources: RecordingResources,
}

impl RecordedSubmission {
    pub fn new(
        command_pool: OwnedCommandPool,
        command_buffer: vk::CommandBuffer,
        resources: RecordingResources,
    ) -> Self {
        Self {
            command_pool,
            command_buffer,
            resources,
        }
    }

    pub fn command_buffer(&self) -> vk::CommandBuffer {
        self.command_buffer
    }

    pub fn retire(self) {
        let Self {
            command_pool,
            command_buffer: _,
            resources,
        } = self;
        drop(command_pool);
        resources.retire();
    }
}
