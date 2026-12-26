use super::*;
use acacia_render::engine::{NativeRenderFeature, RhiRenderGraph};
use acacia_render::feature::AcaciaRenderFeature;

mod resources;

#[test]
fn feature_id_is_stable() {
    let feature = AcaciaLightRenderFeature2D::default();
    assert_eq!(feature.id(), "acacia::light2d");
}

#[test]
fn feature_requires_sprite_color_and_normal() {
    let feature = AcaciaLightRenderFeature2D::default();
    let requires = feature.requires();
    assert_eq!(
        requires,
        vec![
            PipelineSlot::Color("sprite_color".into()),
            PipelineSlot::Color("sprite_normal".into()),
            PipelineSlot::Color(SHADOW_MAP_2D_NAME.into()),
        ]
    );
}

#[test]
fn feature_produces_configured_target() {
    let feature = AcaciaLightRenderFeature2D::with_target("ldr");
    let produces = feature.produces();
    assert_eq!(produces, vec![PipelineSlot::Color("ldr".into())]);
}

#[test]
fn build_adds_light2d_pass_to_graph() {
    use acacia_ecs::world::World;

    let mut graph = RhiRenderGraph::new(1920, 1080);
    let world = World::new();

    // The sprite and shadow passes must exist before the feature reads
    // sprite_color, sprite_normal, and shadow_map_2d.
    graph.add_pass("sprite_forward", |b| {
        b.write_color("sprite_color", acacia_rhi::TextureFormat::Rgba8UnormSrgb);
        b.write_color("sprite_normal", acacia_rhi::TextureFormat::Rgba16Float);
    });
    graph.add_compute_pass("shadow2d", |b| {
        b.write_color_fixed(SHADOW_MAP_2D_NAME, acacia_rhi::TextureFormat::R32Float, 256, 16);
    });

    let feature = AcaciaLightRenderFeature2D::default();
    acacia_render::engine::run_feature_passes(&feature, &mut graph, &world);

    assert_eq!(graph.pass_count(), 3);
}

#[test]
fn build_adds_virtual_upscale_pass_only_for_virtual_frame_output() {
    use acacia_ecs::world::World;

    let world = World::new();
    let mut graph = RhiRenderGraph::new(322, 182);
    graph.set_native_output_rect(0, 0, 1280, 720);
    graph.add_pass("sprite_forward", |b| {
        b.write_color("sprite_color", acacia_rhi::TextureFormat::Rgba8UnormSrgb);
        b.write_color("sprite_normal", acacia_rhi::TextureFormat::Rgba16Float);
    });
    graph.add_compute_pass("shadow2d", |b| {
        b.write_color_fixed(SHADOW_MAP_2D_NAME, acacia_rhi::TextureFormat::R32Float, 256, 16);
    });

    acacia_render::engine::run_feature_passes(&AcaciaLightRenderFeature2D::default(), &mut graph, &world);
    assert_eq!(graph.pass_count(), 4);

    let mut ldr_graph = RhiRenderGraph::new(322, 182);
    ldr_graph.set_native_output_rect(0, 0, 1280, 720);
    ldr_graph.add_pass("sprite_forward", |b| {
        b.write_color("sprite_color", acacia_rhi::TextureFormat::Rgba8UnormSrgb);
        b.write_color("sprite_normal", acacia_rhi::TextureFormat::Rgba16Float);
    });
    ldr_graph.add_compute_pass("shadow2d", |b| {
        b.write_color_fixed(SHADOW_MAP_2D_NAME, acacia_rhi::TextureFormat::R32Float, 256, 16);
    });
    acacia_render::engine::run_feature_passes(&AcaciaLightRenderFeature2D::with_target("ldr"), &mut ldr_graph, &world);
    assert_eq!(ldr_graph.pass_count(), 3);
}
