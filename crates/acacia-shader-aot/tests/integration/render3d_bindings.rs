mod render3d;

#[test]
fn all_lobe_textures_render_like_the_unpacked_scalar_reference() {
    let Some(gpu) = acacia_gpu_test_support::linked_gpu() else {
        return;
    };
    render3d::scene::all_lobe_textures_match_scalar_reference(&mut render3d::Fixture::new(&gpu));
}

#[test]
fn webgpu_four_group_device_renders_geometry() {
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
