use std::ffi::CStr;

use acacia_rhi::GraphicsFeatures;
use ash::vk;

use super::{
    features::{
        dynamic_rendering_available, has_extension, separate_depth_stencil_layouts_available,
    },
    instance::VulkanError,
};

pub(super) fn select_queue_family(
    properties: &[vk::QueueFamilyProperties],
) -> Result<u32, VulkanError> {
    let required = vk::QueueFlags::GRAPHICS | vk::QueueFlags::COMPUTE;

    // The submit contract has no queue selector, so one combined family avoids
    // ownership transfers. Multiple queues need an RHI queue contract first.
    properties
        .iter()
        .enumerate()
        .find(|(_, family)| {
            // Vulkan guarantees transfer support for graphics- or compute-capable families.
            family.queue_count >= 1 && family.queue_flags.contains(required)
        })
        .and_then(|(index, _)| u32::try_from(index).ok())
        .ok_or_else(|| {
            VulkanError::new(
                "NO_GRAPHICS_COMPUTE_QUEUE_FAMILY",
                "Vulkan device exposes no queue family supporting both graphics and compute",
            )
        })
}

pub(super) struct EnabledFeatures<'a> {
    pub core: vk::PhysicalDeviceFeatures,
    pub dynamic_rendering: vk::PhysicalDeviceDynamicRenderingFeatures<'a>,
    pub separate_depth_stencil_layouts:
        Option<vk::PhysicalDeviceSeparateDepthStencilLayoutsFeatures<'a>>,
    pub storage16: vk::PhysicalDevice16BitStorageFeatures<'a>,
    pub multiview: vk::PhysicalDeviceMultiviewFeatures<'a>,
    pub vulkan12: Option<vk::PhysicalDeviceVulkan12Features<'a>>,
}

pub(super) fn enabled_features(
    selected: GraphicsFeatures,
    api_version: u32,
    supported_core: vk::PhysicalDeviceFeatures,
) -> EnabledFeatures<'static> {
    let texture_binding_array = selected.intersects(
        GraphicsFeatures::TEXTURE_BINDING_ARRAY
            | GraphicsFeatures::SAMPLED_TEXTURE_STORAGE_BUFFER_NON_UNIFORM_INDEX,
    );
    let uniform_buffer_binding_array = selected.intersects(
        GraphicsFeatures::BUFFER_BINDING_ARRAY
            | GraphicsFeatures::UNIFORM_BUFFER_STORAGE_TEXTURE_NON_UNIFORM_INDEX,
    );
    let storage_buffer_binding_array = selected.intersects(
        GraphicsFeatures::STORAGE_RESOURCE_BINDING_ARRAY
            | GraphicsFeatures::SAMPLED_TEXTURE_STORAGE_BUFFER_NON_UNIFORM_INDEX,
    );
    let storage_image_binding_array = selected.intersects(
        GraphicsFeatures::STORAGE_RESOURCE_BINDING_ARRAY
            | GraphicsFeatures::UNIFORM_BUFFER_STORAGE_TEXTURE_NON_UNIFORM_INDEX,
    );
    let runtime_descriptor_array = texture_binding_array
        || uniform_buffer_binding_array
        || storage_buffer_binding_array
        || storage_image_binding_array
        || selected.contains(GraphicsFeatures::PARTIALLY_BOUND_BINDING_ARRAY);
    let sampled_storage_non_uniform =
        selected.contains(GraphicsFeatures::SAMPLED_TEXTURE_STORAGE_BUFFER_NON_UNIFORM_INDEX);
    let uniform_storage_non_uniform =
        selected.contains(GraphicsFeatures::UNIFORM_BUFFER_STORAGE_TEXTURE_NON_UNIFORM_INDEX);

    let core = vk::PhysicalDeviceFeatures::default()
        .draw_indirect_first_instance(selected.contains(GraphicsFeatures::INDIRECT_FIRST_INSTANCE))
        .multi_draw_indirect(selected.contains(GraphicsFeatures::MULTI_DRAW_INDIRECT))
        .shader_sampled_image_array_dynamic_indexing(texture_binding_array)
        .shader_uniform_buffer_array_dynamic_indexing(uniform_buffer_binding_array)
        .shader_storage_buffer_array_dynamic_indexing(storage_buffer_binding_array)
        .shader_storage_image_array_dynamic_indexing(storage_image_binding_array)
        .texture_compression_bc(selected.contains(GraphicsFeatures::TEXTURE_COMPRESSION_BC))
        .texture_compression_etc2(selected.contains(GraphicsFeatures::TEXTURE_COMPRESSION_ETC2))
        .texture_compression_astc_ldr(selected.contains(GraphicsFeatures::TEXTURE_COMPRESSION_ASTC))
        .image_cube_array(selected.contains(GraphicsFeatures::CUBE_ARRAY_TEXTURES))
        .dual_src_blend(selected.contains(GraphicsFeatures::DUAL_SOURCE_BLENDING))
        .depth_clamp(selected.contains(GraphicsFeatures::DEPTH_CLIP_CONTROL))
        .sampler_anisotropy(supported_core.sampler_anisotropy != vk::FALSE)
        .independent_blend(supported_core.independent_blend != vk::FALSE)
        .depth_bias_clamp(supported_core.depth_bias_clamp != vk::FALSE)
        .sample_rate_shading(supported_core.sample_rate_shading != vk::FALSE)
        .shader_storage_image_extended_formats(
            supported_core.shader_storage_image_extended_formats != vk::FALSE,
        )
        .vertex_pipeline_stores_and_atomics(
            supported_core.vertex_pipeline_stores_and_atomics != vk::FALSE,
        )
        .fragment_stores_and_atomics(supported_core.fragment_stores_and_atomics != vk::FALSE);
    let multiview = vk::PhysicalDeviceMultiviewFeatures::default()
        .multiview(selected.contains(GraphicsFeatures::MULTIVIEW));
    let storage16_enabled = selected.contains(GraphicsFeatures::SHADER_F16);
    let storage16 = vk::PhysicalDevice16BitStorageFeatures::default()
        .storage_buffer16_bit_access(storage16_enabled)
        .uniform_and_storage_buffer16_bit_access(storage16_enabled);
    let dynamic_rendering =
        vk::PhysicalDeviceDynamicRenderingFeatures::default().dynamic_rendering(true);
    let separate_depth_stencil_layouts = (api_version < vk::API_VERSION_1_2).then(|| {
        vk::PhysicalDeviceSeparateDepthStencilLayoutsFeatures::default()
            .separate_depth_stencil_layouts(true)
    });
    let vulkan12 = if api_version >= vk::API_VERSION_1_2 {
        Some(
            vk::PhysicalDeviceVulkan12Features::default()
                .runtime_descriptor_array(runtime_descriptor_array)
                .descriptor_binding_partially_bound(
                    selected.contains(GraphicsFeatures::PARTIALLY_BOUND_BINDING_ARRAY),
                )
                .shader_sampled_image_array_non_uniform_indexing(sampled_storage_non_uniform)
                .shader_storage_buffer_array_non_uniform_indexing(sampled_storage_non_uniform)
                .shader_uniform_buffer_array_non_uniform_indexing(uniform_storage_non_uniform)
                .shader_storage_image_array_non_uniform_indexing(uniform_storage_non_uniform)
                .shader_float16(selected.contains(GraphicsFeatures::SHADER_F16))
                .separate_depth_stencil_layouts(true)
                .draw_indirect_count(
                    selected.contains(GraphicsFeatures::MULTI_DRAW_INDIRECT_COUNT),
                ),
        )
    } else {
        None
    };
    // Both timestamp bits come from the timestamp_compute_and_graphics limit, not a feature.
    // IMMEDIATE_DATA uses core Vulkan push constants, which have no feature bit.
    // Below 1.2, MULTI_DRAW_INDIRECT_COUNT has no feature structure; its extension enables it.
    // FLOAT32_FILTERABLE and TEXTURE_FORMAT_16BIT_NORM are format-table facts.
    // COMPARISON_SAMPLERS and TEXTURE_ADAPTER_SPECIFIC_FORMAT_FEATURES are core behavior.
    // ADDRESS_MODE_CLAMP_TO_ZERO and ADDRESS_MODE_CLAMP_TO_BORDER are core behavior.
    // Native core bits with no RHI toggle are enabled whenever supported because otherwise-valid
    // resource and pipeline descriptors can require them.
    EnabledFeatures {
        core,
        dynamic_rendering,
        separate_depth_stencil_layouts,
        storage16,
        multiview,
        vulkan12,
    }
}

