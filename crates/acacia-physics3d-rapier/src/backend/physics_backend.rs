use std::any::Any;

use acacia_core::{BodyType, Entity, PhysicsEventPhase, Quaternion, Vector3};
use acacia_ecs::WorldTransform3D;
use acacia_physics_core::PhysicsLiveEntities;
use acacia_physics_rapier::dim3::{
    body_type_to_rapier, isometry_from_rapier, isometry_to_rapier, quat_to_rapier, vec3_from_rapier, vec3_to_rapier,
};
use acacia_physics3d::queries::{PhysicsHit3D, PhysicsOverlap3D, PhysicsQueryFilter3D};
use acacia_physics3d::{
    Collider3D, ColliderShape3D, CollisionEvent3D, ForceEntry3D, Joint3D, PhysicsBackend3D, PhysicsSettings3D,
    Rigidbody3D, TriggerEvent3D,
};
use smallvec::SmallVec;

use super::RapierBackend3D;
use super::builders::{
    apply_mass_override, body_matches, build_rapier_body, build_rapier_collider_inner, build_rapier_joint,
    collider_interaction_groups,
};

impl PhysicsBackend3D for RapierBackend3D {
    fn sync_entity(
        &mut self,
        entity: Entity,
        rb: &Rigidbody3D,
        global: &WorldTransform3D,
        collider: Option<&Collider3D>,
        config: &PhysicsSettings3D,
    ) {
        if let Some(body_handle) = self.lookup_body(entity) {
            match (collider, self.lookup_collider(entity)) {
                (Some(component), Some(handle)) => {
                    let groups = collider_interaction_groups(Some(component));
                    if self
                        .core
                        .collider_set
                        .get(handle)
                        .is_some_and(|collider| collider.collision_groups() != groups)
                        && let Some(collider) = self.core.collider_set.get_mut(handle)
                    {
                        collider.set_collision_groups(groups);
                    }
                }
                // The entity lost its collider component.
                (None, Some(_)) => self.remove_collider(entity),
                (_, None) => {}
            }
            let iso = isometry_to_rapier(global.position(), global.rotation());
            let Some(matches) = self
                .core
                .rigid_body_set
                .get(body_handle)
                .map(|body| body_matches(body, rb, &iso))
            else {
                return;
            };
            if !matches && let Some(body) = self.core.rigid_body_set.get_mut(body_handle) {
                body.set_position(iso, true);
                body.set_body_type(body_type_to_rapier(rb.body_type()), true);
                body.set_gravity_scale(rb.gravity_scale(), true);
                body.set_linear_damping(rb.linear_damping());
                body.set_angular_damping(rb.angular_damping());
                body.set_enabled_translations(
                    !rb.freeze_position().x,
                    !rb.freeze_position().y,
                    !rb.freeze_position().z,
                    true,
                );
                body.set_enabled_rotations(
                    !rb.freeze_rotation().x,
                    !rb.freeze_rotation().y,
                    !rb.freeze_rotation().z,
                    true,
                );
                body.enable_ccd(rb.ccd_enabled());
            }
            apply_mass_override(rb.mass_override(), body_handle, self);
        } else {
            if self.lookup_collider(entity).is_some() {
                self.remove_collider(entity);
            }
            let rapier_body = build_rapier_body(rb, global, config);
            let body_handle = self.insert_body(entity, rapier_body);

            if let Some(collider) = collider {
                let is_heightfield = matches!(collider.shape(), ColliderShape3D::Heightfield { .. });
                let is_trimesh_on_dynamic =
                    matches!(collider.shape(), ColliderShape3D::Mesh { .. }) && rb.body_type() != BodyType::Static;

                if is_heightfield && rb.body_type() != BodyType::Static {
                    tracing::error!("Heightfield colliders require a Static body (entity {:?})", entity);
                } else {
                    let rapier_collider =
                        build_rapier_collider_inner(collider, collider.offset(), is_trimesh_on_dynamic);
                    self.insert_collider(entity, rapier_collider, body_handle);
                }
            }

            apply_mass_override(rb.mass_override(), body_handle, self);
        }
    }

