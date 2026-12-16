use acacia_render::feature::AcaciaRenderFeature;

use super::*;

struct TestFeature {
    id: &'static str,
}

impl AcaciaRenderFeature for TestFeature {
    fn id(&self) -> &'static str {
        self.id
    }

    fn name(&self) -> &str {
        self.id
    }

    fn build(&self, _graph: &mut RenderGraph, _world: &World) {}
}

#[test]
fn feature_declares_depth_and_color_slots() {
    let feature = AcaciaLineRenderFeature::new();

    assert_eq!(feature.id(), LINE_RENDER_FEATURE_ID);
    assert_eq!(feature.target(), LINE_COLOR_TARGET);
    assert!(feature.requires().is_empty());
    assert_eq!(
        feature.produces(),
        vec![
            PipelineSlot::Color(LINE_COLOR_TARGET.to_string()),
            PipelineSlot::Depth(LINE_DEPTH_TARGET.to_string()),
        ]
    );
}

#[test]
fn feature_builds_color_and_depth_attachments() {
    let world = World::new();
    let mut graph = RenderGraph::new(64, 64);

    AcaciaLineRenderFeature::new().build(&mut graph, &world);

    assert_eq!(graph.pass_count(), 1);
    assert!(graph.has_resource(LINE_COLOR_TARGET));
    assert!(graph.has_resource(LINE_DEPTH_TARGET));
}

#[test]
fn registration_inserts_before_tonemap() {
    let mut world = World::new();
    world.insert_resource(LineRenderTarget::default());
    let mut pipeline = AcaciaRenderPipeline::new();
    pipeline.add_feature(Box::new(TestFeature { id: "opaque" }));
    pipeline.add_feature(Box::new(TestFeature { id: TONEMAP_FEATURE_ID }));
    pipeline.add_feature(Box::new(TestFeature {
        id: COMPOSITE_FEATURE_ID,
    }));
    world.insert_resource(pipeline);

    ensure_line_render_feature(&mut world);

    let info = world.resource::<AcaciaRenderPipeline>().feature_info();
    let ids: Vec<_> = info.iter().map(|feature| feature.id).collect();
    assert_eq!(
        ids,
        vec![
            "opaque",
            LINE_RENDER_FEATURE_ID,
            TONEMAP_FEATURE_ID,
            COMPOSITE_FEATURE_ID
        ]
    );
}

#[test]
fn registration_inserts_before_temporal_aa() {
    let mut world = World::new();
    world.insert_resource(LineRenderTarget::default());
    let mut pipeline = AcaciaRenderPipeline::new();
    for id in [
        "opaque",
        TEMPORAL_AA_FEATURE_ID,
        TONEMAP_FEATURE_ID,
        COMPOSITE_FEATURE_ID,
    ] {
        pipeline.add_feature(Box::new(TestFeature { id }));
    }
    world.insert_resource(pipeline);

    ensure_line_render_feature(&mut world);

    // The resolve publishes the scene colour tone mapping reads: lines
    // drawn into `hdr` after it would not reach the screen.
    let info = world.resource::<AcaciaRenderPipeline>().feature_info();
    let ids: Vec<_> = info.iter().map(|feature| feature.id).collect();
    assert_eq!(
        ids,
        vec![
            "opaque",
            LINE_RENDER_FEATURE_ID,
            TEMPORAL_AA_FEATURE_ID,
            TONEMAP_FEATURE_ID,
            COMPOSITE_FEATURE_ID
        ]
    );
}

#[test]
fn registration_is_idempotent() {
    let mut world = World::new();
    world.insert_resource(LineRenderTarget::default());
    world.insert_resource(AcaciaRenderPipeline::new());

    ensure_line_render_feature(&mut world);
    ensure_line_render_feature(&mut world);

    assert_eq!(world.resource::<AcaciaRenderPipeline>().feature_count(), 1);
}

#[test]
fn standalone_line_pipeline_validates() {
    let mut pipeline = AcaciaRenderPipeline::new();
    pipeline.add_feature(Box::new(AcaciaLineRenderFeature::new()));

    assert!(pipeline.validate().is_ok());
}