pub(super) fn device_extensions(
    selected: GraphicsFeatures,
    api_version: u32,
    available: &[vk::ExtensionProperties],
    surface_extension_enabled: bool,
) -> Vec<&'static CStr> {
    let mut extensions = Vec::new();

    // Its required surface instance extension must already be enabled, while checking both sides
    // still leaves headless-only devices working.
    if surface_extension_enabled && has_extension(available, ash::khr::swapchain::NAME) {
        extensions.push(ash::khr::swapchain::NAME);
        if api_version >= vk::API_VERSION_1_2
            && has_extension(available, ash::khr::swapchain_mutable_format::NAME)
        {
            extensions.push(ash::khr::swapchain_mutable_format::NAME);
        }
    }
    if selected.contains(GraphicsFeatures::MULTI_DRAW_INDIRECT_COUNT)
        && api_version < vk::API_VERSION_1_2
    {
        // The advertised 1.1 feature requires this extension, so a validated
        // selection is sufficient proof that it is available.
        extensions.push(ash::khr::draw_indirect_count::NAME);
    }
    if api_version < vk::API_VERSION_1_3 && dynamic_rendering_available(api_version, available) {
        if api_version < vk::API_VERSION_1_2 {
            extensions.push(ash::khr::create_renderpass2::NAME);
            extensions.push(ash::khr::depth_stencil_resolve::NAME);
        }
        extensions.push(ash::khr::dynamic_rendering::NAME);
    }
    if api_version < vk::API_VERSION_1_2
        && separate_depth_stencil_layouts_available(api_version, available)
    {
        extensions.push(ash::khr::separate_depth_stencil_layouts::NAME);
    }

    extensions
}

#[cfg(test)]
mod tests {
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
        let enabled =
            enabled_features(selected, api_version, vk::PhysicalDeviceFeatures::default());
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
            device_extensions(GraphicsFeatures::empty(), vk::API_VERSION_1_3, &[], false,)
                .is_empty()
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
            let translated =
                translated_features(native_selection, api_version, &extension_properties);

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
}
