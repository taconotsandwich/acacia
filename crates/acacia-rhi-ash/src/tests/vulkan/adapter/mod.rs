use super::*;

use crate::vulkan::memory_fixtures::{discrete_with_256_mib_bar, llvmpipe, unified_memory, whole_vram_mapped};
use acacia_rhi::{
    AstcBlock, AstcChannel, GraphicsLimits, TextureFormat, TextureFormatCapabilities, TextureFormatFeatures,
    TextureUsages,
};

fn memory_properties(
    heaps: &[(u64, vk::MemoryHeapFlags)],
    types: &[(vk::MemoryPropertyFlags, u32)],
) -> vk::PhysicalDeviceMemoryProperties {
    let mut properties = vk::PhysicalDeviceMemoryProperties {
        memory_heap_count: u32::try_from(heaps.len()).expect("the fixture heap count fits"),
        memory_type_count: u32::try_from(types.len()).expect("the fixture type count fits"),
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

const DEVICE_LOCAL_HEAP: vk::MemoryHeapFlags = vk::MemoryHeapFlags::DEVICE_LOCAL;
const HOST_HEAP: vk::MemoryHeapFlags = vk::MemoryHeapFlags::empty();

#[test]
fn every_physical_device_type_maps_to_a_distinct_device_class() {
    assert_eq!(
        device_class(vk::PhysicalDeviceType::INTEGRATED_GPU),
        DeviceClass::Integrated
    );
    assert_eq!(
        device_class(vk::PhysicalDeviceType::DISCRETE_GPU),
        DeviceClass::Discrete
    );
    assert_eq!(device_class(vk::PhysicalDeviceType::VIRTUAL_GPU), DeviceClass::Virtual);
    assert_eq!(device_class(vk::PhysicalDeviceType::CPU), DeviceClass::Software);
    assert_eq!(device_class(vk::PhysicalDeviceType::OTHER), DeviceClass::Other);
    assert_eq!(
        device_class(vk::PhysicalDeviceType::from_raw(4_242)),
        DeviceClass::Unknown
    );
}

#[test]
fn vulkan_never_reports_an_external_adapter_so_power_class_covers_the_rest() {
    assert_eq!(power_class(DeviceClass::Integrated), PowerClass::Efficiency);
    assert_eq!(power_class(DeviceClass::Discrete), PowerClass::Performance);
    assert_eq!(power_class(DeviceClass::Software), PowerClass::Unknown);
    assert_eq!(power_class(DeviceClass::Virtual), PowerClass::Unknown);
    assert_eq!(power_class(DeviceClass::Other), PowerClass::Balanced);
    assert_eq!(power_class(DeviceClass::Unknown), PowerClass::Balanced);
}

#[test]
fn a_device_local_heap_reachable_from_the_host_is_a_unified_address_space() {
    let properties = memory_properties(
        &[(8 << 30, DEVICE_LOCAL_HEAP)],
        &[
            (vk::MemoryPropertyFlags::DEVICE_LOCAL, 0),
            (
                vk::MemoryPropertyFlags::DEVICE_LOCAL
                    | vk::MemoryPropertyFlags::HOST_VISIBLE
                    | vk::MemoryPropertyFlags::HOST_COHERENT,
                0,
            ),
        ],
    );

    assert_eq!(
        address_space(DeviceClass::Integrated, &properties),
        AddressSpace::Unified
    );
}

#[test]
fn a_device_local_heap_with_no_host_visible_type_is_a_separate_address_space() {
    let properties = memory_properties(
        &[(8 << 30, DEVICE_LOCAL_HEAP), (16 << 30, HOST_HEAP)],
        &[
            (vk::MemoryPropertyFlags::DEVICE_LOCAL, 0),
            (
                vk::MemoryPropertyFlags::HOST_VISIBLE | vk::MemoryPropertyFlags::HOST_COHERENT,
                1,
            ),
        ],
    );

    assert_eq!(
        address_space(DeviceClass::Integrated, &properties),
        AddressSpace::Separate
    );
}

#[test]
fn one_host_reachable_device_local_heap_among_several_is_a_mixed_address_space() {
    let properties = memory_properties(
        &[(8 << 30, DEVICE_LOCAL_HEAP), (256 << 20, DEVICE_LOCAL_HEAP)],
        &[
            (vk::MemoryPropertyFlags::DEVICE_LOCAL, 0),
            (
                vk::MemoryPropertyFlags::DEVICE_LOCAL | vk::MemoryPropertyFlags::HOST_VISIBLE,
                1,
            ),
        ],
    );

    assert_eq!(address_space(DeviceClass::Integrated, &properties), AddressSpace::Mixed);
}

#[test]
fn an_adapter_with_no_device_local_heap_has_an_unknown_address_space() {
    let properties = memory_properties(&[(16 << 30, HOST_HEAP)], &[(vk::MemoryPropertyFlags::HOST_VISIBLE, 0)]);

    assert_eq!(
        address_space(DeviceClass::Integrated, &properties),
        AddressSpace::Unknown
    );
}

#[test]
fn discrete_vram_is_a_separate_address_space_even_when_the_host_can_map_all_of_it() {
    for fixture in [whole_vram_mapped(), discrete_with_256_mib_bar()] {
        assert_eq!(
            address_space(device_class(fixture.device_type), &fixture.properties),
            AddressSpace::Separate
        );
    }
}

#[test]
fn integrated_and_cpu_adapters_whose_local_memory_the_host_maps_are_unified() {
    for fixture in [unified_memory(), llvmpipe()] {
        assert_eq!(
            address_space(device_class(fixture.device_type), &fixture.properties),
            AddressSpace::Unified
        );
    }
}

#[test]
fn heaps_report_which_memory_the_host_can_map() {
    let heaps = memory_heaps(&whole_vram_mapped().properties, None);
    assert_eq!(
        heaps[0].properties,
        MemoryPropertyFlags::HOST_VISIBLE | MemoryPropertyFlags::HOST_COHERENT | MemoryPropertyFlags::HOST_CACHED
    );
    assert_eq!(
        heaps[1].properties,
        MemoryPropertyFlags::DEVICE_LOCAL | MemoryPropertyFlags::HOST_VISIBLE | MemoryPropertyFlags::HOST_COHERENT
    );
    let heaps = memory_heaps(&discrete_with_256_mib_bar().properties, None);
    assert_eq!(heaps[0].properties, MemoryPropertyFlags::DEVICE_LOCAL);
    assert!(
        heaps[2]
            .properties
            .contains(MemoryPropertyFlags::DEVICE_LOCAL | MemoryPropertyFlags::HOST_VISIBLE)
    );
}

#[test]
fn heap_properties_union_the_memory_types_that_point_at_the_heap() {
    let properties = memory_properties(
        &[(8 << 30, DEVICE_LOCAL_HEAP)],
        &[
            (vk::MemoryPropertyFlags::DEVICE_LOCAL, 0),
            (
                vk::MemoryPropertyFlags::HOST_VISIBLE | vk::MemoryPropertyFlags::HOST_CACHED,
                0,
            ),
            (vk::MemoryPropertyFlags::LAZILY_ALLOCATED, 0),
        ],
    );

    let heaps = memory_heaps(&properties, None);

    assert_eq!(heaps.len(), 1);
    assert_eq!(
        heaps[0].properties,
        MemoryPropertyFlags::DEVICE_LOCAL
            | MemoryPropertyFlags::HOST_VISIBLE
            | MemoryPropertyFlags::HOST_CACHED
            | MemoryPropertyFlags::LAZILY_ALLOCATED
    );
}

#[test]
fn heap_types_belonging_to_another_heap_do_not_leak_into_this_one() {
    let properties = memory_properties(
        &[(8 << 30, DEVICE_LOCAL_HEAP), (16 << 30, HOST_HEAP)],
        &[
            (vk::MemoryPropertyFlags::DEVICE_LOCAL, 0),
            (
                vk::MemoryPropertyFlags::HOST_VISIBLE | vk::MemoryPropertyFlags::HOST_COHERENT,
                1,
            ),
        ],
    );

    let heaps = memory_heaps(&properties, None);

    assert_eq!(heaps[0].properties, MemoryPropertyFlags::DEVICE_LOCAL);
    assert_eq!(
        heaps[1].properties,
        MemoryPropertyFlags::HOST_VISIBLE | MemoryPropertyFlags::HOST_COHERENT
    );
}

#[test]
fn without_the_budget_extension_the_heap_size_is_an_inferred_budget_and_usage_is_unavailable() {
    let properties = memory_properties(
        &[(8 << 30, DEVICE_LOCAL_HEAP)],
        &[(vk::MemoryPropertyFlags::DEVICE_LOCAL, 0)],
    );

    let heaps = memory_heaps(&properties, None);

    assert_eq!(heaps[0].index, 0);
    assert_eq!(heaps[0].budget_bytes, Fact::inferred(8 << 30));
    assert_eq!(heaps[0].used_bytes, Fact::unavailable());
}

#[test]
fn the_budget_extension_reports_both_figures_as_estimates() {
    let properties = memory_properties(
        &[(8 << 30, DEVICE_LOCAL_HEAP)],
        &[(vk::MemoryPropertyFlags::DEVICE_LOCAL, 0)],
    );
    let mut heap_budget = [0u64; vk::MAX_MEMORY_HEAPS];
    heap_budget[0] = 7 << 30;
    let mut heap_usage = [0u64; vk::MAX_MEMORY_HEAPS];
    heap_usage[0] = 1 << 30;
    let budget = vk::PhysicalDeviceMemoryBudgetPropertiesEXT {
        heap_budget,
        heap_usage,
        ..Default::default()
    };

    let heaps = memory_heaps(&properties, Some(&budget));

    assert_eq!(heaps[0].budget_bytes, Fact::estimated(7 << 30));
    assert_eq!(heaps[0].used_bytes, Fact::estimated(1 << 30));
}

#[test]
fn graphics_and_compute_families_carry_the_implicit_transfer_capability() {
    let families = [
        vk::QueueFamilyProperties {
            queue_flags: vk::QueueFlags::GRAPHICS | vk::QueueFlags::COMPUTE,
            queue_count: 1,
            ..Default::default()
        },
        vk::QueueFamilyProperties {
            queue_flags: vk::QueueFlags::COMPUTE,
            queue_count: 4,
            ..Default::default()
        },
        vk::QueueFamilyProperties {
            queue_flags: vk::QueueFlags::TRANSFER,
            queue_count: 2,
            ..Default::default()
        },
    ];

    let queues = queue_infos(&families);

    assert_eq!(queues[0].family_index, 0);
    assert_eq!(
        queues[0].capabilities,
        QueueCapabilities::GRAPHICS | QueueCapabilities::COMPUTE | QueueCapabilities::TRANSFER
    );
    assert_eq!(queues[1].family_index, 1);
    assert_eq!(queues[1].queue_count, 4);
    assert_eq!(
        queues[1].capabilities,
        QueueCapabilities::COMPUTE | QueueCapabilities::TRANSFER
    );
    assert_eq!(queues[2].capabilities, QueueCapabilities::TRANSFER);
}

#[test]
fn presentation_is_never_advertised_without_a_surface_to_test_it_against() {
    let families = [vk::QueueFamilyProperties {
        queue_flags: vk::QueueFlags::GRAPHICS,
        queue_count: 1,
        ..Default::default()
    }];

    let queues = queue_infos(&families);

    assert!(!queues[0].capabilities.contains(QueueCapabilities::PRESENT));
}

#[test]
fn a_vulkan11_device_describes_its_driver_from_the_version_numbers() {
    let described = driver_description(0x0002_0100, vk::API_VERSION_1_1, None);

    assert_eq!(described, "Vulkan driver 0x00020100, API 1.1.0");
}

#[test]
fn a_named_driver_replaces_the_version_fallback() {
    let properties = vk::PhysicalDeviceDriverProperties::default()
        .driver_name(c"Mesa")
        .expect("the fixture driver name fits")
        .driver_info(c"25.0.0")
        .expect("the fixture driver info fits");

    let described = driver_description(0x0002_0100, vk::API_VERSION_1_2, Some(&properties));

    assert_eq!(described, "Mesa: 25.0.0");
}

#[test]
fn an_empty_driver_name_falls_back_to_the_version_numbers() {
    let properties = vk::PhysicalDeviceDriverProperties::default();

    let described = driver_description(1, vk::API_VERSION_1_2, Some(&properties));

    assert_eq!(described, "Vulkan driver 0x00000001, API 1.2.0");
}

#[test]
fn subset_device_projection_keeps_only_enabled_feature_backed_capabilities() {
    let ordinary_format = TextureFormatCapabilities {
        format: TextureFormat::Rgba8Unorm,
        allowed_usages: TextureUsages::TEXTURE_BINDING | TextureUsages::STORAGE_BINDING,
        features: TextureFormatFeatures::FILTERABLE | TextureFormatFeatures::STORAGE_ATOMIC,
    };
    let compressed_format = |format| TextureFormatCapabilities {
        format,
        allowed_usages: TextureUsages::TEXTURE_BINDING,
        features: TextureFormatFeatures::COMPRESSED,
    };
    let supported = AdapterInfo {
        backend: BackendId::VULKAN,
        backend_adapter_index: 3,
        name: "Projection fixture".to_owned(),
        vendor_id: Some(1),
        device_id: Some(2),
        driver: Some("driver".to_owned()),
        physical_device_id: None,
        device_class: DeviceClass::Discrete,
        address_space: Fact::inferred(AddressSpace::Separate),
        power_class: Fact::inferred(PowerClass::Performance),
        removable: Fact::unavailable(),
        headless: Fact::unavailable(),
        queues: Vec::new(),
        memory_heaps: Vec::new(),
        capabilities: GraphicsCapabilities {
            features: GraphicsFeatures::MULTIVIEW
                | GraphicsFeatures::SHADER_F16
                | GraphicsFeatures::IMMEDIATE_DATA
                | GraphicsFeatures::FLOAT32_FILTERABLE
                | GraphicsFeatures::COMPARISON_SAMPLERS
                | GraphicsFeatures::TEXTURE_COMPRESSION_BC
                | GraphicsFeatures::TEXTURE_COMPRESSION_ETC2
                | GraphicsFeatures::TEXTURE_COMPRESSION_ASTC,
            limits: GraphicsLimits::default(),
            formats: vec![
                ordinary_format,
                compressed_format(TextureFormat::Bc1RgbaUnorm),
                compressed_format(TextureFormat::Etc2Rgb8Unorm),
                compressed_format(TextureFormat::Astc {
                    block: AstcBlock::B4x4,
                    channel: AstcChannel::Unorm,
                }),
            ],
            timestamp_period_picoseconds: Fact::exact(1_000),
        },
    };

    let projected = project_adapter_info(
        supported,
        GraphicsFeatures::MULTIVIEW | GraphicsFeatures::TEXTURE_COMPRESSION_BC,
    );

    assert_eq!(
        projected.capabilities.features,
        GraphicsFeatures::MULTIVIEW
            | GraphicsFeatures::TEXTURE_COMPRESSION_BC
            | GraphicsFeatures::IMMEDIATE_DATA
            | GraphicsFeatures::FLOAT32_FILTERABLE
            | GraphicsFeatures::COMPARISON_SAMPLERS
    );
    assert_eq!(projected.capabilities.formats.len(), 2);
    assert_eq!(projected.capabilities.formats[0], ordinary_format);
    assert!(
        projected
            .capabilities
            .formats
            .iter()
            .any(|capability| capability.format == TextureFormat::Bc1RgbaUnorm)
    );
    assert_eq!(projected.name, "Projection fixture");
    assert_eq!(projected.capabilities.timestamp_period_picoseconds, Fact::exact(1_000));
}

#[test]
fn a_live_adapter_names_its_physical_device_by_device_uuid() {
    let Some(live) = crate::vulkan::live_device::live_adapter() else {
        return;
    };
    let Some(PhysicalDeviceId::Uuid(uuid)) = live.adapter.physical_device_id else {
        panic!("a Vulkan adapter must carry its device UUID");
    };
    // The UUID stays zeroed when the ID properties are left out of the query.
    assert_ne!(uuid, [0; 16]);
}

#[test]
fn a_live_adapter_never_advertises_multisample_resolve_on_integer_color_formats() {
    use acacia_rhi::{TextureAspect, TextureSampleClass};

    for live in crate::vulkan::live_device::live_adapters() {
        for cap in &live.adapter.capabilities.formats {
            let is_integer_color = !cap.format.is_depth_stencil()
                && matches!(
                    cap.format.sample_class(TextureAspect::All),
                    Some(TextureSampleClass::Uint | TextureSampleClass::Sint)
                );
            if is_integer_color {
                assert!(
                    !cap.features.contains(TextureFormatFeatures::MULTISAMPLE_RESOLVE),
                    "{}: integer format {:?} must not advertise MULTISAMPLE_RESOLVE",
                    live.adapter.name,
                    cap.format
                );
            }
        }
    }
}
