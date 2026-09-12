use super::*;

fn properties(flags: &[vk::MemoryPropertyFlags]) -> vk::PhysicalDeviceMemoryProperties {
    let types: Vec<_> = flags
        .iter()
        .copied()
        .map(|property_flags| vk::MemoryType {
            property_flags,
            heap_index: 0,
        })
        .collect();
    let heaps = [vk::MemoryHeap {
        size: vk::DeviceSize::MAX,
        flags: vk::MemoryHeapFlags::empty(),
    }];
    vk::PhysicalDeviceMemoryProperties::default()
        .memory_types(&types)
        .memory_heaps(&heaps)
}

#[test]
fn only_map_read_requires_host_visible_memory() {
    assert_eq!(
        required_memory_properties(true),
        vk::MemoryPropertyFlags::HOST_VISIBLE
    );
    assert!(required_memory_properties(false).is_empty());

    let available = properties(&[
        vk::MemoryPropertyFlags::DEVICE_LOCAL,
        vk::MemoryPropertyFlags::HOST_VISIBLE | vk::MemoryPropertyFlags::HOST_CACHED,
    ]);
    assert_eq!(
        select_memory_type(u32::MAX, 1, &available, MemoryIntent::CpuReadback, true),
        Some(1)
    );
    assert_eq!(
        select_memory_type(0b01, 1, &available, MemoryIntent::CpuReadback, true),
        None
    );
}

#[test]
fn mapping_accepts_uncached_noncoherent_host_memory() {
    let available = properties(&[vk::MemoryPropertyFlags::HOST_VISIBLE]);
    for intent in [MemoryIntent::CpuReadback, MemoryIntent::CpuWriteOnce] {
        assert_eq!(select_memory_type(1, 64, &available, intent, true), Some(0));
    }
}

#[test]
fn ordinary_resources_never_fall_back_to_lazy_memory() {
    let available = properties(&[
        vk::MemoryPropertyFlags::DEVICE_LOCAL | vk::MemoryPropertyFlags::LAZILY_ALLOCATED,
    ]);
    for intent in [
        MemoryIntent::GpuOnly,
        MemoryIntent::CpuWriteOnce,
        MemoryIntent::CpuWriteOften,
        MemoryIntent::CpuReadback,
    ] {
        assert_eq!(select_memory_type(1, 64, &available, intent, false), None);
    }
}

#[test]
fn unmapped_cpu_intents_are_preferences_with_fallbacks() {
    let device_only = properties(&[vk::MemoryPropertyFlags::DEVICE_LOCAL]);
    assert_eq!(
        select_memory_type(1, 1, &device_only, MemoryIntent::CpuReadback, false),
        Some(0)
    );
    assert_eq!(
        select_memory_type(1, 1, &device_only, MemoryIntent::CpuWriteOften, false),
        Some(0)
    );

    let host_and_device = properties(&[
        vk::MemoryPropertyFlags::DEVICE_LOCAL,
        vk::MemoryPropertyFlags::HOST_VISIBLE | vk::MemoryPropertyFlags::HOST_COHERENT,
    ]);
    assert_eq!(
        select_memory_type(
            u32::MAX,
            1,
            &host_and_device,
            MemoryIntent::CpuWriteOnce,
            false
        ),
        Some(0)
    );
}

#[test]
fn transient_memory_separates_lazy_and_ordinary_attempts() {
    let available = properties(&[
        vk::MemoryPropertyFlags::DEVICE_LOCAL,
        vk::MemoryPropertyFlags::HOST_VISIBLE,
        vk::MemoryPropertyFlags::DEVICE_LOCAL | vk::MemoryPropertyFlags::LAZILY_ALLOCATED,
    ]);
    assert_eq!(
        select_lazy_memory_type(
            u32::MAX,
            1,
            &available,
            MemoryIntent::TransientAttachment,
            false
        ),
        Some(2)
    );
    assert_eq!(
        select_lazy_memory_type(
            0b011,
            1,
            &available,
            MemoryIntent::TransientAttachment,
            false
        ),
        None
    );
    assert_eq!(
        select_non_lazy_memory_type(
            u32::MAX,
            1,
            &available,
            MemoryIntent::TransientAttachment,
            false
        ),
        Some(0)
    );
}

#[test]
fn resource_compatibility_mask_is_always_honored() {
    let available = properties(&[
        vk::MemoryPropertyFlags::DEVICE_LOCAL,
        vk::MemoryPropertyFlags::HOST_VISIBLE,
    ]);
    assert_eq!(
        select_memory_type(0b10, 1, &available, MemoryIntent::GpuOnly, false),
        Some(1)
    );
    assert_eq!(
        select_memory_type(0, 1, &available, MemoryIntent::GpuOnly, false),
        None
    );
}

#[test]
fn protected_and_device_coherent_types_are_excluded() {
    let available = properties(&[
        vk::MemoryPropertyFlags::DEVICE_LOCAL | vk::MemoryPropertyFlags::PROTECTED,
        vk::MemoryPropertyFlags::DEVICE_LOCAL | vk::MemoryPropertyFlags::DEVICE_COHERENT_AMD,
        vk::MemoryPropertyFlags::DEVICE_LOCAL,
    ]);

    assert_eq!(
        select_memory_type(u32::MAX, 1, &available, MemoryIntent::GpuOnly, false),
        Some(2)
    );
}

#[test]
fn allocation_must_fit_the_selected_types_heap() {
    let types = [
        vk::MemoryType {
            property_flags: vk::MemoryPropertyFlags::DEVICE_LOCAL,
            heap_index: 0,
        },
        vk::MemoryType {
            property_flags: vk::MemoryPropertyFlags::HOST_VISIBLE,
            heap_index: 1,
        },
    ];
    let heaps = [
        vk::MemoryHeap {
            size: 63,
            flags: vk::MemoryHeapFlags::DEVICE_LOCAL,
        },
        vk::MemoryHeap {
            size: 64,
            flags: vk::MemoryHeapFlags::empty(),
        },
    ];
    let available = vk::PhysicalDeviceMemoryProperties::default()
        .memory_types(&types)
        .memory_heaps(&heaps);

    assert_eq!(
        select_memory_type(u32::MAX, 64, &available, MemoryIntent::GpuOnly, false),
        Some(1)
    );
    assert_eq!(
        select_memory_type(0b01, 64, &available, MemoryIntent::GpuOnly, false),
        None
    );
}
