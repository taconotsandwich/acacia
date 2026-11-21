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
    assert_eq!(
        translated.max_binding_array_sampled_image_elements_per_shader_stage,
        72
    );
    assert_eq!(
        translated.max_binding_array_storage_image_elements_per_shader_stage,
        16
    );
    assert_eq!(
        translated.max_binding_array_uniform_buffer_elements_per_shader_stage,
        20
    );
    assert_eq!(
        translated.max_binding_array_storage_buffer_elements_per_shader_stage,
        24
    );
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

    assert_eq!(
        translated.max_binding_array_sampled_image_elements_per_shader_stage,
        0
    );
    assert_eq!(
        translated.max_binding_array_storage_image_elements_per_shader_stage,
        0
    );
    assert_eq!(
        translated.max_binding_array_uniform_buffer_elements_per_shader_stage,
        0
    );
    assert_eq!(
        translated.max_binding_array_storage_buffer_elements_per_shader_stage,
        0
    );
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
