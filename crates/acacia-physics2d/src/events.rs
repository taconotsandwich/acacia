//! Collision and trigger events emitted by 2D physics. Mirrors
//! [`crates/acacia-physics/src/events.rs`](crates/acacia-physics/src/events.rs)
//! with 2D-appropriate types — `Vec2` positions/normals and a scalar
//! `total_tangent_impulse` (rapier2d's `TangentImpulse<f32>` is
//! `na::Vector1<f32>`, i.e. a 1-component vector around the contact normal).
//!
//! Slice B1 deliberate deviation: Stay events are included for parity with
//! the 3D crate. Spec 6b lines 436-445 only mandate Enter/Exit; users wanting
//! per-tick contact tracking would otherwise need to maintain their own
//! frame-delta diff.

use acacia_core::Entity;
use acacia_ecs::Event;
use glam::Vec2;
use serde::{Deserialize, Serialize};
use smallvec::SmallVec;

/// One ECS event per pair-per-tick. `entity_a` and `entity_b` are sorted by
/// id so consumers can dedupe without remembering ordering.
#[derive(Debug, Clone)]
pub struct CollisionEvent2D {
    pub entity_a: Entity,
    pub entity_b: Entity,
    pub kind: CollisionEventKind2D,
    pub contact_points: SmallVec<[ContactPoint2D; 4]>,
    pub total_normal_impulse: f32,
    /// Scalar in 2D (rapier `TangentImpulse = Vector1<f32>`). Spec line 426
    /// asks for `Vec2`; see plan deviation §8.
    pub total_tangent_impulse: f32,
}

impl Event for CollisionEvent2D {}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CollisionEventKind2D {
    Enter,
    Stay,
    Exit,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ContactPoint2D {
    pub position: Vec2,
    pub normal: Vec2,
    pub penetration: f32,
    pub impulse: f32,
}

#[derive(Debug, Clone, Copy)]
pub struct TriggerEvent2D {
    pub entity_a: Entity,
    pub entity_b: Entity,
    pub kind: TriggerEventKind2D,
}

impl Event for TriggerEvent2D {}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TriggerEventKind2D {
    Enter,
    Stay,
    Exit,
}

/// Fired when a `Joint2D` exceeds its configured break force / torque
/// threshold. Mirrors the 3D `JointBrokenEvent` (with `Joint2D`-specific
/// fields). The joint's rapier constraint is removed before the event is
/// emitted; `Joint2D::broken` is set to `true` on the component so listeners
/// can correlate the event with the surviving entity.
#[derive(Debug, Clone, PartialEq)]
pub struct JointBreakEvent2D {
    /// The entity owning the `Joint2D` component.
    pub joint_entity: Entity,
    /// The body acting as anchor A.
    pub body_a: Entity,
    /// The body acting as anchor B.
    pub body_b: Entity,
    /// Estimated breaking force (impulse / dt) at the step the break was
    /// detected. Zero if only the torque threshold was exceeded.
    pub breaking_force: f32,
    /// Estimated breaking torque at the step the break was detected. Zero if
    /// only the force threshold was exceeded.
    pub breaking_torque: f32,
}

impl Event for JointBreakEvent2D {}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn collision_event_kind_serializes_snake_case() {
        let s = serde_json::to_string(&CollisionEventKind2D::Enter).unwrap();
        assert_eq!(s, "\"enter\"");
        let s = serde_json::to_string(&CollisionEventKind2D::Stay).unwrap();
        assert_eq!(s, "\"stay\"");
        let s = serde_json::to_string(&CollisionEventKind2D::Exit).unwrap();
        assert_eq!(s, "\"exit\"");
    }

    #[test]
    fn trigger_event_kind_serializes_snake_case() {
        let s = serde_json::to_string(&TriggerEventKind2D::Enter).unwrap();
        assert_eq!(s, "\"enter\"");
    }

    #[test]
    fn joint_break_event_2d_constructs() {
        let e = JointBreakEvent2D {
            joint_entity: Entity::new(3, 1),
            body_a: Entity::new(1, 1),
            body_b: Entity::new(2, 1),
            breaking_force: 200.0,
            breaking_torque: 50.0,
        };
        assert_eq!(e.breaking_force, 200.0);
        assert_eq!(e.breaking_torque, 50.0);
    }
}
