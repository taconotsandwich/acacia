//! The rapier2d-backed implementation of [`PhysicsBackend2D`].
//!
//! `RapierBackend2D` owns one rapier2d simulation context plus the ECS-Entity ↔
//! rapier-handle maps. The engine-facing `PhysicsWorld2D` facade (in
//! `acacia-physics2d`) drives it through the object-safe [`PhysicsBackend2D`]
//! trait; the facade owns per-world `gravity` and the pending joint-break events
//! and passes gravity into [`RapierBackend2D::step_simulation`] each tick.

use std::any::Any;

use acacia_core::Entity;
use glam::Vec2;
use hashbrown::{HashMap, HashSet};
use rapier2d::dynamics::CoefficientCombineRule;
use rapier2d::geometry::NEW_CONTACT_BIT;
use rapier2d::parry::query::ShapeCastOptions;
use rapier2d::parry::utils::PoseOpt;
use rapier2d::prelude::*;
use smallvec::SmallVec;

use acacia_physics2d::backend::{PhysicsBackend2D, PhysicsLiveEntities2D};
use acacia_physics2d::components::{
    BodyType2D, Collider2D, ColliderProps2D, CombineMode2D, Joint2D, JointType2D, Rigidbody2D,
};
use acacia_physics2d::events::{
    CollisionEvent2D, CollisionEventKind2D, ContactPoint2D, TriggerEvent2D, TriggerEventKind2D,
};
use acacia_physics2d::queries::{
    OverlapHit2D, PhysicsHit2D, PhysicsQuery2D, QueryShape2D, QueryTriggerMode2D,
};
use acacia_physics2d::resources::force_buffer::ForceEntry2D;

use crate::conversions::{
    pos_angle_from_pose, pose_from_pos_angle, vec2_from_rapier, vec2_to_rapier,
};

#[inline]
fn entity_to_u64(e: Entity) -> u64 {
    (e.generation() as u64) << 32 | e.index() as u64
}

#[inline]
fn entity_from_u64(v: u64) -> Entity {
    Entity::new(v as u32, (v >> 32) as u32)
}

/// Combine two depenetration components on a single axis: keep whichever pushes
/// further from zero. 2D mirror of the 3D helper of the same name.
#[inline]
fn max_toward(a: f32, b: f32) -> f32 {
    if a.abs() >= b.abs() {
        a
    } else {
        b
    }
}

/// One rapier2d simulation context plus ECS-Entity ↔ rapier-handle maps. The
/// concrete backend behind a [`acacia_physics2d::PhysicsWorld2D`]; gravity and
/// pending joint-break events live on the facade, not here.
pub struct RapierBackend2D {
    pub(crate) pipeline: PhysicsPipeline,
    pub(crate) rigid_body_set: RigidBodySet,
    pub(crate) collider_set: ColliderSet,
    pub(crate) impulse_joint_set: ImpulseJointSet,
    pub(crate) multibody_joint_set: MultibodyJointSet,
    pub(crate) soft_body_set: SoftBodySet,
    pub(crate) island_manager: IslandManager,
    pub(crate) broad_phase: BroadPhaseBvh,
    pub(crate) narrow_phase: NarrowPhase,
    pub(crate) ccd_solver: CCDSolver,
    pub(crate) integration_parameters: IntegrationParameters,

    pub(crate) entity_to_body: HashMap<Entity, RigidBodyHandle>,
    pub(crate) body_to_entity: HashMap<RigidBodyHandle, Entity>,
    pub(crate) entity_to_collider: HashMap<Entity, ColliderHandle>,
    pub(crate) collider_to_entity: HashMap<ColliderHandle, Entity>,
    /// ECS entity → rapier impulse-joint handle. The joint entity is distinct
    /// from `body_a` / `body_b`; it owns the `Joint2D` component.
    pub(crate) entity_to_joint: HashMap<Entity, ImpulseJointHandle>,

