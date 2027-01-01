//! The engine-facing 2D physics facade (`PhysicsWorld2D`) and the multi-world
//! registry resource (`PhysicsWorlds2D`).
//!
//! `PhysicsWorld2D` is a thin, backend-agnostic facade: it forwards every
//! operation to a boxed [`PhysicsBackend2D`] and owns only the per-world
//! `gravity` (user-mutable, read at step time), the velocities of bodies the
//! backend has not built and the pending joint-break events (synthesized by the
//! API-side joint-break system rather than the backend). Constructing a world
//! requires an explicit backend via [`PhysicsWorld2D::from_backend`]; there is
//! no default backend. New worlds in the registry are minted through an
//! injected backend factory.

use std::any::Any;
use std::collections::BTreeMap;
use std::sync::Arc;

use acacia_core::{BodyType, Entity, Vector2};
use acacia_ecs::{Resource, World};
use acacia_physics_core::PhysicsLiveEntities;
use acacia_physics_core::inspection::{
    PhysicsDimensionInspection, PhysicsStepStats, PhysicsWorldSummary, configure_physics_inspection,
};
use hashbrown::{HashMap, HashSet};

use crate::backend::PhysicsBackend2D;
use crate::components::{Collider2D, ColliderShape2D, Joint2D, Rigidbody2D, WorldId2D};
use crate::events::{CollisionEvent2D, JointBrokenEvent2D, TriggerEvent2D};
use crate::queries::{PhysicsHit2D, PhysicsOverlap2D, PhysicsQueryFilter2D};
use crate::resources::force_buffer::ForceEntry2D;

/// Factory that mints a fresh backend for a newly-created world, seeded with the
/// world's gravity. Provided by the concrete backend crate (via the plugin).
pub type PhysicsBackendFactory2D = Arc<dyn Fn(Vector2) -> Box<dyn PhysicsBackend2D> + Send + Sync>;

/// One world's simulation, driven through a boxed [`PhysicsBackend2D`].
///
/// Per-world `gravity` is `pub` so callers can override it per world; it is
/// initialized from `PhysicsSettings2D.gravity` (or the registry's
/// `default_gravity`) at world creation and passed to `backend.step` each tick.
pub struct PhysicsWorld2D {
    backend: Box<dyn PhysicsBackend2D>,
    /// Per-world gravity, user-mutable; read at each `step`.
    pub gravity: Vector2,
    /// Filled by the joint-break-check system, drained by the publish system.
    pub pending_joint_broken_events: Vec<JointBrokenEvent2D>,
    unbuilt_bodies: HashMap<Entity, UnbuiltBody2D>,
    /// Entities whose body stands for a collider without an active rigidbody.
    /// Motion set on such an entity is for the body its rigidbody will get.
    collider_bodies: HashSet<Entity>,
}

/// The velocities set on a body before the backend built it, applied by the
/// sync that builds it.
#[derive(Clone, Copy, Default)]
struct UnbuiltBody2D {
    linear_velocity: Option<Vector2>,
    angular_velocity: Option<f32>,
}

impl PhysicsWorld2D {
    /// Build a world around a concrete backend with the given gravity.
    pub fn from_backend(backend: Box<dyn PhysicsBackend2D>, gravity: Vector2) -> Self {
        Self {
            backend,
            gravity,
            pending_joint_broken_events: Vec::new(),
            unbuilt_bodies: HashMap::new(),
            collider_bodies: HashSet::new(),
        }
    }

    /// Create or update the rapier body and (optional) collider for an entity.
    /// A body that is built here starts with the velocities set on it before.
    pub fn sync_entity(
        &mut self,
        entity: Entity,
        rb: &Rigidbody2D,
        global_pos: Vector2,
        global_rot: f32,
        collider: Option<&Collider2D>,
    ) {
        self.backend.sync_entity(entity, rb, global_pos, global_rot, collider);
        self.collider_bodies.remove(&entity);
        self.apply_unbuilt_body(entity);
    }

