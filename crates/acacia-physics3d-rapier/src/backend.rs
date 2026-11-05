//! Rapier 3D physics backend.
//!
//! `RapierBackend3D` implements [`acacia_physics3d::PhysicsBackend3D`] on top of
//! rapier3d 0.32. It owns all backend state (body/collider/joint sets, the
//! pipeline, entity<->handle maps, tracked sets) and the collision/trigger event
//! synthesis. The engine-facing facade `PhysicsWorld3D` forwards to it through a
//! boxed trait object.

use std::any::Any;

use acacia_core::Entity;
use acacia_ecs::GlobalTransform3D;
use glam::{Quat, Vec3};
use hashbrown::{HashMap, HashSet};
use smallvec::SmallVec;

use rapier3d::prelude::*;

use acacia_physics3d::queries::{OverlapHit3D, PhysicsHit3D, PhysicsQueryFilter3D, QueryShape3D};
use acacia_physics3d::{
    BodyType3D, Collider3D as EcsCollider, ColliderProps3D, CollisionEvent3D, CollisionEventKind3D,
    ForceEntry3D, Joint3D, JointAxesMask3D, JointType3D, PhysicsBackend3D, PhysicsConfig3D,
    Rigidbody3D, TriggerEvent3D, TriggerEventKind3D,
};

use crate::conversions::{
    isometry_from_rapier, isometry_to_rapier, quat_to_rapier, vec3_from_rapier, vec3_to_rapier,
};

mod events;
mod query;

/// Encode an `Entity` as a raw `u64` for use in hash-set keys.
#[inline]
fn entity_to_u64(e: Entity) -> u64 {
    (e.generation() as u64) << 32 | e.index() as u64
}

/// Decode a raw `u64` back into an `Entity`.
#[inline]
fn entity_from_u64(v: u64) -> Entity {
    Entity::new(v as u32, (v >> 32) as u32)
}

/// The rapier-backed 3D physics backend wrapping Rapier's simulation state.
pub struct RapierBackend3D {
    pub(crate) pipeline: PhysicsPipeline,
    pub(crate) rigid_body_set: RigidBodySet,
    pub(crate) collider_set: ColliderSet,
    pub(crate) impulse_joint_set: ImpulseJointSet,
    pub(crate) multibody_joint_set: MultibodyJointSet,
    pub(crate) soft_body_set: SoftBodySet,
    pub(crate) island_manager: IslandManager,
    pub(crate) broad_phase: DefaultBroadPhase,
    pub(crate) narrow_phase: NarrowPhase,
    pub(crate) ccd_solver: CCDSolver,
    pub(crate) integration_parameters: IntegrationParameters,

    entity_to_body: HashMap<Entity, RigidBodyHandle>,
    body_to_entity: HashMap<RigidBodyHandle, Entity>,
    entity_to_collider: HashMap<Entity, ColliderHandle>,
    pub(crate) collider_to_entity: HashMap<ColliderHandle, Entity>,
    entity_to_joint: HashMap<Entity, ImpulseJointHandle>,

    /// Currently active contact pairs (normalized so smaller entity index comes first).
    active_collisions: HashSet<[u64; 2]>,
    /// Currently active trigger overlaps (normalized).
    active_triggers: HashSet<[u64; 2]>,
    event_collision_pairs_scratch: HashSet<[u64; 2]>,
    event_trigger_pairs_scratch: HashSet<[u64; 2]>,
    cleanup_live_entities: HashSet<Entity>,
    cleanup_tracked_entities: HashSet<Entity>,
    /// Pending collision events, drained by the caller after each step.
    pub pending_collision_events: Vec<CollisionEvent3D>,
    /// Pending trigger events, drained by the caller after each step.
    pub pending_trigger_events: Vec<TriggerEvent3D>,
}

