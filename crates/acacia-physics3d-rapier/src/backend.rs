//! Rapier 3D physics backend.

use std::any::Any;

use acacia_core::{BodyType, Entity, PhysicsEventPhase};
use acacia_ecs::GlobalTransform3D;
use acacia_physics_rapier::common::configure_joint_limits_and_motor;
use acacia_physics_rapier::dim3::{
    RapierCore, body_type_to_rapier, interaction_groups, isometry_from_rapier, isometry_to_rapier, quat_to_rapier,
    vec3_from_rapier, vec3_to_rapier,
};
use acacia_physics3d::queries::{OverlapHit3D, PhysicsHit3D, PhysicsQueryFilter3D, QueryShape3D};
use acacia_physics3d::{
    Collider3D as EcsCollider, ColliderProps3D, CollisionEvent3D, ForceEntry3D, Joint3D, JointAxesMask3D, JointType3D,
    PhysicsBackend3D, PhysicsConfig3D, Rigidbody3D, TriggerEvent3D,
};
use glam::{Quat, Vec3};
use rapier3d::prelude::*;
use smallvec::SmallVec;

mod events;
mod query;

/// The rapier-backed 3D physics backend wrapping [`RapierCore`].
pub struct RapierBackend3D {
    pub(crate) core: RapierCore,
    pub pending_collision_events: Vec<CollisionEvent3D>,
    pub pending_trigger_events: Vec<TriggerEvent3D>,
}

impl RapierBackend3D {
    pub fn new() -> Self {
        Self {
            core: RapierCore::new(),
            pending_collision_events: Vec::new(),
            pending_trigger_events: Vec::new(),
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

    pub fn get_body(&self, entity: Entity) -> Option<&RigidBody> {
        self.core.get_body(entity)
    }

    pub fn get_body_mut(&mut self, entity: Entity) -> Option<&mut RigidBody> {
        self.core.get_body_mut(entity)
    }

    pub fn tracked_entities(&self) -> Vec<Entity> {
        self.core.tracked_entities()
    }

    pub(crate) fn cleanup_dead_with_alive(&mut self, alive_entities: impl IntoIterator<Item = Entity>) {
        let pending_collisions = &mut self.pending_collision_events;
        let pending_triggers = &mut self.pending_trigger_events;
        self.core.cleanup_dead_with_alive(
            alive_entities,
            |entity_a, entity_b| {
                pending_collisions.push(CollisionEvent3D {
                    entity_a,
                    entity_b,
                    kind: PhysicsEventPhase::Exit,
                    contact_points: SmallVec::new(),
                    total_normal_impulse: 0.0,
                    total_tangent_impulse: Vec3::ZERO,
                });
            },
            |entity_a, entity_b| {
                pending_triggers.push(TriggerEvent3D {
                    entity_a,
                    entity_b,
                    kind: PhysicsEventPhase::Exit,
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

::std::include!("backend/physics_backend.rs");
::std::include!("backend/builders.rs");

#[cfg(test)]
#[path = "tests/backend/mod.rs"]
mod tests;
