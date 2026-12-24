use std::{
    collections::VecDeque,
    sync::{Arc, Mutex},
};

use acacia_rhi::{
    BindGroupDescriptor, BindGroupEntry, BindGroupHandle, BindGroupLayoutDescriptor, BindGroupLayoutEntry,
    BindGroupLayoutHandle, BindingResource, BindingType, BufferBinding, BufferBindingType, BufferHandle,
    GraphicsFeatures, RhiError, RhiResult, ShaderStages,
    validation::{
        BoundBufferSizes, DynamicBinding, ensure_unique_bindings, validate_bind_group_layout,
        validate_bind_group_shape, validate_buffer_binding, validate_sampler_binding, validate_texture_binding,
    },
};
use ash::vk;

use super::{
    device::{DeviceOwner, VulkanDevice, lock},
    error::resource_error,
    resources::{NativeBuffer, NativeSampler, NativeTextureView},
};

const DESCRIPTOR_RING_FRAMES: usize = 3;
const SETS_PER_SHARED_POOL: u32 = 256;
const MAX_CLEAN_DESCRIPTOR_POOLS: usize = 6;

const DEFAULT_POOL_CAPACITIES: [(vk::DescriptorType, u32); 7] = [
    (vk::DescriptorType::UNIFORM_BUFFER, 512),
    (vk::DescriptorType::UNIFORM_BUFFER_DYNAMIC, 256),
    (vk::DescriptorType::STORAGE_BUFFER, 512),
    (vk::DescriptorType::STORAGE_BUFFER_DYNAMIC, 128),
    (vk::DescriptorType::SAMPLER, 256),
    (vk::DescriptorType::SAMPLED_IMAGE, 1024),
    (vk::DescriptorType::STORAGE_IMAGE, 256),
];

struct SharedDescriptorPool {
    raw: vk::DescriptorPool,
    capacities: Vec<vk::DescriptorPoolSize>,
    live_sets: u32,
    allocated_since_reset: bool,
    pending_frees: Vec<vk::DescriptorSet>,
}

struct DescriptorAllocatorState {
    pools: Vec<Option<SharedDescriptorPool>>,
    ring: [Option<usize>; DESCRIPTOR_RING_FRAMES],
    ring_cursor: usize,
    shared_partial: VecDeque<usize>,
    clean_pools: Vec<usize>,
    shutting_down: bool,
    #[cfg(test)]
    pools_created: usize,
    #[cfg(test)]
    pool_resets: usize,
}

impl Default for DescriptorAllocatorState {
    fn default() -> Self {
        Self {
            pools: Vec::new(),
            ring: [None; DESCRIPTOR_RING_FRAMES],
            ring_cursor: 0,
            shared_partial: VecDeque::new(),
            clean_pools: Vec::new(),
            shutting_down: false,
            #[cfg(test)]
            pools_created: 0,
            #[cfg(test)]
            pool_resets: 0,
        }
    }
}

/// Allocates descriptor sets from shared multi-set pools arranged in a
/// per-frame ring so transient pools reset in O(1) once their frames retire.
///
/// Stores no reference to `DeviceOwner` so a freshly opened device keeps a
/// unique owner `Arc`; each `DescriptorAllocation` retains the `DeviceOwner`
/// used when releasing or destroying its pool.
#[derive(Default)]
pub(super) struct DescriptorAllocator {
    state: Mutex<DescriptorAllocatorState>,
}

struct DescriptorAllocation {
    set: vk::DescriptorSet,
    pool_index: usize,
    allocator: Arc<DescriptorAllocator>,
    owner: Arc<DeviceOwner>,
}

impl Drop for DescriptorAllocation {
    fn drop(&mut self) {
        self.allocator.release(&self.owner, self.pool_index, self.set);
    }
}

