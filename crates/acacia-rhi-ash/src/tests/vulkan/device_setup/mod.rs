use acacia_rhi::GRAPHICS_FEATURE_NAMES;

use super::*;
use crate::vulkan::features::{graphics_features, FeatureFacts};

fn queue_family(queue_flags: vk::QueueFlags, queue_count: u32) -> vk::QueueFamilyProperties {
    vk::QueueFamilyProperties {
        queue_flags,
        queue_count,
        ..Default::default()
    }
}

fn extension(name: &CStr) -> vk::ExtensionProperties {
    vk::ExtensionProperties::default()
        .extension_name(name)
        .expect("the Vulkan extension name fits the fixed-size field")
}

fn translated_features(
    selected: GraphicsFeatures,
    api_version: u32,
    extension_properties: &[vk::ExtensionProperties],
) -> GraphicsFeatures {
    let enabled = enabled_features(selected, api_version, vk::PhysicalDeviceFeatures::default());
    graphics_features(&FeatureFacts {
        api_version,
        features: enabled.core,
        storage16_features: enabled.storage16,
        multiview_features: enabled.multiview,
        vulkan12_features: enabled.vulkan12,
        limits: vk::PhysicalDeviceLimits::default(),
        extension_properties,
        float32_filterable: false,
        texture_format_16bit_norm: false,
    })
}

#[test]
fn first_combined_graphics_compute_family_wins() {
    let families = [
        queue_family(vk::QueueFlags::COMPUTE, 1),
        queue_family(vk::QueueFlags::GRAPHICS, 1),
        queue_family(vk::QueueFlags::GRAPHICS | vk::QueueFlags::COMPUTE, 2),
        queue_family(vk::QueueFlags::GRAPHICS | vk::QueueFlags::COMPUTE, 1),
    ];

    assert_eq!(select_queue_family(&families), Ok(2));
}

#[test]
fn empty_combined_family_is_skipped() {
    let families = [
        queue_family(vk::QueueFlags::GRAPHICS | vk::QueueFlags::COMPUTE, 0),
        queue_family(vk::QueueFlags::GRAPHICS | vk::QueueFlags::COMPUTE, 1),
    ];

    assert_eq!(select_queue_family(&families), Ok(1));
}

#[test]
fn missing_combined_family_is_an_error() {
    let families = [
        queue_family(vk::QueueFlags::COMPUTE, 1),
        queue_family(vk::QueueFlags::GRAPHICS, 1),
    ];

    assert_eq!(
        select_queue_family(&families),
        Err(VulkanError::new(
            "NO_GRAPHICS_COMPUTE_QUEUE_FAMILY",
            "Vulkan device exposes no queue family supporting both graphics and compute",
        ))
    );
}

#[test]
fn empty_selection_uses_default_multiview_structure_for_vulkan11() {
    let enabled = enabled_features(
        GraphicsFeatures::empty(),
        vk::API_VERSION_1_1,
        vk::PhysicalDeviceFeatures::default(),
    );
    let mapped_core = [
        enabled.core.draw_indirect_first_instance,
        enabled.core.multi_draw_indirect,
        enabled.core.shader_sampled_image_array_dynamic_indexing,
        enabled.core.shader_uniform_buffer_array_dynamic_indexing,
        enabled.core.shader_storage_buffer_array_dynamic_indexing,
        enabled.core.shader_storage_image_array_dynamic_indexing,
        enabled.core.texture_compression_bc,
        enabled.core.texture_compression_etc2,
        enabled.core.texture_compression_astc_ldr,
        enabled.core.image_cube_array,
        enabled.core.dual_src_blend,
        enabled.core.depth_clamp,
        enabled.core.sampler_anisotropy,
        enabled.core.independent_blend,
        enabled.core.depth_bias_clamp,
        enabled.core.sample_rate_shading,
        enabled.core.shader_storage_image_extended_formats,
        enabled.core.vertex_pipeline_stores_and_atomics,
        enabled.core.fragment_stores_and_atomics,
    ];

    assert_eq!(mapped_core, [vk::FALSE; 19]);
    assert_eq!(enabled.multiview.multiview, vk::FALSE);
    assert_eq!(enabled.storage16.storage_buffer16_bit_access, vk::FALSE);
    assert_eq!(enabled.dynamic_rendering.dynamic_rendering, vk::TRUE);
    assert_eq!(
        enabled
            .separate_depth_stencil_layouts
            .as_ref()
            .expect("Vulkan 1.1 uses the promoted extension feature structure")
            .separate_depth_stencil_layouts,
        vk::TRUE
    );
    assert!(enabled.vulkan12.is_none());
}

