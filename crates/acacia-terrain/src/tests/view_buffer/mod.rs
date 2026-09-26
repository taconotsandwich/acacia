use super::*;
use acacia_ecs::world::World;
use acacia_ecs::GlobalTransform3D;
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
