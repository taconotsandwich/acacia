use std::ffi::CStr;

use acacia_rhi::GraphicsFeatures;
use ash::vk;

use super::{features::has_extension, instance::VulkanError};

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
    pub vulkan11: vk::PhysicalDeviceVulkan11Features<'a>,
    pub vulkan12: Option<vk::PhysicalDeviceVulkan12Features<'a>>,
    pub depth_clip_control: Option<vk::PhysicalDeviceDepthClipControlFeaturesEXT<'a>>,
}

pub(super) fn enabled_features(
    selected: GraphicsFeatures,
    api_version: u32,
    sampler_anisotropy: bool,
) -> EnabledFeatures<'static> {
    let storage_resource_binding_array =
        selected.contains(GraphicsFeatures::STORAGE_RESOURCE_BINDING_ARRAY);
    let sampled_storage_non_uniform =
        selected.contains(GraphicsFeatures::SAMPLED_TEXTURE_STORAGE_BUFFER_NON_UNIFORM_INDEX);
    let uniform_storage_non_uniform =
        selected.contains(GraphicsFeatures::UNIFORM_BUFFER_STORAGE_TEXTURE_NON_UNIFORM_INDEX);

    let core = vk::PhysicalDeviceFeatures::default()
        .draw_indirect_first_instance(selected.contains(GraphicsFeatures::INDIRECT_FIRST_INSTANCE))
        .multi_draw_indirect(selected.contains(GraphicsFeatures::MULTI_DRAW_INDIRECT))
        .shader_sampled_image_array_dynamic_indexing(
            selected.contains(GraphicsFeatures::TEXTURE_BINDING_ARRAY),
        )
        .shader_uniform_buffer_array_dynamic_indexing(
            selected.contains(GraphicsFeatures::BUFFER_BINDING_ARRAY),
        )
        .shader_storage_buffer_array_dynamic_indexing(storage_resource_binding_array)
        .shader_storage_image_array_dynamic_indexing(storage_resource_binding_array)
        .texture_compression_bc(selected.contains(GraphicsFeatures::TEXTURE_COMPRESSION_BC))
        .texture_compression_etc2(selected.contains(GraphicsFeatures::TEXTURE_COMPRESSION_ETC2))
        .texture_compression_astc_ldr(selected.contains(GraphicsFeatures::TEXTURE_COMPRESSION_ASTC))
        .image_cube_array(selected.contains(GraphicsFeatures::CUBE_ARRAY_TEXTURES))
        .dual_src_blend(selected.contains(GraphicsFeatures::DUAL_SOURCE_BLENDING))
        .sampler_anisotropy(sampler_anisotropy);
    let vulkan11 = vk::PhysicalDeviceVulkan11Features::default()
        .multiview(selected.contains(GraphicsFeatures::MULTIVIEW));
    let vulkan12 = if api_version >= vk::API_VERSION_1_2 {
        Some(
            vk::PhysicalDeviceVulkan12Features::default()
                .descriptor_binding_partially_bound(
                    selected.contains(GraphicsFeatures::PARTIALLY_BOUND_BINDING_ARRAY),
                )
                .shader_sampled_image_array_non_uniform_indexing(sampled_storage_non_uniform)
                .shader_storage_buffer_array_non_uniform_indexing(sampled_storage_non_uniform)
                .shader_uniform_buffer_array_non_uniform_indexing(uniform_storage_non_uniform)
                .shader_storage_image_array_non_uniform_indexing(uniform_storage_non_uniform)
                .shader_float16(selected.contains(GraphicsFeatures::SHADER_F16))
                .draw_indirect_count(
                    selected.contains(GraphicsFeatures::MULTI_DRAW_INDIRECT_COUNT),
                ),
        )
    } else {
        None
    };
    let depth_clip_control = selected
        .contains(GraphicsFeatures::DEPTH_CLIP_CONTROL)
        .then_some(
            vk::PhysicalDeviceDepthClipControlFeaturesEXT::default().depth_clip_control(true),
        );

    // Both timestamp bits come from the timestamp_compute_and_graphics limit, not a feature.
    // IMMEDIATE_DATA uses core Vulkan push constants, which have no feature bit.
    // Below 1.2, MULTI_DRAW_INDIRECT_COUNT has no feature structure; its extension enables it.
    // FLOAT32_FILTERABLE and TEXTURE_FORMAT_16BIT_NORM are format-table facts.
    // COMPARISON_SAMPLERS and TEXTURE_ADAPTER_SPECIFIC_FORMAT_FEATURES are core behavior.
    // ADDRESS_MODE_CLAMP_TO_ZERO and ADDRESS_MODE_CLAMP_TO_BORDER are core behavior.
    // Sampler anisotropy is enabled whenever native support exists because a valid sampler
    // descriptor may request it without selecting a separate RHI feature.
    EnabledFeatures {
        core,
        vulkan11,
        vulkan12,
        depth_clip_control,
    }
}

