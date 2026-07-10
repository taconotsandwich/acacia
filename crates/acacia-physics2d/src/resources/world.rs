//! The engine-facing 2D physics facade (`PhysicsWorld2D`) and the multi-world
//! registry resource (`PhysicsWorlds2D`).
//!
//! `PhysicsWorld2D` is a thin, backend-agnostic facade: it forwards every
//! operation to a boxed [`PhysicsBackend2D`] and owns only the per-world
//! `gravity` (user-mutable, read at step time) plus the pending joint-break
//! events (synthesized by the API-side joint-break system rather than the
//! backend). Constructing a world requires an explicit backend via
//! [`PhysicsWorld2D::from_backend`]; there is no default backend. New worlds in
//! the registry are minted through an injected backend factory.

use std::any::Any;
use std::sync::Arc;

use acacia_core::Entity;
use acacia_ecs::Resource;
use glam::Vec2;
use hashbrown::{HashMap, HashSet};

use crate::backend::PhysicsBackend2D;
use crate::components::{Collider2D, ColliderProps2D, Joint2D, Rigidbody2D, World2DId};
use crate::events::{CollisionEvent2D, JointBreakEvent2D, TriggerEvent2D};
use crate::layers::{CollisionMatrix2D, Layers2D};
use crate::queries::{OverlapHit2D, PhysicsHit2D, PhysicsQuery2D, QueryShape2D};
use crate::resources::force_buffer::ForceEntry2D;

/// Factory that mints a fresh backend for a newly-created world, seeded with the
/// world's gravity. Provided by the concrete backend crate (via the plugin).
pub type PhysicsBackend2DFactory = Arc<dyn Fn(Vec2) -> Box<dyn PhysicsBackend2D> + Send + Sync>;

/// One world's simulation, driven through a boxed [`PhysicsBackend2D`].
///
/// Per-world `gravity` is `pub` so callers can override it per world; it is
/// initialized from `Physics2DConfig.gravity` (or the registry's
/// `default_gravity`) at world creation and passed to `backend.step` each tick.
pub struct PhysicsWorld2D {
    backend: Box<dyn PhysicsBackend2D>,
    /// Per-world gravity, user-mutable; read at each `step`.
    pub gravity: Vec2,
    /// Filled by the joint-break-check system, drained by the publish system.
    pub pending_joint_break_events: Vec<JointBreakEvent2D>,
}

impl PhysicsWorld2D {
    /// Build a world around a concrete backend with the given gravity.
    pub fn from_backend(backend: Box<dyn PhysicsBackend2D>, gravity: Vec2) -> Self {
        Self {
            backend,
            gravity,
            pending_joint_break_events: Vec::new(),
        }
    }

    /// Create or update the rapier body and (optional) collider for an entity.
    #[allow(clippy::too_many_arguments)]
    pub fn sync_entity(
        &mut self,
        entity: Entity,
        rb: &Rigidbody2D,
        global_pos: Vec2,
        global_rot: f32,
        collider: Option<&Collider2D>,
        props: Option<&ColliderProps2D>,
        layers: Option<&Layers2D>,
        matrix: Option<&CollisionMatrix2D>,
    ) {
        self.backend.sync_entity(
            entity, rb, global_pos, global_rot, collider, props, layers, matrix,
        );
    }

    /// Rebuild the collider for an entity whose shape or props changed.
    pub fn rebuild_collider(
        &mut self,
        entity: Entity,
        collider: &Collider2D,
        props: Option<&ColliderProps2D>,
        layers: Option<&Layers2D>,
        matrix: Option<&CollisionMatrix2D>,
    ) {
        self.backend
            .rebuild_collider(entity, collider, props, layers, matrix);
    }

    /// Attach a child entity's collider to `parent_entity`'s body.
    #[allow(clippy::too_many_arguments)]
    pub fn sync_child_collider(
        &mut self,
        child_entity: Entity,
        parent_entity: Entity,
        collider: &Collider2D,
        props: Option<&ColliderProps2D>,
        layers: Option<&Layers2D>,
        local_pos: Vec2,
        local_rot: f32,
        matrix: Option<&CollisionMatrix2D>,
    ) {
        self.backend.sync_child_collider(
            child_entity,
            parent_entity,
            collider,
            props,
            layers,
            local_pos,
            local_rot,
            matrix,
        );
    }

