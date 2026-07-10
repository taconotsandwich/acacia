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
    BodyType, Collider3D as EcsCollider, ColliderProps3D, CollisionEvent3D, CollisionEventKind3D,
    CollisionMatrix3D, ForceEntry3D, Joint3D, JointAxesMask3D, JointType3D, Layers3D,
    Physics3DConfig, PhysicsBackend3D, Rigidbody3D, TriggerEvent3D, TriggerEventKind3D,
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

impl PhysicsBackend3D for RapierBackend3D {
    #[allow(clippy::too_many_arguments)]
    fn sync_entity(
        &mut self,
        entity: Entity,
        rb: &Rigidbody3D,
        global: &GlobalTransform3D,
        collider: Option<&EcsCollider>,
        props: Option<&ColliderProps3D>,
        layers: Option<&Layers3D>,
        matrix: &CollisionMatrix3D,
        config: &Physics3DConfig,
    ) {
        if let Some(body_handle) = self.lookup_body(entity) {
            if let Some(body) = self.rigid_body_set.get_mut(body_handle) {
                let iso = isometry_to_rapier(global.position, global.rotation);
                body.set_position(iso, true);
                body.set_body_type(body_type_to_rapier(rb.body_type), true);
                body.set_gravity_scale(rb.gravity_scale, true);
                body.set_linear_damping(rb.linear_damping);
                body.set_angular_damping(rb.angular_damping);
                body.set_enabled_translations(
                    !rb.freeze_position.x,
                    !rb.freeze_position.y,
                    !rb.freeze_position.z,
                    true,
                );
                body.set_enabled_rotations(
                    !rb.freeze_rotation.x,
                    !rb.freeze_rotation.y,
                    !rb.freeze_rotation.z,
                    true,
                );
                body.enable_ccd(rb.ccd_enabled);

                apply_mass_override(rb.mass_override, body_handle, self);
            }
        } else {
            let rapier_body = build_rapier_body(rb, global, config);
            let body_handle = self.insert_body(entity, rapier_body);

            if let Some(collider_shape) = collider {
                let is_heightfield = matches!(collider_shape, EcsCollider::Heightfield { .. });
                let is_trimesh_on_dynamic = matches!(collider_shape, EcsCollider::TriMesh { .. })
                    && rb.body_type != BodyType::Static;

                if is_heightfield && rb.body_type != BodyType::Static {
                    tracing::error!(
                        "Heightfield colliders require a Static body (entity {:?})",
                        entity
                    );
                } else {
                    let rapier_collider = build_rapier_collider_inner(
                        collider_shape,
                        props,
                        layers,
                        matrix,
                        is_trimesh_on_dynamic,
                    );
                    self.insert_collider(entity, rapier_collider, body_handle);
                }
            }

            apply_mass_override(rb.mass_override, body_handle, self);
        }
    }

    fn rebuild_collider(
        &mut self,
        entity: Entity,
        collider: &EcsCollider,
        props: Option<&ColliderProps3D>,
        layers: Option<&Layers3D>,
        matrix: &CollisionMatrix3D,
        enforce_heightfield_static: bool,
    ) -> bool {
        if self.lookup_collider(entity).is_none() {
            return false;
        }

        let body_handle = self.lookup_body(entity).or_else(|| {
            let ch = self.lookup_collider(entity)?;
            let rapier_col = self.collider_set.get(ch)?;
            rapier_col.parent()
        });
        let Some(body_handle) = body_handle else {
            return false;
        };

        let is_body_fixed = self
            .rigid_body_set
            .get(body_handle)
            .is_some_and(|b| b.is_fixed());
        let is_heightfield = matches!(collider, EcsCollider::Heightfield { .. });
        let is_trimesh_on_dynamic =
            matches!(collider, EcsCollider::TriMesh { .. }) && !is_body_fixed;

        if enforce_heightfield_static && is_heightfield && !is_body_fixed {
            tracing::error!(
                "Heightfield colliders require a Static body (entity {:?})",
                entity
            );
            return false;
        }

        self.remove_collider(entity);
        let rapier_collider =
            build_rapier_collider_inner(collider, props, layers, matrix, is_trimesh_on_dynamic);
        self.insert_collider(entity, rapier_collider, body_handle);
        true
    }

    #[allow(clippy::too_many_arguments)]
    fn sync_child_collider(
        &mut self,
        child_entity: Entity,
        parent_entity: Entity,
        collider: &EcsCollider,
        props: Option<&ColliderProps3D>,
        layers: Option<&Layers3D>,
        local_position: Option<Vec3>,
        matrix: &CollisionMatrix3D,
    ) {
        let Some(body_handle) = self.lookup_body(parent_entity) else {
            return;
        };

        let is_body_fixed = self
            .rigid_body_set
            .get(body_handle)
            .is_some_and(|b| b.is_fixed());
        let is_heightfield = matches!(collider, EcsCollider::Heightfield { .. });
        let is_trimesh_on_dynamic =
            matches!(collider, EcsCollider::TriMesh { .. }) && !is_body_fixed;

        if is_heightfield && !is_body_fixed {
            tracing::error!(
                "Heightfield colliders require a Static body (child entity {:?})",
                child_entity
            );
            return;
        }

        let adjusted_props;
        let effective_props = if let Some(local_position) = local_position {
            let base_offset = props.map_or(Vec3::ZERO, |p| p.offset);
            adjusted_props = ColliderProps3D {
                offset: base_offset + local_position,
                ..props.cloned().unwrap_or_default()
            };
            Some(&adjusted_props)
        } else {
            props
        };

        let rapier_collider = build_rapier_collider_inner(
            collider,
            effective_props,
            layers,
            matrix,
            is_trimesh_on_dynamic,
        );
        self.insert_collider(child_entity, rapier_collider, body_handle);
    }

    fn remove_body(&mut self, entity: Entity) {
        if let Some(body_handle) = self.entity_to_body.remove(&entity) {
            let colliders_to_remove: Vec<ColliderHandle> = self
                .rigid_body_set
                .get(body_handle)
                .map(|body| body.colliders().to_vec())
                .unwrap_or_default();

            for collider_handle in colliders_to_remove {
                if let Some(collider_entity) = self.collider_to_entity.remove(&collider_handle) {
                    self.entity_to_collider.remove(&collider_entity);
                }
            }

            self.rigid_body_set.remove(
                body_handle,
                &mut self.island_manager,
                &mut self.collider_set,
                &mut self.impulse_joint_set,
                &mut self.multibody_joint_set,
                true,
            );
            self.body_to_entity.remove(&body_handle);

            let entity_bits = entity_to_u64(entity);
            self.active_collisions.retain(|key| {
                if key[0] == entity_bits || key[1] == entity_bits {
                    let ea = entity_from_u64(key[0]);
                    let eb = entity_from_u64(key[1]);
                    self.pending_collision_events.push(CollisionEvent3D {
                        entity_a: ea,
                        entity_b: eb,
                        kind: CollisionEventKind3D::Exit,
                        contact_points: SmallVec::new(),
                        total_normal_impulse: 0.0,
                        total_tangent_impulse: Vec3::ZERO,
                    });
                    false
                } else {
                    true
                }
            });

            self.active_triggers.retain(|key| {
                if key[0] == entity_bits || key[1] == entity_bits {
                    let ea = entity_from_u64(key[0]);
                    let eb = entity_from_u64(key[1]);
                    self.pending_trigger_events.push(TriggerEvent3D {
                        entity_a: ea,
                        entity_b: eb,
                        kind: TriggerEventKind3D::Exit,
                    });
                    false
                } else {
                    true
                }
            });
        }
    }

    fn remove_collider(&mut self, entity: Entity) {
        RapierBackend3D::remove_collider(self, entity);
    }

    fn cleanup_dead(&mut self, alive: &mut dyn Iterator<Item = Entity>) {
        self.cleanup_dead_with_alive(alive);
    }

    fn has_body(&self, entity: Entity) -> bool {
        self.entity_to_body.contains_key(&entity)
    }

    fn has_collider(&self, entity: Entity) -> bool {
        self.entity_to_collider.contains_key(&entity)
    }

    fn has_joint(&self, entity: Entity) -> bool {
        self.entity_to_joint.contains_key(&entity)
    }

    fn body_count(&self) -> usize {
        self.entity_to_body.len()
    }

    fn collider_count(&self) -> usize {
        RapierBackend3D::collider_count(self)
    }

    fn joint_count(&self) -> usize {
        RapierBackend3D::joint_count(self)
    }

    fn tracked_entities(&self) -> Vec<Entity> {
        RapierBackend3D::tracked_entities(self)
    }

    fn get_velocity(&self, entity: Entity) -> Option<Vec3> {
        self.get_body(entity).map(|b| vec3_from_rapier(b.linvel()))
    }

    fn get_angular_velocity(&self, entity: Entity) -> Option<Vec3> {
        self.get_body(entity).map(|b| vec3_from_rapier(b.angvel()))
    }

    fn set_velocity(&mut self, entity: Entity, velocity: Vec3) {
        if let Some(body) = self.get_body_mut(entity) {
            body.set_linvel(vec3_to_rapier(velocity), true);
        }
    }

    fn set_angular_velocity(&mut self, entity: Entity, angular_velocity: Vec3) {
        if let Some(body) = self.get_body_mut(entity) {
            body.set_angvel(vec3_to_rapier(angular_velocity), true);
        }
    }

    fn get_mass(&self, entity: Entity) -> Option<f32> {
        self.get_body(entity).map(|b| b.mass())
    }

    fn is_sleeping(&self, entity: Entity) -> Option<bool> {
        self.get_body(entity).map(|b| b.is_sleeping())
    }

    fn wake_up(&mut self, entity: Entity) {
        if let Some(body) = self.get_body_mut(entity) {
            body.wake_up(true);
        }
    }

    fn sleep(&mut self, entity: Entity) {
        if let Some(body) = self.get_body_mut(entity) {
            body.sleep();
        }
    }

