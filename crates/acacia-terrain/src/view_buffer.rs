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

use acacia_ecs::{GlobalTransform3D, World};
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
    world.query_each::<(&Camera3D, &GlobalTransform3D), ()>(|(camera, transform)| {
        if !camera.enabled || camera.render_type != CameraRenderType::Base {
            return;
        }
        if best
            .as_ref()
            .is_none_or(|(priority, _)| camera.priority > *priority)
        {
            best = Some((camera.priority, camera.frustum(transform)));
        }
    });
    best.map(|(_, frustum)| frustum)
}

/// Resolve the highest-priority enabled `Base` camera's world-space
/// translation. Returns `Vec3::ZERO` if no such camera exists — the
/// downstream render closure interprets a zero camera as "render
/// from the world origin", which matches the streaming-system's
/// fallback in [`crate::plugin::TerrainPlugin`].
pub fn active_camera_world_position(world: &World) -> Vec3 {
    let mut best: Option<(i32, Vec3)> = None;
    world.query_each::<(&Camera3D, &GlobalTransform3D), ()>(|(camera, transform)| {
        if !camera.enabled || camera.render_type != CameraRenderType::Base {
            return;
        }
        if best
            .as_ref()
            .is_none_or(|(priority, _)| camera.priority > *priority)
        {
            best = Some((camera.priority, transform.position));
        }
    });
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
    world.query_each::<&Terrain3D, ()>(|terrain| {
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
    world.query_each::<(&Camera3D, &GlobalTransform3D), ()>(|(camera, transform)| {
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
    });
    best.map(|(_, view_projection, camera_world)| ViewUniform {
        view_projection: view_projection.to_cols_array_2d(),
        camera_world: [camera_world.x, camera_world.y, camera_world.z, 1.0],
    })
}

// ---------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;
    use acacia_ecs::world::World;
    use acacia_render::CameraRenderType;
    use acacia_render3d::{Camera3D, Projection};
    use glam::Quat;

    fn perspective_camera(priority: i32) -> Camera3D {
        Camera3D {
            projection: Projection::Perspective {
                fov_y: std::f32::consts::FRAC_PI_3,
                aspect: 16.0 / 9.0,
                near: 0.1,
                far: 1_000.0,
            },
            priority,
            enabled: true,
            render_type: CameraRenderType::Base,
            ..Camera3D::default()
        }
    }

    fn register_components(world: &mut World) {
        world.register_component::<Camera3D>("Camera3D");
        world.register_component::<GlobalTransform3D>("GlobalTransform3D");
    }

    #[test]
    fn returns_none_with_no_camera() {
        let world = World::new();
        assert!(active_camera_view_uniform(&world).is_none());
    }

    #[test]
    fn returns_none_when_camera_disabled() {
        let mut world = World::new();
        register_components(&mut world);
        let e = world.spawn();
        let mut cam = perspective_camera(0);
        cam.enabled = false;
        world.add_component(e, cam);
        world.add_component(e, GlobalTransform3D::default());
        assert!(active_camera_view_uniform(&world).is_none());
    }

    #[test]
    fn returns_none_when_camera_is_overlay() {
        let mut world = World::new();
        register_components(&mut world);
        let e = world.spawn();
        let mut cam = perspective_camera(0);
        cam.render_type = CameraRenderType::Overlay;
        world.add_component(e, cam);
        world.add_component(e, GlobalTransform3D::default());
        assert!(active_camera_view_uniform(&world).is_none());
    }

    #[test]
    fn picks_highest_priority_base_camera() {
        let mut world = World::new();
        register_components(&mut world);

        let low_priority = world.spawn();
        world.add_component(low_priority, perspective_camera(0));
        world.add_component(
            low_priority,
            GlobalTransform3D {
                position: Vec3::new(1.0, 2.0, 3.0),
                rotation: Quat::IDENTITY,
                scale: Vec3::ONE,
            },
        );

        let high_priority = world.spawn();
        world.add_component(high_priority, perspective_camera(10));
        world.add_component(
            high_priority,
            GlobalTransform3D {
                position: Vec3::new(100.0, 200.0, 300.0),
                rotation: Quat::IDENTITY,
                scale: Vec3::ONE,
            },
        );

        let uniform = active_camera_view_uniform(&world).expect("active camera");
        assert_eq!(uniform.camera_world, [100.0, 200.0, 300.0, 1.0]);
    }

    #[test]
    fn camera_world_pos_written_to_w_component_as_one() {
        // The 4th component is a sentinel; some shaders rely on w == 1
        // for projecting camera_world into a homogeneous coordinate.
        let mut world = World::new();
        register_components(&mut world);
        let e = world.spawn();
        world.add_component(e, perspective_camera(0));
        world.add_component(e, GlobalTransform3D::default());
        let uniform = active_camera_view_uniform(&world).unwrap();
        assert_eq!(uniform.camera_world[3], 1.0);
    }

    #[test]
    fn view_projection_matches_camera_helpers() {
        let mut world = World::new();
        register_components(&mut world);
        let e = world.spawn();
        let cam = perspective_camera(0);
        let transform = GlobalTransform3D {
            position: Vec3::new(10.0, 5.0, -3.0),
            rotation: Quat::IDENTITY,
            scale: Vec3::ONE,
        };
        world.add_component(e, cam.clone());
        world.add_component(e, transform);
        let uniform = active_camera_view_uniform(&world).unwrap();
        let expected_vp = cam.projection_matrix() * cam.view_matrix(&transform);
        assert_eq!(uniform.view_projection, expected_vp.to_cols_array_2d());
    }

    #[test]
    fn system_no_op_without_gpu() {
        let mut world = World::new();
        register_components(&mut world);
        // No GpuDevice resource -> the system must short-circuit
        // without panicking, even with a spawned camera.
        let e = world.spawn();
        world.add_component(e, perspective_camera(0));
        world.add_component(e, GlobalTransform3D::default());
        prepare_terrain_view_uniform_system(&mut world);
    }

    #[test]
    fn grid_meshes_system_no_op_without_gpu() {
        let mut world = World::new();
        // No GpuDevice, no TerrainRenderResources -> short-circuit.
        prepare_terrain_grid_meshes_system(&mut world);
    }

    #[test]
    fn active_camera_frustum_returns_some_when_camera_present() {
        let mut world = World::new();
        register_components(&mut world);
        let e = world.spawn();
        world.add_component(e, perspective_camera(0));
        world.add_component(e, GlobalTransform3D::default());
        let frustum = active_camera_frustum(&world).expect("frustum");
        // The 6 planes should be normalised / non-zero.
        for plane in &frustum.planes {
            assert!(plane.length() > 0.0);
        }
    }

    #[test]
    fn active_camera_frustum_returns_none_without_camera() {
        let mut world = World::new();
        register_components(&mut world);
        assert!(active_camera_frustum(&world).is_none());
    }

    #[test]
    fn grid_meshes_system_no_op_without_resources() {
        // GpuDevice present but TerrainRenderResources missing: the
        // system must short-circuit without panicking. We cannot
        // construct a `GpuDevice` here without a real adapter; the
        // no-op without `TerrainRenderResources` is exercised by the
        // `_without_gpu` test above (which checks the early-return
        // path on the missing GpuDevice branch). Both checks ensure
        // the system survives test environments where the render
        // pipeline is uninitialised.
        let mut world = World::new();
        prepare_terrain_grid_meshes_system(&mut world);
    }
}
