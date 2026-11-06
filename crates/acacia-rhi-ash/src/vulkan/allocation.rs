use std::sync::{Arc, Mutex, MutexGuard};

use acacia_rhi::{MemoryIntent, RhiError, RhiResult};
use ash::vk;
use vk_mem::Alloc;

use super::{
    device::{DeviceOwner, lock},
    error::resource_error,
    memory::{
        Resource, required_memory_properties, select_lazy_memory_type, select_memory_type,
        select_non_lazy_memory_type,
    },
};

pub(super) struct Allocation {
    value: Mutex<vk_mem::Allocation>,
    /// The properties of the memory type the allocation was placed in.
    memory_flags: vk::MemoryPropertyFlags,
    owner: Arc<DeviceOwner>,
}

impl Allocation {
    pub fn for_buffer(
        owner: &Arc<DeviceOwner>,
        buffer: vk::Buffer,
        intent: MemoryIntent,
        mapped: bool,
    ) -> RhiResult<Self> {
        // SAFETY: the caller retains the live, unbound buffer throughout allocation and binding.
        let requirements = unsafe { owner.raw().get_buffer_memory_requirements(buffer) };
        let resource = if mapped {
            Resource::MappedBuffer
        } else {
            Resource::Buffer
        };
        let result = allocate_by_preference(
            owner.memory_properties(),
            requirements,
            intent,
            resource,
            false,
            |info| {
                // SAFETY: VMA queries dedicated requirements for this buffer and honors our
                // selected type.
                unsafe { owner.allocator().allocate_memory_for_buffer(buffer, info) }
            },
        )?;
        let value = allocation_result("failed to allocate Vulkan buffer memory", result, || {
            // SAFETY: resource creation holds the API gate, including queue synchronization.
            unsafe { owner.raw().device_wait_idle() }
        })?;
        let allocation = Self::new(owner, value);
        // SAFETY: VMA binds the compatible allocation at its own aligned offset, synchronizing
        // access to the underlying block against other allocations' map/bind operations.
        unsafe {
            owner
                .allocator()
                .bind_buffer_memory(&lock(&allocation.value), buffer)
        }
        .map_err(|error| resource_error("failed to bind Vulkan buffer memory", error))?;
        Ok(allocation)
    }

    pub fn for_image(
        owner: &Arc<DeviceOwner>,
        image: vk::Image,
        requirements: vk::MemoryRequirements,
        intent: MemoryIntent,
        require_lazy: bool,
    ) -> RhiResult<Self> {
        let result = allocate_by_preference(
            owner.memory_properties(),
            requirements,
            intent,
            Resource::Image,
            require_lazy,
            |info| {
                // SAFETY: the caller retains the live, unbound image throughout allocation and
                // binding. VMA queries dedicated requirements and enforces buffer/image
                // granularity for blocks.
                unsafe { owner.allocator().allocate_memory_for_image(image, info) }
            },
        )?;
        let value = allocation_result("failed to allocate Vulkan image memory", result, || {
            // SAFETY: resource creation holds the API gate, including queue synchronization.
            unsafe { owner.raw().device_wait_idle() }
        })?;
        let allocation = Self::new(owner, value);
        // SAFETY: this allocation satisfies the image requirements; VMA supplies the bind offset.
        unsafe {
            owner
                .allocator()
                .bind_image_memory(&lock(&allocation.value), image)
        }
        .map_err(|error| resource_error("failed to bind Vulkan image memory", error))?;
        Ok(allocation)
    }

    fn new(owner: &Arc<DeviceOwner>, value: vk_mem::Allocation) -> Self {
        let memory_type = owner.allocator().get_allocation_info(&value).memory_type;
        let memory_flags = owner
            .memory_properties()
            .memory_types_as_slice()
            .get(memory_type as usize)
            .map_or_else(vk::MemoryPropertyFlags::empty, |memory_type| {
                memory_type.property_flags
            });
        Self {
            value: Mutex::new(value),
            memory_flags,
            owner: Arc::clone(owner),
        }
    }

    #[cfg(test)]
    pub fn memory_flags(&self) -> vk::MemoryPropertyFlags {
        self.memory_flags
    }

    /// Whether the host can map this allocation's memory.
    pub fn host_visible(&self) -> bool {
        self.memory_flags
            .contains(vk::MemoryPropertyFlags::HOST_VISIBLE)
    }

    /// The caller must synchronize host accesses against pending GPU accesses to this allocation.
    pub unsafe fn map(&self) -> RhiResult<MappedAllocation<'_>> {
        if !self.host_visible() {
            return Err(RhiError::InvalidDescriptor {
                object: "Vulkan allocation",
                reason: "the host cannot map memory that is not host-visible".to_string(),
            });
        }
        let mut allocation = lock(&self.value);
        // SAFETY: the allocation remains live and exclusively borrowed until the guard unmaps it.
        // VMA reference-counts maps on shared blocks and returns an allocation-relative pointer.
        let pointer = unsafe { self.owner.allocator().map_memory(&mut allocation) }
            .map_err(|error| resource_error("failed to map Vulkan allocation", error))?;
        Ok(MappedAllocation {
            allocation,
            owner: &self.owner,
            pointer,
        })
    }

    #[cfg(test)]
    pub fn info(&self) -> vk_mem::AllocationInfo {
        self.owner
            .allocator()
            .get_allocation_info(&lock(&self.value))
    }
}

impl Drop for Allocation {
    fn drop(&mut self) {
        // SAFETY: resource wrappers destroy their bound objects before dropping this allocation;
        // their Arc/submission ownership also prevents release while commands still use it.
        unsafe { self.owner.allocator().free_memory(&mut lock(&self.value)) };
    }
}

