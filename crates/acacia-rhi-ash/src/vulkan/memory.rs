use acacia_rhi::MemoryIntent;
use ash::vk;

pub(super) const fn required_memory_properties(map_read: bool) -> vk::MemoryPropertyFlags {
    if map_read {
        vk::MemoryPropertyFlags::HOST_VISIBLE
    } else {
        vk::MemoryPropertyFlags::empty()
    }
}

pub(super) fn select_memory_type(
    compatible_types: u32,
    allocation_size: vk::DeviceSize,
    properties: &vk::PhysicalDeviceMemoryProperties,
    intent: MemoryIntent,
    map_read: bool,
) -> Option<u32> {
    select_memory_type_inner(
        compatible_types,
        allocation_size,
        properties,
        intent,
        map_read,
        LazyPolicy::Allow,
    )
}

pub(super) fn select_lazy_memory_type(
    compatible_types: u32,
    allocation_size: vk::DeviceSize,
    properties: &vk::PhysicalDeviceMemoryProperties,
    intent: MemoryIntent,
    map_read: bool,
) -> Option<u32> {
    select_memory_type_inner(
        compatible_types,
        allocation_size,
        properties,
        intent,
        map_read,
        LazyPolicy::Require,
    )
}

pub(super) fn select_non_lazy_memory_type(
    compatible_types: u32,
    allocation_size: vk::DeviceSize,
    properties: &vk::PhysicalDeviceMemoryProperties,
    intent: MemoryIntent,
    map_read: bool,
) -> Option<u32> {
    select_memory_type_inner(
        compatible_types,
        allocation_size,
        properties,
        intent,
        map_read,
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
    map_read: bool,
    lazy_policy: LazyPolicy,
) -> Option<u32> {
    let required = required_memory_properties(map_read);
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
        let score = preference_score(memory_type.property_flags, intent, map_read);
        if best.is_none_or(|(_, best_score)| score > best_score) {
            best = Some((index, score));
        }
    }

    best.map(|(index, _)| index)
}

fn preference_score(flags: vk::MemoryPropertyFlags, intent: MemoryIntent, map_read: bool) -> u32 {
    let has = |property| u32::from(flags.contains(property));
    if map_read {
        return 32 * has(vk::MemoryPropertyFlags::HOST_CACHED)
            + 16 * has(vk::MemoryPropertyFlags::HOST_COHERENT)
            + 8 * has(vk::MemoryPropertyFlags::DEVICE_LOCAL);
    }
    match intent {
        MemoryIntent::GpuOnly => 32 * has(vk::MemoryPropertyFlags::DEVICE_LOCAL),
        MemoryIntent::CpuWriteOnce => {
            32 * has(vk::MemoryPropertyFlags::DEVICE_LOCAL)
                + 8 * has(vk::MemoryPropertyFlags::HOST_COHERENT)
                + 4 * has(vk::MemoryPropertyFlags::HOST_VISIBLE)
        }
        MemoryIntent::CpuWriteOften => {
            32 * has(vk::MemoryPropertyFlags::DEVICE_LOCAL)
                + 8 * has(vk::MemoryPropertyFlags::HOST_COHERENT)
                + 4 * has(vk::MemoryPropertyFlags::HOST_VISIBLE)
        }
        MemoryIntent::CpuReadback => {
            32 * has(vk::MemoryPropertyFlags::DEVICE_LOCAL)
                + 8 * has(vk::MemoryPropertyFlags::HOST_CACHED)
                + 4 * has(vk::MemoryPropertyFlags::HOST_VISIBLE)
        }
        MemoryIntent::TransientAttachment => {
            32 * has(vk::MemoryPropertyFlags::LAZILY_ALLOCATED)
                + 16 * has(vk::MemoryPropertyFlags::DEVICE_LOCAL)
        }
    }
}

#[cfg(test)]
#[path = "../tests/vulkan/memory/mod.rs"]
mod tests;
