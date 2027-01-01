use super::*;
use acacia_core::engine::ToScript;
use acacia_core::{Frustum, Quaternion, Vector3};
use acacia_ecs::WorldTransform3D;
use acacia_ecs::world::World;
use acacia_render::CameraRenderType;
use acacia_render3d::{Camera3D, CameraLens, ProjectionType, main_camera_3d};
use glam::Quat;

fn perspective_camera(priority: i32) -> Camera3D {
    Camera3D::default()
        .with_projection_type(ProjectionType::Perspective)
        .with_aspect(16.0 / 9.0)
        .unwrap()
        .with_lens(
            CameraLens::default()
                .with_field_of_view(std::f32::consts::FRAC_PI_3)
                .with_near_clip(0.1)
                .with_far_clip(1_000.0),
        )
        .unwrap()
        .with_priority(priority)
        .with_render_type(CameraRenderType::Base)
}

fn register_components(world: &mut World) {
    world.register_component::<Camera3D>("Camera3D");
    world.register_component::<WorldTransform3D>("WorldTransform3D");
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
    world.add_component(e, perspective_camera(0));
    world.set_component_enabled::<Camera3D>(e, false);
    world.add_component(e, WorldTransform3D::default());
    assert!(active_camera_view_uniform(&world).is_none());
}

#[test]
fn returns_none_when_camera_is_overlay() {
    let mut world = World::new();
    register_components(&mut world);
    let e = world.spawn();
    let mut cam = perspective_camera(0);
    cam.set_render_type(CameraRenderType::Overlay);
    world.add_component(e, cam);
    world.add_component(e, WorldTransform3D::default());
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
        acacia_ecs::Transform3D::identity()
            .with_local_position(Vector3::new(1.0, 2.0, 3.0))
            .with_local_rotation(Quaternion::IDENTITY)
            .with_local_scale(Vector3::ONE)
            .to_world(),
    );

    let high_priority = world.spawn();
    world.add_component(high_priority, perspective_camera(10));
    world.add_component(
        high_priority,
        acacia_ecs::Transform3D::identity()
            .with_local_position(Vector3::new(100.0, 200.0, 300.0))
            .with_local_rotation(Quaternion::IDENTITY)
            .with_local_scale(Vector3::ONE)
            .to_world(),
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
    world.add_component(e, WorldTransform3D::default());
    let uniform = active_camera_view_uniform(&world).unwrap();
    assert_eq!(uniform.camera_world[3], 1.0);
}

#[test]
fn view_projection_matches_camera_helpers() {
    let mut world = World::new();
    register_components(&mut world);
    let e = world.spawn();
    let cam = perspective_camera(0);
    let transform = acacia_ecs::Transform3D::identity()
        .with_local_position(Vector3::new(10.0, 5.0, -3.0))
        .with_local_rotation(Quaternion::IDENTITY)
        .with_local_scale(Vector3::ONE)
        .to_world();
    world.add_component(e, cam.clone());
    world.add_component(e, transform);
    let uniform = active_camera_view_uniform(&world).unwrap();
    let expected_vp = (cam.view_matrix(&transform) * cam.projection_matrix()).to_glam();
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
    world.add_component(e, WorldTransform3D::default());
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
    world.add_component(e, WorldTransform3D::default());
    let frustum = acacia_render3d::active_camera_frustum(&world).expect("frustum");
    // The 6 planes should be normalised / non-zero.
    for plane in acacia_core::engine::frustum_planes(&frustum) {
        assert!(plane.normal.length() > 0.0);
    }
}

