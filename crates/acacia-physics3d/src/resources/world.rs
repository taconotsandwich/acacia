use std::any::Any;

use acacia_core::Entity;
use acacia_ecs::{GlobalTransform3D, Resource};
use glam::{Quat, Vec3};

use crate::backend::PhysicsBackend3D;
use crate::components::{Collider3D, ColliderProps3D, Joint3D, PhysicsMaterial3D, Rigidbody3D};
use crate::events::{CollisionEvent3D, JointBrokenEvent3D, TriggerEvent3D};
use crate::layers::{CollisionMatrix3D, Layers3D};
use crate::queries::{OverlapHit3D, PhysicsHit3D, PhysicsQueryFilter3D, QueryShape3D};
use crate::resources::config::Physics3DConfig;
use crate::resources::force_buffer::ForceEntry3D;

/// The engine-facing physics simulation resource.
///
/// `PhysicsWorld3D` is a thin, backend-agnostic facade: it forwards every
/// operation to a boxed [`PhysicsBackend3D`] and owns only the pending
/// joint-broken events (which are synthesized by the API-side joint-break
/// system rather than the backend). Constructing a world requires an explicit
/// backend via [`PhysicsWorld3D::from_backend`]; there is no default backend.
pub struct PhysicsWorld3D {
    backend: Box<dyn PhysicsBackend3D>,
    /// Pending joint broken events, drained by the caller after each step.
    pub pending_joint_broken_events: Vec<JointBrokenEvent3D>,
}

impl PhysicsWorld3D {
    /// Build a world around a concrete backend.
    pub fn from_backend(backend: Box<dyn PhysicsBackend3D>) -> Self {
        Self {
            backend,
            pending_joint_broken_events: Vec::new(),
        }
    }

    /// Create or update the body (and its owned collider) for an entity from its
    /// authored physics components.
    #[allow(clippy::too_many_arguments)]
    pub fn sync_entity(
        &mut self,
        entity: Entity,
        rb: &Rigidbody3D,
        global: &GlobalTransform3D,
        collider: Option<&Collider3D>,
        props: Option<&ColliderProps3D>,
        layers: Option<&Layers3D>,
        matrix: &CollisionMatrix3D,
        config: &Physics3DConfig,
    ) {
        self.backend
            .sync_entity(entity, rb, global, collider, props, layers, matrix, config);
    }

    /// Rebuild the collider owned by `entity` after a shape or property change.
    /// Returns whether a rebuild was performed.
    pub fn rebuild_collider(
        &mut self,
        entity: Entity,
        collider: &Collider3D,
        props: Option<&ColliderProps3D>,
        layers: Option<&Layers3D>,
        matrix: &CollisionMatrix3D,
        enforce_heightfield_static: bool,
    ) -> bool {
        self.backend.rebuild_collider(
            entity,
            collider,
            props,
            layers,
            matrix,
            enforce_heightfield_static,
        )
    }

    /// Build and attach a child collider to `parent_entity`'s body.
    #[allow(clippy::too_many_arguments)]
    pub fn sync_child_collider(
        &mut self,
        child_entity: Entity,
        parent_entity: Entity,
        collider: &Collider3D,
        props: Option<&ColliderProps3D>,
        layers: Option<&Layers3D>,
        local_position: Option<Vec3>,
        matrix: &CollisionMatrix3D,
    ) {
        self.backend.sync_child_collider(
            child_entity,
            parent_entity,
            collider,
            props,
            layers,
            local_position,
            matrix,
        );
    }

    /// Remove a body and its attached colliders.
    pub fn remove_body(&mut self, entity: Entity) {
        self.backend.remove_body(entity);
    }

    /// Remove a collider without removing its parent body.
    pub fn remove_collider(&mut self, entity: Entity) {
        self.backend.remove_collider(entity);
    }