#[test]
fn vulkan11_omits_vulkan12_structure_for_selected_vulkan12_features() {
    let selected = GraphicsFeatures::PARTIALLY_BOUND_BINDING_ARRAY
        | GraphicsFeatures::SAMPLED_TEXTURE_STORAGE_BUFFER_NON_UNIFORM_INDEX
        | GraphicsFeatures::UNIFORM_BUFFER_STORAGE_TEXTURE_NON_UNIFORM_INDEX
        | GraphicsFeatures::SHADER_F16
        | GraphicsFeatures::MULTI_DRAW_INDIRECT_COUNT;

    let enabled = enabled_features(
        selected,
        vk::API_VERSION_1_1,
        vk::PhysicalDeviceFeatures::default(),
    );

    assert!(enabled.vulkan12.is_none());
    assert_eq!(enabled.storage16.storage_buffer16_bit_access, vk::TRUE);
}

#[test]
fn binding_array_features_enable_the_complete_native_feature_set() {
    let selected = GraphicsFeatures::TEXTURE_BINDING_ARRAY
        | GraphicsFeatures::BUFFER_BINDING_ARRAY
        | GraphicsFeatures::STORAGE_RESOURCE_BINDING_ARRAY
        | GraphicsFeatures::PARTIALLY_BOUND_BINDING_ARRAY
        | GraphicsFeatures::SAMPLED_TEXTURE_STORAGE_BUFFER_NON_UNIFORM_INDEX
        | GraphicsFeatures::UNIFORM_BUFFER_STORAGE_TEXTURE_NON_UNIFORM_INDEX;

    let enabled = enabled_features(
        selected,
        vk::API_VERSION_1_2,
        vk::PhysicalDeviceFeatures::default(),
    );
    let vulkan12 = enabled
        .vulkan12
        .expect("Vulkan 1.2 uses the Vulkan 1.2 feature structure");

    assert_eq!(
        enabled.core.shader_sampled_image_array_dynamic_indexing,
        vk::TRUE
    );
    assert_eq!(
        enabled.core.shader_uniform_buffer_array_dynamic_indexing,
        vk::TRUE
    );
    assert_eq!(
        enabled.core.shader_storage_buffer_array_dynamic_indexing,
        vk::TRUE
    );
    assert_eq!(
        enabled.core.shader_storage_image_array_dynamic_indexing,
        vk::TRUE
    );
    assert_eq!(
        vulkan12.shader_sampled_image_array_non_uniform_indexing,
        vk::TRUE
    );
    assert_eq!(
        vulkan12.shader_storage_buffer_array_non_uniform_indexing,
        vk::TRUE
    );
    assert_eq!(
        vulkan12.shader_uniform_buffer_array_non_uniform_indexing,
        vk::TRUE
    );
    assert_eq!(
        vulkan12.shader_storage_image_array_non_uniform_indexing,
        vk::TRUE
    );
    assert_eq!(vulkan12.runtime_descriptor_array, vk::TRUE);
    assert_eq!(vulkan12.descriptor_binding_partially_bound, vk::TRUE);
}

#[test]
fn depth_clip_control_tracks_the_core_depth_clamp_feature() {
    let disabled = enabled_features(
        GraphicsFeatures::empty(),
        vk::API_VERSION_1_1,
        vk::PhysicalDeviceFeatures::default(),
    );
    let enabled = enabled_features(
        GraphicsFeatures::DEPTH_CLIP_CONTROL,
        vk::API_VERSION_1_1,
        vk::PhysicalDeviceFeatures::default().depth_clamp(true),
    );

    assert_eq!(disabled.core.depth_clamp, vk::FALSE);
    assert_eq!(enabled.core.depth_clamp, vk::TRUE);
}

