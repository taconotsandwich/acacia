use acacia_app::{App, Plugin};
use acacia_ecs::Phase;
use acacia_render2d::Render2DDrawRegistry;

use crate::atlas_upload::register_tilemap_atlas_upload_system;
use crate::frame_prep::{
    prepare_tilemap_frame_system, TilemapFramePrepScratch, TilemapPreparedFrame,
};
use crate::gpu_frame::{upload_tilemap_gpu_frame_system, TilemapGpuPreparedFrame};
use crate::render_contributor::TILEMAP_DRAW_CONTRIBUTOR;
use crate::render_resources::register_lazy_init_system;

/// Registers tilemap frame preparation and contributes tile draws to the one
/// render2d-owned painter pass. It never installs a second render feature.
pub struct TilemapRenderPlugin;

impl Plugin for TilemapRenderPlugin {
    fn build(&self, app: &mut App) {
        if app.world.get_resource::<Render2DDrawRegistry>().is_none() {
            app.add_resource(Render2DDrawRegistry::new());
        }
        app.world
            .resource_mut::<Render2DDrawRegistry>()
            .register(TILEMAP_DRAW_CONTRIBUTOR);
        register_tilemap_render_prep(app);
    }
}

fn register_tilemap_render_prep(app: &mut App) {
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

    register_lazy_init_system(app);
    register_tilemap_atlas_upload_system(app);
    app.add_exclusive_system(Phase::PreRender, prepare_tilemap_frame_system);
    app.add_exclusive_system(Phase::PreRender, upload_tilemap_gpu_frame_system);
}

#[cfg(test)]
mod tests {
    use super::*;
    use acacia_render::RenderPipeline;

    #[test]
    fn plugin_registers_one_tilemap_contributor_and_no_render_feature() {
        let mut app = App::new();
        app.add_resource(RenderPipeline::new());
        app.add_plugin(TilemapRenderPlugin);
        app.add_plugin(TilemapRenderPlugin);

        let registry = app.world.resource::<Render2DDrawRegistry>();
        assert!(registry.contains("acacia::tilemap"));
        let pipeline = app.world.resource::<RenderPipeline>();
        assert_eq!(pipeline.feature_count(), 0);
    }

    #[test]
    fn plugin_registers_frame_resources_without_a_gpu() {
        let mut app = App::new();
        app.add_plugin(TilemapRenderPlugin);

        assert!(app.world.get_resource::<TilemapPreparedFrame>().is_some());
        assert!(app
            .world
            .get_resource::<TilemapFramePrepScratch>()
            .is_some());
        assert!(app
            .world
            .get_resource::<TilemapGpuPreparedFrame>()
            .is_some());
    }
}
