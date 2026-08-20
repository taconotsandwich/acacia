use super::*;
use acacia_ecs::World;
use acacia_render::feature::RenderFeature;
use acacia_render::graph::RenderGraph;

struct TestFeature {
    id: &'static str,
}

impl RenderFeature for TestFeature {
    fn id(&self) -> &'static str {
        self.id
    }

    fn name(&self) -> &str {
        self.id
    }

    fn build(&self, _graph: &mut RenderGraph, _world: &World) {}
}

#[test]
fn ldr_overlay_inserts_before_composite() {
    let mut pipeline = RenderPipeline::new();
    pipeline.add_feature(Box::new(TestFeature {
        id: "acacia::tonemap",
    }));
    pipeline.add_feature(Box::new(TestFeature {
        id: "acacia::composite",
    }));

    insert_ui_overlay_feature(&mut pipeline, "ldr");

    let ids = pipeline
        .feature_info()
        .iter()
        .map(|feature| feature.id)
        .collect::<Vec<_>>();
    assert_eq!(
        ids,
        vec!["acacia::tonemap", "acacia::ui_overlay", "acacia::composite"]
    );
}

#[test]
fn graph_output_overlay_inserts_after_composite() {
    let mut pipeline = RenderPipeline::new();
    pipeline.add_feature(Box::new(TestFeature {
        id: "acacia::render2d",
    }));
    pipeline.add_feature(Box::new(TestFeature {
        id: "acacia::composite",
    }));

    insert_ui_overlay_feature(&mut pipeline, acacia_render::FRAME_TARGET_GRAPH_OUTPUT);

    let ids = pipeline
        .feature_info()
        .iter()
        .map(|feature| feature.id)
        .collect::<Vec<_>>();
    assert_eq!(
        ids,
        vec![
            "acacia::render2d",
            "acacia::composite",
            "acacia::ui_overlay"
        ]
    );
}