#[test]
fn device_extensions_follow_availability_features_and_api_version() {
    let available = [
        extension(ash::khr::swapchain::NAME),
        extension(ash::khr::draw_indirect_count::NAME),
    ];

    assert_eq!(
        device_extensions(
            GraphicsFeatures::empty(),
            vk::API_VERSION_1_1,
            &available,
            true,
        ),
        vec![ash::khr::swapchain::NAME]
    );
    let unavailable_swapchain =
        device_extensions(GraphicsFeatures::empty(), vk::API_VERSION_1_1, &[], true);
    assert!(unavailable_swapchain.is_empty());
    let swapchain_without_surface = device_extensions(
        GraphicsFeatures::empty(),
        vk::API_VERSION_1_1,
        &available,
        false,
    );
    assert!(swapchain_without_surface.is_empty());
    assert_eq!(
        device_extensions(
            GraphicsFeatures::MULTI_DRAW_INDIRECT_COUNT,
            vk::API_VERSION_1_1,
            &available,
            true,
        ),
        vec![
            ash::khr::swapchain::NAME,
            ash::khr::draw_indirect_count::NAME,
        ]
    );
    assert_eq!(
        device_extensions(
            GraphicsFeatures::MULTI_DRAW_INDIRECT_COUNT,
            vk::API_VERSION_1_2,
            &available,
            true,
        ),
        vec![ash::khr::swapchain::NAME]
    );
    assert_eq!(
        device_extensions(
            GraphicsFeatures::DEPTH_CLIP_CONTROL,
            vk::API_VERSION_1_1,
            &available,
            true,
        ),
        vec![ash::khr::swapchain::NAME]
    );
}

#[test]
#[cfg(unix)]
fn external_memory_fd_is_enabled_whenever_the_device_offers_it() {
    let available = [extension(ash::khr::external_memory_fd::NAME)];
    assert_eq!(
        device_extensions(
            GraphicsFeatures::empty(),
            vk::API_VERSION_1_1,
            &available,
            false,
        ),
        vec![ash::khr::external_memory_fd::NAME]
    );
    assert!(
        device_extensions(GraphicsFeatures::empty(), vk::API_VERSION_1_1, &[], false).is_empty()
    );
}

#[test]
fn mutable_swapchain_formats_require_vulkan12_and_extension_availability() {
    let available = [
        extension(ash::khr::swapchain::NAME),
        extension(ash::khr::swapchain_mutable_format::NAME),
    ];
    assert_eq!(
        device_extensions(
            GraphicsFeatures::empty(),
            vk::API_VERSION_1_2,
            &available,
            true,
        ),
        vec![
            ash::khr::swapchain::NAME,
            ash::khr::swapchain_mutable_format::NAME,
        ]
    );
    assert_eq!(
        device_extensions(
            GraphicsFeatures::empty(),
            vk::API_VERSION_1_1,
            &available,
            true,
        ),
        vec![ash::khr::swapchain::NAME]
    );
}

#[test]
fn dynamic_rendering_extensions_follow_the_effective_api_version() {
    let vulkan11 = [
        extension(ash::khr::create_renderpass2::NAME),
        extension(ash::khr::depth_stencil_resolve::NAME),
        extension(ash::khr::dynamic_rendering::NAME),
        extension(ash::khr::separate_depth_stencil_layouts::NAME),
    ];
    let vulkan12 = [extension(ash::khr::dynamic_rendering::NAME)];

    assert_eq!(
        device_extensions(
            GraphicsFeatures::empty(),
            vk::API_VERSION_1_1,
            &vulkan11,
            false,
        ),
        vec![
            ash::khr::create_renderpass2::NAME,
            ash::khr::depth_stencil_resolve::NAME,
            ash::khr::dynamic_rendering::NAME,
            ash::khr::separate_depth_stencil_layouts::NAME,
        ]
    );
    assert_eq!(
        device_extensions(
            GraphicsFeatures::empty(),
            vk::API_VERSION_1_2,
            &vulkan12,
            false,
        ),
        vec![ash::khr::dynamic_rendering::NAME]
    );
    assert!(
        device_extensions(GraphicsFeatures::empty(), vk::API_VERSION_1_3, &[], false,).is_empty()
    );
}

