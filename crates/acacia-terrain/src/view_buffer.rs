//! Per-frame view uniform population for the terrain renderer.
//!
//! Spec the design notes §5 ("Render Passes"). The terrain pipelines'
//! group-0 bind group is a single `ViewUniform { view_projection,
//! camera_world }` buffer that the WGSL vertex stage uses to project
//! displaced grid vertices into clip space. The buffer + bind group
//! themselves are owned by [`crate::render_resources::TerrainRenderResources`]
//! — this module just writes per-frame data into them.
//!
//! ## Camera selection
//!
//! Mirrors `acacia_material::systems::active_camera_settings` and
//! [`crate::plugin::TerrainPlugin`]'s streaming-camera adapter: pick
//! the highest-priority enabled `Base` camera carrying both
//! [`acacia_render::camera::Camera3D`] and `GlobalTransform3D`. When no
//! such camera exists the system writes a zeroed `ViewUniform` so
//! the bind group stays bound and the draw closure short-circuits
//! cleanly (degenerate transform == no visible draws).
//!
//! ## Phase placement
//!
//! Runs at [`acacia_ecs::Phase::PreRender`] — after FixedUpdate
//! physics has settled the camera's transform but before any render
//! pass executes. Registered by
//! [`crate::render_plugin::TerrainRenderPlugin`].

use acacia_ecs::{GlobalTransform3D, IncludeInactive, World};
use acacia_gpu::GpuDevice;
use acacia_render::CameraRenderType;
use acacia_render3d::{Camera3D, Frustum};
use bytemuck::Zeroable;
use glam::{Mat4, Vec3};

use crate::components::Terrain3D;
use crate::pipeline::ViewUniform;
use crate::render_resources::TerrainRenderResources;

/// `PreRender` system: snapshot the active camera's view-projection
/// matrix + world position and upload them into
/// `TerrainRenderResources.view_buffer`.
///
/// No-op when:
/// - [`TerrainRenderResources`] has not been built yet (the lazy-init
///   system runs first; without it, the buffer does not exist).
/// - [`GpuDevice`] is missing (headless / test).
///
/// Writes a zeroed `ViewUniform` when no enabled `Base` camera is
/// present. The downstream render closures interpret a zero matrix
/// as "no visible terrain" and skip the draw, which is the correct
/// behaviour for editor-without-camera and smoke tests.
pub fn prepare_terrain_view_uniform_system(world: &mut World) {
    let Some(gpu) = world.get_resource::<GpuDevice>().map(|gpu| gpu.clone()) else {
        return;
    };
    let Some(resources) = world.get_resource::<TerrainRenderResources>() else {
        return;
    };

    let uniform = active_camera_view_uniform(world).unwrap_or_else(ViewUniform::zeroed);
    if let Err(error) = gpu.write_buffer(&resources.view_buffer, 0, bytemuck::bytes_of(&uniform)) {
        tracing::warn!(%error, "failed to update terrain view buffer");
    }
}

/// Build the view frustum of the highest-priority enabled `Base`
/// camera. Returns `None` if no such camera exists; render-side
/// callers interpret `None` as "no culling, draw everything" so
/// headless / editor-without-camera environments behave the same
/// as before frustum culling was wired in.
pub fn active_camera_frustum(world: &World) -> Option<Frustum> {
    let mut best: Option<(i32, Frustum)> = None;
    world.query_each::<(&Camera3D, &GlobalTransform3D), IncludeInactive, ()>(
        |(_, (camera, transform))| {
            if !camera.enabled || camera.render_type != CameraRenderType::Base {
                return;
            }
            if best
                .as_ref()
                .is_none_or(|(priority, _)| camera.priority > *priority)
            {
                best = Some((camera.priority, camera.frustum(transform)));
            }
        },
    );
    best.map(|(_, frustum)| frustum)
}

/// Resolve the highest-priority enabled `Base` camera's world-space
/// translation. Returns `Vec3::ZERO` if no such camera exists — the
/// downstream render closure interprets a zero camera as "render
/// from the world origin", which matches the streaming-system's
/// fallback in [`crate::plugin::TerrainPlugin`].
pub fn active_camera_world_position(world: &World) -> Vec3 {
    let mut best: Option<(i32, Vec3)> = None;
    world.query_each::<(&Camera3D, &GlobalTransform3D), IncludeInactive, ()>(
        |(_, (camera, transform))| {
            if !camera.enabled || camera.render_type != CameraRenderType::Base {
                return;
            }
            if best
                .as_ref()
                .is_none_or(|(priority, _)| camera.priority > *priority)
            {
                best = Some((camera.priority, transform.position));
            }
        },
    );
    best.map(|(_, pos)| pos).unwrap_or(Vec3::ZERO)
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
        let res = terrain.clipmap_base_resolution;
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

/// Resolve the highest-priority enabled `Base` camera's
/// view-projection + world position. Returns `None` if no such
/// camera is present.
///
/// Tie-break note: matches
/// [`crate::plugin::TerrainPlugin::active_camera_world_position`] —
/// strict `>` means equal-priority cameras keep the first-visited
/// entity. Authors should disambiguate by assigning distinct
/// priorities; the renderer's behaviour under ties is intentionally
/// unspecified.
fn active_camera_view_uniform(world: &World) -> Option<ViewUniform> {
    let mut best: Option<(i32, Mat4, Vec3)> = None;
    world.query_each::<(&Camera3D, &GlobalTransform3D), IncludeInactive, ()>(
        |(_, (camera, transform))| {
            if !camera.enabled || camera.render_type != CameraRenderType::Base {
                return;
            }
            if best
                .as_ref()
                .is_none_or(|(priority, _, _)| camera.priority > *priority)
            {
                let view = camera.view_matrix(transform);
                let proj = camera.projection_matrix();
                best = Some((camera.priority, proj * view, transform.position));
            }
        },
    );
    best.map(|(_, view_projection, camera_world)| ViewUniform {
        view_projection: view_projection.to_cols_array_2d(),
        camera_world: [camera_world.x, camera_world.y, camera_world.z, 1.0],
    })
}

// ---------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------

#[cfg(test)]
#[path = "tests/view_buffer/mod.rs"]
mod tests;
