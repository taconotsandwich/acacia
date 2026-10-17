use acacia_ecs::World;
use acacia_gpu::api::RenderPass;
use acacia_gpu::{GpuDevice, TextureStore};
use acacia_render2d::{RenderCamera2D, RenderDraw2D, RenderDrawContributor2D, SpriteViewBuffer};

use crate::camera_viewport::camera_viewport;
use crate::frame_prep::{prepare_tilemap_frame, TilemapPreparedFrame};
use crate::gpu_frame::{upload_tilemap_gpu_frame_system, TilemapGpuPreparedFrame};
use crate::render_resources::TilemapRenderResources;

pub const TILEMAP_DRAW_CONTRIBUTOR_ID: &str = "acacia::tilemap";

pub const TILEMAP_DRAW_CONTRIBUTOR: RenderDrawContributor2D = RenderDrawContributor2D::new(
    TILEMAP_DRAW_CONTRIBUTOR_ID,
    collect_tilemap_draws,
    submit_tilemap_draw,
)
.with_prepare(prepare_tilemap_camera_job);

fn prepare_tilemap_camera_job(world: &mut World, camera: &RenderCamera2D) {
    let viewport = camera_viewport(world, camera);
    prepare_tilemap_frame(world, Some(viewport));
    upload_tilemap_gpu_frame_system(world);
}

fn collect_tilemap_draws(world: &World, output: &mut Vec<RenderDraw2D>) {
    let Some(prepared) = world.get_resource::<TilemapPreparedFrame>() else {
        return;
    };
    let Some(gpu_frame) = world.get_resource::<TilemapGpuPreparedFrame>() else {
        return;
    };

    for (draw_index, draw) in gpu_frame.draws().iter().enumerate() {
        if let Some(tilemap) = prepared.tilemaps.get(draw.prepared_index) {
            output.push(RenderDraw2D::new(tilemap.sort_key, draw_index));
        }
    }
}

fn submit_tilemap_draw(
    world: &World,
    pass: &mut RenderPass<'_>,
    _gpu: &GpuDevice,
    _textures: &TextureStore,
    item_index: usize,
    _lit: bool,
) {
    let Some(resources) = world.get_resource::<TilemapRenderResources>() else {
        return;
    };
    let Some(view) = world.get_resource::<SpriteViewBuffer>() else {
        return;
    };
    let Some(frame) = world.get_resource::<TilemapGpuPreparedFrame>() else {
        return;
    };
    let Some(draw) = frame.draws().get(item_index) else {
        return;
    };

    pass.set_pipeline(&resources.pipeline);
    pass.set_bind_group(0, &view.bind_group, &[]);
    pass.set_bind_group(1, draw.info_tiles_bind_group.as_ref(), &[]);
    pass.set_bind_group(2, draw.atlas_bind_group.as_ref(), &[]);
    pass.draw(0..(6 * draw.cell_count), 0..1);
}

#[cfg(test)]
#[path = "tests/render_contributor/mod.rs"]
mod tests;
