use super::*;
use acacia_render::feature::RenderFeature;
use acacia_render::graph::RenderGraph;

mod resources;

#[test]
fn feature_id_is_stable() {
    let feature = LightRenderFeature2D::default();
    assert_eq!(feature.id(), "acacia::light2d");
}

#[test]
fn feature_requires_sprite_color_and_normal() {
    let feature = LightRenderFeature2D::default();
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
    let feature = LightRenderFeature2D::with_target("ldr");
    let produces = feature.produces();
    assert_eq!(produces, vec![PipelineSlot::Color("ldr".into())]);
}

#[test]
fn build_adds_light2d_pass_to_graph() {
    use acacia_ecs::world::World;

    let mut graph = RenderGraph::new(1920, 1080);
    let world = World::new();

    // The sprite and shadow passes must exist before the feature reads
    // sprite_color, sprite_normal, and shadow_map_2d.
    graph.add_pass("sprite_forward", |b| {
        b.write_color(
            "sprite_color",
            acacia_gpu::api::TextureFormat::Rgba8UnormSrgb,
        );
        b.write_color("sprite_normal", acacia_gpu::api::TextureFormat::Rgba16Float);
    });
    graph.add_compute_pass("shadow2d", |b| {
        b.write_color_fixed(
            SHADOW_MAP_2D_NAME,
            acacia_gpu::api::TextureFormat::R32Float,
            256,
            16,
        );
    });

    let feature = LightRenderFeature2D::default();
    feature.build(&mut graph, &world);

    assert_eq!(graph.pass_count(), 3);
}