pub(super) struct MappedAllocation<'a> {
    allocation: MutexGuard<'a, vk_mem::Allocation>,
    owner: &'a DeviceOwner,
    pointer: *mut u8,
}

impl MappedAllocation<'_> {
    pub fn write(&mut self, offset: usize, bytes: &[u8]) -> RhiResult<()> {
        self.validate_range(offset, bytes.len())?;
        // SAFETY: the validated range lies within this exclusively borrowed allocation, and the
        // source slice is disjoint from Vulkan-owned memory.
        unsafe {
            std::ptr::copy_nonoverlapping(bytes.as_ptr(), self.pointer.add(offset), bytes.len())
        };
        self.owner
            .allocator()
            .flush_allocation(&self.allocation, offset as u64, bytes.len() as u64)
            .map_err(|error| resource_error("failed to flush Vulkan allocation", error))
    }

    /// The mapped bytes of a range, made visible to the host.
    pub fn read(&self, offset: usize, length: usize) -> RhiResult<&[u8]> {
        self.validate_range(offset, length)?;
        self.owner
            .allocator()
            .invalidate_allocation(&self.allocation, offset as u64, length as u64)
            .map_err(|error| resource_error("failed to invalidate Vulkan allocation", error))?;
        // SAFETY: the validated range is in this mapped allocation, and writing through this
        // guard needs it borrowed mutably, so the slice cannot alias a host write.
        Ok(unsafe { std::slice::from_raw_parts(self.pointer.add(offset), length) })
    }

    fn validate_range(&self, offset: usize, length: usize) -> RhiResult<()> {
        let size = self
            .owner
            .allocator()
            .get_allocation_info(&self.allocation)
            .size;
        if offset
            .checked_add(length)
            .is_none_or(|end| end as u64 > size)
        {
            return Err(RhiError::InvalidDescriptor {
                object: "mapped Vulkan allocation",
                reason: "range exceeds allocation size".to_string(),
            });
        }
        Ok(())
    }
}

impl Drop for MappedAllocation<'_> {
    fn drop(&mut self) {
        // SAFETY: this guard balances exactly one successful VMA map, including error/unwind paths.
        unsafe { self.owner.allocator().unmap_memory(&mut self.allocation) };
    }
}

/// Allocates from the most preferred acceptable memory type, moving on to the
/// next one while a type's heap is out of memory.
fn allocate_by_preference<T>(
    properties: &vk::PhysicalDeviceMemoryProperties,
    requirements: vk::MemoryRequirements,
    intent: MemoryIntent,
    resource: Resource,
    require_lazy: bool,
    mut allocate: impl FnMut(&vk_mem::AllocationCreateInfo) -> Result<T, vk::Result>,
) -> RhiResult<Result<T, vk::Result>> {
    let mut remaining = requirements;
    loop {
        let info = allocation_info(properties, remaining, intent, resource, require_lazy)?;
        remaining.memory_type_bits &= !info.memory_type_bits;
        let result = allocate(&info);
        let exhausted = matches!(result, Err(vk::Result::ERROR_OUT_OF_DEVICE_MEMORY));
        if !exhausted
            || allocation_info(properties, remaining, intent, resource, require_lazy).is_err()
        {
            return Ok(result);
        }
    }
}

fn allocation_info(
    properties: &vk::PhysicalDeviceMemoryProperties,
    requirements: vk::MemoryRequirements,
    intent: MemoryIntent,
    resource: Resource,
    require_lazy: bool,
) -> RhiResult<vk_mem::AllocationCreateInfo> {
    let selector = if require_lazy {
        select_lazy_memory_type
    } else if intent == MemoryIntent::TransientAttachment {
        select_non_lazy_memory_type
    } else {
        select_memory_type
    };
    let index = selector(
        requirements.memory_type_bits,
        requirements.size,
        properties,
        intent,
        resource,
    )
    .ok_or_else(|| RhiError::ResourceExhausted {
        reason: format!(
            "Vulkan has no compatible memory type for {intent:?} (mask {:#010x})",
            requirements.memory_type_bits
        ),
    })?;
    // Buffers in memory the host reaches stay mapped for their whole life, so each host access,
    // including a write applied in place at submit, is a plain memory access rather than a map
    // and an unmap.
    let host_visible = properties.memory_types_as_slice()[index as usize]
        .property_flags
        .contains(vk::MemoryPropertyFlags::HOST_VISIBLE);
    let flags = if resource != Resource::Image && host_visible {
        vk_mem::AllocationCreateFlags::MAPPED
    } else {
        vk_mem::AllocationCreateFlags::empty()
    };
    Ok(vk_mem::AllocationCreateInfo {
        flags,
        usage: vk_mem::MemoryUsage::Unknown,
        required_flags: required_memory_properties(resource),
        memory_type_bits: 1_u32 << index,
        ..Default::default()
    })
}

fn allocation_result<T>(
    operation: &'static str,
    result: Result<T, vk::Result>,
    probe: impl FnOnce() -> Result<(), vk::Result>,
) -> RhiResult<T> {
    result.map_err(|error| {
        // VMA 3.3's default-pool allocation loop replaces exhausted allocation attempts with OOM,
        // including a driver's DeviceLost. Only that normalized result needs a loss probe. A
        // successful allocation never waits, and unrelated probe failures preserve the original.
        let error = if error == vk::Result::ERROR_OUT_OF_DEVICE_MEMORY
            && probe() == Err(vk::Result::ERROR_DEVICE_LOST)
        {
            vk::Result::ERROR_DEVICE_LOST
        } else {
            error
        };
        resource_error(operation, error)
    })
}

#[cfg(test)]
#[path = "../tests/vulkan/allocation/mod.rs"]
mod tests;
