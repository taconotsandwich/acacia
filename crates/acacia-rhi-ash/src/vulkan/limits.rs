use acacia_rhi::{Fact, GraphicsLimits};
use ash::vk;

pub(crate) fn graphics_limits(
    limits: vk::PhysicalDeviceLimits,
    multiview_properties: vk::PhysicalDeviceMultiviewProperties<'_>,
    descriptor_indexing_properties: Option<vk::PhysicalDeviceVulkan12Properties<'_>>,
    multiview_supported: bool,
) -> GraphicsLimits {
    let max_inter_stage_shader_components = limits
        .max_vertex_output_components
        .min(limits.max_fragment_input_components);
    let max_compute_workgroups_per_dimension = limits.max_compute_work_group_count[0]
        .min(limits.max_compute_work_group_count[1])
        .min(limits.max_compute_work_group_count[2]);
    // These layouts use ordinary descriptors, not update-after-bind descriptors. The one RHI
    // non-sampler array limit must therefore fit every descriptor class it can represent.
    let (
        max_binding_array_elements_per_shader_stage,
        max_binding_array_sampler_elements_per_shader_stage,
    ) = descriptor_indexing_properties.map_or((0, 0), |_| {
        (
            limits
                .max_per_stage_descriptor_sampled_images
                .min(limits.max_per_stage_descriptor_uniform_buffers)
                .min(limits.max_per_stage_descriptor_storage_buffers)
                .min(limits.max_per_stage_descriptor_storage_images),
            limits.max_per_stage_descriptor_samplers,
        )
    });

    GraphicsLimits {
        max_texture_dimension_1d: limits.max_image_dimension1_d,
        max_texture_dimension_2d: limits.max_image_dimension2_d,
        max_texture_dimension_3d: limits.max_image_dimension3_d,
        max_texture_array_layers: limits.max_image_array_layers,
        max_bind_groups: limits.max_bound_descriptor_sets,
        max_bindings_per_bind_group: limits.max_per_stage_resources,
        max_binding_array_elements_per_shader_stage,
        max_binding_array_sampler_elements_per_shader_stage,
        max_sampled_textures_per_shader_stage: limits.max_per_stage_descriptor_sampled_images,
        max_samplers_per_shader_stage: limits.max_per_stage_descriptor_samplers,
        max_storage_buffers_per_shader_stage: limits.max_per_stage_descriptor_storage_buffers,
        max_storage_textures_per_shader_stage: limits.max_per_stage_descriptor_storage_images,
        max_uniform_buffers_per_shader_stage: limits.max_per_stage_descriptor_uniform_buffers,
        max_dynamic_uniform_buffers_per_pipeline_layout: limits
            .max_descriptor_set_uniform_buffers_dynamic,
        max_dynamic_storage_buffers_per_pipeline_layout: limits
            .max_descriptor_set_storage_buffers_dynamic,
        max_uniform_buffer_binding_size: u64::from(limits.max_uniform_buffer_range),
        max_storage_buffer_binding_size: u64::from(limits.max_storage_buffer_range),
        min_uniform_buffer_offset_alignment: device_size_as_u32(
            limits.min_uniform_buffer_offset_alignment,
        ),
        min_storage_buffer_offset_alignment: device_size_as_u32(
            limits.min_storage_buffer_offset_alignment,
        ),
        max_buffer_size: u64::from(limits.max_storage_buffer_range),
        max_vertex_buffers: limits.max_vertex_input_bindings,
        max_vertex_attributes: limits.max_vertex_input_attributes,
        max_vertex_buffer_array_stride: limits.max_vertex_input_binding_stride,
        max_inter_stage_shader_components,
        max_inter_stage_shader_variables: max_inter_stage_shader_components / 4,
        max_color_attachments: limits
            .max_color_attachments
            .min(limits.max_fragment_output_attachments),
        // Vulkan has no equivalent; 32 bytes is the portable WebGPU floor, not a device fact.
        max_color_attachment_bytes_per_sample: 32,
        max_compute_workgroup_storage_size: limits.max_compute_shared_memory_size,
        max_compute_workgroup_size: limits.max_compute_work_group_size,
        max_compute_invocations_per_workgroup: limits.max_compute_work_group_invocations,
        max_compute_workgroups_per_dimension,
        max_immediate_data_size: limits.max_push_constants_size,
        max_non_sampler_bindings: limits.max_per_stage_resources,
        max_multiview_view_count: if multiview_supported {
            multiview_properties.max_multiview_view_count
        } else {
            1
        },
    }
}

