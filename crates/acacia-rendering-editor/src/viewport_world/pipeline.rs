#[cfg(feature = "rendering2d")]
use std::path::Path;

use acacia_app::App;
use acacia_render::{RenderFeature, RenderPipeline};

#[cfg(feature = "rendering2d")]
use super::render2d;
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

    #[cfg(feature = "rendering2d")]
    pub fn insert_feature_in_canonical_order(&mut self, feature: Box<dyn RenderFeature>) {
        acacia_render::config::insert_feature_in_canonical_order(self.pipeline, feature);
    }

    #[cfg(feature = "rendering2d")]
    pub fn insert_feature(&mut self, index: usize, feature: Box<dyn RenderFeature>) {
        self.pipeline.insert_feature(index, feature);
    }

    #[cfg(feature = "rendering2d")]
    pub fn remove_feature(&mut self, feature_id: &str) -> bool {
        self.pipeline.remove_feature(feature_id)
    }

    #[cfg(feature = "rendering2d")]
    pub fn feature_index(&self, feature_id: &str) -> Option<usize> {
        self.pipeline.feature_index(feature_id)
    }

    #[cfg(feature = "rendering2d")]
    pub fn feature_enabled(&self, feature_id: &str) -> Option<bool> {
        self.pipeline
            .feature_info()
            .into_iter()
            .find(|feature| feature.id == feature_id)
            .map(|feature| feature.enabled)
    }

    #[cfg(feature = "rendering2d")]
    pub fn set_feature_enabled(&mut self, feature_id: &str, enabled: bool) {
        self.pipeline.set_feature_enabled(feature_id, enabled);
    }
}

pub(super) fn route_editor_viewport_features_through_composite(app: &mut App) {
    acacia_editor_host::world_view::stages::apply_world_view_stages(app, &WORLD_VIEW_STAGES);
}

/// Draw the `Camera2D` layer where the player of the project at
/// `project_root` draws it.
#[cfg(feature = "rendering2d")]
pub fn place_camera2d_layer(app: &mut App, project_root: &Path) {
    if let Some(pipeline) = app.world.get_resource_mut::<RenderPipeline>() {
        render2d::place_camera2d_layer(&mut EditorViewportPipeline::new(pipeline), project_root);
        super::composition::configure_project_composition(app, project_root);
    }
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
#[cfg(feature = "rendering2d")]
#[linkme::distributed_slice(WORLD_VIEW_STAGES)]
static RENDER2D_REMOVE: WorldViewStage = WorldViewStage {
    package: "acacia-rendering2d",
    order: 20,
    apply: |app| with_pipeline(app, render2d::remove_pipeline_features),
};
#[cfg(feature = "rendering2d")]
#[linkme::distributed_slice(WORLD_VIEW_STAGES)]
static RENDER2D_ADD: WorldViewStage = WorldViewStage {
    package: "acacia-rendering2d",
    order: 60,
    apply: |app| with_pipeline(app, render2d::add_pipeline_features),
};
