use std::any::Any;

use acacia_core::{BodyType, Entity, PhysicsEventPhase};
use acacia_ecs::GlobalTransform3D;
use acacia_physics_rapier::dim3::{
    body_type_to_rapier, isometry_from_rapier, isometry_to_rapier, quat_to_rapier, vec3_from_rapier, vec3_to_rapier,
};
use acacia_physics3d::queries::{OverlapHit3D, PhysicsHit3D, PhysicsQueryFilter3D, QueryShape3D};
use acacia_physics3d::{
    Collider3D as EcsCollider, ColliderProps3D, CollisionEvent3D, ForceEntry3D, Joint3D, PhysicsBackend3D,
    PhysicsConfig3D, Rigidbody3D, TriggerEvent3D,
};
use glam::{Quat, Vec3};
use smallvec::SmallVec;

use super::RapierBackend3D;
use super::builders::{
    apply_mass_override, body_matches, build_rapier_body, build_rapier_collider_inner, build_rapier_joint,
    collider_interaction_groups,
};

impl PhysicsBackend3D for RapierBackend3D {
    #[allow(clippy::too_many_arguments)]
    fn sync_entity(
        &mut self,
        entity: Entity,
        rb: &Rigidbody3D,
        global: &GlobalTransform3D,
        collider: Option<&EcsCollider>,
        props: Option<&ColliderProps3D>,
        config: &PhysicsConfig3D,
    ) {
        if let Some(body_handle) = self.lookup_body(entity) {
            let groups = collider_interaction_groups(props);
            if let Some(handle) = self.lookup_collider(entity)
                && self
                    .core
                    .collider_set
                    .get(handle)
                    .is_some_and(|collider| collider.collision_groups() != groups)
                && let Some(collider) = self.core.collider_set.get_mut(handle)
            {
                collider.set_collision_groups(groups);
            }
            let iso = isometry_to_rapier(global.position, global.rotation);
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
            }
            apply_mass_override(rb.mass_override, body_handle, self);
        } else {
            if self.lookup_collider(entity).is_some() {
                self.remove_collider(entity);
            }
            let rapier_body = build_rapier_body(rb, global, config);
            let body_handle = self.insert_body(entity, rapier_body);

            if let Some(collider_shape) = collider {
                let is_heightfield = matches!(collider_shape, EcsCollider::Heightfield { .. });
                let is_trimesh_on_dynamic =
                    matches!(collider_shape, EcsCollider::TriMesh { .. }) && rb.body_type != BodyType::Static;

                if is_heightfield && rb.body_type != BodyType::Static {
                    tracing::error!("Heightfield colliders require a Static body (entity {:?})", entity);
                } else {
                    let rapier_collider = build_rapier_collider_inner(collider_shape, props, is_trimesh_on_dynamic);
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
        enforce_heightfield_static: bool,
    ) -> bool {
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
        let is_heightfield = matches!(collider, EcsCollider::Heightfield { .. });
        let is_trimesh_on_dynamic = matches!(collider, EcsCollider::TriMesh { .. }) && !is_body_fixed;

        if enforce_heightfield_static && is_heightfield && !is_body_fixed {
            tracing::error!("Heightfield colliders require a Static body (entity {:?})", entity);
            return false;
        }

        self.remove_collider(entity);
        let rapier_collider = build_rapier_collider_inner(collider, props, is_trimesh_on_dynamic);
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
        local_position: Option<Vec3>,
    ) {
        let Some(body_handle) = self.lookup_body(parent_entity) else {
            return;
        };

        let is_body_fixed = self.core.rigid_body_set.get(body_handle).is_some_and(|b| b.is_fixed());
        let is_heightfield = matches!(collider, EcsCollider::Heightfield { .. });
        let is_trimesh_on_dynamic = matches!(collider, EcsCollider::TriMesh { .. }) && !is_body_fixed;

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
                ..props.copied().unwrap_or_default()
            };
            Some(&adjusted_props)
        } else {
            props
        };

        if let Some(collider_handle) = self.lookup_collider(child_entity) {
            let current_parent = self.core.collider_set.get(collider_handle).and_then(|c| c.parent());
            if current_parent == Some(body_handle) {
                if let Some(collider) = self.core.collider_set.get_mut(collider_handle) {
                    collider.set_collision_groups(collider_interaction_groups(effective_props));
                    let position = effective_props.map_or(Vec3::ZERO, |props| props.offset);
                    collider.set_position_wrt_parent(isometry_to_rapier(position, Quat::IDENTITY));
                }
                return;
            }
            self.remove_collider(child_entity);
        }

        let rapier_collider = build_rapier_collider_inner(collider, effective_props, is_trimesh_on_dynamic);
        self.insert_collider(child_entity, rapier_collider, body_handle);
    }

