use acacia_app::App;
use acacia_render::{AcaciaRenderFeature, AcaciaRenderer};

pub struct EditorViewportPipeline<'a> {
    pipeline: &'a mut AcaciaRenderer,
}

impl<'a> EditorViewportPipeline<'a> {
    pub fn new(pipeline: &'a mut AcaciaRenderer) -> Self {
        Self { pipeline }
    }

    pub fn remove_required_feature(&mut self, feature_id: &str, feature_name: &str) {
        assert!(
            self.pipeline.remove_feature(feature_id),
            "editor viewport pipeline must contain {feature_name}"
        );
    }

    pub fn add_feature(&mut self, feature: Box<dyn acacia_render::engine::NativeRenderFeature>) {
        self.pipeline.add_feature(feature);
    }
}

pub(super) fn route_editor_viewport_features_through_composite(app: &mut App) {
    acacia_editor_host::world_view::stages::apply_world_view_stages(
        app,
        acacia_editor_protocol::editor_registry().entries::<acacia_editor_host::world_view::stages::WorldViewStage>(),
    );
}

#[cfg(test)]
#[path = "../tests/viewport_world/pipeline/mod.rs"]
mod tests;
