//! `SpriteRenderPlugin` — registers the 2D sprite render feature into the
//! render pipeline.
//!
//! Lives in the same crate as the data foundation (`SpritePlugin`) but is a
//! distinct plugin so headless / server builds that don't initialise the GPU
//! pipeline can opt out by bundling only `SpritePlugin`.

use acacia_app::{App, Plugin};
use acacia_render::RenderPipeline;

use crate::atlas_upload::register_atlas_upload_system;
use crate::frame_prep::register_frame_prep_system;
use crate::render_feature::SpriteRenderFeature;
use crate::render_resources::register_lazy_init_system;
use crate::view_uniform::register_view_uniform_system;

/// Adds `SpriteRenderFeature` to the active `RenderPipeline` resource (if
/// present) and registers the lazy-init system that builds the cached GPU
/// `SpriteRenderResources` once `GpuDevice` is available. Both are no-ops
/// when their prerequisites are missing — safe to bundle unconditionally.
pub struct SpriteRenderPlugin;

impl Plugin for SpriteRenderPlugin {
    fn build(&self, app: &mut App) {
        if let Some(pipeline) = app.world.get_resource_mut::<RenderPipeline>() {
            pipeline.add_feature(Box::new(SpriteRenderFeature::default()));
        } else {
            tracing::warn!(
                "SpriteRenderPlugin: RenderPipeline resource missing; sprite render feature not registered"
            );
        }
        register_lazy_init_system(app);
        register_view_uniform_system(app);
        register_atlas_upload_system(app);
        register_frame_prep_system(app);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn plugin_no_op_without_render_pipeline() {
        let mut app = App::new();
        app.add_plugin(SpriteRenderPlugin);
    }

    #[test]
    fn plugin_registers_feature_when_pipeline_present() {
        let mut app = App::new();
        app.add_resource(RenderPipeline::new());
        app.add_plugin(SpriteRenderPlugin);
        let pipeline = app.world.get_resource::<RenderPipeline>().unwrap();
        let ids: Vec<&'static str> = pipeline.feature_info().iter().map(|i| i.id).collect();
        assert!(
            ids.contains(&"acacia::sprite"),
            "SpriteRenderPlugin failed to register acacia::sprite into RenderPipeline; \
             features: {ids:?}"
        );
        assert_eq!(pipeline.feature_count(), 1);
    }
}
