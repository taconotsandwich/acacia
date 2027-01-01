//! Collision and trigger events emitted by 2D physics. Mirrors
//! [`crates/acacia-physics3d/src/events.rs`](crates/acacia-physics3d/src/events.rs)
//! with 2D-appropriate types — `Vector2` positions/normals and a scalar
//! `total_tangent_impulse` (rapier2d's `TangentImpulse<f32>` is
//! `na::Vector1<f32>`, i.e. a 1-component vector around the contact normal).
//!
//! As in the 3D crate, a pair that keeps touching sends `Stay` on every step
//! that leaves a body of it awake, so a reader tracks a contact without a
//! diff of its own; a pair whose bodies are all asleep or static sends none
//! ([`PhysicsEventPhase::Stay`]).

use acacia_core::{Entity, PhysicsEventPhase, Vector2};
use acacia_ecs::Event;
use smallvec::SmallVec;

/// One event per touching pair and step, less the `Stay` of a pair whose
/// bodies are all asleep or static ([`PhysicsEventPhase::Stay`]).
/// `entity_a` and `entity_b` are sorted by id so consumers can dedupe
/// without remembering ordering.
#[derive(Debug, Clone)]
#[non_exhaustive]
pub struct CollisionEvent2D {
    pub entity_a: Entity,
    pub entity_b: Entity,
    pub phase: PhysicsEventPhase,
    contacts: SmallVec<[ContactPoint2D; 4]>,
    pub total_normal_impulse: f32,
    /// Signed along the contact tangent as `entity_a` sees it; `entity_b`
    /// feels its negation.
    pub total_tangent_impulse: f32,
    /// The linear velocity of `entity_b`'s body minus that of `entity_a`'s
    /// body, at the start of the step that reported the contact: how fast
    /// `entity_b` moves as seen from `entity_a`. A collider without a body
    /// counts as still, and the `Exit` of a pair whose body was removed
    /// carries zero.
    pub relative_velocity: Vector2,
}

impl CollisionEvent2D {
    /// The contact points, each normal pointing from `entity_a` to
    /// `entity_b`.
    pub fn contacts(&self) -> &[ContactPoint2D] {
        &self.contacts
    }

    pub(crate) fn from_parts(
        entity_a: Entity,
        entity_b: Entity,
        phase: PhysicsEventPhase,
        contacts: SmallVec<[ContactPoint2D; 4]>,
        total_normal_impulse: f32,
        total_tangent_impulse: f32,
        relative_velocity: Vector2,
    ) -> Self {
        Self {
            entity_a,
            entity_b,
            phase,
            contacts,
            total_normal_impulse,
            total_tangent_impulse,
            relative_velocity,
        }
    }
}

impl Event for CollisionEvent2D {}

pub type ContactPoint2D = acacia_physics_core::ContactPoint<Vector2>;

/// One event per overlapping trigger pair and step, less the `Stay` of a
/// pair whose bodies are all asleep or static ([`PhysicsEventPhase::Stay`]).
#[derive(Debug, Clone, Copy)]
#[non_exhaustive]
pub struct TriggerEvent2D {
    pub entity_a: Entity,
    pub entity_b: Entity,
    pub phase: PhysicsEventPhase,
}

impl Event for TriggerEvent2D {}

/// Fired when a `Joint2D` exceeds its configured break force / torque
/// threshold. Mirrors the 3D `JointBrokenEvent` (with `Joint2D`-specific
/// fields). The joint's rapier constraint is removed before the event is
/// emitted; `Joint2D::broken` is set to `true` on the component so listeners
/// can correlate the event with the surviving entity.
#[derive(Debug, Clone, PartialEq)]
#[non_exhaustive]
pub struct JointBrokenEvent2D {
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

impl Event for JointBrokenEvent2D {}

#[cfg(test)]
#[path = "tests/events/mod.rs"]
mod tests;
