use super::yuv_source_layout_entries;

#[test]
fn yuv_source_layout_entries_place_sampler_and_color_uniform_after_planes() {
    let nv12 = yuv_source_layout_entries(2);
    let bindings: Vec<u32> = nv12.iter().map(|entry| entry.binding).collect();
    assert_eq!(bindings, vec![0, 1, 2, 3]);
    assert!(matches!(nv12[2].ty, acacia_rhi::BindingType::Sampler(_)));
    assert!(matches!(nv12[3].ty, acacia_rhi::BindingType::Buffer { .. }));

    let planar = yuv_source_layout_entries(3);
    let planar_bindings: Vec<u32> = planar.iter().map(|entry| entry.binding).collect();
    assert_eq!(planar_bindings, vec![0, 1, 2, 3, 4]);
}