pub(crate) fn timestamp_period_picoseconds(limits: vk::PhysicalDeviceLimits) -> Fact<u64> {
    if limits.timestamp_period.is_finite() && limits.timestamp_period > 0.0 {
        Fact::exact((limits.timestamp_period * 1_000.0) as u64)
    } else {
        Fact::unavailable()
    }
}

fn device_size_as_u32(value: vk::DeviceSize) -> u32 {
    u32::try_from(value).unwrap_or(u32::MAX)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn limits_translation_preserves_direct_and_derived_limits() {
        let limits = vk::PhysicalDeviceLimits {
            max_image_dimension1_d: 8_192,
            max_image_dimension2_d: 16_384,
            max_image_dimension3_d: 2_048,
            max_image_array_layers: 1_024,
            max_bound_descriptor_sets: 8,
            max_per_stage_resources: 192,
            max_per_stage_descriptor_sampled_images: 72,
            max_per_stage_descriptor_samplers: 28,
            max_per_stage_descriptor_storage_buffers: 24,
            max_per_stage_descriptor_storage_images: 16,
            max_per_stage_descriptor_uniform_buffers: 20,
            max_descriptor_set_uniform_buffers_dynamic: 12,
            max_descriptor_set_storage_buffers_dynamic: 10,
            max_uniform_buffer_range: 65_536,
            max_storage_buffer_range: 134_217_728,
            min_uniform_buffer_offset_alignment: 256,
            min_storage_buffer_offset_alignment: 512,
            max_vertex_input_bindings: 16,
            max_vertex_input_attributes: 32,
            max_vertex_input_binding_stride: 4_096,
            max_vertex_output_components: 48,
            max_fragment_input_components: 32,
            max_color_attachments: 8,
            max_fragment_output_attachments: 6,
            max_compute_shared_memory_size: 65_536,
            max_compute_work_group_size: [1_024, 1_024, 64],
            max_compute_work_group_invocations: 1_024,
            max_compute_work_group_count: [65_535, 4_096, 1_024],
            max_push_constants_size: 256,
            ..Default::default()
        };

        let multiview_properties = vk::PhysicalDeviceMultiviewProperties {
            max_multiview_view_count: 6,
            ..Default::default()
        };
        let descriptor_indexing_properties = vk::PhysicalDeviceVulkan12Properties::default();

        let translated = graphics_limits(
            limits,
            multiview_properties,
            Some(descriptor_indexing_properties),
            true,
        );

        assert_eq!(translated.max_texture_dimension_2d, 16_384);
        assert_eq!(translated.max_bindings_per_bind_group, 192);
        assert_eq!(translated.max_binding_array_elements_per_shader_stage, 16);
        assert_eq!(
            translated.max_binding_array_sampler_elements_per_shader_stage,
            28
        );
        assert_eq!(translated.max_storage_buffer_binding_size, 134_217_728);
        assert_eq!(translated.min_storage_buffer_offset_alignment, 512);
        assert_eq!(translated.max_inter_stage_shader_components, 32);
        assert_eq!(translated.max_inter_stage_shader_variables, 8);
        assert_eq!(translated.max_color_attachments, 6);
        assert_eq!(translated.max_compute_workgroup_size, [1_024, 1_024, 64]);
        assert_eq!(translated.max_compute_workgroups_per_dimension, 1_024);
        assert_eq!(translated.max_color_attachment_bytes_per_sample, 32);
        assert_eq!(translated.max_multiview_view_count, 6);
    }

    #[test]
    fn unavailable_descriptor_indexing_and_multiview_use_conservative_limits() {
        let translated = graphics_limits(
            vk::PhysicalDeviceLimits::default(),
            vk::PhysicalDeviceMultiviewProperties {
                max_multiview_view_count: 8,
                ..Default::default()
            },
            None,
            false,
        );

        assert_eq!(translated.max_binding_array_elements_per_shader_stage, 0);
        assert_eq!(
            translated.max_binding_array_sampler_elements_per_shader_stage,
            0
        );
        assert_eq!(translated.max_multiview_view_count, 1);
    }

    #[test]
    fn timestamp_period_converts_nanoseconds_to_picoseconds() {
        let limits = vk::PhysicalDeviceLimits {
            timestamp_period: 2.5,
            ..Default::default()
        };

        assert_eq!(timestamp_period_picoseconds(limits), Fact::exact(2_500));
    }

    #[test]
    fn non_positive_or_non_finite_timestamp_period_is_unavailable() {
        for timestamp_period in [0.0, -1.0, f32::INFINITY, f32::NAN] {
            let limits = vk::PhysicalDeviceLimits {
                timestamp_period,
                ..Default::default()
            };
            assert_eq!(timestamp_period_picoseconds(limits), Fact::unavailable());
        }
    }
}
