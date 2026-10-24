mod render3d;

#[test]
fn all_lobe_textures_render_like_the_unpacked_scalar_reference() {
    let Some(gpu) = acacia_gpu_test_support::linked_gpu() else {
        return;
    };
    render3d::scene::all_lobe_textures_match_scalar_reference(&mut render3d::Fixture::new(&gpu));
}

#[test]
fn blended_glass_reflects_the_ambient_transmissive_glass_does() {
    let Some(gpu) = acacia_gpu_test_support::linked_gpu() else {
        return;
    };
    let mut fixture = render3d::Fixture::new(&gpu);
    render3d::shading::blended_glass_reflects_the_ambient_transmissive_glass_does(&mut fixture);
}

#[test]
fn deferred_and_forward_pbr_light_a_surface_alike() {
    let Some(gpu) = acacia_gpu_test_support::linked_gpu() else {
        return;
    };
    let mut fixture = render3d::Fixture::new(&gpu);
    render3d::shading::deferred_and_forward_pbr_light_a_surface_alike(&mut fixture);
}

#[test]
fn deferred_and_forward_pbr_shade_the_lights_their_cluster_lists() {
    let Some(gpu) = acacia_gpu_test_support::linked_gpu() else {
        return;
    };
    let mut fixture = render3d::Fixture::new(&gpu);
    render3d::shading::deferred_and_forward_pbr_shade_the_lights_their_cluster_lists(&mut fixture);
}

#[test]
fn wgpu_device_renders_geometry() {
    let Some(gpu) = render3d::portable_gpu() else {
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
fn wgpu_device_draws_water() {
    let Some(gpu) = render3d::portable_gpu() else {
        return;
    };
    render3d::water::qualify(&gpu);
}

#[test]
fn native_device_draws_water() {
    let Some(gpu) = acacia_gpu_test_support::linked_gpu() else {
        return;
    };
    render3d::water::qualify(&gpu);
}

#[test]
fn wgpu_device_draws_the_physical_sky() {
    let Some(gpu) = render3d::portable_gpu() else {
        return;
    };
    render3d::sky::physical::qualify(&gpu);
}

#[test]
fn native_device_draws_the_physical_sky() {
    let Some(gpu) = acacia_gpu_test_support::linked_gpu() else {
        return;
    };
    render3d::sky::physical::qualify(&gpu);
}

#[test]
fn atmosphere_lights_are_tinted_at_each_view() {
    let Some(gpu) = acacia_gpu_test_support::linked_gpu() else {
        return;
    };
    render3d::sky::transmittance::qualify(&gpu);
}

#[test]
fn portable_atmosphere_lights_are_tinted_at_each_view() {
    let Some(gpu) = render3d::portable_gpu() else {
        return;
    };
    render3d::sky::transmittance::qualify(&gpu);
}

#[test]
fn deferred_split_keeps_diffuse_apart_from_specular_and_emission() {
    let Some(gpu) = acacia_gpu_test_support::linked_gpu() else {
        return;
    };
    render3d::deferred::split_diffuse_preserves_specular_and_emission(&mut render3d::Fixture::new(
        &gpu,
    ));
}

#[test]
fn portable_deferred_split_keeps_diffuse_apart_from_specular_and_emission() {
    let Some(gpu) = render3d::portable_gpu() else {
        return;
    };
    render3d::deferred::split_diffuse_preserves_specular_and_emission(&mut render3d::Fixture::new(
        &gpu,
    ));
}
