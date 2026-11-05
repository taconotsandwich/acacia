use acacia_app::{App, Plugin};
use acacia_ecs::Phase;
use acacia_render2d::RenderDrawRegistry2D;

use crate::atlas_upload::register_tilemap_atlas_upload_system;
use crate::frame_prep::{
    TilemapFramePrepScratch, TilemapPreparedFrame, prepare_tilemap_frame_system,
};
use crate::gpu_frame::{TilemapGpuPreparedFrame, upload_tilemap_gpu_frame_system};
use crate::render_contributor::TILEMAP_DRAW_CONTRIBUTOR;
use crate::render_resources::register_lazy_init_system;

/// Registers tilemap frame preparation and contributes tile draws to the one
/// render2d-owned painter pass. It never installs a second render feature.
pub struct TilemapRenderPlugin;

impl Plugin for TilemapRenderPlugin {
    fn build(&self, app: &mut App) {
        if app.world.get_resource::<RenderDrawRegistry2D>().is_none() {
            app.add_resource(RenderDrawRegistry2D::new());
        }
        app.world
            .resource_mut::<RenderDrawRegistry2D>()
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
#[path = "tests/render_plugin/mod.rs"]
mod tests;
