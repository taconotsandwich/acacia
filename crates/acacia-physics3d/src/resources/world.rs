use std::any::Any;

use acacia_core::{BodyType, Entity, Quaternion, Vector3};
use acacia_ecs::{Resource, World, WorldTransform3D};
use acacia_physics_core::inspection::{
    PhysicsDimensionInspection, PhysicsStepStats, PhysicsWorldSummary, configure_physics_inspection,
};
use acacia_physics_core::{PhysicsLiveEntities, PhysicsMaterial};
use hashbrown::{HashMap, HashSet};

use crate::backend::PhysicsBackend3D;
use crate::components::{Collider3D, ColliderShape3D, Joint3D, Rigidbody3D};
use crate::events::{CollisionEvent3D, JointBrokenEvent3D, TriggerEvent3D};
use crate::queries::{PhysicsHit3D, PhysicsOverlap3D, PhysicsQueryFilter3D};
use crate::resources::force_buffer::ForceEntry3D;
use crate::resources::settings::PhysicsSettings3D;

/// The engine-facing physics simulation resource.
///
/// `PhysicsWorld3D` is a thin, backend-agnostic facade: it forwards every
/// operation to a boxed [`PhysicsBackend3D`] and owns only the state of bodies
/// the backend has not built, the kinematic targets asked since the last sync
/// and the pending joint-broken events (which are synthesized by the API-side
/// joint-break system rather than the backend).
/// Constructing a world requires an explicit backend via
/// [`PhysicsWorld3D::from_backend`]; there is no default backend.
pub struct PhysicsWorld3D {
    backend: Box<dyn PhysicsBackend3D>,
    unbuilt_bodies: HashMap<Entity, UnbuiltBody3D>,
    /// Where built bodies were asked to move or turn since the last sync. The
    /// sync sets each body's pose from its transform, which drops the target
    /// the backend holds, so it asks the backend again after.
    kinematic_targets: HashMap<Entity, KinematicTarget3D>,
    /// Entities whose body stands for a collider without an active rigidbody.
    /// Motion set on such an entity is for the body its rigidbody will get.
    collider_bodies: HashSet<Entity>,
    /// The live entities the cleanup system collects each frame, kept so the
    /// sets hold their capacity.
    cleanup_live_entities: PhysicsLiveEntities,
    /// Pending joint broken events, drained by the caller after each step.
    pub pending_joint_broken_events: Vec<JointBrokenEvent3D>,
}

/// What was asked of a body before the backend built it, applied by the sync
/// that builds it.
#[derive(Default)]
struct UnbuiltBody3D {
    linear_velocity: Option<Vector3>,
    angular_velocity: Option<Vector3>,
    target_position: Option<Vector3>,
    target_rotation: Option<Quaternion>,
    asleep: bool,
}

/// Where a built kinematic body was asked to move and turn by its next step.
#[derive(Default)]
struct KinematicTarget3D {
    position: Option<Vector3>,
    rotation: Option<Quaternion>,
}

impl PhysicsWorld3D {
    /// Build a world around a concrete backend.
    pub fn from_backend(backend: Box<dyn PhysicsBackend3D>) -> Self {
        Self {
            backend,
            unbuilt_bodies: HashMap::new(),
            kinematic_targets: HashMap::new(),
            collider_bodies: HashSet::new(),
            cleanup_live_entities: PhysicsLiveEntities::default(),
            pending_joint_broken_events: Vec::new(),
        }
    }

    /// Create or update the body (and its owned collider) for an entity from its
    /// authored physics components. A body that is built here starts with the
    /// velocities, kinematic target and sleep set on it before, and a built
    /// body keeps the kinematic target asked of it since the last sync.
    pub fn sync_entity(
        &mut self,
        entity: Entity,
        rb: &Rigidbody3D,
        global: &WorldTransform3D,
        collider: Option<&Collider3D>,
        config: &PhysicsSettings3D,
    ) {
        self.backend.sync_entity(entity, rb, global, collider, config);
        self.collider_bodies.remove(&entity);
        self.apply_unbuilt_body(entity);
        self.apply_kinematic_target(entity);
    }

    /// Create or update the static body of a collider that no active rigidbody
    /// owns.
    pub(crate) fn sync_bare_collider(
        &mut self,
        entity: Entity,
        global: &WorldTransform3D,
        collider: &Collider3D,
        config: &PhysicsSettings3D,
    ) {
        let body = Rigidbody3D::default().with_body_type(BodyType::Static);
        self.backend.sync_entity(entity, &body, global, Some(collider), config);
        self.collider_bodies.insert(entity);
        self.kinematic_targets.remove(&entity);
    }