    fn rebuild_collider(&mut self, entity: Entity, collider: &Collider3D, enforce_heightfield_static: bool) -> bool {
        if self.lookup_collider(entity).is_none() {
            return false;
        }
        let body_handle = self.lookup_body(entity).or_else(|| {
            let ch = self.lookup_collider(entity)?;
            self.core.collider_set.get(ch)?.parent()
        });
        let Some(body_handle) = body_handle else {
            return false;
        };

        let is_body_fixed = self.core.rigid_body_set.get(body_handle).is_some_and(|b| b.is_fixed());
        let is_heightfield = matches!(collider.shape(), ColliderShape3D::Heightfield { .. });
        let is_trimesh_on_dynamic = matches!(collider.shape(), ColliderShape3D::Mesh { .. }) && !is_body_fixed;

        if enforce_heightfield_static && is_heightfield && !is_body_fixed {
            tracing::error!("Heightfield colliders require a Static body (entity {:?})", entity);
            return false;
        }

        self.remove_collider(entity);
        let rapier_collider = build_rapier_collider_inner(collider, collider.offset(), is_trimesh_on_dynamic);
        self.insert_collider(entity, rapier_collider, body_handle);
        true
    }

    fn sync_child_collider(
        &mut self,
        child_entity: Entity,
        parent_entity: Entity,
        collider: &Collider3D,
        local_position: Option<Vector3>,
    ) {
        let Some(body_handle) = self.lookup_body(parent_entity) else {
            return;
        };

        let is_body_fixed = self.core.rigid_body_set.get(body_handle).is_some_and(|b| b.is_fixed());
        let is_heightfield = matches!(collider.shape(), ColliderShape3D::Heightfield { .. });
        let is_trimesh_on_dynamic = matches!(collider.shape(), ColliderShape3D::Mesh { .. }) && !is_body_fixed;

        if is_heightfield && !is_body_fixed {
            tracing::error!(
                "Heightfield colliders require a Static body (child entity {:?})",
                child_entity
            );
            return;
        }

        let offset = collider.offset() + local_position.unwrap_or(Vector3::ZERO);

        if let Some(collider_handle) = self.lookup_collider(child_entity) {
            let current_parent = self.core.collider_set.get(collider_handle).and_then(|c| c.parent());
            if current_parent == Some(body_handle) {
                if let Some(rapier_collider) = self.core.collider_set.get_mut(collider_handle) {
                    rapier_collider.set_collision_groups(collider_interaction_groups(Some(collider)));
                    rapier_collider.set_position_wrt_parent(isometry_to_rapier(offset, Quaternion::IDENTITY));
                }
                return;
            }
            self.remove_collider(child_entity);
        }

        let rapier_collider = build_rapier_collider_inner(collider, offset, is_trimesh_on_dynamic);
        self.insert_collider(child_entity, rapier_collider, body_handle);
    }

    fn remove_body(&mut self, entity: Entity) {
        let pending_collisions = &mut self.pending_collision_events;
        let pending_triggers = &mut self.pending_trigger_events;
        self.core.remove_body(
            entity,
            false,
            |entity_a, entity_b| {
                pending_collisions.push(acacia_physics3d::engine::collision_event_3d(
                    entity_a,
                    entity_b,
                    PhysicsEventPhase::Exit,
                    SmallVec::new(),
                    0.0,
                    Vector3::ZERO,
                    Vector3::ZERO,
                ));
            },
            |entity_a, entity_b| {
                pending_triggers.push(acacia_physics3d::engine::trigger_event_3d(
                    entity_a,
                    entity_b,
                    PhysicsEventPhase::Exit,
                ));
            },
        );
    }

