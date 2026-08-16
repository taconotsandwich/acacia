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
mod tests {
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
}
