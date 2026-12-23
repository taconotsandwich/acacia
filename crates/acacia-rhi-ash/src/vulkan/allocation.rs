use std::sync::{Arc, Mutex, MutexGuard};

use acacia_rhi::{BackendId, MemoryIntent, RhiError, RhiResult};
use ash::vk;
use gpu_allocator::{
    AllocationError, AllocationSizes, AllocatorDebugSettings, MemoryLocation,
    vulkan::{self, AllocationCreateDesc, AllocationScheme, AllocatorCreateDesc},
};

use super::{
    device::{DeviceOwner, lock},
    error::resource_error,
    memory::{Resource, select_lazy_memory_type, select_memory_type, select_non_lazy_memory_type},
};

const MIB: u64 = 1024 * 1024;
/// The size of a memory type's first shared block. Each further block is
/// twice the last, up to `LARGEST_BLOCK`.
const FIRST_BLOCK: u64 = 32 * MIB;
const LARGEST_BLOCK: u64 = 256 * MIB;
/// The size of a shared block is a multiple of this.
const BLOCK_UNIT: u64 = 4 * MIB;

/// The device's memory allocator, held within the device's limit on blocks
/// of memory.
pub(super) struct DeviceAllocator {
    allocator: vulkan::Allocator,
    blocks: u32,
    max_blocks: u32,
}

#[derive(Debug, PartialEq, Eq)]
pub(super) struct MemoryStatistics {
    pub blocks: usize,
    pub allocations: usize,
    pub block_bytes: u64,
    pub allocation_bytes: u64,
}

impl DeviceAllocator {
    /// `properties` are the physical device's, and `max_blocks` its
    /// `maxMemoryAllocationCount`.
    pub fn new(
        instance: &ash::Instance,
        device: &ash::Device,
        physical_device: vk::PhysicalDevice,
        properties: &vk::PhysicalDeviceMemoryProperties,
        max_blocks: u32,
    ) -> Result<Self, AllocationError> {
        let device_block = largest_block(properties, false);
        let host_block = largest_block(properties, true);
        let allocator = vulkan::Allocator::new(&AllocatorCreateDesc {
            instance: instance.clone(),
            device: device.clone(),
            physical_device,
            debug_settings: AllocatorDebugSettings::default(),
            buffer_device_address: false,
            allocation_sizes: AllocationSizes::new(FIRST_BLOCK.min(device_block), FIRST_BLOCK.min(host_block))
                .with_max_device_memblock_size(device_block)
                .with_max_host_memblock_size(host_block),
        })?;
        Ok(Self {
            allocator,
            blocks: 0,
            max_blocks,
        })
    }

    pub fn statistics(&self) -> MemoryStatistics {
        let report = self.allocator.generate_report();
        MemoryStatistics {
            blocks: report.blocks.len(),
            allocations: report.allocations.len(),
            block_bytes: report.total_capacity_bytes,
            allocation_bytes: report.total_allocated_bytes,
        }
    }

    /// Places a resource in the memory type `requirements` names, in a shared
    /// block or in a block of its own as the driver asks. The other follows
    /// when the first finds the heap full, unless the driver requires a block
    /// of its own.
    ///
    /// `atom` is the unit the host flushes that memory in, 1 if it is coherent.
    fn place(&mut self, requirements: &Requirements, atom: u64) -> Result<vulkan::Allocation, AllocationError> {
        // The last quarter of the blocks is left to shared ones, which hold many resources each.
        let own_block =
            requirements.requires_own_block || requirements.prefers_own_block && self.blocks < self.max_blocks / 4 * 3;
        match self.allocate(requirements, atom, own_block) {
            Err(AllocationError::OutOfMemory) if !requirements.requires_own_block => {
                self.allocate(requirements, atom, !own_block)
            }
            result => result,
        }
    }

    fn allocate(
        &mut self,
        requirements: &Requirements,
        atom: u64,
        own_block: bool,
    ) -> Result<vulkan::Allocation, AllocationError> {
        let mut memory = requirements.memory;
        // A block of its own must be exactly the size the resource requires. In a shared one,
        // whole atoms keep a flush out of the neighbours.
        if !own_block {
            memory.alignment = memory.alignment.max(atom);
            memory.size = memory.size.next_multiple_of(atom);
        }
        if self.blocks >= self.max_blocks && (own_block || !self.has_room(memory.size)) {
            return Err(AllocationError::OutOfMemory);
        }
        let capacity = self.allocator.capacity();
        let allocation = self.allocator.allocate(&AllocationCreateDesc {
            name: "",
            requirements: memory,
            location: MemoryLocation::Unknown,
            linear: matches!(requirements.own_block, AllocationScheme::DedicatedBuffer(_)),
            allocation_scheme: if own_block {
                requirements.own_block
            } else {
                AllocationScheme::GpuAllocatorManaged
            },
        });
        self.blocks += u32::from(self.allocator.capacity() > capacity);
        allocation
    }