    fn remove_collider(&mut self, entity: Entity) {
        RapierBackend3D::remove_collider(self, entity);
    }
    fn cleanup_dead(&mut self, live: &PhysicsLiveEntities) {
        self.cleanup_dead_live(live);
    }
    fn has_body(&self, entity: Entity) -> bool {
        self.core.has_body(entity)
    }
    fn has_collider(&self, entity: Entity) -> bool {
        self.core.has_collider(entity)
    }
    fn has_joint(&self, entity: Entity) -> bool {
        self.core.has_joint(entity)
    }
    fn body_count(&self) -> usize {
        self.core.body_count()
    }
    fn sleeping_body_count(&self) -> usize {
        self.core.sleeping_body_count()
    }
    fn collider_count(&self) -> usize {
        self.core.collider_count()
    }
    fn joint_count(&self) -> usize {
        self.core.joint_count()
    }
    fn tracked_entities(&self) -> Vec<Entity> {
        self.core.tracked_entities()
    }
    fn linear_velocity(&self, entity: Entity) -> Option<Vector3> {
        self.body(entity).map(|b| vec3_from_rapier(b.linvel()))
    }
    fn angular_velocity(&self, entity: Entity) -> Option<Vector3> {
        self.body(entity).map(|b| vec3_from_rapier(b.angvel()))
    }
    fn set_linear_velocity(&mut self, entity: Entity, velocity: Vector3) {
        if let Some(body) = self.body_mut(entity) {
            body.set_linvel(vec3_to_rapier(velocity), true);
        }
    }
    fn set_angular_velocity(&mut self, entity: Entity, angular_velocity: Vector3) {
        if let Some(body) = self.body_mut(entity) {
            body.set_angvel(vec3_to_rapier(angular_velocity), true);
        }
    }
    fn mass(&self, entity: Entity) -> Option<f32> {
        self.core.mass(entity)
    }
    fn is_sleeping(&self, entity: Entity) -> Option<bool> {
        self.core.is_sleeping(entity)
    }
    fn wake_up(&mut self, entity: Entity) {
        self.core.wake_up(entity);
    }
    fn sleep(&mut self, entity: Entity) {
        self.core.sleep(entity);
    }
    fn center_of_mass(&self, entity: Entity) -> Option<Vector3> {
        self.core.center_of_mass(entity)
    }
    fn move_position(&mut self, entity: Entity, target: Vector3) {
        if let Some(body) = self.body_mut(entity)
            && body.is_kinematic()
        {
            let mut pos = *body.next_position();
            pos.translation = vec3_to_rapier(target);
            body.set_next_kinematic_position(pos);
        }
    }
    fn move_rotation(&mut self, entity: Entity, target: Quaternion) {
        if let Some(body) = self.body_mut(entity)
            && body.is_kinematic()
        {
            let mut pos = *body.next_position();
            pos.rotation = quat_to_rapier(target);
            body.set_next_kinematic_position(pos);
        }
    }
    fn body_pose(&self, entity: Entity) -> Option<(Vector3, Quaternion)> {
        self.body(entity).map(|body| isometry_from_rapier(body.position()))
    }

    fn apply_force_entry(&mut self, entry: &ForceEntry3D) {
        let Some(body) = self.body_mut(entry.entity()) else {
            return;
        };
        match entry {
            ForceEntry3D::Force { force, .. } => body.add_force(vec3_to_rapier(*force), true),
            ForceEntry3D::Impulse { impulse, .. } => body.apply_impulse(vec3_to_rapier(*impulse), true),
            ForceEntry3D::Torque { torque, .. } => body.add_torque(vec3_to_rapier(*torque), true),
            ForceEntry3D::TorqueImpulse { impulse, .. } => body.apply_torque_impulse(vec3_to_rapier(*impulse), true),
            ForceEntry3D::ForceAtPoint { force, point, .. } => {
                body.add_force_at_point(vec3_to_rapier(*force), vec3_to_rapier(*point), true)
            }
            ForceEntry3D::ImpulseAtPoint { impulse, point, .. } => {
                body.apply_impulse_at_point(vec3_to_rapier(*impulse), vec3_to_rapier(*point), true)
            }
        }
    }

