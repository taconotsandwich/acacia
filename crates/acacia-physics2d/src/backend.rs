//! Backend abstraction for the 2D physics world.
//!
//! [`PhysicsBackend2D`] is the object-safe boundary between the engine-facing
//! [`crate::PhysicsWorld2D`] facade and a concrete physics implementation
//! (provided by a separate backend crate). It intentionally exposes only
//! neutral, engine-native types (`Entity`, `Vec2`, angles as `f32`, the physics
//! component / query / event types) and never a backend's own handle types, so
//! that adding a new backend is a new crate rather than a change to this API
//! crate.

use std::any::Any;

use acacia_core::Entity;
use glam::Vec2;
use hashbrown::HashSet;

use crate::components::{Collider2D, ColliderProps2D, Joint2D, Rigidbody2D};
use crate::events::{CollisionEvent2D, TriggerEvent2D};
use crate::queries::{OverlapHit2D, PhysicsHit2D, PhysicsQuery2D, QueryShape2D};
use crate::resources::force_buffer::ForceEntry2D;

/// The ECS entities a cleanup pass keeps in the simulation. Active rigidbodies
/// and bare colliders keep their bodies and colliders; active [`Joint2D`]
/// entities keep their joints. A joint may sit on an entity with no body, so
/// its liveness is tracked apart from the bodies.
#[derive(Debug, Default)]
pub struct PhysicsLiveEntities2D {
    pub bodies: HashSet<Entity>,
    pub joints: HashSet<Entity>,
}

impl PhysicsLiveEntities2D {
    /// Empty both sets, keeping their capacity for the next pass.
    pub fn clear(&mut self) {
        self.bodies.clear();
        self.joints.clear();
    }
}

/// The neutral, object-safe contract a physics backend must satisfy to drive a
/// single [`crate::PhysicsWorld2D`].
///
/// Every method speaks in engine types (`Entity`, `Vec2`, `f32` angles, the
/// physics component / query / event types) and never in backend-specific
/// handles. The facade forwards to a `Box<dyn PhysicsBackend2D>`; because the
/// trait is `Send + Sync`, the boxed backend is too, satisfying `Resource`.
pub trait PhysicsBackend2D: Send + Sync {
    /// Create or update the body for an entity from its authored physics
    /// components. The entity's own collider follows `collider`: it is built
    /// when missing and removed when `None`.
    #[allow(clippy::too_many_arguments)]
    fn sync_entity(
        &mut self,
        entity: Entity,
        rb: &Rigidbody2D,
        global_pos: Vec2,
        global_rot: f32,
        collider: Option<&Collider2D>,
        props: Option<&ColliderProps2D>,
    );

    /// Rebuild the collider owned by `entity` after a shape or property change.
    fn rebuild_collider(
        &mut self,
        entity: Entity,
        collider: &Collider2D,
        props: Option<&ColliderProps2D>,
    );

    /// Build and attach a child collider to `parent_entity`'s body, folding in
    /// the child's local offset. No-op when the parent body is absent.
    #[allow(clippy::too_many_arguments)]
    fn sync_child_collider(
        &mut self,
        child_entity: Entity,
        parent_entity: Entity,
        collider: &Collider2D,
        props: Option<&ColliderProps2D>,

        local_pos: Vec2,
        local_rot: f32,
    );

    /// Remove a body and its attached colliders, emitting Exit events for any
    /// active pairs involving the entity.
    fn remove_body(&mut self, entity: Entity);

    /// Drop the bodies and colliders of entities missing from `live.bodies` and
    /// the joints of entities missing from `live.joints`.
    fn cleanup_dead(&mut self, live: &PhysicsLiveEntities2D);

    /// Whether a rigid body is tracked for the entity.
    fn has_body(&self, entity: Entity) -> bool;

    /// Whether a collider is tracked for the entity.
    fn has_collider(&self, entity: Entity) -> bool;

    /// Whether a joint is tracked for the entity.
    fn has_joint(&self, entity: Entity) -> bool;

    /// Number of tracked rigid bodies.
    fn body_count(&self) -> usize;

    /// Number of tracked colliders.
    fn collider_count(&self) -> usize;

    /// Number of tracked impulse joints.
    fn joint_count(&self) -> usize;

    /// Linear velocity of a body.
    fn linear_velocity(&self, entity: Entity) -> Option<Vec2>;

