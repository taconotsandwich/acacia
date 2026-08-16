use std::ffi::CStr;

use acacia_rhi::GraphicsFeatures;
use ash::vk;

/// Everything gathered from one physical device that decides a feature bit.
pub(crate) struct FeatureFacts<'a> {
    pub api_version: u32,
    pub features: vk::PhysicalDeviceFeatures,
    pub storage16_features: vk::PhysicalDevice16BitStorageFeatures<'a>,
    pub multiview_features: vk::PhysicalDeviceMultiviewFeatures<'a>,
    pub vulkan12_features: Option<vk::PhysicalDeviceVulkan12Features<'a>>,
    pub limits: vk::PhysicalDeviceLimits,
    pub extension_properties: &'a [vk::ExtensionProperties],
    /// Comes from the same per-format probe that fills the format table, so the
    /// feature bit and the format entries cannot contradict each other.
    pub float32_filterable: bool,
    pub texture_format_16bit_norm: bool,
}

pub(crate) fn graphics_features(facts: &FeatureFacts<'_>) -> GraphicsFeatures {
    let FeatureFacts {
        api_version,
        features,
        storage16_features,
        multiview_features,
        vulkan12_features,
        limits,
        extension_properties,
        float32_filterable,
        texture_format_16bit_norm,
    } = *facts;

    let mut translated = GraphicsFeatures::COMPARISON_SAMPLERS
        | GraphicsFeatures::TEXTURE_ADAPTER_SPECIFIC_FORMAT_FEATURES
        | GraphicsFeatures::ADDRESS_MODE_CLAMP_TO_ZERO
        | GraphicsFeatures::ADDRESS_MODE_CLAMP_TO_BORDER;

    // Vulkan permits timestamp writes inside render passes, so both RHI promises move together.
    if features_enabled(limits.timestamp_compute_and_graphics) {
        translated |=
            GraphicsFeatures::TIMESTAMP_QUERY | GraphicsFeatures::TIMESTAMP_QUERY_INSIDE_ENCODERS;
    }
    if features_enabled(multiview_features.multiview) {
        translated |= GraphicsFeatures::MULTIVIEW;
    }
    if features_enabled(features.draw_indirect_first_instance) {
        translated |= GraphicsFeatures::INDIRECT_FIRST_INSTANCE;
    }
    if features_enabled(features.multi_draw_indirect) {
        translated |= GraphicsFeatures::MULTI_DRAW_INDIRECT;
    }
    let draw_indirect_count = if api_version >= vk::API_VERSION_1_2 {
        vulkan12_features.is_some_and(|features| features_enabled(features.draw_indirect_count))
    } else {
        has_extension(extension_properties, ash::khr::draw_indirect_count::NAME)
    };
    if draw_indirect_count && features_enabled(features.multi_draw_indirect) {
        translated |= GraphicsFeatures::MULTI_DRAW_INDIRECT_COUNT;
    }
    let runtime_descriptor_array = api_version >= vk::API_VERSION_1_2
        && vulkan12_features
            .is_some_and(|features| features_enabled(features.runtime_descriptor_array));
    let texture_binding_array = runtime_descriptor_array
        && features_enabled(features.shader_sampled_image_array_dynamic_indexing);
    let buffer_binding_array = runtime_descriptor_array
        && features_enabled(features.shader_uniform_buffer_array_dynamic_indexing);
    let storage_buffer_binding_array = runtime_descriptor_array
        && features_enabled(features.shader_storage_buffer_array_dynamic_indexing);
    let storage_image_binding_array = runtime_descriptor_array
        && features_enabled(features.shader_storage_image_array_dynamic_indexing);
    if texture_binding_array {
        translated |= GraphicsFeatures::TEXTURE_BINDING_ARRAY;
    }
    if buffer_binding_array {
        translated |= GraphicsFeatures::BUFFER_BINDING_ARRAY;
    }
    if storage_buffer_binding_array && storage_image_binding_array {
        translated |= GraphicsFeatures::STORAGE_RESOURCE_BINDING_ARRAY;
    }
    if features_enabled(features.depth_clamp) {
        translated |= GraphicsFeatures::DEPTH_CLIP_CONTROL;
    }
    if limits.max_push_constants_size > 0 {
        translated |= GraphicsFeatures::IMMEDIATE_DATA;
    }
    if features_enabled(features.texture_compression_bc) {
        translated |= GraphicsFeatures::TEXTURE_COMPRESSION_BC;
    }
    if features_enabled(features.texture_compression_etc2) {
        translated |= GraphicsFeatures::TEXTURE_COMPRESSION_ETC2;
    }
    if features_enabled(features.texture_compression_astc_ldr) {
        translated |= GraphicsFeatures::TEXTURE_COMPRESSION_ASTC;
    }
    if float32_filterable {
        translated |= GraphicsFeatures::FLOAT32_FILTERABLE;
    }
    if texture_format_16bit_norm {
        translated |= GraphicsFeatures::TEXTURE_FORMAT_16BIT_NORM;
    }
    if features_enabled(features.image_cube_array) {
        translated |= GraphicsFeatures::CUBE_ARRAY_TEXTURES;
    }
    if features_enabled(features.dual_src_blend) {
        translated |= GraphicsFeatures::DUAL_SOURCE_BLENDING;
    }

    if api_version >= vk::API_VERSION_1_2 {
        if let Some(vulkan12_features) = vulkan12_features {
            if runtime_descriptor_array
                && features_enabled(vulkan12_features.descriptor_binding_partially_bound)
            {
                translated |= GraphicsFeatures::PARTIALLY_BOUND_BINDING_ARRAY;
            }
            if texture_binding_array
                && storage_buffer_binding_array
                && features_enabled(
                    vulkan12_features.shader_sampled_image_array_non_uniform_indexing,
                )
                && features_enabled(
                    vulkan12_features.shader_storage_buffer_array_non_uniform_indexing,
                )
            {
                translated |= GraphicsFeatures::SAMPLED_TEXTURE_STORAGE_BUFFER_NON_UNIFORM_INDEX;
            }
            if buffer_binding_array
                && storage_image_binding_array
                && features_enabled(
                    vulkan12_features.shader_uniform_buffer_array_non_uniform_indexing,
                )
                && features_enabled(
                    vulkan12_features.shader_storage_image_array_non_uniform_indexing,
                )
            {
                translated |= GraphicsFeatures::UNIFORM_BUFFER_STORAGE_TEXTURE_NON_UNIFORM_INDEX;
            }
            if features_enabled(vulkan12_features.shader_float16)
                && features_enabled(storage16_features.storage_buffer16_bit_access)
                && features_enabled(storage16_features.uniform_and_storage_buffer16_bit_access)
            {
                translated |= GraphicsFeatures::SHADER_F16;
            }
        }
    }

    translated
}