    /// Put the built body of a teleported entity at `global` at once. A move
    /// asked of the body before is dropped. A node without a body of its own,
    /// such as a child collider, is left to the next sync.
    pub(crate) fn teleport_entity(
        &mut self,
        entity: Entity,
        rb: Option<&Rigidbody3D>,
        global: &WorldTransform3D,
        collider: Option<&Collider3D>,
        config: &PhysicsSettings3D,
    ) {
        if !self.backend.has_body(entity) {
            return;
        }
        self.kinematic_targets.remove(&entity);
        match (rb, collider) {
            (Some(rb), _) => self.sync_entity(entity, rb, global, collider, config),
            (None, Some(collider)) => self.sync_bare_collider(entity, global, collider, config),
            (None, None) => {}
        }
    }

    /// Whether the backend has built the body of the entity's rigidbody.
    fn has_built_rigidbody(&self, entity: Entity) -> bool {
        self.backend.has_body(entity) && !self.collider_bodies.contains(&entity)
    }

    /// Hand the built body what was asked of it before. Sleep goes first: it
    /// zeroes the velocities, and a velocity set after it wakes the body.
    fn apply_unbuilt_body(&mut self, entity: Entity) {
        if self.unbuilt_bodies.is_empty() || !self.has_built_rigidbody(entity) {
            return;
        }
        let Some(unbuilt) = self.unbuilt_bodies.remove(&entity) else {
            return;
        };
        if unbuilt.asleep {
            self.backend.sleep(entity);
        }
        if let Some(velocity) = unbuilt.linear_velocity {
            self.backend.set_linear_velocity(entity, velocity);
        }
        if let Some(velocity) = unbuilt.angular_velocity {
            self.backend.set_angular_velocity(entity, velocity);
        }
        if let Some(target) = unbuilt.target_position {
            self.backend.move_position(entity, target);
        }
        if let Some(target) = unbuilt.target_rotation {
            self.backend.move_rotation(entity, target);
        }
    }

    /// Ask the backend again for the move and turn asked of the body since the
    /// last sync, which set its pose from the transform. The move starts from
    /// that pose, so a transform written in the same tick moves the body first.
    fn apply_kinematic_target(&mut self, entity: Entity) {
        if self.kinematic_targets.is_empty() {
            return;
        }
        let Some(target) = self.kinematic_targets.remove(&entity) else {
            return;
        };
        if let Some(position) = target.position {
            self.backend.move_position(entity, position);
        }
        if let Some(rotation) = target.rotation {
            self.backend.move_rotation(entity, rotation);
        }
    }

    /// The state kept for `entity` until its body is built, or `None` when the
    /// body exists and takes writes itself.
    fn unbuilt_body_mut(&mut self, entity: Entity) -> Option<&mut UnbuiltBody3D> {
        if self.has_built_rigidbody(entity) {
            return None;
        }
        Some(self.unbuilt_bodies.entry(entity).or_default())
    }

    /// Drop what is kept for a body whose entity is not in `rigidbodies`: no
    /// sync will build it.
    pub(crate) fn retain_unbuilt_bodies(&mut self, rigidbodies: impl Iterator<Item = Entity>) {
        if self.unbuilt_bodies.is_empty() {
            return;
        }
        let mut unbuilt = std::mem::take(&mut self.unbuilt_bodies);
        self.unbuilt_bodies
            .extend(rigidbodies.filter_map(|entity| unbuilt.remove_entry(&entity)));
    }

    /// Rebuild the collider owned by `entity` after a shape or property change.
    /// Returns whether a rebuild was performed.
    pub fn rebuild_collider(
        &mut self,
        entity: Entity,
        collider: &Collider3D,
        enforce_heightfield_static: bool,
    ) -> bool {
        self.backend
            .rebuild_collider(entity, collider, enforce_heightfield_static)
    }

    /// Build and attach a child collider to `parent_entity`'s body.
    pub fn sync_child_collider(
        &mut self,
        child_entity: Entity,
        parent_entity: Entity,
        collider: &Collider3D,
        local_position: Option<Vector3>,
    ) {
        self.backend
            .sync_child_collider(child_entity, parent_entity, collider, local_position);
    }

    /// Remove a body and its attached colliders.
    pub fn remove_body(&mut self, entity: Entity) {
        self.backend.remove_body(entity);
        self.collider_bodies.remove(&entity);
        self.kinematic_targets.remove(&entity);
    }

    /// Remove a collider without removing its parent body.
    pub fn remove_collider(&mut self, entity: Entity) {
        self.backend.remove_collider(entity);
    }