    fn center_of_mass(&self, entity: Entity) -> Option<Vec3> {
        self.get_body(entity).map(|b| {
            let com = b.center_of_mass();
            Vec3::new(com.x, com.y, com.z)
        })
    }

    fn move_position(&mut self, entity: Entity, target: Vec3) {
        if let Some(body) = self.get_body_mut(entity) {
            if body.is_kinematic() {
                let mut pos = *body.next_position();
                pos.translation = vec3_to_rapier(target);
                body.set_next_kinematic_position(pos);
            }
        }
    }

    fn move_rotation(&mut self, entity: Entity, target: Quat) {
        if let Some(body) = self.get_body_mut(entity) {
            if body.is_kinematic() {
                let mut pos = *body.next_position();
                pos.rotation = quat_to_rapier(target);
                body.set_next_kinematic_position(pos);
            }
        }
    }

    fn body_pose(&self, entity: Entity) -> Option<(Vec3, Quat)> {
        self.get_body(entity)
            .map(|body| isometry_from_rapier(body.position()))
    }

    fn apply_force_entry(&mut self, entry: &ForceEntry3D) {
        match entry {
            ForceEntry3D::Force { entity, force } => {
                if let Some(body) = self.get_body_mut(*entity) {
                    body.add_force(vec3_to_rapier(*force), true);
                }
            }
            ForceEntry3D::Impulse { entity, impulse } => {
                if let Some(body) = self.get_body_mut(*entity) {
                    body.apply_impulse(vec3_to_rapier(*impulse), true);
                }
            }
            ForceEntry3D::Torque { entity, torque } => {
                if let Some(body) = self.get_body_mut(*entity) {
                    body.add_torque(vec3_to_rapier(*torque), true);
                }
            }
            ForceEntry3D::TorqueImpulse { entity, impulse } => {
                if let Some(body) = self.get_body_mut(*entity) {
                    body.apply_torque_impulse(vec3_to_rapier(*impulse), true);
                }
            }
            ForceEntry3D::ForceAtPoint {
                entity,
                force,
                point,
            } => {
                if let Some(body) = self.get_body_mut(*entity) {
                    body.add_force_at_point(
                        vec3_to_rapier(*force),
                        Vector::new(point.x, point.y, point.z),
                        true,
                    );
                }
            }
            ForceEntry3D::ImpulseAtPoint {
                entity,
                impulse,
                point,
            } => {
                if let Some(body) = self.get_body_mut(*entity) {
                    body.apply_impulse_at_point(
                        vec3_to_rapier(*impulse),
                        Vector::new(point.x, point.y, point.z),
                        true,
                    );
                }
            }
        }
    }

    fn step(&mut self, config: &Physics3DConfig) {
        let gravity = vec3_to_rapier(config.gravity);

        let validated = config.validated();
        self.integration_parameters.dt = validated.fixed_timestep;
        self.integration_parameters.num_solver_iterations = validated.velocity_iterations as usize;
        self.integration_parameters
            .num_internal_stabilization_iterations = validated.position_iterations as usize;
        self.integration_parameters.max_ccd_substeps = if validated.ccd_enabled { 1 } else { 0 };
        // Sleep thresholds (linear_sleep_threshold / angular_sleep_threshold /
        // sleep_time_threshold) are applied per-body via RigidBodyActivation in
        // physics_sync. Rapier 0.32 does not expose global sleep threshold fields
        // on IntegrationParameters.
        self.step_simulation(&gravity);
    }

    fn sync_joint(
        &mut self,
        joint_entity: Entity,
        body_a: Entity,
        body_b: Entity,
        joint: &Joint3D,
    ) {
        let body_a_handle = match self.lookup_body(body_a) {
            Some(h) => h,
            None => return,
        };
        let body_b_handle = match self.lookup_body(body_b) {
            Some(h) => h,
            None => return,
        };

        let mut rapier_joint = build_rapier_joint(joint);
        rapier_joint.contacts_enabled = joint.enable_collision;

        self.insert_joint(joint_entity, body_a_handle, body_b_handle, rapier_joint);
    }

    fn joint_break_magnitudes(&self, joint_entity: Entity, inv_dt: f32) -> Option<(f32, f32)> {
        let handle = self.lookup_joint(joint_entity)?;
        let impulse_joint = self.impulse_joint_set.get(handle)?;

        // SpatialVector is [f32; 6]: [ang_x, ang_y, ang_z, lin_x, lin_y, lin_z]
        let impulses = impulse_joint.impulses;
        let force_mag = Vec3::new(impulses[3], impulses[4], impulses[5]).length() * inv_dt;
        let torque_mag = Vec3::new(impulses[0], impulses[1], impulses[2]).length() * inv_dt;
        Some((force_mag, torque_mag))
    }

    fn remove_joint(&mut self, entity: Entity) {
        if let Some(handle) = self.entity_to_joint.remove(&entity) {
            self.impulse_joint_set.remove(handle, true);
        }
    }

    fn drain_collision_events(&mut self) -> Vec<CollisionEvent3D> {
        self.drain_collision_events()
    }

    fn drain_trigger_events(&mut self) -> Vec<TriggerEvent3D> {
        self.drain_trigger_events()
    }

    fn collision_events(&self) -> &[CollisionEvent3D] {
        RapierBackend3D::collision_events(self)
    }

    fn trigger_events(&self) -> &[TriggerEvent3D] {
        RapierBackend3D::trigger_events(self)
    }

    fn raycast(
        &self,
        origin: Vec3,
        direction: Vec3,
        max_distance: f32,
        layer_mask: u32,
    ) -> Option<PhysicsHit3D> {
        self.raycast(origin, direction, max_distance, layer_mask)
    }

    fn raycast_query(
        &self,
        origin: Vec3,
        direction: Vec3,
        max_distance: f32,
        query: PhysicsQueryFilter3D,
    ) -> Option<PhysicsHit3D> {
        self.raycast_query(origin, direction, max_distance, query)
    }

    fn raycast_all(
        &self,
        origin: Vec3,
        direction: Vec3,
        max_distance: f32,
        layer_mask: u32,
    ) -> Vec<PhysicsHit3D> {
        self.raycast_all(origin, direction, max_distance, layer_mask)
    }

    fn raycast_all_query(
        &self,
        origin: Vec3,
        direction: Vec3,
        max_distance: f32,
        query: PhysicsQueryFilter3D,
    ) -> Vec<PhysicsHit3D> {
        self.raycast_all_query(origin, direction, max_distance, query)
    }

    fn shapecast(
        &self,
        shape: &QueryShape3D,
        origin: Vec3,
        direction: Vec3,
        max_distance: f32,
        layer_mask: u32,
    ) -> Option<PhysicsHit3D> {
        self.shapecast(shape, origin, direction, max_distance, layer_mask)
    }

    #[allow(clippy::too_many_arguments)]
    fn shapecast_query(
        &self,
        shape: &QueryShape3D,
        origin: Vec3,
        rotation: Quat,
        direction: Vec3,
        max_distance: f32,
        query: PhysicsQueryFilter3D,
    ) -> Option<PhysicsHit3D> {
        self.shapecast_query(shape, origin, rotation, direction, max_distance, query)
    }

    fn depenetration(
        &self,
        shape: &QueryShape3D,
        origin: Vec3,
        rotation: Quat,
        skin_width: f32,
        layer_mask: u32,
    ) -> Vec3 {
        self.depenetration(shape, origin, rotation, skin_width, layer_mask)
    }

    fn overlap_sphere(&self, center: Vec3, radius: f32, layer_mask: u32) -> Vec<OverlapHit3D> {
        self.overlap_sphere(center, radius, layer_mask)
    }

    fn overlap_sphere_query(
        &self,
        center: Vec3,
        radius: f32,
        query: PhysicsQueryFilter3D,
    ) -> Vec<OverlapHit3D> {
        self.overlap_sphere_query(center, radius, query)
    }

    fn overlap_box(
        &self,
        center: Vec3,
        half_extents: Vec3,
        rotation: Quat,
        layer_mask: u32,
    ) -> Vec<OverlapHit3D> {
        self.overlap_box(center, half_extents, rotation, layer_mask)
    }

    fn overlap_box_query(
        &self,
        center: Vec3,
        half_extents: Vec3,
        rotation: Quat,
        query: PhysicsQueryFilter3D,
    ) -> Vec<OverlapHit3D> {
        self.overlap_box_query(center, half_extents, rotation, query)
    }

    fn overlap_capsule_query(
        &self,
        center: Vec3,
        half_height: f32,
        radius: f32,
        rotation: Quat,
        query: PhysicsQueryFilter3D,
    ) -> Vec<OverlapHit3D> {
        self.overlap_capsule_query(center, half_height, radius, rotation, query)
    }

    fn point_inside(&self, point: Vec3, layer_mask: u32) -> Vec<OverlapHit3D> {
        self.point_inside(point, layer_mask)
    }

    fn as_any(&self) -> &dyn Any {
        self
    }

    fn as_any_mut(&mut self) -> &mut dyn Any {
        self
    }
}

/// Apply a mass override by zeroing collider densities and setting the exact
/// desired mass via `set_additional_mass`. This supports both increasing and
/// reducing mass below the auto-computed value.
fn apply_mass_override(
    mass_override: Option<f32>,
    body_handle: RigidBodyHandle,
    backend: &mut RapierBackend3D,
) {
    let Some(desired_mass) = mass_override else {
        return;
    };

    // Collect collider handles first to avoid overlapping borrows.
    let collider_handles: SmallVec<[ColliderHandle; 4]> = backend
        .rigid_body_set
        .get(body_handle)
        .map(|b| b.colliders().iter().copied().collect())
        .unwrap_or_default();

    // Zero all collider densities so auto-computed mass becomes ~0.
    for ch in &collider_handles {
        if let Some(col) = backend.collider_set.get_mut(*ch) {
            col.set_density(0.0);
        }
    }

    // Recompute mass properties (now ~0) and set exact desired mass.
    if let Some(body) = backend.rigid_body_set.get_mut(body_handle) {
        body.recompute_mass_properties_from_colliders(&backend.collider_set);
        body.set_additional_mass(desired_mass.max(0.0), false);
    }
}

