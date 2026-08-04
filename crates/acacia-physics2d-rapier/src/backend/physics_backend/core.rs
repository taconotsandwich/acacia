macro_rules! physics_backend_core {
    () => {
    fn sync_entity(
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
        let pose = pose_from_pos_angle(global_pos, global_rot);

        if let Some(body_handle) = self.lookup_body(entity) {
            if let Some(body) = self.rigid_body_set.get_mut(body_handle) {
                body.set_position(pose, true);
                body.set_body_type(body_type_to_rapier(rb.body_type), true);
                body.set_gravity_scale(rb.gravity_scale, true);
                body.set_linear_damping(rb.linear_damping);
                body.set_angular_damping(rb.angular_damping);
                // 2D: X and Y rotations are not physically meaningful; always
                // lock them and toggle Z based on user's freeze flag.
                body.set_enabled_rotations(false, false, !rb.freeze_rotation, true);
                body.set_enabled_translations(!rb.freeze_position.x, !rb.freeze_position.y, true);
                body.enable_ccd(rb.ccd_enabled);
            }
            // Update existing collider's collision_groups in place.
            if let Some(ch) = self.lookup_collider(entity) {
                if let Some(col) = self.collider_set.get_mut(ch) {
                    col.set_collision_groups(compute_interaction_groups(layers, matrix));
                }
            }
            apply_mass_override(rb.mass_override, body_handle, self);
        } else {
            if self.lookup_collider(entity).is_some() {
                self.remove_collider(entity);
            }
            let rapier_body = build_rapier_body(rb, pose);
            let body_handle = self.rigid_body_set.insert(rapier_body);
            self.entity_to_body.insert(entity, body_handle);
            self.body_to_entity.insert(body_handle, entity);

            if let Some(shape) = collider {
                if let Some(rapier_col) = build_rapier_collider(shape, props, layers, matrix) {
                    let ch = self.collider_set.insert_with_parent(
                        rapier_col,
                        body_handle,
                        &mut self.rigid_body_set,
                    );
                    self.entity_to_collider.insert(entity, ch);
                    self.collider_to_entity.insert(ch, entity);
                }
            }
            apply_mass_override(rb.mass_override, body_handle, self);
        }
    }

    fn rebuild_collider(
        &mut self,
        entity: Entity,
        collider: &Collider2D,
        props: Option<&ColliderProps2D>,
        layers: Option<&Layers2D>,
        matrix: Option<&CollisionMatrix2D>,
    ) {
        let body_handle = match self.lookup_body(entity) {
            Some(h) => h,
            None => return,
        };
        self.remove_collider(entity);
        if let Some(rapier_col) = build_rapier_collider(collider, props, layers, matrix) {
            let ch = self.collider_set.insert_with_parent(
                rapier_col,
                body_handle,
                &mut self.rigid_body_set,
            );
            self.entity_to_collider.insert(entity, ch);
            self.collider_to_entity.insert(ch, entity);
        }
    }

    fn sync_child_collider(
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
        let Some(body_handle) = self.lookup_body(parent_entity) else {
            return;
        };

        if let Some(ch) = self.lookup_collider(child_entity) {
            let current_parent = self
                .collider_set
                .get(ch)
                .and_then(|collider| collider.parent());
            if current_parent == Some(body_handle) {
                // Re-sync the live, cheap fields. Shape stays put.
                let col = self
                    .collider_set
                    .get_mut(ch)
                    .expect("looked-up collider handle should remain valid");
                let base_offset = props.map(|p| p.offset).unwrap_or(Vec2::ZERO);
                col.set_position_wrt_parent(pose_from_pos_angle(
                    base_offset + local_pos,
                    local_rot,
                ));
                col.set_collision_groups(compute_interaction_groups(layers, matrix));
                if let Some(props) = props {
                    col.set_sensor(props.is_trigger);
                    col.set_friction(props.material.friction);
                    col.set_restitution(props.material.restitution);
                }
                return;
            }
            self.remove_collider(child_entity);
        }

        let Some(mut rapier_col) = build_rapier_collider(collider, props, layers, matrix) else {
            return;
        };
        // Compose the child's LocalTransform2D with the props.offset so the
        // collider lives in the body's local frame at the requested pose.
        let base_offset = props.map(|p| p.offset).unwrap_or(Vec2::ZERO);
        rapier_col.set_position_wrt_parent(pose_from_pos_angle(base_offset + local_pos, local_rot));

        let ch =
            self.collider_set
                .insert_with_parent(rapier_col, body_handle, &mut self.rigid_body_set);
        self.entity_to_collider.insert(child_entity, ch);
        self.collider_to_entity.insert(ch, child_entity);
    }

    fn remove_body(&mut self, entity: Entity) {
        if let Some(body_handle) = self.entity_to_body.remove(&entity) {
            let colliders_to_remove: Vec<ColliderHandle> = self
                .rigid_body_set
                .get(body_handle)
                .map(|b| b.colliders().to_vec())
                .unwrap_or_default();
            for ch in colliders_to_remove {
                if let Some(ce) = self.collider_to_entity.remove(&ch) {
                    self.entity_to_collider.remove(&ce);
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
            let pending_collisions = &mut self.pending_collision_events;
            self.active_collisions.retain(|key| {
                if key[0] == entity_bits || key[1] == entity_bits {
                    pending_collisions.push(CollisionEvent2D {
                        entity_a: entity_from_u64(key[0]),
                        entity_b: entity_from_u64(key[1]),
                        kind: CollisionEventKind2D::Exit,
                        contact_points: SmallVec::new(),
                        total_normal_impulse: 0.0,
                        total_tangent_impulse: 0.0,
                    });
                    false
                } else {
                    true
                }
            });
            let pending_triggers = &mut self.pending_trigger_events;
            self.active_triggers.retain(|key| {
                if key[0] == entity_bits || key[1] == entity_bits {
                    pending_triggers.push(TriggerEvent2D {
                        entity_a: entity_from_u64(key[0]),
                        entity_b: entity_from_u64(key[1]),
                        kind: TriggerEventKind2D::Exit,
                    });
                    false
                } else {
                    true
                }
            });
        } else {
            self.remove_collider(entity);
        }
    }

    fn cleanup_dead(&mut self, alive: &HashSet<Entity>) {
        self.cleanup_tracked_entities.clear();
        self.cleanup_tracked_entities
            .extend(self.entity_to_body.keys().copied());
        while let Some(e) = self.cleanup_tracked_entities.pop() {
            if !alive.contains(&e) {
                self.remove_body(e);
            }
        }
        self.cleanup_tracked_entities.clear();
        self.cleanup_tracked_entities
            .extend(self.entity_to_collider.keys().copied());
        while let Some(e) = self.cleanup_tracked_entities.pop() {
            if !alive.contains(&e) {
                self.remove_collider(e);
            }
        }
        // Drop joint entries whose owning ECS entity no longer exists.
        self.cleanup_tracked_entities.clear();
        self.cleanup_tracked_entities
            .extend(self.entity_to_joint.keys().copied());
        while let Some(e) = self.cleanup_tracked_entities.pop() {
            if !alive.contains(&e) {
                self.remove_joint(e);
            }
        }
        // Drop any joint mapping whose rapier handle was transitively removed
        // when one of its bodies was despawned.
        self.entity_to_joint
            .retain(|_, handle| self.impulse_joint_set.get(*handle).is_some());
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
        self.entity_to_collider.len()
    }

    fn joint_count(&self) -> usize {
        self.entity_to_joint.len()
    }

    fn linear_velocity(&self, entity: Entity) -> Option<Vec2> {
        self.get_body(entity).map(|b| vec2_from_rapier(b.linvel()))
    }

    fn angular_velocity(&self, entity: Entity) -> Option<f32> {
        self.get_body(entity).map(|b| b.angvel())
    }

    fn set_linear_velocity(&mut self, entity: Entity, velocity: Vec2) {
        if let Some(body) = self.get_body_mut(entity) {
            body.set_linvel(vec2_to_rapier(velocity), true);
        }
    }

    fn set_angular_velocity(&mut self, entity: Entity, velocity: f32) {
        if let Some(body) = self.get_body_mut(entity) {
            body.set_angvel(velocity, true);
        }
    }

    fn wake_up(&mut self, entity: Entity) {
        if let Some(body) = self.get_body_mut(entity) {
            body.wake_up(true);
        }
    }

    fn tracked_entities(&self) -> Vec<Entity> {
        self.entity_to_body.keys().copied().collect()
    }

    fn apply_force_entry(&mut self, entry: &ForceEntry2D) {
        let entity = entry.entity();
        let Some(body_handle) = self.lookup_body(entity) else {
            return;
        };
        let Some(body) = self.rigid_body_set.get_mut(body_handle) else {
            return;
        };
        match entry {
            ForceEntry2D::Force { force, .. } => body.add_force(vec2_to_rapier(*force), true),
            ForceEntry2D::Impulse { impulse, .. } => {
                body.apply_impulse(vec2_to_rapier(*impulse), true)
            }
            ForceEntry2D::Torque { torque, .. } => body.add_torque(*torque, true),
            ForceEntry2D::TorqueImpulse { impulse, .. } => {
                body.apply_torque_impulse(*impulse, true)
            }
            ForceEntry2D::ForceAtPoint { force, point, .. } => {
                body.add_force_at_point(vec2_to_rapier(*force), vec2_to_rapier(*point), true)
            }
            ForceEntry2D::ImpulseAtPoint { impulse, point, .. } => {
                body.apply_impulse_at_point(vec2_to_rapier(*impulse), vec2_to_rapier(*point), true)
            }
        }
    }

    fn step(&mut self, dt: f32, gravity: Vec2) {
        self.step_simulation(dt, gravity);
    }

    fn sync_joint(
        &mut self,
        joint_entity: Entity,
        body_a: Entity,
        body_b: Entity,
        joint: &Joint2D,
    ) {
        if self.has_joint(joint_entity) {
            return;
        }
        let body_a_handle = match self.lookup_body(body_a) {
            Some(h) => h,
            None => return, // body not yet inserted in rapier this tick
        };
        let body_b_handle = match self.lookup_body(body_b) {
            Some(h) => h,
            None => return,
        };
        let mut rapier_joint = build_rapier_joint_2d(joint);
        rapier_joint.contacts_enabled = joint.enable_collision;
        self.insert_joint(joint_entity, body_a_handle, body_b_handle, rapier_joint);
    }

    fn joint_break_magnitudes(&self, joint_entity: Entity, inv_dt: f32) -> Option<(f32, f32)> {
        let handle = self.lookup_joint(joint_entity)?;
        let impulse_joint = self.impulse_joint_set.get(handle)?;
        // 2D `SpatialVector` is `Vec3` = [lin_x, lin_y, ang_z].
        let impulses = impulse_joint.impulses;
        let force_mag = Vec2::new(impulses.x, impulses.y).length() * inv_dt;
        let torque_mag = impulses.z.abs() * inv_dt;
        Some((force_mag, torque_mag))
    }

    fn remove_joint(&mut self, entity: Entity) {
        if let Some(handle) = self.entity_to_joint.remove(&entity) {
            self.impulse_joint_set.remove(handle, true);
        }
    }

    fn body_pose(&self, entity: Entity) -> Option<(Vec2, f32)> {
        let body = self.get_body(entity)?;
        Some(pos_angle_from_pose(body.position()))
    }

    fn drain_collision_events(&mut self) -> Vec<CollisionEvent2D> {
        let mut drained = Vec::with_capacity(self.pending_collision_events.len());
        drained.append(&mut self.pending_collision_events);
        drained
    }

    fn drain_collision_events_iter(&mut self) -> std::vec::Drain<'_, CollisionEvent2D> {
        self.pending_collision_events.drain(..)
    }

    fn collision_events(&self) -> &[CollisionEvent2D] {
        &self.pending_collision_events
    }

    fn drain_trigger_events(&mut self) -> Vec<TriggerEvent2D> {
        let mut drained = Vec::with_capacity(self.pending_trigger_events.len());
        drained.append(&mut self.pending_trigger_events);
        drained
    }

    fn drain_trigger_events_iter(&mut self) -> std::vec::Drain<'_, TriggerEvent2D> {
        self.pending_trigger_events.drain(..)
    }

    fn trigger_events(&self) -> &[TriggerEvent2D] {
        &self.pending_trigger_events
    }

    };
}