    fn remove_body(&mut self, entity: Entity) {
        let pending_collisions = &mut self.pending_collision_events;
        let pending_triggers = &mut self.pending_trigger_events;
        self.core.remove_body(
            entity,
            false,
            |entity_a, entity_b| {
                pending_collisions.push(CollisionEvent3D {
                    entity_a,
                    entity_b,
                    kind: PhysicsEventPhase::Exit,
                    contact_points: SmallVec::new(),
                    total_normal_impulse: 0.0,
                    total_tangent_impulse: Vec3::ZERO,
                });
            },
            |entity_a, entity_b| {
                pending_triggers.push(TriggerEvent3D {
                    entity_a,
                    entity_b,
                    kind: PhysicsEventPhase::Exit,
                });
            },
        );
    }

    fn remove_collider(&mut self, entity: Entity) {
        RapierBackend3D::remove_collider(self, entity);
    }
    fn cleanup_dead(&mut self, alive: &mut dyn Iterator<Item = Entity>) {
        self.cleanup_dead_with_alive(alive);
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
        self.core.get_mass(entity)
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
    fn center_of_mass(&self, entity: Entity) -> Option<Vec3> {
        self.core.center_of_mass(entity)
    }
    fn move_position(&mut self, entity: Entity, target: Vec3) {
        if let Some(body) = self.get_body_mut(entity)
            && body.is_kinematic()
        {
            let mut pos = *body.next_position();
            pos.translation = vec3_to_rapier(target);
            body.set_next_kinematic_position(pos);
        }
    }
    fn move_rotation(&mut self, entity: Entity, target: Quat) {
        if let Some(body) = self.get_body_mut(entity)
            && body.is_kinematic()
        {
            let mut pos = *body.next_position();
            pos.rotation = quat_to_rapier(target);
            body.set_next_kinematic_position(pos);
        }
    }
    fn body_pose(&self, entity: Entity) -> Option<(Vec3, Quat)> {
        self.get_body(entity).map(|body| isometry_from_rapier(body.position()))
    }

    fn apply_force_entry(&mut self, entry: &ForceEntry3D) {
        let Some(body) = self.get_body_mut(entry.entity()) else {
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

    fn step(&mut self, config: &PhysicsConfig3D) {
        let gravity = vec3_to_rapier(config.gravity);
        self.core.integration_parameters.dt = config.fixed_timestep;
        self.core.integration_parameters.num_solver_iterations = config.velocity_iterations as usize;
        self.core.integration_parameters.num_internal_stabilization_iterations = config.position_iterations as usize;
        self.core.integration_parameters.max_ccd_substeps = if config.ccd_enabled { 1 } else { 0 };
        self.step_simulation(&gravity);
        for (_, body) in self.core.rigid_body_set.iter_mut() {
            body.reset_forces(false);
            body.reset_torques(false);
        }
    }

    fn sync_joint(&mut self, joint_entity: Entity, body_a: Entity, body_b: Entity, joint: &Joint3D) {
        let Some(body_a_handle) = self.lookup_body(body_a) else {
            return;
        };
        let Some(body_b_handle) = self.lookup_body(body_b) else {
            return;
        };
        let mut rapier_joint = build_rapier_joint(joint);
        rapier_joint.contacts_enabled = joint.enable_collision;
        self.insert_joint(joint_entity, body_a_handle, body_b_handle, rapier_joint);
    }

    fn joint_break_magnitudes(&self, joint_entity: Entity, inv_dt: f32) -> Option<(f32, f32)> {
        let handle = self.lookup_joint(joint_entity)?;
        let impulse_joint = self.core.impulse_joint_set.get(handle)?;
        let impulses = impulse_joint.impulses;
        // Rapier keeps the linear axes' impulses first, then the angular ones.
        let force_mag = Vec3::new(impulses[0], impulses[1], impulses[2]).length() * inv_dt;
        let torque_mag = Vec3::new(impulses[3], impulses[4], impulses[5]).length() * inv_dt;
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

    fn raycast(&self, origin: Vec3, direction: Vec3, max_distance: f32, layer_mask: u32) -> Option<PhysicsHit3D> {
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
    fn raycast_all(&self, origin: Vec3, direction: Vec3, max_distance: f32, layer_mask: u32) -> Vec<PhysicsHit3D> {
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
    fn overlap_sphere_query(&self, center: Vec3, radius: f32, query: PhysicsQueryFilter3D) -> Vec<OverlapHit3D> {
        self.overlap_sphere_query(center, radius, query)
    }
    fn overlap_box(&self, center: Vec3, half_extents: Vec3, rotation: Quat, layer_mask: u32) -> Vec<OverlapHit3D> {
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
