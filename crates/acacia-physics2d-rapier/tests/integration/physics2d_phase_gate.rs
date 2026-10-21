//! Phase-gate integration tests for `acacia-physics2d`. Mirrors the 3D
//! `crates/acacia-physics3d-rapier/tests/integration/physics_phase_gate.rs`
//! snapshot-style suite at the Slice A + B1 surface (Rigidbody2D / Collider2D /
//! events / queries / layers / multi-world / interpolation / 2D-3D
//! coexistence). Slice B2 adds coverage for the Capsule / Polygon / Edge
//! `Collider2D` variants.
//!
//! Only features actually implemented on this branch are exercised — no
//! joints, no character controller. Stage 6 adds compound-collider coverage
//! (parent-body + child-entity colliders).

use acacia_app::App;
use acacia_core::Entity;
use acacia_ecs::{GlobalTransform2D, LocalTransform2D, World};
use acacia_node::NodePlugin;
use acacia_physics2d::{
    BodyType2D, CharacterController2D, CharacterMotionBuffer2D, CharacterShape2D, Collider2D,
    ColliderProps2D, CollisionEvent2D, CollisionEventKind2D, CombineMode2D, ForceBuffer2D,
    ForceMode2D, Interpolation2D, Joint2D, JointBreakEvent2D, JointType2D, PhysicsMaterial2D,
    PhysicsWorlds2D, PrevGlobalTransform2D, Rigidbody2D, TriggerEvent2D, TriggerEventKind2D,
    WorldId2D,
};
use acacia_physics2d_rapier::{PhysicsPlugin2D, RapierBackend2D};
use glam::Vec2;

// -------------------------------------------------------------------------
// Test app setup helpers — mirror the 3D `new_app` plus 2D's transform
// component registration (which the 3D crate gets via NodePlugin's defaults).
// -------------------------------------------------------------------------

fn new_app() -> App {
    let mut app = App::new();
    app.add_plugin(NodePlugin);
    app.add_plugin(PhysicsPlugin2D);
    app.world
        .register_component::<LocalTransform2D>("LocalTransform2D");
    app.world
        .register_component::<GlobalTransform2D>("GlobalTransform2D");
    app
}

fn local(pos: Vec2) -> LocalTransform2D {
    LocalTransform2D {
        position: pos,
        rotation: 0.0,
        scale: Vec2::ONE,
    }
}

fn global(pos: Vec2) -> GlobalTransform2D {
    GlobalTransform2D {
        position: pos,
        rotation: 0.0,
        scale: Vec2::ONE,
    }
}

fn insert_transform_2d(world: &mut World, entity: Entity, pos: Vec2) {
    world.insert(entity, local(pos));
    world.insert(entity, global(pos));
}

fn make_dynamic(gravity_scale: f32) -> Rigidbody2D {
    Rigidbody2D {
        gravity_scale,
        ..Rigidbody2D::default()
    }
}

fn make_static() -> Rigidbody2D {
    Rigidbody2D {
        body_type: BodyType2D::Static,
        ..Rigidbody2D::default()
    }
}

fn collision_events_for_pair(
    app: &App,
    a: Entity,
    b: Entity,
) -> Vec<(Entity, Entity, &'static str)> {
    app.world
        .read_events::<CollisionEvent2D>()
        .map(|evs| {
            evs.iter()
                .filter(|ev| {
                    (ev.entity_a == a && ev.entity_b == b) || (ev.entity_a == b && ev.entity_b == a)
                })
                .map(|ev| {
                    let kind = match ev.kind {
                        CollisionEventKind2D::Enter => "Enter",
                        CollisionEventKind2D::Stay => "Stay",
                        CollisionEventKind2D::Exit => "Exit",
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
                .filter(|ev| {
                    (ev.entity_a == a && ev.entity_b == b) || (ev.entity_a == b && ev.entity_b == a)
                })
                .map(|ev| match ev.kind {
                    TriggerEventKind2D::Enter => "Enter",
                    TriggerEventKind2D::Stay => "Stay",
                    TriggerEventKind2D::Exit => "Exit",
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
