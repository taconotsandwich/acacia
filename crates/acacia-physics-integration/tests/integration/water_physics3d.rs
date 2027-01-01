//! The water floating 3D rigid bodies in a live rapier world.

use acacia_app::App;
use acacia_core::engine::{ToGlam, ToScript};
use acacia_core::{Entity, Quaternion, Vector3};
use acacia_ecs::{FixedTimestep, Transform3D, WorldTransform3D};
use acacia_physics3d::{Collider3D, ColliderShape3D, PhysicsSettings3D, PhysicsWorld3D, Rigidbody3D};
use acacia_physics3d_rapier::PhysicsPlugin3D;
use acacia_water::{Buoyancy, WaterPlugin, WaterSurface};
use glam::{Quat, Vec3};

const STEP: f32 = 1.0 / 60.0;

fn clock() -> FixedTimestep {
    FixedTimestep {
        fixed_delta_secs: STEP,
        delta_secs: STEP,
        max_iterations: 1,
        ..FixedTimestep::new()
    }
}

/// A world with 3D physics and still water resting at height zero.
fn floating_app() -> App {
    let mut app = App::new();
    app.add_plugin(PhysicsPlugin3D);
    app.add_plugin(WaterPlugin);
    app.add_resource(clock());
    app.world.resource_mut::<PhysicsSettings3D>().fixed_timestep = STEP;
    still_water(&mut app);
    app
}

fn still_water(app: &mut App) {
    let water = app.world.spawn();
    app.world
        .insert(water, WaterSurface::default().with_wind_speed(0.0).unwrap());
    app.world.insert(water, WorldTransform3D::identity());
}

/// A wide, shallow box of `mass` kg, which floats upright, at `position`.
fn raft(app: &mut App, mass: f32, position: Vec3) -> Entity {
    let size = Vec3::new(2.0, 0.5, 2.0);
    let body = app.world.spawn();
    app.world
        .insert(body, Rigidbody3D::default().with_mass_override(Some(mass)).unwrap());
    app.world.insert(
        body,
        Collider3D::default()
            .with_shape(ColliderShape3D::box_shape((size * 0.5).to_script()))
            .unwrap(),
    );
    app.world.insert(
        body,
        Transform3D::identity()
            .with_local_position(position.to_script())
            .with_local_rotation(Quaternion::IDENTITY)
            .with_local_scale(Vector3::ONE),
    );
    app.world.insert(
        body,
        acacia_ecs::Transform3D::identity()
            .with_local_position(position.to_script())
            .to_world(),
    );
    app.world.insert(
        body,
        Buoyancy::default()
            .with_size(size.to_script())
            .unwrap()
            .with_drag(4.0)
            .unwrap(),
    );
    body
}

fn height(app: &App, body: Entity) -> f32 {
    let (position, _) = app
        .world
        .resource::<PhysicsWorld3D>()
        .body_pose(body)
        .expect("the raft has a body");
    position.y
}

fn vertical_speed(app: &App, body: Entity) -> f32 {
    app.world
        .resource::<PhysicsWorld3D>()
        .linear_velocity(body)
        .expect("the raft has a body")
        .y
}

fn run(app: &mut App, steps: usize) {
    for _ in 0..steps {
        app.update();
    }
}

/// A raft of half the water's density settles with half of it under: its
/// centre at the surface.
#[test]
fn a_light_body_settles_with_its_weight_of_water_below_the_surface() {
    let mut app = floating_app();
    let body = raft(&mut app, 1000.0, Vec3::new(0.0, 1.0, 0.0));

    run(&mut app, 600);

    assert!(height(&app, body).abs() < 0.02, "{}", height(&app, body));
    assert!(vertical_speed(&app, body).abs() < 0.05);
}

#[test]
fn a_body_denser_than_the_water_sinks() {
    let mut app = floating_app();
    let body = raft(&mut app, 4000.0, Vec3::ZERO);

    run(&mut app, 120);

    assert!(height(&app, body) < -1.0, "{}", height(&app, body));
    assert!(vertical_speed(&app, body) < 0.0);
}

/// The water pushes before the step that moves the body, so the very first
/// step already lifts a body released under the surface.
#[test]
fn the_first_step_already_feels_the_water() {
    let mut app = floating_app();
    let body = raft(&mut app, 1000.0, Vec3::new(0.0, -2.0, 0.0));

    run(&mut app, 1);

    assert!(vertical_speed(&app, body) > 0.0, "{}", vertical_speed(&app, body));
}

#[test]
fn a_disabled_buoyancy_lets_the_body_fall_like_any_other() {
    let mut app = floating_app();
    let floating = raft(&mut app, 1000.0, Vec3::new(-5.0, -2.0, 0.0));
    let sinking = raft(&mut app, 1000.0, Vec3::new(5.0, -2.0, 0.0));
    app.world.set_component_enabled::<Buoyancy>(sinking, false);

    run(&mut app, 30);

    assert!(vertical_speed(&app, floating) > 0.0);
    let free_fall = -9.81 * 30.0 * STEP;
    assert!(
        (vertical_speed(&app, sinking) - free_fall).abs() < 0.05,
        "{} is not {free_fall}",
        vertical_speed(&app, sinking)
    );
}

#[test]
fn a_heeled_mass_overridden_raft_rights_itself() {
    let mut app = floating_app();
    let body = raft(&mut app, 1000.0, Vec3::ZERO);
    let heel = Quat::from_rotation_z(0.2);
    app.world
        .get_mut::<Transform3D>(body)
        .unwrap()
        .set_local_rotation(heel.to_script());
    let mut wt = app.world.get_mut::<WorldTransform3D>(body).unwrap();
    *wt = acacia_ecs::engine::world_transform_3d(wt.position().to_glam(), heel, wt.scale().to_glam());

    run(&mut app, 600);

    let (_, rotation) = app.world.resource::<PhysicsWorld3D>().body_pose(body).unwrap();
    assert!((rotation.to_glam() * Vec3::Y).dot(Vec3::Y) > 0.999, "{rotation:?}");
    assert!(height(&app, body).abs() < 0.03, "{}", height(&app, body));
}
