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
//! --test snapshot_render_graph_topology` to bless intentional churn.

use acacia_app::App;
use acacia_ecs::World;
use acacia_gpu::TextureHandle;
use acacia_material::{
    AdvancedRenderingConfig, AdvancedRenderingPlugin, CompositeFeature, DeferredLightingFeature,
    GBufferFeature, TonemapFeature,
};
use acacia_post::{HiZConfig, SsaoConfig, SsrConfig, VolumetricConfig};
use acacia_render::debug::compiled_pass_names;
use acacia_render::graph::RenderGraph;
use acacia_render::{RenderFeature, RenderPipeline};

/// Builds the full advanced-rendering graph end-to-end:
///
///   * `light_cull` (stub) → produces `light_buffer` so the volumetric
///     scatter pass has a producer it can read.
///   * `gbuffer` writes albedo/normal/metallic_roughness/depth/motion.
///   * The advanced pass set added by `AdvancedRenderingPlugin`.
///   * `deferred_lighting` is the natural downstream consumer of
///     `ao_blurred` (SSAO) and `volumetric_result` (volumetric_integrate);
///     `ssr_composite` is the natural consumer of `ssr_result`. Adding
///     `deferred_lighting` + `tonemap` therefore keeps the entire advanced
///     branch alive through dead-pass elimination, without any synthetic
///     consumers.
///   * `composite` writes to the swapchain.
fn build_full_advanced_graph(app: &App) -> RenderGraph {
    let mut graph = RenderGraph::new(1920, 1080);
    let world = World::new();

    graph.add_compute_pass("light_cull", |b| {
        b.write_buffer("light_buffer", wgpu::BufferUsages::STORAGE, 65536);
    });

    GBufferFeature.build(&mut graph, &world);

    let pipeline = app.world.resource::<RenderPipeline>();
    pipeline.build_graph(&mut graph, &world);

    DeferredLightingFeature.build(&mut graph, &world);
    TonemapFeature::new().build(&mut graph, &world);

    graph.import_texture("swapchain", TextureHandle::PLACEHOLDER);
    CompositeFeature.build(&mut graph, &world);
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
    app.add_plugin(AdvancedRenderingPlugin::with_config(
        AdvancedRenderingConfig {
            ssao: Some(SsaoConfig::default()),
            ssr: Some(SsrConfig::default()),
            volumetric: Some(VolumetricConfig::default()),
            hiz: Some(HiZConfig::default()),
            decals: true,
        },
    ));

    let graph = build_full_advanced_graph(&app);
    let compiled = graph
        .compile()
        .expect("advanced render graph should compile cleanly");
    let names: Vec<String> = compiled_pass_names(&graph, &compiled)
        .into_iter()
        .map(|s| s.to_string())
        .collect();

    insta::assert_json_snapshot!("advanced_pipeline_kahn_sort_order", names);
}