pub(super) fn device_extensions(
    selected: GraphicsFeatures,
    api_version: u32,
    available: &[vk::ExtensionProperties],
) -> Vec<&'static CStr> {
    let mut extensions = Vec::new();

    // Presentation lands in a later commit, but Vulkan cannot add a device
    // extension after vkCreateDevice, so the decision has to be taken here.
    // Enabling it opportunistically costs nothing on a device that has it and
    // leaves headless-only devices working.
    if has_extension(available, ash::khr::swapchain::NAME) {
        extensions.push(ash::khr::swapchain::NAME);
    }
    if selected.contains(GraphicsFeatures::MULTI_DRAW_INDIRECT_COUNT)
        && api_version < vk::API_VERSION_1_2
        && has_extension(available, ash::khr::draw_indirect_count::NAME)
    {
        extensions.push(ash::khr::draw_indirect_count::NAME);
    }
    if selected.contains(GraphicsFeatures::DEPTH_CLIP_CONTROL)
        && has_extension(available, ash::ext::depth_clip_control::NAME)
    {
        extensions.push(ash::ext::depth_clip_control::NAME);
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
        let enabled = enabled_features(selected, api_version, false);
        graphics_features(&FeatureFacts {
            api_version,
            features: enabled.core,
            vulkan11_features: enabled.vulkan11,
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
    fn empty_selection_uses_default_feature_structures_for_vulkan11() {
        let enabled = enabled_features(GraphicsFeatures::empty(), vk::API_VERSION_1_1, false);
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
        ];

        assert_eq!(mapped_core, [vk::FALSE; 11]);
        assert_eq!(enabled.vulkan11.multiview, vk::FALSE);
        assert!(enabled.vulkan12.is_none());
        assert!(enabled.depth_clip_control.is_none());
    }

    #[test]
    fn vulkan11_omits_vulkan12_structure_for_selected_vulkan12_features() {
        let selected = GraphicsFeatures::PARTIALLY_BOUND_BINDING_ARRAY
            | GraphicsFeatures::SAMPLED_TEXTURE_STORAGE_BUFFER_NON_UNIFORM_INDEX
            | GraphicsFeatures::UNIFORM_BUFFER_STORAGE_TEXTURE_NON_UNIFORM_INDEX
            | GraphicsFeatures::SHADER_F16
            | GraphicsFeatures::MULTI_DRAW_INDIRECT_COUNT;

        let enabled = enabled_features(selected, vk::API_VERSION_1_1, false);

        assert!(enabled.vulkan12.is_none());
    }

    #[test]
    fn paired_resource_binding_features_enable_both_vulkan_fields() {
        let selected = GraphicsFeatures::STORAGE_RESOURCE_BINDING_ARRAY
            | GraphicsFeatures::SAMPLED_TEXTURE_STORAGE_BUFFER_NON_UNIFORM_INDEX
            | GraphicsFeatures::UNIFORM_BUFFER_STORAGE_TEXTURE_NON_UNIFORM_INDEX;

        let enabled = enabled_features(selected, vk::API_VERSION_1_2, false);
        let vulkan12 = enabled
            .vulkan12
            .expect("Vulkan 1.2 uses the Vulkan 1.2 feature structure");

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
    }

    #[test]
    fn depth_clip_control_structure_tracks_selected_feature() {
        let disabled = enabled_features(GraphicsFeatures::empty(), vk::API_VERSION_1_1, false);
        let enabled = enabled_features(
            GraphicsFeatures::DEPTH_CLIP_CONTROL,
            vk::API_VERSION_1_1,
            false,
        );

        assert!(disabled.depth_clip_control.is_none());
        assert_eq!(
            enabled
                .depth_clip_control
                .expect("the selected extension feature has a feature structure")
                .depth_clip_control,
            vk::TRUE
        );
    }

    #[test]
    fn device_extensions_follow_availability_features_and_api_version() {
        let available = [
            extension(ash::khr::swapchain::NAME),
            extension(ash::khr::draw_indirect_count::NAME),
            extension(ash::ext::depth_clip_control::NAME),
        ];

        assert_eq!(
            device_extensions(GraphicsFeatures::empty(), vk::API_VERSION_1_1, &available),
            vec![ash::khr::swapchain::NAME]
        );
        assert!(device_extensions(GraphicsFeatures::empty(), vk::API_VERSION_1_1, &[]).is_empty());
        assert_eq!(
            device_extensions(
                GraphicsFeatures::MULTI_DRAW_INDIRECT_COUNT,
                vk::API_VERSION_1_1,
                &available,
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
            ),
            vec![ash::khr::swapchain::NAME]
        );
        assert_eq!(
            device_extensions(
                GraphicsFeatures::DEPTH_CLIP_CONTROL,
                vk::API_VERSION_1_1,
                &available,
            ),
            vec![
                ash::khr::swapchain::NAME,
                ash::ext::depth_clip_control::NAME,
            ]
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
        let draw_count = enabled_features(
            GraphicsFeatures::MULTI_DRAW_INDIRECT_COUNT,
            vk::API_VERSION_1_2,
            false,
        )
        .vulkan12
        .expect("Vulkan 1.2 uses the Vulkan 1.2 feature structure");

        assert_eq!(draw_count.draw_indirect_count, vk::TRUE);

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
                    (
                        vk::API_VERSION_1_1,
                        vec![extension(ash::ext::depth_clip_control::NAME)],
                    )
                } else {
                    (vk::API_VERSION_1_2, Vec::new())
                };
            let translated = translated_features(selected, api_version, &extension_properties);

            assert!(
                translated.contains(selected),
                "{selected:?} did not survive Vulkan feature translation"
            );
        }
    }

    #[test]
    fn sampler_anisotropy_is_enabled_for_resource_creation_when_supported() {
        let enabled = enabled_features(GraphicsFeatures::empty(), vk::API_VERSION_1_1, true);

        assert_eq!(enabled.core.sampler_anisotropy, vk::TRUE);
    }
}
