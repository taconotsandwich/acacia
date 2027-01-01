//! Phase-gate integration tests for `acacia-physics2d`. Mirrors the 3D
//! `crates/acacia-physics3d-rapier/tests/integration/physics_phase_gate.rs`
//! snapshot-style suite at the Slice A + B1 surface (Rigidbody2D / Collider2D /
//! events / queries / layers / multi-world / interpolation / 2D-3D
//! coexistence). Slice B2 adds coverage for the Capsule / Polygon / Edge
//! `ColliderShape2D` variants.
//!
//! Only features actually implemented on this branch are exercised — no
//! joints, no character controller. Stage 6 adds compound-collider coverage
//! (parent-body + child-entity colliders).

use acacia_app::App;
use acacia_core::engine::ToGlam;
use acacia_core::{BodyType, CombineMode, Entity, PhysicsEventPhase, Vector2};
use acacia_ecs::{Transform2D, World, WorldTransform2D};
use acacia_node::NodePlugin;
use acacia_physics_core::CharacterMotionBuffer2D;
use acacia_physics2d::{
    CharacterController2D, CharacterShape2D, Collider2D, ColliderShape2D, CollisionEvent2D, ForceBuffer2D,
    Interpolation, Joint2D, JointBrokenEvent2D, JointKind2D, PhysicsWorlds2D, PrevWorldTransform2D, Rigidbody2D,
    TriggerEvent2D, WorldId2D,
};
use acacia_physics2d_rapier::{PhysicsPlugin2D, RapierBackend2D};

// -------------------------------------------------------------------------
// Test app setup helpers — mirror the 3D `new_app` plus 2D's transform
// component registration (which the 3D crate gets via NodePlugin's defaults).
// -------------------------------------------------------------------------

fn new_app() -> App {
    let mut app = App::new();
    app.add_plugin(NodePlugin);
    app.add_plugin(PhysicsPlugin2D);
    app.world.register_component::<Transform2D>("Transform2D");
    app.world.register_component::<WorldTransform2D>("WorldTransform2D");
    app
}

fn local(pos: Vector2) -> Transform2D {
    Transform2D::identity().with_local_position(pos)
}

fn global(pos: Vector2) -> WorldTransform2D {
    acacia_ecs::engine::world_transform_2d(pos.to_glam(), 0.0, Vector2::ONE.to_glam())
}

fn insert_transform_2d(world: &mut World, entity: Entity, pos: Vector2) {
    world.insert(entity, local(pos));
    world.insert(entity, global(pos));
}

fn make_dynamic(gravity_scale: f32) -> Rigidbody2D {
    Rigidbody2D::default().with_gravity_scale(gravity_scale)
}

fn make_static() -> Rigidbody2D {
    Rigidbody2D::default().with_body_type(BodyType::Static)
}

fn collider(shape: ColliderShape2D) -> Collider2D {
    Collider2D::default().with_shape(shape)
}

fn circle(radius: f32) -> Collider2D {
    collider(ColliderShape2D::Circle { radius })
}

fn rect(half_extents: Vector2) -> Collider2D {
    collider(ColliderShape2D::Box { half_extents })
}

fn collision_events_for_pair(app: &App, a: Entity, b: Entity) -> Vec<(Entity, Entity, &'static str)> {
    app.world
        .read_events::<CollisionEvent2D>()
        .map(|evs| {
            evs.iter()
                .filter(|ev| (ev.entity_a == a && ev.entity_b == b) || (ev.entity_a == b && ev.entity_b == a))
                .map(|ev| {
                    let kind = match ev.phase {
                        PhysicsEventPhase::Enter => "Enter",
                        PhysicsEventPhase::Stay => "Stay",
                        PhysicsEventPhase::Exit => "Exit",
                    };
                    (ev.entity_a, ev.entity_b, kind)
                })
                .collect()
        })
        .unwrap_or_default()
}

fn trigger_events_for_pair(app: &App, a: Entity, b: Entity) -> Vec<&'static str> {
    app.world
        .read_events::<TriggerEvent2D>()
        .map(|evs| {
            evs.iter()
                .filter(|ev| (ev.entity_a == a && ev.entity_b == b) || (ev.entity_a == b && ev.entity_b == a))
                .map(|ev| match ev.phase {
                    PhysicsEventPhase::Enter => "Enter",
                    PhysicsEventPhase::Stay => "Stay",
                    PhysicsEventPhase::Exit => "Exit",
                })
                .collect()
        })
        .unwrap_or_default()
}

#[path = "physics2d_phase_gate_cases/character.rs"]
mod character;
#[path = "physics2d_phase_gate_cases/colliders.rs"]
mod colliders;
#[path = "physics2d_phase_gate_cases/forces_worlds.rs"]
mod forces_worlds;
#[path = "physics2d_phase_gate_cases/joints.rs"]
mod joints;
#[path = "physics2d_phase_gate_cases/polyline_colliders.rs"]
mod polyline_colliders;
#[path = "physics2d_phase_gate_cases/snapshots.rs"]
mod snapshots;
