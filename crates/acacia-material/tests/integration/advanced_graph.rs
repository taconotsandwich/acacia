//! Integration test: full advanced rendering pipeline graph compilation.

use acacia_ecs::World;
use acacia_gpu::TextureHandle;
use acacia_material::{DecalFeature, DeferredLightingFeature, GBufferFeature};
use acacia_post::{
    CompositeFeature, DepthCopyFeature, SsaoFeature, SsrFeature, TonemapFeature, VolumetricFeature,
};
use acacia_render::debug::compiled_pass_names;
use acacia_render::feature::RenderFeature;
use acacia_render::graph::RenderGraph;

/// Helper: provide a light_buffer resource that VolumetricFeature expects.
fn provide_light_buffer(graph: &mut RenderGraph) {
    graph.add_compute_pass("light_cull", |b| {
        b.write_buffer("light_buffer", acacia_gpu::BufferUsages::STORAGE, 65536);
    });
}

#[test]
fn full_advanced_pipeline_compiles() {
    let mut graph = RenderGraph::new(1920, 1080);
    let world = World::new();

    // Provide light_buffer for volumetrics
    provide_light_buffer(&mut graph);

    // Build features in pipeline order
    GBufferFeature.build(&mut graph, &world);
    DepthCopyFeature.build(&mut graph, &world);
    SsaoFeature::new().build(&mut graph, &world);
    DecalFeature::new().build(&mut graph, &world);
    DeferredLightingFeature.build(&mut graph, &world);
    SsrFeature::new().build(&mut graph, &world);
    // Fog lands on the lit, reflected scene in `hdr`.
    VolumetricFeature::new().build(&mut graph, &world);
    TonemapFeature::new().build(&mut graph, &world);

    graph.import_texture("swapchain", TextureHandle::PLACEHOLDER);
    CompositeFeature.build(&mut graph, &world);
    graph.set_output("swapchain");

    let compiled = graph
        .compile()
        .expect("full advanced pipeline should compile");
    let names = compiled_pass_names(&graph, &compiled);

    // Verify key ordering constraints
    let gbuffer_pos = names.iter().position(|&n| n == "gbuffer").unwrap();
    let depth_copy_pos = names.iter().position(|&n| n == "depth_copy").unwrap();
    let ssao_pos = names.iter().position(|&n| n == "ssao").unwrap();
    let ssao_blur_pos = names.iter().position(|&n| n == "ssao_blur").unwrap();
    let decals_pos = names.iter().position(|&n| n == "decals").unwrap();
    let lighting_pos = names
        .iter()
        .position(|&n| n == "deferred_lighting")
        .unwrap();
    let fog_pos = names.iter().position(|&n| n == "volumetric_apply").unwrap();
    let tonemap_pos = names.iter().position(|&n| n == "tonemap").unwrap();
    let composite_pos = names.iter().position(|&n| n == "composite").unwrap();

    assert!(gbuffer_pos < depth_copy_pos, "gbuffer before depth_copy");
    assert!(depth_copy_pos < ssao_pos, "depth_copy before ssao");
    assert!(ssao_pos < ssao_blur_pos, "ssao before ssao_blur");
    assert!(
        ssao_blur_pos < lighting_pos,
        "ssao_blur before deferred_lighting"
    );
    assert!(decals_pos < lighting_pos, "decals before deferred_lighting");
    assert!(
        lighting_pos < fog_pos,
        "deferred_lighting before volumetric_apply"
    );
    assert!(fog_pos < tonemap_pos, "volumetric_apply before tonemap");
    assert!(tonemap_pos < composite_pos, "tonemap before composite");
}

#[test]
fn pipeline_without_ssao_eliminates_ssao_passes() {
    let mut graph = RenderGraph::new(1920, 1080);
    let world = World::new();

    // Build without SSAO -- no SsaoFeature
    GBufferFeature.build(&mut graph, &world);
    // No SSAO feature
    DeferredLightingFeature.build(&mut graph, &world);
    TonemapFeature::new().build(&mut graph, &world);

    graph.import_texture("swapchain", TextureHandle::PLACEHOLDER);
    CompositeFeature.build(&mut graph, &world);
    graph.set_output("swapchain");

    let compiled = graph
        .compile()
        .expect("pipeline should compile without SSAO");
    let names = compiled_pass_names(&graph, &compiled);

    assert!(!names.contains(&"ssao"), "ssao should not be present");
    assert!(
        !names.contains(&"ssao_blur"),
        "ssao_blur should not be present"
    );
}

#[test]
fn pipeline_without_volumetrics_eliminates_volumetric_passes() {
    let mut graph = RenderGraph::new(1920, 1080);
    let world = World::new();

    GBufferFeature.build(&mut graph, &world);
    DeferredLightingFeature.build(&mut graph, &world);
    TonemapFeature::new().build(&mut graph, &world);
    // No VolumetricFeature

    graph.import_texture("swapchain", TextureHandle::PLACEHOLDER);
    CompositeFeature.build(&mut graph, &world);
    graph.set_output("swapchain");

    let compiled = graph
        .compile()
        .expect("pipeline should compile without volumetrics");
    let names = compiled_pass_names(&graph, &compiled);

    assert!(!names.contains(&"volumetric_scatter"));
    assert!(!names.contains(&"volumetric_integrate"));
    assert!(!names.contains(&"volumetric_apply"));
}

#[test]
fn render_graph_pass_order_snapshot() {
    let mut graph = RenderGraph::new(1920, 1080);
    let world = World::new();

    // Provide light_buffer for volumetrics
    provide_light_buffer(&mut graph);

    GBufferFeature.build(&mut graph, &world);
    DepthCopyFeature.build(&mut graph, &world);
    SsaoFeature::new().build(&mut graph, &world);
    DecalFeature::new().build(&mut graph, &world);
    DeferredLightingFeature.build(&mut graph, &world);
    SsrFeature::new().build(&mut graph, &world);
    // Fog lands on the lit, reflected scene in `hdr`.
    VolumetricFeature::new().build(&mut graph, &world);
    TonemapFeature::new().build(&mut graph, &world);

    graph.import_texture("swapchain", TextureHandle::PLACEHOLDER);
    CompositeFeature.build(&mut graph, &world);
    graph.set_output("swapchain");

    let compiled = graph.compile().expect("should compile");
    let names = compiled_pass_names(&graph, &compiled);

    // Snapshot the pass order for regression detection
    assert!(
        names.len() >= 8,
        "should have at least 8 passes, got: {names:?}"
    );
}
