use super::*;
use acacia_gpu::GpuTextureId;
use acacia_post::{CompositeFeature, TonemapFeature};
use acacia_render::debug::compiled_pass_names;

#[test]
fn unlit_feature_requires_nothing() {
    let feature = OpaqueUnlitFeature;
    let requires = feature.requires();
    assert!(requires.is_empty());
}

#[test]
fn unlit_feature_produces_hdr_and_depth() {
    let feature = OpaqueUnlitFeature;
    let produces = feature.produces();
    assert!(produces.contains(&PipelineSlot::Color("hdr".into())));
    assert!(produces.contains(&PipelineSlot::Depth("depth".into())));
}

#[test]
fn frame_graph_pass_order() {
    let mut graph = RenderGraph::new(1920, 1080);
    let world = World::new();

    OpaqueUnlitFeature.build(&mut graph, &world);
    TonemapFeature::new().build(&mut graph, &world);

    graph.import_texture("swapchain", GpuTextureId::PLACEHOLDER);
    CompositeFeature.build(&mut graph, &world);
    graph.set_output("swapchain");

    let compiled = graph.compile().expect("graph should compile");
    let names = compiled_pass_names(&graph, &compiled);
    assert_eq!(names, vec!["unlit_forward", "tonemap", "composite"]);
}

#[test]
fn transparent_feature_adds_its_pass() {
    let mut graph = RenderGraph::new(64, 64);
    let world = World::new();
    OpaqueUnlitFeature.build(&mut graph, &world);
    TransparentFeature.build(&mut graph, &world);
    assert_eq!(
        acacia_render::debug::pass_names(&graph),
        ["unlit_forward", "transparent"]
    );
}

#[test]
fn pipeline_validates_with_pbr_and_unlit() {
    use crate::pbr_features::{DeferredLightingFeature, GBufferFeature};
    let mut pipeline = acacia_render::RenderPipeline::new();
    pipeline.add_feature(Box::new(GBufferFeature));
    pipeline.add_feature(Box::new(DeferredLightingFeature));
    pipeline.add_feature(Box::new(OpaqueUnlitFeature));
    pipeline.add_feature(Box::new(TonemapFeature::new()));
    pipeline.add_feature(Box::new(CompositeFeature));
    assert!(pipeline.validate().is_ok());
}

#[test]
fn no_visible_entities_no_crash() {
    let mut graph = RenderGraph::new(64, 64);
    let world = World::new();

    OpaqueUnlitFeature.build(&mut graph, &world);
    TonemapFeature::new().build(&mut graph, &world);

    graph.import_texture("swapchain", GpuTextureId::PLACEHOLDER);
    CompositeFeature.build(&mut graph, &world);
    graph.set_output("swapchain");

    let compiled = graph.compile().expect("should compile with empty world");
    assert_eq!(compiled.pass_order.len(), 3);
}
