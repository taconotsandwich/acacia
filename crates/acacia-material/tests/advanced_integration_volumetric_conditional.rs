//! Integration test: volumetric passes are registered conditionally.
//!
//! > Enable `Light2DPlugin`-free (no volumetric plugin) and assert that the
//! > volumetric passes are absent from the compiled render graph (dead pass
//! > elimination).
//!
//! Pure-CPU test: build the advanced rendering pipeline through `App` with the
//! volumetric config toggled off, then on, and inspect the compiled pass list.

use acacia_app::App;
use acacia_ecs::World;
use acacia_gpu::TextureHandle;
use acacia_material::features::{CompositeFeature, TonemapFeature};
use acacia_material::{
    AdvancedRenderingConfig, AdvancedRenderingPlugin, DeferredLightingFeature, GBufferFeature,
};
use acacia_post::{SsaoConfig, VolumetricConfig};
use acacia_render::debug::compiled_pass_names;
use acacia_render::graph::RenderGraph;
use acacia_render::{RenderFeature, RenderPipeline};

/// Build a graph from `app`'s `RenderPipeline`, surrounded by the base GBuffer
/// + lighting + composite passes the advanced features depend on.
fn build_full_graph(app: &App) -> RenderGraph {
    let pipeline = app.world.resource::<RenderPipeline>();

    let mut graph = RenderGraph::new(320, 180);
    let world = World::new();

    GBufferFeature.build(&mut graph, &world);

    // Light buffer required by volumetric_scatter. Provide it upfront so the
    // scatter pass is *capable* of being live; whether the pair survives
    // dead-pass elimination depends on a downstream consumer.
    graph.add_compute_pass("light_cull", |b| {
        b.write_buffer("light_buffer", wgpu::BufferUsages::STORAGE, 4096);
    });

    pipeline.build_graph(&mut graph, &world);

    DeferredLightingFeature.build(&mut graph, &world);
    TonemapFeature::new().build(&mut graph, &world);

    graph.import_texture("swapchain", TextureHandle::PLACEHOLDER);
    CompositeFeature.build(&mut graph, &world);
    graph.set_output("swapchain");
    graph
}

#[test]
fn volumetric_passes_absent_when_volumetric_disabled() {
    let mut app = App::new();
    app.add_plugin(AdvancedRenderingPlugin::with_config(
        AdvancedRenderingConfig {
            ssao: Some(SsaoConfig::default()),
            volumetric: None,
            ..Default::default()
        },
    ));

    let graph = build_full_graph(&app);
    let compiled = graph.compile().expect("graph should compile");
    let names = compiled_pass_names(&graph, &compiled);

    assert!(
        !names.iter().any(|n| n.contains("volumetric")),
        "no volumetric_* passes should be present with volumetric=None, got {names:?}"
    );
    // Sanity: the SSAO pass we did opt into should still be there.
    assert!(
        names.contains(&"ssao"),
        "ssao should be present in the compiled graph, got {names:?}"
    );
}

#[test]
fn no_advanced_features_means_no_volumetric_passes() {
    let mut app = App::new();
    app.add_plugin(AdvancedRenderingPlugin::with_config(
        AdvancedRenderingConfig::default(),
    ));

    let graph = build_full_graph(&app);
    let compiled = graph.compile().expect("graph should compile");
    let names = compiled_pass_names(&graph, &compiled);

    assert!(
        !names.iter().any(|n| n.contains("volumetric")),
        "default AdvancedRenderingConfig must not register any volumetric pass, got {names:?}"
    );
}

#[test]
fn enabling_volumetric_registers_passes_in_pipeline() {
    // Symmetry case: with volumetric Some(_) the plugin DOES register the
    // VolumetricFeature. Whether its passes survive dead-pass elimination is
    // covered by tests in `acacia-post`; here we only confirm registration.
    let mut app = App::new();
    app.add_plugin(AdvancedRenderingPlugin::with_config(
        AdvancedRenderingConfig {
            volumetric: Some(VolumetricConfig::default()),
            ..Default::default()
        },
    ));

    let pipeline = app.world.resource::<RenderPipeline>();
    let registered: Vec<String> = pipeline
        .feature_info()
        .into_iter()
        .map(|info| info.name)
        .collect();
    assert!(
        registered.iter().any(|n| n.contains("Volumetric")),
        "expected a Volumetric feature to be registered, got {registered:?}"
    );
}
