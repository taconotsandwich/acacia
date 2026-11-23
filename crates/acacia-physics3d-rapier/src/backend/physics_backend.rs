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
            // Rapier queues a body or collider for its next step's update on
            // every mutable borrow, changed or not, so borrow one mutably only
            // when it differs from what this sync would set.
            let groups = collider_interaction_groups(props);
            if let Some(handle) = self.lookup_collider(entity)
                && self
                    .collider_set
                    .get(handle)
                    .is_some_and(|collider| collider.collision_groups() != groups)
                && let Some(collider) = self.collider_set.get_mut(handle)
            {
                collider.set_collision_groups(groups);
            }
            let iso = isometry_to_rapier(global.position, global.rotation);
            let Some(matches) = self
                .rigid_body_set
                .get(body_handle)
                .map(|body| body_matches(body, rb, &iso))
            else {
                return;
            };
            if !matches && let Some(body) = self.rigid_body_set.get_mut(body_handle) {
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
                let is_trimesh_on_dynamic = matches!(collider_shape, EcsCollider::TriMesh { .. })
                    && rb.body_type != BodyType3D::Static;

                if is_heightfield && rb.body_type != BodyType3D::Static {
                    tracing::error!(
                        "Heightfield colliders require a Static body (entity {:?})",
                        entity
                    );
                } else {
                    let rapier_collider =
                        build_rapier_collider_inner(collider_shape, props, is_trimesh_on_dynamic);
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

        if let Some(collider_handle) = self.lookup_collider(child_entity) {
            let current_parent = self
                .collider_set
                .get(collider_handle)
                .and_then(|collider| collider.parent());
            if current_parent == Some(body_handle) {
                if let Some(collider) = self.collider_set.get_mut(collider_handle) {
                    collider.set_collision_groups(collider_interaction_groups(effective_props));
                    let position = effective_props.map_or(Vec3::ZERO, |props| props.offset);
                    collider.set_position_wrt_parent(isometry_to_rapier(position, Quat::IDENTITY));
                }
                return;
            }
            self.remove_collider(child_entity);
        }

        let rapier_collider =
            build_rapier_collider_inner(collider, effective_props, is_trimesh_on_dynamic);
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
                &mut self.soft_body_set,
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

    fn step(&mut self, config: &PhysicsConfig3D) {
        let gravity = vec3_to_rapier(config.gravity);

        self.integration_parameters.dt = config.fixed_timestep;
        self.integration_parameters.num_solver_iterations = config.velocity_iterations as usize;
        self.integration_parameters
            .num_internal_stabilization_iterations = config.position_iterations as usize;
        self.integration_parameters.max_ccd_substeps = if config.ccd_enabled { 1 } else { 0 };
        // Sleep thresholds (linear_sleep_threshold / angular_sleep_threshold /
        // sleep_time_threshold) are applied per-body via RigidBodyActivation in
        // physics_sync. Rapier 0.32 does not expose global sleep threshold fields
        // on IntegrationParameters.
        self.step_simulation(&gravity);
        // Buffered forces belong to this fixed step. Rapier retains user
        // forces and torques until they are explicitly reset.
        for (_, body) in self.rigid_body_set.iter_mut() {
            body.reset_forces(false);
            body.reset_torques(false);
        }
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