    /// Create or update the static body of a collider that no active rigidbody
    /// owns.
    pub(crate) fn sync_bare_collider(
        &mut self,
        entity: Entity,
        global_pos: Vector2,
        global_rot: f32,
        collider: &Collider2D,
    ) {
        let body = Rigidbody2D::default().with_body_type(BodyType::Static);
        self.backend
            .sync_entity(entity, &body, global_pos, global_rot, Some(collider));
        self.collider_bodies.insert(entity);
    }

    /// Whether the backend has built the body of the entity's rigidbody.
    fn has_built_rigidbody(&self, entity: Entity) -> bool {
        self.backend.has_body(entity) && !self.collider_bodies.contains(&entity)
    }

    /// Hand the built body the velocities set on it before.
    fn apply_unbuilt_body(&mut self, entity: Entity) {
        if self.unbuilt_bodies.is_empty() || !self.has_built_rigidbody(entity) {
            return;
        }
        let Some(unbuilt) = self.unbuilt_bodies.remove(&entity) else {
            return;
        };
        if let Some(velocity) = unbuilt.linear_velocity {
            self.backend.set_linear_velocity(entity, velocity);
        }
        if let Some(velocity) = unbuilt.angular_velocity {
            self.backend.set_angular_velocity(entity, velocity);
        }
    }

    /// Rebuild the collider for an entity whose shape or properties changed.
    pub fn rebuild_collider(&mut self, entity: Entity, collider: &Collider2D) {
        self.backend.rebuild_collider(entity, collider);
    }

    /// Attach a child entity's collider to `parent_entity`'s body.
    pub fn sync_child_collider(
        &mut self,
        child_entity: Entity,
        parent_entity: Entity,
        collider: &Collider2D,
        local_pos: Vector2,
        local_rot: f32,
    ) {
        self.backend
            .sync_child_collider(child_entity, parent_entity, collider, local_pos, local_rot);
    }

    /// Remove a body and its attached colliders.
    pub fn remove_body(&mut self, entity: Entity) {
        self.backend.remove_body(entity);
        self.collider_bodies.remove(&entity);
    }

    /// Drop the bodies and colliders of entities missing from `live.bodies` and
    /// the joints of entities missing from `live.joints`.
    pub fn cleanup_dead(&mut self, live: &PhysicsLiveEntities) {
        self.backend.cleanup_dead(live);
        self.collider_bodies.retain(|entity| self.backend.has_body(*entity));
    }

    /// Whether a rigid body is tracked for the entity.
    pub fn has_body(&self, entity: Entity) -> bool {
        self.backend.has_body(entity)
    }

    /// Whether a collider is tracked for the entity.
    pub fn has_collider(&self, entity: Entity) -> bool {
        self.backend.has_collider(entity)
    }

    /// Whether the entity currently owns a live joint.
    pub fn has_joint(&self, entity: Entity) -> bool {
        self.backend.has_joint(entity)
    }

    /// Number of tracked rigid bodies.
    pub fn body_count(&self) -> usize {
        self.backend.body_count()
    }

    /// Number of sleeping rigid bodies.
    pub fn sleeping_body_count(&self) -> usize {
        self.backend.sleeping_body_count()
    }

    /// Number of active (awake) rigid bodies.
    pub fn active_body_count(&self) -> usize {
        self.body_count().saturating_sub(self.sleeping_body_count())
    }

    /// Number of tracked colliders.
    pub fn collider_count(&self) -> usize {
        self.backend.collider_count()
    }

    /// Number of tracked impulse joints.
    pub fn joint_count(&self) -> usize {
        self.backend.joint_count()
    }

    /// Read the linear velocity of an entity's body, or the one it will start
    /// with when the backend has not built it.
    pub fn linear_velocity(&self, entity: Entity) -> Option<Vector2> {
        self.unbuilt_bodies
            .get(&entity)
            .and_then(|unbuilt| unbuilt.linear_velocity)
            .or_else(|| self.backend.linear_velocity(entity))
    }

