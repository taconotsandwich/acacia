//! `TilemapRenderPlugin` — registers [`TilemapRenderFeature`] into the
//! active `RenderPipeline` resource.
//!
//! Lives in the same crate as [`TilemapPlugin`] but is a distinct plugin so
//! headless / server builds that don't initialise the GPU pipeline can opt
//! out by bundling only the data plugin. Mirrors the
//! `SpritePlugin` / `SpriteRenderPlugin` split.
//!
//! # Ordering
//!
//! Add [`TilemapPlugin`](crate::TilemapPlugin) **before** this plugin. Both
//! plugins install exclusive `PreRender` systems, and the scheduler runs
//! them in registration order. The hydration system in `TilemapPlugin`
//! must execute before [`prepare_tilemap_frame_system`] installed here, or
//! the first frame's prep step will see an empty `Tilemap.tiles` and emit
//! a draw list of all-empty cells (self-corrects on the next frame).
//! `acacia::Plugins2D` adds both plugins in the right order; bundling
//! manually requires the call site to honour it.

use acacia_app::{App, Plugin};
use acacia_ecs::Phase;
use acacia_render::RenderPipeline;

use crate::atlas_upload::register_tilemap_atlas_upload_system;
use crate::frame_prep::{
    prepare_tilemap_frame_system, TilemapFramePrepScratch, TilemapPreparedFrame,
};
use crate::gpu_frame::{upload_tilemap_gpu_frame_system, TilemapGpuPreparedFrame};
use crate::render_feature::TilemapRenderFeature;
use crate::render_resources::register_lazy_init_system;

pub struct TilemapRenderPlugin;

impl Plugin for TilemapRenderPlugin {
    fn build(&self, app: &mut App) {
        if let Some(pipeline) = app.world.get_resource_mut::<RenderPipeline>() {
            insert_tilemap_feature(pipeline);
        } else {
            tracing::warn!(
                "TilemapRenderPlugin: RenderPipeline resource missing; tilemap render feature \
                 not registered"
            );
        }
        if app.world.get_resource::<TilemapPreparedFrame>().is_none() {
            app.add_resource(TilemapPreparedFrame::new());
        }
        if app
            .world
            .get_resource::<TilemapFramePrepScratch>()
            .is_none()
        {
            app.add_resource(TilemapFramePrepScratch::new());
        }
        if app
            .world
            .get_resource::<TilemapGpuPreparedFrame>()
            .is_none()
        {
            app.add_resource(TilemapGpuPreparedFrame::new());
        }
        // Lazy GPU pipeline init (EarlyUpdate). Safely no-ops without
        // `GpuDevice` / `RenderTargetSettings`.
        register_lazy_init_system(app);
        // PreRender systems run in registration order. Upload the tileset
        // atlases first so the prep step sees populated GPU texture handles
        // and can emit draw calls on the same frame.
        register_tilemap_atlas_upload_system(app);
        // PreRender so the prepared frame is ready before the render-graph
        // execute walk. Matches `SpriteRenderPlugin::register_frame_prep_system`.
        app.add_exclusive_system(Phase::PreRender, prepare_tilemap_frame_system);
        app.add_exclusive_system(Phase::PreRender, upload_tilemap_gpu_frame_system);
    }
}

fn insert_tilemap_feature(pipeline: &mut RenderPipeline) {
    if let Some(composite_index) = pipeline.feature_index("acacia::composite") {
        let insert_index = pipeline
            .feature_index("acacia::ui_overlay")
            .unwrap_or(composite_index);
        pipeline.insert_feature(
            insert_index,
            Box::new(TilemapRenderFeature::with_target("ldr")),
        );
    } else {
        pipeline.add_feature(Box::new(TilemapRenderFeature::default()));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use acacia_ecs::World;
    use acacia_render::feature::{PipelineSlot, RenderFeature};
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
    fn plugin_no_op_without_render_pipeline() {
        let mut app = App::new();
        app.add_plugin(TilemapRenderPlugin);
    }

    #[test]
    fn plugin_registers_frame_prep_scratch() {
        let mut app = App::new();
        app.add_plugin(TilemapRenderPlugin);
        assert!(app
            .world
            .get_resource::<TilemapFramePrepScratch>()
            .is_some());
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

    #[test]
    fn plugin_targets_ldr_before_ui_when_composite_pipeline_present() {
        let mut pipeline = RenderPipeline::new();
        pipeline.add_feature(Box::new(TestFeature {
            id: "acacia::tonemap",
        }));
        pipeline.add_feature(Box::new(TestFeature {
            id: "acacia::ui_overlay",
        }));
        pipeline.add_feature(Box::new(TestFeature {
            id: "acacia::composite",
        }));

        insert_tilemap_feature(&mut pipeline);

        let info = pipeline.feature_info();
        let ids: Vec<&'static str> = info.iter().map(|feature| feature.id).collect();
        assert_eq!(
            ids,
            vec![
                "acacia::tonemap",
                "acacia::tilemap",
                "acacia::ui_overlay",
                "acacia::composite"
            ]
        );
        let tilemap = info
            .iter()
            .find(|feature| feature.id == "acacia::tilemap")
            .expect("tilemap feature should be registered");
        assert!(tilemap
            .produces
            .contains(&PipelineSlot::Color("ldr".to_string())));
    }
}
