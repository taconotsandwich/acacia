use super::*;
use acacia_render::engine::NativeRenderFeature;

#[test]
fn mip_count_follows_natural_chain_up_to_cap() {
    assert_eq!(scene_color_mip_count(1, 1), 1);
    assert_eq!(scene_color_mip_count(2, 2), 2);
    assert_eq!(scene_color_mip_count(8, 8), 4);
    assert_eq!(scene_color_mip_count(16, 8), 5);
    assert_eq!(scene_color_mip_count(32, 32), 6);
    // Capped at SCENE_COLOR_MAX_MIPS for real viewport sizes.
    assert_eq!(scene_color_mip_count(1920, 1080), SCENE_COLOR_MAX_MIPS);
    assert_eq!(scene_color_mip_count(0, 0), 1);
}

#[test]
fn copy_feature_slots() {
    let feature = AcaciaSceneColorCopyFeature;
    assert_eq!(feature.id(), "acacia::scene_color_copy");
    assert_eq!(feature.requires(), vec![PipelineSlot::Color("hdr".into())]);
    assert_eq!(feature.produces(), vec![PipelineSlot::Buffer(SCENE_COLOR_READY.into())]);
}

#[test]
fn params_layout_is_16_bytes() {
    assert_eq!(std::mem::size_of::<SceneColorParamsGpu>(), 16);
}