    /// Read the angular velocity (scalar in 2D) of an entity's body, or the one
    /// it will start with when the backend has not built it.
    pub fn angular_velocity(&self, entity: Entity) -> Option<f32> {
        self.unbuilt_bodies
            .get(&entity)
            .and_then(|unbuilt| unbuilt.angular_velocity)
            .or_else(|| self.backend.angular_velocity(entity))
    }

    /// Set the linear velocity of an entity's body. A body the backend has not
    /// built starts with it.
    pub fn set_linear_velocity(&mut self, entity: Entity, velocity: Vector2) {
        if self.has_built_rigidbody(entity) {
            self.backend.set_linear_velocity(entity, velocity);
        } else {
            self.unbuilt_bodies.entry(entity).or_default().linear_velocity = Some(velocity);
        }
    }

    /// Set the angular velocity (scalar in 2D) of an entity's body. A body the
    /// backend has not built starts with it.
    pub fn set_angular_velocity(&mut self, entity: Entity, velocity: f32) {
        if self.has_built_rigidbody(entity) {
            self.backend.set_angular_velocity(entity, velocity);
        } else {
            self.unbuilt_bodies.entry(entity).or_default().angular_velocity = Some(velocity);
        }
    }

    /// Wake up a sleeping rigid body. A body the backend has not built starts
    /// awake.
    pub fn wake_up(&mut self, entity: Entity) {
        self.backend.wake_up(entity);
    }

    /// Set the next target position for a kinematic body.
    pub fn move_position(&mut self, entity: Entity, target: Vector2) {
        self.backend.move_position(entity, target);
    }

    /// Set the next target rotation (radians) for a kinematic body.
    pub fn move_rotation(&mut self, entity: Entity, target: f32) {
        self.backend.move_rotation(entity, target);
    }

    /// Every entity currently tracked as a rigid body.
    pub fn tracked_entities(&self) -> Vec<Entity> {
        self.backend.tracked_entities()
    }

    /// Apply one force-buffer entry to this world's body for the entity.
    pub fn apply_force_entry(&mut self, entry: &ForceEntry2D) {
        self.backend.apply_force_entry(entry);
    }

    /// One step at the supplied `dt` under this world's `gravity`, then collect
    /// events.
    pub fn step(&mut self, dt: f32) {
        self.backend.step(dt, self.gravity);
    }

    /// Build and insert the backend joint connecting two bodies. No-op when
    /// either body is absent or a joint already exists for the entity.
    pub fn sync_joint(&mut self, joint_entity: Entity, body_a: Entity, body_b: Entity, joint: &Joint2D) {
        self.backend.sync_joint(joint_entity, body_a, body_b, joint);
    }

    /// `(force, torque)` magnitudes carried by a joint this step, scaled by
    /// `inv_dt`. `None` when the joint is absent.
    pub fn joint_break_magnitudes(&self, joint_entity: Entity, inv_dt: f32) -> Option<(f32, f32)> {
        self.backend.joint_break_magnitudes(joint_entity, inv_dt)
    }

    /// Remove the joint owned by an entity, if any.
    pub fn remove_joint(&mut self, entity: Entity) {
        self.backend.remove_joint(entity);
    }

    /// Current world-space pose (position, angle) of a body, if present.
    pub fn body_pose(&self, entity: Entity) -> Option<(Vector2, f32)> {
        self.backend.body_pose(entity)
    }

    /// Drain and return all pending collision events since the last drain.
    pub fn drain_collision_events(&mut self) -> Vec<CollisionEvent2D> {
        self.backend.drain_collision_events()
    }

    /// Return pending collision events without draining them.
    pub fn collision_events(&self) -> &[CollisionEvent2D] {
        self.backend.collision_events()
    }

