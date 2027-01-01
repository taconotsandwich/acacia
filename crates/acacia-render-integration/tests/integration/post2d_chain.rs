//! The shared post effects must run in a composition that carries no 3D render
//! path: `acacia-render2d` paints the `hdr` slot, tonemap resolves it to `ldr`
//! and composite writes the frame, with `acacia-material` absent from the graph.

use acacia_app::App;
use acacia_binary::Table;
use acacia_ecs::World;
use acacia_gpu::GpuTextureId;
use acacia_post::{AcaciaCompositeFeature, FullscreenPipelineRes, install_fullscreen_pipelines};
use acacia_render::config::{RenderFeatureConstructorRegistry, apply_authored_pipeline};
use acacia_render::debug::compiled_pass_names;
use acacia_render::engine::RhiRenderGraph;
use acacia_render::{AcaciaRenderFeatureConfig, AcaciaRenderer, AcaciaRendererConfig, FRAME_TARGET_GRAPH_OUTPUT};
use acacia_render2d::RenderPlugin2D;

/// The 2D-only runtime path installs the shared chain before the 2D package
/// plugins; see `add_2d_post_chain` in acacia-runtime.
fn two_d_app_with_post_chain() -> App {
    let mut app = App::new();
    let mut pipeline = AcaciaRenderer::new();
    pipeline.add_feature(Box::new(acacia_post::AcaciaTonemapFeature::new()));
    pipeline.add_feature(Box::new(AcaciaCompositeFeature));
    app.add_resource(pipeline);
    app.add_plugin(RenderPlugin2D);
    app
}

/// A 2D renderer asset authoring the whole liberated chain with no per-feature
/// settings, the shape the editor bakes from ordered feature assets.
fn authored_2d_post_chain() -> AcaciaRendererConfig {
    AcaciaRendererConfig {
        asset_type: Some("acacia.render.renderer2d".to_string()),
        rendering_path: None,
        settings: Default::default(),
        features: [
            "acacia::sprites",
            "acacia::bloom",
            "acacia::tonemap",
            "acacia::anti_aliasing",
            "acacia::composite",
        ]
        .into_iter()
        .map(|id| AcaciaRenderFeatureConfig {
            id: id.to_string(),
            enabled: true,
            settings: Table::new(),
            event: None,
            order: None,
        })
        .collect(),
        drawn_pass_tags: Vec::new(),
    }
}

#[test]
fn two_d_composition_schedules_the_shared_post_passes() {
    let app = two_d_app_with_post_chain();
    let pipeline = app
        .world
        .get_resource::<AcaciaRenderer>()
        .expect("2D composition keeps its render pipeline");

    let ids: Vec<&'static str> = pipeline.feature_info().iter().map(|f| f.id).collect();
    assert_eq!(
        ids,
        vec!["acacia::sprites", "acacia::tonemap", "acacia::composite"],
        "the 2D painter must precede the shared post chain"
    );
    pipeline
        .validate()
        .expect("2D painter must satisfy tonemap's hdr requirement");

    let mut graph = RhiRenderGraph::new(64, 64);
    graph.import_texture(FRAME_TARGET_GRAPH_OUTPUT, GpuTextureId::PLACEHOLDER);
    pipeline.build_graph(&mut graph, &app.world);
    graph.set_output(FRAME_TARGET_GRAPH_OUTPUT);

    let compiled = graph.compile().expect("2D post graph must compile");
    assert_eq!(
        compiled_pass_names(&graph, &compiled),
        vec!["sprites", "tonemap", "composite"],
        "both post passes must survive compilation of a 2D frame"
    );
}

#[test]
fn authored_2d_chain_schedules_anti_aliasing_between_tonemap_and_composite() {
    let mut app = two_d_app_with_post_chain();
    acacia_post::register_authored_feature_constructors(&mut RenderFeatureConstructorRegistry::ensure_in(
        &mut app.world,
    ));

    apply_authored_pipeline(&mut app.world, &authored_2d_post_chain())
        .expect("the authored 2D chain merges into the plugin-assembled baseline");

    let pipeline = app
        .world
        .get_resource::<AcaciaRenderer>()
        .expect("2D composition keeps its render pipeline");
    let ids: Vec<&'static str> = pipeline.feature_info().iter().map(|f| f.id).collect();
    assert_eq!(
        ids,
        vec![
            "acacia::sprites",
            "acacia::bloom",
            "acacia::tonemap",
            "acacia::anti_aliasing",
            "acacia::composite"
        ],
        "the merged 2D chain must keep every post effect ahead of composite"
    );

    let mut graph = RhiRenderGraph::new(64, 64);
    graph.import_texture(FRAME_TARGET_GRAPH_OUTPUT, GpuTextureId::PLACEHOLDER);
    pipeline.build_graph(&mut graph, &app.world);
    graph.set_output(FRAME_TARGET_GRAPH_OUTPUT);

    let compiled = graph.compile().expect("anti-aliased 2D post graph must compile");
    let names = compiled_pass_names(&graph, &compiled);
    let anti_aliasing = names
        .iter()
        .position(|&name| name == "anti_aliasing")
        .expect("the anti-aliasing pass must survive compilation");
    let composite = names
        .iter()
        .position(|&name| name == "composite")
        .expect("the composite pass must survive compilation");
    assert!(
        anti_aliasing < composite,
        "composite reads anti_aliased_ldr, so it must run last: {names:?}"
    );
    assert!(
        names.contains(&"bloom_combine"),
        "bloom must reach tonemap in a 2D chain: {names:?}"
    );
}

#[test]
fn installing_fullscreen_pipelines_is_a_no_op_without_a_gpu_context() {
    let mut world = World::new();
    install_fullscreen_pipelines(&mut world);
    assert!(
        world.get_resource::<FullscreenPipelineRes>().is_none(),
        "a world with no GPU context must stay headless-clean"
    );
}