    /// Currently active contact pairs (sorted by raw entity id). Maintained
    /// across ticks so `collect_events` can derive Enter / Stay / Exit by
    /// diffing against the current step's contact set.
    pub(crate) active_collisions: HashSet<[u64; 2]>,
    /// Currently active trigger (sensor) overlaps. Same convention.
    pub(crate) active_triggers: HashSet<[u64; 2]>,
    event_collision_pairs_scratch: HashSet<[u64; 2]>,
    event_trigger_pairs_scratch: HashSet<[u64; 2]>,
    /// Filled by `collect_events` at the end of each step, drained by the
    /// publish system (through the facade). `pub` so white-box tests can seed
    /// events via the downcast handle.
    pub pending_collision_events: Vec<CollisionEvent2D>,
    pub pending_trigger_events: Vec<TriggerEvent2D>,
    cleanup_tracked_entities: Vec<Entity>,
}

impl RapierBackend2D {
    pub fn new() -> Self {
        Self {
            pipeline: PhysicsPipeline::new(),
            rigid_body_set: RigidBodySet::new(),
            collider_set: ColliderSet::new(),
            impulse_joint_set: ImpulseJointSet::new(),
            multibody_joint_set: MultibodyJointSet::new(),
            soft_body_set: SoftBodySet::new(),
            island_manager: IslandManager::new(),
            broad_phase: BroadPhaseBvh::new(),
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
            pending_collision_events: Vec::new(),
            pending_trigger_events: Vec::new(),
            cleanup_tracked_entities: Vec::new(),
        }
    }

    pub fn lookup_body(&self, entity: Entity) -> Option<RigidBodyHandle> {
        self.entity_to_body.get(&entity).copied()
    }

    pub fn lookup_collider(&self, entity: Entity) -> Option<ColliderHandle> {
        self.entity_to_collider.get(&entity).copied()
    }

    /// Borrow the live rapier `RigidBody` for an entity, if it has one.
    pub fn get_body(&self, entity: Entity) -> Option<&RigidBody> {
        let handle = self.lookup_body(entity)?;
        self.rigid_body_set.get(handle)
    }

    /// Borrow the live rapier `Collider` for an entity, if it has one.
    /// Useful for external observers (tests, debug overlays) that need to
    /// read the world-space position of a parented collider.
    pub fn get_collider(&self, entity: Entity) -> Option<&Collider> {
        let handle = self.lookup_collider(entity)?;
        self.collider_set.get(handle)
    }

    /// Mutably borrow the live rapier `RigidBody` for an entity, if it has one.
    pub fn get_body_mut(&mut self, entity: Entity) -> Option<&mut RigidBody> {
        let handle = self.lookup_body(entity)?;
        self.rigid_body_set.get_mut(handle)
    }

    /// Look up the rapier joint handle for a `Joint2D`-bearing entity.
    pub fn lookup_joint(&self, entity: Entity) -> Option<ImpulseJointHandle> {
        self.entity_to_joint.get(&entity).copied()
    }

    /// Insert a rapier impulse joint and record the entity ↔ handle mapping.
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

    /// Remove just a collider (not its parent body).
    pub fn remove_collider(&mut self, entity: Entity) {
        if let Some(ch) = self.entity_to_collider.remove(&entity) {
            self.collider_set.remove(
                ch,
                &mut self.island_manager,
                &mut self.rigid_body_set,
                &mut self.soft_body_set,
                true,
            );
            self.collider_to_entity.remove(&ch);
        }
    }

    /// Build `shape` and attach it to `body_handle` as `entity`'s own
    /// collider. No-op when the shape cannot be built.
    fn insert_own_collider(
        &mut self,
        entity: Entity,
        body_handle: RigidBodyHandle,
        shape: &Collider2D,
        props: Option<&ColliderProps2D>,
    ) {
        if let Some(rapier_col) = build_rapier_collider(shape, props) {
            let ch = self.collider_set.insert_with_parent(
                rapier_col,
                body_handle,
                &mut self.rigid_body_set,
            );
            self.entity_to_collider.insert(entity, ch);
            self.collider_to_entity.insert(ch, entity);
        }
    }

