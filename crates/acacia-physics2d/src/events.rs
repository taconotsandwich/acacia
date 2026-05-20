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
}
