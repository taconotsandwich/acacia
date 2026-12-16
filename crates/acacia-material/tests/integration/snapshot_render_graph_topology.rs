//! Regression snapshot: compiled render-graph topology.
//!
//! > Snapshot of the compiled render graph node order (Kahn's sort output)
//! > for the full advanced pass set. Topology changes in pass registration
//! > must be intentional and reviewed.
//!
//! Lives in `acacia-material` (not `acacia-render`) because the
//! `AdvancedRenderingPlugin` that defines the canonical advanced pass set
//! resides here; `acacia-render` has no dev-dep on `acacia-material` or
//! `acacia-post` (would form a cycle). The snapshot is the ordered list of
//! pass names emitted by Kahn's topological sort, serialised as JSON via
//! `insta::assert_json_snapshot!` (the only structured-output feature
//! enabled for the workspace `insta` dep).
//!
//! Any addition, removal, or reordering of a pass in the advanced pipeline
//! will change this snapshot. Use `cargo insta accept -p acacia-material
//! --test integration` to bless intentional churn.

use acacia_app::App;
use acacia_gpu::GpuTextureId;
use acacia_material::{
    AcaciaDeferredLightingFeature, AcaciaGBufferFeature, AdvancedRenderingConfig, AdvancedRenderingPlugin,
};
use acacia_post::{AcaciaCompositeFeature, AcaciaTonemapFeature, SsaoConfig, SsrConfig};
use acacia_render::AcaciaRenderPipeline;
use acacia_render::debug::compiled_pass_names;
use acacia_render::graph::RenderGraph;

fn base_pipeline() -> AcaciaRenderPipeline {
    let mut pipeline = AcaciaRenderPipeline::new();
    pipeline.add_feature(Box::new(AcaciaGBufferFeature));
    pipeline.add_feature(Box::new(AcaciaDeferredLightingFeature));
    pipeline.add_feature(Box::new(AcaciaTonemapFeature::new()));
    pipeline.add_feature(Box::new(AcaciaCompositeFeature));
    pipeline
}

/// Builds the full advanced-rendering graph end-to-end:
///
///   * `gbuffer` writes albedo/normal/metallic_roughness/depth/motion.
///   * The advanced pass set added by `AdvancedRenderingPlugin`.
///   * `ssr` produces incoming radiance before opaque lighting.
///   * `deferred_lighting` consumes `ao_blurred` (SSAO) and `ssr_result`.
///   * `composite` writes to the swapchain.
fn build_full_advanced_graph(app: &App) -> RenderGraph {
    let mut graph = RenderGraph::new(1920, 1080);

    graph.import_texture("swapchain", GpuTextureId::PLACEHOLDER);
    let pipeline = app.world.resource::<AcaciaRenderPipeline>();
    pipeline.build_graph(&mut graph, &app.world);
    graph.set_output("swapchain");
    graph
}

/// Insta snapshot: Kahn's-sort pass order for the full advanced pipeline.
///
/// The order is deterministic — Kahn's sort is stable when ties are broken by
/// insertion order, which the render graph does in `add_pass` (the pass
/// vector is iterated in registration order). A change to the snapshot
/// always indicates either a pass added/removed, a pass renamed, or a new
/// data dependency that reorders the DAG.
#[test]
fn full_advanced_pipeline_pass_order_snapshot() {
    let mut app = App::new();
    app.add_resource(base_pipeline());
    app.add_plugin(AdvancedRenderingPlugin::with_config(AdvancedRenderingConfig {
        ssao: Some(SsaoConfig::default()),
        ssr: Some(SsrConfig::default()),
        decals: true,
        ..Default::default()
    }));

    let graph = build_full_advanced_graph(&app);
    let compiled = graph.compile().expect("advanced render graph should compile cleanly");
    let names: Vec<String> = compiled_pass_names(&graph, &compiled)
        .into_iter()
        .map(|s| s.to_string())
        .collect();

    insta::assert_json_snapshot!("advanced_pipeline_kahn_sort_order", names);
}