    /// Return every entity currently tracked as a child collider in this
    /// world (i.e., has a `ColliderHandle` but no `RigidBodyHandle`).
    pub fn tracked_child_collider_entities(&self) -> Vec<Entity> {
        self.entity_to_collider
            .keys()
            .copied()
            .filter(|e| !self.entity_to_body.contains_key(e))
            .collect()
    }

    /// One rapier step at the supplied dt under `gravity`, then
    /// `collect_events`. Pure rapier on the step itself; `collect_events` reads
    /// back from the NarrowPhase and walks `active_collisions` /
    /// `active_triggers` to derive Enter / Stay / Exit events.
    pub fn step_simulation(&mut self, dt: f32, gravity: Vec2) {
        self.integration_parameters.dt = dt;
        self.pipeline.step(
            vec2_to_rapier(gravity),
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

    /// Canonical pair key (smaller raw value first) so `(a, b)` and `(b, a)`
    /// hash to the same slot.
    fn pair_key(a: Entity, b: Entity) -> [u64; 2] {
        let ra = entity_to_u64(a);
        let rb = entity_to_u64(b);
        if ra <= rb {
            [ra, rb]
        } else {
            [rb, ra]
        }
    }

    /// Read the NarrowPhase and populate `pending_*_events` with Enter / Stay
    /// / Exit. Direct port of `crates/acacia-physics3d/src/resources/world.rs:
    /// 375-490` with 2D types.
    fn collect_events(&mut self) {
        self.event_collision_pairs_scratch.clear();
        self.event_trigger_pairs_scratch.clear();

        for pair in self.narrow_phase.contact_pairs() {
            let entity_a = match self.collider_to_entity.get(&pair.collider1) {
                Some(&e) => e,
                None => continue,
            };
            let entity_b = match self.collider_to_entity.get(&pair.collider2) {
                Some(&e) => e,
                None => continue,
            };

            if !pair.has_any_active_contact() {
                continue;
            }

            let key = Self::pair_key(entity_a, entity_b);
            self.event_collision_pairs_scratch.insert(key);

            let kind = if self.active_collisions.contains(&key) {
                CollisionEventKind2D::Stay
            } else {
                CollisionEventKind2D::Enter
            };

            let mut contact_points: SmallVec<[ContactPoint2D; 4]> = SmallVec::new();
            let mut total_normal_impulse = 0.0_f32;
            let mut total_tangent_impulse = 0.0_f32;

            let (Some(collider_a), Some(collider_b)) = (
                self.collider_set.get(pair.collider1),
                self.collider_set.get(pair.collider2),
            ) else {
                continue;
            };
            for manifold in pair.solver_manifolds() {
                let normal = vec2_from_rapier(manifold.data.normal);
                let pose_a = manifold.subshape_pos1().prepend_to(collider_a.position());
                let pose_b = manifold.subshape_pos2().prepend_to(collider_b.position());
                for sc in &manifold.data.solver_contacts {
                    // Solver contacts hold body-local anchors and no impulses;
                    // both live on the manifold point they were made from.
                    let id = sc.contact_id[0] & !NEW_CONTACT_BIT;
                    let Some(point) = manifold.points.get(id as usize) else {
                        continue;
                    };
                    let position = (pose_a * point.local_p1).midpoint(pose_b * point.local_p2);
                    contact_points.push(ContactPoint2D {
                        position: vec2_from_rapier(position),
                        normal,
                        penetration: -sc.dist,
                        impulse: point.data.warmstart_impulse,
                    });
                    total_normal_impulse += point.data.warmstart_impulse;
                    total_tangent_impulse += point.data.warmstart_tangent_impulse[0];
                }
            }

            // Canonicalize entity ordering for the emitted event so consumers
            // can dedupe with `min/max` semantics.
            let (ea, eb) = if entity_to_u64(entity_a) <= entity_to_u64(entity_b) {
                (entity_a, entity_b)
            } else {
                (entity_b, entity_a)
            };

            self.pending_collision_events.push(CollisionEvent2D {
                entity_a: ea,
                entity_b: eb,
                kind,
                contact_points,
                total_normal_impulse,
                total_tangent_impulse,
            });
        }

        for &key in &self.active_collisions {
            if !self.event_collision_pairs_scratch.contains(&key) {
                self.pending_collision_events.push(CollisionEvent2D {
                    entity_a: entity_from_u64(key[0]),
                    entity_b: entity_from_u64(key[1]),
                    kind: CollisionEventKind2D::Exit,
                    contact_points: SmallVec::new(),
                    total_normal_impulse: 0.0,
                    total_tangent_impulse: 0.0,
                });
            }
        }

        for (h1, h2, intersecting) in self.narrow_phase.intersection_pairs() {
            if !intersecting {
                continue;
            }
            let entity_a = match self.collider_to_entity.get(&h1) {
                Some(&e) => e,
                None => continue,
            };
            let entity_b = match self.collider_to_entity.get(&h2) {
                Some(&e) => e,
                None => continue,
            };
            let key = Self::pair_key(entity_a, entity_b);
            self.event_trigger_pairs_scratch.insert(key);

            let kind = if self.active_triggers.contains(&key) {
                TriggerEventKind2D::Stay
            } else {
                TriggerEventKind2D::Enter
            };
            let (ea, eb) = if entity_to_u64(entity_a) <= entity_to_u64(entity_b) {
                (entity_a, entity_b)
            } else {
                (entity_b, entity_a)
            };
            self.pending_trigger_events.push(TriggerEvent2D {
                entity_a: ea,
                entity_b: eb,
                kind,
            });
        }

        for &key in &self.active_triggers {
            if !self.event_trigger_pairs_scratch.contains(&key) {
                self.pending_trigger_events.push(TriggerEvent2D {
                    entity_a: entity_from_u64(key[0]),
                    entity_b: entity_from_u64(key[1]),
                    kind: TriggerEventKind2D::Exit,
                });
            }
        }

        self.active_collisions.clear();
        self.active_collisions
            .extend(self.event_collision_pairs_scratch.iter().copied());
        self.active_triggers.clear();
        self.active_triggers
            .extend(self.event_trigger_pairs_scratch.iter().copied());
        self.event_collision_pairs_scratch.clear();
        self.event_trigger_pairs_scratch.clear();
    }

    fn query_membership_predicate(
        query: PhysicsQuery2D,
    ) -> impl Fn(ColliderHandle, &Collider) -> bool {
        let mask = query.layers.unwrap_or(u32::MAX);
        move |_, collider| collider.collision_groups().memberships.bits() & mask != 0
    }

    fn build_query_filter<'a>(
        &self,
        query: PhysicsQuery2D,
        membership: &'a impl Fn(ColliderHandle, &Collider) -> bool,
    ) -> QueryFilter<'a> {
        let mut filter = QueryFilter::default().predicate(membership);
        if let Some(ignore) = query.ignore {
            if let Some(ch) = self.lookup_collider(ignore) {
                filter = filter.exclude_collider(ch);
            }
            if let Some(bh) = self.lookup_body(ignore) {
                filter = filter.exclude_rigid_body(bh);
            }
        }
        // UseGlobal currently resolves to Collide (Unity 2D default).
        match query.trigger_mode {
            QueryTriggerMode2D::Ignore => filter = filter.exclude_sensors(),
            QueryTriggerMode2D::Collide | QueryTriggerMode2D::UseGlobal => {}
        }
        filter
    }
}

impl Default for RapierBackend2D {
    fn default() -> Self {
        Self::new()
    }
}

::std::include!("backend/physics_backend/core.rs");
::std::include!("backend/physics_backend/queries.rs");

impl PhysicsBackend2D for RapierBackend2D {
    physics_backend_core!();
    physics_backend_queries!();
}

::std::include!("backend/builders.rs");

#[cfg(test)]
#[path = "tests/backend/mod.rs"]
mod tests;

#[cfg(kani)]
#[path = "proofs/query.rs"]
mod proofs;
