use acacia_rhi::MemoryIntent;
use ash::vk;

/// What a memory type is being chosen for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Resource {
    /// A buffer the host maps, so only host-visible memory can hold it.
    MappedBuffer,
    /// A buffer the host may or may not reach directly.
    Buffer,
    /// An optimal-tiling image, which the host never maps.
    Image,
}

pub(super) const fn required_memory_properties(resource: Resource) -> vk::MemoryPropertyFlags {
    match resource {
        Resource::MappedBuffer => vk::MemoryPropertyFlags::HOST_VISIBLE,
        Resource::Buffer | Resource::Image => vk::MemoryPropertyFlags::empty(),
    }
}

pub(super) fn select_memory_type(
    compatible_types: u32,
    allocation_size: vk::DeviceSize,
    properties: &vk::PhysicalDeviceMemoryProperties,
    intent: MemoryIntent,
    resource: Resource,
) -> Option<u32> {
    select_memory_type_inner(
        compatible_types,
        allocation_size,
        properties,
        intent,
        resource,
        LazyPolicy::Allow,
    )
}

pub(super) fn select_lazy_memory_type(
    compatible_types: u32,
    allocation_size: vk::DeviceSize,
    properties: &vk::PhysicalDeviceMemoryProperties,
    intent: MemoryIntent,
    resource: Resource,
) -> Option<u32> {
    select_memory_type_inner(
        compatible_types,
        allocation_size,
        properties,
        intent,
        resource,
        LazyPolicy::Require,
    )
}

pub(super) fn select_non_lazy_memory_type(
    compatible_types: u32,
    allocation_size: vk::DeviceSize,
    properties: &vk::PhysicalDeviceMemoryProperties,
    intent: MemoryIntent,
    resource: Resource,
) -> Option<u32> {
    select_memory_type_inner(
        compatible_types,
        allocation_size,
        properties,
        intent,
        resource,
        LazyPolicy::Exclude,
    )
}

#[derive(Clone, Copy)]
enum LazyPolicy {
    Allow,
    Require,
    Exclude,
}

fn select_memory_type_inner(
    compatible_types: u32,
    allocation_size: vk::DeviceSize,
    properties: &vk::PhysicalDeviceMemoryProperties,
    intent: MemoryIntent,
    resource: Resource,
    lazy_policy: LazyPolicy,
) -> Option<u32> {
    let required = required_memory_properties(resource);
    // The logical device enables neither protected memory nor AMD device-coherent memory.
    let excluded =
        vk::MemoryPropertyFlags::PROTECTED | vk::MemoryPropertyFlags::DEVICE_COHERENT_AMD;
    let mut best = None;

    for (index, memory_type) in properties.memory_types_as_slice().iter().enumerate() {
        let index = index as u32;
        let lazy = memory_type
            .property_flags
            .contains(vk::MemoryPropertyFlags::LAZILY_ALLOCATED);
        let heap_large_enough = properties
            .memory_heaps_as_slice()
            .get(memory_type.heap_index as usize)
            .is_some_and(|heap| heap.size >= allocation_size);
        if compatible_types & (1_u32 << index) == 0
            || !memory_type.property_flags.contains(required)
            || memory_type.property_flags.intersects(excluded)
            || !heap_large_enough
            || (intent != MemoryIntent::TransientAttachment && lazy)
            || (matches!(lazy_policy, LazyPolicy::Require) && !lazy)
            || (matches!(lazy_policy, LazyPolicy::Exclude) && lazy)
        {
            continue;
        }
        let score = preference_score(properties, *memory_type, intent, resource);
        if best.is_none_or(|(_, best_score)| score > best_score) {
            best = Some((index, score));
        }
    }

    best.map(|(index, _)| index)
}

/// How the host touches a resource's memory.
#[derive(Clone, Copy, PartialEq, Eq)]
enum HostAccess {
    None,
    WriteOnce,
    WriteOften,
    Read,
}

fn preference_score(
    properties: &vk::PhysicalDeviceMemoryProperties,
    memory_type: vk::MemoryType,
    intent: MemoryIntent,
    resource: Resource,
) -> u32 {
    let flags = memory_type.property_flags;
    let has = |property| u32::from(flags.contains(property));
    let lacks = |property| u32::from(!flags.contains(property));
    let host_visible = flags.contains(vk::MemoryPropertyFlags::HOST_VISIBLE);
    let device_local = flags.contains(vk::MemoryPropertyFlags::DEVICE_LOCAL);
    let access = match intent {
        _ if resource == Resource::Image => HostAccess::None,
        MemoryIntent::GpuOnly | MemoryIntent::TransientAttachment => HostAccess::None,
        MemoryIntent::CpuWriteOnce => HostAccess::WriteOnce,
        MemoryIntent::CpuWriteOften => HostAccess::WriteOften,
        MemoryIntent::CpuReadback => HostAccess::Read,
    };
    match access {
        // Device memory, with host-visible types left for the resources that map them.
        HostAccess::None => {
            let lazy = intent == MemoryIntent::TransientAttachment;
            64 * u32::from(lazy) * has(vk::MemoryPropertyFlags::LAZILY_ALLOCATED)
                + 32 * u32::from(device_local)
                + 16 * lacks(vk::MemoryPropertyFlags::HOST_VISIBLE)
        }
        // The host reads back, which only cached memory does quickly.
        HostAccess::Read if host_visible => {
            2 + 16 * has(vk::MemoryPropertyFlags::HOST_CACHED)
                + 8 * u32::from(!device_local)
                + 4 * has(vk::MemoryPropertyFlags::HOST_COHERENT)
        }
        HostAccess::Read => u32::from(device_local),
        HostAccess::WriteOnce | HostAccess::WriteOften => {
            // Sequential host writes suit coherent, write-combined memory.
            let in_place = 4 * has(vk::MemoryPropertyFlags::HOST_COHERENT)
                + 2 * lacks(vk::MemoryPropertyFlags::HOST_CACHED);
            if host_visible && device_local && reaches_device_memory(properties, memory_type) {
                // All of device memory is mapped: resizable BAR, or unified memory.
                64 + in_place
            } else if device_local && !host_visible {
                // Data written once is read many times; staging it into device memory
                // beats every read crossing the bus. Data rewritten often is not.
                if access == HostAccess::WriteOnce {
                    32
                } else {
                    1
                }
            } else if host_visible && !device_local {
                16 + in_place
            } else if host_visible {
                // A small window onto device memory runs out first.
                8 + in_place
            } else {
                0
            }
        }
    }
}

/// Whether a device-local type lives on the device's largest local heap, so
/// that mapping it reaches device memory rather than a small window onto it.
fn reaches_device_memory(
    properties: &vk::PhysicalDeviceMemoryProperties,
    memory_type: vk::MemoryType,
) -> bool {
    let heaps = properties.memory_heaps_as_slice();
    let largest = heaps
        .iter()
        .filter(|heap| heap.flags.contains(vk::MemoryHeapFlags::DEVICE_LOCAL))
        .map(|heap| heap.size)
        .max();
    heaps
        .get(memory_type.heap_index as usize)
        .is_some_and(|heap| {
            heap.flags.contains(vk::MemoryHeapFlags::DEVICE_LOCAL) && Some(heap.size) == largest
        })
}

#[cfg(test)]
#[path = "../tests/vulkan/memory/mod.rs"]
mod tests;
