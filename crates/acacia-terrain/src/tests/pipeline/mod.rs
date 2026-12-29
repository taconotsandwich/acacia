use super::*;
use std::mem::{offset_of, size_of};

#[test]
fn terrain_frame_uniform_size_matches_wgsl_layout() {
    assert_eq!(size_of::<TerrainFrameUniform>(), 80);
    assert_eq!(size_of::<TerrainFrameUniform>() % 16, 0);
    assert_eq!(offset_of!(TerrainFrameUniform, layer_mask), 72);
}

#[test]
fn ring_uniform_is_uniform_aligned() {
    assert!(size_of::<RingUniform>() >= 36);
    assert_eq!(size_of::<RingUniform>() % 16, 0);
}

#[test]
fn view_uniform_matches_shared_layout() {
    assert_eq!(size_of::<ViewUniform>(), 80);
}

#[test]
fn layer_params_size_matches_wgsl_layout() {
    assert_eq!(size_of::<LayerParams>(), 16);
}

#[test]
fn layer_params_uniform_size_matches_max_layers() {
    assert_eq!(size_of::<LayerParamsUniform>(), 16 * MAX_LAYERS);
    assert_eq!(size_of::<LayerParamsUniform>() % 16, 0);
}

#[test]
fn gbuffer_targets_default_to_the_deferred_g_buffer() {
    let targets = GBufferTargets::default();
    assert_eq!(targets.albedo_format, TextureFormat::Rgba16Uint);
    assert_eq!(targets.normal_format, TextureFormat::Rgba16Uint);
    assert_eq!(targets.metallic_roughness_format, TextureFormat::Rg16Uint);
    assert_eq!(targets.emissive_format, TextureFormat::Rgba16Float);
    assert_eq!(targets.depth_format, TextureFormat::Depth32Float);
    assert_eq!(targets.sample_count, 1);
}
