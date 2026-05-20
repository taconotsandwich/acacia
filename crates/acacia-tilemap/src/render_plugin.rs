//! `TilemapRenderPlugin` — registers [`TilemapRenderFeature`] into the
//! active `RenderPipeline` resource.
//!
//! Lives in the same crate as [`TilemapPlugin`] but is a distinct plugin so
//! headless / server builds that don't initialise the GPU pipeline can opt
//! out by bundling only the data plugin. Mirrors the
//! `SpritePlugin` / `SpriteRenderPlugin` split.

use acacia_app::{App, Plugin};
use acacia_render::RenderPipeline;

use crate::render_feature::TilemapRenderFeature;

pub struct TilemapRenderPlugin;

impl Plugin for TilemapRenderPlugin {
    fn build(&self, app: &mut App) {
        if let Some(pipeline) = app.world.get_resource_mut::<RenderPipeline>() {
            pipeline.add_feature(Box::new(TilemapRenderFeature));
        } else {
            tracing::warn!(
                "TilemapRenderPlugin: RenderPipeline resource missing; tilemap render feature \
                 not registered"
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn plugin_no_op_without_render_pipeline() {
        let mut app = App::new();
        app.add_plugin(TilemapRenderPlugin);
    }

    #[test]
    fn plugin_registers_feature_when_pipeline_present() {
        let mut app = App::new();
        app.add_resource(RenderPipeline::new());
        app.add_plugin(TilemapRenderPlugin);
        let pipeline = app.world.get_resource::<RenderPipeline>().unwrap();
        let ids: Vec<&'static str> = pipeline.feature_info().iter().map(|i| i.id).collect();
        assert!(
            ids.contains(&"acacia::tilemap"),
            "TilemapRenderPlugin failed to register acacia::tilemap into RenderPipeline; \
             features: {ids:?}"
        );
        assert_eq!(pipeline.feature_count(), 1);
    }
}
