mod render3d;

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
