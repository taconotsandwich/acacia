//! Backend abstraction for the 3D physics world.
//!
//! [`PhysicsBackend3D`] is the object-safe boundary between the engine-facing
//! [`crate::PhysicsWorld3D`] facade and a concrete physics implementation
//! (provided by a separate backend crate). It intentionally exposes only
//! neutral, engine-native types (never a backend's own handle types) so that
//! adding a new backend is a new crate rather than a change to this API crate.

use std::any::Any;

use acacia_core::Entity;
use acacia_ecs::GlobalTransform3D;
use glam::{Quat, Vec3};

use crate::components::{Collider3D, ColliderProps3D, Joint3D, Rigidbody3D};
use crate::events::{CollisionEvent3D, TriggerEvent3D};
use crate::layers::{CollisionMatrix3D, Layers3D};
use crate::queries::{OverlapHit3D, PhysicsHit3D, PhysicsQueryFilter3D, QueryShape3D};
use crate::resources::config::Physics3DConfig;
use crate::resources::force_buffer::ForceEntry3D;

/// The neutral, object-safe contract a physics backend must satisfy to drive
/// [`crate::PhysicsWorld3D`].
///
/// Every method speaks in engine types (`Entity`, `Vec3`, `Quat`, the physics
/// component/query/event types) and never in backend-specific handles. The
/// facade forwards to a `Box<dyn PhysicsBackend3D>`; because the trait is
/// `Send + Sync`, the boxed backend is too, satisfying `Resource`.
pub trait PhysicsBackend3D: Send + Sync {
    /// Create or update the body (and its owned collider) for an entity from its
    /// authored physics components.
    #[allow(clippy::too_many_arguments)]
    fn sync_entity(
        &mut self,
        entity: Entity,
        rb: &Rigidbody3D,
        global: &GlobalTransform3D,
        collider: Option<&Collider3D>,
        props: Option<&ColliderProps3D>,
        layers: Option<&Layers3D>,
        matrix: &CollisionMatrix3D,
        config: &Physics3DConfig,
    );

    /// Rebuild the collider owned by `entity` after a shape or property change.
    /// Returns whether a rebuild was performed.
    fn rebuild_collider(
        &mut self,
        entity: Entity,
        collider: &Collider3D,
        props: Option<&ColliderProps3D>,
        layers: Option<&Layers3D>,
        matrix: &CollisionMatrix3D,
        enforce_heightfield_static: bool,
    ) -> bool;

    /// Build and attach a child collider to `parent_entity`'s body, folding in
    /// the child's local offset when one is supplied. No-op when the parent body
    /// is absent.
    #[allow(clippy::too_many_arguments)]
    fn sync_child_collider(
        &mut self,
        child_entity: Entity,
        parent_entity: Entity,
        collider: &Collider3D,
        props: Option<&ColliderProps3D>,
        layers: Option<&Layers3D>,
        local_position: Option<Vec3>,
        matrix: &CollisionMatrix3D,
    );

    /// Remove a body and its attached colliders, emitting Exit events for any
    /// active pairs involving the entity.
    fn remove_body(&mut self, entity: Entity);

    /// Remove a collider without removing its parent body.
    fn remove_collider(&mut self, entity: Entity);

    /// Remove every tracked body whose entity is not present in `alive`.
    fn cleanup_dead(&mut self, alive: &mut dyn Iterator<Item = Entity>);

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

    /// Number of tracked joints.
    fn joint_count(&self) -> usize;

    /// Every entity currently tracked as a rigid body.
    fn tracked_entities(&self) -> Vec<Entity>;

    /// Linear velocity of a body.
    fn get_velocity(&self, entity: Entity) -> Option<Vec3>;

    /// Angular velocity of a body.
    fn get_angular_velocity(&self, entity: Entity) -> Option<Vec3>;

    /// Set the linear velocity of a body.
    fn set_velocity(&mut self, entity: Entity, velocity: Vec3);

    /// Set the angular velocity of a body.
    fn set_angular_velocity(&mut self, entity: Entity, angular_velocity: Vec3);

    /// Mass of a body.
    fn get_mass(&self, entity: Entity) -> Option<f32>;

    /// Whether the body is sleeping.
    fn is_sleeping(&self, entity: Entity) -> Option<bool>;

    /// Wake a sleeping body.
    fn wake_up(&mut self, entity: Entity);

    /// Force a body to sleep.
    fn sleep(&mut self, entity: Entity);

    /// World-space center of mass of a body.
    fn center_of_mass(&self, entity: Entity) -> Option<Vec3>;

    /// Set the next target position for a kinematic body.
    fn move_position(&mut self, entity: Entity, target: Vec3);

    /// Set the next target rotation for a kinematic body.
    fn move_rotation(&mut self, entity: Entity, target: Quat);

    /// Current world-space pose of a body, if present.
    fn body_pose(&self, entity: Entity) -> Option<(Vec3, Quat)>;