impl RapierBackend3D {
    pub fn new() -> Self {
        Self {
            pipeline: PhysicsPipeline::new(),
            rigid_body_set: RigidBodySet::new(),
            collider_set: ColliderSet::new(),
            impulse_joint_set: ImpulseJointSet::new(),
            multibody_joint_set: MultibodyJointSet::new(),
            soft_body_set: SoftBodySet::new(),
            island_manager: IslandManager::new(),
            broad_phase: DefaultBroadPhase::new(),
            narrow_phase: NarrowPhase::new(),
            ccd_solver: CCDSolver::new(),
            integration_parameters: IntegrationParameters::default(),
            entity_to_body: HashMap::new(),
            body_to_entity: HashMap::new(),
            entity_to_collider: HashMap::new(),
            collider_to_entity: HashMap::new(),
            entity_to_joint: HashMap::new(),
            active_collisions: HashSet::new(),
            active_triggers: HashSet::new(),
            event_collision_pairs_scratch: HashSet::new(),
            event_trigger_pairs_scratch: HashSet::new(),
            cleanup_live_entities: HashSet::new(),
            cleanup_tracked_entities: HashSet::new(),
            pending_collision_events: Vec::new(),
            pending_trigger_events: Vec::new(),
        }
    }

    /// Insert a rigid body and map it to an ECS entity.
    /// Returns the Rapier handle.
    pub fn insert_body(&mut self, entity: Entity, body: RigidBody) -> RigidBodyHandle {
        let handle = self.rigid_body_set.insert(body);
        self.entity_to_body.insert(entity, handle);
        self.body_to_entity.insert(handle, entity);
        handle
    }

    /// Insert a collider attached to a rigid body and map it to an ECS entity.
    pub fn insert_collider(
        &mut self,
        entity: Entity,
        collider: Collider,
        parent: RigidBodyHandle,
    ) -> ColliderHandle {
        let handle =
            self.collider_set
                .insert_with_parent(collider, parent, &mut self.rigid_body_set);
        self.entity_to_collider.insert(entity, handle);
        self.collider_to_entity.insert(handle, entity);
        handle
    }

    /// Insert a collider without a parent body (static geometry).
    pub fn insert_collider_standalone(
        &mut self,
        entity: Entity,
        collider: Collider,
    ) -> ColliderHandle {
        let handle = self.collider_set.insert(collider);
        self.entity_to_collider.insert(entity, handle);
        self.collider_to_entity.insert(handle, entity);
        handle
    }

    /// Remove a collider (but not its parent body).
    pub fn remove_collider(&mut self, entity: Entity) {
        if let Some(collider_handle) = self.entity_to_collider.remove(&entity) {
            self.collider_set.remove(
                collider_handle,
                &mut self.island_manager,
                &mut self.rigid_body_set,
                &mut self.soft_body_set,
                true,
            );
            self.collider_to_entity.remove(&collider_handle);
        }
    }

    /// Look up the ECS entity for a Rapier rigid body handle.
    pub fn lookup_entity_by_body(&self, handle: RigidBodyHandle) -> Option<Entity> {
        self.body_to_entity.get(&handle).copied()
    }

    /// Look up the ECS entity for a Rapier collider handle.
    pub fn lookup_entity_by_collider(&self, handle: ColliderHandle) -> Option<Entity> {
        self.collider_to_entity.get(&handle).copied()
    }

    /// Look up the Rapier rigid body handle for an ECS entity.
    pub fn lookup_body(&self, entity: Entity) -> Option<RigidBodyHandle> {
        self.entity_to_body.get(&entity).copied()
    }

    /// Look up the Rapier collider handle for an ECS entity.
    pub fn lookup_collider(&self, entity: Entity) -> Option<ColliderHandle> {
        self.entity_to_collider.get(&entity).copied()
    }

    /// Get a reference to a Rapier rigid body by entity.
    pub fn get_body(&self, entity: Entity) -> Option<&RigidBody> {
        self.entity_to_body
            .get(&entity)
            .and_then(|h| self.rigid_body_set.get(*h))
    }

