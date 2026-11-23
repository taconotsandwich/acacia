use super::*;
#[test]
fn bindless_requires_every_platform_descriptor_feature() {
    let core = vk::PhysicalDeviceFeatures::default()
        .shader_sampled_image_array_dynamic_indexing(true)
        .shader_storage_buffer_array_dynamic_indexing(true);
    let indexing = vk::PhysicalDeviceVulkan12Features::default()
        .runtime_descriptor_array(true)
        .descriptor_binding_partially_bound(true)
        .shader_sampled_image_array_non_uniform_indexing(true)
        .shader_storage_buffer_array_non_uniform_indexing(true);
    assert!(bindless_support(&core, &indexing));
    for field in 0..6 {
        let mut core = core;
        let mut indexing = indexing;
        match field {
            0 => core.shader_sampled_image_array_dynamic_indexing = 0,
            1 => core.shader_storage_buffer_array_dynamic_indexing = 0,
            2 => indexing.runtime_descriptor_array = 0,
            3 => indexing.descriptor_binding_partially_bound = 0,
            4 => indexing.shader_sampled_image_array_non_uniform_indexing = 0,
            5 => indexing.shader_storage_buffer_array_non_uniform_indexing = 0,
            _ => unreachable!(),
        }
        assert!(
            !bindless_support(&core, &indexing),
            "missing platform feature {field}"
        );
    }
}