    /// Apply a single buffered force/impulse entry.
    fn apply_force_entry(&mut self, entry: &ForceEntry3D);

    /// Advance the simulation by one fixed step and collect events.
    fn step(&mut self, config: &Physics3DConfig);

    /// Build and insert the backend joint for a joint entity. No-op when either
    /// body is absent.
    fn sync_joint(&mut self, joint_entity: Entity, body_a: Entity, body_b: Entity, joint: &Joint3D);

    /// `(force, torque)` magnitudes carried by a joint this step, scaled by
    /// `inv_dt`. `None` when the joint is absent.
    fn joint_break_magnitudes(&self, joint_entity: Entity, inv_dt: f32) -> Option<(f32, f32)>;

    /// Remove a joint by entity.
    fn remove_joint(&mut self, entity: Entity);

    /// Drain pending collision events since the last call.
    fn drain_collision_events(&mut self) -> Vec<CollisionEvent3D>;

    /// Drain pending trigger events since the last call.
    fn drain_trigger_events(&mut self) -> Vec<TriggerEvent3D>;

    /// Pending collision events without draining them.
    fn collision_events(&self) -> &[CollisionEvent3D];

    /// Pending trigger events without draining them.
    fn trigger_events(&self) -> &[TriggerEvent3D];

    /// Cast a ray and return the first hit.
    fn raycast(
        &self,
        origin: Vec3,
        direction: Vec3,
        max_distance: f32,
        layer_mask: u32,
    ) -> Option<PhysicsHit3D>;

    /// Cast a ray with a full query filter and return the first hit.
    fn raycast_query(
        &self,
        origin: Vec3,
        direction: Vec3,
        max_distance: f32,
        query: PhysicsQueryFilter3D,
    ) -> Option<PhysicsHit3D>;

    /// Cast a ray and return all hits sorted by distance.
    fn raycast_all(
        &self,
        origin: Vec3,
        direction: Vec3,
        max_distance: f32,
        layer_mask: u32,
    ) -> Vec<PhysicsHit3D>;

    /// Cast a ray with a full query filter and return all hits sorted by
    /// distance.
    fn raycast_all_query(
        &self,
        origin: Vec3,
        direction: Vec3,
        max_distance: f32,
        query: PhysicsQueryFilter3D,
    ) -> Vec<PhysicsHit3D>;

    /// Cast a shape and return the first hit.
    fn shapecast(
        &self,
        shape: &QueryShape3D,
        origin: Vec3,
        direction: Vec3,
        max_distance: f32,
        layer_mask: u32,
    ) -> Option<PhysicsHit3D>;

    /// Cast a shape with rotation and a full query filter and return the first
    /// hit.
    #[allow(clippy::too_many_arguments)]
    fn shapecast_query(
        &self,
        shape: &QueryShape3D,
        origin: Vec3,
        rotation: Quat,
        direction: Vec3,
        max_distance: f32,
        query: PhysicsQueryFilter3D,
    ) -> Option<PhysicsHit3D>;

    /// Minimal translation that pushes a shape out of any colliders it overlaps.
    fn depenetration(
        &self,
        shape: &QueryShape3D,
        origin: Vec3,
        rotation: Quat,
        skin_width: f32,
        layer_mask: u32,
    ) -> Vec3;

    /// All colliders overlapping a sphere.
    fn overlap_sphere(&self, center: Vec3, radius: f32, layer_mask: u32) -> Vec<OverlapHit3D>;

    /// All colliders overlapping a sphere, with a full query filter.
    fn overlap_sphere_query(
        &self,
        center: Vec3,
        radius: f32,
        query: PhysicsQueryFilter3D,
    ) -> Vec<OverlapHit3D>;

    /// All colliders overlapping a box.
    fn overlap_box(
        &self,
        center: Vec3,
        half_extents: Vec3,
        rotation: Quat,
        layer_mask: u32,
    ) -> Vec<OverlapHit3D>;

    /// All colliders overlapping a box, with a full query filter.
    fn overlap_box_query(
        &self,
        center: Vec3,
        half_extents: Vec3,
        rotation: Quat,
        query: PhysicsQueryFilter3D,
    ) -> Vec<OverlapHit3D>;

    /// All colliders overlapping a capsule, with a full query filter.
    fn overlap_capsule_query(
        &self,
        center: Vec3,
        half_height: f32,
        radius: f32,
        rotation: Quat,
        query: PhysicsQueryFilter3D,
    ) -> Vec<OverlapHit3D>;

    /// All colliders containing a point.
    fn point_inside(&self, point: Vec3, layer_mask: u32) -> Vec<OverlapHit3D>;

    /// Downcast handle for white-box tests that need the concrete backend.
    fn as_any(&self) -> &dyn Any;

    /// Mutable downcast handle for white-box tests that need the concrete
    /// backend.
    fn as_any_mut(&mut self) -> &mut dyn Any;
}
