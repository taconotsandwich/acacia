#[cfg(feature = "editor-package-acacia-rendering2d")]
use std::path::Path;

use acacia_app::App;
use acacia_render::{RenderFeature, RenderPipeline};

#[cfg(feature = "editor-package-acacia-rendering2d")]
use super::render2d;
use super::render3d;
#[cfg(feature = "editor-package-acacia-tilemap")]
use super::tilemap;
#[cfg(feature = "editor-package-acacia-ui")]
use super::ui;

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

    #[cfg(feature = "editor-package-acacia-rendering2d")]
    pub fn insert_feature_in_canonical_order(&mut self, feature: Box<dyn RenderFeature>) {
        acacia_render::config::insert_feature_in_canonical_order(self.pipeline, feature);
    }

    #[cfg(feature = "editor-package-acacia-rendering2d")]
    pub fn insert_feature(&mut self, index: usize, feature: Box<dyn RenderFeature>) {
        self.pipeline.insert_feature(index, feature);
    }

    #[cfg(feature = "editor-package-acacia-rendering2d")]
    pub fn remove_feature(&mut self, feature_id: &str) -> bool {
        self.pipeline.remove_feature(feature_id)
    }

    #[cfg(feature = "editor-package-acacia-rendering2d")]
    pub fn feature_index(&self, feature_id: &str) -> Option<usize> {
        self.pipeline.feature_index(feature_id)
    }

    #[cfg(feature = "editor-package-acacia-rendering2d")]
    pub fn feature_enabled(&self, feature_id: &str) -> Option<bool> {
        self.pipeline
            .feature_info()
            .into_iter()
            .find(|feature| feature.id == feature_id)
            .map(|feature| feature.enabled)
    }

    #[cfg(feature = "editor-package-acacia-rendering2d")]
    pub fn set_feature_enabled(&mut self, feature_id: &str, enabled: bool) {
        self.pipeline.set_feature_enabled(feature_id, enabled);
    }
}

pub(super) fn route_editor_viewport_features_through_composite(app: &mut App) {
    let Some(pipeline) = app.world.get_resource_mut::<RenderPipeline>() else {
        return;
    };
    let mut pipeline = EditorViewportPipeline::new(pipeline);
    #[cfg(feature = "editor-package-acacia-tilemap")]
    tilemap::remove_pipeline_features(&mut pipeline);
    #[cfg(feature = "editor-package-acacia-rendering2d")]
    render2d::remove_pipeline_features(&mut pipeline);
    render3d::remove_pipeline_features(&mut pipeline);

    render3d::add_tonemap_feature(&mut pipeline);
    #[cfg(feature = "editor-package-acacia-tilemap")]
    tilemap::add_pipeline_features(&mut pipeline);
    #[cfg(feature = "editor-package-acacia-rendering2d")]
    render2d::add_pipeline_features(&mut pipeline);
    #[cfg(feature = "editor-package-acacia-ui")]
    ui::add_pipeline_features(&mut pipeline);
    render3d::add_composite_feature(&mut pipeline);
}

/// Draw the `Camera2D` layer where the player of the project at
/// `project_root` draws it.
#[cfg(feature = "editor-package-acacia-rendering2d")]
pub fn place_camera2d_layer(app: &mut App, project_root: &Path) {
    if let Some(pipeline) = app.world.get_resource_mut::<RenderPipeline>() {
        render2d::place_camera2d_layer(&mut EditorViewportPipeline::new(pipeline), project_root);
        super::composition::configure_project_composition(app, project_root);
    }
}

#[cfg(test)]
#[path = "../tests/viewport_world/pipeline/mod.rs"]
mod tests;