    /// Get a mutable reference to a Rapier rigid body by entity.
    pub fn get_body_mut(&mut self, entity: Entity) -> Option<&mut RigidBody> {
        self.entity_to_body
            .get(&entity)
            .copied()
            .and_then(|h| self.rigid_body_set.get_mut(h))
    }

    /// Return a snapshot of all entities currently tracked (i.e. that have a
    /// Rapier rigid body).
    pub fn tracked_entities(&self) -> Vec<Entity> {
        self.entity_to_body.keys().copied().collect()
    }

    pub(crate) fn cleanup_dead_with_alive(
        &mut self,
        alive_entities: impl IntoIterator<Item = Entity>,
    ) {
        self.cleanup_live_entities.clear();
        self.cleanup_live_entities.extend(alive_entities);

        self.cleanup_tracked_entities.clear();
        self.cleanup_tracked_entities
            .extend(self.entity_to_body.keys().copied());

        while let Some(entity) = self.cleanup_tracked_entities.iter().next().copied() {
            self.cleanup_tracked_entities.remove(&entity);
            if !self.cleanup_live_entities.contains(&entity) {
                self.remove_body(entity);
            }
        }

        // A child entity's collider hangs off its parent's body, so the body
        // pass above leaves it behind when only the child is gone.
        self.cleanup_tracked_entities
            .extend(self.entity_to_collider.keys().copied());

        while let Some(entity) = self.cleanup_tracked_entities.iter().next().copied() {
            self.cleanup_tracked_entities.remove(&entity);
            if !self.cleanup_live_entities.contains(&entity) {
                self.remove_collider(entity);
            }
        }

        self.cleanup_live_entities.clear();
    }

    /// Number of tracked colliders.
    pub fn collider_count(&self) -> usize {
        self.entity_to_collider.len()
    }

    /// Insert a Rapier joint connecting two bodies and map it to an ECS entity.
    pub fn insert_joint(
        &mut self,
        entity: Entity,
        body_a: RigidBodyHandle,
        body_b: RigidBodyHandle,
        joint: impl Into<GenericJoint>,
    ) -> ImpulseJointHandle {
        let handle = self.impulse_joint_set.insert(body_a, body_b, joint, true);
        self.entity_to_joint.insert(entity, handle);
        handle
    }

    /// Look up the Rapier joint handle for an ECS entity.
    pub fn lookup_joint(&self, entity: Entity) -> Option<ImpulseJointHandle> {
        self.entity_to_joint.get(&entity).copied()
    }

    /// Number of tracked joints.
    pub fn joint_count(&self) -> usize {
        self.entity_to_joint.len()
    }

    /// Step the Rapier physics simulation by one tick, then collect collision/trigger events.
    pub fn step_simulation(&mut self, gravity: &rapier3d::prelude::Vector) {
        self.pipeline.step(
            *gravity,
            &self.integration_parameters,
            &mut self.island_manager,
            &mut self.broad_phase,
            &mut self.narrow_phase,
            &mut self.rigid_body_set,
            &mut self.collider_set,
            &mut self.impulse_joint_set,
            &mut self.multibody_joint_set,
            &mut self.soft_body_set,
            &mut self.ccd_solver,
            &(),
            &(),
        );
        self.collect_events();
    }

    /// Attach a child collider to an existing body, mapping it to `child_entity`.
    ///
    /// This is the building block for compound collider patterns where child entities carry
    /// colliders that belong to a parent rigid body. Returns the collider handle if the parent
    /// body exists, or `None` otherwise.
    pub fn attach_child_collider(
        &mut self,
        child_entity: Entity,
        parent_entity: Entity,
        collider: Collider,
    ) -> Option<ColliderHandle> {
        let body_handle = self.entity_to_body.get(&parent_entity).copied()?;
        let handle =
            self.collider_set
                .insert_with_parent(collider, body_handle, &mut self.rigid_body_set);
        self.entity_to_collider.insert(child_entity, handle);
        self.collider_to_entity.insert(handle, child_entity);
        Some(handle)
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
