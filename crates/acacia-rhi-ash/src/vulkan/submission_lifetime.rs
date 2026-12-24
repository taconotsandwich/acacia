use std::{
    collections::VecDeque,
    sync::{Arc, Mutex},
};

use acacia_rhi::{
    BindGroupHandle, BufferHandle, ComputePipelineHandle, QuerySetHandle, RenderPipelineHandle, RhiError, RhiResult,
    TextureHandle, TextureViewHandle,
};
use ash::vk;

use super::{
    bindings::NativeBindGroup,
    device::{DeviceOwner, VulkanDevice, lock},
    error::{backend_error, resource_error},
    pipelines::{NativeComputePipeline, NativeRenderPipeline},
    queries::NativeQuerySet,
    resources::{NativeBuffer, NativeTexture, NativeTextureView},
    staging::StagingBuffer,
};

/// Maximum idle command pools retained for reuse across submissions.
pub(super) const MAX_POOLED_COMMAND_POOLS: usize = 8;

pub(super) struct OwnedCommandPool {
    value: vk::CommandPool,
    command_buffer: vk::CommandBuffer,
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
        let allocate_info = vk::CommandBufferAllocateInfo::default()
            .command_pool(value)
            .level(vk::CommandBufferLevel::PRIMARY)
            .command_buffer_count(1);
        // SAFETY: the pool is live and uniquely owned here; destroy it if allocation fails.
        let command_buffer = match unsafe { owner.raw().allocate_command_buffers(&allocate_info) } {
            Ok(buffers) => match buffers.first().copied() {
                Some(buffer) => buffer,
                None => {
                    // SAFETY: no command buffer was returned and this function owns the pool.
                    unsafe { owner.raw().destroy_command_pool(value, None) };
                    return Err(RhiError::Backend {
                        backend: acacia_rhi::BackendId::VULKAN,
                        code: "EMPTY_COMMAND_BUFFER_ALLOCATION".to_string(),
                        message: "Vulkan returned no command buffer for a one-buffer allocation".to_string(),
                    });
                }
            },
            Err(error) => {
                // SAFETY: allocation failed and this function uniquely owns the pool.
                unsafe { owner.raw().destroy_command_pool(value, None) };
                return Err(resource_error("failed to allocate Vulkan command buffer", error));
            }
        };
        Ok(Self {
            value,
            command_buffer,
            owner,
        })
    }

    pub fn command_buffer(&self) -> vk::CommandBuffer {
        self.command_buffer
    }

    pub fn reset(&self) -> RhiResult<()> {
        // SAFETY: callers reset a pool only after its prior submission fence has completed and
        // while api_gate prevents concurrent recording.
        unsafe {
            self.owner
                .raw()
                .reset_command_pool(self.value, vk::CommandPoolResetFlags::empty())
        }
        .map_err(|error| backend_error("failed to reset Vulkan command pool", error))
    }
}

impl Drop for OwnedCommandPool {
    fn drop(&mut self) {
        // SAFETY: this wrapper uniquely owns the pool, and callers retire it only after its queue
        // submission fence completes or before the command buffer is submitted.
        unsafe { self.owner.raw().destroy_command_pool(self.value, None) };
    }
}

/// Completed command pools kept in FIFO order and reset before reuse.
#[derive(Default)]
pub(super) struct CommandPoolRing {
    pools: Mutex<VecDeque<OwnedCommandPool>>,
    #[cfg(test)]
    created: std::sync::atomic::AtomicUsize,
}

impl CommandPoolRing {
    pub fn acquire(&self, owner: &Arc<DeviceOwner>, queue_family_index: u32) -> RhiResult<OwnedCommandPool> {
        let reused = lock(&self.pools).pop_front();
        if let Some(pool) = reused {
            pool.reset()?;
            return Ok(pool);
        }
        let pool = OwnedCommandPool::new(Arc::clone(owner), queue_family_index)?;
        #[cfg(test)]
        self.created.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        Ok(pool)
    }

    pub fn recycle(&self, pool: OwnedCommandPool) {
        let mut pools = lock(&self.pools);
        if pools.len() < MAX_POOLED_COMMAND_POOLS {
            pools.push_back(pool);
        }
    }

    pub fn clear(&self) {
        lock(&self.pools).clear();
    }

    #[cfg(test)]
    pub fn created_count(&self) -> usize {
        self.created.load(std::sync::atomic::Ordering::Relaxed)
    }

    #[cfg(test)]
    pub fn pooled_count(&self) -> usize {
        lock(&self.pools).len()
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
    external_guards: Vec<Arc<dyn std::any::Any + Send + Sync>>,
}

impl RecordingResources {
    pub fn retain_buffer(&mut self, device: &VulkanDevice, handle: BufferHandle) -> RhiResult<Arc<NativeBuffer>> {
        let buffer = Arc::clone(lock(&device.buffers).get(handle)?);
        self.buffers.push(Arc::clone(&buffer));
        Ok(buffer)
    }

    pub fn retain_texture(&mut self, device: &VulkanDevice, handle: TextureHandle) -> RhiResult<Arc<NativeTexture>> {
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

    pub fn retain_external(&mut self, guard: Arc<dyn std::any::Any + Send + Sync>) {
        self.external_guards.push(guard);
    }

    /// Releases everything but the staging buffers, which go back to the pool.
    fn retire(self) -> Vec<StagingBuffer> {
        let Self {
            staging,
            buffers,
            query_sets,
            compute_pipelines,
            bind_groups,
            render_pipelines,
            textures,
            texture_views,
            external_guards,
        } = self;
        drop(buffers);
        drop(query_sets);
        drop(compute_pipelines);
        drop(bind_groups);
        drop(render_pipelines);
        drop(textures);
        drop(texture_views);
        drop(external_guards);
        staging
    }
}

pub(super) struct RecordedSubmission {
    command_pool: OwnedCommandPool,
    resources: RecordingResources,
}

impl RecordedSubmission {
    pub fn new(command_pool: OwnedCommandPool, resources: RecordingResources) -> Self {
        Self {
            command_pool,
            resources,
        }
    }

    pub fn command_buffer(&self) -> vk::CommandBuffer {
        self.command_pool.command_buffer()
    }

    pub fn retire(self) -> (OwnedCommandPool, Vec<StagingBuffer>) {
        let Self {
            command_pool,
            resources,
        } = self;
        (command_pool, resources.retire())
    }
}

#[cfg(test)]
#[path = "../tests/vulkan/submission_lifetime/mod.rs"]
mod tests;