    /// Angular velocity (scalar in 2D) of a body.
    fn angular_velocity(&self, entity: Entity) -> Option<f32>;

    /// Set the linear velocity of a body.
    fn set_linear_velocity(&mut self, entity: Entity, velocity: Vec2);

    /// Set the angular velocity (scalar in 2D) of a body.
    fn set_angular_velocity(&mut self, entity: Entity, velocity: f32);

    /// Wake a sleeping body.
    fn wake_up(&mut self, entity: Entity);

    /// Every entity currently tracked as a rigid body.
    fn tracked_entities(&self) -> Vec<Entity>;

    /// Apply a single buffered force / impulse entry.
    fn apply_force_entry(&mut self, entry: &ForceEntry2D);

    /// Advance the simulation by one step at `dt` under `gravity`, then collect
    /// events.
    fn step(&mut self, dt: f32, gravity: Vec2);

    /// Build and insert the backend joint for a joint entity. No-op when either
    /// body is absent or a joint already exists for the entity.
    fn sync_joint(&mut self, joint_entity: Entity, body_a: Entity, body_b: Entity, joint: &Joint2D);

    /// `(force, torque)` magnitudes carried by a joint this step, scaled by
    /// `inv_dt`. `None` when the joint is absent.
    fn joint_break_magnitudes(&self, joint_entity: Entity, inv_dt: f32) -> Option<(f32, f32)>;

    /// Remove a joint by entity.
    fn remove_joint(&mut self, entity: Entity);

    /// Current world-space pose (position, angle) of a body, if present.
    fn body_pose(&self, entity: Entity) -> Option<(Vec2, f32)>;

    /// Drain pending collision events since the last call.
    fn drain_collision_events(&mut self) -> Vec<CollisionEvent2D>;

    /// Drain pending collision events as an iterator, reusing capacity.
    fn drain_collision_events_iter(&mut self) -> std::vec::Drain<'_, CollisionEvent2D>;

    /// Pending collision events without draining them.
    fn collision_events(&self) -> &[CollisionEvent2D];

    /// Drain pending trigger events since the last call.
    fn drain_trigger_events(&mut self) -> Vec<TriggerEvent2D>;

    /// Drain pending trigger events as an iterator, reusing capacity.
    fn drain_trigger_events_iter(&mut self) -> std::vec::Drain<'_, TriggerEvent2D>;

    /// Pending trigger events without draining them.
    fn trigger_events(&self) -> &[TriggerEvent2D];

    /// Cast a ray and return the first hit.
    fn raycast(
        &self,
        origin: Vec2,
        dir: Vec2,
        max_distance: f32,
        query: PhysicsQuery2D,
    ) -> Option<PhysicsHit2D>;

    /// Cast a ray and return all hits sorted by distance.
    fn raycast_all(
        &self,
        origin: Vec2,
        dir: Vec2,
        max_distance: f32,
        query: PhysicsQuery2D,
    ) -> Vec<PhysicsHit2D>;

    /// Cast a shape and return the first hit.
    fn shapecast(
        &self,
        shape: QueryShape2D,
        origin: Vec2,
        angle: f32,
        dir: Vec2,
        max_distance: f32,
        query: PhysicsQuery2D,
    ) -> Option<PhysicsHit2D>;

    /// Minimal translation that pushes a query shape out of any colliders it
    /// overlaps.
    fn depenetration(
        &self,
        shape: QueryShape2D,
        origin: Vec2,
        angle: f32,
        skin_width: f32,
        query: PhysicsQuery2D,
    ) -> Vec2;

    /// All colliders overlapping a circle.
    fn overlap_circle(&self, center: Vec2, radius: f32, query: PhysicsQuery2D)
        -> Vec<OverlapHit2D>;

    /// All colliders overlapping a box.
    fn overlap_box(
        &self,
        center: Vec2,
        half_extents: Vec2,
        angle: f32,
        query: PhysicsQuery2D,
    ) -> Vec<OverlapHit2D>;

    /// All colliders containing a point.
    fn point_inside(&self, point: Vec2, query: PhysicsQuery2D) -> Vec<OverlapHit2D>;

    /// Downcast handle for white-box tests that need the concrete backend.
    fn as_any(&self) -> &dyn Any;

    /// Mutable downcast handle for white-box tests that need the concrete
    /// backend.
    fn as_any_mut(&mut self) -> &mut dyn Any;
}
