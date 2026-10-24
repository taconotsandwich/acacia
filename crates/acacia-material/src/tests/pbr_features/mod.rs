use super::*;
use acacia_gpu::TextureHandle;
use acacia_render::debug::compiled_pass_names;

use acacia_post::{CompositeFeature, TonemapFeature};

#[test]
fn gbuffer_feature_produces_slots() {
    let feature = GBufferFeature;
    let produces = feature.produces();
    assert!(produces.contains(&PipelineSlot::Color("albedo".into())));
    assert!(produces.contains(&PipelineSlot::Color("normal".into())));
    assert!(produces.contains(&PipelineSlot::Color("metallic_roughness".into())));
    assert!(produces.contains(&PipelineSlot::Color("emissive".into())));
    assert!(produces.contains(&PipelineSlot::Color("model".into())));
    assert!(produces.contains(&PipelineSlot::Depth("depth".into())));
    assert!(!produces.contains(&PipelineSlot::Buffer("light_buffer".into())));
}

#[test]
fn deferred_lighting_requires_gbuffer() {
    let feature = DeferredLightingFeature;
    let requires = feature.requires();
    assert!(requires.contains(&PipelineSlot::Color("albedo".into())));
    assert!(requires.contains(&PipelineSlot::Color("normal".into())));
    assert!(requires.contains(&PipelineSlot::Color("metallic_roughness".into())));
    assert!(requires.contains(&PipelineSlot::Color("emissive".into())));
    assert!(requires.contains(&PipelineSlot::Color("model".into())));
    assert!(requires.contains(&PipelineSlot::Depth("depth".into())));
    assert!(requires.contains(&PipelineSlot::Buffer("light_buffer".into())));
}

#[test]
fn deferred_lighting_produces_hdr() {
    let feature = DeferredLightingFeature;
    let produces = feature.produces();
    assert_eq!(produces.len(), 1);
    assert!(produces.contains(&PipelineSlot::Color("hdr".into())));
}

#[test]
fn pipeline_validates_with_pbr_features() {
    let mut pipeline = acacia_render::RenderPipeline::new();
    pipeline.add_feature(Box::new(GBufferFeature));
    pipeline.add_feature(Box::new(DeferredLightingFeature));
    pipeline.add_feature(Box::new(TonemapFeature::new()));
    pipeline.add_feature(Box::new(CompositeFeature));
    assert!(pipeline.validate().is_ok());
}

#[test]
fn deferred_frame_graph_pass_order() {
    let mut graph = RenderGraph::new(1920, 1080);
    let world = World::new();

    GBufferFeature.build(&mut graph, &world);
    DeferredLightingFeature.build(&mut graph, &world);
    TonemapFeature::new().build(&mut graph, &world);

    graph.import_texture("swapchain", TextureHandle::PLACEHOLDER);
    CompositeFeature.build(&mut graph, &world);
    graph.set_output("swapchain");

    let compiled = graph.compile().expect("graph should compile");
    let names = compiled_pass_names(&graph, &compiled);
    assert_eq!(
        names,
        vec![
            "gbuffer",
            "depth_copy",
            "deferred_lighting",
            "tonemap",
            "composite"
        ]
    );
}
