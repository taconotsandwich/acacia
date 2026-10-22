use super::*;
use crate::vulkan::memory_fixtures::{
    discrete_with_256_mib_bar, llvmpipe, unified_memory, whole_vram_mapped, MemoryFixture,
};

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
fn only_mapped_buffers_require_host_visible_memory() {
    assert_eq!(
        required_memory_properties(Resource::MappedBuffer),
        vk::MemoryPropertyFlags::HOST_VISIBLE
    );
    assert!(required_memory_properties(Resource::Buffer).is_empty());
    assert!(required_memory_properties(Resource::Image).is_empty());

    let available = properties(&[
        vk::MemoryPropertyFlags::DEVICE_LOCAL,
        vk::MemoryPropertyFlags::HOST_VISIBLE | vk::MemoryPropertyFlags::HOST_CACHED,
    ]);
    assert_eq!(
        select_memory_type(
            u32::MAX,
            1,
            &available,
            MemoryIntent::CpuReadback,
            Resource::MappedBuffer
        ),
        Some(1)
    );
    assert_eq!(
        select_memory_type(
            0b01,
            1,
            &available,
            MemoryIntent::CpuReadback,
            Resource::MappedBuffer
        ),
        None
    );
}

#[test]
fn mapping_accepts_uncached_noncoherent_host_memory() {
    let available = properties(&[vk::MemoryPropertyFlags::HOST_VISIBLE]);
    for intent in [MemoryIntent::CpuReadback, MemoryIntent::CpuWriteOnce] {
        assert_eq!(
            select_memory_type(1, 64, &available, intent, Resource::MappedBuffer),
            Some(0)
        );
    }
}

#[test]
fn ordinary_resources_never_fall_back_to_lazy_memory() {
    let available = properties(&[
        vk::MemoryPropertyFlags::DEVICE_LOCAL | vk::MemoryPropertyFlags::LAZILY_ALLOCATED
    ]);
    for intent in [
        MemoryIntent::GpuOnly,
        MemoryIntent::CpuWriteOnce,
        MemoryIntent::CpuWriteOften,
        MemoryIntent::CpuReadback,
    ] {
        for resource in [Resource::Buffer, Resource::Image] {
            assert_eq!(
                select_memory_type(1, 64, &available, intent, resource),
                None
            );
        }
    }
}

#[test]
fn unmapped_cpu_intents_are_preferences_with_fallbacks() {
    let device_only = properties(&[vk::MemoryPropertyFlags::DEVICE_LOCAL]);
    for intent in [MemoryIntent::CpuReadback, MemoryIntent::CpuWriteOften] {
        assert_eq!(
            select_memory_type(1, 1, &device_only, intent, Resource::Buffer),
            Some(0)
        );
    }

    // Data written once stays in device memory behind staging; data rewritten
    // often goes where the host writes it in place.
    let host_and_device = properties(&[
        vk::MemoryPropertyFlags::DEVICE_LOCAL,
        vk::MemoryPropertyFlags::HOST_VISIBLE | vk::MemoryPropertyFlags::HOST_COHERENT,
    ]);
    for (intent, expected) in [
        (MemoryIntent::CpuWriteOnce, Some(0)),
        (MemoryIntent::CpuWriteOften, Some(1)),
    ] {
        assert_eq!(
            select_memory_type(u32::MAX, 1, &host_and_device, intent, Resource::Buffer),
            expected
        );
    }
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
            Resource::Image
        ),
        Some(2)
    );
    assert_eq!(
        select_lazy_memory_type(
            0b011,
            1,
            &available,
            MemoryIntent::TransientAttachment,
            Resource::Image
        ),
        None
    );
    assert_eq!(
        select_non_lazy_memory_type(
            u32::MAX,
            1,
            &available,
            MemoryIntent::TransientAttachment,
            Resource::Image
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
        select_memory_type(0b10, 1, &available, MemoryIntent::GpuOnly, Resource::Buffer),
        Some(1)
    );
    assert_eq!(
        select_memory_type(0, 1, &available, MemoryIntent::GpuOnly, Resource::Buffer),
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
        select_memory_type(
            u32::MAX,
            1,
            &available,
            MemoryIntent::GpuOnly,
            Resource::Buffer
        ),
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
        select_memory_type(
            u32::MAX,
            64,
            &available,
            MemoryIntent::GpuOnly,
            Resource::Buffer
        ),
        Some(1)
    );
    assert_eq!(
        select_memory_type(
            0b01,
            64,
            &available,
            MemoryIntent::GpuOnly,
            Resource::Buffer
        ),
        None
    );
}

