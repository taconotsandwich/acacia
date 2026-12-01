use acacia_core::{Entity, PhysicsEventPhase};
use acacia_ecs::Event;
use glam::Vec3;
use smallvec::SmallVec;

pub type ContactPoint3D = acacia_physics_core::ContactPoint<Vec3>;

#[derive(Debug, Clone, PartialEq)]
pub struct CollisionEvent3D {
    pub entity_a: Entity,
    pub entity_b: Entity,
    pub kind: PhysicsEventPhase,
    pub contact_points: SmallVec<[ContactPoint3D; 4]>,
    pub total_normal_impulse: f32,
    pub total_tangent_impulse: Vec3,
}

impl Event for CollisionEvent3D {}

#[derive(Debug, Clone, PartialEq)]
pub struct TriggerEvent3D {
    pub entity_a: Entity,
    pub entity_b: Entity,
    pub kind: PhysicsEventPhase,
}

impl Event for TriggerEvent3D {}

#[derive(Debug, Clone, PartialEq)]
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