impl DescriptorAllocator {
    fn allocate(
        self: &Arc<Self>,
        owner: &Arc<DeviceOwner>,
        layout: vk::DescriptorSetLayout,
        required: &[vk::DescriptorPoolSize],
    ) -> RhiResult<DescriptorAllocation> {
        let mut state = lock(&self.state);
        let cursor = state.ring_cursor;
        if let Some(index) = state.ring[cursor]
            && pool_supports(&state.pools[index], required)
        {
            match self.try_allocate_from(owner, &mut state, index, layout) {
                Ok(set) => {
                    return Ok(DescriptorAllocation {
                        set,
                        pool_index: index,
                        allocator: Arc::clone(self),
                        owner: Arc::clone(owner),
                    });
                }
                Err(error) if is_pool_exhausted(error) => {
                    self.rotate_out_ring_slot(owner, &mut state, cursor, index);
                }
                Err(error) => return Err(resource_error("failed to allocate a Vulkan descriptor set", error)),
            }
        }

        let partial_len = state.shared_partial.len();
        for _ in 0..partial_len {
            let Some(index) = state.shared_partial.pop_front() else {
                break;
            };
            if !pool_supports(&state.pools[index], required) {
                state.shared_partial.push_back(index);
                continue;
            }
            self.flush_pending_frees(owner, &mut state, index);
            match self.try_allocate_from(owner, &mut state, index, layout) {
                Ok(set) => {
                    state.shared_partial.push_back(index);
                    return Ok(DescriptorAllocation {
                        set,
                        pool_index: index,
                        allocator: Arc::clone(self),
                        owner: Arc::clone(owner),
                    });
                }
                Err(error) if is_pool_exhausted(error) => {
                    state.shared_partial.push_back(index);
                }
                Err(error) => {
                    state.shared_partial.push_back(index);
                    return Err(resource_error("failed to allocate a Vulkan descriptor set", error));
                }
            }
        }

        if let Some(clean_pos) = state
            .clean_pools
            .iter()
            .position(|&index| pool_supports(&state.pools[index], required))
        {
            let index = state.clean_pools.swap_remove(clean_pos);
            let set = self
                .try_allocate_from(owner, &mut state, index, layout)
                .map_err(|error| resource_error("failed to allocate a Vulkan descriptor set", error))?;
            if state.ring[cursor].is_none() {
                state.ring[cursor] = Some(index);
            } else {
                state.shared_partial.push_back(index);
            }
            return Ok(DescriptorAllocation {
                set,
                pool_index: index,
                allocator: Arc::clone(self),
                owner: Arc::clone(owner),
            });
        }

        let index = self.create_pool(owner, &mut state, required)?;
        let set = match self.try_allocate_from(owner, &mut state, index, layout) {
            Ok(set) => set,
            Err(error) => {
                self.destroy_pool_slot(owner, &mut state, index);
                return Err(resource_error("failed to allocate a Vulkan descriptor set", error));
            }
        };
        if state.ring[cursor].is_none() {
            state.ring[cursor] = Some(index);
        } else {
            state.shared_partial.push_back(index);
        }
        Ok(DescriptorAllocation {
            set,
            pool_index: index,
            allocator: Arc::clone(self),
            owner: Arc::clone(owner),
        })
    }

    pub fn advance_frame(&self, owner: &DeviceOwner) {
        let mut state = lock(&self.state);
        state.ring_cursor = (state.ring_cursor + 1) % DESCRIPTOR_RING_FRAMES;
        let cursor = state.ring_cursor;
        if let Some(index) = state.ring[cursor] {
            let live_sets = state.pools[index].as_ref().map_or(0, |pool| pool.live_sets);
            if live_sets == 0 {
                let needs_reset = state.pools[index]
                    .as_ref()
                    .is_some_and(|pool| pool.allocated_since_reset);
                if needs_reset && !self.reset_pool(owner, &mut state, index) {
                    self.destroy_pool_slot(owner, &mut state, index);
                    state.ring[cursor] = state.clean_pools.pop();
                }
            } else {
                self.flush_pending_frees(owner, &mut state, index);
                if !state.shared_partial.contains(&index) {
                    state.shared_partial.push_back(index);
                }
                state.ring[cursor] = state.clean_pools.pop();
            }
        } else {
            state.ring[cursor] = state.clean_pools.pop();
        }
    }

    pub fn shutdown(&self, owner: &DeviceOwner) {
        let mut state = lock(&self.state);
        state.shutting_down = true;
        state.ring = [None; DESCRIPTOR_RING_FRAMES];
        state.shared_partial.clear();
        state.clean_pools.clear();
        for index in 0..state.pools.len() {
            let empty = state.pools[index].as_ref().is_some_and(|pool| pool.live_sets == 0);
            if empty {
                self.destroy_pool_slot(owner, &mut state, index);
            }
        }
    }

