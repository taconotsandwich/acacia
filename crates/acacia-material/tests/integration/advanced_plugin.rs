//! Smoke test for [`AdvancedRenderingPlugin`]: build the full advanced render
//! graph from a plugin-registered pipeline and assert that it compiles
//! without cycle or unresolved-resource errors.

use acacia_app::App;
use acacia_gpu::TextureHandle;
use acacia_material::{
    AdvancedRenderingConfig, AdvancedRenderingPlugin, DeferredLightingFeature, GBufferFeature,
};
use acacia_post::{CompositeFeature, SsaoConfig, SsrConfig, TonemapFeature};
use acacia_render::RenderPipeline;
use acacia_render::graph::RenderGraph;

fn base_pipeline() -> RenderPipeline {
    let mut pipeline = RenderPipeline::new();
    pipeline.add_feature(Box::new(GBufferFeature));
    pipeline.add_feature(Box::new(DeferredLightingFeature));
    pipeline.add_feature(Box::new(TonemapFeature::new()));
    pipeline.add_feature(Box::new(CompositeFeature));
    pipeline
}

fn build_graph(app: &App) -> RenderGraph {
    let mut graph = RenderGraph::new(1920, 1080);
    graph.import_texture("swapchain", TextureHandle::PLACEHOLDER);
    app.world
        .resource::<RenderPipeline>()
        .build_graph(&mut graph, &app.world);
    graph.set_output("swapchain");
    graph
}

#[test]
fn plugin_with_all_features_compiles_advanced_graph() {
    let mut app = App::new();
    app.add_resource(base_pipeline());
    app.add_plugin(AdvancedRenderingPlugin::with_config(
        AdvancedRenderingConfig {
            ssao: Some(SsaoConfig::default()),
            ssr: Some(SsrConfig::default()),
            decals: true,
            ..Default::default()
        },
    ));

    let graph = build_graph(&app);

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
    let ssr = position("ssr").expect("ssr missing");
    let tonemap = position("tonemap").expect("tonemap missing");
    let composite = position("composite").expect("composite missing");
    assert!(
        !names.contains(&"ssr_composite"),
        "SSR must not add a final-colour blend: {names:?}"
    );

    assert!(gbuffer < depth_copy, "gbuffer must precede depth_copy");
    assert!(depth_copy < ssao, "depth_copy must precede ssao");
    assert!(decals < ssao, "decals must precede ssao");
    assert!(ssao < ssao_blur, "ssao must precede ssao_blur");
    assert!(decals < lighting, "decals must precede deferred_lighting");
    assert!(
        ssr < lighting && lighting < tonemap && tonemap < composite,
        "SSR incoming radiance must precede opaque lighting and tonemapping: {names:?}"
    );
}

#[test]
fn plugin_registers_expected_feature_count() {
    let mut app = App::new();
    app.add_resource(base_pipeline());
    app.add_plugin(AdvancedRenderingPlugin::with_config(
        AdvancedRenderingConfig {
            ssao: Some(SsaoConfig::default()),
            ssr: Some(SsrConfig::default()),
            decals: true,
            ..Default::default()
        },
    ));

    // Four base features plus depth_copy, ssao, decals, and SSR.
    let advanced = app.world.resource::<RenderPipeline>();
    assert_eq!(advanced.feature_count(), 8);

    let ids: Vec<&'static str> = advanced
        .feature_info()
        .into_iter()
        .map(|info| info.id)
        .collect();
    assert!(ids.contains(&"acacia::depth_copy"));
    assert!(ids.contains(&"acacia::ssao"));
    assert!(ids.contains(&"acacia::decals"));
    assert!(ids.contains(&"acacia::ssr"));
}

#[test]
fn ssao_only_omits_unconfigured_advanced_passes() {
    let mut app = App::new();
    app.add_resource(base_pipeline());
    app.add_plugin(AdvancedRenderingPlugin::with_config(
        AdvancedRenderingConfig {
            ssao: Some(SsaoConfig::default()),
            ..Default::default()
        },
    ));

    let graph = build_graph(&app);

    let compiled = graph
        .compile()
        .expect("graph without volumetrics should compile");
    let names = acacia_render::debug::compiled_pass_names(&graph, &compiled);

    assert!(!names.contains(&"ssr"), "SSR should be absent");
    assert!(!names.contains(&"decals"), "decals should be absent");
    assert!(names.contains(&"ssao"), "ssao should still be present");
}
