//! Memory layouts in the shapes drivers report for discrete, integrated and
//! CPU adapters, plus one layout for the small host-visible window of discrete cards
//! without resizable BAR.

use ash::vk;

pub(crate) struct MemoryFixture {
    pub device_type: vk::PhysicalDeviceType,
    pub properties: vk::PhysicalDeviceMemoryProperties,
    /// The memory types `vulkaninfo` lists as usable for optimal-tiling colour
    /// images; the remaining types serve buffers only.
    pub optimal_image_types: u32,
}

const DL: vk::MemoryPropertyFlags = vk::MemoryPropertyFlags::DEVICE_LOCAL;
const HV: vk::MemoryPropertyFlags = vk::MemoryPropertyFlags::HOST_VISIBLE;
const HC: vk::MemoryPropertyFlags = vk::MemoryPropertyFlags::HOST_COHERENT;
const CACHED: vk::MemoryPropertyFlags = vk::MemoryPropertyFlags::HOST_CACHED;
const AMD_COHERENT: vk::MemoryPropertyFlags = vk::MemoryPropertyFlags::from_raw(
    vk::MemoryPropertyFlags::DEVICE_COHERENT_AMD.as_raw()
        | vk::MemoryPropertyFlags::DEVICE_UNCACHED_AMD.as_raw(),
);
const LOCAL_HEAP: vk::MemoryHeapFlags = vk::MemoryHeapFlags::DEVICE_LOCAL;
const HOST_HEAP: vk::MemoryHeapFlags = vk::MemoryHeapFlags::empty();

fn layout(
    heaps: &[(u64, vk::MemoryHeapFlags)],
    types: &[(vk::MemoryPropertyFlags, u32)],
) -> vk::PhysicalDeviceMemoryProperties {
    let mut properties = vk::PhysicalDeviceMemoryProperties {
        memory_heap_count: heaps.len() as u32,
        memory_type_count: types.len() as u32,
        ..Default::default()
    };
    for (slot, (size, flags)) in properties.memory_heaps.iter_mut().zip(heaps) {
        *slot = vk::MemoryHeap {
            size: *size,
            flags: *flags,
        };
    }
    for (slot, (property_flags, heap_index)) in properties.memory_types.iter_mut().zip(types) {
        *slot = vk::MemoryType {
            property_flags: *property_flags,
            heap_index: *heap_index,
        };
    }
    properties
}

/// A discrete card whose whole VRAM heap is host-visible (resizable BAR).
pub(crate) fn whole_vram_mapped() -> MemoryFixture {
    MemoryFixture {
        device_type: vk::PhysicalDeviceType::DISCRETE_GPU,
        properties: layout(
            &[(16 << 30, HOST_HEAP), (8 << 30, LOCAL_HEAP)],
            &[
                (DL, 1),
                (DL, 1),
                (HV | HC, 0),
                (DL | HV | HC, 1),
                (DL | HV | HC, 1),
                (HV | HC | CACHED, 0),
                (HV | HC | CACHED, 0),
            ],
        ),
        optimal_image_types: 0b010_1101,
    }
}

/// An integrated GPU: its device-local heap is a carve-out of system memory.
pub(crate) fn unified_memory() -> MemoryFixture {
    MemoryFixture {
        device_type: vk::PhysicalDeviceType::INTEGRATED_GPU,
        properties: layout(
            &[(8 << 30, HOST_HEAP), (2 << 30, LOCAL_HEAP)],
            &[
                (DL, 1),
                (DL, 1),
                (HV | HC, 0),
                (DL | HV | HC, 1),
                (DL | HV | HC, 1),
                (HV | HC | CACHED, 0),
                (HV | HC | CACHED, 0),
                (DL | AMD_COHERENT, 1),
                (HV | HC | AMD_COHERENT, 0),
                (DL | HV | HC | AMD_COHERENT, 1),
                (HV | HC | CACHED | AMD_COHERENT, 0),
            ],
        ),
        optimal_image_types: 0b111_1010_1101,
    }
}

/// A CPU implementation: one heap, one type with every host property.
pub(crate) fn llvmpipe() -> MemoryFixture {
    MemoryFixture {
        device_type: vk::PhysicalDeviceType::CPU,
        properties: layout(&[(8 << 30, LOCAL_HEAP)], &[(DL | HV | HC | CACHED, 0)]),
        optimal_image_types: 0b1,
    }
}

/// A discrete card without resizable BAR: the host sees VRAM only through a
/// 256 MiB window that the driver reports as a heap of its own.
pub(crate) fn discrete_with_256_mib_bar() -> MemoryFixture {
    MemoryFixture {
        device_type: vk::PhysicalDeviceType::DISCRETE_GPU,
        properties: layout(
            &[
                (8 << 30, LOCAL_HEAP),
                (16 << 30, HOST_HEAP),
                (256 << 20, LOCAL_HEAP),
            ],
            &[
                (DL, 0),
                (HV | HC, 1),
                (HV | HC | CACHED, 1),
                (DL | HV | HC, 2),
            ],
        ),
        optimal_image_types: 0b1111,
    }
}