    fn release(&self, owner: &DeviceOwner, pool_index: usize, set: vk::DescriptorSet) {
        let mut state = lock(&self.state);
        let Some(pool) = state.pools.get_mut(pool_index).and_then(Option::as_mut) else {
            return;
        };
        debug_assert!(pool.live_sets > 0, "descriptor pool live_sets underflow");
        pool.live_sets -= 1;
        if pool.live_sets > 0 {
            pool.pending_frees.push(set);
            return;
        }
        pool.pending_frees.clear();
        if state.shutting_down {
            self.destroy_pool_slot(owner, &mut state, pool_index);
            return;
        }
        state.shared_partial.retain(|&index| index != pool_index);
        if !self.reset_pool(owner, &mut state, pool_index) {
            for slot in &mut state.ring {
                if *slot == Some(pool_index) {
                    *slot = None;
                }
            }
            self.destroy_pool_slot(owner, &mut state, pool_index);
            return;
        }
        if state.ring.contains(&Some(pool_index)) {
            return;
        }
        if state.clean_pools.len() < MAX_CLEAN_DESCRIPTOR_POOLS {
            state.clean_pools.push(pool_index);
        } else {
            self.destroy_pool_slot(owner, &mut state, pool_index);
        }
    }

    fn create_pool(
        &self,
        owner: &DeviceOwner,
        state: &mut DescriptorAllocatorState,
        required: &[vk::DescriptorPoolSize],
    ) -> RhiResult<usize> {
        let capacities = shared_pool_sizes(required);
        let create_info = vk::DescriptorPoolCreateInfo::default()
            .flags(vk::DescriptorPoolCreateFlags::FREE_DESCRIPTOR_SET)
            .max_sets(SETS_PER_SHARED_POOL)
            .pool_sizes(&capacities);
        // SAFETY: capacities are finite non-zero counts covering required bindings and owner keeps
        // the logical device alive.
        let raw = unsafe { owner.raw().create_descriptor_pool(&create_info, None) }
            .map_err(|error| resource_error("failed to create a Vulkan descriptor pool", error))?;
        let pool = SharedDescriptorPool {
            raw,
            capacities,
            live_sets: 0,
            allocated_since_reset: false,
            pending_frees: Vec::new(),
        };
        #[cfg(test)]
        {
            state.pools_created += 1;
        }
        if let Some(slot) = state.pools.iter().position(Option::is_none) {
            state.pools[slot] = Some(pool);
            Ok(slot)
        } else {
            state.pools.push(Some(pool));
            Ok(state.pools.len() - 1)
        }
    }

    fn try_allocate_from(
        &self,
        owner: &DeviceOwner,
        state: &mut DescriptorAllocatorState,
        index: usize,
        layout: vk::DescriptorSetLayout,
    ) -> Result<vk::DescriptorSet, vk::Result> {
        let pool = state.pools[index]
            .as_mut()
            .expect("indexed descriptor pool slot is populated");
        let layouts = [layout];
        let allocate_info = vk::DescriptorSetAllocateInfo::default()
            .descriptor_pool(pool.raw)
            .set_layouts(&layouts);
        // SAFETY: pool and layout belong to this device; the allocator mutex serializes pool access.
        let set = unsafe { owner.raw().allocate_descriptor_sets(&allocate_info) }?[0];
        pool.live_sets += 1;
        pool.allocated_since_reset = true;
        Ok(set)
    }

    fn flush_pending_frees(&self, owner: &DeviceOwner, state: &mut DescriptorAllocatorState, index: usize) {
        let Some(pool) = state.pools[index].as_mut() else {
            return;
        };
        if pool.pending_frees.is_empty() {
            return;
        }
        // SAFETY: every queued set belonged to a dropped NativeBindGroup whose inflight
        // submissions already completed, and the pool carries FREE_DESCRIPTOR_SET.
        let _ = unsafe { owner.raw().free_descriptor_sets(pool.raw, &pool.pending_frees) };
        pool.pending_frees.clear();
    }

    fn reset_pool(&self, owner: &DeviceOwner, state: &mut DescriptorAllocatorState, index: usize) -> bool {
        let Some(pool) = state.pools[index].as_mut() else {
            return false;
        };
        // SAFETY: callers reset only when live_sets == 0 and while holding the allocator mutex.
        let ok = unsafe {
            owner
                .raw()
                .reset_descriptor_pool(pool.raw, vk::DescriptorPoolResetFlags::empty())
        }
        .is_ok();
        if ok {
            pool.allocated_since_reset = false;
            #[cfg(test)]
            {
                state.pool_resets += 1;
            }
        }
        ok
    }

