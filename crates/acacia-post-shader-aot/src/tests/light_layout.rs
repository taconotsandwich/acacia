use acacia_shader_test_support::light_layout::light_declaring_sets;

#[test]
fn volumetric_scatter_declares_the_uploaded_light_record() {
    let declaring_sets = light_declaring_sets(&crate::tests::registries());
    assert!(
        declaring_sets.contains("acacia-post/post3d/volumetric_scatter"),
        "acacia-post/volumetric_scatter declares GpuLight3D; found {declaring_sets:?}"
    );
}
