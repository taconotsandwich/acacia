use acacia_app::App;
use acacia_render::{RenderFeature, RenderPipeline};

use super::render3d;
use acacia_editor_host::world_view::stages::{WORLD_VIEW_STAGES, WorldViewStage};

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

pub(super) fn route_editor_viewport_features_through_composite(app: &mut App) {
    acacia_editor_host::world_view::stages::apply_world_view_stages(app, &WORLD_VIEW_STAGES);
}

#[cfg(test)]
#[path = "../tests/viewport_world/pipeline/mod.rs"]
mod tests;

fn with_pipeline(app: &mut App, apply: impl FnOnce(&mut EditorViewportPipeline<'_>)) {
    if let Some(pipeline) = app.world.get_resource_mut::<RenderPipeline>() {
        apply(&mut EditorViewportPipeline::new(pipeline));
    }
}

#[linkme::distributed_slice(WORLD_VIEW_STAGES)]
static RENDER3D_REMOVE: WorldViewStage = WorldViewStage {
    package: "acacia-rendering3d",
    order: 30,
    apply: |app| with_pipeline(app, render3d::remove_pipeline_features),
};
#[linkme::distributed_slice(WORLD_VIEW_STAGES)]
static TONEMAP: WorldViewStage = WorldViewStage {
    package: "acacia-rendering3d",
    order: 40,
    apply: |app| with_pipeline(app, render3d::add_tonemap_feature),
};
#[linkme::distributed_slice(WORLD_VIEW_STAGES)]
static COMPOSITE: WorldViewStage = WorldViewStage {
    package: "acacia-rendering3d",
    order: 80,
    apply: |app| with_pipeline(app, render3d::add_composite_feature),
};
