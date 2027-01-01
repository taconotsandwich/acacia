use acacia_app::{App, Plugin};
use acacia_core::engine::ToGlam;
use acacia_core::{Entity, Rect, Vector2};
use acacia_ecs::{Active, Phase, RenderLayers, Resource, World, WorldTransform2D};
use acacia_gpu::{GpuDevice, TextureStore, api::RenderPass};
use acacia_render::sort_key;
use acacia_render2d::{
    RenderCamera2D, RenderDraw2D, RenderDrawContributor2D, RenderDrawRegistry2D, RenderPassTarget2D, SpriteViewBuffer,
    active_render_camera_2d, camera_2d_target_size, viewport_rect_from_transform,
};
use acacia_shader::ShaderVariantCache;
use glam::Vec2;

use super::render_resources::ShapeRenderResources;
use super::render_upload::prepare_gpu_shapes;
use super::{ShapeMeshCache, Terrain2D};

pub const TERRAIN2D_DRAW_CONTRIBUTOR: RenderDrawContributor2D =
    RenderDrawContributor2D::new("acacia::terrain2d", collect_terrain_draws, submit_terrain_draw)
        .with_prepare(prepare_terrain_camera);

pub struct TerrainRenderPlugin2D;

impl Plugin for TerrainRenderPlugin2D {
    fn build(&self, app: &mut App) {
        if app.world.get_resource::<RenderDrawRegistry2D>().is_none() {
            app.add_resource(RenderDrawRegistry2D::new());
        }
        app.world
            .resource_mut::<RenderDrawRegistry2D>()
            .register(TERRAIN2D_DRAW_CONTRIBUTOR);
        app.add_resource(ShapeRenderFrame::default());
        app.add_exclusive_system(Phase::PreRender, prepare_terrain_frame_system);
    }
}

#[derive(Default)]
pub(super) struct ShapeRenderFrame {
    pub draws: Vec<(Entity, u128)>,
}

impl Resource for ShapeRenderFrame {}

fn prepare_terrain_frame_system(world: &mut World) {
    if let Some(camera) = active_render_camera_2d(world) {
        prepare_terrain_camera(world, &camera);
    } else {
        world.insert_resource(ShapeRenderFrame::default());
        prepare_gpu_shapes(world);
    }
}

fn prepare_terrain_camera(world: &mut World, camera: &RenderCamera2D) {
    let size = camera_2d_target_size(world, &camera.camera);
    let settings = acacia_render2d::Render2DSettings::from_world(world);
    let viewport = viewport_rect_from_transform(&camera.camera, &camera.transform, &size, &settings);
    let mut draws = Vec::new();
    world.query_each::<(
        Entity,
        &Terrain2D,
        &ShapeMeshCache,
        Option<&WorldTransform2D>,
        Option<&RenderLayers>,
    ), Active, ()>(|(entity, terrain, cache, transform, layers)| {
        if cache.mesh.is_empty()
            || !layers
                .copied()
                .unwrap_or_default()
                .intersects(camera.camera.culling_mask().value())
        {
            return;
        }
        let transform = transform.copied().unwrap_or_default();
        if world_bounds(cache.mesh.bounds, &transform).intersects_open(viewport) {
            draws.push((entity, terrain_sort_key(terrain)));
        }
    });
    world.insert_resource(ShapeRenderFrame { draws });
    prepare_gpu_shapes(world);
}

/// The key a terrain draws with outside a sorting group.
pub(super) fn terrain_sort_key(terrain: &Terrain2D) -> u128 {
    sort_key::encode(terrain.sort_layer, true, terrain.sort_order, 0.0, 0, 0)
}

fn world_bounds(bounds: Rect, transform: &WorldTransform2D) -> Rect {
    let affine = transform.to_matrix().to_glam();
    let corners = [
        bounds.min(),
        Vector2::new(bounds.max().x, bounds.min().y),
        bounds.max(),
        Vector2::new(bounds.min().x, bounds.max().y),
    ]
    .map(|point| affine.transform_point2(point.to_glam()));
    acacia_core::engine::rect_between(
        corners.into_iter().fold(Vec2::splat(f32::INFINITY), Vec2::min),
        corners.into_iter().fold(Vec2::splat(f32::NEG_INFINITY), Vec2::max),
    )
}

fn collect_terrain_draws(world: &World, output: &mut Vec<RenderDraw2D>) {
    if let Some(frame) = world.get_resource::<ShapeRenderFrame>() {
        output.extend(
            frame
                .draws
                .iter()
                .enumerate()
                .map(|(index, (entity, key))| RenderDraw2D::new(*key, index).with_entity(*entity)),
        );
    }
}

fn submit_terrain_draw(
    world: &World,
    pass: &mut RenderPass<'_>,
    gpu: &GpuDevice,
    _textures: &TextureStore,
    item_index: usize,
    target: RenderPassTarget2D,
) {
    let Some(frame) = world.get_resource::<ShapeRenderFrame>() else {
        return;
    };
    let Some((entity, _)) = frame.draws.get(item_index) else {
        return;
    };
    let Some(resources) = world.get_resource::<ShapeRenderResources>() else {
        return;
    };
    let Some(shape) = resources.shapes.get(entity) else {
        return;
    };
    let Some(view) = world.get_resource::<SpriteViewBuffer>() else {
        return;
    };
    let Some(shaders) = world.get_resource::<ShaderVariantCache>() else {
        return;
    };
    let Some(pipeline) = resources.pipeline(gpu, shaders.library(), target) else {
        return;
    };
    pass.set_pipeline(&pipeline);
    pass.set_bind_group(0, &view.bind_group, &[]);
    for part in &shape.parts {
        let Some(color) = &part.color else {
            continue;
        };
        if target.lit && part.normal.is_none() {
            continue;
        }
        pass.set_bind_group(1, &part.uniform_bind_group, &[]);
        pass.set_bind_group(2, color, &[]);
        if target.lit {
            pass.set_bind_group(3, part.normal.as_ref().expect("lit normal checked"), &[]);
        }
        pass.set_vertex_buffer(0, part.vertices.slice(..));
        pass.set_index_buffer(part.indices.slice(..), acacia_rhi::IndexFormat::Uint32);
        pass.draw_indexed(0..part.index_count, 0, 0..1);
    }
}

#[cfg(test)]
#[path = "tests/terrain2d_render/mod.rs"]
mod tests;