    /// Remove a body and its attached colliders.
    pub fn remove_body(&mut self, entity: Entity) {
        self.backend.remove_body(entity);
    }

    /// Drop bodies / colliders / joints for entities not in `alive`.
    pub fn cleanup_dead(&mut self, alive: &HashSet<Entity>) {
        self.backend.cleanup_dead(alive);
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

    /// Number of tracked colliders.
    pub fn collider_count(&self) -> usize {
        self.backend.collider_count()
    }

    /// Number of tracked impulse joints.
    pub fn joint_count(&self) -> usize {
        self.backend.joint_count()
    }

    /// Read the linear velocity of an entity's body.
    pub fn linear_velocity(&self, entity: Entity) -> Option<Vec2> {
        self.backend.linear_velocity(entity)
    }

    /// Read the angular velocity (scalar in 2D) of an entity's body.
    pub fn angular_velocity(&self, entity: Entity) -> Option<f32> {
        self.backend.angular_velocity(entity)
    }

    /// Set the linear velocity of an entity's body.
    pub fn set_linear_velocity(&mut self, entity: Entity, velocity: Vec2) {
        self.backend.set_linear_velocity(entity, velocity);
    }

    /// Set the angular velocity (scalar in 2D) of an entity's body.
    pub fn set_angular_velocity(&mut self, entity: Entity, velocity: f32) {
        self.backend.set_angular_velocity(entity, velocity);
    }

    /// Wake up a sleeping rigid body.
    pub fn wake_up(&mut self, entity: Entity) {
        self.backend.wake_up(entity);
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
    pub fn sync_joint(
        &mut self,
        joint_entity: Entity,
        body_a: Entity,
        body_b: Entity,
        joint: &Joint2D,
    ) {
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
    pub fn body_pose(&self, entity: Entity) -> Option<(Vec2, f32)> {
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

    /// Drain and return all pending joint-break events since the last drain.
    pub fn drain_joint_break_events(&mut self) -> Vec<JointBreakEvent2D> {
        let mut drained = Vec::with_capacity(self.pending_joint_break_events.len());
        drained.extend(self.pending_joint_break_events.drain(..));
        drained
    }

    pub(crate) fn drain_joint_break_events_iter(
        &mut self,
    ) -> std::vec::Drain<'_, JointBreakEvent2D> {
        self.pending_joint_break_events.drain(..)
    }

    pub fn raycast(
        &self,
        origin: Vec2,
        dir: Vec2,
        max_distance: f32,
        query: PhysicsQuery2D,
    ) -> Option<PhysicsHit2D> {
        self.backend.raycast(origin, dir, max_distance, query)
    }

    pub fn raycast_all(
        &self,
        origin: Vec2,
        dir: Vec2,
        max_distance: f32,
        query: PhysicsQuery2D,
    ) -> Vec<PhysicsHit2D> {
        self.backend.raycast_all(origin, dir, max_distance, query)
    }

    pub fn shapecast(
        &self,
        shape: QueryShape2D,
        origin: Vec2,
        angle: f32,
        dir: Vec2,
        max_distance: f32,
        query: PhysicsQuery2D,
    ) -> Option<PhysicsHit2D> {
        self.backend
            .shapecast(shape, origin, angle, dir, max_distance, query)
    }

    /// Compute the minimal translation that pushes a query shape out of any
    /// colliders it currently overlaps.
    pub fn depenetration(
        &self,
        shape: QueryShape2D,
        origin: Vec2,
        angle: f32,
        skin_width: f32,
        query: PhysicsQuery2D,
    ) -> Vec2 {
        self.backend
            .depenetration(shape, origin, angle, skin_width, query)
    }

    pub fn overlap_circle(
        &self,
        center: Vec2,
        radius: f32,
        query: PhysicsQuery2D,
    ) -> Vec<OverlapHit2D> {
        self.backend.overlap_circle(center, radius, query)
    }

    pub fn overlap_box(
        &self,
        center: Vec2,
        half_extents: Vec2,
        angle: f32,
        query: PhysicsQuery2D,
    ) -> Vec<OverlapHit2D> {
        self.backend.overlap_box(center, half_extents, angle, query)
    }

    pub fn point_inside(&self, point: Vec2, query: PhysicsQuery2D) -> Vec<OverlapHit2D> {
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

/// Registry mapping `World2DId` → `PhysicsWorld2D`. World 0 is created at
/// plugin build time; additional worlds are created lazily on first sync,
/// each minted through the injected `backend_factory`.
pub struct PhysicsWorlds2D {
    worlds: HashMap<World2DId, PhysicsWorld2D>,
    cleanup_live_entities: HashSet<Entity>,
    /// Gravity applied to newly-created worlds. Set once at plugin build from
    /// `Physics2DConfig.gravity`. Runtime mutation does NOT retroactively
    /// affect existing worlds.
    pub default_gravity: Vec2,
    backend_factory: PhysicsBackend2DFactory,
}

impl Resource for PhysicsWorlds2D {}

impl PhysicsWorlds2D {
    /// Build a registry that mints new worlds through `factory`, seeding each
    /// with the world's gravity (`default_gravity` unless overridden).
    pub fn from_backend_factory(factory: PhysicsBackend2DFactory, default_gravity: Vec2) -> Self {
        Self {
            worlds: HashMap::new(),
            cleanup_live_entities: HashSet::new(),
            default_gravity,
            backend_factory: factory,
        }
    }

    pub fn get(&self, id: World2DId) -> Option<&PhysicsWorld2D> {
        self.worlds.get(&id)
    }

    pub fn get_mut(&mut self, id: World2DId) -> Option<&mut PhysicsWorld2D> {
        self.worlds.get_mut(&id)
    }

    /// Lazily creates a world with `default_gravity` (via the backend factory)
    /// if absent.
    pub fn get_or_default(&mut self, id: World2DId) -> &mut PhysicsWorld2D {
        let gravity = self.default_gravity;
        let factory = self.backend_factory.clone();
        self.worlds
            .entry(id)
            .or_insert_with(|| PhysicsWorld2D::from_backend(factory(gravity), gravity))
    }

    pub fn contains(&self, id: World2DId) -> bool {
        self.worlds.contains_key(&id)
    }

    pub fn iter_mut(&mut self) -> impl Iterator<Item = (&World2DId, &mut PhysicsWorld2D)> {
        self.worlds.iter_mut()
    }

    pub fn iter(&self) -> impl Iterator<Item = (&World2DId, &PhysicsWorld2D)> {
        self.worlds.iter()
    }

    pub(crate) fn cleanup_live_entities_mut(&mut self) -> &mut HashSet<Entity> {
        self.cleanup_live_entities.clear();
        &mut self.cleanup_live_entities
    }

    pub(crate) fn cleanup_dead_all(&mut self) {
        let alive = &self.cleanup_live_entities;
        for (_, world) in self.worlds.iter_mut() {
            world.cleanup_dead(alive);
        }
    }

    /// Step every world at the given `dt`.
    pub fn step_all(&mut self, dt: f32) {
        for (_, w) in self.worlds.iter_mut() {
            w.step(dt);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn physics_worlds_cleanup_alive_set_reuses_capacity() {
        // No world is created in this test, so the backend factory is never
        // invoked — hence the `unreachable!` factory.
        let mut worlds = PhysicsWorlds2D::from_backend_factory(
            Arc::new(|_gravity: Vec2| -> Box<dyn PhysicsBackend2D> { unreachable!() }),
            Vec2::ZERO,
        );
        let capacity = {
            let alive = worlds.cleanup_live_entities_mut();
            for index in 0..64 {
                alive.insert(Entity::new(index, 1));
            }
            alive.capacity()
        };
        assert!(capacity >= 64);

        worlds.cleanup_dead_all();

        let alive = worlds.cleanup_live_entities_mut();
        assert_eq!(alive.capacity(), capacity);
        assert!(alive.is_empty());
    }
}