    /// Drop the bodies and colliders of entities missing from `live.bodies` and
    /// the joints of entities missing from `live.joints`.
    pub fn cleanup_dead(&mut self, live: &PhysicsLiveEntities) {
        self.backend.cleanup_dead(live);
        self.collider_bodies.retain(|entity| self.backend.has_body(*entity));
        self.kinematic_targets
            .retain(|entity, _| self.backend.has_body(*entity));
    }

    /// The emptied sets the cleanup system fills with this frame's live
    /// entities.
    pub(crate) fn cleanup_live_entities_mut(&mut self) -> &mut PhysicsLiveEntities {
        self.cleanup_live_entities.clear();
        &mut self.cleanup_live_entities
    }

    /// [`Self::cleanup_dead`] against the sets the cleanup system filled.
    pub(crate) fn cleanup_dead_collected(&mut self) {
        let live = core::mem::take(&mut self.cleanup_live_entities);
        self.cleanup_dead(&live);
        self.cleanup_live_entities = live;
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

    /// Number of tracked joints.
    pub fn joint_count(&self) -> usize {
        self.backend.joint_count()
    }

    /// Every entity currently tracked as a rigid body.
    pub fn tracked_entities(&self) -> Vec<Entity> {
        self.backend.tracked_entities()
    }

    /// Linear velocity of a body, or the one it will start with when the
    /// backend has not built it.
    pub fn linear_velocity(&self, entity: Entity) -> Option<Vector3> {
        self.unbuilt_bodies
            .get(&entity)
            .and_then(|unbuilt| unbuilt.linear_velocity)
            .or_else(|| self.backend.linear_velocity(entity))
    }

    /// Angular velocity of a body, or the one it will start with when the
    /// backend has not built it.
    pub fn angular_velocity(&self, entity: Entity) -> Option<Vector3> {
        self.unbuilt_bodies
            .get(&entity)
            .and_then(|unbuilt| unbuilt.angular_velocity)
            .or_else(|| self.backend.angular_velocity(entity))
    }

    /// Set the linear velocity of a body. A body the backend has not built
    /// starts with it.
    pub fn set_linear_velocity(&mut self, entity: Entity, velocity: Vector3) {
        if let Some(unbuilt) = self.unbuilt_body_mut(entity) {
            unbuilt.linear_velocity = Some(velocity);
            unbuilt.asleep &= velocity == Vector3::ZERO;
        } else {
            self.backend.set_linear_velocity(entity, velocity);
        }
    }

    /// Set the angular velocity of a body. A body the backend has not built
    /// starts with it.
    pub fn set_angular_velocity(&mut self, entity: Entity, angular_velocity: Vector3) {
        if let Some(unbuilt) = self.unbuilt_body_mut(entity) {
            unbuilt.angular_velocity = Some(angular_velocity);
            unbuilt.asleep &= angular_velocity == Vector3::ZERO;
        } else {
            self.backend.set_angular_velocity(entity, angular_velocity);
        }
    }

    /// Mass of a body.
    pub fn mass(&self, entity: Entity) -> Option<f32> {
        self.backend.mass(entity)
    }

    /// Whether the body is sleeping, or will start asleep when the backend has
    /// not built it.
    pub fn is_sleeping(&self, entity: Entity) -> Option<bool> {
        self.unbuilt_bodies
            .get(&entity)
            .map(|unbuilt| unbuilt.asleep)
            .or_else(|| self.backend.is_sleeping(entity))
    }

    /// Wake a sleeping body. A body the backend has not built starts awake.
    pub fn wake_up(&mut self, entity: Entity) {
        if let Some(unbuilt) = self.unbuilt_bodies.get_mut(&entity) {
            unbuilt.asleep = false;
        }
        self.backend.wake_up(entity);
    }

    /// Force a body to sleep, which stops it. A body the backend has not built
    /// starts asleep.
    pub fn sleep(&mut self, entity: Entity) {
        if let Some(unbuilt) = self.unbuilt_body_mut(entity) {
            unbuilt.linear_velocity = None;
            unbuilt.angular_velocity = None;
            unbuilt.asleep = true;
        } else {
            self.backend.sleep(entity);
        }
    }

    /// World-space center of mass of a body.
    pub fn center_of_mass(&self, entity: Entity) -> Option<Vector3> {
        self.backend.center_of_mass(entity)
    }

    /// Set the next target position for a kinematic body. A body the backend
    /// has not built moves there on its first step; a built one keeps it
    /// through the sync before its next step.
    pub fn move_position(&mut self, entity: Entity, target: Vector3) {
        if let Some(unbuilt) = self.unbuilt_body_mut(entity) {
            unbuilt.target_position = Some(target);
        } else {
            self.backend.move_position(entity, target);
            self.kinematic_targets.entry(entity).or_default().position = Some(target);
        }
    }

    /// Set the next target rotation for a kinematic body. A body the backend
    /// has not built turns there on its first step; a built one keeps it
    /// through the sync before its next step.
    pub fn move_rotation(&mut self, entity: Entity, target: Quaternion) {
        if let Some(unbuilt) = self.unbuilt_body_mut(entity) {
            unbuilt.target_rotation = Some(target);
        } else {
            self.backend.move_rotation(entity, target);
            self.kinematic_targets.entry(entity).or_default().rotation = Some(target);
        }
    }

    /// Current world-space pose of a body, if present.
    pub fn body_pose(&self, entity: Entity) -> Option<(Vector3, Quaternion)> {
        self.backend.body_pose(entity)
    }

    /// Apply a single buffered force/impulse entry to its target body.
    pub fn apply_force_entry(&mut self, entry: &ForceEntry3D) {
        self.backend.apply_force_entry(entry);
    }

    /// Advance the simulation by one fixed step.
    pub fn step(&mut self, config: &PhysicsSettings3D) {
        config
            .validate()
            .unwrap_or_else(|error| panic!("invalid PhysicsSettings3D: {error}"));
        self.backend.step(config);
    }

    /// Build and insert the backend joint connecting two bodies for a joint
    /// entity. No-op when either body is not yet present.
    pub fn sync_joint(&mut self, joint_entity: Entity, body_a: Entity, body_b: Entity, joint: &Joint3D) {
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

    /// Cast a ray with a query filter and return the first hit.
    pub fn raycast(
        &self,
        origin: Vector3,
        direction: Vector3,
        max_distance: f32,
        query: PhysicsQueryFilter3D,
    ) -> Option<PhysicsHit3D> {
        self.backend.raycast(origin, direction, max_distance, query)
    }

    /// Cast a ray with a query filter and return all hits, sorted by distance.
    pub fn raycast_all(
        &self,
        origin: Vector3,
        direction: Vector3,
        max_distance: f32,
        query: PhysicsQueryFilter3D,
    ) -> Vec<PhysicsHit3D> {
        self.backend.raycast_all(origin, direction, max_distance, query)
    }

    /// Cast a shape with rotation and a query filter and return the first hit.
    #[allow(clippy::too_many_arguments)]
    pub fn shape_cast(
        &self,
        shape: &ColliderShape3D,
        origin: Vector3,
        rotation: Quaternion,
        direction: Vector3,
        max_distance: f32,
        query: PhysicsQueryFilter3D,
    ) -> Option<PhysicsHit3D> {
        self.backend
            .shape_cast(shape, origin, rotation, direction, max_distance, query)
    }

    /// Cast a sphere along a direction and return the first hit.
    pub fn sphere_cast(
        &self,
        origin: Vector3,
        radius: f32,
        direction: Vector3,
        max_distance: f32,
        query: PhysicsQueryFilter3D,
    ) -> Option<PhysicsHit3D> {
        self.shape_cast(
            &ColliderShape3D::Sphere { radius },
            origin,
            Quaternion::IDENTITY,
            direction,
            max_distance,
            query,
        )
    }

    /// Cast a rotated box along a direction and return the first hit.
    #[allow(clippy::too_many_arguments)]
    pub fn box_cast(
        &self,
        center: Vector3,
        half_extents: Vector3,
        rotation: Quaternion,
        direction: Vector3,
        max_distance: f32,
        query: PhysicsQueryFilter3D,
    ) -> Option<PhysicsHit3D> {
        self.shape_cast(
            &ColliderShape3D::Box { half_extents },
            center,
            rotation,
            direction,
            max_distance,
            query,
        )
    }

    /// Cast a rotated capsule along a direction and return the first hit.
    #[allow(clippy::too_many_arguments)]
    pub fn capsule_cast(
        &self,
        center: Vector3,
        half_height: f32,
        radius: f32,
        rotation: Quaternion,
        direction: Vector3,
        max_distance: f32,
        query: PhysicsQueryFilter3D,
    ) -> Option<PhysicsHit3D> {
        self.shape_cast(
            &ColliderShape3D::Capsule { half_height, radius },
            center,
            rotation,
            direction,
            max_distance,
            query,
        )
    }

    /// Compute the minimal translation that pushes a query shape out of any
    /// colliders it currently overlaps.
    pub fn depenetration(
        &self,
        shape: &ColliderShape3D,
        origin: Vector3,
        rotation: Quaternion,
        skin_width: f32,
        query: PhysicsQueryFilter3D,
    ) -> Vector3 {
        self.backend.depenetration(shape, origin, rotation, skin_width, query)
    }

    /// Return `true` when any collider overlaps a sphere, with a query filter.
    pub fn check_sphere(&self, center: Vector3, radius: f32, query: PhysicsQueryFilter3D) -> bool {
        !self.overlap_sphere(center, radius, query).is_empty()
    }

    /// Return `true` when any collider overlaps a box, with a query filter.
    pub fn check_box(
        &self,
        center: Vector3,
        half_extents: Vector3,
        rotation: Quaternion,
        query: PhysicsQueryFilter3D,
    ) -> bool {
        !self.overlap_box(center, half_extents, rotation, query).is_empty()
    }

    /// Return `true` when any collider overlaps a capsule, with a query filter.
    pub fn check_capsule(
        &self,
        center: Vector3,
        half_height: f32,
        radius: f32,
        rotation: Quaternion,
        query: PhysicsQueryFilter3D,
    ) -> bool {
        !self
            .overlap_capsule(center, half_height, radius, rotation, query)
            .is_empty()
    }

    /// Return `true` when any collider contains a point, with a query filter.
    pub fn check_point(&self, point: Vector3, query: PhysicsQueryFilter3D) -> bool {
        !self.point_inside(point, query).is_empty()
    }

    /// Find all colliders overlapping a sphere, with a query filter.
    pub fn overlap_sphere(&self, center: Vector3, radius: f32, query: PhysicsQueryFilter3D) -> Vec<PhysicsOverlap3D> {
        self.backend.overlap_sphere(center, radius, query)
    }

    /// Find all colliders overlapping a box, with a query filter.
    pub fn overlap_box(
        &self,
        center: Vector3,
        half_extents: Vector3,
        rotation: Quaternion,
        query: PhysicsQueryFilter3D,
    ) -> Vec<PhysicsOverlap3D> {
        self.backend.overlap_box(center, half_extents, rotation, query)
    }

    /// Find all colliders overlapping a capsule, with a query filter.
    pub fn overlap_capsule(
        &self,
        center: Vector3,
        half_height: f32,
        radius: f32,
        rotation: Quaternion,
        query: PhysicsQueryFilter3D,
    ) -> Vec<PhysicsOverlap3D> {
        self.backend
            .overlap_capsule(center, half_height, radius, rotation, query)
    }

    /// Find all colliders containing a point, with a query filter.
    pub fn point_inside(&self, point: Vector3, query: PhysicsQueryFilter3D) -> Vec<PhysicsOverlap3D> {
        self.backend.point_inside(point, query)
    }

    /// Compute the effective friction and restitution for a contact pair between
    /// two materials.
    ///
    /// Returns `(friction, restitution)` resolved according to each material's
    /// combine mode.
    pub fn compute_contact_material(mat_a: &PhysicsMaterial, mat_b: &PhysicsMaterial) -> (f32, f32) {
        let friction = PhysicsMaterial::resolve_friction(mat_a, mat_b);
        let restitution = PhysicsMaterial::resolve_restitution(mat_a, mat_b);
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

    /// Build a `"acacia.physics"` inspection summary for the 3D physics world.
    pub fn inspection_snapshot(&self, step: PhysicsStepStats) -> PhysicsDimensionInspection {
        let total = self.body_count() as u64;
        let sleeping = (self.sleeping_body_count() as u64).min(total);
        let active = total.saturating_sub(sleeping);
        let colliders = self.collider_count() as u64;
        let joints = self.joint_count() as u64;

        PhysicsDimensionInspection {
            dimension: 3,
            active_bodies: active,
            sleeping_bodies: sleeping,
            total_bodies: total,
            colliders,
            joints,
            step,
            worlds: vec![PhysicsWorldSummary {
                world_id: 0,
                active_bodies: active,
                sleeping_bodies: sleeping,
                total_bodies: total,
                colliders,
                joints,
            }],
        }
    }
}

impl Resource for PhysicsWorld3D {}

/// Registers the 3D physics reader in [`acacia_physics_core::inspection::PhysicsInspectionState`].
pub fn register_physics_3d_inspection(world: &mut World) {
    configure_physics_inspection(world, |state| {
        state.register_3d(std::sync::Arc::new(|world, step| {
            world
                .get_resource::<PhysicsWorld3D>()
                .map(|physics_world| physics_world.inspection_snapshot(step))
        }));
    });
}

#[cfg(test)]
#[path = "../tests/resources/world/mod.rs"]
mod tests;
