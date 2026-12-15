//! The rapier2d-backed implementation of [`acacia_physics2d::backend::PhysicsBackend2D`].

pub(crate) mod builders;
mod physics_backend;

use acacia_core::Entity;
use acacia_physics_rapier::dim2::RapierCore;
use acacia_physics2d::components::{Collider2D, ColliderProps2D};
use acacia_physics2d::events::{CollisionEvent2D, TriggerEvent2D};
use acacia_physics2d::queries::{PhysicsQueryFilter2D, QueryTriggerMode2D};
use glam::Vec2;
use rapier2d::prelude::{
    Collider, ColliderHandle, GenericJoint, ImpulseJointHandle, QueryFilter, RigidBody, RigidBodyHandle,
};
#[cfg(kani)]
use rapier2d::prelude::{ColliderBuilder, Group, InteractionGroups, InteractionTestMode};

use self::builders::build_rapier_collider;
#[cfg(kani)]
use self::builders::compute_interaction_groups;

/// One rapier2d simulation context driving [`acacia_physics2d::PhysicsWorld2D`].
pub struct RapierBackend2D {
    pub(crate) core: RapierCore,
    pub pending_collision_events: Vec<CollisionEvent2D>,
    pub pending_trigger_events: Vec<TriggerEvent2D>,
}

impl RapierBackend2D {
    pub fn new() -> Self {
        Self {
            core: RapierCore::new(),
            pending_collision_events: Vec::new(),
            pending_trigger_events: Vec::new(),
        }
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

    pub fn collider(&self, entity: Entity) -> Option<&Collider> {
        self.core.collider(entity)
    }

    pub fn body_mut(&mut self, entity: Entity) -> Option<&mut RigidBody> {
        self.core.body_mut(entity)
    }

    pub fn lookup_joint(&self, entity: Entity) -> Option<ImpulseJointHandle> {
        self.core.lookup_joint(entity)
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

    pub fn remove_collider(&mut self, entity: Entity) {
        self.core.remove_collider(entity);
    }

    fn insert_own_collider(
        &mut self,
        entity: Entity,
        body_handle: RigidBodyHandle,
        shape: &Collider2D,
        props: Option<&ColliderProps2D>,
    ) {
        if let Some(rapier_col) = build_rapier_collider(shape, props) {
            self.core.insert_collider(entity, rapier_col, body_handle);
        }
    }

    pub fn tracked_child_collider_entities(&self) -> Vec<Entity> {
        self.core.tracked_child_collider_entities()
    }

    pub fn step_simulation(&mut self, dt: f32, gravity: Vec2) {
        self.core.integration_parameters.dt = dt;
        self.core
            .step_pipeline(acacia_physics_rapier::dim2::vec2_to_rapier(gravity));
        self.collect_events();
    }

    fn collect_events(&mut self) {
        self.core.collect_events(
            true,
            &mut self.pending_collision_events,
            &mut self.pending_trigger_events,
            |entity_a, entity_b, phase, contacts, total_normal_impulse, total_tangent_impulse| CollisionEvent2D {
                entity_a,
                entity_b,
                phase,
                contacts,
                total_normal_impulse,
                total_tangent_impulse,
            },
            |entity_a, entity_b, phase| TriggerEvent2D {
                entity_a,
                entity_b,
                phase,
            },
        );
    }

    fn query_membership_predicate(query: PhysicsQueryFilter2D) -> impl Fn(ColliderHandle, &Collider) -> bool {
        RapierCore::query_membership_predicate(query.layers.map_or(u32::MAX, acacia_physics2d::PhysicsLayerMask::value))
    }

    fn build_query_filter<'a>(
        &self,
        query: PhysicsQueryFilter2D,
        membership: &'a impl Fn(ColliderHandle, &Collider) -> bool,
    ) -> QueryFilter<'a> {
        let exclude_sensors = matches!(query.trigger_mode, QueryTriggerMode2D::Ignore);
        let exclude_solids = matches!(query.trigger_mode, QueryTriggerMode2D::Only);
        self.core
            .build_query_filter(membership, query.ignore, exclude_sensors, exclude_solids)
    }
}

impl Default for RapierBackend2D {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
#[path = "tests/backend/mod.rs"]
mod tests;

#[cfg(kani)]
#[path = "proofs/groups.rs"]
mod group_proofs;

#[cfg(kani)]
#[path = "proofs/query.rs"]
mod proofs;
