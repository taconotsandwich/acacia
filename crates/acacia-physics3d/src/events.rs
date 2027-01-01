use acacia_core::{Entity, PhysicsEventPhase, Vector3};
use acacia_ecs::Event;
use smallvec::SmallVec;

pub type ContactPoint3D = acacia_physics_core::ContactPoint<Vector3>;

/// One event per touching pair and step, less the `Stay` of a pair whose
/// bodies are all asleep or static ([`PhysicsEventPhase::Stay`]).
#[derive(Debug, Clone, PartialEq)]
#[non_exhaustive]
pub struct CollisionEvent3D {
    pub entity_a: Entity,
    pub entity_b: Entity,
    pub phase: PhysicsEventPhase,
    contacts: SmallVec<[ContactPoint3D; 4]>,
    pub total_normal_impulse: f32,
    /// As `entity_a` sees it; `entity_b` feels its negation.
    pub total_tangent_impulse: Vector3,
    /// The linear velocity of `entity_b`'s body minus that of `entity_a`'s
    /// body, at the start of the step that reported the contact: how fast
    /// `entity_b` moves as seen from `entity_a`. A collider without a body
    /// counts as still, and the `Exit` of a pair whose body was removed
    /// carries zero.
    pub relative_velocity: Vector3,
}

impl CollisionEvent3D {
    /// The contact points, each normal pointing from `entity_a` to
    /// `entity_b`.
    pub fn contacts(&self) -> &[ContactPoint3D] {
        &self.contacts
    }

    pub(crate) fn from_parts(
        entity_a: Entity,
        entity_b: Entity,
        phase: PhysicsEventPhase,
        contacts: SmallVec<[ContactPoint3D; 4]>,
        total_normal_impulse: f32,
        total_tangent_impulse: Vector3,
        relative_velocity: Vector3,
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

    pub(crate) fn contacts_offset() -> usize {
        core::mem::offset_of!(Self, contacts)
    }
}

impl Event for CollisionEvent3D {}

/// One event per overlapping trigger pair and step, less the `Stay` of a
/// pair whose bodies are all asleep or static ([`PhysicsEventPhase::Stay`]).
#[derive(Debug, Clone, PartialEq)]
#[non_exhaustive]
pub struct TriggerEvent3D {
    pub entity_a: Entity,
    pub entity_b: Entity,
    pub phase: PhysicsEventPhase,
}

impl Event for TriggerEvent3D {}

#[derive(Debug, Clone, PartialEq)]
#[non_exhaustive]
pub struct JointBrokenEvent3D {
    pub joint_entity: Entity,
    pub body_a: Entity,
    pub body_b: Entity,
    pub breaking_force: f32,
    pub breaking_torque: f32,
}

impl Event for JointBrokenEvent3D {}

#[cfg(test)]
#[path = "tests/events/mod.rs"]
mod tests;