#[test]
fn enabled_features_round_trip_through_advertised_feature_translation() {
    let deliberately_absent = GraphicsFeatures::TIMESTAMP_QUERY
        | GraphicsFeatures::TIMESTAMP_QUERY_INSIDE_ENCODERS
        | GraphicsFeatures::IMMEDIATE_DATA
        | GraphicsFeatures::FLOAT32_FILTERABLE
        | GraphicsFeatures::TEXTURE_FORMAT_16BIT_NORM
        | GraphicsFeatures::COMPARISON_SAMPLERS
        | GraphicsFeatures::TEXTURE_ADAPTER_SPECIFIC_FORMAT_FEATURES
        | GraphicsFeatures::ADDRESS_MODE_CLAMP_TO_ZERO
        | GraphicsFeatures::ADDRESS_MODE_CLAMP_TO_BORDER;
    let counted_multi_draw =
        GraphicsFeatures::MULTI_DRAW_INDIRECT | GraphicsFeatures::MULTI_DRAW_INDIRECT_COUNT;
    let draw_count = enabled_features(
        counted_multi_draw,
        vk::API_VERSION_1_2,
        vk::PhysicalDeviceFeatures::default(),
    )
    .vulkan12
    .expect("Vulkan 1.2 uses the Vulkan 1.2 feature structure");

    assert_eq!(draw_count.draw_indirect_count, vk::TRUE);
    assert_eq!(draw_count.separate_depth_stencil_layouts, vk::TRUE);

    for (selected, _) in GRAPHICS_FEATURE_NAMES {
        if deliberately_absent.contains(selected) {
            continue;
        }
        let (api_version, extension_properties) =
            if selected == GraphicsFeatures::MULTI_DRAW_INDIRECT_COUNT {
                (
                    vk::API_VERSION_1_1,
                    vec![extension(ash::khr::draw_indirect_count::NAME)],
                )
            } else if selected == GraphicsFeatures::DEPTH_CLIP_CONTROL {
                (vk::API_VERSION_1_1, Vec::new())
            } else {
                (vk::API_VERSION_1_2, Vec::new())
            };
        let native_selection = if selected == GraphicsFeatures::MULTI_DRAW_INDIRECT_COUNT {
            selected | GraphicsFeatures::MULTI_DRAW_INDIRECT
        } else {
            selected
        };
        let translated = translated_features(native_selection, api_version, &extension_properties);

        assert!(
            translated.contains(selected),
            "{selected:?} did not survive Vulkan feature translation"
        );
    }
}

#[test]
fn supported_untoggled_core_features_are_enabled_for_valid_native_operations() {
    let supported = vk::PhysicalDeviceFeatures::default()
        .sampler_anisotropy(true)
        .independent_blend(true)
        .depth_bias_clamp(true)
        .sample_rate_shading(true)
        .shader_storage_image_extended_formats(true)
        .vertex_pipeline_stores_and_atomics(true)
        .fragment_stores_and_atomics(true);
    let enabled = enabled_features(GraphicsFeatures::empty(), vk::API_VERSION_1_1, supported);

    assert_eq!(enabled.core.sampler_anisotropy, vk::TRUE);
    assert_eq!(enabled.core.independent_blend, vk::TRUE);
    assert_eq!(enabled.core.depth_bias_clamp, vk::TRUE);
    assert_eq!(enabled.core.sample_rate_shading, vk::TRUE);
    assert_eq!(enabled.core.shader_storage_image_extended_formats, vk::TRUE);
    assert_eq!(enabled.core.vertex_pipeline_stores_and_atomics, vk::TRUE);
    assert_eq!(enabled.core.fragment_stores_and_atomics, vk::TRUE);
}