    /// Whether a block the device already holds has `size` bytes free.
    fn has_room(&self, size: u64) -> bool {
        let report = self.allocator.generate_report();
        report.blocks.iter().any(|block| {
            let used: u64 = report.allocations[block.allocations.clone()]
                .iter()
                .map(|allocation| allocation.size)
                .sum();
            block.size - used >= size
        })
    }

    fn free(&mut self, allocation: vulkan::Allocation) {
        let capacity = self.allocator.capacity();
        let freed = self.allocator.free(allocation);
        self.blocks -= u32::from(self.allocator.capacity() < capacity);
        debug_assert!(freed.is_ok(), "{freed:?}");
    }
}

/// The most a shared block may hold in memory the host reaches, or in memory
/// it does not: `LARGEST_BLOCK`, or less so that eight fit in the smallest
/// heap of that memory.
fn largest_block(properties: &vk::PhysicalDeviceMemoryProperties, host_visible: bool) -> u64 {
    let heaps = properties.memory_heaps_as_slice();
    let smallest = properties
        .memory_types_as_slice()
        .iter()
        .filter(|ty| ty.property_flags.contains(vk::MemoryPropertyFlags::HOST_VISIBLE) == host_visible)
        .map(|ty| heaps[ty.heap_index as usize].size)
        .min();
    smallest.map_or(LARGEST_BLOCK, |heap| {
        (heap / 8 / BLOCK_UNIT * BLOCK_UNIT).clamp(BLOCK_UNIT, LARGEST_BLOCK)
    })
}

/// What the driver asks of the memory behind a buffer or an image.
pub(super) struct Requirements {
    pub memory: vk::MemoryRequirements,
    requires_own_block: bool,
    prefers_own_block: bool,
    /// The scheme that gives the resource a block of its own.
    own_block: AllocationScheme,
}

impl Requirements {
    fn of_buffer(device: &ash::Device, buffer: vk::Buffer) -> Self {
        Self::query(AllocationScheme::DedicatedBuffer(buffer), |requirements| {
            let info = vk::BufferMemoryRequirementsInfo2::default().buffer(buffer);
            // SAFETY: the caller retains the live buffer, and the output chain outlives the call.
            unsafe { device.get_buffer_memory_requirements2(&info, requirements) };
        })
    }

    pub fn of_image(device: &ash::Device, image: vk::Image) -> Self {
        Self::query(AllocationScheme::DedicatedImage(image), |requirements| {
            let info = vk::ImageMemoryRequirementsInfo2::default().image(image);
            // SAFETY: the caller retains the live image, and the output chain outlives the call.
            unsafe { device.get_image_memory_requirements2(&info, requirements) };
        })
    }

    fn query(own_block: AllocationScheme, query: impl FnOnce(&mut vk::MemoryRequirements2<'_>)) -> Self {
        let mut dedicated = vk::MemoryDedicatedRequirements::default();
        let mut requirements = vk::MemoryRequirements2::default().push_next(&mut dedicated);
        query(&mut requirements);
        Self {
            memory: requirements.memory_requirements,
            requires_own_block: dedicated.requires_dedicated_allocation != vk::FALSE,
            prefers_own_block: dedicated.prefers_dedicated_allocation != vk::FALSE,
            own_block,
        }
    }
}

pub(super) struct Allocation {
    value: vulkan::Allocation,
    /// Held while the host reads or writes the memory.
    host_access: Mutex<()>,
    owner: Arc<DeviceOwner>,
}

impl Allocation {
    pub fn for_buffer(
        owner: &Arc<DeviceOwner>,
        buffer: vk::Buffer,
        intent: MemoryIntent,
        mapped: bool,
    ) -> RhiResult<Self> {
        let requirements = Requirements::of_buffer(owner.raw(), buffer);
        let resource = if mapped {
            Resource::MappedBuffer
        } else {
            Resource::Buffer
        };
        let operation = "failed to allocate Vulkan buffer memory";
        let allocation = Self::new(owner, requirements, intent, resource, false, operation)?;
        // SAFETY: the caller retains the live, unbound buffer, and the allocation satisfies its
        // requirements at this offset.
        unsafe {
            owner
                .raw()
                .bind_buffer_memory(buffer, allocation.memory(), allocation.value.offset())
        }
        .map_err(|error| resource_error("failed to bind Vulkan buffer memory", error))?;
        Ok(allocation)
    }