    pub(crate) fn drain_collision_events_iter(&mut self) -> std::vec::Drain<'_, CollisionEvent2D> {
        self.backend.drain_collision_events_iter()
    }

    /// Drain and return all pending trigger events since the last drain.
    pub fn drain_trigger_events(&mut self) -> Vec<TriggerEvent2D> {
        self.backend.drain_trigger_events()
    }

    /// Return pending trigger events without draining them.
    pub fn trigger_events(&self) -> &[TriggerEvent2D] {
        self.backend.trigger_events()
    }

    pub(crate) fn drain_trigger_events_iter(&mut self) -> std::vec::Drain<'_, TriggerEvent2D> {
        self.backend.drain_trigger_events_iter()
    }

    /// Drain and return all pending joint-broken events since the last drain.
    pub fn drain_joint_broken_events(&mut self) -> Vec<JointBrokenEvent2D> {
        let mut drained = Vec::with_capacity(self.pending_joint_broken_events.len());
        drained.append(&mut self.pending_joint_broken_events);
        drained
    }

    pub(crate) fn drain_joint_broken_events_iter(&mut self) -> std::vec::Drain<'_, JointBrokenEvent2D> {
        self.pending_joint_broken_events.drain(..)
    }

    pub fn raycast(
        &self,
        origin: Vector2,
        direction: Vector2,
        max_distance: f32,
        query: PhysicsQueryFilter2D,
    ) -> Option<PhysicsHit2D> {
        self.backend.raycast(origin, direction, max_distance, query)
    }

    pub fn raycast_all(
        &self,
        origin: Vector2,
        direction: Vector2,
        max_distance: f32,
        query: PhysicsQueryFilter2D,
    ) -> Vec<PhysicsHit2D> {
        self.backend.raycast_all(origin, direction, max_distance, query)
    }

    pub fn shape_cast(
        &self,
        shape: &ColliderShape2D,
        origin: Vector2,
        angle: f32,
        direction: Vector2,
        max_distance: f32,
        query: PhysicsQueryFilter2D,
    ) -> Option<PhysicsHit2D> {
        self.backend
            .shape_cast(shape, origin, angle, direction, max_distance, query)
    }

    /// Cast a circle along a direction and return the first hit.
    pub fn circle_cast(
        &self,
        origin: Vector2,
        radius: f32,
        direction: Vector2,
        max_distance: f32,
        query: PhysicsQueryFilter2D,
    ) -> Option<PhysicsHit2D> {
        self.shape_cast(
            &ColliderShape2D::Circle { radius },
            origin,
            0.0,
            direction,
            max_distance,
            query,
        )
    }

    /// Cast a rotated box along a direction and return the first hit.
    #[allow(clippy::too_many_arguments)]
    pub fn box_cast(
        &self,
        center: Vector2,
        half_extents: Vector2,
        angle: f32,
        direction: Vector2,
        max_distance: f32,
        query: PhysicsQueryFilter2D,
    ) -> Option<PhysicsHit2D> {
        self.shape_cast(
            &ColliderShape2D::Box { half_extents },
            center,
            angle,
            direction,
            max_distance,
            query,
        )
    }

    /// Compute the minimal translation that pushes a query shape out of any
    /// colliders it currently overlaps.
    pub fn depenetration(
        &self,
        shape: &ColliderShape2D,
        origin: Vector2,
        angle: f32,
        skin_width: f32,
        query: PhysicsQueryFilter2D,
    ) -> Vector2 {
        self.backend.depenetration(shape, origin, angle, skin_width, query)
    }

    /// Return `true` when any collider overlaps a circle, with a query filter.
    pub fn check_circle(&self, center: Vector2, radius: f32, query: PhysicsQueryFilter2D) -> bool {
        !self.overlap_circle(center, radius, query).is_empty()
    }

    /// Return `true` when any collider overlaps a rotated box, with a query filter.
    pub fn check_box(&self, center: Vector2, half_extents: Vector2, angle: f32, query: PhysicsQueryFilter2D) -> bool {
        !self.overlap_box(center, half_extents, angle, query).is_empty()
    }

    /// Return `true` when any collider contains a point, with a query filter.
    pub fn check_point(&self, point: Vector2, query: PhysicsQueryFilter2D) -> bool {
        !self.point_inside(point, query).is_empty()
    }

    pub fn overlap_circle(&self, center: Vector2, radius: f32, query: PhysicsQueryFilter2D) -> Vec<PhysicsOverlap2D> {
        self.backend.overlap_circle(center, radius, query)
    }

    pub fn overlap_box(
        &self,
        center: Vector2,
        half_extents: Vector2,
        angle: f32,
        query: PhysicsQueryFilter2D,
    ) -> Vec<PhysicsOverlap2D> {
        self.backend.overlap_box(center, half_extents, angle, query)
    }

    pub fn point_inside(&self, point: Vector2, query: PhysicsQueryFilter2D) -> Vec<PhysicsOverlap2D> {
        self.backend.point_inside(point, query)
    }

    /// Downcast handle for white-box tests that need the concrete backend.
    #[doc(hidden)]
    pub fn backend_as_any(&self) -> &dyn Any {
        self.backend.as_any()
    }

    /// Mutable downcast handle for white-box tests that need the concrete
    /// backend.
    #[doc(hidden)]
    pub fn backend_as_any_mut(&mut self) -> &mut dyn Any {
        self.backend.as_any_mut()
    }
}

