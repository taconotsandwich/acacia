use super::*;
use acacia_gpu::GpuTextureId;
use acacia_render::debug::compiled_pass_names;
use acacia_render::engine::{NativeRenderFeature, RhiRenderGraph};
use acacia_render::feature::PipelineSlot;

#[test]
fn hiz_requires_depth_linear() {
    let feature = AcaciaHiZBuildFeature::new();
    let requires = feature.requires();
    assert_eq!(requires.len(), 1);
    assert!(requires.contains(&PipelineSlot::Color("depth_linear".into())));
}

#[test]
fn hiz_produces_pyramid_buffer() {
    let feature = AcaciaHiZBuildFeature::new();
    let produces = feature.produces();
    assert_eq!(produces.len(), 1);
    assert!(produces.contains(&PipelineSlot::Buffer("hiz_pyramid".into())));
}

#[test]
fn hiz_id_and_name() {
    let feature = AcaciaHiZBuildFeature::new();
    assert_eq!(feature.id(), "acacia::hiz_build");
    assert_eq!(feature.name(), "HiZ Pyramid");
    assert!(!feature.description().is_empty());
}

#[test]
fn hiz_default_config() {
    let config = HiZConfig::default();
    assert_eq!(config.max_mip_levels, 10);
}

#[test]
fn mip_level_count_1920x1080() {
    // log2(1920) ~= 10.9, so 11 natural levels, clamped to 10
    assert_eq!(mip_level_count(1920, 1080, 10), 10);
    assert_eq!(mip_level_count(1920, 1080, 20), 11);
}

#[test]
fn mip_level_count_small() {
    assert_eq!(mip_level_count(1, 1, 10), 1);
    assert_eq!(mip_level_count(2, 2, 10), 2);
    assert_eq!(mip_level_count(4, 4, 10), 3);
}

#[test]
fn mip_level_count_zero() {
    assert_eq!(mip_level_count(0, 0, 10), 0);
}

#[test]
fn pyramid_buffer_size_basic() {
    // 4x4 with 3 levels: 4*4 + 2*2 + 1*1 = 21 texels * 4 bytes = 84
    assert_eq!(pyramid_buffer_size(4, 4, 3), 84);
}

#[test]
fn pyramid_buffer_size_single_level() {
    assert_eq!(pyramid_buffer_size(8, 8, 1), 8 * 8 * 4);
}

#[test]
fn each_mip_starts_after_every_texel_of_the_mips_before_it() {
    // An 8x4 pyramid: 8x4, 4x2, 2x1, 1x1, 1x1.
    let offsets: Vec<u32> = (0..5).map(|level| mip_offset_elements(8, 4, level)).collect();
    assert_eq!(offsets, [0, 32, 40, 42, 43]);
}

#[test]
fn hiz_builds_compute_pass() {
    let mut graph = RhiRenderGraph::new(1920, 1080);
    let world = World::new();

    // Provide depth_linear that hiz_build reads
    graph.add_compute_pass("depth_copy", |b| {
        b.write_color("depth_linear", acacia_rhi::TextureFormat::R32Float);
    });

    acacia_render::engine::run_feature_passes(&AcaciaHiZBuildFeature::new(), &mut graph, &world);

    assert_eq!(graph.pass_count(), 2);
}

#[test]
fn hiz_appears_in_compiled_graph() {
    let mut graph = RhiRenderGraph::new(1920, 1080);
    let world = World::new();

    // Provide depth -> depth_copy -> depth_linear -> hiz_build
    graph.add_pass("gbuffer", |b| {
        b.write_depth("depth", acacia_rhi::TextureFormat::Depth32Float);
    });

    acacia_render::engine::run_feature_passes(&super::super::AcaciaDepthCopyFeature, &mut graph, &world);
    acacia_render::engine::run_feature_passes(&AcaciaHiZBuildFeature::new(), &mut graph, &world);

    // Consumer that reads hiz_pyramid to keep it alive
    graph.add_pass("occlusion_cull", |b| {
        b.read_buffer("hiz_pyramid");
        b.write_color("cull_result", acacia_rhi::TextureFormat::Rgba8Unorm);
    });

    graph.import_texture("swapchain", GpuTextureId::PLACEHOLDER);
    graph.add_pass("blit", |b| {
        b.read("cull_result");
        b.write_to("swapchain");
    });
    graph.set_output("swapchain");

    let compiled = graph.compile().expect("graph should compile");
    let names = compiled_pass_names(&graph, &compiled);
    assert!(names.contains(&"depth_copy"));
    assert!(names.contains(&"hiz_build"));
    // Verify ordering: depth_copy before hiz_build
    let dc_pos = names.iter().position(|&n| n == "depth_copy").unwrap();
    let hiz_pos = names.iter().position(|&n| n == "hiz_build").unwrap();
    assert!(dc_pos < hiz_pos);
}

#[test]
fn full_depth_pipeline_pass_order() {
    let mut graph = RhiRenderGraph::new(1920, 1080);
    let world = World::new();

    graph.add_pass("gbuffer", |b| {
        b.write_depth("depth", acacia_rhi::TextureFormat::Depth32Float);
    });

    acacia_render::engine::run_feature_passes(&super::super::AcaciaDepthCopyFeature, &mut graph, &world);
    acacia_render::engine::run_feature_passes(&AcaciaHiZBuildFeature::new(), &mut graph, &world);

    // Terminal consumer
    graph.add_pass("consumer", |b| {
        b.read_buffer("hiz_pyramid");
        b.read("depth_linear");
        b.write_color("out", acacia_rhi::TextureFormat::Rgba8Unorm);
    });

    graph.import_texture("swapchain", GpuTextureId::PLACEHOLDER);
    graph.add_pass("blit", |b| {
        b.read("out");
        b.write_to("swapchain");
    });
    graph.set_output("swapchain");

    let compiled = graph.compile().expect("graph should compile");
    let names = compiled_pass_names(&graph, &compiled);
    assert_eq!(names, vec!["gbuffer", "depth_copy", "hiz_build", "consumer", "blit"]);
}

#[test]
fn hiz_uses_conservative_max_downsample() {
    assert_eq!(hiz_down_entry_point(), "cs_down_max");
}

#[test]
fn odd_dimension_pyramid_layout_matches_shifted_mips() {
    // 5x3 -> mip 0: 5x3 (15), mip 1: 2x1 (2), mip 2: 1x1 (1) => 18 f32s = 72 bytes.
    assert_eq!(mip_level_count(5, 3, 10), 3);
    assert_eq!(pyramid_buffer_size(5, 3, 3), 72);
    assert_eq!(mip_offset_elements(5, 3, 0), 0);
    assert_eq!(mip_offset_elements(5, 3, 1), 15);
    assert_eq!(mip_offset_elements(5, 3, 2), 17);
}

#[test]
fn hiz_skips_pass_when_depth_linear_absent() {
    let mut graph = RhiRenderGraph::new(1920, 1080);
    let world = World::new();

    acacia_render::engine::run_feature_passes(&AcaciaHiZBuildFeature::new(), &mut graph, &world);

    assert_eq!(graph.pass_count(), 0);
}