    /// `requirements` are those of `image`.
    pub fn for_image(
        owner: &Arc<DeviceOwner>,
        image: vk::Image,
        requirements: Requirements,
        intent: MemoryIntent,
        require_lazy: bool,
    ) -> RhiResult<Self> {
        let operation = "failed to allocate Vulkan image memory";
        let allocation = Self::new(owner, requirements, intent, Resource::Image, require_lazy, operation)?;
        // SAFETY: the caller retains the live, unbound image, and the allocation satisfies its
        // requirements at this offset, on another granularity page than any buffer.
        unsafe {
            owner
                .raw()
                .bind_image_memory(image, allocation.memory(), allocation.value.offset())
        }
        .map_err(|error| resource_error("failed to bind Vulkan image memory", error))?;
        Ok(allocation)
    }

    fn new(
        owner: &Arc<DeviceOwner>,
        mut requirements: Requirements,
        intent: MemoryIntent,
        resource: Resource,
        require_lazy: bool,
        operation: &'static str,
    ) -> RhiResult<Self> {
        let properties = owner.memory_properties();
        let memory = requirements.memory;
        let result = allocate_by_preference(properties, memory, intent, resource, require_lazy, |index| {
            requirements.memory.memory_type_bits = 1 << index;
            let flags = properties.memory_types_as_slice()[index as usize].property_flags;
            lock(owner.allocator()).place(&requirements, flush_atom(owner, flags))
        })?;
        let value = result.map_err(|error| {
            allocation_error(operation, error, || {
                // SAFETY: resource creation holds the API gate, including queue synchronization.
                unsafe { owner.raw().device_wait_idle() }
            })
        })?;
        Ok(Self {
            value,
            host_access: Mutex::new(()),
            owner: Arc::clone(owner),
        })
    }

    pub fn memory(&self) -> vk::DeviceMemory {
        // SAFETY: the handle is used only while this allocation keeps its block alive, and never
        // to free or map the block.
        unsafe { self.value.memory() }
    }

    /// Whether the host can reach this allocation's memory.
    pub fn host_visible(&self) -> bool {
        self.value.mapped_ptr().is_some()
    }

    /// The caller must synchronize host accesses against pending GPU accesses to this allocation.
    pub unsafe fn map(&self) -> RhiResult<MappedAllocation<'_>> {
        let Some(pointer) = self.value.mapped_ptr() else {
            return Err(RhiError::InvalidDescriptor {
                object: "Vulkan allocation",
                reason: acacia_rhi::DescriptorValidationError::AllocationNotHostVisible,
            });
        };
        Ok(MappedAllocation {
            allocation: self,
            pointer: pointer.cast().as_ptr(),
            _host_access: lock(&self.host_access),
        })
    }

    #[cfg(test)]
    pub fn value(&self) -> &vulkan::Allocation {
        &self.value
    }
}

impl Drop for Allocation {
    fn drop(&mut self) {
        // Resource wrappers destroy their bound objects before dropping this allocation, and their
        // Arc and submission ownership keep it alive while commands still use it.
        lock(self.owner.allocator()).free(std::mem::take(&mut self.value));
    }
}

/// The host's exclusive access to an allocation, whose block stays mapped for
/// as long as it lives.
pub(super) struct MappedAllocation<'a> {
    allocation: &'a Allocation,
    pointer: *mut u8,
    _host_access: MutexGuard<'a, ()>,
}

impl MappedAllocation<'_> {
    pub fn write(&mut self, offset: usize, bytes: &[u8]) -> RhiResult<()> {
        self.validate_range(offset, bytes.len())?;
        // SAFETY: the validated range lies within this exclusively borrowed allocation, and the
        // source slice is disjoint from Vulkan-owned memory.
        unsafe { std::ptr::copy_nonoverlapping(bytes.as_ptr(), self.pointer.add(offset), bytes.len()) };
        let Some(range) = self.noncoherent_range(offset, bytes.len()) else {
            return Ok(());
        };
        // SAFETY: the range is in a mapped block of this device, on whole atoms or up to its end.
        unsafe { self.allocation.owner.raw().flush_mapped_memory_ranges(&[range]) }
            .map_err(|error| resource_error("failed to flush Vulkan allocation", error))
    }

    /// The mapped bytes of a range, made visible to the host.
    pub fn read(&self, offset: usize, length: usize) -> RhiResult<&[u8]> {
        self.validate_range(offset, length)?;
        if let Some(range) = self.noncoherent_range(offset, length) {
            // SAFETY: the range is in a mapped block of this device, on whole atoms or up to its
            // end, and every write through this guard was flushed.
            unsafe { self.allocation.owner.raw().invalidate_mapped_memory_ranges(&[range]) }
                .map_err(|error| resource_error("failed to invalidate Vulkan allocation", error))?;
        }
        // SAFETY: the validated range is in this mapped allocation, and writing through this
        // guard needs it borrowed mutably, so the slice cannot alias a host write.
        Ok(unsafe { std::slice::from_raw_parts(self.pointer.add(offset), length) })
    }

    /// The atoms that hold a range of this allocation, `None` if the host
    /// needs no flush to share it with the device.
    fn noncoherent_range(&self, offset: usize, length: usize) -> Option<vk::MappedMemoryRange<'static>> {
        let value = &self.allocation.value;
        let atom = flush_atom(&self.allocation.owner, value.memory_properties());
        (atom > 1 && length > 0).then(|| {
            let (start, size) = whole_atoms(value.offset(), value.size(), offset as u64, length as u64, atom);
            vk::MappedMemoryRange::default()
                .memory(self.allocation.memory())
                .offset(start)
                .size(size)
        })
    }

    fn validate_range(&self, offset: usize, length: usize) -> RhiResult<()> {
        let size = self.allocation.value.size();
        if offset.checked_add(length).is_none_or(|end| end as u64 > size) {
            return Err(RhiError::InvalidDescriptor {
                object: "mapped Vulkan allocation",
                reason: acacia_rhi::DescriptorValidationError::MappedAllocationRangeOutOfBounds {
                    offset,
                    length,
                    allocation_size: size,
                },
            });
        }
        Ok(())
    }
}