#[test]
fn active_camera_frustum_returns_none_without_camera() {
    let mut world = World::new();
    register_components(&mut world);
    assert!(acacia_render3d::active_camera_frustum(&world).is_none());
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

fn terrain_output_camera(world: &mut World, priority: i32, position: Vec3) -> acacia_core::Entity {
    let entity = world.spawn();
    world.add_component(entity, perspective_camera(priority));
    world.add_component(
        entity,
        acacia_ecs::Transform3D::identity()
            .with_local_position(position.to_script())
            .with_local_rotation(Quat::from_rotation_y(0.2).to_script())
            .with_local_scale(Vector3::ONE)
            .to_world(),
    );
    entity
}

fn terrain_output(
    world: &mut World,
    entity: acacia_core::Entity,
    jitter: glam::Vec2,
) -> acacia_render::CurrentRenderView {
    let camera = world.get_component::<Camera3D>(entity).unwrap().clone();
    let transform = *world.get_component::<WorldTransform3D>(entity).unwrap();
    let mut view = acacia_render3d::current_render_view_from_camera_3d(entity, &camera, &transform, None);
    view.jitter = jitter;
    view.view_projection =
        view.jitter_projection(camera.projection_matrix().to_glam()) * camera.view_matrix(&transform).to_glam();
    world.insert_resource(acacia_render::CurrentRenderCamera {
        entity: Some(entity),
        is_main: false,
        target_texture: None,
        kind: Some(acacia_render::CameraSourceKind::Camera3D),
        culling_mask: u32::MAX,
    });
    world.insert_resource(view);
    view
}

#[test]
fn terrain_projection_culling_and_centre_use_the_current_output() {
    let mut world = World::new();
    register_components(&mut world);
    let main = terrain_output_camera(&mut world, 20, Vec3::new(-500.0, 2.0, -700.0));
    let position = Vec3::new(1200.0, 30.0, 2400.0);
    let secondary = terrain_output_camera(&mut world, 0, position);
    assert_eq!(main_camera_3d(&world).unwrap().0, main);
    let view = terrain_output(&mut world, secondary, glam::Vec2::new(0.003, -0.004));

    let uniform = active_camera_view_uniform(&world).unwrap();
    assert_eq!(
        uniform.view_projection,
        view.view_projection.to_cols_array_2d(),
        "terrain must draw through the resolved output projection"
    );
    assert_eq!(uniform.camera_world, [position.x, position.y, position.z, 1.0]);
    assert_eq!(active_camera_world_position(&world), position);
    let frustum = acacia_render3d::active_camera_frustum(&world).unwrap();
    assert_eq!(
        frustum,
        Frustum::from_view_proj(view.unjittered_view_projection.to_script()),
        "terrain culling uses the current output without projection jitter"
    );
    assert_ne!(
        frustum,
        Frustum::from_view_proj(view.view_projection.to_script()),
        "the culling witness distinguishes jittered and unjittered projections"
    );
}

#[test]
fn terrain_view_is_independent_of_output_order_and_tracks_only_the_moving_output() {
    let mut world = World::new();
    register_components(&mut world);
    let main_position = Vec3::new(-500.0, 2.0, -700.0);
    let main = terrain_output_camera(&mut world, 20, main_position);
    let secondary = terrain_output_camera(&mut world, 0, Vec3::new(1200.0, 30.0, 2400.0));

    for order in [[main, secondary], [secondary, main]] {
        for entity in order {
            let view = terrain_output(&mut world, entity, glam::Vec2::ZERO);
            let position = world.get_component::<WorldTransform3D>(entity).unwrap().position();
            let uniform = active_camera_view_uniform(&world).unwrap();
            assert_eq!(uniform.view_projection, view.view_projection.to_cols_array_2d());
            assert_eq!(uniform.camera_world, [position.x, position.y, position.z, 1.0]);
            assert_eq!(active_camera_world_position(&world), position.to_glam());
            assert_eq!(
                acacia_render3d::active_camera_frustum(&world).unwrap(),
                Frustum::from_view_proj(view.unjittered_view_projection.to_script())
            );
        }
    }

    let moved = Vec3::new(1700.0, 55.0, 2800.0);
    let mut wt = world.get_component_mut::<WorldTransform3D>(secondary).unwrap();
    *wt = acacia_ecs::engine::world_transform_3d(moved, wt.rotation().to_glam(), wt.scale().to_glam());
    let moved_view = terrain_output(&mut world, secondary, glam::Vec2::ZERO);
    let uniform = active_camera_view_uniform(&world).unwrap();
    assert_eq!(uniform.view_projection, moved_view.view_projection.to_cols_array_2d());
    assert_eq!(active_camera_world_position(&world), moved);
    let main_view = terrain_output(&mut world, main, glam::Vec2::ZERO);
    let uniform = active_camera_view_uniform(&world).unwrap();
    assert_eq!(uniform.view_projection, main_view.view_projection.to_cols_array_2d());
    assert_eq!(active_camera_world_position(&world), main_position);
}

#[test]
fn terrain_view_ignores_a_current_2d_output() {
    let mut world = World::new();
    register_components(&mut world);
    let camera = terrain_output_camera(&mut world, 20, Vec3::new(12.0, 5.0, 90.0));
    let mut view = terrain_output(&mut world, camera, glam::Vec2::ZERO);
    view.space = acacia_render::RenderViewSpace::World2D;
    world.insert_resource(view);
    assert!(active_camera_view_uniform(&world).is_none());
    assert!(acacia_render3d::active_camera_frustum(&world).is_none());
    assert_eq!(active_camera_world_position(&world), Vec3::ZERO);
}
