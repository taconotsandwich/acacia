use acacia_app::App;
use acacia_core::engine::ToGlam;
use acacia_core::{BodyType, Entity, PhysicsEventPhase, Quaternion, Vector3};
use acacia_ecs::{Borrow, Transform3D, World, WorldTransform3D};
use acacia_node::NodePlugin;
use acacia_physics3d::{
    Collider3D, ColliderShape3D, CollisionEvent3D, Joint3D, JointKind3D, PhysicsWorld3D, Rigidbody3D, TriggerEvent3D,
};
use acacia_physics3d_rapier::{PhysicsPlugin3D, RapierBackend3D};

fn insert_transform(world: &mut World, entity: Entity, pos: Vector3) {
    world.insert(entity, Transform3D::identity().with_local_position(pos));
    world.insert(
        entity,
        acacia_ecs::engine::world_transform_3d(pos.to_glam(), Quaternion::IDENTITY.to_glam(), Vector3::ONE.to_glam()),
    );
}

fn make_dynamic(gravity_scale: f32) -> Rigidbody3D {
    Rigidbody3D::default().with_gravity_scale(gravity_scale).unwrap()
}

fn make_static() -> Rigidbody3D {
    Rigidbody3D::default().with_body_type(BodyType::Static)
}

fn make_kinematic() -> Rigidbody3D {
    Rigidbody3D::default().with_body_type(BodyType::Kinematic)
}

fn sphere_collider(radius: f32) -> Collider3D {
    Collider3D::default()
        .with_shape(ColliderShape3D::sphere(radius))
        .unwrap()
}

fn box_collider(half_extents: Vector3) -> Collider3D {
    Collider3D::default()
        .with_shape(ColliderShape3D::box_shape(half_extents))
        .unwrap()
}

fn new_app() -> App {
    let mut app = App::new();
    app.add_plugin(NodePlugin);
    app.add_plugin(PhysicsPlugin3D);
    app
}

/// Physics events reach consumers through the ECS event streams, which are
/// double-buffered and swapped at the top of every frame. A read taken after
/// `app.update()` therefore returns the events produced by the *previous*
/// update, so callers must accumulate across ticks rather than sample once.
fn collision_events(app: &App) -> Option<Borrow<'_, [CollisionEvent3D]>> {
    app.world.read_events::<CollisionEvent3D>()
}

fn trigger_events(app: &App) -> Option<Borrow<'_, [TriggerEvent3D]>> {
    app.world.read_events::<TriggerEvent3D>()
}

#[path = "physics_phase_gate_cases/app_queries.rs"]
mod app_queries;
#[path = "physics_phase_gate_cases/core.rs"]
mod core;
#[path = "physics_phase_gate_cases/events.rs"]
mod events;