/// The unit the host flushes and invalidates memory with these properties in:
/// 1 for memory that is coherent or that the host cannot reach.
fn flush_atom(owner: &DeviceOwner, flags: vk::MemoryPropertyFlags) -> u64 {
    let host = flags & (vk::MemoryPropertyFlags::HOST_VISIBLE | vk::MemoryPropertyFlags::HOST_COHERENT);
    if host == vk::MemoryPropertyFlags::HOST_VISIBLE {
        owner.physical_limits().non_coherent_atom_size
    } else {
        1
    }
}

/// The start and size, in its block, of the whole atoms that hold `length`
/// bytes at `offset` into an allocation.
///
/// An allocation in a shared block is made of whole atoms. One with a block of
/// its own may end mid-atom, where the block ends too, as Vulkan allows.
fn whole_atoms(allocation: u64, allocation_size: u64, offset: u64, length: u64, atom: u64) -> (u64, u64) {
    let start = (allocation + offset) / atom * atom;
    let end = (allocation + offset + length)
        .next_multiple_of(atom)
        .min(allocation + allocation_size);
    (start, end - start)
}

/// Allocates from the most preferred acceptable memory type, moving on to the
/// next one while a type's heap is out of memory.
fn allocate_by_preference<T>(
    properties: &vk::PhysicalDeviceMemoryProperties,
    requirements: vk::MemoryRequirements,
    intent: MemoryIntent,
    resource: Resource,
    require_lazy: bool,
    mut allocate: impl FnMut(u32) -> Result<T, AllocationError>,
) -> RhiResult<Result<T, AllocationError>> {
    let mut remaining = requirements;
    loop {
        let index = memory_type(properties, remaining, intent, resource, require_lazy)?;
        remaining.memory_type_bits &= !(1 << index);
        let result = allocate(index);
        let exhausted = matches!(result, Err(AllocationError::OutOfMemory));
        if !exhausted || memory_type(properties, remaining, intent, resource, require_lazy).is_err() {
            return Ok(result);
        }
    }
}

fn memory_type(
    properties: &vk::PhysicalDeviceMemoryProperties,
    requirements: vk::MemoryRequirements,
    intent: MemoryIntent,
    resource: Resource,
    require_lazy: bool,
) -> RhiResult<u32> {
    let selector = if require_lazy {
        select_lazy_memory_type
    } else if intent == MemoryIntent::TransientAttachment {
        select_non_lazy_memory_type
    } else {
        select_memory_type
    };
    selector(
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
    })
}

fn allocation_error(
    operation: &'static str,
    error: AllocationError,
    probe: impl FnOnce() -> Result<(), vk::Result>,
) -> RhiError {
    match error {
        // The allocator tells only an exhausted heap apart from the other failures of
        // `vkAllocateMemory`, all of them exhaustion but a lost device, which the probe finds.
        // A successful allocation never waits, and a probe that fails otherwise changes nothing.
        AllocationError::OutOfMemory | AllocationError::Internal(_) => {
            if probe() == Err(vk::Result::ERROR_DEVICE_LOST) {
                return resource_error(operation, vk::Result::ERROR_DEVICE_LOST);
            }
            RhiError::ResourceExhausted {
                reason: format!("{operation}: {error}"),
            }
        }
        _ => RhiError::Backend {
            backend: BackendId::VULKAN,
            code: format!("{error:?}"),
            message: format!("{operation}: {error}"),
        },
    }
}

#[cfg(test)]
#[path = "../tests/vulkan/allocation/mod.rs"]
mod tests;