    fn step(&mut self, config: &PhysicsSettings3D) {
        let gravity = vec3_to_rapier(config.gravity);
        self.core.integration_parameters.dt = config.fixed_timestep;
        self.core.integration_parameters.num_solver_iterations = config.velocity_iterations as usize;
        self.core.integration_parameters.num_internal_stabilization_iterations = config.position_iterations as usize;
        self.core.integration_parameters.max_ccd_substeps = if config.ccd_enabled { 1 } else { 0 };
        self.step_simulation(&gravity);
    }

    fn sync_joint(&mut self, joint_entity: Entity, body_a: Entity, body_b: Entity, joint: &Joint3D) {
        let Some(body_a_handle) = self.lookup_body(body_a) else {
            return;
        };
        let Some(body_b_handle) = self.lookup_body(body_b) else {
            return;
        };
        let mut rapier_joint = build_rapier_joint(joint);
        rapier_joint.contacts_enabled = joint.enable_collision();
        self.insert_joint(joint_entity, body_a_handle, body_b_handle, rapier_joint);
    }

    fn joint_break_magnitudes(&self, joint_entity: Entity, inv_dt: f32) -> Option<(f32, f32)> {
        let handle = self.lookup_joint(joint_entity)?;
        let impulse_joint = self.core.impulse_joint_set.get(handle)?;
        let impulses = impulse_joint.impulses;
        // Rapier keeps the linear axes' impulses first, then the angular ones.
        let force_mag = Vector3::new(impulses[0], impulses[1], impulses[2]).length() * inv_dt;
        let torque_mag = Vector3::new(impulses[3], impulses[4], impulses[5]).length() * inv_dt;
        Some((force_mag, torque_mag))
    }

    fn remove_joint(&mut self, entity: Entity) {
        self.core.remove_joint(entity);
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
        origin: Vector3,
        direction: Vector3,
        max_distance: f32,
        query: PhysicsQueryFilter3D,
    ) -> Option<PhysicsHit3D> {
        self.raycast(origin, direction, max_distance, query)
    }
    fn raycast_all(
        &self,
        origin: Vector3,
        direction: Vector3,
        max_distance: f32,
        query: PhysicsQueryFilter3D,
    ) -> Vec<PhysicsHit3D> {
        self.raycast_all(origin, direction, max_distance, query)
    }
    #[allow(clippy::too_many_arguments)]
    fn shape_cast(
        &self,
        shape: &ColliderShape3D,
        origin: Vector3,
        rotation: Quaternion,
        direction: Vector3,
        max_distance: f32,
        query: PhysicsQueryFilter3D,
    ) -> Option<PhysicsHit3D> {
        self.shape_cast(shape, origin, rotation, direction, max_distance, query)
    }
    fn depenetration(
        &self,
        shape: &ColliderShape3D,
        origin: Vector3,
        rotation: Quaternion,
        skin_width: f32,
        query: PhysicsQueryFilter3D,
    ) -> Vector3 {
        self.depenetration(shape, origin, rotation, skin_width, query)
    }
    fn overlap_sphere(&self, center: Vector3, radius: f32, query: PhysicsQueryFilter3D) -> Vec<PhysicsOverlap3D> {
        self.overlap_sphere(center, radius, query)
    }
    fn overlap_box(
        &self,
        center: Vector3,
        half_extents: Vector3,
        rotation: Quaternion,
        query: PhysicsQueryFilter3D,
    ) -> Vec<PhysicsOverlap3D> {
        self.overlap_box(center, half_extents, rotation, query)
    }
    fn overlap_capsule(
        &self,
        center: Vector3,
        half_height: f32,
        radius: f32,
        rotation: Quaternion,
        query: PhysicsQueryFilter3D,
    ) -> Vec<PhysicsOverlap3D> {
        self.overlap_capsule(center, half_height, radius, rotation, query)
    }
    fn point_inside(&self, point: Vector3, query: PhysicsQueryFilter3D) -> Vec<PhysicsOverlap3D> {
        self.point_inside(point, query)
    }
    fn as_any(&self) -> &dyn Any {
        self
    }
    fn as_any_mut(&mut self) -> &mut dyn Any {
        self
    }
}
