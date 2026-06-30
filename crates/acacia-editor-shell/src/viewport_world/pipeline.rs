use acacia_render::{RenderFeature, RenderPipeline};

pub struct EditorViewportPipeline<'a> {
    pipeline: &'a mut RenderPipeline,
}

impl<'a> EditorViewportPipeline<'a> {
    pub fn new(pipeline: &'a mut RenderPipeline) -> Self {
        Self { pipeline }
    }

    pub fn remove_required_feature(&mut self, feature_id: &str, feature_name: &str) {
        assert!(
            self.pipeline.remove_feature(feature_id),
            "editor viewport pipeline must contain {feature_name}"
        );
    }

    pub fn add_feature(&mut self, feature: Box<dyn RenderFeature>) {
        self.pipeline.add_feature(feature);
    }
}

#[cfg(test)]
mod tests {
    use acacia_render::{PipelineSlot, RenderFeature, RenderGraph};

    use super::*;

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

        fn description(&self) -> &str {
            self.id
        }

        fn requires(&self) -> Vec<PipelineSlot> {
            Vec::new()
        }

        fn produces(&self) -> Vec<PipelineSlot> {
            Vec::new()
        }

        fn build(&self, _graph: &mut RenderGraph, _world: &acacia_ecs::World) {}
    }

    #[test]
    fn viewport_pipeline_removes_and_appends_features() {
        let mut pipeline = RenderPipeline::new();
        pipeline.add_feature(Box::new(TestFeature { id: "old" }));

        {
            let mut editor_pipeline = EditorViewportPipeline::new(&mut pipeline);
            editor_pipeline.remove_required_feature("old", "old feature");
            editor_pipeline.add_feature(Box::new(TestFeature { id: "new" }));
        }

        let ids: Vec<&'static str> = pipeline.feature_info().iter().map(|info| info.id).collect();
        assert_eq!(ids, vec!["new"]);
    }
}
