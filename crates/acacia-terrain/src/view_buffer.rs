//! Per-output view uniform population for terrain.
//!
//! The existing render-output preparer runs after the driver resolves the
//! output view. Drawing uses its jittered projection, culling uses its
//! unjittered projection, and the canonical drawing-camera resolver owns pose.
//! Streamed view storage still avoids writes for an unchanged view.

use acacia_ecs::{IncludeInactive, World};
use acacia_gpu::GpuDevice;
use acacia_render::{CurrentRenderView, RenderViewSpace};
use acacia_render3d::{Frustum, render_camera3d};
use bytemuck::Zeroable;
use glam::Vec3;

use crate::components::Terrain3D;
use crate::grid_mesh::rendered_base_resolution;
use crate::pipeline::ViewUniform;
use crate::render_resources::TerrainRenderResources;

/// Stream the view of the current output, or a zero view without a 3D camera.
/// The render driver invokes this through `RenderOutputPreparers`.
pub fn prepare_terrain_view_uniform_system(world: &mut World) {
    let Some(gpu) = world.get_resource::<GpuDevice>().map(|gpu| gpu.clone()) else {
        return;
    };
    let uniform = active_camera_view_uniform(world).unwrap_or_else(ViewUniform::zeroed);
    let Some(resources) = world.get_resource_mut::<TerrainRenderResources>() else {
        return;
    };
    if let Err(error) = resources.stream_view(&gpu, &uniform) {
        tracing::warn!(%error, "failed to update terrain view buffer");
    }
}

/// The drawing output's unjittered frustum, or the canonical camera's when
/// no output view is present. A 2D output has no terrain frustum.
pub fn active_camera_frustum(world: &World) -> Option<Frustum> {
    if let Some(view) = world.get_resource::<CurrentRenderView>() {
        return (view.space == RenderViewSpace::World3D)
            .then(|| Frustum::from_view_proj(view.unjittered_view_projection));
    }
    render_camera3d(world).map(|(_, camera, transform)| camera.frustum(&transform))
}

/// The canonical drawing camera's position, or zero without a 3D view.
pub fn active_camera_world_position(world: &World) -> Vec3 {
    if world
        .get_resource::<CurrentRenderView>()
        .is_some_and(|view| view.space != RenderViewSpace::World3D)
    {
        return Vec3::ZERO;
    }
    render_camera3d(world).map_or(Vec3::ZERO, |(_, _, transform)| transform.position)
}

/// `PreRender` system: walk every [`Terrain3D`] entity and ensure
/// [`TerrainRenderResources::grid_mesh_for`] has cached an index
/// buffer for that terrain's `clipmap_base_resolution`.
///
/// Runs before the render-graph executes so the GBuffer / Shadow /
/// Debug execute closures (which only have `&World` access) can read
/// the cache by immutable lookup. No-op without `GpuDevice` or
/// without `TerrainRenderResources`.
pub fn prepare_terrain_grid_meshes_system(world: &mut World) {
    if world.get_resource::<GpuDevice>().is_none() {
        return;
    }
    if world.get_resource::<TerrainRenderResources>().is_none() {
        return;
    }

    // Collect resolutions before mutably borrowing the resource cache
    // — querying components and mutating a resource simultaneously
    // would conflict on the world.
    let mut needed: Vec<u32> = Vec::new();
    world.query_each::<&Terrain3D, IncludeInactive, ()>(|(_, terrain)| {
        let res = rendered_base_resolution(terrain.clipmap_base_resolution);
        if !needed.contains(&res) {
            needed.push(res);
        }
    });
    if needed.is_empty() {
        return;
    }

    let gpu = world
        .get_resource::<GpuDevice>()
        .expect("checked above")
        .clone();
    let resources = world.resource_mut::<TerrainRenderResources>();
    for res in needed {
        if let Err(error) = resources.grid_mesh_for(&gpu, res) {
            tracing::warn!(%error, resolution = res, "failed to build terrain grid mesh");
        }
    }
}

/// Resolve the drawing camera's pose and the output's jittered projection.
fn active_camera_view_uniform(world: &World) -> Option<ViewUniform> {
    let view = world.get_resource::<CurrentRenderView>();
    if view
        .as_ref()
        .is_some_and(|view| view.space != RenderViewSpace::World3D)
    {
        return None;
    }
    let (_, camera, transform) = render_camera3d(world)?;
    let view_projection = view.map_or_else(
        || camera.projection_matrix() * camera.view_matrix(&transform),
        |view| view.view_projection,
    );
    let position = transform.position;
    Some(ViewUniform {
        view_projection: view_projection.to_cols_array_2d(),
        camera_world: [position.x, position.y, position.z, 1.0],
    })
}

// ---------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------

#[cfg(test)]
#[path = "tests/view_buffer/mod.rs"]
mod tests;
