//! Rapier 3D physics backend.

pub mod builders;
mod events;
mod physics_backend;
mod query;

use acacia_core::{Entity, PhysicsEventPhase};
use acacia_physics_core::PhysicsLiveEntities;
use acacia_physics_rapier::dim3::RapierCore;
use acacia_physics3d::{CollisionEvent3D, TriggerEvent3D};
use glam::Vec3;
use rapier3d::prelude::*;
use smallvec::SmallVec;

/// The rapier-backed 3D physics backend wrapping [`RapierCore`].
pub struct RapierBackend3D {
    pub(crate) core: RapierCore,
    pub pending_collision_events: Vec<CollisionEvent3D>,
    pub pending_trigger_events: Vec<TriggerEvent3D>,
    /// The bodies that hold a force or torque after a step, kept so the list
    /// holds its capacity.
    forced_bodies: Vec<RigidBodyHandle>,
}

impl RapierBackend3D {
    pub fn new() -> Self {
        Self {
            core: RapierCore::new(),
            pending_collision_events: Vec::new(),
            pending_trigger_events: Vec::new(),
            forced_bodies: Vec::new(),
        }
    }

    /// Clear the forces and torques the bodies took into the last step, so
    /// each acts for one step. Only a body that holds one is borrowed mutably:
    /// Rapier takes a mutably borrowed body as changed by the user and goes
    /// over it again in its next step.
    pub(crate) fn reset_applied_forces(&mut self) {
        let bodies = &mut self.core.rigid_body_set;
        self.forced_bodies.extend(
            bodies
                .iter()
                .filter(|(_, body)| body.user_force() != Vector::ZERO || body.user_torque() != AngVector::ZERO)
                .map(|(handle, _)| handle),
        );
        for handle in self.forced_bodies.drain(..) {
            if let Some(body) = bodies.get_mut(handle) {
                body.reset_forces(false);
                body.reset_torques(false);
            }
        }
    }

    pub fn insert_body(&mut self, entity: Entity, body: RigidBody) -> RigidBodyHandle {
        self.core.insert_body(entity, body)
    }

    pub fn insert_collider(&mut self, entity: Entity, collider: Collider, parent: RigidBodyHandle) -> ColliderHandle {
        self.core.insert_collider(entity, collider, parent)
    }

    pub fn insert_collider_standalone(&mut self, entity: Entity, collider: Collider) -> ColliderHandle {
        self.core.insert_collider_standalone(entity, collider)
    }

    pub fn remove_collider(&mut self, entity: Entity) {
        self.core.remove_collider(entity);
    }

    pub fn lookup_entity_by_body(&self, handle: RigidBodyHandle) -> Option<Entity> {
        self.core.lookup_entity_by_body(handle)
    }

    pub fn lookup_entity_by_collider(&self, handle: ColliderHandle) -> Option<Entity> {
        self.core.lookup_entity_by_collider(handle)
    }

    pub fn lookup_body(&self, entity: Entity) -> Option<RigidBodyHandle> {
        self.core.lookup_body(entity)
    }

    pub fn lookup_collider(&self, entity: Entity) -> Option<ColliderHandle> {
        self.core.lookup_collider(entity)
    }

    pub fn body(&self, entity: Entity) -> Option<&RigidBody> {
        self.core.body(entity)
    }

    pub fn body_mut(&mut self, entity: Entity) -> Option<&mut RigidBody> {
        self.core.body_mut(entity)
    }

    pub fn tracked_entities(&self) -> Vec<Entity> {
        self.core.tracked_entities()
    }

    /// Drop what the entities missing from `live` left in the simulation, and
    /// queue the exit events of the collisions and triggers that ended with it.
    pub(crate) fn cleanup_dead_live(&mut self, live: &PhysicsLiveEntities) {
        let pending_collisions = &mut self.pending_collision_events;
        let pending_triggers = &mut self.pending_trigger_events;
        self.core.cleanup_dead_live(
            live,
            |entity_a, entity_b| {
                pending_collisions.push(acacia_physics3d::engine::collision_event_3d(
                    entity_a,
                    entity_b,
                    PhysicsEventPhase::Exit,
                    SmallVec::new(),
                    0.0,
                    Vec3::ZERO,
                    Vec3::ZERO,
                ));
            },
            |entity_a, entity_b| {
                pending_triggers.push(TriggerEvent3D {
                    entity_a,
                    entity_b,
                    phase: PhysicsEventPhase::Exit,
                });
            },
        );
    }

    pub fn collider_count(&self) -> usize {
        self.core.collider_count()
    }

    pub fn insert_joint(
        &mut self,
        entity: Entity,
        body_a: RigidBodyHandle,
        body_b: RigidBodyHandle,
        joint: impl Into<GenericJoint>,
    ) -> ImpulseJointHandle {
        self.core.insert_joint(entity, body_a, body_b, joint)
    }

    pub fn lookup_joint(&self, entity: Entity) -> Option<ImpulseJointHandle> {
        self.core.lookup_joint(entity)
    }

    pub fn joint_count(&self) -> usize {
        self.core.joint_count()
    }

    pub fn step_simulation(&mut self, gravity: &rapier3d::prelude::Vector) {
        self.core.step_pipeline(*gravity);
        self.collect_events();
    }

    pub fn attach_child_collider(
        &mut self,
        child_entity: Entity,
        parent_entity: Entity,
        collider: Collider,
    ) -> Option<ColliderHandle> {
        self.core.attach_child_collider(child_entity, parent_entity, collider)
    }
}

impl Default for RapierBackend3D {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
#[path = "tests/backend/mod.rs"]
mod tests;