    fn rotate_out_ring_slot(
        &self,
        owner: &DeviceOwner,
        state: &mut DescriptorAllocatorState,
        cursor: usize,
        index: usize,
    ) {
        let live_sets = state.pools[index].as_ref().map_or(0, |pool| pool.live_sets);
        state.ring[cursor] = None;
        if live_sets > 0 {
            self.flush_pending_frees(owner, state, index);
            if !state.shared_partial.contains(&index) {
                state.shared_partial.push_back(index);
            }
        } else if self.reset_pool(owner, state, index) && state.clean_pools.len() < MAX_CLEAN_DESCRIPTOR_POOLS {
            state.clean_pools.push(index);
        } else {
            self.destroy_pool_slot(owner, state, index);
        }
    }

    fn destroy_pool_slot(&self, owner: &DeviceOwner, state: &mut DescriptorAllocatorState, index: usize) {
        if let Some(pool) = state.pools[index].take() {
            // SAFETY: callers destroy a pool only with live_sets == 0 or after failed allocation.
            unsafe { owner.raw().destroy_descriptor_pool(pool.raw, None) };
        }
    }

    #[cfg(test)]
    pub fn pools_created(&self) -> usize {
        lock(&self.state).pools_created
    }

    #[cfg(test)]
    pub fn pool_resets(&self) -> usize {
        lock(&self.state).pool_resets
    }
}

fn shared_pool_sizes(required: &[vk::DescriptorPoolSize]) -> Vec<vk::DescriptorPoolSize> {
    let mut sizes: Vec<vk::DescriptorPoolSize> = DEFAULT_POOL_CAPACITIES
        .into_iter()
        .map(|(ty, descriptor_count)| vk::DescriptorPoolSize { ty, descriptor_count })
        .collect();
    for req in required {
        if let Some(existing) = sizes.iter_mut().find(|size| size.ty == req.ty) {
            existing.descriptor_count = existing.descriptor_count.max(req.descriptor_count);
        } else {
            sizes.push(*req);
        }
    }
    sizes.sort_unstable_by_key(|size| size.ty.as_raw());
    sizes
}

fn pool_supports(pool: &Option<SharedDescriptorPool>, required: &[vk::DescriptorPoolSize]) -> bool {
    let Some(pool) = pool.as_ref() else {
        return false;
    };
    required.iter().all(|req| {
        pool.capacities
            .iter()
            .any(|cap| cap.ty == req.ty && cap.descriptor_count >= req.descriptor_count)
    })
}

fn is_pool_exhausted(error: vk::Result) -> bool {
    matches!(
        error,
        vk::Result::ERROR_OUT_OF_POOL_MEMORY | vk::Result::ERROR_FRAGMENTED_POOL
    )
}

pub(super) struct NativeBindGroupLayout {
    pub value: vk::DescriptorSetLayout,
    pub descriptor: Arc<BindGroupLayoutDescriptor>,
    owner: Arc<DeviceOwner>,
}

pub(super) struct NativeBindGroup {
    pub value: vk::DescriptorSet,
    pub layout: BindGroupLayoutHandle,
    pub entries: Arc<[BindGroupEntry]>,
    pub buffers: Vec<BufferHandle>,
    pub dynamic_bindings: Vec<DynamicBinding>,
    pub buffer_sizes: Vec<BoundBufferSizes>,
    _allocation: DescriptorAllocation,
    _resources: Vec<RetainedResource>,
}

enum RetainedResource {
    Buffer { _value: Arc<NativeBuffer> },
    Sampler { _value: Arc<NativeSampler> },
    TextureView { _value: Arc<NativeTextureView> },
}

impl Drop for NativeBindGroupLayout {
    fn drop(&mut self) {
        // SAFETY: this wrapper uniquely owns the layout and retains its logical device.
        unsafe { self.owner.raw().destroy_descriptor_set_layout(self.value, None) };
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
        let mut flags_info = vk::DescriptorSetLayoutBindingFlagsCreateInfo::default().binding_flags(&binding_flags);
        let mut create_info = vk::DescriptorSetLayoutCreateInfo::default().bindings(&bindings);
        if binding_flags.iter().any(|flags| !flags.is_empty()) {
            create_info = create_info.push_next(&mut flags_info);
        }
        // SAFETY: all borrowed arrays outlive this synchronous call and every binding passed shared
        // validation against the enabled device capabilities.
        let value = unsafe { self.owner.raw().create_descriptor_set_layout(&create_info, None) }
            .map_err(|error| resource_error("failed to create a Vulkan descriptor set layout", error))?;
        Ok(lock(&self.bind_group_layouts).insert(NativeBindGroupLayout {
            value,
            descriptor: Arc::new(descriptor.clone()),
            owner: Arc::clone(&self.owner),
        }))
    }

