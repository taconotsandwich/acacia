use acacia_app::App;
use acacia_core::Entity;
use acacia_ecs::{GlobalTransform3D, LocalTransform3D, World};
use acacia_node::NodePlugin;
use acacia_physics3d::{
    BodyType3D, Collider3D, ColliderProps3D, CollisionEvent3D, CollisionEventKind3D,
    CollisionMatrix3D, Joint3D, JointType3D, Layers3D, PhysicsWorld3D, Rigidbody3D, TriggerEvent3D,
    TriggerEventKind3D,
};
use acacia_physics3d_rapier::{PhysicsPlugin3D, RapierBackend3D};
use glam::{Quat, Vec3};

fn insert_transform(world: &mut World, entity: Entity, pos: Vec3) {
    world.insert(
        entity,
        LocalTransform3D {
            position: pos,
            rotation: Quat::IDENTITY,
            scale: Vec3::ONE,
        },
    );
    world.insert(
        entity,
        GlobalTransform3D {
            position: pos,
            rotation: Quat::IDENTITY,
            scale: Vec3::ONE,
        },
    );
}

fn make_dynamic(gravity_scale: f32) -> Rigidbody3D {
    Rigidbody3D {
        gravity_scale,
        ..Rigidbody3D::default()
    }
}

fn make_static() -> Rigidbody3D {
    Rigidbody3D {
        body_type: BodyType3D::Static,
        ..Rigidbody3D::default()
    }
}

fn make_kinematic() -> Rigidbody3D {
    Rigidbody3D {
        body_type: BodyType3D::Kinematic,
        ..Rigidbody3D::default()
    }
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
fn collision_events(app: &App) -> &[CollisionEvent3D] {
    app.world
        .read_events::<CollisionEvent3D>()
        .unwrap_or_default()
}

fn trigger_events(app: &App) -> &[TriggerEvent3D] {
    app.world
        .read_events::<TriggerEvent3D>()
        .unwrap_or_default()
}

#[path = "physics_phase_gate_cases/app_queries.rs"]
mod app_queries;
#[path = "physics_phase_gate_cases/core.rs"]
mod core;
#[path = "physics_phase_gate_cases/events.rs"]
mod events;