impl Resource for PhysicsWorld2D {}

/// Registry mapping `WorldId2D` → `PhysicsWorld2D`. World 0 is created at
/// plugin build time; additional worlds are created lazily on first sync,
/// each minted through the injected `backend_factory`. Every walk over the
/// worlds goes in id order, so their events reach readers in the same order
/// on every run.
pub struct PhysicsWorlds2D {
    worlds: BTreeMap<WorldId2D, PhysicsWorld2D>,
    cleanup_live_entities: PhysicsLiveEntities,
    /// Gravity applied to newly-created worlds. Updated from
    /// `PhysicsSettings2D.gravity` at plugin build and when `physics2d`
    /// settings are applied, or when default world gravity is set. Does not
    /// retroactively affect existing non-default worlds.
    pub default_gravity: Vector2,
    backend_factory: PhysicsBackendFactory2D,
}

impl Resource for PhysicsWorlds2D {}

impl PhysicsWorlds2D {
    /// Build a registry that mints new worlds through `factory`, seeding each
    /// with the world's gravity (`default_gravity` unless overridden).
    pub fn from_backend_factory(factory: PhysicsBackendFactory2D, default_gravity: Vector2) -> Self {
        Self {
            worlds: BTreeMap::new(),
            cleanup_live_entities: PhysicsLiveEntities::default(),
            default_gravity,
            backend_factory: factory,
        }
    }

    pub fn get(&self, id: WorldId2D) -> Option<&PhysicsWorld2D> {
        self.worlds.get(&id)
    }

    pub fn get_mut(&mut self, id: WorldId2D) -> Option<&mut PhysicsWorld2D> {
        self.worlds.get_mut(&id)
    }

    /// Lazily creates a world with `default_gravity` (via the backend factory)
    /// if absent.
    pub fn get_or_default(&mut self, id: WorldId2D) -> &mut PhysicsWorld2D {
        let gravity = self.default_gravity;
        let factory = self.backend_factory.clone();
        self.worlds
            .entry(id)
            .or_insert_with(|| PhysicsWorld2D::from_backend(factory(gravity), gravity))
    }

    pub fn contains(&self, id: WorldId2D) -> bool {
        self.worlds.contains_key(&id)
    }

    pub fn iter_mut(&mut self) -> impl Iterator<Item = (&WorldId2D, &mut PhysicsWorld2D)> {
        self.worlds.iter_mut()
    }

    pub fn iter(&self) -> impl Iterator<Item = (&WorldId2D, &PhysicsWorld2D)> {
        self.worlds.iter()
    }