    pub(super) fn create_bind_group_impl(&self, descriptor: &BindGroupDescriptor) -> RhiResult<BindGroupHandle> {
        ensure_unique_bindings(descriptor.entries.iter().map(|entry| entry.binding), "bind group")?;
        let (layout_value, layout_descriptor) = {
            let layouts = lock(&self.bind_group_layouts);
            let layout = layouts.get(descriptor.layout)?;
            (layout.value, Arc::clone(&layout.descriptor))
        };
        validate_bind_group_shape(descriptor, &layout_descriptor)?;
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
        let allocation = self.descriptor_pools.allocate(&self.owner, layout_value, &pool_sizes)?;
        let value = allocation.set;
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
        buffers.sort_unstable_by_key(|handle| handle.value());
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
        let resources = prepared.into_iter().flat_map(|entry| entry.resources).collect();
        Ok(lock(&self.bind_groups).insert(Arc::new(NativeBindGroup {
            value,
            layout: descriptor.layout,
            entries: Arc::from(descriptor.entries.as_slice()),
            buffers,
            dynamic_bindings,
            buffer_sizes,
            _allocation: allocation,
            _resources: resources,
        })))
    }

    fn prepare_binding(&self, entry: &BindGroupEntry, expected: &BindGroupLayoutEntry) -> RhiResult<PreparedBinding> {
        match &entry.resource {
            BindingResource::Buffer(binding) => self.prepare_buffers(entry.binding, expected, &[*binding]),
            BindingResource::BufferArray(bindings) => self.prepare_buffers(entry.binding, expected, bindings),
            BindingResource::Sampler(handle) => self.prepare_samplers(entry.binding, expected, &[*handle]),
            BindingResource::SamplerArray(handles) => self.prepare_samplers(entry.binding, expected, handles),
            BindingResource::TextureView(handle) => self.prepare_texture_views(entry.binding, expected, &[*handle]),
            BindingResource::TextureViewArray(handles) => self.prepare_texture_views(entry.binding, expected, handles),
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
            let requested_size = binding
                .size
                .unwrap_or(buffer.descriptor.size.saturating_sub(binding.offset));
            let end = binding.offset.checked_add(requested_size).ok_or(invalid(
                acacia_rhi::DescriptorValidationError::BufferBindingRangeOverflow {
                    binding: binding_number,
                    offset: binding.offset,
                    size: requested_size,
                },
            ))?;
            if binding.offset >= buffer.descriptor.size || end > buffer.descriptor.size {
                return Err(invalid(
                    acacia_rhi::DescriptorValidationError::BufferBindingRangeOutOfBounds {
                        binding: binding_number,
                        offset: binding.offset,
                        size: requested_size,
                        buffer_size: buffer.descriptor.size,
                    },
                ));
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
                BufferBindingType::Uniform => {
                    u64::from(self.adapter().capabilities.limits.min_uniform_buffer_offset_alignment)
                }
                BufferBindingType::Storage { .. } => {
                    u64::from(self.adapter().capabilities.limits.min_storage_buffer_offset_alignment)
                }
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

fn descriptor_pool_sizes(entries: &[BindGroupLayoutEntry]) -> RhiResult<Vec<vk::DescriptorPoolSize>> {
    let mut sizes = Vec::<vk::DescriptorPoolSize>::new();
    for entry in entries {
        let ty = descriptor_type(entry.ty);
        let count = entry.count.unwrap_or(1);
        if let Some(size) = sizes.iter_mut().find(|size| size.ty == ty) {
            size.descriptor_count = size.descriptor_count.checked_add(count).ok_or(invalid(
                acacia_rhi::DescriptorValidationError::DescriptorPoolSizeOverflow,
            ))?;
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

pub(super) fn shader_stages(value: ShaderStages) -> vk::ShaderStageFlags {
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

fn invalid(reason: acacia_rhi::DescriptorValidationError) -> RhiError {
    RhiError::InvalidDescriptor {
        object: "bind group",
        reason,
    }
}

#[cfg(test)]
#[path = "../tests/vulkan/bindings/mod.rs"]
mod tests;
