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
    // Ordinary descriptor arrays use their own descriptor class's core limits.
    let array_limit = |limit| descriptor_indexing_properties.map_or(0, |_| limit);

    GraphicsLimits {
        max_texture_dimension_1d: limits.max_image_dimension1_d,
        max_texture_dimension_2d: limits.max_image_dimension2_d,
        max_texture_dimension_3d: limits.max_image_dimension3_d,
        max_texture_array_layers: limits.max_image_array_layers,
        max_bind_groups: limits.max_bound_descriptor_sets,
        max_bindings_per_bind_group: limits.max_per_stage_resources,
        max_binding_array_sampled_image_elements_per_shader_stage: array_limit(
            limits.max_per_stage_descriptor_sampled_images,
        ),
        max_binding_array_storage_image_elements_per_shader_stage: array_limit(
            limits.max_per_stage_descriptor_storage_images,
        ),
        max_binding_array_uniform_buffer_elements_per_shader_stage: array_limit(
            limits.max_per_stage_descriptor_uniform_buffers,
        ),
        max_binding_array_storage_buffer_elements_per_shader_stage: array_limit(
            limits.max_per_stage_descriptor_storage_buffers,
        ),
        max_binding_array_sampler_elements_per_shader_stage: array_limit(
            limits.max_per_stage_descriptor_samplers,
        ),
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
#[path = "../tests/vulkan/limits/mod.rs"]
mod tests;