pub fn body_type_to_rapier(bt: BodyType) -> RigidBodyType {
    match bt {
        BodyType::Dynamic => RigidBodyType::Dynamic,
        BodyType::Kinematic => RigidBodyType::KinematicPositionBased,
        BodyType::Static => RigidBodyType::Fixed,
    }
}

pub fn build_rapier_body(
    rb: &Rigidbody3D,
    transform: &GlobalTransform3D,
    config: &Physics3DConfig,
) -> RigidBody {
    let builder = match rb.body_type {
        BodyType::Dynamic => RigidBodyBuilder::dynamic(),
        BodyType::Kinematic => RigidBodyBuilder::kinematic_position_based(),
        BodyType::Static => RigidBodyBuilder::fixed(),
    };

    let iso = isometry_to_rapier(transform.position, transform.rotation);

    let mut body = builder
        .pose(iso)
        .gravity_scale(rb.gravity_scale)
        .linear_damping(rb.linear_damping)
        .angular_damping(rb.angular_damping)
        .enabled_translations(
            !rb.freeze_position.x,
            !rb.freeze_position.y,
            !rb.freeze_position.z,
        )
        .enabled_rotations(
            !rb.freeze_rotation.x,
            !rb.freeze_rotation.y,
            !rb.freeze_rotation.z,
        )
        .ccd_enabled(rb.ccd_enabled)
        .build();

    body.activation_mut().normalized_linear_threshold = config.linear_sleep_threshold;
    body.activation_mut().angular_threshold = config.angular_sleep_threshold;

    body
}

pub fn build_rapier_collider(
    collider: &EcsCollider,
    props: Option<&ColliderProps3D>,
    layers: Option<&Layers3D>,
    collision_matrix: &CollisionMatrix3D,
) -> Collider {
    build_rapier_collider_inner(collider, props, layers, collision_matrix, false)
}

fn build_rapier_collider_inner(
    collider: &EcsCollider,
    props: Option<&ColliderProps3D>,
    layers: Option<&Layers3D>,
    collision_matrix: &CollisionMatrix3D,
    force_convex_decomposition: bool,
) -> Collider {
    let builder = match collider {
        EcsCollider::Sphere { radius } => ColliderBuilder::ball(*radius),
        EcsCollider::Box { half_extents } => {
            ColliderBuilder::cuboid(half_extents.x, half_extents.y, half_extents.z)
        }
        EcsCollider::Capsule {
            half_height,
            radius,
        } => ColliderBuilder::capsule_y(*half_height, *radius),
        EcsCollider::Cylinder {
            half_height,
            radius,
        } => ColliderBuilder::cylinder(*half_height, *radius),
        EcsCollider::Cone {
            half_height,
            radius,
        } => ColliderBuilder::cone(*half_height, *radius),
        EcsCollider::ConvexHull { points } => {
            let rapier_points: Vec<Vector> =
                points.iter().map(|p| Vector::new(p.x, p.y, p.z)).collect();
            ColliderBuilder::convex_hull(&rapier_points)
                .unwrap_or_else(|| ColliderBuilder::ball(0.5))
        }
        EcsCollider::TriMesh { vertices, indices } => {
            let rapier_verts: Vec<Vector> = vertices
                .iter()
                .map(|v| Vector::new(v.x, v.y, v.z))
                .collect();
            if force_convex_decomposition {
                ColliderBuilder::convex_decomposition(&rapier_verts, indices)
            } else {
                ColliderBuilder::trimesh(rapier_verts, indices.clone())
                    .unwrap_or_else(|_| ColliderBuilder::ball(0.5))
            }
        }
        EcsCollider::Heightfield { heights, scale } => {
            let nrows = heights.len();
            let ncols = if nrows > 0 { heights[0].len() } else { 0 };
            let flat: Vec<f32> = heights.iter().flat_map(|row| row.iter().copied()).collect();
            let array = Array2::new(nrows, ncols, flat);
            ColliderBuilder::heightfield(array, Vector::new(scale.x, scale.y, scale.z))
        }
    };

    let builder = if let Some(props) = props {
        let offset = vec3_to_rapier(props.offset);
        builder
            .sensor(props.is_trigger)
            .density(props.density)
            .friction(props.material.friction)
            .restitution(props.material.restitution)
            .contact_skin(props.contact_skin)
            .translation(offset)
    } else {
        builder
    };

    let builder = if let Some(layers) = layers {
        let membership = Group::from_bits_retain(layers.bits);
        let filter_bits = collision_matrix.compute_filter_mask(layers.bits);
        let filter = Group::from_bits_retain(filter_bits);
        builder.collision_groups(InteractionGroups::new(
            membership,
            filter,
            InteractionTestMode::And,
        ))
    } else {
        builder
    };

    builder.build()
}

pub fn build_rapier_joint(joint: &Joint3D) -> GenericJoint {
    let anchor_a = vec3_to_rapier(joint.anchor_a);
    let anchor_b = vec3_to_rapier(joint.anchor_b);

    match &joint.joint_type {
        JointType3D::Fixed => GenericJointBuilder::new(JointAxesMask::LOCKED_FIXED_AXES)
            .local_anchor1(anchor_a)
            .local_anchor2(anchor_b)
            .build(),
        JointType3D::Revolute {
            axis,
            limits,
            motor,
        } => {
            let axis_v = vec3_to_rapier(*axis);
            let mut j = RevoluteJoint::new(axis_v);
            j.set_local_anchor1(anchor_a);
            j.set_local_anchor2(anchor_b);
            if let Some((min, max)) = limits {
                j.set_limits([*min, *max]);
            }
            if let Some(m) = motor {
                j.set_motor(m.target_position, m.target_velocity, m.stiffness, m.damping);
                j.set_motor_max_force(m.max_force);
            }
            j.data
        }
        JointType3D::Prismatic {
            axis,
            limits,
            motor,
        } => {
            let axis_v = vec3_to_rapier(*axis);
            let mut j = PrismaticJoint::new(axis_v);
            j.set_local_anchor1(anchor_a);
            j.set_local_anchor2(anchor_b);
            if let Some((min, max)) = limits {
                j.set_limits([*min, *max]);
            }
            if let Some(m) = motor {
                j.set_motor(m.target_position, m.target_velocity, m.stiffness, m.damping);
                j.set_motor_max_force(m.max_force);
            }
            j.data
        }
        JointType3D::Spherical {
            swing_limit,
            twist_limits,
        } => {
            let mut j = SphericalJoint::new();
            j.set_local_anchor1(anchor_a);
            j.set_local_anchor2(anchor_b);
            if let Some(limit) = swing_limit {
                j.data.set_limits(JointAxis::AngY, [-*limit, *limit]);
                j.data.set_limits(JointAxis::AngZ, [-*limit, *limit]);
            }
            if let Some((min, max)) = twist_limits {
                j.data.set_limits(JointAxis::AngX, [*min, *max]);
            }
            j.data
        }
        JointType3D::Generic {
            locked_axes,
            linear_limits,
            angular_limits,
            motors,
        } => {
            let rapier_locked = rapier_axes_from_mask(*locked_axes);
            let mut j = GenericJointBuilder::new(rapier_locked)
                .local_anchor1(anchor_a)
                .local_anchor2(anchor_b)
                .build();

            let lin_axes = [JointAxis::LinX, JointAxis::LinY, JointAxis::LinZ];
            let ang_axes = [JointAxis::AngX, JointAxis::AngY, JointAxis::AngZ];

            for (i, axis) in lin_axes.iter().enumerate() {
                if let Some((min, max)) = linear_limits[i] {
                    j.set_limits(*axis, [min, max]);
                }
            }
            for (i, axis) in ang_axes.iter().enumerate() {
                if let Some((min, max)) = angular_limits[i] {
                    j.set_limits(*axis, [min, max]);
                }
            }

            let all_axes = [
                JointAxis::LinX,
                JointAxis::LinY,
                JointAxis::LinZ,
                JointAxis::AngX,
                JointAxis::AngY,
                JointAxis::AngZ,
            ];
            for (i, axis) in all_axes.iter().enumerate() {
                if let Some(m) = &motors[i] {
                    j.set_motor(
                        *axis,
                        m.target_position,
                        m.target_velocity,
                        m.stiffness,
                        m.damping,
                    );
                    j.set_motor_max_force(*axis, m.max_force);
                }
            }

            j
        }
        JointType3D::Rope {
            min_distance,
            max_distance,
        } => {
            let mut j = RopeJoint::new(*max_distance);
            j.set_local_anchor1(anchor_a);
            j.set_local_anchor2(anchor_b);
            j.data
                .set_limits(JointAxis::LinX, [*min_distance, *max_distance]);
            j.data
        }
        JointType3D::Spring {
            rest_length,
            stiffness,
            damping,
        } => {
            let mut j = SpringJoint::new(*rest_length, *stiffness, *damping);
            j.set_local_anchor1(anchor_a);
            j.set_local_anchor2(anchor_b);
            j.data
        }
    }
}

