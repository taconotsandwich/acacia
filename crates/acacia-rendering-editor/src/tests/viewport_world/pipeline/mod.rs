use acacia_render::{AcaciaRenderFeature, PipelineSlot, engine::RhiRenderGraph};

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

    fn description(&self) -> &str {
        self.id
    }

    fn add_passes(&self, _graph: &mut acacia_render::RenderGraph, _ctx: &acacia_render::RenderGraphContext<'_>) {}
}

impl acacia_render::engine::NativeRenderFeature for TestFeature {
    fn requires(&self) -> Vec<PipelineSlot> {
        Vec::new()
    }

    fn produces(&self) -> Vec<PipelineSlot> {
        Vec::new()
    }
}

#[test]
fn viewport_pipeline_removes_and_appends_features() {
    let mut pipeline = AcaciaRenderer::new();
    pipeline.add_feature(Box::new(TestFeature { id: "old" }));

    {
        let mut editor_pipeline = EditorViewportPipeline::new(&mut pipeline);
        editor_pipeline.remove_required_feature("old", "old feature");
        editor_pipeline.add_feature(Box::new(TestFeature { id: "new" }));
    }

    let ids: Vec<&'static str> = pipeline.feature_info().iter().map(|info| info.id).collect();
    assert_eq!(ids, vec!["new"]);
}