    /// Remove every tracked body whose entity is not present in `alive`.
    pub fn cleanup_dead(&mut self, alive: &mut dyn Iterator<Item = Entity>) {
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

    /// Whether a joint is tracked for the entity.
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

    /// Number of tracked joints.
    pub fn joint_count(&self) -> usize {
        self.backend.joint_count()
    }

    /// Every entity currently tracked as a rigid body.
    pub fn tracked_entities(&self) -> Vec<Entity> {
        self.backend.tracked_entities()
    }

    /// Linear velocity of a body.
    pub fn get_velocity(&self, entity: Entity) -> Option<Vec3> {
        self.backend.get_velocity(entity)
    }

    /// Angular velocity of a body.
    pub fn get_angular_velocity(&self, entity: Entity) -> Option<Vec3> {
        self.backend.get_angular_velocity(entity)
    }

    /// Set the linear velocity of a body.
    pub fn set_velocity(&mut self, entity: Entity, velocity: Vec3) {
        self.backend.set_velocity(entity, velocity);
    }

    /// Set the angular velocity of a body.
    pub fn set_angular_velocity(&mut self, entity: Entity, angular_velocity: Vec3) {
        self.backend.set_angular_velocity(entity, angular_velocity);
    }

    /// Mass of a body.
    pub fn get_mass(&self, entity: Entity) -> Option<f32> {
        self.backend.get_mass(entity)
    }

    /// Whether the body is sleeping.
    pub fn is_sleeping(&self, entity: Entity) -> Option<bool> {
        self.backend.is_sleeping(entity)
    }

    /// Wake a sleeping body.
    pub fn wake_up(&mut self, entity: Entity) {
        self.backend.wake_up(entity);
    }

    /// Force a body to sleep.
    pub fn sleep(&mut self, entity: Entity) {
        self.backend.sleep(entity);
    }

    /// World-space center of mass of a body.
    pub fn center_of_mass(&self, entity: Entity) -> Option<Vec3> {
        self.backend.center_of_mass(entity)
    }

    /// Set the next target position for a kinematic body.
    pub fn move_position(&mut self, entity: Entity, target: Vec3) {
        self.backend.move_position(entity, target);
    }

    /// Set the next target rotation for a kinematic body.
    pub fn move_rotation(&mut self, entity: Entity, target: Quat) {
        self.backend.move_rotation(entity, target);
    }

    /// Current world-space pose of a body, if present.
    pub fn body_pose(&self, entity: Entity) -> Option<(Vec3, Quat)> {
        self.backend.body_pose(entity)
    }

    /// Apply a single buffered force/impulse entry to its target body.
    pub fn apply_force_entry(&mut self, entry: &ForceEntry3D) {
        self.backend.apply_force_entry(entry);
    }

    /// Advance the simulation by one fixed step.
    pub fn step(&mut self, config: &Physics3DConfig) {
        config
            .validate()
            .unwrap_or_else(|error| panic!("invalid Physics3DConfig: {error}"));
        self.backend.step(config);
    }

    /// Build and insert the backend joint connecting two bodies for a joint
    /// entity. No-op when either body is not yet present.
    pub fn sync_joint(
        &mut self,
        joint_entity: Entity,
        body_a: Entity,
        body_b: Entity,
        joint: &Joint3D,
    ) {
        self.backend.sync_joint(joint_entity, body_a, body_b, joint);
    }

    /// Compute the `(force, torque)` magnitudes carried by a joint this step,
    /// scaled by `inv_dt`. Returns `None` when the joint is not present.
    pub fn joint_break_magnitudes(&self, joint_entity: Entity, inv_dt: f32) -> Option<(f32, f32)> {
        self.backend.joint_break_magnitudes(joint_entity, inv_dt)
    }

    /// Remove a joint by ECS entity.
    pub fn remove_joint(&mut self, entity: Entity) {
        self.backend.remove_joint(entity);
    }

    /// Drain and return all pending collision events since the last call.
    pub fn drain_collision_events(&mut self) -> Vec<CollisionEvent3D> {
        self.backend.drain_collision_events()
    }

    /// Drain and return all pending trigger events since the last call.
    pub fn drain_trigger_events(&mut self) -> Vec<TriggerEvent3D> {
        self.backend.drain_trigger_events()
    }

    /// Return pending collision events without draining them.
    pub fn collision_events(&self) -> &[CollisionEvent3D] {
        self.backend.collision_events()
    }

    /// Return pending trigger events without draining them.
    pub fn trigger_events(&self) -> &[TriggerEvent3D] {
        self.backend.trigger_events()
    }

    /// Drain and return all pending joint broken events since the last call.
    pub fn drain_joint_broken_events(&mut self) -> Vec<JointBrokenEvent3D> {
        let mut drained = Vec::with_capacity(self.pending_joint_broken_events.len());
        drained.append(&mut self.pending_joint_broken_events);
        drained
    }

    /// Cast a ray and return the first hit.
    pub fn raycast(
        &self,
        origin: Vec3,
        direction: Vec3,
        max_distance: f32,
        layer_mask: u32,
    ) -> Option<PhysicsHit3D> {
        self.backend
            .raycast(origin, direction, max_distance, layer_mask)
    }

    /// Cast a ray with a full query filter and return the first hit.
    pub fn raycast_query(
        &self,
        origin: Vec3,
        direction: Vec3,
        max_distance: f32,
        query: PhysicsQueryFilter3D,
    ) -> Option<PhysicsHit3D> {
        self.backend
            .raycast_query(origin, direction, max_distance, query)
    }

    /// Cast a ray and return all hits, sorted by distance.
    pub fn raycast_all(
        &self,
        origin: Vec3,
        direction: Vec3,
        max_distance: f32,
        layer_mask: u32,
    ) -> Vec<PhysicsHit3D> {
        self.backend
            .raycast_all(origin, direction, max_distance, layer_mask)
    }

    /// Cast a ray with a full query filter and return all hits, sorted by
    /// distance.
    pub fn raycast_all_query(
        &self,
        origin: Vec3,
        direction: Vec3,
        max_distance: f32,
        query: PhysicsQueryFilter3D,
    ) -> Vec<PhysicsHit3D> {
        self.backend
            .raycast_all_query(origin, direction, max_distance, query)
    }

    /// Cast a shape and return the first hit.
    pub fn shapecast(
        &self,
        shape: &QueryShape3D,
        origin: Vec3,
        direction: Vec3,
        max_distance: f32,
        layer_mask: u32,
    ) -> Option<PhysicsHit3D> {
        self.backend
            .shapecast(shape, origin, direction, max_distance, layer_mask)
    }

    /// Cast a shape with rotation and a full query filter and return the first
    /// hit.
    #[allow(clippy::too_many_arguments)]
    pub fn shapecast_query(
        &self,
        shape: &QueryShape3D,
        origin: Vec3,
        rotation: Quat,
        direction: Vec3,
        max_distance: f32,
        query: PhysicsQueryFilter3D,
    ) -> Option<PhysicsHit3D> {
        self.backend
            .shapecast_query(shape, origin, rotation, direction, max_distance, query)
    }

    /// Compute the minimal translation that pushes a query shape out of any
    /// colliders it currently overlaps.
    pub fn depenetration(
        &self,
        shape: &QueryShape3D,
        origin: Vec3,
        rotation: Quat,
        skin_width: f32,
        layer_mask: u32,
    ) -> Vec3 {
        self.backend
            .depenetration(shape, origin, rotation, skin_width, layer_mask)
    }

    /// Find all colliders overlapping a sphere.
    pub fn overlap_sphere(&self, center: Vec3, radius: f32, layer_mask: u32) -> Vec<OverlapHit3D> {
        self.backend.overlap_sphere(center, radius, layer_mask)
    }

    /// Find all colliders overlapping a sphere, with a full query filter.
    pub fn overlap_sphere_query(
        &self,
        center: Vec3,
        radius: f32,
        query: PhysicsQueryFilter3D,
    ) -> Vec<OverlapHit3D> {
        self.backend.overlap_sphere_query(center, radius, query)
    }

    /// Find all colliders overlapping a box.
    pub fn overlap_box(
        &self,
        center: Vec3,
        half_extents: Vec3,
        rotation: Quat,
        layer_mask: u32,
    ) -> Vec<OverlapHit3D> {
        self.backend
            .overlap_box(center, half_extents, rotation, layer_mask)
    }

    /// Find all colliders overlapping a box, with a full query filter.
    pub fn overlap_box_query(
        &self,
        center: Vec3,
        half_extents: Vec3,
        rotation: Quat,
        query: PhysicsQueryFilter3D,
    ) -> Vec<OverlapHit3D> {
        self.backend
            .overlap_box_query(center, half_extents, rotation, query)
    }

    /// Find all colliders overlapping a capsule, with a full query filter.
    pub fn overlap_capsule_query(
        &self,
        center: Vec3,
        half_height: f32,
        radius: f32,
        rotation: Quat,
        query: PhysicsQueryFilter3D,
    ) -> Vec<OverlapHit3D> {
        self.backend
            .overlap_capsule_query(center, half_height, radius, rotation, query)
    }

    /// Find all colliders containing a point.
    pub fn point_inside(&self, point: Vec3, layer_mask: u32) -> Vec<OverlapHit3D> {
        self.backend.point_inside(point, layer_mask)
    }

    /// Compute the effective friction and restitution for a contact pair between
    /// two materials.
    ///
    /// Returns `(friction, restitution)` resolved according to each material's
    /// combine mode.
    pub fn compute_contact_material(
        mat_a: &PhysicsMaterial3D,
        mat_b: &PhysicsMaterial3D,
    ) -> (f32, f32) {
        let friction = PhysicsMaterial3D::resolve_friction(mat_a, mat_b);
        let restitution = PhysicsMaterial3D::resolve_restitution(mat_a, mat_b);
        (friction, restitution)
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

impl Resource for PhysicsWorld3D {}

#[cfg(test)]
mod tests {
    use super::PhysicsWorld3D;
    use crate::components::{CombineMode3D, PhysicsMaterial3D};

    #[test]
    fn compute_contact_material_average() {
        let a = PhysicsMaterial3D {
            friction: 0.4,
            restitution: 0.2,
            friction_combine: CombineMode3D::Average,
            restitution_combine: CombineMode3D::Average,
        };
        let b = PhysicsMaterial3D {
            friction: 0.6,
            restitution: 0.4,
            friction_combine: CombineMode3D::Average,
            restitution_combine: CombineMode3D::Average,
        };
        let (f, r) = PhysicsWorld3D::compute_contact_material(&a, &b);
        assert!(
            (f - 0.5).abs() < 1e-6,
            "friction average should be 0.5, got {f}"
        );
        assert!(
            (r - 0.3).abs() < 1e-6,
            "restitution average should be 0.3, got {r}"
        );
    }

    #[test]
    fn compute_contact_material_maximum_wins_over_minimum() {
        let a = PhysicsMaterial3D {
            friction: 0.9,
            restitution: 0.1,
            friction_combine: CombineMode3D::Maximum,
            restitution_combine: CombineMode3D::Minimum,
        };
        let b = PhysicsMaterial3D {
            friction: 0.3,
            restitution: 0.8,
            friction_combine: CombineMode3D::Minimum,
            restitution_combine: CombineMode3D::Maximum,
        };
        let (f, r) = PhysicsWorld3D::compute_contact_material(&a, &b);
        assert!(
            (f - 0.9).abs() < 1e-6,
            "Maximum mode should pick 0.9, got {f}"
        );
        assert!(
            (r - 0.8).abs() < 1e-6,
            "Maximum mode should pick 0.8, got {r}"
        );
    }

    #[test]
    fn compute_contact_material_multiply() {
        let a = PhysicsMaterial3D {
            friction: 0.5,
            restitution: 0.5,
            friction_combine: CombineMode3D::Multiply,
            restitution_combine: CombineMode3D::Multiply,
        };
        let b = PhysicsMaterial3D {
            friction: 0.4,
            restitution: 0.6,
            friction_combine: CombineMode3D::Multiply,
            restitution_combine: CombineMode3D::Multiply,
        };
        let (f, r) = PhysicsWorld3D::compute_contact_material(&a, &b);
        assert!(
            (f - 0.2).abs() < 1e-6,
            "Multiply mode should yield 0.2, got {f}"
        );
        assert!(
            (r - 0.3).abs() < 1e-6,
            "Multiply mode should yield 0.3, got {r}"
        );
    }
}
