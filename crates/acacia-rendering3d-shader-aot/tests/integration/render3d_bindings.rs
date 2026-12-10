pub(crate) mod render3d;

#[test]
fn all_lobe_textures_render_like_the_unpacked_scalar_reference() {
    let Some(gpu) = acacia_gpu_test_support::linked_gpu() else {
        return;
    };
    render3d::scene::all_lobe_textures_match_scalar_reference(&mut render3d::fixture::Fixture::new(&gpu));
}

#[test]
fn blended_glass_reflects_the_ambient_transmissive_glass_does() {
    let Some(gpu) = acacia_gpu_test_support::linked_gpu() else {
        return;
    };
    let mut fixture = render3d::fixture::Fixture::new(&gpu);
    render3d::shading::blended_glass_reflects_the_ambient_transmissive_glass_does(&mut fixture);
}

#[test]
fn deferred_and_forward_pbr_light_a_surface_alike() {
    let Some(gpu) = acacia_gpu_test_support::linked_gpu() else {
        return;
    };
    let mut fixture = render3d::fixture::Fixture::new(&gpu);
    render3d::shading::deferred_and_forward_pbr_light_a_surface_alike(&mut fixture);
}

#[test]
fn deferred_and_forward_pbr_shade_the_lights_their_cluster_lists() {
    let Some(gpu) = acacia_gpu_test_support::linked_gpu() else {
        return;
    };
    let mut fixture = render3d::fixture::Fixture::new(&gpu);
    render3d::shading::deferred_and_forward_pbr_shade_the_lights_their_cluster_lists(&mut fixture);
}

#[test]
fn wgpu_device_renders_geometry() {
    let Some(gpu) = acacia_shader_test_support::portable_gpu() else {
        return;
    };
    render3d::qualify(&gpu);
}

#[test]
fn native_device_renders_compact_geometry_bindings() {
    let Some(gpu) = acacia_gpu_test_support::linked_gpu() else {
        return;
    };
    render3d::qualify(&gpu);
}

#[test]
fn deferred_split_keeps_diffuse_apart_from_specular_and_emission() {
    let Some(gpu) = acacia_gpu_test_support::linked_gpu() else {
        return;
    };
    render3d::deferred::split_diffuse_preserves_specular_and_emission(&mut render3d::fixture::Fixture::new(&gpu));
}

#[test]
fn portable_deferred_split_keeps_diffuse_apart_from_specular_and_emission() {
    let Some(gpu) = acacia_shader_test_support::portable_gpu() else {
        return;
    };
    render3d::deferred::split_diffuse_preserves_specular_and_emission(&mut render3d::fixture::Fixture::new(&gpu));
}

#[test]
fn gpu_skinning_keeps_canonical_lightmap_uvs() {
    let Some(gpu) = acacia_gpu_test_support::linked_gpu() else {
        return;
    };
    render3d::vertex_uv::qualify(&gpu);
}

#[test]
fn culled_batches_draw_without_indirect_first_instance() {
    let Some(gpu) = render3d::fixture::gpu_without_first_instance(false) else {
        return;
    };
    render3d::culling::culled_instances_draw_through_the_compact_group(render3d::fixture::Fixture::new(&gpu));
}

#[test]
fn portable_culled_batches_draw_without_indirect_first_instance() {
    let Some(gpu) = render3d::fixture::gpu_without_first_instance(true) else {
        return;
    };
    render3d::culling::culled_instances_draw_through_the_compact_group(render3d::fixture::Fixture::new(&gpu));
}

#[test]
fn hiz_pyramid_max_depth_reads_back_odd_dimensions() {
    let Some(gpu) = acacia_gpu_test_support::linked_gpu() else {
        return;
    };
    render3d::culling::hiz::hiz_pyramid_max_depth_reads_back_odd_dimensions(&gpu);
}

#[test]
fn two_phase_hiz_compaction_culls_occluded_and_recovers_disoccluded() {
    let Some(gpu) = acacia_gpu_test_support::linked_gpu() else {
        return;
    };
    render3d::culling::hiz::two_phase_hiz_compaction_culls_occluded_and_recovers_disoccluded(&gpu);
}
