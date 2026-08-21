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
#[path = "../tests/vulkan/features/mod.rs"]
mod tests;