    pub(crate) fn cleanup_live_entities_mut(&mut self) -> &mut PhysicsLiveEntities {
        self.cleanup_live_entities.clear();
        &mut self.cleanup_live_entities
    }

    pub(crate) fn cleanup_dead_all(&mut self) {
        let live = &self.cleanup_live_entities;
        for world in self.worlds.values_mut() {
            world.cleanup_dead(live);
        }
    }

    /// Bring the velocities kept for unbuilt bodies to the world each body will
    /// be built in, and drop those of entities without a rigidbody. `homes`
    /// gives the world of every rigidbody, active or not, and is asked for only
    /// when something is kept. A velocity set in the body's own world wins over
    /// one set in a world it left.
    pub(crate) fn settle_unbuilt_bodies(&mut self, homes: impl FnOnce() -> HashMap<Entity, WorldId2D>) {
        if self.worlds.values().all(|world| world.unbuilt_bodies.is_empty()) {
            return;
        }
        let homes = homes();
        let mut moved = Vec::new();
        for (id, world) in &mut self.worlds {
            world.unbuilt_bodies.retain(|entity, body| {
                let home = homes.get(entity);
                if let Some(home) = home
                    && home != id
                {
                    moved.push((*home, *entity, *body));
                }
                home == Some(id)
            });
        }
        for (home, entity, body) in moved {
            let world = self.get_or_default(home);
            if world.has_built_rigidbody(entity) {
                continue;
            }
            let kept = world.unbuilt_bodies.entry(entity).or_default();
            kept.linear_velocity = kept.linear_velocity.or(body.linear_velocity);
            kept.angular_velocity = kept.angular_velocity.or(body.angular_velocity);
        }
    }

    /// Step every world at the given `dt`.
    pub fn step_all(&mut self, dt: f32) {
        for w in self.worlds.values_mut() {
            w.step(dt);
        }
    }

    /// Build a deterministic `"acacia.physics"` inspection summary across all 2D worlds.
    pub fn inspection_snapshot(&self, step: PhysicsStepStats) -> PhysicsDimensionInspection {
        let entries: Vec<(u32, &PhysicsWorld2D)> = self.worlds.iter().map(|(id, world)| (id.0, world)).collect();

        let mut active_bodies = 0u64;
        let mut sleeping_bodies = 0u64;
        let mut total_bodies = 0u64;
        let mut colliders = 0u64;
        let mut joints = 0u64;
        let mut worlds = Vec::with_capacity(entries.len());

        for (world_id, world) in entries {
            let total = world.body_count() as u64;
            let sleeping = (world.sleeping_body_count() as u64).min(total);
            let active = total.saturating_sub(sleeping);
            let collider_count = world.collider_count() as u64;
            let joint_count = world.joint_count() as u64;

            active_bodies = active_bodies.saturating_add(active);
            sleeping_bodies = sleeping_bodies.saturating_add(sleeping);
            total_bodies = total_bodies.saturating_add(total);
            colliders = colliders.saturating_add(collider_count);
            joints = joints.saturating_add(joint_count);

            worlds.push(PhysicsWorldSummary {
                world_id,
                active_bodies: active,
                sleeping_bodies: sleeping,
                total_bodies: total,
                colliders: collider_count,
                joints: joint_count,
            });
        }

        PhysicsDimensionInspection {
            dimension: 2,
            active_bodies,
            sleeping_bodies,
            total_bodies,
            colliders,
            joints,
            step,
            worlds,
        }
    }
}

/// Registers the 2D physics reader in [`acacia_physics_core::inspection::PhysicsInspectionState`].
pub fn register_physics_2d_inspection(world: &mut World) {
    configure_physics_inspection(world, |state| {
        state.register_2d(Arc::new(|world, step| {
            world
                .get_resource::<PhysicsWorlds2D>()
                .map(|worlds| worlds.inspection_snapshot(step))
        }));
    });
}

#[cfg(test)]
#[path = "../tests/resources/world/mod.rs"]
mod tests;