fn features_enabled(value: vk::Bool32) -> bool {
    value != vk::FALSE
}

pub(super) fn has_extension(properties: &[vk::ExtensionProperties], name: &CStr) -> bool {
    properties.iter().any(
        |property| matches!(property.extension_name_as_c_str(), Ok(candidate) if candidate == name),
    )
}

pub(super) fn dynamic_rendering_available(
    api_version: u32,
    properties: &[vk::ExtensionProperties],
) -> bool {
    api_version >= vk::API_VERSION_1_3
        || (has_extension(properties, ash::khr::dynamic_rendering::NAME)
            && (api_version >= vk::API_VERSION_1_2
                || (has_extension(properties, ash::khr::create_renderpass2::NAME)
                    && has_extension(properties, ash::khr::depth_stencil_resolve::NAME))))
}

pub(super) fn separate_depth_stencil_layouts_available(
    api_version: u32,
    properties: &[vk::ExtensionProperties],
) -> bool {
    api_version >= vk::API_VERSION_1_2
        || (has_extension(properties, ash::khr::separate_depth_stencil_layouts::NAME)
            && has_extension(properties, ash::khr::create_renderpass2::NAME))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn extension(name: &CStr) -> vk::ExtensionProperties {
        vk::ExtensionProperties::default()
            .extension_name(name)
            .expect("the Vulkan extension name fits the fixed-size field")
    }

    #[test]
    fn dynamic_rendering_requires_its_pre_vulkan12_dependencies() {
        let complete = [
            extension(ash::khr::create_renderpass2::NAME),
            extension(ash::khr::depth_stencil_resolve::NAME),
            extension(ash::khr::dynamic_rendering::NAME),
        ];
        let dynamic_only = [extension(ash::khr::dynamic_rendering::NAME)];

        assert!(dynamic_rendering_available(vk::API_VERSION_1_1, &complete));
        assert!(!dynamic_rendering_available(
            vk::API_VERSION_1_1,
            &dynamic_only
        ));
        assert!(dynamic_rendering_available(
            vk::API_VERSION_1_2,
            &dynamic_only
        ));
        assert!(dynamic_rendering_available(vk::API_VERSION_1_3, &[]));
    }

    #[test]
    fn separate_depth_stencil_layouts_use_the_extension_before_vulkan12() {
        let complete = [
            extension(ash::khr::create_renderpass2::NAME),
            extension(ash::khr::separate_depth_stencil_layouts::NAME),
        ];
        let separate_only = [extension(ash::khr::separate_depth_stencil_layouts::NAME)];

        assert!(separate_depth_stencil_layouts_available(
            vk::API_VERSION_1_1,
            &complete
        ));
        assert!(!separate_depth_stencil_layouts_available(
            vk::API_VERSION_1_1,
            &separate_only
        ));
        assert!(separate_depth_stencil_layouts_available(
            vk::API_VERSION_1_2,
            &[]
        ));
    }

    /// A Vulkan 1.1 device that supports nothing optional; tests override only
    /// the facts they are about.
    fn baseline(extension_properties: &[vk::ExtensionProperties]) -> FeatureFacts<'_> {
        FeatureFacts {
            api_version: vk::API_VERSION_1_1,
            features: vk::PhysicalDeviceFeatures::default(),
            storage16_features: vk::PhysicalDevice16BitStorageFeatures::default(),
            multiview_features: vk::PhysicalDeviceMultiviewFeatures::default(),
            vulkan12_features: None,
            limits: vk::PhysicalDeviceLimits::default(),
            extension_properties,
            float32_filterable: false,
            texture_format_16bit_norm: false,
        }
    }

    #[test]
    fn core_and_extension_features_follow_gathered_vulkan_facts() {
        let features = vk::PhysicalDeviceFeatures::default()
            .draw_indirect_first_instance(true)
            .multi_draw_indirect(true)
            .shader_sampled_image_array_dynamic_indexing(true)
            .shader_uniform_buffer_array_dynamic_indexing(true)
            .shader_storage_buffer_array_dynamic_indexing(true)
            .shader_storage_image_array_dynamic_indexing(true)
            .texture_compression_bc(true)
            .texture_compression_etc2(true)
            .texture_compression_astc_ldr(true)
            .image_cube_array(true)
            .depth_clamp(true)
            .dual_src_blend(true);
        let multiview_features = vk::PhysicalDeviceMultiviewFeatures::default().multiview(true);
        let limits = vk::PhysicalDeviceLimits {
            timestamp_compute_and_graphics: vk::TRUE,
            max_push_constants_size: 128,
            ..Default::default()
        };
        let extension_properties = [extension(ash::khr::draw_indirect_count::NAME)];

        let translated = graphics_features(&FeatureFacts {
            features,
            multiview_features,
            limits,
            float32_filterable: true,
            texture_format_16bit_norm: true,
            ..baseline(&extension_properties)
        });
        let expected = GraphicsFeatures::TIMESTAMP_QUERY
            | GraphicsFeatures::TIMESTAMP_QUERY_INSIDE_ENCODERS
            | GraphicsFeatures::MULTIVIEW
            | GraphicsFeatures::INDIRECT_FIRST_INSTANCE
            | GraphicsFeatures::MULTI_DRAW_INDIRECT
            | GraphicsFeatures::MULTI_DRAW_INDIRECT_COUNT
            | GraphicsFeatures::DEPTH_CLIP_CONTROL
            | GraphicsFeatures::IMMEDIATE_DATA
            | GraphicsFeatures::TEXTURE_COMPRESSION_BC
            | GraphicsFeatures::TEXTURE_COMPRESSION_ETC2
            | GraphicsFeatures::TEXTURE_COMPRESSION_ASTC
            | GraphicsFeatures::FLOAT32_FILTERABLE
            | GraphicsFeatures::TEXTURE_FORMAT_16BIT_NORM
            | GraphicsFeatures::CUBE_ARRAY_TEXTURES
            | GraphicsFeatures::COMPARISON_SAMPLERS
            | GraphicsFeatures::TEXTURE_ADAPTER_SPECIFIC_FORMAT_FEATURES
            | GraphicsFeatures::ADDRESS_MODE_CLAMP_TO_ZERO
            | GraphicsFeatures::ADDRESS_MODE_CLAMP_TO_BORDER
            | GraphicsFeatures::DUAL_SOURCE_BLENDING;

        assert_eq!(translated, expected);
    }

    #[test]
    fn vulkan12_features_control_descriptor_indexing_and_float16_bits() {
        let vulkan12_features = vk::PhysicalDeviceVulkan12Features::default()
            .runtime_descriptor_array(true)
            .descriptor_binding_partially_bound(true)
            .shader_sampled_image_array_non_uniform_indexing(true)
            .shader_storage_buffer_array_non_uniform_indexing(true)
            .shader_uniform_buffer_array_non_uniform_indexing(true)
            .shader_storage_image_array_non_uniform_indexing(true)
            .shader_float16(true)
            .draw_indirect_count(true);

        let translated = graphics_features(&FeatureFacts {
            api_version: vk::API_VERSION_1_2,
            storage16_features: vk::PhysicalDevice16BitStorageFeatures::default()
                .storage_buffer16_bit_access(true)
                .uniform_and_storage_buffer16_bit_access(true),
            features: vk::PhysicalDeviceFeatures::default()
                .multi_draw_indirect(true)
                .shader_sampled_image_array_dynamic_indexing(true)
                .shader_uniform_buffer_array_dynamic_indexing(true)
                .shader_storage_buffer_array_dynamic_indexing(true)
                .shader_storage_image_array_dynamic_indexing(true),
            vulkan12_features: Some(vulkan12_features),
            ..baseline(&[])
        });

        assert!(translated.contains(GraphicsFeatures::PARTIALLY_BOUND_BINDING_ARRAY));
        assert!(
            translated.contains(GraphicsFeatures::SAMPLED_TEXTURE_STORAGE_BUFFER_NON_UNIFORM_INDEX)
        );
        assert!(
            translated.contains(GraphicsFeatures::UNIFORM_BUFFER_STORAGE_TEXTURE_NON_UNIFORM_INDEX)
        );
        assert!(translated.contains(GraphicsFeatures::SHADER_F16));
        assert!(translated.contains(GraphicsFeatures::MULTI_DRAW_INDIRECT_COUNT));
    }

    #[test]
    fn shader_f16_requires_arithmetic_and_buffer_storage_features() {
        let arithmetic_only = graphics_features(&FeatureFacts {
            api_version: vk::API_VERSION_1_2,
            vulkan12_features: Some(
                vk::PhysicalDeviceVulkan12Features::default().shader_float16(true),
            ),
            ..baseline(&[])
        });
        let storage_only = graphics_features(&FeatureFacts {
            api_version: vk::API_VERSION_1_2,
            storage16_features: vk::PhysicalDevice16BitStorageFeatures::default()
                .storage_buffer16_bit_access(true)
                .uniform_and_storage_buffer16_bit_access(true),
            vulkan12_features: Some(vk::PhysicalDeviceVulkan12Features::default()),
            ..baseline(&[])
        });

        assert!(!arithmetic_only.contains(GraphicsFeatures::SHADER_F16));
        assert!(!storage_only.contains(GraphicsFeatures::SHADER_F16));
    }

    #[test]
    fn draw_count_requires_count_support_and_native_multi_draw() {
        let extension_properties = [extension(ash::khr::draw_indirect_count::NAME)];
        let missing_count = graphics_features(&FeatureFacts {
            api_version: vk::API_VERSION_1_2,
            features: vk::PhysicalDeviceFeatures::default().multi_draw_indirect(true),
            vulkan12_features: Some(vk::PhysicalDeviceVulkan12Features::default()),
            ..baseline(&extension_properties)
        });
        let missing_multi_draw = graphics_features(&FeatureFacts {
            api_version: vk::API_VERSION_1_2,
            vulkan12_features: Some(
                vk::PhysicalDeviceVulkan12Features::default().draw_indirect_count(true),
            ),
            ..baseline(&extension_properties)
        });
        let extension_without_multi_draw = graphics_features(&baseline(&extension_properties));

        assert!(!missing_count.contains(GraphicsFeatures::MULTI_DRAW_INDIRECT_COUNT));
        assert!(!missing_multi_draw.contains(GraphicsFeatures::MULTI_DRAW_INDIRECT_COUNT));
        assert!(!extension_without_multi_draw.contains(GraphicsFeatures::MULTI_DRAW_INDIRECT_COUNT));
    }

    #[test]
    fn non_uniform_index_features_require_both_vulkan_capabilities() {
        let vulkan12_features = vk::PhysicalDeviceVulkan12Features::default()
            .runtime_descriptor_array(true)
            .shader_sampled_image_array_non_uniform_indexing(true)
            .shader_storage_image_array_non_uniform_indexing(true);

        let translated = graphics_features(&FeatureFacts {
            api_version: vk::API_VERSION_1_2,
            features: vk::PhysicalDeviceFeatures::default()
                .shader_sampled_image_array_dynamic_indexing(true)
                .shader_uniform_buffer_array_dynamic_indexing(true)
                .shader_storage_buffer_array_dynamic_indexing(true)
                .shader_storage_image_array_dynamic_indexing(true),
            vulkan12_features: Some(vulkan12_features),
            ..baseline(&[])
        });

        assert!(!translated
            .intersects(GraphicsFeatures::SAMPLED_TEXTURE_STORAGE_BUFFER_NON_UNIFORM_INDEX));
        assert!(!translated
            .intersects(GraphicsFeatures::UNIFORM_BUFFER_STORAGE_TEXTURE_NON_UNIFORM_INDEX));
    }

    #[test]
    fn runtime_descriptor_arrays_are_required_for_binding_array_features() {
        let features = vk::PhysicalDeviceFeatures::default()
            .shader_sampled_image_array_dynamic_indexing(true)
            .shader_uniform_buffer_array_dynamic_indexing(true)
            .shader_storage_buffer_array_dynamic_indexing(true)
            .shader_storage_image_array_dynamic_indexing(true);
        let translated = graphics_features(&FeatureFacts {
            api_version: vk::API_VERSION_1_2,
            features,
            vulkan12_features: Some(vk::PhysicalDeviceVulkan12Features::default()),
            ..baseline(&[])
        });
        let descriptor_arrays = GraphicsFeatures::TEXTURE_BINDING_ARRAY
            | GraphicsFeatures::BUFFER_BINDING_ARRAY
            | GraphicsFeatures::STORAGE_RESOURCE_BINDING_ARRAY
            | GraphicsFeatures::PARTIALLY_BOUND_BINDING_ARRAY
            | GraphicsFeatures::SAMPLED_TEXTURE_STORAGE_BUFFER_NON_UNIFORM_INDEX
            | GraphicsFeatures::UNIFORM_BUFFER_STORAGE_TEXTURE_NON_UNIFORM_INDEX;

        assert!(!translated.intersects(descriptor_arrays));
    }

    #[test]
    fn format_probe_bits_are_reflected_in_both_directions() {
        let unsupported = graphics_features(&baseline(&[]));
        let supported = graphics_features(&FeatureFacts {
            float32_filterable: true,
            texture_format_16bit_norm: true,
            ..baseline(&[])
        });
        let format_probe_bits =
            GraphicsFeatures::FLOAT32_FILTERABLE | GraphicsFeatures::TEXTURE_FORMAT_16BIT_NORM;

        assert!(!unsupported.intersects(format_probe_bits));
        assert!(supported.contains(format_probe_bits));
    }
}
