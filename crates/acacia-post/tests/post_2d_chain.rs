//! The shared post effects must run in a composition that carries no 3D render
//! path: `acacia-render2d` paints the `hdr` slot, tonemap resolves it to `ldr`
//! and composite writes the frame, with `acacia-material` absent from the graph.

use acacia_app::App;
use acacia_ecs::World;
use acacia_gpu::TextureHandle;
use acacia_post::{install_fullscreen_pipelines, CompositeFeature, FullscreenPipelineRes};
use acacia_render::debug::compiled_pass_names;
use acacia_render::graph::RenderGraph;
use acacia_render::{RenderPipeline, FRAME_TARGET_GRAPH_OUTPUT};
use acacia_render2d::Render2DPlugin;

/// The 2D-only runtime path installs the shared chain before the 2D package
/// plugins; see `add_2d_post_chain` in acacia-runtime.
fn two_d_app_with_post_chain() -> App {
    let mut app = App::new();
    let mut pipeline = RenderPipeline::new();
    pipeline.add_feature(Box::new(acacia_post::TonemapFeature::new()));
    pipeline.add_feature(Box::new(CompositeFeature));
    app.add_resource(pipeline);
    app.add_plugin(Render2DPlugin);
    app
}

#[test]
fn two_d_composition_schedules_the_shared_post_passes() {
    let app = two_d_app_with_post_chain();
    let pipeline = app
        .world
        .get_resource::<RenderPipeline>()
        .expect("2D composition keeps its render pipeline");

    let ids: Vec<&'static str> = pipeline.feature_info().iter().map(|f| f.id).collect();
    assert_eq!(
        ids,
        vec!["acacia::render2d", "acacia::tonemap", "acacia::composite"],
        "the 2D painter must precede the shared post chain"
    );
    pipeline
        .validate()
        .expect("2D painter must satisfy tonemap's hdr requirement");

    let mut graph = RenderGraph::new(64, 64);
    graph.import_texture(FRAME_TARGET_GRAPH_OUTPUT, TextureHandle::PLACEHOLDER);
    pipeline.build_graph(&mut graph, &app.world);
    graph.set_output(FRAME_TARGET_GRAPH_OUTPUT);

    let compiled = graph.compile().expect("2D post graph must compile");
    assert_eq!(
        compiled_pass_names(&graph, &compiled),
        vec!["render2d_forward", "tonemap", "composite"],
        "both post passes must survive compilation of a 2D frame"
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
