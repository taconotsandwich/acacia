use super::*;

#[test]
fn cpu_visible_resources_use_managed_storage_only_for_separate_memory() {
    for intent in [
        MemoryIntent::CpuWriteOnce,
        MemoryIntent::CpuWriteOften,
        MemoryIntent::CpuReadback,
    ] {
        assert_eq!(
            buffer_resource_options(intent, Some(AddressSpace::Unified)),
            MTLResourceOptions::StorageModeShared
        );
        assert_eq!(
            buffer_resource_options(intent, Some(AddressSpace::Separate)),
            MTLResourceOptions::StorageModeManaged
        );
        assert_eq!(
            texture_storage_mode(intent, Some(AddressSpace::Unified)),
            MTLStorageMode::Shared
        );
        assert_eq!(
            texture_storage_mode(intent, Some(AddressSpace::Separate)),
            MTLStorageMode::Managed
        );
        for uncertain in [None, Some(AddressSpace::Mixed), Some(AddressSpace::Unknown)] {
            assert_eq!(
                buffer_resource_options(intent, uncertain),
                MTLResourceOptions::StorageModeShared
            );
            assert_eq!(
                texture_storage_mode(intent, uncertain),
                MTLStorageMode::Shared
            );
        }
    }
}

#[test]
fn separate_memory_cpu_readback_stays_cpu_visible() {
    assert_ne!(
        buffer_resource_options(MemoryIntent::CpuReadback, Some(AddressSpace::Separate)),
        MTLResourceOptions::StorageModePrivate
    );
    assert_ne!(
        texture_storage_mode(MemoryIntent::CpuReadback, Some(AddressSpace::Separate)),
        MTLStorageMode::Private
    );
}

#[test]
fn uncertain_memory_topologies_choose_the_coherent_policy() {
    for address_space in [None, Some(AddressSpace::Mixed), Some(AddressSpace::Unknown)] {
        assert_eq!(
            buffer_resource_options(MemoryIntent::CpuReadback, address_space),
            MTLResourceOptions::StorageModeShared
        );
    }
}

#[test]
fn gpu_only_resources_remain_private_on_every_memory_topology() {
    assert_eq!(
        buffer_resource_options(MemoryIntent::GpuOnly, Some(AddressSpace::Unified)),
        MTLResourceOptions::StorageModePrivate
    );
    assert_eq!(
        buffer_resource_options(MemoryIntent::GpuOnly, Some(AddressSpace::Separate)),
        MTLResourceOptions::StorageModePrivate
    );
    for intent in [MemoryIntent::GpuOnly, MemoryIntent::TransientAttachment] {
        assert_eq!(
            texture_storage_mode(intent, Some(AddressSpace::Unified)),
            MTLStorageMode::Private
        );
        assert_eq!(
            texture_storage_mode(intent, Some(AddressSpace::Separate)),
            MTLStorageMode::Private
        );
    }
}