/// The type each placement picks on `fixture` for a resource that accepts
/// every type `vulkaninfo` lists for it.
struct Picks {
    device: Option<u32>,
    upload: Option<u32>,
    write: Option<u32>,
    readback: Option<u32>,
    staging: Option<u32>,
    image: Option<u32>,
    written_image: Option<u32>,
}

fn picks(fixture: &MemoryFixture) -> Picks {
    let properties = &fixture.properties;
    let all = (1_u32 << properties.memory_type_count) - 1;
    let buffer = |intent| select_memory_type(all, 256, properties, intent, Resource::Buffer);
    let image = |intent| {
        select_memory_type(
            fixture.optimal_image_types,
            256,
            properties,
            intent,
            Resource::Image,
        )
    };
    Picks {
        device: buffer(MemoryIntent::GpuOnly),
        upload: buffer(MemoryIntent::CpuWriteOnce),
        write: buffer(MemoryIntent::CpuWriteOften),
        readback: select_memory_type(
            all,
            256,
            properties,
            MemoryIntent::CpuReadback,
            Resource::MappedBuffer,
        ),
        staging: select_memory_type(
            all,
            256,
            properties,
            MemoryIntent::CpuWriteOnce,
            Resource::MappedBuffer,
        ),
        image: image(MemoryIntent::GpuOnly),
        written_image: image(MemoryIntent::CpuWriteOnce),
    }
}

fn flags(fixture: &MemoryFixture, index: Option<u32>) -> vk::MemoryPropertyFlags {
    fixture.properties.memory_types[index.expect("a type is chosen") as usize].property_flags
}

const DL: vk::MemoryPropertyFlags = vk::MemoryPropertyFlags::DEVICE_LOCAL;
const HV: vk::MemoryPropertyFlags = vk::MemoryPropertyFlags::HOST_VISIBLE;
const HC: vk::MemoryPropertyFlags = vk::MemoryPropertyFlags::HOST_COHERENT;
const CACHED: vk::MemoryPropertyFlags = vk::MemoryPropertyFlags::HOST_CACHED;

#[test]
fn resizable_bar_places_cpu_writes_in_host_visible_vram() {
    let fixture = whole_vram_mapped();
    let picks = picks(&fixture);
    assert_eq!(flags(&fixture, picks.device), DL);
    assert_eq!(flags(&fixture, picks.upload), DL | HV | HC);
    assert_eq!(flags(&fixture, picks.write), DL | HV | HC);
    assert_eq!(flags(&fixture, picks.staging), DL | HV | HC);
    assert_eq!(flags(&fixture, picks.readback), HV | HC | CACHED);
    assert_eq!(flags(&fixture, picks.image), DL);
    assert_eq!(flags(&fixture, picks.written_image), DL);
}

#[test]
fn without_resizable_bar_uploads_stage_into_vram_and_rewrites_use_host_memory() {
    let fixture = discrete_with_256_mib_bar();
    let picks = picks(&fixture);
    assert_eq!(flags(&fixture, picks.device), DL);
    assert_eq!(flags(&fixture, picks.upload), DL);
    assert_eq!(flags(&fixture, picks.write), HV | HC);
    assert_eq!(flags(&fixture, picks.staging), HV | HC);
    assert_eq!(flags(&fixture, picks.readback), HV | HC | CACHED);
    assert_eq!(flags(&fixture, picks.image), DL);
    assert_eq!(flags(&fixture, picks.written_image), DL);
}

#[test]
fn integrated_memory_takes_cpu_writes_in_host_visible_local_memory() {
    let fixture = unified_memory();
    let picks = picks(&fixture);
    assert_eq!(flags(&fixture, picks.device), DL);
    assert_eq!(flags(&fixture, picks.upload), DL | HV | HC);
    assert_eq!(flags(&fixture, picks.write), DL | HV | HC);
    assert_eq!(flags(&fixture, picks.staging), DL | HV | HC);
    assert_eq!(flags(&fixture, picks.readback), HV | HC | CACHED);
    assert_eq!(flags(&fixture, picks.image), DL);
    assert_eq!(flags(&fixture, picks.written_image), DL);
}

#[test]
fn a_single_host_visible_type_serves_every_placement() {
    let fixture = llvmpipe();
    let picks = picks(&fixture);
    for pick in [
        picks.device,
        picks.upload,
        picks.write,
        picks.readback,
        picks.staging,
        picks.image,
        picks.written_image,
    ] {
        assert_eq!(pick, Some(0));
    }
}
