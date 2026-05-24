//! Smoke test for [`AdvancedRenderingPlugin`]: build the full advanced render
//! graph from a plugin-registered pipeline and assert that it compiles
//! without cycle or unresolved-resource errors.

use acacia_app::App;
use acacia_ecs::World;
use acacia_gpu::TextureHandle;
use acacia_material::{
    AdvancedRenderingConfig, AdvancedRenderingPlugin, CompositeFeature, DeferredLightingFeature,
    GBufferFeature, TonemapFeature,
};
use acacia_post::{HiZConfig, SsaoConfig, SsrConfig, VolumetricConfig};
use acacia_render::feature::RenderFeature;
use acacia_render::graph::RenderGraph;
use acacia_render::RenderPipeline;

/// Build a graph populated with the base GBuffer/lighting/composite passes
/// that the advanced features chain off of, plus a `light_buffer` producer
/// for the volumetric scatter pass.
fn base_graph() -> (RenderGraph, World) {
    let mut graph = RenderGraph::new(1920, 1080);
    let world = World::new();

    // Volumetrics declares `light_buffer` as a required input; provide it
    // via a dummy producer.
    graph.add_compute_pass("light_cull", |b| {
        b.write_buffer("light_buffer", wgpu::BufferUsages::STORAGE, 65536);
    });

    GBufferFeature.build(&mut graph, &world);

    (graph, world)
}

fn finish_graph(graph: &mut RenderGraph, world: &World) {
    DeferredLightingFeature.build(graph, world);
    TonemapFeature::new().build(graph, world);

    graph.import_texture("swapchain", TextureHandle::PLACEHOLDER);
    CompositeFeature.build(graph, world);
    graph.set_output("swapchain");
}

#[test]
fn plugin_with_all_features_compiles_advanced_graph() {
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

    let (mut graph, world) = base_graph();
    let pipeline = app.world.resource::<RenderPipeline>();
    pipeline.build_graph(&mut graph, &world);
    finish_graph(&mut graph, &world);

    let compiled = graph
        .compile()
        .expect("advanced render graph should compile cleanly");

    let names = acacia_render::debug::compiled_pass_names(&graph, &compiled);

    let position = |needle: &'static str| names.iter().position(|&name| name == needle);

    let gbuffer = position("gbuffer").expect("gbuffer missing");
    let depth_copy = position("depth_copy").expect("depth_copy missing");
    let ssao = position("ssao").expect("ssao missing");
    let ssao_blur = position("ssao_blur").expect("ssao_blur missing");
    let decals = position("decals").expect("decals missing");
    let lighting = position("deferred_lighting").expect("deferred_lighting missing");

    assert!(gbuffer < depth_copy, "gbuffer must precede depth_copy");
    assert!(depth_copy < ssao, "depth_copy must precede ssao");
    assert!(ssao < ssao_blur, "ssao must precede ssao_blur");
    assert!(decals < lighting, "decals must precede deferred_lighting");

    // hiz_build is registered by the plugin but has no consumer in this
    // minimal test fixture, so dead-pass elimination strips it from the
    // compiled graph. The plugin_registers_expected_feature_count test
    // covers presence in the pipeline.
    assert!(
        names.contains(&"volumetric_scatter"),
        "volumetric_scatter missing: {names:?}"
    );
    assert!(
        names.contains(&"volumetric_integrate"),
        "volumetric_integrate missing: {names:?}"
    );
    assert!(names.contains(&"ssr"), "ssr missing: {names:?}");
}

#[test]
fn plugin_registers_expected_feature_count() {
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

    // depth_copy + hiz + ssao + decals + volumetric + ssr.
    let advanced = app.world.resource::<RenderPipeline>();
    assert_eq!(advanced.feature_count(), 6);

    let ids: Vec<&'static str> = advanced
        .feature_info()
        .into_iter()
        .map(|info| info.id)
        .collect();
    assert!(ids.contains(&"acacia::depth_copy"));
    assert!(ids.contains(&"acacia::hiz_build"));
    assert!(ids.contains(&"acacia::ssao"));
    assert!(ids.contains(&"acacia::decals"));
    assert!(ids.contains(&"acacia::volumetric"));
    assert!(ids.contains(&"acacia::ssr"));
}

#[test]
fn disabled_volumetric_omits_volumetric_passes_from_graph() {
    let mut app = App::new();
    app.add_plugin(AdvancedRenderingPlugin::with_config(
        AdvancedRenderingConfig {
            ssao: Some(SsaoConfig::default()),
            ..Default::default()
        },
    ));

    let (mut graph, world) = base_graph();
    let pipeline = app.world.resource::<RenderPipeline>();
    pipeline.build_graph(&mut graph, &world);
    finish_graph(&mut graph, &world);

    let compiled = graph
        .compile()
        .expect("graph without volumetrics should compile");
    let names = acacia_render::debug::compiled_pass_names(&graph, &compiled);

    assert!(
        !names.contains(&"volumetric_scatter"),
        "volumetric_scatter should be absent"
    );
    assert!(
        !names.contains(&"volumetric_integrate"),
        "volumetric_integrate should be absent"
    );
    assert!(names.contains(&"ssao"), "ssao should still be present");
}