fn rapier_axes_from_mask(mask: JointAxesMask3D) -> JointAxesMask {
    use rapier3d::prelude::JointAxesMask as R;
    use JointAxesMask3D as E;

    let mut result = R::empty();
    if mask.contains(E::LIN_X) {
        result |= R::LIN_X;
    }
    if mask.contains(E::LIN_Y) {
        result |= R::LIN_Y;
    }
    if mask.contains(E::LIN_Z) {
        result |= R::LIN_Z;
    }
    if mask.contains(E::ANG_X) {
        result |= R::ANG_X;
    }
    if mask.contains(E::ANG_Y) {
        result |= R::ANG_Y;
    }
    if mask.contains(E::ANG_Z) {
        result |= R::ANG_Z;
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    fn make_dynamic_body() -> RigidBody {
        RigidBodyBuilder::dynamic().build()
    }

    fn make_static_body() -> RigidBody {
        RigidBodyBuilder::fixed().build()
    }

    fn make_ball_collider(radius: f32) -> Collider {
        ColliderBuilder::ball(radius).build()
    }

    #[test]
    fn new_world_is_empty() {
        let world = RapierBackend3D::new();
        assert_eq!(world.body_count(), 0);
        assert_eq!(world.collider_count(), 0);
    }

    #[test]
    fn insert_body_creates_mapping() {
        let mut world = RapierBackend3D::new();
        let entity = Entity::new(1, 1);
        let body = make_dynamic_body();
        let handle = world.insert_body(entity, body);
        assert_eq!(world.body_count(), 1);
        assert_eq!(world.lookup_body(entity), Some(handle));
        assert_eq!(world.lookup_entity_by_body(handle), Some(entity));
    }

    #[test]
    fn insert_collider_creates_mapping() {
        let mut world = RapierBackend3D::new();
        let body_entity = Entity::new(1, 1);
        let collider_entity = Entity::new(2, 1);
        let body_handle = world.insert_body(body_entity, make_dynamic_body());
        let collider_handle =
            world.insert_collider(collider_entity, make_ball_collider(1.0), body_handle);
        assert_eq!(world.collider_count(), 1);
        assert_eq!(
            world.lookup_collider(collider_entity),
            Some(collider_handle)
        );
        assert_eq!(
            world.lookup_entity_by_collider(collider_handle),
            Some(collider_entity)
        );
    }

    #[test]
    fn insert_standalone_collider() {
        let mut world = RapierBackend3D::new();
        let entity = Entity::new(1, 1);
        let handle = world.insert_collider_standalone(entity, make_ball_collider(2.0));
        assert_eq!(world.collider_count(), 1);
        assert_eq!(world.lookup_collider(entity), Some(handle));
    }

    #[test]
    fn remove_body_cleans_up_mappings() {
        let mut world = RapierBackend3D::new();
        let body_entity = Entity::new(1, 1);
        let collider_entity = Entity::new(2, 1);
        let body_handle = world.insert_body(body_entity, make_dynamic_body());
        world.insert_collider(collider_entity, make_ball_collider(1.0), body_handle);

        world.remove_body(body_entity);
        assert_eq!(world.body_count(), 0);
        assert_eq!(world.collider_count(), 0);
        assert!(world.lookup_body(body_entity).is_none());
        assert!(world.lookup_collider(collider_entity).is_none());
    }

    #[test]
    fn remove_collider_only() {
        let mut world = RapierBackend3D::new();
        let body_entity = Entity::new(1, 1);
        let collider_entity = Entity::new(2, 1);
        let body_handle = world.insert_body(body_entity, make_dynamic_body());
        world.insert_collider(collider_entity, make_ball_collider(1.0), body_handle);

        world.remove_collider(collider_entity);
        assert_eq!(world.body_count(), 1);
        assert_eq!(world.collider_count(), 0);
        assert!(world.lookup_body(body_entity).is_some());
    }

    #[test]
    fn remove_nonexistent_body_is_noop() {
        let mut world = RapierBackend3D::new();
        let entity = Entity::new(99, 1);
        world.remove_body(entity);
        assert_eq!(world.body_count(), 0);
    }

    #[test]
    fn remove_nonexistent_collider_is_noop() {
        let mut world = RapierBackend3D::new();
        let entity = Entity::new(99, 1);
        world.remove_collider(entity);
        assert_eq!(world.collider_count(), 0);
    }

    #[test]
    fn get_body_by_entity() {
        let mut world = RapierBackend3D::new();
        let entity = Entity::new(1, 1);
        world.insert_body(entity, make_dynamic_body());
        assert!(world.get_body(entity).is_some());
        assert!(world.get_body(Entity::new(99, 1)).is_none());
    }

    #[test]
    fn get_body_mut_by_entity() {
        let mut world = RapierBackend3D::new();
        let entity = Entity::new(1, 1);
        world.insert_body(entity, make_dynamic_body());
        let body = world.get_body_mut(entity).unwrap();
        body.set_gravity_scale(0.5, true);
        assert_eq!(world.get_body(entity).unwrap().gravity_scale(), 0.5);
    }

    #[test]
    fn multiple_bodies_coexist() {
        let mut world = RapierBackend3D::new();
        let e1 = Entity::new(1, 1);
        let e2 = Entity::new(2, 1);
        let e3 = Entity::new(3, 1);
        world.insert_body(e1, make_dynamic_body());
        world.insert_body(e2, make_static_body());
        world.insert_body(e3, make_dynamic_body());
        assert_eq!(world.body_count(), 3);

        world.remove_body(e2);
        assert_eq!(world.body_count(), 2);
        assert!(world.lookup_body(e1).is_some());
        assert!(world.lookup_body(e2).is_none());
        assert!(world.lookup_body(e3).is_some());
    }

    #[test]
    fn multiple_colliders_on_one_body() {
        let mut world = RapierBackend3D::new();
        let body_entity = Entity::new(1, 1);
        let c1_entity = Entity::new(2, 1);
        let c2_entity = Entity::new(3, 1);
        let body_handle = world.insert_body(body_entity, make_dynamic_body());
        world.insert_collider(c1_entity, make_ball_collider(1.0), body_handle);
        world.insert_collider(c2_entity, make_ball_collider(0.5), body_handle);
        assert_eq!(world.collider_count(), 2);

        world.remove_body(body_entity);
        assert_eq!(world.collider_count(), 0);
    }

    #[test]
    fn lookup_missing_entities_return_none() {
        let world = RapierBackend3D::new();
        let entity = Entity::new(1, 1);
        assert!(world.lookup_body(entity).is_none());
        assert!(world.lookup_collider(entity).is_none());
    }

    #[test]
    fn default_is_same_as_new() {
        let world = RapierBackend3D::default();
        assert_eq!(world.body_count(), 0);
        assert_eq!(world.collider_count(), 0);
    }

    fn zero_gravity() -> Vector {
        Vector::new(0.0, 0.0, 0.0)
    }

    fn step_world(world: &mut RapierBackend3D, steps: u32) {
        let g = zero_gravity();
        world.integration_parameters.dt = 1.0 / 60.0;
        for _ in 0..steps {
            world.step_simulation(&g);
        }
    }

    fn make_overlapping_world() -> (RapierBackend3D, Entity, Entity) {
        let mut world = RapierBackend3D::new();
        let ea = Entity::new(1, 1);
        let eb = Entity::new(2, 1);

        let body_a = RigidBodyBuilder::dynamic()
            .translation(Vector::new(0.0, 0.0, 0.0))
            .gravity_scale(0.0)
            .build();
        let body_b = RigidBodyBuilder::fixed()
            .translation(Vector::new(0.9, 0.0, 0.0))
            .build();

        let ha = world.insert_body(ea, body_a);
        let hb = world.insert_body(eb, body_b);

        let ca = ColliderBuilder::ball(1.0).restitution(0.0).build();
        let cb = ColliderBuilder::ball(1.0).restitution(0.0).build();
        world.insert_collider(ea, ca, ha);
        world.insert_collider(eb, cb, hb);

        (world, ea, eb)
    }

    #[test]
    fn collision_event_generated_for_overlapping_bodies() {
        let (mut world, ea, eb) = make_overlapping_world();
        step_world(&mut world, 3);
        let events = world.drain_collision_events();
        assert!(
            !events.is_empty(),
            "expected at least one collision event for overlapping bodies"
        );
        let has_pair = events.iter().any(|e| {
            (e.entity_a == ea && e.entity_b == eb) || (e.entity_a == eb && e.entity_b == ea)
        });
        assert!(
            has_pair,
            "collision event should involve the two overlapping entities"
        );
    }

    #[test]
    fn drain_collision_events_clears_buffer() {
        let (mut world, _, _) = make_overlapping_world();
        step_world(&mut world, 3);
        let first = world.drain_collision_events();
        assert!(!first.is_empty());
        let second = world.drain_collision_events();
        assert!(second.is_empty(), "drain should clear the buffer");
    }

    #[test]
    fn drain_trigger_events_clears_buffer() {
        let mut world = RapierBackend3D::new();
        let ea = Entity::new(1, 1);
        let eb = Entity::new(2, 1);

        let ha = world.insert_body(
            ea,
            RigidBodyBuilder::dynamic()
                .gravity_scale(0.0)
                .translation(Vector::new(0.0, 0.0, 0.0))
                .build(),
        );
        let hb = world.insert_body(
            eb,
            RigidBodyBuilder::fixed()
                .translation(Vector::new(0.5, 0.0, 0.0))
                .build(),
        );

        world.insert_collider(ea, ColliderBuilder::ball(1.0).sensor(true).build(), ha);
        world.insert_collider(eb, ColliderBuilder::ball(1.0).sensor(true).build(), hb);

        step_world(&mut world, 2);
        let first = world.drain_trigger_events();
        assert!(!first.is_empty(), "should have trigger enter events");
        let second = world.drain_trigger_events();
        assert!(second.is_empty(), "drain should clear the buffer");
    }

    #[test]
    fn collision_enter_only_fires_once() {
        let (mut world, _, _) = make_overlapping_world();

        step_world(&mut world, 2);
        let first_events = world.drain_collision_events();
        let enter_count = first_events
            .iter()
            .filter(|e| e.kind == CollisionEventKind3D::Enter)
            .count();
        assert!(enter_count >= 1, "expected at least one Enter event");

        step_world(&mut world, 2);
        let second_events = world.drain_collision_events();
        let second_enter_count = second_events
            .iter()
            .filter(|e| e.kind == CollisionEventKind3D::Enter)
            .count();
        assert_eq!(
            second_enter_count, 0,
            "Enter event should only fire once while contact is sustained"
        );
        let stay_count = second_events
            .iter()
            .filter(|e| e.kind == CollisionEventKind3D::Stay)
            .count();
        assert!(
            stay_count >= 1,
            "Stay events should fire while contact is sustained"
        );
    }

    fn make_trigger_world() -> (RapierBackend3D, Entity, Entity) {
        let mut world = RapierBackend3D::new();
        let ea = Entity::new(10, 1);
        let eb = Entity::new(11, 1);

        let ha = world.insert_body(
            ea,
            RigidBodyBuilder::dynamic()
                .gravity_scale(0.0)
                .translation(Vector::new(0.0, 0.0, 0.0))
                .build(),
        );
        let hb = world.insert_body(
            eb,
            RigidBodyBuilder::fixed()
                .translation(Vector::new(0.5, 0.0, 0.0))
                .build(),
        );

        world.insert_collider(ea, ColliderBuilder::ball(1.0).sensor(true).build(), ha);
        world.insert_collider(eb, ColliderBuilder::ball(1.0).sensor(true).build(), hb);

        (world, ea, eb)
    }

    #[test]
    fn trigger_enter_event_for_overlapping_triggers() {
        let (mut world, _, _) = make_trigger_world();
        step_world(&mut world, 2);
        let events = world.drain_trigger_events();
        assert!(!events.is_empty(), "expected trigger enter event");
        let enter = events.iter().find(|e| e.kind == TriggerEventKind3D::Enter);
        assert!(enter.is_some(), "should have an Enter trigger event");
    }

    #[test]
    fn trigger_enter_only_fires_once() {
        let (mut world, _, _) = make_trigger_world();

        step_world(&mut world, 2);
        let first = world.drain_trigger_events();
        assert!(!first.is_empty());

        step_world(&mut world, 2);
        let second = world.drain_trigger_events();
        let second_enters: Vec<_> = second
            .iter()
            .filter(|e| e.kind == TriggerEventKind3D::Enter)
            .collect();
        assert!(
            second_enters.is_empty(),
            "Enter should not repeat while overlapping"
        );
    }

    #[test]
    fn collect_events_reuses_pair_scratch_sets() {
        let mut world = RapierBackend3D::new();

        let collision_a = Entity::new(20, 1);
        let collision_b = Entity::new(21, 1);
        let body_a = world.insert_body(
            collision_a,
            RigidBodyBuilder::dynamic()
                .gravity_scale(0.0)
                .translation(Vector::new(0.0, 0.0, 0.0))
                .build(),
        );
        let body_b = world.insert_body(
            collision_b,
            RigidBodyBuilder::fixed()
                .translation(Vector::new(0.5, 0.0, 0.0))
                .build(),
        );
        world.insert_collider(collision_a, ColliderBuilder::ball(1.0).build(), body_a);
        world.insert_collider(collision_b, ColliderBuilder::ball(1.0).build(), body_b);

        let trigger_a = Entity::new(22, 1);
        let trigger_b = Entity::new(23, 1);
        let trigger_body_a = world.insert_body(
            trigger_a,
            RigidBodyBuilder::dynamic()
                .gravity_scale(0.0)
                .translation(Vector::new(10.0, 0.0, 0.0))
                .build(),
        );
        let trigger_body_b = world.insert_body(
            trigger_b,
            RigidBodyBuilder::fixed()
                .translation(Vector::new(10.5, 0.0, 0.0))
                .build(),
        );
        world.insert_collider(
            trigger_a,
            ColliderBuilder::ball(1.0).sensor(true).build(),
            trigger_body_a,
        );
        world.insert_collider(
            trigger_b,
            ColliderBuilder::ball(1.0).sensor(true).build(),
            trigger_body_b,
        );

        step_world(&mut world, 2);
        assert!(world
            .pending_collision_events
            .iter()
            .any(|event| matches!(event.kind, CollisionEventKind3D::Enter)));
        assert!(world
            .pending_trigger_events
            .iter()
            .any(|event| matches!(event.kind, TriggerEventKind3D::Enter)));
        let collision_scratch_capacity = world.event_collision_pairs_scratch.capacity();
        let trigger_scratch_capacity = world.event_trigger_pairs_scratch.capacity();
        assert!(collision_scratch_capacity >= world.active_collisions.len());
        assert!(trigger_scratch_capacity >= world.active_triggers.len());
        assert!(world.event_collision_pairs_scratch.is_empty());
        assert!(world.event_trigger_pairs_scratch.is_empty());
        world.pending_collision_events.clear();
        world.pending_trigger_events.clear();

        step_world(&mut world, 1);
        assert_eq!(
            world.event_collision_pairs_scratch.capacity(),
            collision_scratch_capacity
        );
        assert_eq!(
            world.event_trigger_pairs_scratch.capacity(),
            trigger_scratch_capacity
        );
        assert!(world.event_collision_pairs_scratch.is_empty());
        assert!(world.event_trigger_pairs_scratch.is_empty());
        assert!(world
            .pending_collision_events
            .iter()
            .any(|event| matches!(event.kind, CollisionEventKind3D::Stay)));
        assert!(world
            .pending_trigger_events
            .iter()
            .any(|event| matches!(event.kind, TriggerEventKind3D::Stay)));
    }

    #[test]
    fn layer_filtering_blocks_non_colliding_layers() {
        let mut world = RapierBackend3D::new();
        let ea = Entity::new(1, 1);
        let eb = Entity::new(2, 1);

        let ha = world.insert_body(
            ea,
            RigidBodyBuilder::dynamic()
                .gravity_scale(0.0)
                .translation(Vector::new(0.0, 0.0, 0.0))
                .build(),
        );
        let hb = world.insert_body(
            eb,
            RigidBodyBuilder::fixed()
                .translation(Vector::new(0.9, 0.0, 0.0))
                .build(),
        );

        let groups_a =
            InteractionGroups::new(Group::GROUP_1, Group::GROUP_1, InteractionTestMode::And);
        let groups_b =
            InteractionGroups::new(Group::GROUP_2, Group::GROUP_2, InteractionTestMode::And);

        world.insert_collider(
            ea,
            ColliderBuilder::ball(1.0)
                .collision_groups(groups_a)
                .build(),
            ha,
        );
        world.insert_collider(
            eb,
            ColliderBuilder::ball(1.0)
                .collision_groups(groups_b)
                .build(),
            hb,
        );

        step_world(&mut world, 5);
        let events = world.drain_collision_events();
        assert!(
            events.is_empty(),
            "non-colliding layers should produce no collision events, got {}",
            events.len()
        );
    }

    #[test]
    fn layer_filtering_allows_colliding_layers() {
        let mut world = RapierBackend3D::new();
        let ea = Entity::new(1, 1);
        let eb = Entity::new(2, 1);

        let ha = world.insert_body(
            ea,
            RigidBodyBuilder::dynamic()
                .gravity_scale(0.0)
                .translation(Vector::new(0.0, 0.0, 0.0))
                .build(),
        );
        let hb = world.insert_body(
            eb,
            RigidBodyBuilder::fixed()
                .translation(Vector::new(0.9, 0.0, 0.0))
                .build(),
        );

        let groups_a =
            InteractionGroups::new(Group::GROUP_1, Group::GROUP_2, InteractionTestMode::And);
        let groups_b =
            InteractionGroups::new(Group::GROUP_2, Group::GROUP_1, InteractionTestMode::And);

        world.insert_collider(
            ea,
            ColliderBuilder::ball(1.0)
                .collision_groups(groups_a)
                .build(),
            ha,
        );
        world.insert_collider(
            eb,
            ColliderBuilder::ball(1.0)
                .collision_groups(groups_b)
                .build(),
            hb,
        );

        step_world(&mut world, 3);
        let events = world.drain_collision_events();
        assert!(
            !events.is_empty(),
            "compatible layers should produce collision events"
        );
    }

    #[test]
    fn pending_events_accessible_without_drain() {
        let (mut world, _, _) = make_overlapping_world();
        step_world(&mut world, 3);
        assert!(
            !world.pending_collision_events.is_empty(),
            "pending_collision_events should be accessible directly"
        );
    }

    #[test]
    fn facade_preserves_neutral_world_observers() {
        let mut world =
            acacia_physics3d::PhysicsWorld3D::from_backend(Box::new(RapierBackend3D::new()));

        assert_eq!(world.body_count(), 0);
        assert_eq!(world.collider_count(), 0);
        assert_eq!(world.joint_count(), 0);
        assert!(world.tracked_entities().is_empty());
        assert!(world.collision_events().is_empty());
        assert!(world.trigger_events().is_empty());

        world.remove_collider(Entity::new(1, 1));
        assert_eq!(world.collider_count(), 0);
    }

    #[test]
    fn event_vector_drains_reuse_pending_event_capacity() {
        let mut world =
            acacia_physics3d::PhysicsWorld3D::from_backend(Box::new(RapierBackend3D::new()));
        let a = Entity::new(1, 1);
        let b = Entity::new(2, 1);

        {
            let backend = world
                .backend_as_any_mut()
                .downcast_mut::<RapierBackend3D>()
                .unwrap();
            backend.pending_collision_events.reserve(4);
            backend.pending_trigger_events.reserve(4);
        }
        world.pending_joint_broken_events.reserve(4);
        let capacities = {
            let backend = world
                .backend_as_any()
                .downcast_ref::<RapierBackend3D>()
                .unwrap();
            (
                backend.pending_collision_events.capacity(),
                backend.pending_trigger_events.capacity(),
                world.pending_joint_broken_events.capacity(),
            )
        };

        {
            let backend = world
                .backend_as_any_mut()
                .downcast_mut::<RapierBackend3D>()
                .unwrap();
            backend.pending_collision_events.push(CollisionEvent3D {
                entity_a: a,
                entity_b: b,
                kind: CollisionEventKind3D::Enter,
                contact_points: SmallVec::new(),
                total_normal_impulse: 0.0,
                total_tangent_impulse: Vec3::ZERO,
            });
            backend.pending_trigger_events.push(TriggerEvent3D {
                entity_a: a,
                entity_b: b,
                kind: TriggerEventKind3D::Enter,
            });
        }
        world
            .pending_joint_broken_events
            .push(acacia_physics3d::JointBrokenEvent3D {
                joint_entity: Entity::new(3, 1),
                body_a: a,
                body_b: b,
                breaking_force: 1.0,
                breaking_torque: 0.0,
            });

        assert_eq!(world.drain_collision_events().len(), 1);
        assert_eq!(world.drain_trigger_events().len(), 1);
        assert_eq!(world.drain_joint_broken_events().len(), 1);

        {
            let backend = world
                .backend_as_any()
                .downcast_ref::<RapierBackend3D>()
                .unwrap();
            assert!(backend.pending_collision_events.is_empty());
            assert!(backend.pending_trigger_events.is_empty());
            assert_eq!(backend.pending_collision_events.capacity(), capacities.0);
            assert_eq!(backend.pending_trigger_events.capacity(), capacities.1);
        }
        assert!(world.pending_joint_broken_events.is_empty());
        assert_eq!(world.pending_joint_broken_events.capacity(), capacities.2);
    }

    use acacia_physics3d::queries::{PhysicsQueryFilter3D, QueryShape3D, QueryTriggerMode3D};
    use glam::Vec3;

    fn make_query_world() -> (RapierBackend3D, Entity) {
        let mut world = RapierBackend3D::new();
        let entity = Entity::new(42, 1);

        let body = RigidBodyBuilder::fixed()
            .translation(Vector::new(0.0, 0.0, 10.0))
            .build();
        let body_handle = world.insert_body(entity, body);
        let collider = ColliderBuilder::ball(1.0).build();
        world.insert_collider(entity, collider, body_handle);

        step_world(&mut world, 1);
        (world, entity)
    }

    #[test]
    fn center_of_mass_returns_world_space_position() {
        let mut world = RapierBackend3D::new();
        let entity = Entity::new(11, 1);
        let body_handle = world.insert_body(
            entity,
            RigidBodyBuilder::dynamic()
                .translation(Vector::new(2.0, 3.0, 4.0))
                .build(),
        );
        world.insert_collider(entity, ColliderBuilder::ball(1.0).build(), body_handle);

        assert_eq!(world.center_of_mass(entity), Some(Vec3::new(2.0, 3.0, 4.0)));
    }

    #[test]
    fn raycast_hit_returns_entity() {
        let (world, entity) = make_query_world();
        let hit = world.raycast(
            Vec3::new(0.0, 0.0, 0.0),
            Vec3::new(0.0, 0.0, 1.0),
            100.0,
            u32::MAX,
        );
        assert!(hit.is_some(), "expected a raycast hit");
        let hit = hit.unwrap();
        assert_eq!(hit.entity, entity);
        assert!(
            hit.distance > 0.0 && hit.distance < 100.0,
            "distance was {}",
            hit.distance
        );
    }

    #[test]
    fn raycast_miss_returns_none() {
        let (world, _) = make_query_world();
        let hit = world.raycast(
            Vec3::new(0.0, 100.0, 0.0),
            Vec3::new(1.0, 0.0, 0.0),
            100.0,
            u32::MAX,
        );
        assert!(
            hit.is_none(),
            "expected no hit for ray aimed away from body"
        );
    }

    #[test]
    fn raycast_returns_closer_hit_first() {
        let mut world = RapierBackend3D::new();
        let e_near = Entity::new(10, 1);
        let e_far = Entity::new(11, 1);

        let near_body = RigidBodyBuilder::fixed()
            .translation(Vector::new(0.0, 0.0, 5.0))
            .build();
        let far_body = RigidBodyBuilder::fixed()
            .translation(Vector::new(0.0, 0.0, 15.0))
            .build();
        let near_handle = world.insert_body(e_near, near_body);
        let far_handle = world.insert_body(e_far, far_body);
        world.insert_collider(e_near, ColliderBuilder::ball(0.5).build(), near_handle);
        world.insert_collider(e_far, ColliderBuilder::ball(0.5).build(), far_handle);

        step_world(&mut world, 1);

        let hit = world.raycast(Vec3::ZERO, Vec3::Z, 100.0, u32::MAX);
        assert!(hit.is_some());
        let hit = hit.unwrap();
        assert_eq!(hit.entity, e_near, "first hit should be the closer body");
    }

    #[test]
    fn raycast_all_returns_multiple_hits() {
        let mut world = RapierBackend3D::new();
        let e1 = Entity::new(10, 1);
        let e2 = Entity::new(11, 1);

        let body1 = RigidBodyBuilder::fixed()
            .translation(Vector::new(0.0, 0.0, 5.0))
            .build();
        let body2 = RigidBodyBuilder::fixed()
            .translation(Vector::new(0.0, 0.0, 15.0))
            .build();
        let h1 = world.insert_body(e1, body1);
        let h2 = world.insert_body(e2, body2);
        world.insert_collider(e1, ColliderBuilder::ball(0.5).build(), h1);
        world.insert_collider(e2, ColliderBuilder::ball(0.5).build(), h2);

        step_world(&mut world, 1);

        let hits = world.raycast_all(Vec3::ZERO, Vec3::Z, 100.0, u32::MAX);
        assert_eq!(hits.len(), 2, "expected two hits, got {}", hits.len());
        assert!(
            hits[0].distance <= hits[1].distance,
            "hits should be sorted by distance"
        );
    }

    #[test]
    fn raycast_query_trigger_modes_filter_sensors() {
        let mut world = RapierBackend3D::new();
        let sensor_entity = Entity::new(20, 1);
        let solid_entity = Entity::new(21, 1);

        let sensor_body = RigidBodyBuilder::fixed()
            .translation(Vector::new(0.0, 0.0, 5.0))
            .build();
        let solid_body = RigidBodyBuilder::fixed()
            .translation(Vector::new(0.0, 0.0, 10.0))
            .build();
        let sensor_handle = world.insert_body(sensor_entity, sensor_body);
        let solid_handle = world.insert_body(solid_entity, solid_body);

        world.insert_collider(
            sensor_entity,
            ColliderBuilder::ball(0.5).sensor(true).build(),
            sensor_handle,
        );
        world.insert_collider(
            solid_entity,
            ColliderBuilder::ball(0.5).build(),
            solid_handle,
        );

        step_world(&mut world, 1);

        let trigger_only = world
            .raycast_query(
                Vec3::ZERO,
                Vec3::Z,
                100.0,
                PhysicsQueryFilter3D {
                    trigger_mode: QueryTriggerMode3D::Only,
                    ..PhysicsQueryFilter3D::default()
                },
            )
            .expect("expected sensor hit");
        assert_eq!(trigger_only.entity, sensor_entity);

        let trigger_ignored = world
            .raycast_query(
                Vec3::ZERO,
                Vec3::Z,
                100.0,
                PhysicsQueryFilter3D {
                    trigger_mode: QueryTriggerMode3D::Ignore,
                    ..PhysicsQueryFilter3D::default()
                },
            )
            .expect("expected solid hit");
        assert_eq!(trigger_ignored.entity, solid_entity);
    }

    #[test]
    fn raycast_query_ignore_entity_skips_ignored_body() {
        let mut world = RapierBackend3D::new();
        let near_entity = Entity::new(22, 1);
        let far_entity = Entity::new(23, 1);

        let near_body = RigidBodyBuilder::fixed()
            .translation(Vector::new(0.0, 0.0, 5.0))
            .build();
        let far_body = RigidBodyBuilder::fixed()
            .translation(Vector::new(0.0, 0.0, 10.0))
            .build();
        let near_handle = world.insert_body(near_entity, near_body);
        let far_handle = world.insert_body(far_entity, far_body);
        world.insert_collider(near_entity, ColliderBuilder::ball(0.5).build(), near_handle);
        world.insert_collider(far_entity, ColliderBuilder::ball(0.5).build(), far_handle);
        step_world(&mut world, 1);

        let hit = world
            .raycast_query(
                Vec3::ZERO,
                Vec3::Z,
                100.0,
                PhysicsQueryFilter3D {
                    ignore_entity: Some(near_entity),
                    ..PhysicsQueryFilter3D::default()
                },
            )
            .expect("expected far body hit after ignoring near body");

        assert_eq!(hit.entity, far_entity);
    }

    #[test]
    fn raycast_query_hit_backfaces_controls_trimesh_backfaces() {
        let mut world = RapierBackend3D::new();
        let entity = Entity::new(24, 1);
        let body = RigidBodyBuilder::fixed().build();
        let body_handle = world.insert_body(entity, body);
        let collider = ColliderBuilder::trimesh(
            vec![
                Vector::new(-1.0, -1.0, 5.0),
                Vector::new(1.0, -1.0, 5.0),
                Vector::new(0.0, 1.0, 5.0),
            ],
            vec![[0, 1, 2]],
        )
        .expect("valid test triangle mesh")
        .build();
        world.insert_collider(entity, collider, body_handle);
        step_world(&mut world, 1);

        let backface_filtered = world.raycast_query(
            Vec3::ZERO,
            Vec3::Z,
            100.0,
            PhysicsQueryFilter3D {
                hit_backfaces: false,
                ..PhysicsQueryFilter3D::default()
            },
        );
        let backface_included = world.raycast_query(
            Vec3::ZERO,
            Vec3::Z,
            100.0,
            PhysicsQueryFilter3D {
                hit_backfaces: true,
                ..PhysicsQueryFilter3D::default()
            },
        );

        assert!(
            backface_filtered.is_none(),
            "ray from the triangle back side should be filtered"
        );
        assert_eq!(backface_included.unwrap().entity, entity);
    }

    #[test]
    fn shapecast_hit_returns_entity() {
        let (world, entity) = make_query_world();
        let shape = QueryShape3D::Sphere { radius: 0.5 };
        let hit = world.shapecast(&shape, Vec3::ZERO, Vec3::Z, 100.0, u32::MAX);
        assert!(hit.is_some(), "expected a shapecast hit");
        assert_eq!(hit.unwrap().entity, entity);
    }

    #[test]
    fn overlap_sphere_finds_body() {
        let (world, entity) = make_query_world();
        let hits = world.overlap_sphere(Vec3::new(0.0, 0.0, 10.0), 0.5, u32::MAX);
        assert!(!hits.is_empty(), "expected overlap hit at body center");
        assert!(hits.iter().any(|h| h.entity == entity));
    }

    #[test]
    fn overlap_sphere_misses_distant_body() {
        let (world, _) = make_query_world();
        let hits = world.overlap_sphere(Vec3::new(100.0, 100.0, 100.0), 0.1, u32::MAX);
        assert!(hits.is_empty(), "expected no overlap hit far from any body");
    }

    #[test]
    fn overlap_query_trigger_modes_filter_sensors() {
        let mut world = RapierBackend3D::new();
        let sensor_entity = Entity::new(25, 1);
        let solid_entity = Entity::new(26, 1);

        let sensor_handle = world.insert_body(sensor_entity, RigidBodyBuilder::fixed().build());
        let solid_handle = world.insert_body(solid_entity, RigidBodyBuilder::fixed().build());
        world.insert_collider(
            sensor_entity,
            ColliderBuilder::ball(0.5).sensor(true).build(),
            sensor_handle,
        );
        world.insert_collider(
            solid_entity,
            ColliderBuilder::ball(0.5).build(),
            solid_handle,
        );
        step_world(&mut world, 1);

        let triggers = world.overlap_sphere_query(
            Vec3::ZERO,
            1.0,
            PhysicsQueryFilter3D {
                trigger_mode: QueryTriggerMode3D::Only,
                ..PhysicsQueryFilter3D::default()
            },
        );
        assert_eq!(triggers.len(), 1);
        assert_eq!(triggers[0].entity, sensor_entity);

        let solids = world.overlap_sphere_query(
            Vec3::ZERO,
            1.0,
            PhysicsQueryFilter3D {
                trigger_mode: QueryTriggerMode3D::Ignore,
                ..PhysicsQueryFilter3D::default()
            },
        );
        assert_eq!(solids.len(), 1);
        assert_eq!(solids[0].entity, solid_entity);
    }

    #[test]
    fn overlap_query_ignore_entity_skips_ignored_body() {
        let mut world = RapierBackend3D::new();
        let ignored = Entity::new(27, 1);
        let included = Entity::new(28, 1);

        let ignored_handle = world.insert_body(ignored, RigidBodyBuilder::fixed().build());
        let included_handle = world.insert_body(included, RigidBodyBuilder::fixed().build());
        world.insert_collider(ignored, ColliderBuilder::ball(0.5).build(), ignored_handle);
        world.insert_collider(
            included,
            ColliderBuilder::ball(0.5).build(),
            included_handle,
        );
        step_world(&mut world, 1);

        let hits = world.overlap_sphere_query(
            Vec3::ZERO,
            1.0,
            PhysicsQueryFilter3D {
                ignore_entity: Some(ignored),
                ..PhysicsQueryFilter3D::default()
            },
        );

        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].entity, included);
    }

    #[test]
    fn overlap_box_finds_body() {
        let (world, entity) = make_query_world();
        let hits = world.overlap_box(
            Vec3::new(0.0, 0.0, 10.0),
            Vec3::splat(2.0),
            glam::Quat::IDENTITY,
            u32::MAX,
        );
        assert!(!hits.is_empty(), "expected overlap hit");
        assert!(hits.iter().any(|h| h.entity == entity));
    }

    #[test]
    fn overlap_box_query_uses_rotation() {
        let mut world = RapierBackend3D::new();
        let entity = Entity::new(50, 1);
        let body = RigidBodyBuilder::fixed()
            .translation(Vector::new(1.0, 1.0, 0.0))
            .build();
        let body_handle = world.insert_body(entity, body);
        world.insert_collider(entity, ColliderBuilder::ball(0.05).build(), body_handle);
        step_world(&mut world, 1);

        let query = PhysicsQueryFilter3D::default();
        let unrotated =
            world.overlap_box_query(Vec3::ZERO, Vec3::new(1.5, 0.2, 0.2), Quat::IDENTITY, query);
        assert!(unrotated.is_empty(), "unrotated narrow box should miss");

        let rotated = world.overlap_box_query(
            Vec3::ZERO,
            Vec3::new(1.5, 0.2, 0.2),
            Quat::from_rotation_z(std::f32::consts::FRAC_PI_4),
            query,
        );
        assert!(
            rotated.iter().any(|h| h.entity == entity),
            "rotated narrow box should hit the diagonal body"
        );
    }

    #[test]
    fn overlap_capsule_query_returns_all_rotated_hits() {
        let mut world = RapierBackend3D::new();
        let left = Entity::new(60, 1);
        let right = Entity::new(61, 1);

        let left_body = RigidBodyBuilder::fixed()
            .translation(Vector::new(-1.0, 0.0, 0.0))
            .build();
        let right_body = RigidBodyBuilder::fixed()
            .translation(Vector::new(1.0, 0.0, 0.0))
            .build();
        let left_handle = world.insert_body(left, left_body);
        let right_handle = world.insert_body(right, right_body);
        world.insert_collider(left, ColliderBuilder::ball(0.1).build(), left_handle);
        world.insert_collider(right, ColliderBuilder::ball(0.1).build(), right_handle);

        step_world(&mut world, 1);

        let hits = world.overlap_capsule_query(
            Vec3::ZERO,
            1.25,
            0.2,
            Quat::from_rotation_z(std::f32::consts::FRAC_PI_2),
            PhysicsQueryFilter3D::default(),
        );
        assert!(hits.iter().any(|h| h.entity == left));
        assert!(hits.iter().any(|h| h.entity == right));
    }

    #[test]
    fn point_inside_finds_body() {
        let (world, entity) = make_query_world();
        let hits = world.point_inside(Vec3::new(0.0, 0.0, 10.0), u32::MAX);
        assert!(!hits.is_empty(), "expected point-inside hit at body center");
        assert!(hits.iter().any(|h| h.entity == entity));
    }

    #[test]
    fn point_inside_misses_outside() {
        let (world, _) = make_query_world();
        let hits = world.point_inside(Vec3::new(50.0, 50.0, 50.0), u32::MAX);
        assert!(
            hits.is_empty(),
            "expected no hit for point far from any body"
        );
    }

    fn make_kinematic_body() -> RigidBody {
        RigidBodyBuilder::kinematic_position_based().build()
    }

    #[test]
    fn ccd_disabled_by_default() {
        let body = RigidBodyBuilder::dynamic().build();
        assert!(!body.is_ccd_enabled(), "CCD should be off by default");
    }

    #[test]
    fn ccd_enabled_when_set() {
        let body = RigidBodyBuilder::dynamic().ccd_enabled(true).build();
        assert!(
            body.is_ccd_enabled(),
            "CCD should be on when explicitly enabled"
        );
    }

    #[test]
    fn ccd_synced_to_existing_body_enable() {
        let mut world = RapierBackend3D::new();
        let entity = Entity::new(10, 1);

        let body = RigidBodyBuilder::dynamic().ccd_enabled(false).build();
        world.insert_body(entity, body);

        let body = world.get_body_mut(entity).unwrap();
        body.enable_ccd(true);

        assert!(
            world.get_body(entity).unwrap().is_ccd_enabled(),
            "CCD should be enabled after sync"
        );
    }

    #[test]
    fn ccd_synced_to_existing_body_disable() {
        let mut world = RapierBackend3D::new();
        let entity = Entity::new(11, 1);

        let body = RigidBodyBuilder::dynamic().ccd_enabled(true).build();
        world.insert_body(entity, body);

        let body = world.get_body_mut(entity).unwrap();
        body.enable_ccd(false);

        assert!(
            !world.get_body(entity).unwrap().is_ccd_enabled(),
            "CCD should be disabled after sync"
        );
    }

    #[test]
    fn move_position_moves_kinematic_body() {
        let mut world = RapierBackend3D::new();
        let entity = Entity::new(20, 1);
        world.insert_body(entity, make_kinematic_body());

        let target = Vec3::new(5.0, 10.0, 3.0);
        world.move_position(entity, target);

        let body = world.get_body(entity).unwrap();
        let next_pos = body.next_position().translation;
        assert!(
            (next_pos.x - 5.0).abs() < 1e-5,
            "next x should be 5.0, got {}",
            next_pos.x
        );
        assert!(
            (next_pos.y - 10.0).abs() < 1e-5,
            "next y should be 10.0, got {}",
            next_pos.y
        );
        assert!(
            (next_pos.z - 3.0).abs() < 1e-5,
            "next z should be 3.0, got {}",
            next_pos.z
        );
    }

    #[test]
    fn move_position_is_noop_for_dynamic_body() {
        let mut world = RapierBackend3D::new();
        let entity = Entity::new(21, 1);
        world.insert_body(entity, make_dynamic_body());

        world.move_position(entity, Vec3::new(99.0, 99.0, 99.0));

        let body = world.get_body(entity).unwrap();
        let pos = body.position().translation;
        assert!(
            (pos.x).abs() < 1e-5 && (pos.y).abs() < 1e-5 && (pos.z).abs() < 1e-5,
            "dynamic body position should be unchanged"
        );
    }

    #[test]
    fn move_rotation_rotates_kinematic_body() {
        let mut world = RapierBackend3D::new();
        let entity = Entity::new(22, 1);
        world.insert_body(entity, make_kinematic_body());

        let target = glam::Quat::from_rotation_y(std::f32::consts::FRAC_PI_2);
        world.move_rotation(entity, target);

        let body = world.get_body(entity).unwrap();
        let next_rot = body.next_position().rotation;
        assert!(
            (next_rot.x - target.x).abs() < 1e-5
                && (next_rot.y - target.y).abs() < 1e-5
                && (next_rot.z - target.z).abs() < 1e-5
                && (next_rot.w - target.w).abs() < 1e-5,
            "next rotation should match target"
        );
    }

    #[test]
    fn move_position_and_rotation_preserve_same_step_target() {
        let mut world = RapierBackend3D::new();
        let entity = Entity::new(23, 1);
        world.insert_body(entity, make_kinematic_body());

        let target_position = Vec3::new(5.0, 10.0, 3.0);
        let target_rotation = glam::Quat::from_rotation_y(std::f32::consts::FRAC_PI_2);
        world.move_position(entity, target_position);
        world.move_rotation(entity, target_rotation);

        let body = world.get_body(entity).unwrap();
        let next = body.next_position();
        assert_eq!(vec3_from_rapier(next.translation), target_position);
        assert!(
            (next.rotation.x - target_rotation.x).abs() < 1e-5
                && (next.rotation.y - target_rotation.y).abs() < 1e-5
                && (next.rotation.z - target_rotation.z).abs() < 1e-5
                && (next.rotation.w - target_rotation.w).abs() < 1e-5,
            "next rotation should match target"
        );
    }

    #[test]
    fn attach_child_collider_to_parent_body() {
        let mut world = RapierBackend3D::new();
        let parent_entity = Entity::new(30, 1);
        let child_entity = Entity::new(31, 1);

        let body_handle = world.insert_body(parent_entity, make_dynamic_body());
        let _ = body_handle;

        let child_collider = ColliderBuilder::ball(0.5).build();
        let result = world.attach_child_collider(child_entity, parent_entity, child_collider);

        assert!(result.is_some(), "attach should succeed when parent exists");
        assert_eq!(world.collider_count(), 1);
        assert!(world.lookup_collider(child_entity).is_some());
    }

    #[test]
    fn attach_child_collider_returns_none_for_missing_parent() {
        let mut world = RapierBackend3D::new();
        let parent_entity = Entity::new(99, 1);
        let child_entity = Entity::new(100, 1);

        let child_collider = ColliderBuilder::ball(0.5).build();
        let result = world.attach_child_collider(child_entity, parent_entity, child_collider);

        assert!(
            result.is_none(),
            "attach should fail when parent does not exist"
        );
    }

    #[test]
    fn compound_parent_and_child_both_have_colliders() {
        let mut world = RapierBackend3D::new();
        let parent_entity = Entity::new(40, 1);
        let child_entity = Entity::new(41, 1);

        let body_handle = world.insert_body(parent_entity, make_dynamic_body());
        world.insert_collider(
            parent_entity,
            ColliderBuilder::ball(1.0).build(),
            body_handle,
        );
        let child_collider = ColliderBuilder::cuboid(0.5, 0.5, 0.5).build();
        world.attach_child_collider(child_entity, parent_entity, child_collider);

        assert_eq!(
            world.collider_count(),
            2,
            "parent and child should each have a collider"
        );
    }

    #[test]
    fn compound_removing_parent_removes_all_colliders() {
        let mut world = RapierBackend3D::new();
        let parent_entity = Entity::new(50, 1);
        let child_entity = Entity::new(51, 1);

        let body_handle = world.insert_body(parent_entity, make_dynamic_body());
        world.insert_collider(
            parent_entity,
            ColliderBuilder::ball(1.0).build(),
            body_handle,
        );
        world.attach_child_collider(
            child_entity,
            parent_entity,
            ColliderBuilder::ball(0.5).build(),
        );
        assert_eq!(world.collider_count(), 2);

        world.remove_body(parent_entity);

        assert_eq!(world.body_count(), 0, "body should be removed");
        assert_eq!(
            world.collider_count(),
            0,
            "all colliders should be removed with body"
        );
        assert!(world.lookup_collider(parent_entity).is_none());
        assert!(world.lookup_collider(child_entity).is_none());
    }

    #[test]
    fn compound_removing_child_does_not_remove_parent() {
        let mut world = RapierBackend3D::new();
        let parent_entity = Entity::new(60, 1);
        let child_entity = Entity::new(61, 1);

        let body_handle = world.insert_body(parent_entity, make_dynamic_body());
        world.insert_collider(
            parent_entity,
            ColliderBuilder::ball(1.0).build(),
            body_handle,
        );
        world.attach_child_collider(
            child_entity,
            parent_entity,
            ColliderBuilder::ball(0.5).build(),
        );

        world.remove_collider(child_entity);

        assert_eq!(world.body_count(), 1, "parent body should still exist");
        assert_eq!(
            world.collider_count(),
            1,
            "only parent collider should remain"
        );
        assert!(world.lookup_body(parent_entity).is_some());
        assert!(world.lookup_collider(parent_entity).is_some());
        assert!(world.lookup_collider(child_entity).is_none());
    }

    #[test]
    fn raycast_layer_mask_blocks_hit() {
        let mut world = RapierBackend3D::new();
        let entity = Entity::new(20, 1);

        let body = RigidBodyBuilder::fixed()
            .translation(Vector::new(0.0, 0.0, 5.0))
            .build();
        let body_handle = world.insert_body(entity, body);
        let groups =
            InteractionGroups::new(Group::GROUP_2, Group::GROUP_2, InteractionTestMode::And);
        let collider = ColliderBuilder::ball(1.0).collision_groups(groups).build();
        world.insert_collider(entity, collider, body_handle);

        step_world(&mut world, 1);

        let hit = world.raycast(Vec3::ZERO, Vec3::Z, 100.0, Group::GROUP_1.bits());
        assert!(
            hit.is_none(),
            "layer mask should block hit against GROUP_2 collider"
        );
    }

    #[test]
    fn raycast_layer_mask_allows_matching_hit() {
        let mut world = RapierBackend3D::new();
        let entity = Entity::new(21, 1);

        let body = RigidBodyBuilder::fixed()
            .translation(Vector::new(0.0, 0.0, 5.0))
            .build();
        let body_handle = world.insert_body(entity, body);
        let groups = InteractionGroups::new(Group::GROUP_1, Group::ALL, InteractionTestMode::And);
        let collider = ColliderBuilder::ball(1.0).collision_groups(groups).build();
        world.insert_collider(entity, collider, body_handle);

        step_world(&mut world, 1);

        let hit = world.raycast(Vec3::ZERO, Vec3::Z, 100.0, Group::GROUP_1.bits());
        assert!(hit.is_some(), "GROUP_1 mask should match GROUP_1 collider");
        assert_eq!(hit.unwrap().entity, entity);
    }

    #[test]
    fn despawn_cleans_stale_collision_pairs() {
        let (mut world, ea, _eb) = make_overlapping_world();

        step_world(&mut world, 3);
        let events = world.drain_collision_events();
        assert!(
            events.iter().any(|e| e.kind == CollisionEventKind3D::Enter),
            "should have an Enter event before removal"
        );

        world.remove_body(ea);

        let events = world.drain_collision_events();
        let exit_count = events
            .iter()
            .filter(|e| e.kind == CollisionEventKind3D::Exit)
            .count();
        assert!(
            exit_count >= 1,
            "removing a body should emit Exit events for active pairs"
        );
        assert!(
            world.active_collisions.is_empty(),
            "active_collisions should be empty after body removal"
        );
        assert_eq!(world.body_count(), 1, "only one body should remain");
    }

    #[test]
    fn despawn_cleans_stale_trigger_pairs() {
        let (mut world, ea, _eb) = make_trigger_world();

        step_world(&mut world, 3);
        let events = world.drain_trigger_events();
        assert!(
            events.iter().any(|e| e.kind == TriggerEventKind3D::Enter),
            "should have a trigger Enter event before removal"
        );

        world.remove_body(ea);

        let events = world.drain_trigger_events();
        let exit_count = events
            .iter()
            .filter(|e| e.kind == TriggerEventKind3D::Exit)
            .count();
        assert!(
            exit_count >= 1,
            "removing a body should emit trigger Exit events for active pairs"
        );
        assert!(
            world.active_triggers.is_empty(),
            "active_triggers should be empty after body removal"
        );
    }

    #[test]
    fn tracked_entities_returns_all_bodies() {
        let mut world = RapierBackend3D::new();
        let e1 = Entity::new(1, 1);
        let e2 = Entity::new(2, 1);
        world.insert_body(e1, make_dynamic_body());
        world.insert_body(e2, make_static_body());

        let tracked = world.tracked_entities();
        assert_eq!(tracked.len(), 2);
        assert!(tracked.contains(&e1));
        assert!(tracked.contains(&e2));
    }

    #[test]
    fn cleanup_dead_reuses_live_and_tracked_scratch_sets() {
        let mut world = RapierBackend3D::new();
        let mut alive = Vec::new();
        for index in 0..32 {
            let entity = Entity::new(index, 1);
            world.insert_body(entity, make_dynamic_body());
            alive.push(entity);
        }

        world.cleanup_dead_with_alive(alive.iter().copied());
        let live_capacity = world.cleanup_live_entities.capacity();
        let tracked_capacity = world.cleanup_tracked_entities.capacity();
        assert!(live_capacity >= 32);
        assert!(
            tracked_capacity > 0,
            "removing scratch entries may consume hash-table growth slots, but must retain the allocation"
        );
        assert!(world.cleanup_live_entities.is_empty());
        assert!(world.cleanup_tracked_entities.is_empty());

        world.cleanup_dead_with_alive(alive.iter().copied());
        assert_eq!(world.cleanup_live_entities.capacity(), live_capacity);
        assert_eq!(world.cleanup_tracked_entities.capacity(), tracked_capacity);
        assert!(world.cleanup_live_entities.is_empty());
        assert!(world.cleanup_tracked_entities.is_empty());

        world.cleanup_dead_with_alive(alive.iter().copied().take(16));
        assert_eq!(world.body_count(), 16);
        assert_eq!(world.cleanup_live_entities.capacity(), live_capacity);
        assert_eq!(world.cleanup_tracked_entities.capacity(), tracked_capacity);
        assert!(world.cleanup_live_entities.is_empty());
        assert!(world.cleanup_tracked_entities.is_empty());
    }
}
